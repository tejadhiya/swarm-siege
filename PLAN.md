# Swarm Siege — Implementation Plan

> Working title. Pick your own name before you publish anything. This plan is written to be handed to **Claude Code**. Put it in the root of a new repo as `PLAN.md`, then ask Claude Code to work through it one phase at a time.

---

## 0. What we're building (one paragraph)

A desktop arcade game in the same genre as *Mob Control*. A cannon at the bottom of a lane slides left and right. It fires small units up the lane. Units pass through **gates** (×2, ×3, +10, −5, ÷2 …) that multiply or cut their numbers. Waves of **enemy units** come down the lane. When an ally meets an enemy, both die (one for one). Allies that get through damage the **enemy base**. The player can switch weapons: **Mob Cannon**, **Gatling**, **Heavy Cannon** and **Shotgun**. A charge meter fills up and lets you fire a **Champion** (a big unit with lots of HP). **Score multipliers** come from kill streaks, gate combos and an end-of-level multiplier bar.

**Two goals that are not up for debate:**
1. **It must feel at least as satisfying as Mob Control.** Every action gets layered feedback: sound, motion, particles and numbers.
2. **It must use very little CPU and RAM.** Thousands of units on screen should still leave the machine cool and quiet. The menu and paused states should use close to zero CPU.

---

## 1. Key technical decisions (and why)

### 1.1 Language: Rust
Rust has no garbage-collector pauses and no runtime overhead, and you control memory layout. Those are the things that matter here. Most of the efficiency, though, will come from the **architecture** (data-oriented simulation and GPU instancing), not from the language alone.

### 1.2 Engine: Bevy with trimmed features, but the simulation does NOT use one entity per unit

| Option | Pros | Cons | Verdict |
|---|---|---|---|
| **Bevy** (latest stable, 0.19/0.20 line) | Full renderer (wgpu: Metal/Vulkan/DX12/WebGPU), built-in automatic instancing, custom instancing example, audio, UI, bloom, a low-power window mode, active development | Large dependency tree, slow first compile, API breaks about every 3 months, a busy loop by default | **Chosen** for rendering, windowing, audio and UI shell |
| **macroquad** | Tiny, fast compile, small WASM | No first-class 3D instancing. People pushing large 3D entity counts on it hit draw-call limits and had to add their own instancing. Less polish (no bloom pipeline etc.) | **Plan B** if Bevy's compile times or binary size become a problem |
| **Raw wgpu + winit** | Maximum control, smallest runtime | Lots of boilerplate (text, UI, audio, asset loading) | Not worth it for v1 |

**The critical architectural rule:** the game simulation lives in its own **pure-Rust crate (`swarm_sim`) with no Bevy dependency**. It stores units as **Structure-of-Arrays** in preallocated `Vec`s. Bevy only:
- reads input and passes it to the sim,
- runs `sim.tick()` on a fixed timestep,
- uploads one instance buffer per unit type to the GPU (**one draw call for all allies, one for all enemies**),
- plays sounds and effects based on an **event list** the sim produces each tick.

Why:
- Spawning and despawning thousands of ECS entities per second (gate multiplication!) churns archetype tables and costs CPU. SoA arrays with swap-remove are close to free.
- The sim can be **unit-tested, benchmarked and profiled headless** (no window). Claude Code can check it on its own.
- The renderer could later be swapped (e.g. macroquad or web) without touching gameplay.

### 1.3 Rendering approach: low-poly 3D with GPU instancing and vertex-shader animation
- Units: a ~60–150 triangle low-poly "stickman/blob" mesh. Flat/toon shading with vertex colors. No textures needed.
- **No skeletal animation.** Walking bob, waddle, squash-on-spawn and hit-flash are all done **in the vertex shader** from per-instance data (`anim_phase`, `spawn_time`, `flash`). Thousands of animated characters only become practical when you combine GPU instancing with shader- or texture-driven animation instead of per-character animators.
- Start with Bevy's **automatic instancing** (same `Handle<Mesh>` + `Handle<Material>`). If CPU profiling shows extraction cost per entity is too high, move to the **custom instancing** pattern from Bevy's `custom_shader_instancing` example. There, one entity owns a GPU buffer of per-instance data and everything is drawn in one call. **Plan for the custom path from the start** (see Phase 2), because the sim isn't ECS-based anyway.
- Draw-call budget: **< 30 per frame** in total.

