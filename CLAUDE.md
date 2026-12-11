# Rules for working in this repo
- Read PLAN.md before starting. Work one phase at a time; stop at each phase's acceptance checks and report results with numbers.
- swarm_sim must never depend on bevy. Keep it deterministic (seeded RNG, fixed DT).
- Hot paths (sim tick, per-frame render prep) must not allocate. Preallocate; clear() and reuse.
- One draw call per unit/particle mesh type via the custom instancing pipeline. No ECS entity per unit or particle.
- VSync on, 60 FPS cap default, auto-pause on focus loss, reactive update mode outside gameplay.
- Bevy is pinned to an exact version. Check that version's examples/docs before using any Bevy API; don't rely on memory of older APIs.
- After changing sim code: cargo test -p swarm_sim && cargo bench -p swarm_sim -- --quick. Include the bench numbers in your summary.
- Gameplay tuning numbers live in RON files (levels/*.ron, juice.ron, weapons.ron), not hard-coded.
- Single core only: the game runs on one thread. Never enable Bevy's `multi_threaded` feature, and don't spawn worker threads or use rayon/thread pools in swarm_sim or swarm_game (tests, tools and the SWARM_BENCH wake-up helper thread may). Pipelined rendering is off with it.
