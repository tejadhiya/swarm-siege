//! Custom instanced pipeline for units (PLAN.md §1.3, §6.1).
//!
//! Based on Bevy 0.20.1's `custom_shader_instancing` example, with two
//! changes for the CPU budget:
//! * the GPU instance buffers are created once at their maximum size and
//!   refilled with `write_buffer` every frame (never recreated), and
//! * the CPU-side instance lists are copied into the render world with
//!   `clear()` + `extend_from_slice()` into reused `Vec`s, so steady-state
//!   frames don't allocate.
//!
//! There is exactly one entity per batch (allies, enemies, particles), and each batch is
//! one draw call no matter how many units it holds.

use bevy::{
    asset::{embedded_asset, load_embedded_asset},
    camera::visibility::NoFrustumCulling,
    core_pipeline::core_3d::{Transparent3d, TransparentSortingInfo3d},
    ecs::{
        query::QueryItem,
        system::{SystemParamItem, lifetimeless::*},
    },
    mesh::{MeshVertexBufferLayoutRef, VertexBufferLayout},
    pbr::{
        MeshPipeline, MeshPipelineKey, MeshPipelineSystems, RenderMeshInstances, SetMeshBindGroup,
        SetMeshViewBindGroup, SetMeshViewBindingArrayBindGroup, ViewKeyCache,
    },
    prelude::*,
    render::{
        Extract, Render, RenderApp, RenderStartup, RenderSystems,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        mesh::{RenderMesh, RenderMeshBufferInfo, allocator::MeshAllocator},
        render_asset::RenderAssets,
        render_phase::{
            AddRenderCommand, DrawFunctions, PhaseItem, PhaseItemExtraIndex, RenderCommand,
            RenderCommandResult, SetItemPipeline, TrackedRenderPass, ViewSortedRenderPhases,
        },
        render_resource::*,
        renderer::{RenderDevice, RenderQueue},
        sync_component::SyncComponent,
        sync_world::MainEntity,
        view::ExtractedView,
    },
};
use bytemuck::{Pod, Zeroable};

/// One unit as the GPU sees it. 48 bytes.
#[derive(Clone, Copy, Pod, Zeroable, Default)]
#[repr(C)]
pub struct UnitInstance {
    /// x, y, z, yaw
    pub pos_yaw: [f32; 4],
    /// scale, flash 0..1, spawn age (s), anim phase
    pub scale_flash: [f32; 4],
    /// Linear RGBA team tint.
    pub color: [f32; 4],
}

/// Which instance list an entity draws.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Batch {
    Allies = 0,
    Enemies = 1,
    Particles = 2,
}

pub const BATCHES: usize = 3;

impl SyncComponent<RenderApp> for Batch {
    type Target = Self;
}

impl ExtractComponent<RenderApp> for Batch {
    type QueryData = &'static Batch;
    type QueryFilter = ();
    type Out = Self;

    fn extract_component(item: QueryItem<'_, '_, Self::QueryData>) -> Option<Self> {
        Some(*item)
    }
}

/// Main-world instance lists, refilled every frame by the sim bridge.
#[derive(Resource)]
pub struct UnitInstances {
    pub lists: [Vec<UnitInstance>; BATCHES],
    pub capacity: [usize; BATCHES],
}

impl UnitInstances {
    pub fn new(max_allies: usize, max_enemies: usize, max_particles: usize) -> Self {
        Self {
            lists: [
                Vec::with_capacity(max_allies),
                Vec::with_capacity(max_enemies),
                Vec::with_capacity(max_particles),
            ],
            capacity: [max_allies, max_enemies, max_particles],
        }
    }
}

/// Render-world copy of [`UnitInstances`].
#[derive(Resource, Default)]
struct RenderUnitInstances {
    lists: [Vec<UnitInstance>; BATCHES],
    capacity: [usize; BATCHES],
}

/// One persistent GPU buffer per batch, sized for the pool maximum.
#[derive(Resource, Default)]
struct UnitGpuBuffers {
    buffers: [Option<Buffer>; BATCHES],
    lens: [u32; BATCHES],
}

pub struct UnitInstancingPlugin;