### 1.4 Frame pacing and power (this is where "doesn't hog the CPU" is won)
- **VSync on** (`PresentMode::AutoVsync` / Fifo). Never ship with `AutoNoVsync`. Bevy's own low-power example turns vsync off on purpose so it can show max CPU/GPU use. That's the opposite of what we want.
- **Frame cap**: default to 60 FPS even on 120 Hz displays (option in settings: 30/60/display rate). Use `bevy_framepace` if it supports the pinned Bevy version, otherwise write a small sleep-based limiter.
- **Fixed simulation tick at 60 Hz** ("Fix Your Timestep" accumulator), with **render interpolation** between the previous and current positions. Cap catch-up at 4 ticks per frame so a slow frame can't spiral.
- `WinitSettings`:
  - In gameplay: `focused_mode: Continuous`, `unfocused_mode: reactive_low_power(…)` → **auto-pause** when the window loses focus.
  - In menus, pause screen, results screen: `desktop_app()`-style **reactive** mode. Only redraw on input, or send `RequestRedraw` while a UI tween is playing. This gives near-zero idle CPU.
- Try Bevy **single-threaded** (`default-features = false`, leave out `multi_threaded`) against multi-threaded and **measure**. For a small game, the thread-pool overhead can cost more than it gains. Keep whichever uses less total CPU at the same frame rate.

### 1.5 Platforms
- **Primary: macOS (Apple Silicon)**, the dev machine. Then Windows and Linux.
- **Stretch: Web (WASM + WebGL2/WebGPU)**. Keep the sim crate `no_std`-friendly-ish (no threads, no filesystem) so this stays possible.
- Mobile (Android/iOS) is out of scope for v1, but nothing in the architecture should block it.

---

## 2. Repository layout

```
swarm-siege/
├── Cargo.toml                  # workspace
├── PLAN.md                     # this file
├── CLAUDE.md                   # short rules for Claude Code (see §10)
├── crates/
│   ├── swarm_sim/              # PURE simulation. Deps: glam, fastrand (or oorandom), serde. NO bevy.
│   │   ├── src/
│   │   │   ├── lib.rs          # Sim struct, tick(), public API
│   │   │   ├── units.rs        # SoA unit storage (allies, enemies)
│   │   │   ├── grid.rs         # uniform spatial hash (counting-sort, no alloc)
│   │   │   ├── gates.rs        # gate ops, moving gates, crossing detection
│   │   │   ├── combat.rs       # ally↔enemy annihilation, champions, base damage
│   │   │   ├── weapons.rs      # cannon types, fire timers, heat, spread
│   │   │   ├── scoring.rs      # streaks, multipliers, frenzy meter
│   │   │   ├── level.rs        # LevelDef (serde), spawners, obstacles
│   │   │   └── events.rs       # SimEvent enum → consumed by presentation layer
│   │   ├── benches/sim_bench.rs   # criterion benchmarks
│   │   └── tests/              # deterministic gameplay tests
│   └── swarm_game/             # Bevy app (rendering, audio, input, UI, menus)
│       ├── src/
│       │   ├── main.rs
│       │   ├── app_state.rs    # Menu / Playing / Paused / Results
│       │   ├── sim_bridge.rs   # fixed tick, input → sim, interpolation buffers
│       │   ├── render/
│       │   │   ├── instancing.rs   # custom instanced pipeline for units + particles
│       │   │   ├── lane.rs         # lane, gates, bases, cannon meshes
│       │   │   └── camera.rs       # camera, shake, kick
│       │   ├── juice/          # shake, hitstop, popups, tweens, particles pool
│       │   ├── audio.rs        # SFX pools, voice limiting, pitch variation
│       │   ├── ui.rs           # HUD, counters, menus
│       │   ├── save.rs         # progression save (RON/JSON in app data dir)
│       │   └── perf_hud.rs     # F3 overlay: FPS, frame ms, sim ms, unit count, draw calls
│       └── assets/
│           ├── levels/*.ron
│           ├── shaders/*.wgsl
│           ├── sfx/*.ogg
│           └── meshes/*.glb   # or meshes generated procedurally in code
└── tools/
    └── level_check/            # CLI that loads every level and runs it headless with a bot
```

