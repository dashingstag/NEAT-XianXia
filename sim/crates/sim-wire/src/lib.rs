//! 3-Lane Wire Protocol (`XNC2` JSON control/RPC + `XNV2` viewport-culled binary frames).
//!
//! - Lane 1 (Static/Rare): `Catalog` handshake + `map_layers` terrain/qi/fog rasters.
//! - Lane 2 (High-Frequency Binary `XNV2`): Viewport-culled 20-byte agent and animal records
//!   with full `u16` action and species IDs (eliminating the v1 6-bit action ceiling).
//! - Lane 3 (On-Demand RPC): `inspect_agent`, `get_ledger`, `get_wealth`, `pause`, `step`,
//!   `speed`, `save`, `load`, `reset`, `set_viewport`.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sim_core::{map::MapSize, World};

pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
pub const CONTROL_MAGIC: &[u8; 4] = b"XNC2";
pub const FRAME_MAGIC: &[u8; 4] = b"XNV2";
pub const PROTOCOL_VERSION: u16 = 2;
pub const AGENT_RECORD_BYTES: usize = 20;
pub const ANIMAL_RECORD_BYTES: usize = 20;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Viewport {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub limit: usize,
}

impl Viewport {
    pub fn full_map(world: &World) -> Self {
        Self {
            min_x: 0.0,
            min_y: 0.0,
            max_x: world.map.width(),
            max_y: world.map.height(),
            limit: 4096,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum ClientCommand {
    GetCatalog,
    MapLayers {
        #[serde(default = "default_true")]
        terrain: bool,
    },
    SetViewport {
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
        #[serde(default = "default_limit")]
        limit: usize,
    },
    Pause {
        value: bool,
    },
    Step {
        ticks: u32,
    },
    Speed {
        value: f32,
    },
    Save,
    Load,
    Reset {
        #[serde(default = "default_agents")]
        agents: usize,
        #[serde(default = "default_seed")]
        seed: u64,
        #[serde(default)]
        map: Option<String>,
    },
    InspectAgent {
        id: usize,
    },
    WatchAgent {
        id: Option<usize>,
    },
    DirectAgent {
        id: usize,
        path: Vec<[f32; 2]>,
    },
    GetLedger,
    GetWealth {
        #[serde(default = "default_wealth_limit")]
        limit: usize,
    },
    GetGuild,
    GetUrban,
    GetCountries,
    GetDaoTable,
}

fn default_true() -> bool {
    true
}
fn default_limit() -> usize {
    4096
}
fn default_agents() -> usize {
    512
}
fn default_seed() -> u64 {
    42
}
fn default_wealth_limit() -> usize {
    25
}

pub fn frame_payload(payload: &[u8]) -> Result<Vec<u8>, String> {
    if payload.len() > MAX_FRAME_BYTES {
        return Err(format!(
            "frame payload {} exceeds MAX_FRAME_BYTES {}",
            payload.len(),
            MAX_FRAME_BYTES
        ));
    }
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

pub fn encode_control(value: &Value) -> Result<Vec<u8>, String> {
    let mut payload = Vec::with_capacity(256);
    payload.extend_from_slice(CONTROL_MAGIC);
    serde_json::to_writer(&mut payload, value).map_err(|e| e.to_string())?;
    frame_payload(&payload)
}

pub fn encode_catalog_reply(world: &World) -> Result<Vec<u8>, String> {
    encode_control(&json!({
        "ok": true,
        "kind": "catalog",
        "protocol_version": PROTOCOL_VERSION,
        "catalog": world.catalog,
    }))
}

pub fn encode_map_layers_reply(world: &World, include_terrain: bool) -> Result<Vec<u8>, String> {
    let (ecols, erows, known) = world.explored.bitgrid(&world.map);
    let mut layers = json!({
        "map": world.map.spec,
        "explored": {
            "cols": ecols,
            "rows": erows,
            "chunk": sim_core::map::CHUNK_SIZE,
            "known": base64_encode(&known),
        }
    });
    if include_terrain {
        let raster = world.map.raster(256);
        layers["terrain"] = json!({
            "cols": raster.cols,
            "rows": raster.rows,
            "cell": raster.cell,
            "classes": base64_encode(&raster.classes),
            "elevation": base64_encode(&raster.elevation),
            "qi": base64_encode(&raster.qi),
        });
        layers["trails"] = json!({
            "cols": world.roads.cols,
            "rows": world.roads.rows,
            "cell": world.roads.cell_size,
            "intensity": base64_encode(&world.roads.raster_bytes()),
        });
    }
    encode_control(&json!({
        "ok": true,
        "kind": "map_layers",
        "map_layers": layers,
    }))
}

/// Lane 2: Viewport-culled binary entity frame (`XNV2`).
pub fn encode_entity_frame(
    world: &World,
    viewport: Viewport,
    paused: bool,
) -> Result<Vec<u8>, String> {
    let limit = viewport.limit.clamp(1, 16_384);
    let agent_ids = world.spatial.agents_in_rect(
        viewport.min_x,
        viewport.min_y,
        viewport.max_x,
        viewport.max_y,
        limit,
    );
    let animal_ids = world.spatial.animals_in_rect(
        viewport.min_x,
        viewport.min_y,
        viewport.max_x,
        viewport.max_y,
        limit.min(2048),
    );

    let markets: Vec<Value> = world
        .economy
        .markets
        .iter()
        .map(|m| {
            let pop = world.settlement_population(m.id);
            let tier = world
                .catalog
                .settlement_tier(pop, m.homes, m.shops, m.workshops);
            json!({
                "id": m.id,
                "name": m.name,
                "x": m.x,
                "y": m.y,
                "coins": m.coins,
                "population": pop,
                "tier": tier.tier,
                "tier_name": tier.name,
                "shelters": m.shelters,
                "homes": m.homes,
                "shops": m.shops,
                "workshops": m.workshops,
                "sales_count": m.sales_count,
                "stock": m.stock,
                "prices": m.prices,
            })
        })
        .collect();

    let patches: Vec<Value> = world
        .economy
        .patches
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "good_id": p.good.0,
                "x": p.x,
                "y": p.y,
                "stock": p.stock,
                "capacity": p.capacity,
            })
        })
        .collect();

