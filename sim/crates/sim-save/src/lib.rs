//! Chunked, self-describing, zstd-compressed save container (`XXV2`).
//!
//! Each subsystem owns a named, versioned chunk (`meta.v1`, `catalog.v1`,
//! `map.v1`, `agents.v1`, `economy.v1`, `ecology.v1`). Adding a new subsystem
//! (e.g., `guild.v1`, `countries.v1`, `qi.v1`) adds an optional chunk instead
//! of bumping the entire world format.
use neat_core::{Genome, Innovations, Rng};
use serde::{Deserialize, Serialize};
use sim_catalog::Catalog;
use sim_core::{
    agents::Agents,
    countries::Countries,
    directives::Directives,
    ecology::Ecology,
    economy::Economy,
    education::Education,
    events::EventQueue,
    guild::GuildSystem,
    map::{Exploration, WorldMap},
    nav::NavGrid,
    qi::QiSystem,
    roads::Roads,
    scheduler::ChunkScheduler,
    spatial::SpatialGrid,
    urban::{Ferries, Urban},
    Statistics, World,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::Path,
};

pub const MAGIC: &[u8; 4] = b"XXV2";
pub const CONTAINER_VERSION: u16 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct MetaChunkV1 {
    seed: u64,
    rng: Rng,
    tick: u64,
    stats: Statistics,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct MapChunkV1 {
    map: WorldMap,
    explored: Exploration,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct AgentsChunkV1 {
    agents: Agents,
    genomes: Vec<Genome>,
    innovations: Innovations,
}

/// Low-level chunk container for reading/writing named versioned sections.
#[derive(Clone, Debug, Default)]
pub struct ChunkArchive {
    pub chunks: BTreeMap<String, (u16, Vec<u8>)>,
}

impl ChunkArchive {
    pub fn insert_postcard<T: Serialize>(
        &mut self,
        name: &str,
        version: u16,
        value: &T,
    ) -> Result<(), String> {
        let bytes = postcard::to_allocvec(value).map_err(|e| format!("encode {name}: {e}"))?;
        self.chunks.insert(name.to_string(), (version, bytes));
        Ok(())
    }

    pub fn take_postcard<T: for<'de> Deserialize<'de>>(
        &self,
        name: &str,
        expected_version: u16,
    ) -> Result<Option<T>, String> {
        let Some((ver, bytes)) = self.chunks.get(name) else {
            return Ok(None);
        };
        if *ver != expected_version {
            return Err(format!(
                "chunk {name} version mismatch: got {ver}, expected {expected_version}"
            ));
        }
        let val = postcard::from_bytes(bytes).map_err(|e| format!("decode {name}: {e}"))?;
        Ok(Some(val))
    }

    pub fn encode_bytes(&self) -> Result<Vec<u8>, String> {
        let mut raw = Vec::new();
        raw.extend_from_slice(MAGIC);
        raw.extend_from_slice(&CONTAINER_VERSION.to_le_bytes());
        raw.extend_from_slice(&(self.chunks.len() as u16).to_le_bytes());
        for (name, (ver, data)) in &self.chunks {
            let nb = name.as_bytes();
            raw.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            raw.extend_from_slice(nb);
            raw.extend_from_slice(&ver.to_le_bytes());
            raw.extend_from_slice(&(data.len() as u32).to_le_bytes());
            raw.extend_from_slice(data);
        }
        let mut encoder = zstd::Encoder::new(Vec::new(), 3).map_err(|e| e.to_string())?;
        encoder.write_all(&raw).map_err(|e| e.to_string())?;
        encoder.finish().map_err(|e| e.to_string())
    }

    pub fn decode_bytes(compressed: &[u8]) -> Result<Self, String> {
        let mut decoder = zstd::Decoder::new(compressed).map_err(|e| format!("zstd open: {e}"))?;
        let mut raw = Vec::new();
        decoder
            .read_to_end(&mut raw)
            .map_err(|e| format!("zstd decode: {e}"))?;
        if raw.len() < 8 || &raw[0..4] != MAGIC {
            return Err("invalid XXV2 checkpoint header".into());
        }
        let container_ver = u16::from_le_bytes([raw[4], raw[5]]);
        if container_ver != CONTAINER_VERSION {
            return Err(format!(
                "unsupported XXV2 container version {container_ver}"
            ));
        }
        let count = u16::from_le_bytes([raw[6], raw[7]]) as usize;
        let mut pos = 8usize;
        let mut chunks = BTreeMap::new();
        for _ in 0..count {
            if pos + 2 > raw.len() {
                return Err("truncated chunk name length".into());
            }
            let name_len = u16::from_le_bytes([raw[pos], raw[pos + 1]]) as usize;
            pos += 2;
            if pos + name_len + 6 > raw.len() {
                return Err("truncated chunk header".into());
            }
            let name = String::from_utf8(raw[pos..pos + name_len].to_vec())
                .map_err(|e| format!("chunk name utf8: {e}"))?;
            pos += name_len;
            let ver = u16::from_le_bytes([raw[pos], raw[pos + 1]]);
            pos += 2;
            let data_len =
                u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]) as usize;
            pos += 4;
            if pos + data_len > raw.len() {
                return Err(format!("truncated chunk payload for {name}"));
            }
            chunks.insert(name, (ver, raw[pos..pos + data_len].to_vec()));
            pos += data_len;
        }
        Ok(Self { chunks })
    }
}