### Cargo profiles
```toml
[profile.dev]
opt-level = 1
[profile.dev.package."*"]
opt-level = 3          # deps optimized even in dev → playable debug builds

[profile.release]
lto = "thin"
codegen-units = 1
panic = "abort"
strip = true

[profile.dist]           # final shipping build
inherits = "release"
lto = "fat"
```
Bevy dependency: `default-features = false`, enabling only the feature collections we need (3D rendering, audio with ogg/vorbis, UI, text, winit window, PNG if used). **Claude Code: look up the exact feature names in `docs/cargo_features.md` for the pinned Bevy version. They were reorganized in 0.18/0.19.**

---

## 3. Simulation design (`swarm_sim`)

### 3.1 Coordinates
- The lane runs along **+Z** (cannon at z=0, enemy base at z=`lane_len`, e.g. 60.0). X is lateral (−`half_w`..+`half_w`, e.g. ±6.0). Units live on the ground plane (y is only visual).
- Units are circles with `radius` (ally 0.25, enemy 0.25, champion 0.8).

### 3.2 Unit storage (SoA, preallocated)
```rust
pub struct UnitPool {
    pub pos: Vec<Vec2>,        // x,z
    pub prev_pos: Vec<Vec2>,   // for render interpolation
    pub vel: Vec<Vec2>,
    pub hp: Vec<u16>,          // 1 for normal, N for champions/big enemies
    pub weight: Vec<u16>,      // how many "soldiers" this unit represents (LOD, see 3.6)
    pub kind: Vec<UnitKind>,   // u8 enum: Normal, Champion, Heavy, Big…
    pub gate_mask: Vec<u64>,   // bit i = already passed gate i (max 64 gates/level)
    pub spawn_tick: Vec<u32>,  // for spawn squash animation
    pub flash: Vec<u8>,        // hit-flash frames remaining
    pub alive: usize,          // live count; dead units are swap-removed
    capacity: usize,
}
```
- `with_capacity(MAX)` at level load. **No allocation during `tick()`.**
- Death = mark in a reusable `kill_list: Vec<u32>`, then a compaction pass with **swap-remove** at the end of the tick (sort kill_list descending first).
- Two pools: `allies`, `enemies`.