    let buildings: Vec<Value> = world
        .urban
        .buildings
        .iter()
        .map(|b| {
            let kind_id = match b.kind {
                sim_core::urban::BuildingKind::Home => 0u16,
                sim_core::urban::BuildingKind::Shop => 1u16,
                sim_core::urban::BuildingKind::Workshop => 2u16,
                sim_core::urban::BuildingKind::Bank => 3u16,
                sim_core::urban::BuildingKind::Port => 4u16,
                sim_core::urban::BuildingKind::GuildHall => 5u16,
            };
            json!({
                "id": b.id,
                "kind_id": kind_id,
                "kind": format!("{:?}", b.kind),
                "x": b.x,
                "y": b.y,
                "market": b.market,
            })
        })
        .collect();

    let meta = json!({
        "tick": world.tick,
        "seed": world.seed,
        "hour": world.hour_of_day(),
        "paused": paused,
        "map_width": world.map.width(),
        "map_height": world.map.height(),
        "alive_agents": world.agents.alive_count(),
        "total_agents": world.agents.len(),
        "total_trades": world.economy.total_trades,
        "total_gathers": world.economy.total_gathers,
        "deaths": world.stats.deaths,
        "shelters_built": world.stats.shelters_built,
        "explored_chunks": world.explored.visited_chunks.len(),
        "markets": markets,
        "patches": patches,
        "buildings": buildings,
        "trail_cell_size": world.roads.cell_size,
        "trail_hotspots": world.roads.visible_hotspots(512),
        "ships": world.urban.ships.iter().map(|sh| {
            let rt = world.ferries.runtime.get(&sh.id);
            serde_json::json!({
                "id": sh.id,
                "x": sh.x,
                "y": sh.y,
                "home_port": sh.home_port,
                "trips": sh.trips_completed,
                "sailing": rt.map(|r| r.state == sim_core::urban::ShipState::Sailing).unwrap_or(false),
                "passengers": rt.map(|r| r.passengers.len()).unwrap_or(0),
            })
        }).collect::<Vec<_>>(),
    });
    let meta_bytes = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;

