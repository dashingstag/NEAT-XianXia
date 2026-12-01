# Legacy v1 Archive (`labs/legacy-v1`)

This directory preserves the original NEAT Xianxia v1 implementation (`sim/`, `viewer/`, `fixtures/`, and `teardown/`) moved here when the repository pivoted to the v2 modular architecture.

## Contents

- `sim/`: Original 3-crate Rust workspace (`neat-core`, `sim-core`, `sim-runner`) with positional `XXSAVE34` checkpoints and the `XNS1`/`XNC1` wire protocol.
- `viewer/`: Original Godot 4.6 observatory (`main.gd`, `field.gd`, `terrain_layer.gd`, `bench/`).
- `fixtures/`: Historical v1 saves (`bank-v12.snapshot`, `release-v33.snapshot`, `dev-v34.snapshot`) and `town-shop.json`.
- `teardown/`: Historical architecture audit and remediation plan.

## Running the archived v1 backend

```text
cargo test --locked --manifest-path labs/legacy-v1/sim/Cargo.toml
cargo run --release --locked --manifest-path labs/legacy-v1/sim/Cargo.toml -p sim-runner -- verify --agents 256 --steps 60
```

The active v2 simulation and viewer live at the repository root (`sim/`, `viewer/`, `world/`, `contracts/`). See [docs/V2_ARCHITECTURE_PLAN.md](../../docs/V2_ARCHITECTURE_PLAN.md).