### 3.3 Tick order (fixed 60 Hz, `DT = 1/60`)
1. **Copy `pos → prev_pos`** (memcpy).
2. **Apply input**: cannon target X (smoothed), fire button state, weapon switch, champion release.
3. **Weapons**: advance fire timers and heat. Spawn projectiles as ally units at the cannon muzzle with weapon-specific velocity, spread and kind.
4. **Enemy spawners**: emit enemies according to the level's wave script.
5. **Steering / movement**:
   - Allies: forward speed along +Z, plus gentle lateral **separation** from neighbors (grid query), plus soft lane-wall clamp.
   - Enemies: same, along −Z.
   - Separation runs **only within the same team** and uses a cheap fixed-radius push (no full boids; alignment and cohesion aren't needed).
6. **Rebuild spatial grids** (one per team). See 3.4.
7. **Gate crossing** (allies only, optionally enemies for "enemy gates"). See 3.5.
8. **Combat**: for each ally, query the enemy grid in its 3×3 cells. The first overlap → both lose HP (min of the two). Kill whoever hits 0. Champions plow through and lose 1 HP per enemy. Each unit resolves at most once per tick per pair (use a `claimed` bitset on enemies).
9. **Obstacles**: walls (block), spinning blades / death zones (kill), push pads (impulse).
10. **Base damage**: allies past `lane_len − base_depth` deal `weight` damage to the base and are removed. Enemies past z=0 damage the player (or end the run).
11. **Scoring**: update streak timers, multipliers, frenzy meter.
12. **Compact** dead units.
13. **Emit events** into `events: Vec<SimEvent>` (cleared at the start of each tick, never reallocated).

### 3.4 Spatial hash grid (no allocations)
- Uniform grid over the lane. Cell size = 2 × max normal radius (0.5). Lane 12 × 60 → 24 × 120 = 2,880 cells.
- Build with **counting sort**: `cell_count[cells]` → prefix sum into `cell_start` → scatter unit indices into `cell_items[alive]`. Three linear passes, cache-friendly, and every buffer is reused.
- Champions (bigger radius) are inserted into all the cells they overlap, or kept in a small separate list that's checked brute force (there are only a few).
- This turns neighbor search from O(n²) into roughly O(n).

### 3.5 Gates
```rust
pub struct Gate {
    pub id: u8,                 // bit index in gate_mask
    pub z: f32,
    pub x_min: f32, pub x_max: f32,
    pub op: GateOp,             // Mul(u8) | Add(u16) | Sub(u16) | Div(u8) | Kill | Champion
    pub motion: GateMotion,     // Static | Slide{amp,speed,phase} | Toggle{period}
    pub hits_this_level: u32,   // for feedback/score
}
```
- **Crossing test:** `prev.z < gate.z && pos.z >= gate.z && x in [x_min, x_max] && gate_mask & bit == 0`.
- **On `Mul(k)`:** spawn `k−1` clones at the crossing point with a small random lateral offset (±0.3) and a slight forward stagger. Clones **inherit `gate_mask` with this gate's bit set**, so they don't trigger it again (this is the genre's standard rule).
- **On `Add(n)`:** spawn `n` units spread across the gate width, once per *crossing burst*. Cap per tick so a ×100 doesn't freeze anything (see 3.6).
- **On `Sub`/`Div`/`Kill`:** remove units (red gates).
- Gates are drawn translucent blue (good) or red (bad) with a big readable label.

### 3.6 Unit cap and "weight" LOD (keeps CPU bounded no matter how lucky the player gets)
- `MAX_ALLIES = 4096`, `MAX_ENEMIES = 2048` (tunable; benchmark it).
- When a spawn would go over the cap, **add to `weight` of the nearest existing ally** instead of spawning. Render that unit slightly bigger (scale = 1 + 0.15·log2(weight)) with a subtle glow.
- Combat with weighted units: a weight-W ally cancels up to W enemy weight before dying.
- The **HUD count shows total weight**, so the number keeps climbing and the satisfaction is kept, while the number of simulated bodies stays bounded.
- Also cap gate spawns at about 256 per tick. Anything over that becomes weight.

### 3.7 Determinism
- Seeded RNG (`fastrand::Rng::with_seed` or `oorandom`), and only `f32` math in a fixed order.
- The same seed + the same input log → the same result. This enables **replay tests** and a bot-driven `level_check` tool.

### 3.8 Events (sim → presentation)
```rust
pub enum SimEvent {
    Fired { weapon: WeaponKind, x: f32 },
    GatePassed { gate: u8, x: f32, z: f32, spawned: u16 },
    Clash { x: f32, z: f32, weight: u16 },          // ally/enemy annihilation
    ChampionLaunched { x: f32 },
    ChampionDied { x: f32, z: f32 },
    BaseHit { dmg: u32, base_hp_left: u32 },
    BaseDestroyed,
    PlayerHit { dmg: u32 },
    StreakUp { level: u8 },
    FrenzyReady, FrenzyStart, FrenzyEnd,
    Overheat,
    LevelWon { score: u64 }, LevelLost,
}
```
The presentation layer **aggregates** events per frame before reacting (e.g. 140 `Clash` events in one frame → one bigger sound + particles at a sample of the positions). Never play 140 sounds.

---

## 4. Gameplay content

### 4.1 Weapons
| Weapon | Fire rate | Projectile | Special | Feel notes |
|---|---|---|---|---|
| **Mob Cannon** (default) | 8/s | 1 normal unit | — | Soft "thup", small recoil |
| **Gatling** | 25/s while held, spins up over 0.5 s | 1 unit, ±6° random spread | **Heat**: overheats after 4 s of firing → 1.5 s lockout. Spin-up/down audio | Barrel spins, brass-like particle flicks, rising pitch |
| **Shotgun** | 2/s | 5 units in a 30° fan | Great with wide gates | Big kick, camera punch |
| **Heavy Cannon** | 0.7/s | 1 **Heavy** unit (hp 12, radius 0.5) | Splash on death: kills enemies in r=1.5 | Deep boom, short hitstop on impact |
| **Champion** (from frenzy meter) | On demand when charged | 1 Champion (hp 40, radius 0.8, slow) | Passes through gates *and multiplies by spawning normal units* (gate ×3 → champ + 2 normal) | Slow-mo 0.15 s on launch, ground-shake footsteps |

### 4.2 Score and multipliers
- **Base score**: +1 per enemy weight killed, +10 per base damage, +5 per gate unit spawned.
- **Streak multiplier**: kills within 0.6 s of each other build a streak → ×1, ×1.5, ×2, ×3, ×5 at thresholds (10/30/80/200 kills). It decays if there are no kills for 1.2 s. A large on-screen badge pulses on each tier-up.
- **Gate combo**: a unit that passes 2+ multiplier gates in one run gets a "COMBO ×N" popup and bonus score.
- **Frenzy meter**: fills by kills and gate passes. When full: release a Champion **or** trigger *Overdrive* (5 s: fire rate ×2, Gatling with no overheat, units glow).
- **End-of-level multiplier bar**: after the base falls, a needle swings across a ×1 ×2 ×3 ×5 ×3 ×2 ×1 bar. Click to stop it. It multiplies the coins earned. (Classic hyper-casual payoff. Pure presentation, zero sim cost.)

### 4.3 Enemies and level elements
- Enemy types: Normal, **Big** (hp 8, slower), **Rusher** (fast, hp 1), **Shield wall** (stationary row, hp 3 each).
- Level elements: static/sliding/toggling gates, walls, spinning blades (kill zone), speed pads, a **moving enemy base** (late levels), multi-stage lanes (the cannon advances after a base is cleared, like the genre's push-forward structure).

### 4.4 Level data (RON)
```ron
LevelDef(
  name: "1-3 Double Trouble",
  lane_len: 60.0, half_w: 6.0, seed: 1337,
  base_hp: 300,
  gates: [
    (z: 15.0, x_min: -6.0, x_max: -0.5, op: Mul(2), motion: Static),
    (z: 15.0, x_min:  0.5, x_max:  6.0, op: Add(5), motion: Static),
    (z: 30.0, x_min: -3.0, x_max:  3.0, op: Mul(3), motion: Slide(amp: 2.5, speed: 0.8, phase: 0.0)),
  ],
  obstacles: [ Blade(x: 3.0, z: 40.0, r: 1.2, rpm: 40) ],
  waves: [
    (at: 2.0,  kind: Normal, count: 20, rate: 8.0, x_spread: 4.0),
    (at: 10.0, kind: Big,    count: 3,  rate: 1.0, x_spread: 2.0),
  ],
  par_score: 2500,
)
```
Ship **20 hand-made levels** in v1, ramping from 1 gate/no enemies (tutorial) to multi-stage levels with moving bases.

### 4.5 Meta progression (light)
- Coins from levels → upgrades: fire rate, unit HP, starting multiplier gate, frenzy charge speed, weapon unlocks (Shotgun at level 4, Gatling at 7, Heavy at 10).
- Save file: RON in the OS app-data dir (`directories` crate). Written only on level end and in settings, never per frame.

---

## 5. Juice spec ("as satisfying as Mob Control")

A satisfying hit is usually several small responses firing together. Each event below lists its **layered feedback**. All of it is presentation-only and driven by `SimEvent`s.

| Event | Visual | Motion | Audio | UI |
|---|---|---|---|---|
| **Fire** | Muzzle flash sprite (2 frames), smoke puff | Cannon squash 0.9→1.05 over 80 ms, recoil back 0.15 units, camera kick 0.02 | "thup" with ±8% pitch random, **max 12 voices/s** | — |
| **Gate passed (×N)** | Gate flashes white then its color, ring ripple, clones **pop in** with a scale 0→1.2→1 overshoot | Gate wobbles (spring) | Bright "bling", **pitch rises with N** (×2 low, ×5 high), rate-limited per gate | Floating "+12" / "×3" text pops above the gate, rises, fades |
| **Unit count change** | — | — | — | Big counter **rolls** to the new value (tweened digits), pulses scale on big jumps |
| **Clash (ally vs enemy)** | Small poof particles in both team colors (sampled, ≤64 per frame), brief hit-flash on survivors | Tiny knockback on nearby units | Soft "pop", **aggregated**: one sound per frame with volume ∝ log(count) | Streak counter ticks |
| **Streak tier up** | Screen-edge color pulse | — | Rising arpeggio note (tier = pitch step) | Badge "×2!" slams in with overshoot + shake |
| **Champion launch** | Ground dust ring, glow trail | **Slow-mo 0.15 s** (time scale 0.3), then snap back | Heavy whoosh + bass hit | Frenzy bar empties with a sweep |
| **Heavy impact / splash** | Shockwave ring decal, debris | **Hitstop 50 ms**, screen shake 0.25 amplitude, 0.2 s | Boom with a low-pass tail | — |
| **Base hit** | Base flashes, cracks (3 damage states), chunks fly | Base squash, small shake | Thud, rate-limited | Base HP bar drains with a delayed "ghost" bar |
| **Base destroyed** | Big explosion, confetti burst (instanced, 500 particles) | Hitstop 120 ms, then slow-mo 0.5 s, camera push-in | Explosion + victory sting | Score tally counts up, end-multiplier bar appears |
| **Overheat** (Gatling) | Barrel glows red, steam | — | Hiss | Heat bar flashes |

### Juice implementation rules
- **Screen shake**: trauma-based (`trauma ∈ [0,1]`, shake = trauma², decays 1.5/s), using smooth noise and not raw random. Always add a **setting to reduce or turn off shake and flashes** (accessibility).
- **Hitstop**: freeze sim ticks (not rendering) for N ms. Particles and UI keep animating.
- **Particles**: one fixed-size pool (`MAX_PARTICLES = 4096`), simulated in plain Rust SoA, rendered through the **same instancing pipeline** as units (different mesh: a quad or tiny icosphere). No particle plugin needed.
- **Tweens**: a tiny in-house easing library (`ease_out_back`, `ease_out_elastic`, `ease_out_cubic`). No allocation per tween (fixed slot arrays).
- **Audio**: preload all SFX. Each SFX has a **voice limit** and **min-interval**. Random pitch ±5–10% on repeating sounds so they never sound machine-gunned. Layer crowd-noise loops whose volume follows the live ally count (3 loops: small / medium / huge crowd, crossfaded).
- **Color**: saturated team colors (allies cyan/blue, enemies red/orange), a bright lane and clear contrast. Gates use additive translucency plus a thick outline.
- **Camera**: angled perspective (~50°) behind the cannon, slight lag-follow on cannon X (10%), FOV punch on Champion and Overdrive.

---

## 6. Rendering details (`swarm_game/render`)

### 6.1 Per-instance data (one draw per unit mesh type)
```rust
#[repr(C)] #[derive(Pod, Zeroable, Clone, Copy)]
struct UnitInstance {
    pos_yaw: [f32; 4],    // x, y(=0), z, yaw
    scale_flash: [f32; 4],// scale, flash(0..1), spawn_age, anim_phase
    color: [f32; 4],      // team tint (or packed u32 if we need bytes)
}   // 48 bytes. 4096 allies + 2048 enemies ≈ 288 KB/frame upload. Trivial.
```
- Each frame: interpolate `prev_pos → pos` by `alpha` while **filling one preallocated `Vec<UnitInstance>`** per pool, then `queue.write_buffer` into a GPU buffer sized for `MAX` (never recreated).
- Vertex shader: world transform from `pos_yaw` + `scale`, walk bob `sin(time*10 + phase)*0.05` on y, lean forward, spawn squash from `spawn_age`, mix toward white by `flash`.
- Fragment shader: flat Lambert + rim light + vertex color. Unlit-ish, so it's cheap on any GPU.
- Optional: **bloom** on the emissive bits (gates, champion glow, muzzle flash). Benchmark its GPU cost and keep a toggle.

### 6.2 Everything else
- Lane, gates, bases, cannon: a few normal Bevy meshes (< 50 entities total). Gate labels: Bevy `Text2d`/world-space text, or a small number-sprite atlas (cheaper and crisper).
- HUD: Bevy UI. Update text **only when the value changes** (change detection).
- MSAA 4x (cheap on Apple GPUs). Keep shadows **off** or use one cheap blob shadow per unit, baked into the instanced mesh as a dark quad under its feet (no shadow maps).

---

## 7. Performance budget and how we prove it

### Targets (Mac mini Apple Silicon, release build, 1080p, 60 FPS cap)
| Scenario | Target |
|---|---|
| `sim.tick()` with 4,096 allies + 2,048 enemies (headless criterion bench) | **< 1.0 ms** |
| Main-thread CPU frame time, same scene | **< 4 ms** |
| Whole-process CPU, heavy scene at 60 FPS | **< 25% of one core** (aim lower) |
| Process CPU in main menu / paused / unfocused | **≈ 0–2%** |
| Resident memory (RSS) | **< 200 MB** |
| Allocations per frame during gameplay (after warm-up) | **0 in the sim; single digits in total** |
| Draw calls | **< 30** |

These are targets to measure against, not promises. If one is missed, profile before changing the design.

### Tooling (Claude Code should set these up in Phase 0/1)
- `perf_hud` overlay (F3): FPS, frame ms, sim ms (measured with `Instant`), ally/enemy count, total weight, particle count, draw calls if available.
- `cargo bench -p swarm_sim` (criterion): `tick_empty`, `tick_1k`, `tick_4k_vs_2k`, `grid_rebuild_6k`, `gate_burst_x10`.
- An allocation counter in tests: a custom `#[global_allocator]` wrapper (or the `dhat` crate) asserting **zero allocations across 600 ticks** after warm-up.
- Tracy integration through Bevy's `trace_tracy` feature for frame profiling. Also `cargo flamegraph` / Instruments (Time Profiler) on macOS.
- A **stress level** (`levels/stress.ron`): auto-fire, ×5 gates in a row, 2,000 enemies. Run it for 60 s and log average/max frame time and CPU% (`ps -o %cpu,rss -p <pid>` sampled once per second by a script in `tools/`).

### Performance rules (put these in CLAUDE.md)
1. No `Vec::new()`, `collect()`, `Box`, `String` formatting or `HashMap` inserts inside `tick()` or per-frame render prep. Preallocate and `clear()`.
2. No ECS entity per unit or per particle.
3. No per-unit `dyn` trait objects. Branch on a `u8` kind.
4. Iterate arrays linearly. Keep hot fields together (positions are separate from cold data like `spawn_tick`).
5. Update UI text only on change.
6. VSync on, frame cap on, auto-pause on focus loss, reactive mode in menus.
7. Every performance claim needs a benchmark or profile number next to it in the PR/commit message.

---

## 8. Build phases (each ends with acceptance checks)

### Phase 0 — Skeleton (½ day)
- Workspace, two crates, Cargo profiles, Bevy pinned to the latest stable with trimmed features.
- Window with vsync and 60 FPS cap, reactive mode on a placeholder menu, auto-pause on unfocus.
- `perf_hud` showing FPS and frame ms.
- **Accept:** release build runs. Main menu uses ≈0–2% CPU in Activity Monitor. The window can be resized and minimized without CPU spikes.

### Phase 1 — Headless simulation core (1–2 days)
- `UnitPool`, grid, movement, separation, gates (Mul/Add/Sub/Div), combat, base damage, unit cap + weight, events, seeded RNG.
- Unit tests: gate ×3 turns 1 unit into 3; clones don't re-trigger the same gate; ally/enemy 1:1 annihilation; weight absorption at the cap; base HP reaches 0 → `BaseDestroyed`; determinism (same seed and inputs → same final hash).
- Criterion benches + the zero-allocation test.
- **Accept:** all tests pass and `tick_4k_vs_2k` is under 1 ms.

### Phase 2 — Rendering the sim (1–2 days)
- Custom instanced pipeline for units (start from Bevy's `custom_shader_instancing` example for the pinned version). Lane, gate, base and cannon meshes. Camera.
- Fixed-tick bridge with interpolation. Vertex-shader walk animation and team colors.
- **Accept:** stress level shows 6,000 units at a steady 60 FPS. Draw calls < 30. Movement looks smooth at 60 and 120 Hz.

### Phase 3 — Core game loop (1–2 days)
- Input (mouse drag/hold to slide and fire, keyboard A/D + Space as an alternative). Mob Cannon. Enemy waves. Win/lose. Results screen. Level loading from RON. 5 tutorial levels.
- **Accept:** levels 1–5 can be played start to finish, and `tools/level_check` (bot plays every level headless) runs green.

### Phase 4 — Juice pass (2–3 days) ⟵ *the phase that makes or breaks "satisfying"*
- Everything in §5: popups, rolling counter, shake, hitstop, slow-mo, particle pool, audio with voice limits, gate flashes, base damage states, victory sequence. Settings for shake and flash.
- **Accept:** side-by-side screen recording compared against a Mob Control gameplay video. Every row of the §5 table is visibly and audibly present. Frame budget still met on the stress level.

### Phase 5 — Weapons, champion, multipliers (1–2 days)
- Gatling (spin-up, heat), Shotgun, Heavy (splash), weapon switch UI (1–4 keys / scroll). Frenzy meter, Champion, Overdrive. Streak multiplier, gate combo, end-of-level multiplier bar.
- **Accept:** tests for heat/overheat timing, Heavy splash radius, champion gate behavior, streak decay. Bench still under 1 ms.

### Phase 6 — Content and progression (2–3 days)
- 20 levels, enemy types, obstacles (blades, walls, pads, sliding/toggling gates, multi-stage lanes), coins, upgrades, unlocks, save file.
- **Accept:** a fresh save can progress from level 1 to 20. Difficulty curve reviewed by playing. `level_check` green for all levels.

### Phase 7 — Optimization and ship (1–2 days)
- Profile with Tracy/Instruments on the stress level and the 3 heaviest real levels. Try single- vs multi-threaded Bevy and keep the better one.
- `dist` profile builds for macOS (universal or arm64 `.app`), Windows, Linux. Report binary size.
- Optional: WASM build (WebGL2) with a small HTML shell.
- **Accept:** every target in §7 is met and written into `PERF.md` with numbers.

---

## 9. Risks and mitigations
| Risk | Mitigation |
|---|---|
| Bevy API changes between versions break examples Claude Code knows | Pin an exact version. Before writing render code, read that version's `custom_shader_instancing` and `low_power` examples from docs.rs/GitHub at the matching tag |
| Bevy compile times slow down iteration | Dynamic linking in dev (`bevy/dynamic_linking`), `opt-level=3` for deps only, a fast linker (lld/mold; Apple's default linker is fine on recent macOS) |
| Gate ×N explosions blow the CPU budget | Unit cap + weight LOD (§3.6) + per-tick spawn cap |
| Audio spam (hundreds of pops) | Event aggregation + voice limits + min-intervals |
| "Not satisfying enough" | Phase 4 has its own acceptance against reference footage. Tune numbers (timings, overshoot, pitch) in a `juice.ron` file that is hot-reloaded in dev builds |
| Bevy's default multithreaded busy-wait inflates CPU% | Measure single-threaded; reactive/low-power modes outside gameplay; vsync + cap |

---

## 10. `CLAUDE.md` (create this file in the repo root)

```markdown
# Rules for working in this repo
- Read PLAN.md before starting. Work one phase at a time; stop at each phase's acceptance checks and report results with numbers.
- swarm_sim must never depend on bevy. Keep it deterministic (seeded RNG, fixed DT).
- Hot paths (sim tick, per-frame render prep) must not allocate. Preallocate; clear() and reuse.
- One draw call per unit/particle mesh type via the custom instancing pipeline. No ECS entity per unit or particle.
- VSync on, 60 FPS cap default, auto-pause on focus loss, reactive update mode outside gameplay.
- Bevy is pinned to an exact version. Check that version's examples/docs before using any Bevy API; don't rely on memory of older APIs.
- After changing sim code: cargo test -p swarm_sim && cargo bench -p swarm_sim -- --quick. Include the bench numbers in your summary.
- Gameplay tuning numbers live in RON files (levels/*.ron, juice.ron, weapons.ron), not hard-coded.
```

---

## 11. Decisions for the owner (defaults chosen; change if you want)
1. **Platform:** desktop first (macOS → Windows/Linux), web later. *Default: yes.*
2. **Look:** low-poly 3D toon. (Alternative: top-down 2D sprites, which would be even lighter but less like the original.) *Default: 3D.*
3. **Input:** mouse drag + hold-to-fire, keyboard alternative. *Default: yes.*
4. **Art/audio sources:** procedural meshes + free CC0 SFX (e.g. Kenney packs) for v1. *Default: yes.*
5. **Name:** "Swarm Siege" is a placeholder. Check it isn't taken before publishing.
