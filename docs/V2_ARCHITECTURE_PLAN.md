# NEAT Xianxia v2 Architecture & Milestone Plan

## Why v2

The original v1 codebase (now archived in `labs/legacy-v1/`) proved the core vision: an authoritative Rust settlement simulation with evolving NEAT neural networks, deterministic replay, integer-accounted conservation, and a Godot 4 observatory.

However, scaling toward x25/x100 procedural worlds, wildlife/hunting, Adventurer Guilds (#60), Countries & Diplomacy (#62), and Qi/Cultivation hit six structural bottlenecks in v1:

1. **Monolithic `World` god-struct** (`4.6k` lines in `sim-core/src/lib.rs`, every domain doing `impl World` with `&mut self`).
2. **Positional `postcard` saves (`XXSAVE34`)** requiring 2.2k lines of frozen legacy twins on every field addition.
3. **Flat `Action` enum (69+ variants overflowing a 6-bit wire cap)**, fixed `INPUTS = 52` (sensor additions renumber hidden nodes), and a **64-candidate enumeration cap** in `offer()` that starves later domains.
4. **Hardcoded magic ints** (`PRODUCTS`, `species: u8`, urban promotion thresholds) hand-mirrored between Rust and GDScript (#99, #100).
5. **Monolithic 100 ms `XNS1` snapshots** (4 MiB ceiling) and 1k-line procedural Godot scripts (`main.gd`, `field.gd`).
6. **Linear scans** over agents/markets in hot loops instead of a shared chunk-aligned spatial index.

## What v2 Preserves

- Authoritative Rust simulation with deterministic `Rng`, parallel Rayon evaluation over an immutable view, and deterministic ordered application.
- Integer-accounted resource and coin conservation (`Ledger`) with single-owner write APIs and idempotent reservations.
- Column-oriented SoA `Agents` for hot per-tick loops and allocation-free compiled NEAT inference.
- Godot 4.6 as a thin, decoupled observatory with committed Xianxia textures and procedural fallbacks for runtime-discovered content.
- Isolated loopback port-0 server launches, atomic readiness files, replay digests, and multi-seed soaks.

## Target Crate & Module Layout

```text
sim/
  Cargo.toml               # Rust workspace (rustfmt-enforced in CI, #101)
  crates/
    neat-core/             # Sparse semantic SensorId(u16), compiled feed-forward inference, Rng
    sim-catalog/           # Data-driven Catalog loaded from world/catalog.json (goods, species, actions, rules)
    sim-core/              # Owned subsystem tables + SpatialGrid + EventQueue + two-stage NEAT + Ledger
    sim-save/              # XXV2 zstd chunked container (named versioned chunks, storage DTOs)
    sim-wire/              # 3-lane protocol: Catalog/MapLayers, XNV2 viewport-culled binary stream, RPCs
    sim-runner/            # CLI (serve, verify, bench, soak) + 3-lane TCP server
world/
  catalog.json             # Single source of truth for goods, species, terrains, actions, thresholds (#99, #100)
  scenarios.toml           # Named launch & benchmark scenarios
viewer/
  net/sim_client.gd        # TCP framing, XNV2 binary decode, typed signals
  state/world_store.gd     # Catalog, map layers, entity buffers, selection & RPC cache
  render/                  # map_renderer.gd, terrain_layer.gd, entity_layer.gd, minimap.gd
  ui/                      # hud.gd, inspector_panel.gd, economy_panel.gd
  assets/parked/           # Committed Xianxia textures + procedural fallbacks
  bench/                   # Headless fixture & live connection verification scripts
```

## Open GitHub Issues Mapping

| Issue | Summary | How v2 Resolves It | Milestone |
|---|---|---|---|
| **#104** | Avoid rerunning landscape tests in `test all` | `tools/dev.py` runs each suite once with zero duplicate test invocations. | M2 |
| **#103** | Add tests for `path-network-lab` route integration | Preserve `labs/` and keep `test labs` covering all Node lab test suites; add route integration test in M3/lab cleanup. | M2 / M3 |
| **#101** | CI does not enforce `rustfmt`; workspace formatting drift | `cargo fmt --all -- --check` enforced in `tools/dev.py` and `.github/workflows/verify.yml` from day 1. | M1 / M2 |
| **#100** | Unknown wildlife species fallback contradicts documented behavior | `Catalog` defines species + explicit procedural fallback color/shape; unknown IDs resolve deterministically through the fallback spec. | M1 / M2 |
| **#99** | Town promotion requirement duplicated in sim and viewer text | Town promotion thresholds live once in `world/catalog.json` (`rules.settlement_tiers`) and ship to Godot in the `Catalog` handshake. | M1 / M2 |
| **#60** | Adventurer Guild implementation plan | Semantic `SensorId(u16)` (no genome migration for traits/guild sensors), two-stage NEAT (no 64-cap starvation), `Ledger` reservations for rations/escrow, optional `guild.v1` save chunk. | M4 |
| **#62** | Country formation, diplomacy, and armies | `u16` action IDs (no 6-bit wire cap), `Ledger` reservations for militia pay/supplies, independent `countries` subsystem + optional `countries.v1` save chunk. | M4 / M5 |
| **#48** | Teacher-aligned opportunities in aspiration fixture | Data-driven aspiration/education rules + synthetic deterministic fixture generator in `sim-core` examples/tests. | M3 |

## Milestones

### M0 — Archive v1 & Scaffold v2 (Implemented)
- Move v1 `sim/`, `viewer/`, `fixtures/`, `teardown/` into `labs/legacy-v1/` with a runnable README.
- Retain `viewer/assets/parked/` for v2 rendering with procedural fallback.
- Document this architecture and milestone plan in `docs/V2_ARCHITECTURE_PLAN.md`.

### M1 — v2 Core Engine (Implemented)
- `neat-core`: Semantic `SensorId(u16)` decoupled from hidden node IDs (high-bit/separate namespace), compiled allocation-free inference, mutation/crossover, deterministic `Rng`.
- `sim-catalog`: Load `world/catalog.json` defining goods, weights, mint values, species (with procedural fallback specs, #100), terrains, action families & actions (`u16`), and settlement tier promotion rules (#99).
- `sim-core`:
  - Owned subsystem tables (`Clock`, `WorldMap`, `SpatialGrid`, `Agents`, `Economy`/`Ledger` with `Reservation` primitive, `Ecology`, `Urban`, `Social`, `EventQueue`).
  - Explicit tick phase pipeline: `regen_and_vitals` -> `spatial_sync` -> `parallel_decide` -> `ordered_apply` -> `resolve_events` -> `economy_and_urban` -> `ecology_step`.
  - Two-stage NEAT decision engine: Stage 1 scores action families; Stage 2 runs a deterministic spatial target picker within top families (no 64-candidate starvation).
  - Integer-conserved `Ledger` (`initial + renewed + transformed_in == stock + consumed + construction + transformed_out + reserved`) verified on every test.
- `sim-save`: `XXV2` zstd-compressed chunked archive (`meta.v1`, `map.v1`, `agents.v1`, `economy.v1`, `ecology.v1`, `urban.v1`, `social.v1`) with storage DTOs, exact replay determinism, and unknown-chunk tolerance.
- **Exit**: `cargo fmt --all -- --check` and `cargo test --workspace` pass; save -> load -> step matches continuous step byte-for-byte.

### M2 — 3-Lane Wire Protocol & Modular Godot v2 Observatory (Implemented)
- `sim-wire` & `sim-runner`:
  - **Lane 1 (Static/Rare)**: `Catalog` sent on handshake; `map_layers` RPC returns terrain/elevation/qi/fog rasters.
  - **Lane 2 (High-Frequency Binary `XNV2`)**: Viewport-culled binary entity frames carrying `u16` action IDs, `u16` species/cargo IDs, world `x/y`, health, flags (no 6-bit cap, no 4 MiB JSON bloat).
  - **Lane 3 (On-Demand RPC)**: `inspect_person` (with two-stage decision trace + `last_decision`), `ledger`, `wealth`, `markets`, `set_viewport`, `pause`, `step`, `speed`, `save`, `load`, `reset`.
- Modular Godot v2 viewer (`viewer/`):
  - `net/sim_client.gd`, `state/world_store.gd`, `render/{map_renderer,terrain_layer,entity_layer,minimap}.gd`, `ui/{hud,inspector_panel,economy_panel}.gd`.
  - Catalog-driven labels, town promotion text (#99), and species fallback rendering (#100).
- Updated `tools/dev.py`, `testing/protocol/`, `project.toml`, `contracts/README.md`, and `.github/workflows/verify.yml` (enforcing `rustfmt` #101 and non-duplicated test runs #104).
- **Exit**: `python testing/run.py test all` and `python tools/dev.py package` pass cleanly.

### M3 — Ecology, Hunting, Education & Aspirations (Implemented)
- Wildlife NEAT brains, den ranges, age-scaled lethality, carcasses with finite meat, hunting with crafted spears/bows, and `SensorId::Dread` (zero genome migration).
- Education & aspiration opportunities with synthetic teacher-alignment fixture (#48).
- `labs/path-network-lab` route integration tests (#103).
- **Exit**: 5-seed multi-year soak with no extinction; teacher aspiration fixture passes.

### M4 — Urban Economy, Governance, Infrastructure & Adventurer Guild (#60) (Implemented)
- Zoned districts, buildings, leases, municipal councils, town banks & loans.
- Water-block reporting -> ports & ships; daytime road traffic census.
- Adventurer Guild (#60): guild hall, roster, rations via `Ledger` reservations, expedition state machine, survey/retrieve contracts, saved in optional `guild.v1` chunk.
- **Exit**: First town promotes from catalog rules across seeds; guild completes and settles an expedition with balanced ledger.

### M5 — Countries & Diplomacy (#62) + Qi Layer & Cultivation (Implemented)
- Countries (#62): `CountryId`, council proposals/votes, pairwise treaties, militia orders via `Ledger` reservations, saved in `countries.v1`.
- Qi Layer & Cultivation: conserved qi veins, spirit beast awakening, hidden per-seed Dao discovery table, experimentation/scrolls/rumours, player nudges, and `--dev` Dao Table RPC panel, saved in `qi.v1`.
- **Exit**: Multi-seed soak reaches country accession/treaty and post-guild technique discovery.

### M6 — x25 / x100 Multi-Frequency Scale (Implemented)
- Tiered chunk scheduling (full tick for active/observed chunks, conserved macro-ticks for distant wilderness chunks).
- 100k–1M agent profiling and p95/p99 tick budget verification against 100 ms.
