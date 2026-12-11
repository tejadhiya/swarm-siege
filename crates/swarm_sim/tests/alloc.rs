//! Zero-allocation check (PLAN.md §7): after warm-up, 600 ticks of a busy
//! level must not touch the heap.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Counting;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

use swarm_sim::*;

#[test]
fn six_hundred_ticks_allocate_nothing() {
    let level = LevelDef::from_ron(include_str!("../../../data/levels/stress.ron")).unwrap();
    let mut sim = Sim::with_level(&level, &Tuning::builtin(), &Weapons::builtin());
    let mut input = Input {
        target_x: 0.0,
        fire: true,
        weapon: Some(WeaponKind::Gatling),
    };
    // Warm-up: fill the pools, hit the caps.
    for t in 0..120 {
        input.target_x = (t as f32 * 0.05).sin() * 5.0;
        sim.set_input(input);
        sim.tick();
        input.weapon = None;
    }
    let mut peak_allies = 0;
    let mut gate_events = 0;
    COUNTING.store(true, Ordering::SeqCst);
    for t in 0..600 {
        input.target_x = (t as f32 * 0.05).sin() * 5.0;
        input.weapon = match t {
            200 => Some(WeaponKind::Shotgun),
            400 => Some(WeaponKind::HeavyCannon),
            _ => None,
        };
        sim.set_input(input);
        sim.tick();
        peak_allies = peak_allies.max(sim.allies().len());
        gate_events += sim
            .events()
            .iter()
            .filter(|e| matches!(e, SimEvent::GatePassed { .. }))
            .count();
    }
    COUNTING.store(false, Ordering::SeqCst);
    let allocs = ALLOCS.load(Ordering::SeqCst);
    assert!(gate_events > 0, "the run should exercise gates");
    assert!(
        peak_allies > 1000,
        "the run should be busy (peak {peak_allies})"
    );
    assert_eq!(allocs, 0, "tick() allocated {allocs} times in 600 ticks");
}
