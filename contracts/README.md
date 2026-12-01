# NEAT Xianxia v2 Runtime Contracts

## 3-Lane Wire Protocol (`XNC2` / `XNV2`)

Every wire message is prefixed with a 4-byte little-endian payload length (`MAX_FRAME_BYTES = 8 MiB`). Client commands are UTF-8 JSON objects tagged by `"command"`.

### Lane 1 — Static & Rare (`XNC2` JSON)
- On TCP connect, the server immediately sends `{"ok": true, "kind": "catalog", "protocol_version": 2, "catalog": ...}` loaded from `world/catalog.json` (single source of truth for goods, species + unknown-species fallback, terrains, action families, `u16` actions, and settlement promotion rules).
- `{"command": "map_layers", "terrain": true}` replies with `XNC2` JSON containing `map` (`MapSpec`), `explored` (`cols`, `rows`, `chunk`, base64 `known`), and optionally `terrain` (`cols`, `rows`, `cell`, base64 `classes`, `elevation`, `qi`).

### Lane 2 — High-Frequency Binary Entity Frames (`XNV2`)
- Header (40 bytes):
  - `0..4`: `XNV2`
  - `4..6`: `version` (`u16`, currently `2`)
  - `6..8`: `flags` (`u16`, bit 0 = paused)
  - `8..16`: `tick` (`u64`)
  - `16..24`: `seed` (`u64`)
  - `24..28`: `total_alive` (`u32`)
  - `28..32`: `agent_count` (`u32`, viewport-culled)
  - `32..36`: `animal_count` (`u32`, viewport-culled)
  - `36..40`: `meta_len` (`u32`)
- Followed by `meta_len` bytes of lightweight JSON metadata (world stats, market summaries, patches), then `agent_count` 20-byte agent records (`id: u32`, `x: f32`, `y: f32`, `action: u16`, `cargo_kind: u16`, `health: u8`, `flags: u8`, `home: u16`), then `animal_count` 20-byte animal records (`id: u32`, `x: f32`, `y: f32`, `species: u16`, `action: u16`, `health: u8`, `flags: u8`, `heading: u16`).
- Clients update their frustum with `{"command": "set_viewport", "min_x": ..., "min_y": ..., "max_x": ..., "max_y": ..., "limit": 4096}`.

### Lane 3 — On-Demand RPC (`XNC2` JSON)
- `inspect_agent`, `watch_agent`, `get_ledger`, `get_wealth`, `pause`, `step`, `speed`, `save`, `load`, `reset`, `get_catalog`.

## Chunked Save Container (`XXV2`)

Checkpoints are zstd-compressed archives beginning with `XXV2` + `container_version: u16` + `chunk_count: u16`, followed by named, individually versioned postcard chunks (`meta`, `catalog`, `map`, `agents`, `economy`, `ecology`). Unknown future chunks (e.g. `guild`, `countries`, `qi`) are skipped cleanly on load, and absent optional chunks initialize to defaults.