impl Plugin for UnitInstancingPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "units.wesl");
        app.add_plugins(ExtractComponentPlugin::<Batch>::default());
        app.sub_app_mut(RenderApp)
            .add_render_command::<Transparent3d, DrawUnits>()
            .init_resource::<SpecializedMeshPipelines<UnitPipeline>>()
            .init_resource::<RenderUnitInstances>()
            .init_resource::<UnitGpuBuffers>()
            .add_systems(RenderStartup, init_unit_pipeline.after(MeshPipelineSystems))
            .add_systems(ExtractSchedule, extract_instances)
            .add_systems(
                Render,
                (
                    queue_units.in_set(RenderSystems::QueueMeshes),
                    prepare_unit_buffers.in_set(RenderSystems::PrepareResources),
                ),
            );
    }
}

/// Spawn the batch entities (units use `unit_mesh`, particles `particle_mesh`).
/// They live as long as the app.
///
/// Each batch needs its *own* mesh asset: Bevy's sorted-phase batching merges
/// adjacent phase items that share a mesh, which would drop the second batch.
pub fn spawn_batches(
    commands: &mut Commands,
    ally_mesh: Handle<Mesh>,
    enemy_mesh: Handle<Mesh>,
    particle_mesh: Handle<Mesh>,
) {
    for b in [Batch::Allies, Batch::Enemies, Batch::Particles] {
        let mesh = match b {
            Batch::Allies => ally_mesh.clone(),
            Batch::Enemies => enemy_mesh.clone(),
            Batch::Particles => particle_mesh.clone(),
        };
        commands.spawn((
            Mesh3d(mesh),
            Transform::default(),
            b,
            // Instances carry their own positions; the entity's AABB means nothing.
            NoFrustumCulling,
        ));
    }
}

fn extract_instances(
    main: Extract<Option<Res<UnitInstances>>>,
    mut render: ResMut<RenderUnitInstances>,
) {
    let Some(main) = main.as_ref() else {
        return;
    };
    for b in 0..BATCHES {
        let dst = &mut render.lists[b];
        dst.clear();
        dst.extend_from_slice(&main.lists[b]);
        render.capacity[b] = main.capacity[b];
    }
}

