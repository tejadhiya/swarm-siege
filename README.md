# Swarm Siege

[![CI](../../actions/workflows/ci.yml/badge.svg)](../../actions/workflows/ci.yml)

A desktop arcade game (working title) about firing a swarm of units up a lane, multiplying
them through gates and overwhelming the enemy base. Built in Rust, with a headless
data-oriented simulation and a Bevy front end, and designed to stay light on CPU and RAM.

**Status:** Phase 0 (Bevy shell) and Phase 1 (headless sim) done. The design and the phase-by-phase build plan are in [PLAN.md](PLAN.md).
Rules for AI-assisted work in this repo are in [CLAUDE.md](CLAUDE.md).

## Layout

| Path | What it is |
|---|---|
| `crates/swarm_sim` | Pure, deterministic simulation. No Bevy. Tests and criterion benches. |
| `crates/swarm_game` | The game binary (`swarm-siege`), Bevy 0.20.1. F3 toggles the perf HUD. |

## Building

Rust is pinned in `rust-toolchain.toml` (currently 1.100.1; Bevy 0.20.1 needs at least 1.97.1).
Install Rust with [rustup](https://rustup.rs), not Homebrew's `rust` package: rustup reads that
file and installs the right compiler automatically on the first `cargo` command in this repo.
If you get "rustc X is not supported", run `rustup update` or check `rustc --version` inside the repo.

```sh
cargo run -p swarm_game                         # dev build
cargo test --workspace                          # tests
cargo bench -p swarm_sim -- --quick             # sim benchmarks
cargo build --profile dist -p swarm_game        # shipping build
```

On Linux, Bevy needs: `sudo apt-get install pkg-config libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev`.
At runtime it also needs `libxkbcommon-x11-0` (most desktops already have it).

## Measuring CPU and memory

```sh
tools/measure.sh   # pulls, builds, runs the game hands-free, prints CPU/RSS for menu, playing, paused
```

Keep the game window visible and focused while it runs (about 1 minute).

## CI/CD

- **CI** (`.github/workflows/ci.yml`) runs on every push to `main` and every PR: rustfmt, then
  clippy (`-D warnings`) and tests on Linux, macOS and Windows, plus a quick `swarm_sim` bench
  whose numbers land in the run summary.
- **Release** (`.github/workflows/release.yml`) runs when you push a `v*` tag. It builds
  `dist`-profile binaries for macOS (Apple Silicon), Windows (x64) and Linux (x64) and
  attaches them, with SHA-256 checksums, to a GitHub Release:

  ```sh
  git tag v0.1.0 && git push origin v0.1.0
  ```