pub fn encode_world(world: &World) -> Result<Vec<u8>, String> {
    let mut archive = ChunkArchive::default();
    archive.insert_postcard(
        "meta",
        1,
        &MetaChunkV1 {
            seed: world.seed,
            rng: world.rng,
            tick: world.tick,
            stats: world.stats.clone(),
        },
    )?;
    archive.insert_postcard("catalog", 1, &world.catalog)?;
    archive.insert_postcard(
        "map",
        1,
        &MapChunkV1 {
            map: world.map.clone(),
            explored: world.explored.clone(),
        },
    )?;
    archive.insert_postcard(
        "agents",
        1,
        &AgentsChunkV1 {
            agents: world.agents.clone(),
            genomes: world.genomes.clone(),
            innovations: world.innovations.clone(),
        },
    )?;
    archive.insert_postcard("economy", 1, &world.economy)?;
    archive.insert_postcard("ecology", 1, &world.ecology)?;
    archive.insert_postcard("education", 1, &world.education)?;
    archive.insert_postcard("urban", 1, &world.urban)?;
    archive.insert_postcard("guild", 1, &world.guild)?;
    archive.insert_postcard("countries", 1, &world.countries)?;
    archive.insert_postcard("qi", 1, &world.qi)?;
    archive.insert_postcard("directives", 1, &world.directives)?;
    archive.insert_postcard("roads", 1, &world.roads)?;
    archive.insert_postcard("ships", 1, &world.ferries)?;
    archive.insert_postcard("boats", 1, &world.boats)?;
    archive.encode_bytes()
}

pub fn decode_world(bytes: &[u8]) -> Result<World, String> {
    let archive = ChunkArchive::decode_bytes(bytes)?;
    let meta: MetaChunkV1 = archive
        .take_postcard("meta", 1)?
        .ok_or("missing required meta chunk")?;
    let catalog: Catalog = archive
        .take_postcard("catalog", 1)?
        .unwrap_or_else(Catalog::default_embedded);
    catalog.validate()?;
    let map_chunk: MapChunkV1 = archive
        .take_postcard("map", 1)?
        .ok_or("missing required map chunk")?;
    let agents_chunk: AgentsChunkV1 = archive
        .take_postcard("agents", 1)?
        .ok_or("missing required agents chunk")?;
    let economy: Economy = archive
        .take_postcard("economy", 1)?
        .ok_or("missing required economy chunk")?;
    // Optional subsystem chunks fall back cleanly to Default when absent.
    let ecology: Ecology = archive.take_postcard("ecology", 1)?.unwrap_or_default();
    let mut education: Education = archive.take_postcard("education", 1)?.unwrap_or_default();
    education.ensure_len(agents_chunk.agents.len());
    let urban: Urban = archive.take_postcard("urban", 1)?.unwrap_or_default();
    let mut guild: GuildSystem = archive.take_postcard("guild", 1)?.unwrap_or_default();
    guild.ensure_traits(meta.seed, agents_chunk.agents.len());
    // Legacy saves without `"countries"` migrate cleanly with all settlements independent (#62).
    let countries: Countries = archive.take_postcard("countries", 1)?.unwrap_or_default();
    let mut qi: QiSystem = archive.take_postcard("qi", 1)?.unwrap_or_default();
    qi.ensure_len(agents_chunk.agents.len());
    let directives: Directives = archive.take_postcard("directives", 1)?.unwrap_or_default();
    let mut roads: Roads = archive.take_postcard("roads", 1)?.unwrap_or_default();
    roads.ensure_dims(&map_chunk.map);
    // M10: additive optional ships chunk — pre-M10 saves have no ferry runtime, which
    // correctly defaults to all-docked ships that re-plan routes deterministically.
    let ferries: Ferries = archive.take_postcard("ships", 1)?.unwrap_or_default();
    // M10 fishing boats: additive optional chunk — pre-boats saves default to no
    // boat ownership, matching the pre-feature world exactly.
    let boats: std::collections::BTreeSet<u32> =
        archive.take_postcard("boats", 1)?.unwrap_or_default();
    let scheduler = ChunkScheduler::for_map_size(map_chunk.map.spec.size);
    let nav = NavGrid::from_map(&map_chunk.map, &catalog);

    let mut world = World {
        seed: meta.seed,
        rng: meta.rng,
        tick: meta.tick,
        catalog,
        map: map_chunk.map,
        nav,
        explored: map_chunk.explored,
        spatial: SpatialGrid::default(),
        agents: agents_chunk.agents,
        genomes: agents_chunk.genomes,
        innovations: agents_chunk.innovations,
        brains: Vec::new(),
        economy,
        ecology,
        education,
        urban,
        guild,
        countries,
        qi,
        directives,
        roads,
        ferries,
        boats,
        scheduler,
        stats: meta.stats,
        events: EventQueue::default(),
        watched_agent: Some(0),
        last_decisions: BTreeMap::new(),
    };
    world.rebuild_brains();
    world.rebuild_spatial();
    world.check_invariants()?;
    Ok(world)
}