fn prepare_unit_buffers(
    instances: Res<RenderUnitInstances>,
    mut gpu: ResMut<UnitGpuBuffers>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    for b in 0..BATCHES {
        let cap = instances.capacity[b].max(1);
        if gpu.buffers[b].is_none() {
            gpu.buffers[b] = Some(device.create_buffer(&BufferDescriptor {
                label: Some("unit instances"),
                size: (cap * size_of::<UnitInstance>()) as u64,
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let list = &instances.lists[b];
        let n = list.len().min(cap);
        if n > 0
            && let Some(buf) = &gpu.buffers[b]
        {
            queue.write_buffer(buf, 0, bytemuck::cast_slice(&list[..n]));
        }
        gpu.lens[b] = n as u32;
    }
}

#[derive(Resource)]
struct UnitPipeline {
    shader: Handle<Shader>,
    mesh_pipeline: MeshPipeline,
}

fn init_unit_pipeline(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mesh_pipeline: Res<MeshPipeline>,
) {
    commands.insert_resource(UnitPipeline {
        shader: load_embedded_asset!(asset_server.as_ref(), "units.wesl"),
        mesh_pipeline: mesh_pipeline.clone(),
    });
}

impl SpecializedMeshPipeline for UnitPipeline {
    type Key = MeshPipelineKey;

    fn specialize(
        &self,
        key: Self::Key,
        layout: &MeshVertexBufferLayoutRef,
    ) -> Result<RenderPipelineDescriptor, SpecializedMeshPipelineError> {
        let mut descriptor = self.mesh_pipeline.specialize(key, layout)?;
        descriptor.label = Some("unit instancing pipeline".into());
        descriptor.vertex.shader = self.shader.clone();
        let f4 = VertexFormat::Float32x4.size();
        descriptor.vertex.buffers.push(VertexBufferLayout {
            array_stride: size_of::<UnitInstance>() as u64,
            step_mode: VertexStepMode::Instance,
            // Locations 0..=7 are reserved for mesh attributes.
            attributes: vec![
                VertexAttribute {
                    format: VertexFormat::Float32x4,
                    offset: 0,
                    shader_location: 8,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x4,
                    offset: f4,
                    shader_location: 9,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x4,
                    offset: 2 * f4,
                    shader_location: 10,
                },
            ],
        });
        descriptor.fragment.as_mut().unwrap().shader = self.shader.clone();
        Ok(descriptor)
    }
}

#[allow(clippy::too_many_arguments)]
fn queue_units(
    draw_functions: Res<DrawFunctions<Transparent3d>>,
    unit_pipeline: Res<UnitPipeline>,
    mut pipelines: ResMut<SpecializedMeshPipelines<UnitPipeline>>,
    pipeline_cache: Res<PipelineCache>,
    meshes: Res<RenderAssets<RenderMesh>>,
    render_mesh_instances: Res<RenderMeshInstances>,
    batches: Query<(Entity, &MainEntity), With<Batch>>,
    mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    views: Query<&ExtractedView>,
    view_key_cache: Res<ViewKeyCache>,
) {
    let draw = draw_functions.read().id::<DrawUnits>();
    for view in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        let Some(&view_key) = view_key_cache.get(&view.retained_view_entity) else {
            continue;
        };
        for (entity, main_entity) in &batches {
            let Some(mesh_instance) = render_mesh_instances.render_mesh_queue_data(*main_entity)
            else {
                continue;
            };
            let Some(mesh) = meshes.get(mesh_instance.mesh_asset_id()) else {
                continue;
            };
            let key = view_key
                | MeshPipelineKey::from_primitive_topology_and_strip_index(
                    mesh.primitive_topology(),
                    mesh.index_format(),
                );
            let Ok(pipeline) =
                pipelines.specialize(&pipeline_cache, &unit_pipeline, key, &mesh.layout)
            else {
                continue;
            };
            phase.add_retained(Transparent3d {
                // Units are opaque and depth-tested. The phase sorts back to
                // front (most negative view z first), so a huge negative bias
                // draws them before the translucent gates.
                sorting_info: TransparentSortingInfo3d::Sorted {
                    mesh_center: Vec3::ZERO,
                    depth_bias: -1.0e9,
                },
                entity: (entity, *main_entity),
                pipeline,
                draw_function: draw,
                distance: 0.0,
                batch_range: 0..1,
                extra_index: PhaseItemExtraIndex::None,
                indexed: true,
            });
        }
    }
}

type DrawUnits = (
    SetItemPipeline,
    SetMeshViewBindGroup<0>,
    SetMeshViewBindingArrayBindGroup<1>,
    SetMeshBindGroup<2>,
    DrawUnitsInstanced,
);

struct DrawUnitsInstanced;

impl<P: PhaseItem> RenderCommand<P> for DrawUnitsInstanced {
    type Param = (
        SRes<RenderAssets<RenderMesh>>,
        SRes<RenderMeshInstances>,
        SRes<MeshAllocator>,
        SRes<UnitGpuBuffers>,
    );
    type ViewQuery = ();
    type ItemQuery = Read<Batch>;

    #[inline]
    fn render<'w>(
        item: &P,
        _view: (),
        batch: Option<&'w Batch>,
        (meshes, render_mesh_instances, mesh_allocator, gpu): SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let mesh_allocator = mesh_allocator.into_inner();
        let gpu = gpu.into_inner();
        let Some(batch) = batch else {
            return RenderCommandResult::Skip;
        };
        let b = *batch as usize;
        let count = gpu.lens[b];
        let Some(instance_buffer) = gpu.buffers[b].as_ref() else {
            return RenderCommandResult::Skip;
        };
        if count == 0 {
            return RenderCommandResult::Skip;
        }
        let Some(mesh_instance) = render_mesh_instances.render_mesh_queue_data(item.main_entity())
        else {
            return RenderCommandResult::Skip;
        };
        let Some(gpu_mesh) = meshes.into_inner().get(mesh_instance.mesh_asset_id()) else {
            return RenderCommandResult::Skip;
        };
        let Some(vertex_slice) = mesh_allocator.mesh_vertex_slice(&mesh_instance.mesh_asset_id())
        else {
            return RenderCommandResult::Skip;
        };

        pass.set_vertex_buffer(0, vertex_slice.buffer.slice(..));
        pass.set_vertex_buffer(1, instance_buffer.slice(..));

        match &gpu_mesh.buffer_info {
            RenderMeshBufferInfo::Indexed {
                index_format,
                count: index_count,
            } => {
                let Some(index_slice) =
                    mesh_allocator.mesh_index_slice(&mesh_instance.mesh_asset_id())
                else {
                    return RenderCommandResult::Skip;
                };
                pass.set_index_buffer(index_slice.buffer.slice(..), *index_format);
                pass.draw_indexed(
                    index_slice.range.start..(index_slice.range.start + index_count),
                    vertex_slice.range.start as i32,
                    0..count,
                );
            }
            RenderMeshBufferInfo::NonIndexed => {
                pass.draw(vertex_slice.range, 0..count);
            }
        }
        RenderCommandResult::Success
    }
}