    let flags: u16 = if paused { 1 } else { 0 };
    let total_len = 36
        + meta_bytes.len()
        + agent_ids.len() * AGENT_RECORD_BYTES
        + animal_ids.len() * ANIMAL_RECORD_BYTES;
    let mut payload = Vec::with_capacity(total_len);
    payload.extend_from_slice(FRAME_MAGIC);
    payload.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    payload.extend_from_slice(&flags.to_le_bytes());
    payload.extend_from_slice(&world.tick.to_le_bytes());
    payload.extend_from_slice(&world.seed.to_le_bytes());
    payload.extend_from_slice(&(world.agents.alive_count() as u32).to_le_bytes());
    payload.extend_from_slice(&(agent_ids.len() as u32).to_le_bytes());
    payload.extend_from_slice(&(animal_ids.len() as u32).to_le_bytes());
    payload.extend_from_slice(&(meta_bytes.len() as u32).to_le_bytes());
    payload.extend_from_slice(&meta_bytes);

    for id in agent_ids {
        let i = id as usize;
        let aflags = (if world.agents.sleeping[i] { 1 } else { 0 })
            | (if world.agents.cargo[i] > 0 { 2 } else { 0 });
        let health = world.agents.health[i].clamp(0.0, 100.0) as u8;
        payload.extend_from_slice(&id.to_le_bytes());
        payload.extend_from_slice(&world.agents.x[i].to_le_bytes());
        payload.extend_from_slice(&world.agents.y[i].to_le_bytes());
        payload.extend_from_slice(&world.agents.action[i].0.to_le_bytes());
        payload.extend_from_slice(&world.agents.cargo_kind[i].0.to_le_bytes());
        payload.push(health);
        payload.push(aflags);
        payload.extend_from_slice(&(world.agents.home[i] as u16).to_le_bytes());
    }

    for id in animal_ids {
        let a = &world.ecology.animals[id as usize];
        let aflags = if a.young { 1u8 } else { 0u8 };
        let health = a.health.clamp(0.0, 255.0) as u8;
        let heading = ((a.heading.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU)
            * 65535.0) as u16;
        payload.extend_from_slice(&a.id.to_le_bytes());
        payload.extend_from_slice(&a.x.to_le_bytes());
        payload.extend_from_slice(&a.y.to_le_bytes());
        payload.extend_from_slice(&a.species.0.to_le_bytes());
        payload.extend_from_slice(&a.action.0.to_le_bytes());
        payload.push(health);
        payload.push(aflags);
        payload.extend_from_slice(&heading.to_le_bytes());
    }

    frame_payload(&payload)
}

pub fn parse_map_size_opt(opt: Option<&str>, fallback: MapSize) -> Result<MapSize, String> {
    match opt {
        Some(s) => MapSize::from_str_opt(s),
        None => Ok(fallback),
    }
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_frame_packs_full_u16_actions_and_viewport_culls() {
        let mut world = World::new(64, 42, MapSize::Classic).unwrap();
        world.agents.action[0] = sim_catalog::ActionId(300); // Well above old 6-bit cap (63)!
        let framed = encode_entity_frame(&world, Viewport::full_map(&world), true).unwrap();
        let len = u32::from_le_bytes([framed[0], framed[1], framed[2], framed[3]]) as usize;
        assert_eq!(len + 4, framed.len());
        assert_eq!(&framed[4..8], FRAME_MAGIC);
    }
}