pub fn save_world(world: &World, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("create save dir: {e}"))?;
        }
    }
    let bytes = encode_world(world)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, &bytes).map_err(|e| format!("write temp save: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("commit save: {e}"))
}

pub fn load_world(path: &Path) -> Result<World, String> {
    let bytes = fs::read(path).map_err(|e| format!("read save: {e}"))?;
    decode_world(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim_core::map::MapSize;

    fn w_test_fixture_ports(w: &mut World) {
        // Two ports on walkable shore-ish positions near market 0 — enough for ships to sail.
        let (mx, my) = (w.economy.markets[0].x, w.economy.markets[0].y);
        w.urban.build_port(0, mx, my);
        w.urban.build_port(0, mx + 120.0, my);
    }

    #[test]
    fn save_load_replays_bit_for_bit() {
        let mut continuous = World::new(64, 42, MapSize::Classic).unwrap();
        for _ in 0..30 {
            continuous.step(true);
        }
        let bytes = encode_world(&continuous).unwrap();
        let mut resumed = decode_world(&bytes).unwrap();
        for _ in 0..60 {
            continuous.step(true);
            resumed.step(true);
        }
        assert_eq!(continuous.state_digest(), resumed.state_digest());
        resumed.check_invariants().unwrap();
    }

    #[test]
    fn unknown_future_chunks_are_ignored_cleanly() {
        let world = World::new(16, 7, MapSize::Classic).unwrap();
        let bytes = encode_world(&world).unwrap();
        let mut archive = ChunkArchive::decode_bytes(&bytes).unwrap();
        archive
            .chunks
            .insert("future_x".to_string(), (1, vec![1, 2, 3, 4]));
        archive
            .chunks
            .insert("future_y".to_string(), (1, vec![9, 8, 7]));
        let patched = archive.encode_bytes().unwrap();
        let loaded = decode_world(&patched).unwrap();
        assert_eq!(loaded.state_digest(), world.state_digest());
    }

    #[test]
    fn missing_optional_education_chunk_defaults_cleanly() {
        let mut world = World::new(16, 13, MapSize::Classic).unwrap();
        // Simulate a pre-M5 legacy save where no countries existed yet (all coins still in markets).
        for c in world.countries.list.drain(..) {
            world.economy.markets[c.capital_market as usize].coins += c.treasury;
        }
        world.countries.membership.clear();
        let bytes = encode_world(&world).unwrap();
        let mut archive = ChunkArchive::decode_bytes(&bytes).unwrap();
        archive.chunks.remove("education");
        archive.chunks.remove("urban");
        archive.chunks.remove("guild");
        archive.chunks.remove("countries");
        archive.chunks.remove("qi");
        let patched = archive.encode_bytes().unwrap();
        let loaded = decode_world(&patched).unwrap();
        assert_eq!(loaded.education.agents.len(), 16);
        assert_eq!(loaded.guild.traits.len(), 16);
        assert!(loaded.countries.list.is_empty());
        assert_eq!(loaded.qi.agents.len(), 16);
        loaded.check_invariants().unwrap();
    }

    #[test]
    fn missing_optional_roads_chunk_defaults_and_recovers() {
        // Pre-M9 legacy save: no roads chunk existed. Loading must default to empty
        // trails with dimensions rebuilt from the map, then continue cleanly.
        let mut world = World::new(16, 17, MapSize::Classic).unwrap();
        for _ in 0..12 {
            world.step(false);
        }
        let bytes = encode_world(&world).unwrap();
        let mut archive = ChunkArchive::decode_bytes(&bytes).unwrap();
        archive.chunks.remove("roads");
        let patched = archive.encode_bytes().unwrap();
        let mut loaded = decode_world(&patched).unwrap();
        assert!(loaded.roads.trails.is_empty());
        assert_eq!(loaded.roads.cols, world.roads.cols);
        assert_eq!(loaded.roads.rows, world.roads.rows);
        assert!(loaded.roads.cell_size > 0.0);
        for _ in 0..12 {
            loaded.step(false);
        }
        loaded.check_invariants().unwrap();
    }

    #[test]
    fn roads_chunk_roundtrips_trail_intensity_bit_for_bit() {
        let mut continuous = World::new(32, 42, MapSize::Classic).unwrap();
        // Wear real trails through natural movement, then verify the save/load
        // roundtrip preserves them exactly (digest covers the trail field).
        for _ in 0..1500 {
            continuous.step(false);
        }
        assert!(
            !continuous.roads.trails.is_empty(),
            "fixture must produce foot deposits for meaningful roundtrip coverage"
        );
        let bytes = encode_world(&continuous).unwrap();
        let mut resumed = decode_world(&bytes).unwrap();
        assert_eq!(continuous.roads, resumed.roads);
        for _ in 0..120 {
            continuous.step(false);
            resumed.step(false);
        }
        assert_eq!(continuous.state_digest(), resumed.state_digest());
    }

    #[test]
    fn ships_chunk_roundtrips_ferry_runtime_and_missing_chunk_defaults() {
        use sim_core::urban::{FerryLeg, ShipState};
        let mut world = World::new(24, 42, MapSize::Classic).unwrap();
        // Found two ports so ships sail; inject ferry runtime + a passenger leg.
        w_test_fixture_ports(&mut world);
        for _ in 0..400 {
            world.step(false);
        }
        assert!(
            !world.ferries.runtime.is_empty(),
            "fixture must produce ferry runtime for meaningful coverage"
        );
        let bytes = encode_world(&world).unwrap();
        let mut resumed = decode_world(&bytes).unwrap();
        assert_eq!(world.ferries, resumed.ferries);
        let mut continuous = world;
        for _ in 0..80 {
            continuous.step(false);
            resumed.step(false);
        }
        assert_eq!(continuous.state_digest(), resumed.state_digest());

        // Pre-M10 save (no ships chunk): defaults to empty runtime; ships re-plan
        // routes deterministically and the world continues cleanly.
        let mut archive = ChunkArchive::decode_bytes(&bytes).unwrap();
        archive.chunks.remove("ships");
        let patched = archive.encode_bytes().unwrap();
        let mut legacy = decode_world(&patched).unwrap();
        assert!(legacy.ferries.runtime.is_empty());
        assert!(legacy.ferries.legs.is_empty());
        for _ in 0..80 {
            legacy.step(false);
        }
        legacy.check_invariants().unwrap();
        let _ = (ShipState::Docked, FerryLeg::Waiting { port: 0 });
    }

    #[test]
    fn guild_expedition_save_reload_never_duplicates_loot_or_pay() {
        let mut continuous = World::new(24, 42, MapSize::Classic).unwrap();
        let (mx, my) = (
            continuous.economy.markets[0].x,
            continuous.economy.markets[0].y,
        );
        let gid = continuous
            .guild
            .found_guild(
                &mut continuous.economy.markets[0],
                500,
                mx + 180.0,
                my + 80.0,
            )
            .unwrap();
        continuous.guild.recruit(gid, 0);
        continuous.guild.recruit(gid, 1);
        continuous.guild.craft_rations(
            gid,
            &mut continuous.economy.markets[0],
            &mut continuous.economy.ledger,
            10,
        );
        let pid = continuous.guild.form_party(gid, 0, 0).unwrap();
        continuous.guild.join_party(gid, pid, 1);
        continuous.guild.provision_and_depart(gid, pid);
        for _ in 0..25 {
            continuous.step(false);
        }
        let bytes = encode_world(&continuous).unwrap();
        let mut resumed = decode_world(&bytes).unwrap();
        for _ in 0..160 {
            continuous.step(false);
            resumed.step(false);
        }
        assert_eq!(continuous.state_digest(), resumed.state_digest());
        assert_eq!(
            continuous.guild.halls[0].completed_expeditions,
            resumed.guild.halls[0].completed_expeditions
        );
        assert_eq!(resumed.guild.halls[0].completed_expeditions, 1);
        resumed.check_invariants().unwrap();
    }
}
