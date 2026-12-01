# NEAT Xianxia

NEAT Xianxia is a playable settlement simulation where people with evolving neural networks compete for finite resources, form families, take jobs and build trading towns. Rust runs the world. A Godot observatory lets you follow a villager, inspect their choices and watch the economy develop.

The native game and earlier browser experiments are included here. For a first contribution, pick a reproducible scenario in the simulation, interface, visuals or world generation. [Contributor guide](CONTRIBUTING.md) · [Open issues](https://github.com/dashingstag/NEAT-XianXia/issues) · [Windows verification](https://github.com/dashingstag/NEAT-XianXia/actions/workflows/verify.yml)

## Run from source

Use Python 3.11 or later, Rust/Cargo 1.99.1, Godot 4.6.3 standard and Node 24 for the labs. On Windows the Rust MSVC target needs Visual Studio C++ Build Tools. Put Godot on PATH as `godot` or set `GODOT_BIN` to the full executable path. The first Cargo build fetches the locked dependencies. For offline builds, point `CARGO_HOME` to a populated cache and set `CARGO_NET_OFFLINE=true`.

```text
python tools/dev.py doctor
python tools/dev.py play
python testing/run.py test all
```

The launcher opens a paused world or resumes the last explicitly saved world. Use **Run** to start and **Save** before closing the viewer. See [player and release instructions](docs/PLAY.md).

On Windows, double-click [launch-frontier.bat](launch-frontier.bat) for a fresh Frontier X4 game or [launch-new-game.bat](launch-new-game.bat) for a fresh Classic game. The launcher prints its profile path under the run's evidence folder. Each launch can run alongside other instances and has its own save. Set `XIANXIA_PYTHON` to a Python 3.11+ executable if you need a specific interpreter.

The viewer shows the latest merged PR and the running commit in its header and window title. Builds made from a modified checkout also show “local changes”.

## Find your area

| Directory | Responsibility |
|---|---|
| sim/crates/neat-core | Semantic `SensorId(u16)` neural genomes, mutation, crossover and compiled inference |
| sim/crates/sim-catalog | Data-driven `world/catalog.json` loader (goods, species + unknown fallback, terrains, actions, settlement rules) |
| sim/crates/sim-core | Owned subsystem tables (`Agents`, `Economy`, `Ecology`, `WorldMap`, `SpatialGrid`, `EventQueue`), two-stage NEAT decisions, and single-owner `Ledger` with reservations |
| sim/crates/sim-save | `XXV2` zstd-compressed named versioned chunk container (forward-compatible with future chunks) |
| sim/crates/sim-wire | 3-lane `XNC2`/`XNV2` wire protocol (Catalog + MapLayers, viewport-culled `u16` entity stream, on-demand RPCs) |
| sim/crates/sim-runner | Loopback TCP server (`serve`), `verify`, `bench`, and `soak` CLI |
| viewer | Modular Godot v2 observatory (`net/sim_client.gd`, `state/world_store.gd`, `render/map_renderer.gd`, `ui/*`) |
| world | `catalog.json` (single source of truth) and `scenarios.toml` |
| contracts | v2 3-lane wire and `XXV2` save compatibility contract |
| labs | Archived v1 implementation (`labs/legacy-v1/`) plus runnable browser and simulation experiments |
| tools and .github/workflows | Shared local entry point, `rustfmt` + v2 protocol checks, and Windows CI |
| skills | Project-owned workflows, with discovery copies for supported agent clients |

See [docs/V2_ARCHITECTURE_PLAN.md](docs/V2_ARCHITECTURE_PLAN.md) for the full v2 milestone plan (M0–M6) and GitHub issue mapping.

## Check a change

Use the [testing guide](testing/README.md) for the current verification commands, suite coverage, benchmarks, replay and queued runs. Viewer frame time requires a separate graphics run.

Every command prints its own evidence directory under `.work/`. Override with `XIANXIA_RUNS`. Build artifacts follow Cargo's normal target-directory settings. See [agent instructions](AGENTS.md), [compatibility contract](contracts/README.md), and the [historical import handoff](docs/HANDOFF.md). Earlier plans and prototype notes in docs are historical context.

Add `--background` to a test, benchmark, or simulation soak to get your
terminal back while it runs.

```text
python testing/run.py test all --background
python tools/dev.py soak --map x4 --seeds 5 --steps 5475000 --background
```

The launcher copies the current source, including local edits in the tested
directories, before returning. The detached job uses its own build output,
ports, and checkpoints. Keep working in the original checkout. The launcher
prints the run directory with `run.log` and the final `result.json`. A soak
also writes progress to `soak.log` and the simulation report to `soak.json`.

For runs that should start in order, use the verification queue.

```text
python tools/dev.py queue add test all
python tools/dev.py queue add soak --map x4 --seeds 5 --steps 5475000
python tools/dev.py queue list
python tools/dev.py queue edit 2 soak --map x4 --seed 77 --seeds 3 --steps 300000
```

Use the job ID printed by `queue add` or `queue list` when editing a pending
job. The queue takes a fresh source snapshot as each job starts. This lets
you revise a pending job and edit the checkout while the active job uses
its own snapshot. The queue continues after failures and prints the
evidence path for each started or completed job.

## License

The project uses the [MIT license](LICENSE). Bundled Awesome Copilot resources retain their [upstream license and attribution](third_party/awesome-copilot/PROVENANCE.md).

## Decision and terrain experiments

Run the decision audit from the repository root with `cargo run --release --locked --manifest-path sim/Cargo.toml -p sim-core --example candidate_audit -- fixtures/bank-v12.snapshot`. Each output row describes a six-game-hour window and compares the observed parallel run with an unobserved serial continuation. Sampling alternates between the whole scheduled cohort and people within 120 world units of a market. Count reaching the root candidate limit separately from losing an offer. Domain-specific preselection happens earlier. Retail probes count staffed and stocked shop-ticks, buyer affordability and carrying capacity, restocking opportunities, admitted actions, and completed sales. The mature fixture also runs owner-only samples and separate stock-only, opening-only and combined controls. [Retail availability findings](docs/RETAIL_AVAILABILITY.md)

For a synthetic world with a moved hill, run `cargo run --release --locked --manifest-path sim/Cargo.toml -p sim-runner -- verify --agents 256 --steps 10 --hill-file world/shifted-hill.json --checkpoint .work/shifted/world.snapshot`. Set XIANXIA_PLAYER_DIR to that separate profile directory and use the normal play launcher to view it. Terrain is initialized before forest and farm placement and travels with the checkpoint.
