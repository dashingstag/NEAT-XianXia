//! NEAT Xianxia v2 authoritative simulation core.
//!
//! Architecture:
//! - Owned subsystem tables (`WorldMap`, `Exploration`, `SpatialGrid`, `Agents`,
//!   `Economy`/`Ledger`, `Ecology`, `EventQueue`).
//! - Explicit deterministic tick phase pipeline.
//! - Parallel Rayon Stage-1/Stage-2 NEAT evaluation over `&World`, followed by
//!   ordered mutation through single-owner economy/ledger APIs.
pub mod agents;
pub mod countries;
pub mod decide;
pub mod directives;
pub mod ecology;
pub mod economy;
pub mod education;
pub mod events;
pub mod guild;
pub mod map;
pub mod nav;
pub mod qi;
pub mod roads;
pub mod scheduler;
pub mod spatial;
pub mod urban;

use agents::{Agents, DecisionRecord};
use countries::Countries;
use decide::{decide_agent, Decision, FAMILY_COUNT};
use directives::Directives;
use ecology::Ecology;
use economy::{Economy, GoodAccount, Market, ResourcePatch};
use education::Education;
use events::{EventQueue, SimEvent};
use guild::GuildSystem;
use map::{Exploration, MapSize, WorldMap};
use nav::{NavGrid, NavStep};
use neat_core::{Compiled, Genome, Innovations, Rng, SensorId};
use qi::QiSystem;
use rayon::prelude::*;
use roads::Roads;
use scheduler::ChunkScheduler;
use serde::{Deserialize, Serialize};
use sim_catalog::{ActionId, Catalog, GoodId};
use spatial::SpatialGrid;
use std::collections::BTreeMap;
use urban::{BuildingKind, Urban};

pub const DT: f32 = 0.1;
pub const TICKS_PER_DAY: u64 = 3000;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Statistics {
    pub deaths: u64,
    pub births: u64,
    pub shelters_built: u64,
    pub settlements_founded: u64,
    pub chunks_explored: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentInspection {
    pub id: usize,
    pub alive: bool,
    pub x: f32,
    pub y: f32,
    pub health: f32,
    pub hunger: f32,
    pub energy: f32,
    pub happiness: f32,
    pub coins: u64,
    pub food: u32,
    pub cargo: u32,
    pub cargo_good: String,
    pub home: u32,
    pub action_id: u16,
    pub action_label: String,
    pub target: u32,
    pub meals: u32,
    pub trades: u32,
    pub gathers: u32,
    pub genome_nodes: usize,
    pub genome_genes: usize,
    pub family_scores: Vec<(String, f32)>,
    pub last_decision: Option<DecisionRecord>,
    pub aspiration: String,
    pub literacy: f32,
    pub lessons_taught: u32,
    pub trait_curious: f32,
    pub trait_daring: f32,
    pub trait_cautious: f32,
    pub guild_id: Option<u32>,
    pub country_name: Option<String>,
    pub qi_realm: String,
    pub qi_stored: f32,
    pub dao_insight: f32,
    pub directive_remaining: usize,
    pub directive_expires_tick: Option<u64>,
    pub directive_waypoints: Vec<(f32, f32)>,
    pub terrain_id: u8,
    pub terrain_name: String,
    pub effective_speed_mult: f32,
    pub terrain_sensors: Vec<(String, f32)>,
}

#[derive(Clone, Debug)]
pub struct World {
    pub seed: u64,
    pub rng: Rng,
    pub tick: u64,
    pub catalog: Catalog,
    pub map: WorldMap,
    pub nav: NavGrid,
    pub explored: Exploration,
    pub spatial: SpatialGrid,
    pub agents: Agents,
    pub genomes: Vec<Genome>,
    pub innovations: Innovations,
    pub brains: Vec<Compiled>,
    pub economy: Economy,
    pub ecology: Ecology,
    pub education: Education,
    pub urban: Urban,
    pub guild: GuildSystem,
    pub countries: Countries,
    pub qi: QiSystem,
    pub directives: Directives,
    pub roads: Roads,
    pub ferries: urban::Ferries,
    /// M10 fishing boats: agent ids that own a boat (additive boats.v1 chunk).
    pub boats: std::collections::BTreeSet<u32>,
    pub scheduler: ChunkScheduler,
    pub stats: Statistics,
    pub events: EventQueue,
    pub watched_agent: Option<usize>,
    pub last_decisions: BTreeMap<usize, DecisionRecord>,
}

impl World {
    pub fn new(agent_count: usize, seed: u64, size: MapSize) -> Result<Self, String> {
        Self::new_with_catalog(agent_count, seed, size, Catalog::default_embedded())
    }

    pub fn new_with_catalog(
        agent_count: usize,
        seed: u64,
        size: MapSize,
        catalog: Catalog,
    ) -> Result<Self, String> {
        catalog.validate()?;
        let mut rng = Rng(seed ^ 0xa5a5_1234_9876_5432);
        let map = WorldMap::new(seed, size);
        let mut explored = Exploration::default();
        let mut economy = Economy::new(&catalog);
        let mut innovations = Innovations::default();

        // Seed 3 founding markets in the habitable homeland ring.
        let cx = map.width() * 0.5;
        let cy = map.height() * 0.5;
        let names = ["Willow Crossing", "Jade Terrace", "Riverbend"];
        for (idx, name) in names.iter().enumerate() {
            let angle = (idx as f32) * (std::f32::consts::TAU / 3.0) + 0.4;
            let mut mx = cx + angle.cos() * 340.0;
            let mut my = cy + angle.sin() * 240.0;
            if !map.is_buildable(mx, my) {
                (mx, my) = (cx + (idx as f32 - 1.0) * 180.0, cy);
            }
            let (mx, my) = map.clamp_pos(mx, my);
            let mut m = Market::new(
                idx as u32,
                (*name).to_string(),
                mx,
                my,
                catalog.goods.len(),
                2000,
            );
            m.stock[GoodId::BERRIES.0 as usize] = 120;
            m.stock[GoodId::TIMBER.0 as usize] = 60;
            m.stock[GoodId::STONE.0 as usize] = 40;
            economy.ledger.initial[GoodId::BERRIES.0 as usize] += 120;
            economy.ledger.initial[GoodId::TIMBER.0 as usize] += 60;
            economy.ledger.initial[GoodId::STONE.0 as usize] += 40;
            economy.ledger.coins_initial += 2000;
            m.update_prices();
            explored.mark_pos(&map, mx, my);
            economy.markets.push(m);
        }

        // Seed resource patches across the map.
        let patch_goods = [
            (GoodId::BERRIES, 180u64, 0.45f64),
            (GoodId::TIMBER, 240, 0.25),
            (GoodId::STONE, 300, 0.0),
            (GoodId::FISH, 160, 0.35),
            (GoodId::COPPER_ORE, 200, 0.0),
            (GoodId::IRON, 180, 0.0),
            (GoodId::GOLD_ORE, 80, 0.0),
        ];
        let patch_count = (42.0 * size.side_scale()) as usize;
        for pid in 0..patch_count {
            let (good, cap, renewal) = patch_goods[pid % patch_goods.len()];
            let mut px = map.width() * (0.12 + 0.76 * rng.unit());
            let mut py = map.height() * (0.12 + 0.76 * rng.unit());
            for _ in 0..10 {
                if map.is_walkable(px, py) {
                    break;
                }
                px = map.width() * (0.12 + 0.76 * rng.unit());
                py = map.height() * (0.12 + 0.76 * rng.unit());
            }
            economy.ledger.initial[good.0 as usize] += cap;
            economy.patches.push(ResourcePatch {
                id: pid as u32,
                good,
                x: px,
                y: py,
                stock: cap,
                capacity: cap,
                renewal,
                growth: 0.0,
            });
        }

        // Seed agents around founding markets.
        let mut agents = Agents::with_capacity(agent_count);
        let mut genomes = Vec::with_capacity(agent_count);
        let mut brains = Vec::with_capacity(agent_count);
        for i in 0..agent_count {
            let home = (i % economy.markets.len()) as u32;
            let m = &economy.markets[home as usize];
            let ax = (m.x + rng.signed() * 140.0).clamp(16.0, map.width() - 16.0);
            let ay = (m.y + rng.signed() * 140.0).clamp(16.0, map.height() - 16.0);
            let init_coins = 40u64;
            let init_food = 2u32;
            agents.push_spawn(ax, ay, home, init_coins, init_food);
            economy.ledger.coins_initial += init_coins;
            let g = Genome::minimal(
                &SensorId::CORE_SENSORS,
                FAMILY_COUNT as u16,
                &mut innovations,
                &mut rng,
            );
            let b = Compiled::compile(&g, FAMILY_COUNT as u16);
            genomes.push(g);
            brains.push(b);
        }

        let animal_count = (48.0 * size.side_scale()) as usize;
        let ecology = Ecology::seed_initial(&map, &catalog, animal_count, &mut rng);
        let mut education = Education::default();
        education.ensure_len(agent_count);
        let urban = Urban::default();
        let mut guild = GuildSystem::default();
        guild.ensure_traits(seed, agent_count);
        let mut countries = Countries::default();
        countries.seed_two_founding_countries(&mut economy.markets);
        let qi = QiSystem::seed_for_world(seed, &map, agent_count);
        let scheduler = ChunkScheduler::for_map_size(size);
        let nav = NavGrid::from_map(&map, &catalog);
        let roads = Roads::for_map(&map);
        let ferries = urban::Ferries::default();
        let boats = std::collections::BTreeSet::new();

        let mut world = Self {
            seed,
            rng,
            tick: 0,
            catalog,
            map,
            nav,
            explored,
            spatial: SpatialGrid::new(BASE_W_FALLBACK, BASE_H_FALLBACK),
            agents,
            genomes,
            innovations,
            brains,
            economy,
            ecology,
            education,
            urban,
            guild,
            countries,
            qi,
            directives: Directives::default(),
            roads,
            ferries,
            boats,
            scheduler,
            stats: Statistics::default(),
            events: EventQueue::default(),
            watched_agent: Some(0),
            last_decisions: BTreeMap::new(),
        };
        world.rebuild_spatial();
        Ok(world)
    }

    pub fn rebuild_brains(&mut self) {
        self.brains = self
            .genomes
            .iter()
            .map(|g| Compiled::compile(g, FAMILY_COUNT as u16))
            .collect();
        self.ecology.rebuild_brains();
    }

    pub fn rebuild_spatial(&mut self) {
        self.spatial = SpatialGrid::new(self.map.width(), self.map.height());
        for (i, &alive) in self.agents.alive.iter().enumerate() {
            if alive {
                self.spatial
                    .insert_agent(i as u32, self.agents.x[i], self.agents.y[i]);
            }
        }
        for p in &self.economy.patches {
            self.spatial.insert_patch(p.id, p.x, p.y);
        }
        for m in &self.economy.markets {
            self.spatial.insert_market(m.id, m.x, m.y);
        }
        for a in &self.ecology.animals {
            if a.alive {
                self.spatial.insert_animal(a.id, a.x, a.y);
            }
        }
    }

    pub fn hour_of_day(&self) -> f32 {
        ((self.tick % TICKS_PER_DAY) as f32 / TICKS_PER_DAY as f32) * 24.0
    }

    /// Authoritative deterministic tick with explicit ordered phases.
    pub fn step(&mut self, parallel: bool) {
        self.tick += 1;
        let due_scales = self.compute_due_scales();
        self.phase_regen_and_vitals(&due_scales);
        self.phase_spatial_sync();
        let decisions = self.phase_parallel_decide(parallel, &due_scales);
        self.phase_ordered_apply(decisions);
        self.phase_movement_and_actions(&due_scales);
        self.phase_resolve_events();
        self.phase_economy_and_urban();
        self.phase_ecology();
    }

    fn compute_due_scales(&mut self) -> Vec<f32> {
        let n = self.agents.len();
        if !self.scheduler.enabled {
            self.scheduler.last_full_ticked = n as u32;
            self.scheduler.last_macro_ticked = 0;
            self.scheduler.last_skipped = 0;
            return vec![1.0; n];
        }
        let positions = self
            .economy
            .markets
            .iter()
            .map(|m| (m.x, m.y))
            .chain(self.guild.halls.iter().map(|h| (h.x, h.y)));
        self.scheduler
            .refresh_active_positions(&self.map, positions);
        let mut full = 0u32;
        let mut macro_t = 0u32;
        let mut skipped = 0u32;
        let mut scales = Vec::with_capacity(n);
        for i in 0..n {
            if !self.agents.alive[i] {
                scales.push(0.0);
                continue;
            }
            let chunk = self.map.spec.chunk_of(self.agents.x[i], self.agents.y[i]);
            match self.scheduler.step_scale(chunk, self.tick) {
                Some(s) if s <= 1.0 => {
                    full += 1;
                    scales.push(1.0);
                }
                Some(s) => {
                    macro_t += 1;
                    scales.push(s);
                }
                None => {
                    skipped += 1;
                    scales.push(0.0);
                }
            }
        }
        self.scheduler.last_full_ticked = full;
        self.scheduler.last_macro_ticked = macro_t;
        self.scheduler.last_skipped = skipped;
        scales
    }

    fn phase_regen_and_vitals(&mut self, due_scales: &[f32]) {
        for p in &mut self.economy.patches {
            if p.stock >= p.capacity || p.renewal <= 0.0 {
                continue;
            }
            p.growth += p.renewal * DT as f64;
            if p.growth >= 1.0 {
                let q = (p.growth as u64).min(p.capacity - p.stock);
                p.stock += q;
                p.growth -= q as f64;
                self.economy.ledger.renewed[p.good.0 as usize] += q;
            }
        }

        let a = &mut self.agents;
        for i in 0..a.len() {
            if !a.alive[i] {
                continue;
            }
            let scale = due_scales.get(i).copied().unwrap_or(1.0);
            if scale <= 0.0 {
                continue;
            }
            let dt = DT * scale;
            a.age_ticks[i] = a.age_ticks[i].saturating_add(scale.round() as u32);
            a.hunger[i] = (a.hunger[i] + dt * 0.45).min(100.0);
            if a.sleeping[i] {
                a.energy[i] = (a.energy[i] + dt * 3.0).min(100.0);
                if a.energy[i] >= 90.0 {
                    a.sleeping[i] = false;
                }
            } else {
                a.energy[i] = (a.energy[i] - dt * 0.14).max(0.0);
            }

            if a.hunger[i] > 50.0 && a.food[i] > 0 {
                a.food[i] -= 1;
                a.hunger[i] = (a.hunger[i] - 40.0).max(0.0);
                a.energy[i] = (a.energy[i] + 15.0).min(100.0);
                a.meals[i] += 1;
            }

            if a.hunger[i] > 90.0 {
                a.health[i] -= dt * 0.6;
            }
            if a.energy[i] <= 0.0 {
                a.health[i] -= dt * 0.4;
            }
            if a.health[i] <= 0.0 {
                a.health[i] = 0.0;
                a.alive[i] = false;
                a.sleeping[i] = false;
                self.stats.deaths += 1;
                self.events.push(SimEvent::AgentDied {
                    agent: i as u32,
                    tick: self.tick,
                });
            }
        }
    }

    fn phase_spatial_sync(&mut self) {
        self.spatial.clear_agents();
        for (i, &alive) in self.agents.alive.iter().enumerate() {
            if alive {
                self.spatial
                    .insert_agent(i as u32, self.agents.x[i], self.agents.y[i]);
            }
        }
        self.spatial.clear_animals();
        for a in &self.ecology.animals {
            if a.alive {
                self.spatial.insert_animal(a.id, a.x, a.y);
            }
        }
    }

    fn phase_parallel_decide(&self, parallel: bool, due_scales: &[f32]) -> Vec<Decision> {
        let stride = 10usize;
        let start = (self.tick as usize) % stride;
        let n = self.agents.len();
        let count = n.saturating_sub(start).div_ceil(stride);
        if parallel {
            (0..count)
                .into_par_iter()
                .filter_map(|k| {
                    let i = start + k * stride;
                    if due_scales.get(i).copied().unwrap_or(1.0) <= 0.0 {
                        return None;
                    }
                    decide_agent(self, i)
                })
                .collect()
        } else {
            (0..count)
                .filter_map(|k| {
                    let i = start + k * stride;
                    if due_scales.get(i).copied().unwrap_or(1.0) <= 0.0 {
                        return None;
                    }
                    decide_agent(self, i)
                })
                .collect()
        }
    }

    fn phase_ordered_apply(&mut self, decisions: Vec<Decision>) {
        for d in decisions {
            let i = d.agent;
            if !self.agents.alive[i] {
                continue;
            }
            self.agents.action[i] = d.action;
            self.agents.target[i] = d.target;
            self.agents.last_decision_tick[i] = self.tick;
            if d.aspiration_opportunity || d.aspiration_aligned {
                self.education.ensure_len(i + 1);
                if d.aspiration_opportunity {
                    self.education.agents[i].opportunity_decisions += 1;
                }
                if d.aspiration_aligned {
                    self.education.agents[i].aligned_choices += 1;
                }
            }
            if self.watched_agent == Some(i) {
                self.last_decisions.insert(i, d.to_record(self.tick, None));
            }
        }
    }

    fn phase_movement_and_actions(&mut self, due_scales: &[f32]) {
        let base_speed = 28.0f32 * DT;
        let n = self.agents.len();
        for i in 0..n {
            if !self.agents.alive[i] {
                continue;
            }
            let scale = due_scales.get(i).copied().unwrap_or(1.0);
            if scale <= 0.0 {
                continue;
            }
            // M10 swimming: positional state — an agent standing in water IS swimming,
            // no serialized state needed. Swimming is committed transit: the agent
            // paddles straight toward their destination at reduced speed, burning
            // energy fast; at exhaustion the water starts taking health instead.
            // Death (when it comes) is the ordinary health<=0 mortality path, so
            // outcomes are deterministic arithmetic — stronger than reproducible rolls.
            if !self.map.is_walkable(self.agents.x[i], self.agents.y[i]) {
                // Directives steer the swim too — player intent survives the plunge.
                let critical_need = self.agents.hunger[i] > 85.0
                    || self.agents.health[i] < 25.0
                    || self.agents.energy[i] < 10.0;
                let dest = self
                    .directives
                    .active_target(i as u32, self.tick, critical_need)
                    .or_else(|| {
                        self.resolve_destination(i, self.agents.action[i], self.agents.target[i])
                    });
                if let Some((tx, ty)) = dest {
                    let ax = self.agents.x[i];
                    let ay = self.agents.y[i];
                    let dx = tx - ax;
                    let dy = ty - ay;
                    let dist = dx.hypot(dy);
                    if dist > 1e-4 {
                        let speed = base_speed * scale * 0.35;
                        let step = speed.min(dist);
                        let (cx, cy) = self
                            .map
                            .clamp_pos(ax + (dx / dist) * step, ay + (dy / dist) * step);
                        self.agents.x[i] = cx;
                        self.agents.y[i] = cy;
                    }
                }
                // Boats halve the energy burn — hulls do the work legs otherwise do.
                // Once exhausted, the water takes health regardless: a boat slows
                // the drowning, it does not prevent it.
                let drain = if self.boats.contains(&(i as u32)) {
                    0.6
                } else {
                    1.2
                };
                self.agents.energy[i] = (self.agents.energy[i] - drain).max(0.0);
                if self.agents.energy[i] <= 5.0 {
                    self.agents.health[i] = (self.agents.health[i] - 1.5).max(0.0);
                }
                continue;
            }
            // M7 bounded player directive: overrides non-critical movement while active,
            // yielding automatically to critical survival needs (starvation, collapse, low health).
            let critical_need = self.agents.hunger[i] > 85.0
                || self.agents.health[i] < 25.0
                || self.agents.energy[i] < 10.0;
            if let Some((tx, ty)) =
                self.directives
                    .active_target(i as u32, self.tick, critical_need)
            {
                let ax = self.agents.x[i];
                let ay = self.agents.y[i];
                let (wx, wy) = match self.nav.next_waypoint(ax, ay, tx, ty) {
                    NavStep::Direct(x, y) | NavStep::Waypoint(x, y) => (x, y),
                    NavStep::Blocked => {
                        self.urban.report_water_block(self.agents.home[i], tx, ty);
                        self.directives.active.remove(&(i as u32));
                        continue;
                    }
                };
                let dx = wx - ax;
                let dy = wy - ay;
                let dist = dx.hypot(dy);
                if dist > 4.0 {
                    let eff_mult = self.map.effective_speed_mult(&self.catalog, ax, ay, dx, dy);
                    if eff_mult > 0.0 {
                        // Directed walking is still walking: trails speed it and are worn by it.
                        let trail_bonus =
                            self.roads
                                .speed_bonus_at(ax, ay, self.catalog.rules.trail_speed_bonus);
                        let speed = base_speed * scale * (eff_mult * trail_bonus).min(1.30);
                        let nx = ax + (dx / dist) * speed.min(dist);
                        let ny = ay + (dy / dist) * speed.min(dist);
                        let (cx, cy) = self.map.clamp_pos(nx, ny);
                        if self.map.is_walkable(cx, cy) {
                            self.agents.x[i] = cx;
                            self.agents.y[i] = cy;
                            if self.roads.cell_index(cx, cy) != self.roads.cell_index(ax, ay) {
                                self.roads.deposit(cx, cy);
                            }
                            if (6.0..20.0).contains(&self.hour_of_day()) {
                                self.urban.record_daytime_traffic(cx, cy);
                            }
                            if self.explored.mark_pos(&self.map, cx, cy) {
                                self.stats.chunks_explored += 1;
                                self.events.push(SimEvent::ChunkExplored {
                                    agent: i as u32,
                                    chunk: self.map.spec.chunk_of(cx, cy),
                                });
                            }
                        } else {
                            self.urban.report_water_block(self.agents.home[i], cx, cy);
                        }
                    }
                }
                self.directives.advance_if_reached(
                    i as u32,
                    self.agents.x[i],
                    self.agents.y[i],
                    self.tick,
                );
                continue;
            }
            // M10 ferry travel: system-issued journey legs override normal movement,
            // yielding to critical survival needs like player directives do.
            if let Some(leg) = self.ferries.legs.get(&(i as u32)).copied() {
                if critical_need {
                    self.ferries.legs.remove(&(i as u32));
                } else {
                    match leg {
                        urban::FerryLeg::ToPort { port } => {
                            let Some(pb) = self
                                .urban
                                .buildings
                                .iter()
                                .find(|b| b.id == port)
                                .map(|b| (b.x, b.y))
                            else {
                                self.ferries.legs.remove(&(i as u32));
                                continue;
                            };
                            let ax = self.agents.x[i];
                            let ay = self.agents.y[i];
                            let pdist = (pb.0 - ax).hypot(pb.1 - ay);
                            if pdist <= 20.0 {
                                self.ferries
                                    .legs
                                    .insert(i as u32, urban::FerryLeg::Waiting { port });
                                continue;
                            }
                            let (wx, wy) = match self.nav.next_waypoint(ax, ay, pb.0, pb.1) {
                                NavStep::Direct(x, y) | NavStep::Waypoint(x, y) => (x, y),
                                NavStep::Blocked => {
                                    self.ferries.legs.remove(&(i as u32));
                                    continue;
                                }
                            };
                            let dx = wx - ax;
                            let dy = wy - ay;
                            let wdist = dx.hypot(dy);
                            if wdist > 1e-4 {
                                let eff_mult =
                                    self.map.effective_speed_mult(&self.catalog, ax, ay, dx, dy);
                                if eff_mult > 0.0 {
                                    let trail_bonus = self.roads.speed_bonus_at(
                                        ax,
                                        ay,
                                        self.catalog.rules.trail_speed_bonus,
                                    );
                                    let speed =
                                        base_speed * scale * (eff_mult * trail_bonus).min(1.30);
                                    let nx = ax + (dx / wdist) * speed.min(wdist);
                                    let ny = ay + (dy / wdist) * speed.min(wdist);
                                    let (cx, cy) = self.map.clamp_pos(nx, ny);
                                    if self.map.is_walkable(cx, cy) {
                                        self.agents.x[i] = cx;
                                        self.agents.y[i] = cy;
                                        if self.roads.cell_index(cx, cy)
                                            != self.roads.cell_index(ax, ay)
                                        {
                                            self.roads.deposit(cx, cy);
                                        }
                                    }
                                }
                            }
                            continue;
                        }
                        urban::FerryLeg::Waiting { .. } | urban::FerryLeg::Aboard { .. } => {
                            // Waiting agents hold position at the port; aboard agents are
                            // position-synced to their ship in step_ferry_transfers.
                            continue;
                        }
                    }
                }
            }
            let action = self.agents.action[i];
            let target = self.agents.target[i];
            let dest = self.resolve_destination(i, action, target);
            if let Some((tx, ty)) = dest {
                let ax = self.agents.x[i];
                let ay = self.agents.y[i];
                let dist = (tx - ax).hypot(ty - ay);
                if dist > 14.0 {
                    // M10 demand-driven water detection: sample the straight line to the
                    // destination — if significant water lies ahead, the journey itself is
                    // a water crossing no matter how well A* circumnavigates. This drives
                    // both port-founding demand (reported hits) and ferry routing, replacing
                    // collision accidents that essentially never happened (1 hit/100k ticks).
                    if dist > 96.0 {
                        let mut water_span = 0.0f32;
                        let mut max_span = 0.0f32;
                        let mut first_water: Option<(f32, f32)> = None;
                        let samples = 16u32;
                        for si in 1..samples {
                            let t = si as f32 / samples as f32;
                            let sx = ax + (tx - ax) * t;
                            let sy = ay + (ty - ay) * t;
                            if !self.map.is_walkable(sx, sy) {
                                if first_water.is_none() {
                                    first_water = Some((sx, sy));
                                }
                                water_span += dist / samples as f32;
                                max_span = max_span.max(water_span);
                            } else {
                                water_span = 0.0;
                            }
                        }
                        if max_span >= 32.0 {
                            if let Some((wx2, wy2)) = first_water {
                                self.urban.report_water_block(self.agents.home[i], wx2, wy2);
                            }
                            // Ferries are the fast path across significant water: route to
                            // the nearest home-market port when the network exists.
                            let home = self.agents.home[i];
                            let port_count = self
                                .urban
                                .buildings
                                .iter()
                                .filter(|b| b.kind == urban::BuildingKind::Port)
                                .count();
                            if port_count >= 2 && self.urban.has_port(home) {
                                let nearest = self
                                    .urban
                                    .buildings
                                    .iter()
                                    .filter(|b| {
                                        b.market == home && b.kind == urban::BuildingKind::Port
                                    })
                                    .min_by(|a, b| {
                                        let da =
                                            (a.x - self.agents.x[i]).hypot(a.y - self.agents.y[i]);
                                        let db =
                                            (b.x - self.agents.x[i]).hypot(b.y - self.agents.y[i]);
                                        da.total_cmp(&db).then_with(|| a.id.cmp(&b.id))
                                    })
                                    .map(|b| b.id);
                                if let Some(port) = nearest {
                                    self.ferries
                                        .legs
                                        .insert(i as u32, urban::FerryLeg::ToPort { port });
                                    continue;
                                }
                            }
                        }
                    }
                    let (wx, wy) = match self.nav.next_waypoint(ax, ay, tx, ty) {
                        NavStep::Direct(x, y) | NavStep::Waypoint(x, y) => (x, y),
                        NavStep::Blocked => {
                            let (bx, by) = self.map.clamp_pos(
                                ax + ((tx - ax) / dist) * 24.0,
                                ay + ((ty - ay) / dist) * 24.0,
                            );
                            self.urban.report_water_block(self.agents.home[i], bx, by);
                            // M10: when the home market operates a port and a ferry network
                            // exists (2+ ports), travel to the nearest home-market port
                            // instead of giving up on the crossing.
                            let home = self.agents.home[i];
                            let port_count = self
                                .urban
                                .buildings
                                .iter()
                                .filter(|b| b.kind == urban::BuildingKind::Port)
                                .count();
                            if port_count >= 2 && self.urban.has_port(home) {
                                let nearest = self
                                    .urban
                                    .buildings
                                    .iter()
                                    .filter(|b| {
                                        b.market == home && b.kind == urban::BuildingKind::Port
                                    })
                                    .min_by(|a, b| {
                                        let da =
                                            (a.x - self.agents.x[i]).hypot(a.y - self.agents.y[i]);
                                        let db =
                                            (b.x - self.agents.x[i]).hypot(b.y - self.agents.y[i]);
                                        da.total_cmp(&db).then_with(|| a.id.cmp(&b.id))
                                    })
                                    .map(|b| b.id);
                                if let Some(port) = nearest {
                                    self.ferries
                                        .legs
                                        .insert(i as u32, urban::FerryLeg::ToPort { port });
                                    continue;
                                }
                            }
                            // M10 swimming risk: with no ferry option, desperate and fit
                            // agents risk the swim — stepping straight at the destination
                            // even into water. Once in water the positional swimming
                            // branch takes over. Conservative agents give up as before.
                            let desperate = self.agents.hunger[i] > 70.0;
                            let fit = self.agents.energy[i] > 50.0 && self.agents.health[i] > 40.0;
                            if desperate && fit {
                                let step = base_speed * scale * 0.35;
                                let (cx, cy) = self.map.clamp_pos(
                                    ax + ((tx - ax) / dist) * step,
                                    ay + ((ty - ay) / dist) * step,
                                );
                                self.agents.x[i] = cx;
                                self.agents.y[i] = cy;
                            } else {
                                self.agents.action[i] = ActionId::REST;
                                self.agents.target[i] = self.agents.home[i];
                            }
                            continue;
                        }
                    };
                    let dx = wx - ax;
                    let dy = wy - ay;
                    let wdist = dx.hypot(dy);
                    if wdist <= 1e-4 {
                        continue;
                    }
                    let eff_mult = self.map.effective_speed_mult(&self.catalog, ax, ay, dx, dy);
                    if eff_mult <= 0.0 {
                        let (bx, by) = self
                            .map
                            .clamp_pos(ax + (dx / wdist) * 16.0, ay + (dy / wdist) * 16.0);
                        self.urban.report_water_block(self.agents.home[i], bx, by);
                        continue;
                    }
                    let trail_bonus =
                        self.roads
                            .speed_bonus_at(ax, ay, self.catalog.rules.trail_speed_bonus);
                    let speed = base_speed * scale * (eff_mult * trail_bonus).min(1.30);
                    let nx = ax + (dx / wdist) * speed.min(wdist);
                    let ny = ay + (dy / wdist) * speed.min(wdist);
                    let (cx, cy) = self.map.clamp_pos(nx, ny);
                    if self.map.is_walkable(cx, cy) {
                        self.agents.x[i] = cx;
                        self.agents.y[i] = cy;
                        // M9: deposit foot traffic once per coarse-cell entry (per-distance
                        // wear, speed-independent), day or night — walking wears the path.
                        if self.roads.cell_index(cx, cy) != self.roads.cell_index(ax, ay) {
                            self.roads.deposit(cx, cy);
                        }
                        if (6.0..20.0).contains(&self.hour_of_day()) {
                            self.urban.record_daytime_traffic(cx, cy);
                        }
                        if self.explored.mark_pos(&self.map, cx, cy) {
                            self.stats.chunks_explored += 1;
                            self.events.push(SimEvent::ChunkExplored {
                                agent: i as u32,
                                chunk: self.map.spec.chunk_of(cx, cy),
                            });
                        }
                    } else {
                        self.urban.report_water_block(self.agents.home[i], cx, cy);
                    }
                    continue;
                }
            }
            self.execute_arrived_action(i, action, target);
        }
    }

    pub(crate) fn resolve_destination(
        &self,
        i: usize,
        action: ActionId,
        target: u32,
    ) -> Option<(f32, f32)> {
        match action {
            ActionId::FORAGE | ActionId::GATHER_RESOURCE | ActionId::FISH => self
                .economy
                .patches
                .get(target as usize)
                .map(|p| (p.x, p.y)),
            ActionId::REST
            | ActionId::BUY_FOOD
            | ActionId::DELIVER
            | ActionId::TRADE_ROUTE
            | ActionId::MINT_ORE
            | ActionId::BUILD_SHELTER
            | ActionId::BUILD_SHOP
            | ActionId::BUILD_WORKSHOP
            | ActionId::BUILD_PORT
            | ActionId::CRAFT_BOAT
            | ActionId::CRAFT_WEAPON
            | ActionId::JOIN_GUILD
            | ActionId::CRAFT_RATION
            | ActionId::SOCIALIZE => self
                .economy
                .markets
                .get(target as usize)
                .map(|m| (m.x, m.y)),
            ActionId::HUNT => self
                .ecology
                .animals
                .get(target as usize)
                .filter(|a| a.alive)
                .map(|a| (a.x, a.y)),
            ActionId::BUTCHER_CARCASS => self
                .ecology
                .carcasses
                .iter()
                .find(|c| c.id == target && c.portions > 0)
                .map(|c| (c.x, c.y)),
            ActionId::STUDY | ActionId::TEACH => self
                .education
                .schools
                .get(target as usize)
                .map(|s| (s.x, s.y)),
            ActionId::EXPLORE_FRONTIER | ActionId::FOUND_CAMP => {
                let home = self.agents.home[i] as usize;
                let m = self.economy.markets.get(home)?;
                let angle = ((i as f32) * 1.618_034) % std::f32::consts::TAU;
                let (x, y) = self
                    .map
                    .clamp_pos(m.x + angle.cos() * 480.0, m.y + angle.sin() * 380.0);
                Some((x, y))
            }
            _ => None,
        }
    }

    fn execute_arrived_action(&mut self, i: usize, action: ActionId, target: u32) {
        let outcome: Option<&str> = match action {
            ActionId::REST => {
                self.agents.sleeping[i] = true;
                self.agents.energy[i] = (self.agents.energy[i] + 4.0).min(100.0);
                Some("rested")
            }
            ActionId::FORAGE => {
                if let Some(p) = self.economy.patches.get_mut(target as usize) {
                    if p.stock > 0 {
                        let good = p.good;
                        p.stock -= 1;
                        self.agents.food[i] += 1;
                        // Food is a nutrition abstraction outside the commodity economy:
                        // the harvested good is consumed-into-food at the boundary, so
                        // per-good conservation holds no matter which nutrition good it was.
                        self.economy.ledger.consumed[good.0 as usize] += 1;
                        self.agents.gathers[i] += 1;
                        self.economy.total_gathers += 1;
                        Some("foraged")
                    } else {
                        Some("depleted")
                    }
                } else {
                    Some("invalid_patch")
                }
            }
            ActionId::BUY_FOOD => {
                let good = GoodId::BERRIES;
                if let Some(m) = self.economy.markets.get_mut(target as usize) {
                    let price = m.prices[good.0 as usize];
                    if m.stock[good.0 as usize] > 0 && self.agents.coins[i] >= price {
                        m.stock[good.0 as usize] -= 1;
                        m.coins += price;
                        m.sales_count += 1;
                        m.revenue_total += price;
                        self.agents.coins[i] -= price;
                        self.agents.food[i] += 1;
                        self.economy.ledger.consumed[good.0 as usize] += 1;
                        self.agents.trades[i] += 1;
                        self.economy.total_trades += 1;
                        self.events.push(SimEvent::SaleSettled {
                            buyer: i as u32,
                            market: target,
                            good,
                            quantity: 1,
                            total_coins: price,
                        });
                        Some("purchased")
                    } else {
                        Some("out_of_stock")
                    }
                } else {
                    Some("invalid_market")
                }
            }
            ActionId::GATHER_RESOURCE => {
                if self.agents.cargo[i] == 0 {
                    if let Some(p) = self.economy.patches.get_mut(target as usize) {
                        if p.stock > 0 {
                            let take = p.stock.min(3);
                            p.stock -= take;
                            self.agents.cargo[i] = take as u32;
                            self.agents.cargo_kind[i] = p.good;
                            self.agents.gathers[i] += 1;
                            self.economy.total_gathers += 1;
                            Some("gathered")
                        } else {
                            Some("depleted")
                        }
                    } else {
                        Some("invalid_patch")
                    }
                } else {
                    Some("cargo_full")
                }
            }
            ActionId::DELIVER => {
                let qty = self.agents.cargo[i] as u64;
                let good = self.agents.cargo_kind[i];
                if qty > 0 {
                    if let Some(m) = self.economy.markets.get_mut(target as usize) {
                        let unit_price = m.prices[good.0 as usize];
                        let payout = (qty * unit_price).min(m.coins);
                        m.stock[good.0 as usize] += qty;
                        m.coins -= payout;
                        self.agents.coins[i] += payout;
                        self.agents.cargo[i] = 0;
                        self.agents.trades[i] += 1;
                        self.economy.total_trades += 1;
                        Some("delivered")
                    } else {
                        Some("invalid_market")
                    }
                } else {
                    Some("no_cargo")
                }
            }
            ActionId::BUILD_SHELTER => {
                if let Some(m) = self.economy.markets.get_mut(target as usize) {
                    if let Some(res_id) =
                        self.economy
                            .ledger
                            .reserve_good(m, GoodId::TIMBER, 4, "build_shelter")
                    {
                        self.economy.ledger.commit_good_consumption(res_id, true);
                        m.shelters += 1;
                        m.homes += 1;
                        let (mx, my) = (m.x, m.y);
                        self.urban.add_building(
                            target,
                            BuildingKind::Home,
                            mx + (m.homes as f32 * 8.0),
                            my,
                            Some(i as u32),
                            self.catalog.rules.lease_review_copper,
                        );
                        self.stats.shelters_built += 1;
                        Some("built_shelter")
                    } else {
                        Some("insufficient_timber")
                    }
                } else {
                    Some("invalid_market")
                }
            }
            ActionId::BUILD_SHOP => {
                if let Some(m) = self.economy.markets.get_mut(target as usize) {
                    if let Some(res_id) =
                        self.economy
                            .ledger
                            .reserve_good(m, GoodId::TIMBER, 4, "build_shop")
                    {
                        self.economy.ledger.commit_good_consumption(res_id, true);
                        m.shops += 1;
                        let (mx, my) = (m.x, m.y);
                        self.urban.add_building(
                            target,
                            BuildingKind::Shop,
                            mx - (m.shops as f32 * 10.0),
                            my + 12.0,
                            Some(i as u32),
                            self.catalog.rules.lease_review_copper,
                        );
                        Some("built_shop")
                    } else {
                        Some("insufficient_timber")
                    }
                } else {
                    Some("invalid_market")
                }
            }
            ActionId::BUILD_WORKSHOP => {
                if let Some(m) = self.economy.markets.get_mut(target as usize) {
                    if let Some(res_id) =
                        self.economy
                            .ledger
                            .reserve_good(m, GoodId::STONE, 4, "build_workshop")
                    {
                        self.economy.ledger.commit_good_consumption(res_id, true);
                        m.workshops += 1;
                        let (mx, my) = (m.x, m.y);
                        self.urban.add_building(
                            target,
                            BuildingKind::Workshop,
                            mx + 14.0,
                            my - (m.workshops as f32 * 10.0),
                            Some(i as u32),
                            self.catalog.rules.lease_review_copper,
                        );
                        Some("built_workshop")
                    } else {
                        Some("insufficient_stone")
                    }
                } else {
                    Some("invalid_market")
                }
            }
            ActionId::BUILD_PORT => {
                if !self.urban.has_port(target) {
                    if let Some(m) = self.economy.markets.get_mut(target as usize) {
                        if let Some(res_id) =
                            self.economy
                                .ledger
                                .reserve_good(m, GoodId::TIMBER, 6, "build_port")
                        {
                            self.economy.ledger.commit_good_consumption(res_id, true);
                            let (px, py) = self
                                .urban
                                .water_blocks
                                .iter()
                                .find(|w| w.market == target)
                                .map(|w| (w.x, w.y))
                                .unwrap_or((m.x + 32.0, m.y + 32.0));
                            self.urban.build_port(target, px, py);
                            Some("built_port")
                        } else {
                            Some("insufficient_timber")
                        }
                    } else {
                        Some("invalid_market")
                    }
                } else {
                    Some("port_exists")
                }
            }
            ActionId::JOIN_GUILD => {
                if let Some(h) = self.guild.halls.iter().find(|h| h.market == target) {
                    let gid = h.id;
                    self.guild.recruit(gid, i as u32);
                    Some("joined_guild")
                } else {
                    Some("no_guild")
                }
            }
            ActionId::CRAFT_RATION => {
                if let Some(gid) = self
                    .guild
                    .halls
                    .iter()
                    .find(|h| h.market == target)
                    .map(|h| h.id)
                {
                    if let Some(m) = self.economy.markets.get_mut(target as usize) {
                        let crafted = self
                            .guild
                            .craft_rations(gid, m, &mut self.economy.ledger, 2);
                        if crafted > 0 {
                            Some("crafted_rations")
                        } else {
                            Some("insufficient_food_or_treasury")
                        }
                    } else {
                        Some("invalid_market")
                    }
                } else {
                    Some("no_guild")
                }
            }
            ActionId::SOCIALIZE => {
                self.agents.happiness[i] = (self.agents.happiness[i] + 0.05).min(1.0);
                Some("socialized")
            }
            ActionId::CRAFT_BOAT => {
                if self.boats.contains(&(i as u32)) {
                    Some("already_owned")
                } else if let Some(m) = self.economy.markets.get_mut(target as usize) {
                    if let Some(res_id) =
                        self.economy
                            .ledger
                            .reserve_good(m, GoodId::TIMBER, 4, "craft_boat")
                    {
                        self.economy.ledger.commit_good_consumption(res_id, true);
                        self.boats.insert(i as u32);
                        Some("crafted_boat")
                    } else {
                        Some("insufficient_timber")
                    }
                } else {
                    Some("invalid_market")
                }
            }
            ActionId::FISH => {
                if let Some(p) = self.economy.patches.get_mut(target as usize) {
                    if p.good != GoodId::FISH {
                        Some("not_fish_patch")
                    } else if p.stock > 0 {
                        // Boats work the shallows: 3 portions per trip vs 1 shore-fishing.
                        let take = if self.boats.contains(&(i as u32)) {
                            p.stock.min(3)
                        } else {
                            1
                        };
                        let good = p.good;
                        p.stock -= take;
                        self.agents.food[i] += take as u32;
                        self.economy.ledger.consumed[good.0 as usize] += take;
                        self.agents.gathers[i] += 1;
                        self.economy.total_gathers += 1;
                        Some("fished")
                    } else {
                        Some("depleted")
                    }
                } else {
                    Some("invalid_patch")
                }
            }
            ActionId::CRAFT_WEAPON => {
                if self.agents.weapon[i] == 0 {
                    if let Some(m) = self.economy.markets.get_mut(target as usize) {
                        if let Some(res_id) =
                            self.economy
                                .ledger
                                .reserve_good(m, GoodId::TIMBER, 2, "craft_weapon")
                        {
                            self.economy.ledger.commit_good_consumption(res_id, true);
                            self.economy.ledger.renewed[GoodId::SPEAR.0 as usize] += 1;
                            self.agents.weapon[i] = GoodId::SPEAR.0;
                            Some("crafted_spear")
                        } else {
                            Some("insufficient_timber")
                        }
                    } else {
                        Some("invalid_market")
                    }
                } else {
                    Some("already_armed")
                }
            }
            ActionId::HUNT => {
                let idx = target as usize;
                let armed_bonus = if self.agents.weapon[i] != 0 {
                    26.0
                } else {
                    12.0
                };
                if let Some(a) = self.ecology.animals.get_mut(idx) {
                    if a.alive {
                        a.health -= armed_bonus;
                        if a.health <= 0.0 {
                            let meat = self.ecology.kill_animal(idx, &self.catalog);
                            self.economy.ledger.renewed[GoodId::MEAT.0 as usize] += meat;
                            self.events.push(SimEvent::AnimalKilled {
                                hunter: i as u32,
                                animal: target,
                                meat_portions: meat,
                            });
                            Some("hunted_kill")
                        } else {
                            Some("hunted_wounded")
                        }
                    } else {
                        Some("prey_gone")
                    }
                } else {
                    Some("invalid_prey")
                }
            }
            ActionId::BUTCHER_CARCASS => {
                if self.agents.cargo[i] == 0 {
                    if let Some(c) = self.ecology.carcasses.iter_mut().find(|c| c.id == target) {
                        if c.portions > 0 {
                            let take = c.portions.min(3);
                            c.portions -= take;
                            self.agents.cargo[i] = take;
                            self.agents.cargo_kind[i] = GoodId::MEAT;
                            self.agents.gathers[i] += 1;
                            self.economy.total_gathers += 1;
                            Some("butchered")
                        } else {
                            Some("carcass_empty")
                        }
                    } else {
                        Some("carcass_gone")
                    }
                } else {
                    Some("cargo_full")
                }
            }
            ActionId::STUDY => {
                self.education.record_study(i);
                Some("studied")
            }
            ActionId::TEACH => {
                if self.education.record_lesson(i, target) {
                    self.agents.happiness[i] = (self.agents.happiness[i] + 0.08).min(1.0);
                    self.events.push(SimEvent::LessonTaught {
                        teacher: i as u32,
                        school: target,
                        tick: self.tick,
                    });
                    Some("taught_lesson")
                } else {
                    Some("invalid_school")
                }
            }
            _ => None,
        };

        if self.watched_agent == Some(i) {
            if let Some(rec) = self.last_decisions.get_mut(&i) {
                if let Some(o) = outcome {
                    rec.outcome = Some(o.to_string());
                }
            }
        }
    }

    fn phase_resolve_events(&mut self) {
        let mut drained = Vec::new();
        for ev in self.events.drain() {
            drained.push(ev);
        }
        for ev in drained {
            if let SimEvent::AgentDied { agent, .. } = ev {
                let idx = agent as usize;
                // Estate returns to home market so coin conservation holds cleanly.
                let coins = self.agents.coins[idx];
                self.agents.coins[idx] = 0;
                let home = self.agents.home[idx] as usize;
                if let Some(m) = self.economy.markets.get_mut(home) {
                    m.coins += coins;
                }
            }
        }
    }

    /// M10 ferry transfers: position-sync passengers to their ship, board waiting agents
    /// onto docked ships (capacity-limited, deterministic agent-id order), and disembark
    /// passengers whose ship has docked anywhere other than their boarding port.
    fn step_ferry_transfers(&mut self) {
        let capacity = self.catalog.rules.ship_capacity as usize;
        // Snapshot ship/port state to keep borrows disjoint.
        let ship_pos: std::collections::BTreeMap<u32, (f32, f32)> = self
            .urban
            .ships
            .iter()
            .map(|sh| (sh.id, (sh.x, sh.y)))
            .collect();
        let ship_home: std::collections::BTreeMap<u32, u32> = self
            .urban
            .ships
            .iter()
            .map(|sh| (sh.id, sh.home_port))
            .collect();
        let port_pos: std::collections::BTreeMap<u32, (f32, f32)> = self
            .urban
            .buildings
            .iter()
            .filter(|b| b.kind == urban::BuildingKind::Port)
            .map(|b| (b.id, (b.x, b.y)))
            .collect();
        if port_pos.len() < 2 {
            return;
        }

        // 1. Disembark: aboard passengers whose ship is docked away from boarding port.
        let mut disembark: Vec<(u32, u32)> = Vec::new(); // (agent, ship)
        for (&agent, leg) in self.ferries.legs.iter() {
            if let urban::FerryLeg::Aboard { ship, boarded_port } = leg {
                let docked = self
                    .ferries
                    .runtime
                    .get(ship)
                    .map(|rt| rt.state == urban::ShipState::Docked)
                    .unwrap_or(false);
                let at_port = ship_home.get(ship).copied();
                if docked && at_port != Some(*boarded_port) {
                    disembark.push((agent, *ship));
                }
            }
        }
        for (agent, ship) in disembark {
            if let Some(rt) = self.ferries.runtime.get_mut(&ship) {
                rt.passengers.retain(|&a| a != agent);
            }
            let dest_port = ship_home.get(&ship).copied();
            if let Some(dp) = dest_port.and_then(|p| port_pos.get(&p)).copied() {
                let idx = agent as usize;
                if idx < self.agents.len() && self.agents.alive[idx] {
                    self.agents.x[idx] = dp.0;
                    self.agents.y[idx] = dp.1;
                }
            }
            self.ferries.legs.remove(&agent);
        }

        // 2. Board: waiting agents board docked ships at their port, in agent-id order
        //    (BTreeMap iteration), limited by catalog capacity.
        let waiting: Vec<(u32, u32)> = self
            .ferries
            .legs
            .iter()
            .filter_map(|(&agent, leg)| match leg {
                urban::FerryLeg::Waiting { port } => Some((agent, *port)),
                _ => None,
            })
            .collect();
        for (agent, port) in waiting {
            // Find a docked ship at this port with spare capacity.
            let ship = self
                .urban
                .ships
                .iter()
                .find(|sh| {
                    ship_home.get(&sh.id).copied() == Some(port)
                        && self
                            .ferries
                            .runtime
                            .get(&sh.id)
                            .map(|rt| {
                                rt.state == urban::ShipState::Docked
                                    && rt.passengers.len() < capacity
                            })
                            .unwrap_or(true)
                })
                .map(|sh| sh.id);
            if let Some(ship) = ship {
                // M10 fares: boarding costs ferry_fare_copper, paid to the market
                // operating the boarding port. Agents who cannot pay give up the
                // crossing — the same fallback as when no ferry exists.
                let idx = agent as usize;
                let fare = self.catalog.rules.ferry_fare_copper;
                let port_market = self
                    .urban
                    .buildings
                    .iter()
                    .find(|b| b.id == port)
                    .map(|b| b.market);
                let paid = if fare == 0 {
                    true
                } else if idx < self.agents.len() && self.agents.coins[idx] >= fare {
                    self.agents.coins[idx] -= fare;
                    if let Some(mi) = port_market {
                        if let Some(m) = self.economy.markets.get_mut(mi as usize) {
                            m.coins += fare;
                        }
                    }
                    true
                } else {
                    false
                };
                if paid {
                    self.ferries.runtime_for(ship).passengers.push(agent);
                    self.ferries.legs.insert(
                        agent,
                        urban::FerryLeg::Aboard {
                            ship,
                            boarded_port: port,
                        },
                    );
                } else {
                    self.ferries.legs.remove(&agent);
                }
            }
        }

        // 3. Position sync: aboard agents ride at their ship's position.
        let aboard: Vec<(u32, u32)> = self
            .ferries
            .legs
            .iter()
            .filter_map(|(&agent, leg)| match leg {
                urban::FerryLeg::Aboard { ship, .. } => Some((agent, *ship)),
                _ => None,
            })
            .collect();
        for (agent, ship) in aboard {
            if let Some(&(sx, sy)) = ship_pos.get(&ship) {
                let idx = agent as usize;
                if idx < self.agents.len() && self.agents.alive[idx] {
                    self.agents.x[idx] = sx;
                    self.agents.y[idx] = sy;
                }
            }
        }
    }

    fn phase_economy_and_urban(&mut self) {
        // M9: trail decay runs once per day boundary — the natural solve slot.
        if self.tick % TICKS_PER_DAY == 0 {
            self.roads.decay_step();
        }
        // M10: ferries sail every tick — deterministic water-constrained routing.
        self.urban.step_ships(
            &mut self.ferries,
            &self.map,
            self.catalog.rules.ship_speed,
            self.catalog.rules.ship_dock_wait_ticks,
        );
        self.step_ferry_transfers();
        if self.tick % 20 == 0 {
            for idx in 0..self.economy.markets.len() {
                self.economy.markets[idx].update_prices();
                let pop = self.settlement_population(idx as u32);
                let m = &self.economy.markets[idx];
                let tier = self
                    .catalog
                    .settlement_tier(pop, m.homes, m.shops, m.workshops)
                    .tier
                    .clone();
                if tier == "town" || tier == "village" {
                    let members: Vec<u32> = (0..self.agents.len())
                        .filter(|&a| self.agents.alive[a] && self.agents.home[a] == idx as u32)
                        .take(3)
                        .map(|a| a as u32)
                        .collect();
                    self.urban.update_council(idx as u32, &tier, members);
                }
                if tier == "town" && !self.urban.banks.iter().any(|b| b.market == idx as u32) {
                    self.urban.open_bank(
                        &mut self.economy.markets[idx],
                        400,
                        &mut self.economy.ledger,
                    );
                }
            }
        }
        self.guild.step_parties(
            &mut self.economy.ledger,
            &mut self.agents.coins,
            &self.agents.alive,
            DT,
        );
        self.countries
            .step_militias(&mut self.agents.coins, &mut self.economy.ledger);
        self.qi.step_veins(DT);
    }

    fn phase_ecology(&mut self) {
        let hour = self.hour_of_day();
        let report = self.ecology.step(
            &self.map,
            &self.catalog,
            &self.spatial,
            hour,
            DT,
            &mut self.rng,
        );
        self.economy.ledger.renewed[GoodId::MEAT.0 as usize] += report.meat_spawned;
        self.economy.ledger.consumed[GoodId::MEAT.0 as usize] += report.meat_decayed;
        for (agent_idx, dmg) in report.agent_damage {
            if self.agents.alive.get(agent_idx).copied().unwrap_or(false) {
                self.agents.health[agent_idx] = (self.agents.health[agent_idx] - dmg).max(0.0);
            }
        }
    }

    pub fn audit_goods(&self) -> Vec<GoodAccount> {
        let mut agent_cargo = vec![0u64; self.catalog.goods.len()];
        for i in 0..self.agents.len() {
            let k = self.agents.cargo_kind[i].0 as usize;
            if k < agent_cargo.len() {
                agent_cargo[k] += self.agents.cargo[i] as u64;
            }
            let w = self.agents.weapon[i] as usize;
            if w > 0 && w < agent_cargo.len() {
                agent_cargo[w] += 1;
            }
        }
        let meat_idx = GoodId::MEAT.0 as usize;
        if meat_idx < agent_cargo.len() {
            agent_cargo[meat_idx] += self.ecology.total_carcass_meat();
        }
        for good in [GoodId::RATION, GoodId::SPIRIT_HERB, GoodId::SPIRIT_STONE] {
            let idx = good.0 as usize;
            if idx < agent_cargo.len() {
                agent_cargo[idx] += self.guild.total_goods(good);
            }
        }
        let ration_idx = GoodId::RATION.0 as usize;
        if ration_idx < agent_cargo.len() {
            agent_cargo[ration_idx] += self.countries.total_militia_rations();
        }
        self.economy.audit_goods(&self.catalog, &agent_cargo)
    }

    pub fn audit_coins(&self) -> i128 {
        let agent_coins: u64 = self.agents.coins.iter().sum();
        let extra_coins = self.urban.total_bank_coins()
            + self.guild.total_treasury_coins()
            + self.countries.total_treasury_coins();
        self.economy.audit_coins(agent_coins + extra_coins)
    }

    pub fn check_invariants(&self) -> Result<(), String> {
        let coin_err = self.audit_coins();
        if coin_err != 0 {
            return Err(format!("coin conservation error: {coin_err}"));
        }
        for acc in self.audit_goods() {
            if acc.error != 0 {
                return Err(format!(
                    "good {} conservation error: {}",
                    acc.product, acc.error
                ));
            }
        }
        Ok(())
    }

    /// M7: Assign a bounded movement directive path to a living agent.
    pub fn direct_agent(
        &mut self,
        agent_id: usize,
        path: Vec<(f32, f32)>,
    ) -> Result<usize, String> {
        if agent_id >= self.agents.len() {
            return Err(format!("agent {agent_id} out of range"));
        }
        if !self.agents.alive[agent_id] {
            return Err(format!("agent {agent_id} is not alive"));
        }
        self.directives
            .assign(agent_id as u32, path, self.tick, &self.map)
    }

    pub fn inspect_agent(&self, id: usize) -> Option<AgentInspection> {
        if id >= self.agents.len() {
            return None;
        }
        let a = &self.agents;
        let action_id = a.action[id].0;
        let action_label = self
            .catalog
            .action(a.action[id])
            .map(|d| d.label.clone())
            .unwrap_or_else(|| format!("Action {action_id}"));
        let cargo_good = self
            .catalog
            .good(a.cargo_kind[id])
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "None".into());
        let preview = decide_agent(self, id);
        let family_scores = preview
            .map(|d| {
                self.catalog
                    .action_families
                    .iter()
                    .enumerate()
                    .map(|(idx, f)| {
                        (
                            f.name.clone(),
                            d.family_scores.get(idx).copied().unwrap_or(0.0),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();

        let edu = self.education.agents.get(id);
        let aspiration = edu
            .map(|e| format!("{:?}", e.aspiration))
            .unwrap_or_else(|| "None".into());
        let literacy = edu.map(|e| e.literacy).unwrap_or(0.0);
        let lessons_taught = edu.map(|e| e.lessons_taught).unwrap_or(0);
        let tr = self.guild.traits.get(id).copied().unwrap_or_default();
        let guild_id = self
            .guild
            .halls
            .iter()
            .find(|h| h.roster.contains(&(id as u32)))
            .map(|h| h.id);
        let country_name = self.countries.country_of(a.home[id]).and_then(|cid| {
            self.countries
                .list
                .iter()
                .find(|c| c.id == cid)
                .map(|c| c.name.clone())
        });
        let qi_st = self.qi.agents.get(id);
        let qi_realm = qi_st
            .map(|q| format!("{:?}", q.realm))
            .unwrap_or_else(|| "Mortal".into());
        let qi_stored = qi_st.map(|q| q.qi_stored).unwrap_or(0.0);
        let dao_insight = qi_st.map(|q| q.insight).unwrap_or(0.0);
        let dir = self.directives.get(id as u32);
        let directive_remaining = dir.map(|d| d.remaining_waypoints()).unwrap_or(0);
        let directive_expires_tick = dir.map(|d| d.expires_tick);
        let directive_waypoints = dir
            .map(|d| d.waypoints[d.cursor.min(d.waypoints.len())..].to_vec())
            .unwrap_or_default();
        let sample = self.map.sample(a.x[id], a.y[id]);
        let terrain_id = sample.terrain.0;
        let terrain_name = self
            .catalog
            .terrain(sample.terrain)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| format!("Terrain {terrain_id}"));
        let (dx, dy) = self
            .resolve_destination(id, a.action[id], a.target[id])
            .map(|(tx, ty)| (tx - a.x[id], ty - a.y[id]))
            .unwrap_or((0.0, 0.0));
        let effective_speed_mult =
            self.map
                .effective_speed_mult(&self.catalog, a.x[id], a.y[id], dx, dy);
        let sensors = decide::build_sensors(self, id);
        let terrain_sensors = vec![
            (
                "terrain_cost_here".into(),
                sensors.get(SensorId::TERRAIN_COST_HERE),
            ),
            (
                "terrain_cost_ahead".into(),
                sensors.get(SensorId::TERRAIN_COST_AHEAD),
            ),
            (
                "terrain_cost_toward_target".into(),
                sensors.get(SensorId::TERRAIN_COST_TOWARD_TARGET),
            ),
            ("water_ahead".into(), sensors.get(SensorId::WATER_AHEAD)),
            ("slope_ahead".into(), sensors.get(SensorId::SLOPE_AHEAD)),
        ];

        Some(AgentInspection {
            id,
            alive: a.alive[id],
            x: a.x[id],
            y: a.y[id],
            health: a.health[id],
            hunger: a.hunger[id],
            energy: a.energy[id],
            happiness: a.happiness[id],
            coins: a.coins[id],
            food: a.food[id],
            cargo: a.cargo[id],
            cargo_good,
            home: a.home[id],
            action_id,
            action_label,
            target: a.target[id],
            meals: a.meals[id],
            trades: a.trades[id],
            gathers: a.gathers[id],
            genome_nodes: self.genomes[id].nodes.len(),
            genome_genes: self.genomes[id].genes.len(),
            family_scores,
            last_decision: self.last_decisions.get(&id).cloned(),
            aspiration,
            literacy,
            lessons_taught,
            trait_curious: tr.curious,
            trait_daring: tr.daring,
            trait_cautious: tr.cautious,
            guild_id,
            country_name,
            qi_realm,
            qi_stored,
            dao_insight,
            directive_remaining,
            directive_expires_tick,
            directive_waypoints,
            terrain_id,
            terrain_name,
            effective_speed_mult,
            terrain_sensors,
        })
    }

    pub fn wealth_leaderboard(&self, limit: usize) -> Vec<(usize, u64, u32)> {
        let mut rows: Vec<(usize, u64, u32)> = (0..self.agents.len())
            .filter(|&i| self.agents.alive[i])
            .map(|i| (i, self.agents.coins[i], self.agents.home[i]))
            .collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        rows.truncate(limit);
        rows
    }

    pub fn settlement_population(&self, market_id: u32) -> u32 {
        (0..self.agents.len())
            .filter(|&i| self.agents.alive[i] && self.agents.home[i] == market_id)
            .count() as u32
    }

    /// Deterministic world digest for replay verification.
    pub fn state_digest(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        mix(&mut h, self.tick);
        mix(&mut h, self.rng.0);
        mix(&mut h, self.agents.len() as u64);
        for i in 0..self.agents.len() {
            mix(&mut h, self.agents.x[i].to_bits() as u64);
            mix(&mut h, self.agents.y[i].to_bits() as u64);
            mix(&mut h, self.agents.coins[i]);
            mix(&mut h, self.agents.food[i] as u64);
            mix(&mut h, self.agents.cargo[i] as u64);
            mix(&mut h, self.agents.weapon[i] as u64);
            mix(&mut h, self.agents.action[i].0 as u64);
        }
        mix(&mut h, self.ecology.alive_count() as u64);
        mix(&mut h, self.ecology.carcasses.len() as u64);
        mix(&mut h, self.education.schools.len() as u64);
        mix(&mut h, self.urban.buildings.len() as u64);
        mix(&mut h, self.urban.total_bank_coins());
        mix(&mut h, self.guild.halls.len() as u64);
        mix(&mut h, self.guild.total_treasury_coins());
        mix(&mut h, self.countries.list.len() as u64);
        mix(&mut h, self.countries.membership.len() as u64);
        mix(&mut h, self.countries.total_treasury_coins());
        mix(&mut h, self.qi.rumours_shared);
        // M9: trail field affects movement speed — digest it so save/load roundtrips
        // and replay comparisons catch any loss or divergence. BTreeMap order is deterministic.
        // M7: active directives steer movement — digest them for the same roundtrip guarantee.
        mix(&mut h, self.directives.active.len() as u64);
        for (&agent, dir) in &self.directives.active {
            mix(&mut h, agent as u64);
            mix(&mut h, dir.cursor as u64);
            mix(&mut h, dir.expires_tick);
            for &(wx, wy) in &dir.waypoints {
                mix(&mut h, wx.to_bits() as u64);
                mix(&mut h, wy.to_bits() as u64);
            }
        }
        // M10: boat ownership gates swim safety and fish yield — digest for roundtrip parity.
        mix(&mut h, self.boats.len() as u64);
        for &owner in &self.boats {
            mix(&mut h, owner as u64);
        }
        mix(&mut h, self.roads.trails.len() as u64);
        for (&cell, &intensity) in &self.roads.trails {
            mix(&mut h, cell as u64);
            mix(&mut h, intensity.to_bits() as u64);
        }
        // M10: ship positions/state determine passenger positions — digest for roundtrip proof.
        mix(&mut h, self.urban.ships.len() as u64);
        for ship in &self.urban.ships {
            mix(&mut h, ship.x.to_bits() as u64);
            mix(&mut h, ship.y.to_bits() as u64);
            mix(&mut h, ship.trips_completed as u64);
        }
        mix(&mut h, self.ferries.runtime.len() as u64);
        for (&sid, rt) in &self.ferries.runtime {
            mix(&mut h, sid as u64);
            mix(&mut h, rt.state as u64);
            mix(&mut h, rt.dest_port.unwrap_or(u32::MAX) as u64);
            mix(&mut h, rt.passengers.len() as u64);
        }
        for m in &self.economy.markets {
            mix(&mut h, m.coins);
            for &s in &m.stock {
                mix(&mut h, s);
            }
        }
        h
    }
}

const BASE_W_FALLBACK: f32 = map::BASE_WIDTH;
const BASE_H_FALLBACK: f32 = map::BASE_HEIGHT;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_and_serial_steps_are_bit_exact_and_conserved() {
        let mut a = World::new(128, 42, MapSize::Classic).unwrap();
        let mut b = World::new(128, 42, MapSize::Classic).unwrap();
        for _ in 0..120 {
            a.step(true);
            b.step(false);
        }
        assert_eq!(a.state_digest(), b.state_digest());
        a.check_invariants().unwrap();
        assert!(a.economy.total_gathers > 0 || a.economy.total_trades > 0);
    }

    #[test]
    fn ledger_reservations_are_idempotent_and_conserved() {
        let mut w = World::new(32, 7, MapSize::Classic).unwrap();
        let res_c = w
            .economy
            .ledger
            .reserve_coins(&mut w.economy.markets[0], 250, "guild_escrow")
            .unwrap();
        w.check_invariants().unwrap();
        assert!(w
            .economy
            .ledger
            .release_reservation(res_c, &mut w.economy.markets));
        assert!(!w
            .economy
            .ledger
            .release_reservation(res_c, &mut w.economy.markets));
        w.check_invariants().unwrap();
    }

    #[test]
    fn frontier_x4_map_runs_cleanly_and_conserves_resources() {
        let mut w = World::new(64, 99, MapSize::X4).unwrap();
        for _ in 0..60 {
            w.step(true);
        }
        w.check_invariants().unwrap();
    }

    #[test]
    fn m3_five_seed_ecology_soak_no_extinction_and_conserved() {
        for seed in [7u64, 17, 42, 77, 108] {
            let mut w = World::new(48, seed, MapSize::Classic).unwrap();
            for _ in 0..450 {
                w.step(true);
            }
            w.check_invariants().unwrap();
            let counts = w.ecology.species_alive_counts(&w.catalog);
            for (sidx, &alive) in counts.iter().enumerate() {
                assert!(
                    alive > 0,
                    "seed {seed}: species {sidx} went extinct during soak"
                );
            }
        }
    }

    #[test]
    fn m3_teacher_aspiration_fixture_offers_and_completes_teach() {
        for seed in [17u64, 42, 77] {
            let mut w = World::new(32, seed, MapSize::Classic).unwrap();
            let pilot = 0usize;
            let market = w.agents.home[pilot];
            let (mx, my) = (
                w.economy.markets[market as usize].x,
                w.economy.markets[market as usize].y,
            );
            let school_id = w
                .education
                .prepare_school_demo(market, mx, my, pilot, w.agents.len());
            let (sx, sy) = (
                w.education.schools[school_id as usize].x,
                w.education.schools[school_id as usize].y,
            );
            w.agents.x[pilot] = sx - 6.0;
            w.agents.y[pilot] = sy - 6.0;
            w.agents.hunger[pilot] = 10.0;
            w.agents.energy[pilot] = 95.0;

            for _ in 0..240 {
                w.step(false);
            }
            w.check_invariants().unwrap();
            let p = &w.education.agents[pilot];
            assert!(
                p.opportunity_decisions > 0,
                "seed {seed}: expected Teacher opportunity_decisions > 0"
            );
            assert!(
                p.aligned_choices > 0,
                "seed {seed}: expected Teacher aligned_choices > 0"
            );
            assert!(
                p.goal_completed && p.lessons_taught > 0,
                "seed {seed}: expected Teacher goal_completed"
            );
        }
    }

    #[test]
    fn m4_urban_promotes_town_and_banks_ports_conserve() {
        let mut w = World::new(120, 42, MapSize::Classic).unwrap();
        // Give market 0 enough timber & stone and verify buildings + catalog town promotion + bank + loans.
        w.economy.markets[0].homes = 3;
        w.economy.markets[0].shops = 3;
        w.economy.markets[0].workshops = 3;
        let pop = w.settlement_population(0);
        assert_eq!(
            w.catalog.settlement_tier(pop, 3, 3, 3).tier,
            "town",
            "expected catalog town promotion at pop={pop}"
        );
        for _ in 0..25 {
            w.step(false);
        }
        assert!(
            w.urban
                .councils
                .iter()
                .any(|c| c.market == 0 && c.promoted_tier == "town"),
            "expected municipal council promoted to town"
        );
        assert!(
            w.urban.banks.iter().any(|b| b.market == 0),
            "expected town bank opened"
        );
        assert!(w.urban.issue_loan(0, 0, 50, &mut w.agents.coins[0]));
        w.check_invariants().unwrap();
        assert_eq!(w.urban.repay_loan(0, 0, 50, &mut w.agents.coins[0]), 50);
        w.check_invariants().unwrap();

        // Water-block reports trigger port + ship creation.
        for _ in 0..3 {
            w.urban.report_water_block(0, 500.0, 500.0);
        }
        w.urban.build_port(0, 500.0, 500.0);
        assert!(w.urban.has_port(0));
        assert_eq!(w.urban.ships.len(), 1);
        w.check_invariants().unwrap();
    }

    #[test]
    fn m4_guild_end_to_end_expedition_and_interruption() {
        let mut w = World::new(32, 42, MapSize::Classic).unwrap();
        let (mx, my) = (w.economy.markets[0].x, w.economy.markets[0].y);
        let gid = w
            .guild
            .found_guild(&mut w.economy.markets[0], 500, mx + 220.0, my + 120.0)
            .unwrap();
        w.check_invariants().unwrap();

        // Recruit 6 villagers and verify party cap = 5.
        for aid in 0..6u32 {
            assert!(w.guild.recruit(gid, aid));
        }
        let pid = w.guild.form_party(gid, 0, 0).unwrap();
        assert!(
            w.guild.form_party(gid, 0, 1).is_none(),
            "double claim must fail"
        );
        for aid in 1..5u32 {
            assert!(w.guild.join_party(gid, pid, aid));
        }
        assert!(
            !w.guild.join_party(gid, pid, 5),
            "6th member must be rejected"
        );

        // Craft conserved rations from market berries and depart.
        let crafted =
            w.guild
                .craft_rations(gid, &mut w.economy.markets[0], &mut w.economy.ledger, 15);
        assert_eq!(crafted, 15);
        w.check_invariants().unwrap();
        assert!(w.guild.provision_and_depart(gid, pid));

        // Simulate until party explores, investigates, returns, and settles.
        for _ in 0..200 {
            w.step(false);
        }
        w.check_invariants().unwrap();
        let hall = &w.guild.halls[gid as usize];
        assert_eq!(hall.completed_expeditions, 1);
        assert!(hall.known_sites[0].surveyed);
        assert!(
            hall.contracts.len() >= 2,
            "expected follow-up RetrieveSample contract unlocked"
        );
        assert!(hall.spirit_herbs > 0 || hall.parties[pid as usize].retreated);

        // Test abandoned party releases contract and returns rations cleanly.
        let pid2 = w.guild.form_party(gid, 1, 5).unwrap();
        assert!(w.guild.remove_member(gid, pid2, 5));
        assert!(w.guild.halls[gid as usize].contracts[1]
            .claimed_by_party
            .is_none());
        w.check_invariants().unwrap();
    }

    #[test]
    fn m5_countries_two_founding_proposals_treaties_and_militia() {
        use crate::countries::{CountryId, MilitiaDuty, ProposalKind, TreatyKind};

        let mut w = World::new(36, 42, MapSize::Classic).unwrap();
        // Default new game starts with 2 founding countries and market 2 independent.
        assert_eq!(w.countries.list.len(), 2);
        assert_eq!(w.countries.country_of(0), Some(CountryId(0)));
        assert_eq!(w.countries.country_of(1), Some(CountryId(1)));
        assert_eq!(w.countries.country_of(2), None);
        w.check_invariants().unwrap();

        // Cooperation before membership (ferry + shipments).
        w.countries.record_cooperation(0, 2, true, true);
        w.countries.record_cooperation(1, 2, false, true);

        // Two competing accession offers for settlement 2; first resolves, second must be rejected on revalidation.
        let p_a = w.countries.propose(
            ProposalKind::Accession,
            0,
            2,
            Some(CountryId(0)),
            "",
            300,
            vec![0, 2],
            100,
        );
        let p_b = w.countries.propose(
            ProposalKind::Accession,
            1,
            2,
            Some(CountryId(1)),
            "",
            250,
            vec![1, 2],
            100,
        );
        w.countries.cast_vote(p_a, 0, true);
        w.countries.cast_vote(p_a, 2, true);
        w.countries.cast_vote(p_b, 1, true);
        w.countries.cast_vote(p_b, 2, true);
        assert!(w.countries.resolve_proposal(p_a, 10));
        assert!(
            !w.countries.resolve_proposal(p_b, 11),
            "competing accession must fail revalidation once already a member"
        );
        assert_eq!(w.countries.country_of(2), Some(CountryId(0)));

        // Voluntary withdrawal returns settlement 2 to independence.
        let p_w = w.countries.propose(
            ProposalKind::Withdraw,
            2,
            2,
            Some(CountryId(0)),
            "",
            0,
            vec![2],
            100,
        );
        w.countries.cast_vote(p_w, 2, true);
        assert!(w.countries.resolve_proposal(p_w, 12));
        assert_eq!(w.countries.country_of(2), None);

        // Failed founding vote (one no vote), then successful 3rd country charter.
        let p_fail = w.countries.propose(
            ProposalKind::FoundCountry,
            2,
            2,
            None,
            "Failed Pact",
            200,
            vec![2],
            100,
        );
        w.countries.cast_vote(p_fail, 2, false);
        assert!(!w.countries.resolve_proposal(p_fail, 13));

        let p_ok = w.countries.propose(
            ProposalKind::FoundCountry,
            2,
            2,
            None,
            "Riverbend Free Charter",
            200,
            vec![2],
            100,
        );
        w.countries.cast_vote(p_ok, 2, true);
        assert!(w.countries.resolve_proposal(p_ok, 14));
        assert_eq!(w.countries.list.len(), 3);
        assert_eq!(w.countries.country_of(2), Some(CountryId(2)));

        // Pairwise treaty & conserved volunteer militia call-up + disband.
        assert!(w
            .countries
            .sign_treaty(CountryId(0), CountryId(1), TreatyKind::TradeAccess, 15));
        assert!(w.countries.mobilize_militia(
            CountryId(0),
            MilitiaDuty::GuardCrossing,
            vec![0, 1, 2],
            20,
            5,
            &mut w.economy.markets[0],
            &mut w.economy.ledger,
        ));
        w.check_invariants().unwrap();
        for _ in 0..8 {
            w.step(false);
        }
        assert!(!w.countries.militias[0].active);
        w.check_invariants().unwrap();
    }

    #[test]
    fn m5_qi_veins_dao_discovery_scrolls_and_nudge() {
        let mut w = World::new(16, 77, MapSize::Classic).unwrap();
        assert_eq!(w.qi.veins.len(), 6);
        assert_eq!(w.qi.dao_table.len(), 6);
        assert!(w.qi.nudge_agent_to_vein(0, 0));

        // Absorb conserved Qi from vein 0 -> reach QiCondensation -> discover Dao technique -> inscribe scroll.
        let drawn = w.qi.cultivate_at_vein(0, 0, 40.0);
        assert!(drawn >= 30.0);
        assert_eq!(w.qi.agents[0].realm, crate::qi::Realm::QiCondensation);
        let tid =
            w.qi.experiment_dao(0)
                .expect("expected technique discovery");
        assert!(w.qi.inscribe_scroll(0, tid));
        assert_eq!(w.qi.dao_table[tid as usize].scroll_count, 1);
        assert!(w.qi.rumours_shared >= 1);
        w.check_invariants().unwrap();
    }

    #[test]
    fn m6_x25_tiered_scheduler_bit_exact_and_conserved() {
        let mut par = World::new(200, 42, MapSize::X25).unwrap();
        let mut ser = World::new(200, 42, MapSize::X25).unwrap();
        assert!(par.scheduler.enabled);
        // Place half of agents in distant wilderness chunks.
        let (w, h) = (par.map.width(), par.map.height());
        for a in 0..200 {
            if a % 2 == 1 {
                let x = w * (0.1 + ((a * 37) % 80) as f32 / 100.0);
                let y = h * (0.1 + ((a * 53) % 80) as f32 / 100.0);
                par.agents.x[a] = x;
                par.agents.y[a] = y;
                ser.agents.x[a] = x;
                ser.agents.y[a] = y;
            }
        }
        for _ in 0..24 {
            par.step(true);
            ser.step(false);
        }
        assert_eq!(par.state_digest(), ser.state_digest());
        assert!(
            par.scheduler.last_skipped > 0,
            "expected distant wilderness agents to use macro stride"
        );
        par.check_invariants().unwrap();
    }

    /// Scan for a scan-verified water band; shared by M10 fixtures.
    fn find_water_band_shores(w: &World) -> Option<((f32, f32), (f32, f32))> {
        for gy in (64..1856).step_by(16) {
            let y = gy as f32;
            let mut x = 64.0f32;
            while x < 2900.0 {
                if w.map.is_walkable(x, y) {
                    let run_start = x;
                    while x < 2900.0 && w.map.is_walkable(x, y) {
                        x += 16.0;
                    }
                    let a = (x - 8.0, y);
                    let water_start = x;
                    while x < 2900.0 && !w.map.is_walkable(x, y) {
                        x += 16.0;
                    }
                    let water_w = x - water_start;
                    if (60.0..400.0).contains(&water_w)
                        && w.map.is_walkable(x, y)
                        && x - run_start > 32.0
                    {
                        return Some((a, (x + 8.0, y)));
                    }
                } else {
                    x += 16.0;
                }
            }
        }
        None
    }

    #[test]
    fn m10_swimming_crosses_when_fit_drowns_when_exhausted_reproducibly() {
        // --- Crossing: a fit agent placed in the water paddles to the far shore,
        // burning energy on the way; displacement stays continuous (no teleport).
        let mut w = World::new(24, 42, MapSize::Classic).unwrap();
        let ((ax, ay), (bx, by)) = find_water_band_shores(&w).expect("fixture water band");
        let mid = ((ax + bx) * 0.5, ay);
        assert!(
            !w.map.is_walkable(mid.0, mid.1),
            "band midpoint must be water"
        );
        w.agents.x[0] = mid.0;
        w.agents.y[0] = mid.1;
        w.agents.energy[0] = 95.0;
        w.agents.health[0] = 95.0;
        // Player directive targets the far shore — swim steering honors it.
        w.directives
            .assign(0, vec![(bx + 24.0, by)], w.tick, &w.map)
            .expect("walkable directive target");
        let mut crossed = false;
        let mut max_jump = 0.0f32;
        let mut prev = (w.agents.x[0], w.agents.y[0]);
        for _ in 0..400 {
            w.step(false);
            let jump = (w.agents.x[0] - prev.0).hypot(w.agents.y[0] - prev.1);
            max_jump = max_jump.max(jump);
            prev = (w.agents.x[0], w.agents.y[0]);
            if w.map.is_walkable(w.agents.x[0], w.agents.y[0]) && w.agents.x[0] > mid.0 {
                crossed = true;
                break;
            }
        }
        assert!(crossed, "fit swimmer must reach the far shore");
        assert!(
            w.agents.energy[0] < 95.0,
            "swimming must burn energy: {}",
            w.agents.energy[0]
        );
        assert!(max_jump < 20.0, "swim displacement continuous: {max_jump}");
        assert!(w.agents.alive[0], "fit swimmer survives a short crossing");
        w.check_invariants().unwrap();

        // --- Drowning: an exhausted agent in open water dies, reproducibly.
        let death_ticks: Vec<u64> = (0..2)
            .map(|_| {
                let mut w = World::new(24, 42, MapSize::Classic).unwrap();
                let ((ax, ay), (bx, by)) = find_water_band_shores(&w).unwrap();
                let _ = bx;
                w.agents.x[0] = (ax + bx) * 0.5;
                w.agents.y[0] = ay;
                w.agents.energy[0] = 6.0;
                w.agents.health[0] = 30.0;
                let mut death_tick = None;
                for _ in 0..200 {
                    w.step(false);
                    if !w.agents.alive[0] {
                        death_tick = Some(w.tick);
                        break;
                    }
                }
                death_tick.expect("exhausted swimmer must drown")
            })
            .collect();
        assert_eq!(
            death_ticks[0], death_ticks[1],
            "drowning is deterministic arithmetic — identical worlds, identical death tick"
        );
    }

    #[test]
    fn m10_ferry_fares_flow_to_port_market_and_broke_agents_cannot_board() {
        let mut w = World::new(24, 42, MapSize::Classic).unwrap();
        let ((ax, ay), (bx, by)) = find_water_band_shores(&w).expect("fixture water band");
        let port_a = w.urban.build_port(0, ax, ay);
        w.urban.build_port(0, bx, by);
        let fare = w.catalog.rules.ferry_fare_copper;
        assert!(fare > 0, "catalog must price the ferry");

        // Agent 0 can pay; agent 1 is broke. Coin amounts are set by conserved
        // transfer through the market treasury — direct injection would violate
        // the ledger (initial+minted must equal coins in circulation).
        let need = fare + 5;
        let cur0 = w.agents.coins[0];
        let m0 = &mut w.economy.markets[0];
        m0.coins += cur0;
        w.agents.coins[0] = 0;
        m0.coins -= need;
        w.agents.coins[0] = need;
        let cur1 = w.agents.coins[1];
        w.economy.markets[0].coins += cur1;
        w.agents.coins[1] = 0;
        w.agents.x[0] = ax - 20.0;
        w.agents.y[0] = ay;
        w.agents.x[1] = ax - 20.0;
        w.agents.y[1] = ay;
        w.ferries
            .legs
            .insert(0, crate::urban::FerryLeg::ToPort { port: port_a });
        w.ferries
            .legs
            .insert(1, crate::urban::FerryLeg::ToPort { port: port_a });
        let market_coins_before = w.economy.markets[0].coins;
        let mut paid_boarded = false;
        let mut broke_gave_up = false;
        for _ in 0..900 {
            w.step(false);
            if matches!(
                w.ferries.legs.get(&0),
                Some(crate::urban::FerryLeg::Aboard { .. })
            ) {
                paid_boarded = true;
            }
            if w.ferries.legs.get(&1).is_none() {
                broke_gave_up = true;
            }
            if paid_boarded && broke_gave_up {
                break;
            }
        }
        assert!(paid_boarded, "paying agent must board");
        assert!(broke_gave_up, "broke agent's leg must cancel, never board");
        assert!(
            w.agents.coins[0] <= 5,
            "fare deducted from the paying agent: coins {}",
            w.agents.coins[0]
        );
        assert!(
            w.economy.markets[0].coins >= market_coins_before + fare,
            "fare must flow into the port market treasury"
        );
        w.check_invariants().unwrap();
    }

    #[test]
    fn m10_ferry_transports_agents_across_water_without_teleporting() {
        // M10 fixture per plan: two shores separated by a water band — port is founded,
        // ferry runs, ledger balances, no agent teleports.
        let mut w = World::new(24, 42, MapSize::Classic).unwrap();

        // Scan rows for a water band: walkable run -> unwalkable run (60-400u) -> walkable.
        let mut shores: Option<((f32, f32), (f32, f32))> = None;
        'rows: for gy in (64..1856).step_by(16) {
            let y = gy as f32;
            let mut x = 64.0f32;
            while x < 2900.0 {
                if w.map.is_walkable(x, y) {
                    // walkable run start; find its end
                    let run_start = x;
                    while x < 2900.0 && w.map.is_walkable(x, y) {
                        x += 16.0;
                    }
                    let a = (x - 8.0, y);
                    // unwalkable run
                    let water_start = x;
                    while x < 2900.0 && !w.map.is_walkable(x, y) {
                        x += 16.0;
                    }
                    let water_w = x - water_start;
                    if (60.0..400.0).contains(&water_w)
                        && w.map.is_walkable(x, y)
                        && x - run_start > 32.0
                    {
                        let b = (x + 8.0, y);
                        shores = Some((a, b));
                        break 'rows;
                    }
                } else {
                    x += 16.0;
                }
            }
        }
        let ((ax, ay), (bx, by)) =
            shores.expect("seed 42 classic must contain a scannable water band");

        // Fixture construction: found a port on each shore through the public API.
        let market = w.agents.home[0];
        let port_a = w.urban.build_port(market, ax, ay);
        let port_b = w.urban.build_port(market, bx, by);
        assert_ne!(port_a, port_b);

        // Ferry must actually sail: within one in-game day a ship crosses from one
        // port's shore waters toward the other port.
        let mut ship_crossed = false;
        for _ in 0..3000 {
            w.step(false);
            for ship in &w.urban.ships {
                let mid_x = (ax + bx) * 0.5;
                if (ship.x - mid_x).abs() < 40.0 {
                    ship_crossed = true;
                }
            }
            if ship_crossed {
                break;
            }
        }
        assert!(ship_crossed, "ferry never sailed across the water band");

        // --- Boarding: inject a ferry leg exactly as the water-block trigger would,
        // then verify the full mechanical loop end to end. The trigger itself correctly
        // fires only when A* cannot circumnavigate — on this seed's circumnavigable
        // bands it never fires (verified in diagnostics); genuine separation arrives
        // with M11 continents and the soak-level exit criteria measure it there.
        let mut w = World::new(24, 42, MapSize::Classic).unwrap();
        let port_a = w.urban.build_port(0, ax, ay);
        let port_b = w.urban.build_port(0, bx, by);
        // Agent 0 stands near port A with a ferry leg to it.
        w.agents.x[0] = ax - 60.0;
        w.agents.y[0] = ay;
        w.ferries
            .legs
            .insert(0, crate::urban::FerryLeg::ToPort { port: port_a });
        let mid_x = (ax + bx) * 0.5;
        let mut max_jump = 0.0f32;
        let mut boarded_seen = false;
        let mut disembarked_far = false;
        let mut utilization = 0u32;
        let mut prev = (w.agents.x[0], w.agents.y[0]);
        for _ in 0..3000 {
            w.step(false);
            let jump = (w.agents.x[0] - prev.0).hypot(w.agents.y[0] - prev.1);
            if jump > max_jump {
                max_jump = jump;
            }
            prev = (w.agents.x[0], w.agents.y[0]);
            if matches!(
                w.ferries.legs.get(&0),
                Some(crate::urban::FerryLeg::Aboard { .. })
            ) {
                boarded_seen = true;
            }
            if w.ferries.legs.get(&0).is_none() && w.agents.x[0] > mid_x {
                disembarked_far = true;
            }
            utilization = utilization.max(w.urban.ships.iter().map(|s| s.trips_completed).sum());
            if disembarked_far {
                break;
            }
        }
        assert!(boarded_seen, "agent must board the ferry at the port");
        assert!(
            disembarked_far,
            "agent must disembark on the far shore with the leg cleared"
        );
        assert!(utilization >= 1, "ferry must complete trips");
        assert!(
            max_jump < 80.0,
            "no teleporting: max per-tick displacement {max_jump}"
        );
        w.check_invariants().unwrap();
        let _ = port_b;
    }

    #[test]
    fn m7_drag_directive_reaches_goal_yields_on_critical_and_expires() {
        let mut w = World::new(24, 42, MapSize::Classic).unwrap();
        // Start agent 0 at market 0 (walkable homeland) and pick a walkable point ~520 units away.
        let (sx, sy) = (w.economy.markets[0].x, w.economy.markets[0].y);
        w.agents.x[0] = sx;
        w.agents.y[0] = sy;
        w.agents.hunger[0] = 5.0;
        w.agents.energy[0] = 95.0;
        w.agents.health[0] = 100.0;

        // Build a 520-unit walkable path from (sx, sy).
        let mut goal = (sx, sy);
        let mut path = Vec::new();
        for &(dx, dy) in &[(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let mut pts = Vec::new();
            let mut ok = true;
            for step in 1..=11 {
                let (px, py) = w.map.clamp_pos(
                    sx + dx * (step as f32 * 50.0),
                    sy + dy * (step as f32 * 50.0),
                );
                if !w.map.is_walkable(px, py) {
                    ok = false;
                    break;
                }
                pts.push((px, py));
            }
            if ok {
                goal = *pts.last().unwrap();
                path = pts;
                break;
            }
        }
        assert!(
            !path.is_empty(),
            "expected a 550-unit walkable path in homeland"
        );
        let accepted = w.direct_agent(0, path).unwrap();
        assert!(accepted >= 10);

        // Verify inspect_agent reports deep fields + active directive.
        let insp = w.inspect_agent(0).unwrap();
        assert_eq!(insp.directive_remaining, accepted);
        assert!(insp.directive_expires_tick.is_some());
        assert!(!insp.qi_realm.is_empty());

        // Run ticks until the directed agent completes the directive (reaches 500+ unit path end).
        // Budget calibrated for post-M8 physics: terrain speed multipliers (0.55-0.72 on this
        // seed's route) yield ~1.8 units/tick effective speed, so 550 units needs ~320 ticks.
        let mut arrived_dist = f32::MAX;
        for _ in 0..420 {
            w.agents.hunger[0] = 5.0;
            w.agents.energy[0] = 95.0;
            w.step(false);
            if w.directives.get(0).is_none() {
                arrived_dist = (w.agents.x[0] - goal.0).hypot(w.agents.y[0] - goal.1);
                break;
            }
        }
        assert!(
            arrived_dist < 25.0,
            "directed agent did not reach 500+ unit path end: remaining dist {arrived_dist}"
        );
        assert!(
            w.directives.get(0).is_none(),
            "completed directive must clear"
        );

        // Advance past cooldown and verify critical survival need interrupts directive.
        for _ in 0..20 {
            w.step(false);
        }
        let (ax, ay) = (w.agents.x[0], w.agents.y[0]);
        w.direct_agent(0, vec![(ax + 100.0, ay)]).unwrap();
        assert!(w.directives.get(0).is_some());
        // Critical injury (health is a vital, not a conserved good, and never regenerates
        // within a tick) — an unresolvable critical need the directive must yield to.
        w.agents.health[0] = 20.0;
        w.step(false);
        assert!(
            w.directives.get(0).is_none(),
            "critical need must interrupt active player directive"
        );
        w.check_invariants().unwrap();
    }

    #[test]
    fn m9_trails_emerge_concentrated_grant_speed_bonus_and_stay_conserved() {
        // --- Emergence: two in-game days of natural traffic wear visible but sparse trails.
        let mut w = World::new(32, 42, MapSize::Classic).unwrap();
        for _ in 0..6000 {
            w.step(false);
        }
        let visible = w.roads.visible_footpath_count();
        assert!(
            visible > 0,
            "two days of town traffic must wear at least one visible trail cell"
        );
        let total_cells = (w.roads.cols * w.roads.rows) as f32;
        assert!(
            (visible as f32) < total_cells * 0.25,
            "trails must be corridors, not everywhere: {visible} of {total_cells}"
        );
        // Hotspots anchor near traffic endpoints (markets or resource patches), not wilderness.
        let spots = w.roads.visible_hotspots(8);
        assert!(!spots.is_empty());
        let (hx, hy) = (spots[0][0], spots[0][1]);
        let near_endpoint = w
            .economy
            .markets
            .iter()
            .map(|m| (m.x, m.y))
            .chain(w.economy.patches.iter().map(|p| (p.x, p.y)))
            .any(|(ex, ey)| (hx - ex).hypot(hy - ey) < 700.0);
        assert!(
            near_endpoint,
            "top trail hotspot ({hx},{hy}) must anchor near inhabited traffic"
        );
        // The catalog bonus is available at the hotspot within its documented cap.
        let bonus = w
            .roads
            .speed_bonus_at(hx, hy, w.catalog.rules.trail_speed_bonus);
        assert!(bonus > 1.0, "visible trail must grant speed bonus");
        assert!(bonus <= 1.0 + w.catalog.rules.trail_speed_bonus + 1e-6);
        w.check_invariants().unwrap();

        // --- Coupling: trail speed bonus measurably increases travel speed (A/B by seed).
        // Diagnosis showed a hungry agent placed 200u from the market forages with a stable
        // action/target and walks sustainedly. Saturate all trail cells near its start so the
        // trailed run moves on-trail wherever it goes; compare displacement after 50 ticks.
        fn journey_disp(saturate: bool) -> f32 {
            let mut w = World::new(24, 42, MapSize::Classic).unwrap();
            let sx = w.economy.markets[0].x + 200.0;
            let sy = w.economy.markets[0].y;
            assert!(w.map.is_walkable(sx, sy), "fixture start must be walkable");
            w.agents.x[0] = sx;
            w.agents.y[0] = sy;
            if saturate {
                // Pre-wear every trail cell within 400u of the start, as sustained traffic would.
                for idx in 0..(w.roads.cols * w.roads.rows) {
                    let (cx, cy) = w.roads.cell_center(idx);
                    if (cx - sx).hypot(cy - sy) <= 400.0 {
                        w.roads.trails.insert(idx, 1.0);
                    }
                }
            }
            for _ in 0..50u64 {
                w.agents.hunger[0] = 55.0;
                w.agents.energy[0] = 90.0;
                w.step(false);
            }
            (w.agents.x[0] - sx).hypot(w.agents.y[0] - sy)
        }
        let baseline = journey_disp(false);
        let trailed = journey_disp(true);
        assert!(
            baseline > 30.0,
            "probe agent must actually travel for a meaningful measurement: {baseline}"
        );
        assert!(
            trailed > baseline * 1.04,
            "saturated trails must measurably speed travel: baseline {baseline}, trailed {trailed}"
        );
    }

    #[test]
    fn m8_terrain_speed_ranking_hills_slope_and_awareness_sensors() {
        use neat_core::Compiled;
        use sim_catalog::TerrainId;

        let mut w = World::new(32, 42, MapSize::Classic).unwrap();
        // Verify hills band exists in catalog & generated map, and catalog speed ranking matches.
        let hills_def = w
            .catalog
            .terrain(TerrainId(7))
            .expect("hills terrain must exist in catalog");
        assert_eq!(hills_def.key, "hills");
        assert!(hills_def.speed_mult > 0.65 && hills_def.speed_mult < 0.88);

        // Scan classic map to locate sample coordinates for multiple terrain classes.
        let mut found: BTreeMap<u8, (f32, f32)> = BTreeMap::new();
        for gy in (32..1888).step_by(24) {
            for gx in (32..3040).step_by(24) {
                let s = w.map.sample(gx as f32, gy as f32);
                found.entry(s.terrain.0).or_insert((gx as f32, gy as f32));
            }
        }
        assert!(found.contains_key(&0), "expected deep water on classic map");
        assert!(found.contains_key(&7), "expected hills band on classic map");
        assert!(found.contains_key(&5) || found.contains_key(&4));

        // Zero-slope effective_speed_mult must equal catalog speed_mult for every discovered terrain.
        for (&tid, &(x, y)) in &found {
            let expected = w.catalog.terrain(TerrainId(tid)).unwrap().speed_mult;
            let got = w.map.effective_speed_mult(&w.catalog, x, y, 0.0, 0.0);
            assert!(
                (got - expected).abs() < 1e-5,
                "terrain {tid}: expected {expected}, got {got}"
            );
        }

        // Slope cost: uphill slower than flat, downhill faster than flat, cliff impassable (0.0).
        let uphill = WorldMap::slope_speed_mult(0.0020);
        let flat = WorldMap::slope_speed_mult(0.0);
        let downhill = WorldMap::slope_speed_mult(-0.0020);
        let cliff = WorldMap::slope_speed_mult(crate::map::CLIFF_SLOPE);
        assert!(uphill < flat && flat < downhill);
        assert_eq!(cliff, 0.0);

        // Sensor correctness: place agent on a discovered non-water terrain & verify TERRAIN_COST_HERE.
        let (gx, gy) = found[&7];
        w.agents.x[0] = gx;
        w.agents.y[0] = gy;
        w.agents.action[0] = ActionId::REST;
        w.agents.target[0] = crate::agents::NO_TARGET;
        let sf = decide::build_sensors(&w, 0);
        let here = sf.get(SensorId::TERRAIN_COST_HERE);
        assert!(
            here > 0.0 && here <= 1.0,
            "TERRAIN_COST_HERE out of normalized range: {here}"
        );

        // Find a shore cell adjacent to deep water and point agent toward water -> WATER_AHEAD == 1.0.
        let mut shore: Option<(f32, f32, f32, f32)> = None;
        'outer: for gy in (64..1856).step_by(24) {
            for gx in (64..3008).step_by(24) {
                let (x, y) = (gx as f32, gy as f32);
                if w.map.is_walkable(x, y) && !w.map.is_walkable(x + 32.0, y) {
                    shore = Some((x, y, x + 64.0, y));
                    break 'outer;
                }
            }
        }
        if let Some((sx, sy, wx, wy)) = shore {
            w.agents.x[0] = sx;
            w.agents.y[0] = sy;
            // Point market 0 at the water coordinate so resolve_destination aims straight into water.
            w.economy.markets[0].x = wx;
            w.economy.markets[0].y = wy;
            w.agents.action[0] = ActionId::REST;
            w.agents.target[0] = 0;
            let sf_water = decide::build_sensors(&w, 0);
            assert_eq!(
                sf_water.get(SensorId::WATER_AHEAD),
                1.0,
                "agent facing deep water must fire WATER_AHEAD"
            );
            let insp = w.inspect_agent(0).unwrap();
            assert_eq!(insp.terrain_sensors.len(), 5);
        }

        // Mutation integration: genomes can wire TERRAIN_SENSORS and compiled eval stays finite & deterministic.
        let mut g = w.genomes[0].clone();
        let mut inn = w.innovations.clone();
        let mut rng = Rng(999);
        for _ in 0..80 {
            g.mutate(&SensorId::TERRAIN_SENSORS, &mut inn, &mut rng);
        }
        let has_terrain_node = g.nodes.iter().any(|n| {
            matches!(
                n.key,
                neat_core::NodeKey::Sensor(s) if SensorId::TERRAIN_SENSORS.contains(&s)
            )
        });
        assert!(
            has_terrain_node,
            "mutations should wire new terrain sensors into genome"
        );
        let compiled = Compiled::compile(&g, FAMILY_COUNT as u16);
        let mut out = [0.0f32; FAMILY_COUNT];
        compiled.evaluate(&sf, &mut out);
        assert!(out.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn berry_conservation_holds_when_agents_forage_fish_for_food() {
        // Regression for issue #123: foraging nutrition goods other than berries
        // (fish, nutrition 45) used to corrupt conservation because the generic food
        // pool was audited as berry commodity stock. The fix accounts conversion-into-
        // food at the boundary. Seed 43 first violated at tick 10894; 30k ticks covers
        // the three original violation clusters.
        let mut w = World::new(32, 43, MapSize::Classic).unwrap();
        let mut foraged_fish = false;
        for _ in 0..30000u32 {
            w.step(false);
            if !foraged_fish {
                foraged_fish = w
                    .economy
                    .patches
                    .iter()
                    .any(|p| p.good == crate::GoodId::FISH && p.stock < p.capacity);
            }
        }
        assert!(
            foraged_fish,
            "fixture must exercise fish harvesting — the original violation path"
        );
        w.check_invariants().unwrap();
    }

    #[test]
    fn m10_water_demand_detection_reports_and_routes_to_ferry() {
        // The demand-driven trigger: an agent whose straight-line journey crosses
        // significant water generates port-founding demand hits, and routes to the
        // ferry when a port network exists — even though A* would happily circumnavigate.
        let mut w = World::new(24, 42, MapSize::Classic).unwrap();
        let ((ax, ay), (bx, by)) = find_water_band_shores(&w).expect("fixture water band");
        // Relocate patch 0 across the band and send agent 0 foraging at it: the
        // straight line crosses the band, demand must register.
        let mid_x = (ax + bx) * 0.5;
        w.economy.patches[0].x = bx + 40.0;
        w.economy.patches[0].y = by;
        w.agents.x[0] = ax - 30.0;
        w.agents.y[0] = ay;
        w.agents.hunger[0] = 55.0;
        w.agents.food[0] = 0;
        w.agents.action[0] = crate::ActionId::FORAGE;
        w.agents.target[0] = 0;
        let mut hits_seen = 0u32;
        for _ in 0..40 {
            w.step(false);
            hits_seen = hits_seen.max(w.urban.water_blocks.iter().map(|wb| wb.hits).sum());
        }
        assert!(
            hits_seen >= 1,
            "straight-line water crossing must register demand hits"
        );
        assert!(
            w.urban.water_blocks.iter().any(|wb| wb.x > mid_x - 200.0),
            "demand must be located at the water, not the origin"
        );

        // With a port network in place and all nutrition across the water, the
        // population's only food path crosses the band — cross-water journeys must
        // produce ferry legs ecosystem-wide over a longer window. (Individual brain
        // choices are neural and can't be fixture-forced; the mechanism is verified
        // at population scale, the downstream loop by the injection fixture.)
        let port_a = w.urban.build_port(0, ax, ay);
        w.urban.build_port(0, bx, by);
        for p in w.economy.patches.iter_mut() {
            p.x = bx + 40.0;
            p.y = by;
        }
        for m in w.economy.markets.iter_mut() {
            m.stock[crate::GoodId::BERRIES.0 as usize] = 0;
        }
        for i in 0..w.agents.len() {
            w.agents.x[i] = ax - 30.0;
            w.agents.y[i] = ay;
            w.agents.home[i] = 0;
            w.agents.coins[i] = 20;
        }
        let mut legs_seen = 0usize;
        for _ in 0..600 {
            for i in 0..w.agents.len() {
                if w.agents.alive[i] {
                    w.agents.hunger[i] = w.agents.hunger[i].max(60.0);
                }
            }
            w.step(false);
            legs_seen = legs_seen.max(w.ferries.legs.len());
            if legs_seen > 0 {
                break;
            }
        }
        assert!(
            legs_seen > 0,
            "cross-water food pressure with a port network must produce ferry legs"
        );
        let _ = port_a;
    }

    #[test]
    fn m10_fishing_boats_triple_yield_and_shallow_safety() {
        // --- Crafting: 4 timber conserved through the ledger, ownership recorded.
        let mut w = World::new(24, 42, MapSize::Classic).unwrap();
        let timber_before = w.economy.markets[0].stock[crate::GoodId::TIMBER.0 as usize];
        assert!(timber_before >= 4, "fixture market needs timber");
        w.agents.x[0] = w.economy.markets[0].x;
        w.agents.y[0] = w.economy.markets[0].y;
        w.execute_arrived_action(0, crate::ActionId::CRAFT_BOAT, 0);
        assert!(w.boats.contains(&0), "craft must grant boat ownership");
        assert_eq!(
            w.economy.markets[0].stock[crate::GoodId::TIMBER.0 as usize],
            timber_before - 4,
            "timber consumed through the ledger"
        );
        // Second craft refuses — one boat per agent.
        w.execute_arrived_action(0, crate::ActionId::CRAFT_BOAT, 0);
        assert_eq!(
            w.economy.markets[0].stock[crate::GoodId::TIMBER.0 as usize],
            timber_before - 4,
            "no double-crafting"
        );
        w.check_invariants().unwrap();

        // --- Yield: boated agents land 3 portions per trip, shore fishers 1.
        let fish_pid = w
            .economy
            .patches
            .iter()
            .position(|p| p.good == crate::GoodId::FISH)
            .expect("fixture needs a fish patch");
        let food_before = w.agents.food[0];
        w.execute_arrived_action(0, crate::ActionId::FISH, fish_pid as u32);
        assert_eq!(
            w.agents.food[0] - food_before,
            3,
            "boated fishing lands triple portions"
        );
        let food1 = w.agents.food[1];
        w.execute_arrived_action(1, crate::ActionId::FISH, fish_pid as u32);
        assert_eq!(w.agents.food[1] - food1, 1, "shore fishing lands one");
        w.check_invariants().unwrap();

        // --- Swim efficiency: in deep water a boated agent burns energy at half the
        // rate of a swimmer. Positional state: standing in deep water IS swimming.
        let mut w2 = World::new(24, 42, MapSize::Classic).unwrap();
        let mut deep_pos = None;
        'scan: for gy in (64..1856).step_by(8) {
            for gx in (64..2944).step_by(8) {
                if !w2.map.is_walkable(gx as f32, gy as f32) {
                    deep_pos = Some((gx as f32, gy as f32));
                    break 'scan;
                }
            }
        }
        let Some((sx, sy)) = deep_pos else {
            eprintln!("no deep water on this fixture map — skipping swim case");
            return;
        };
        w2.boats.insert(0);
        for agent in [0usize, 1usize] {
            w2.agents.x[agent] = sx;
            w2.agents.y[agent] = sy;
            w2.agents.energy[agent] = 50.0;
            w2.agents.action[agent] = crate::ActionId::REST;
            w2.agents.target[agent] = u32::MAX;
        }
        let e0 = w2.agents.energy[0];
        let e1 = w2.agents.energy[1];
        for _ in 0..10 {
            w2.step(false);
            // Keep them pinned in deep water (they may try to paddle ashore).
            for agent in [0usize, 1usize] {
                w2.agents.x[agent] = sx;
                w2.agents.y[agent] = sy;
            }
        }
        let burn_boated = e0 - w2.agents.energy[0];
        let burn_swimmer = e1 - w2.agents.energy[1];
        assert!(
            burn_swimmer > burn_boated * 1.5,
            "boat must roughly halve swim energy burn: boated {burn_boated} vs swimmer {burn_swimmer}"
        );
    }

    #[test]
    fn m10_sea_lane_trade_routes_cross_water_through_ferry_composition() {
        // Sea lanes need no parallel transport system: TRADE_ROUTE resolves to the
        // destination market position, the movement loop is action-agnostic, and the
        // demand-driven water detection routes the trader onto the ferry network
        // exactly as it routes any other cross-water journey. This test proves the
        // composition chain directly — trader across water, trade action, ferry leg.
        let mut w = World::new(24, 42, MapSize::Classic).unwrap();
        let ((ax, ay), (bx, by)) = find_water_band_shores(&w).expect("fixture water band");

        // Port network on both shores (fixture construction through the public API).
        w.urban.build_port(0, ax, ay);
        w.urban.build_port(0, bx, by);

        // Trader stands on the near shore; market 0 is relocated across the band
        // (position is not conserved state — same fixture pattern as patch relocation
        // in the demand-detection test). The straight line to the market crosses the
        // band. Cargo and coins mean nothing but geography gates the journey.
        w.economy.markets[0].x = bx + 40.0;
        w.economy.markets[0].y = by;
        w.agents.x[0] = ax - 30.0;
        w.agents.y[0] = ay;
        // Ports are owned by market 0, so the trader's home must be market 0 —
        // ferry routing only engages for ports operated by the home market.
        w.agents.home[0] = 0;
        w.agents.coins[0] = 40;
        w.agents.cargo_kind[0] = crate::GoodId::TIMBER;
        w.agents.cargo[0] = 4;
        w.agents.hunger[0] = 20.0;
        w.agents.action[0] = crate::ActionId::TRADE_ROUTE;
        w.agents.target[0] = 0;

        // Step until the water-demand detection turns the crossing into a ferry leg.
        let mut leg_seen = false;
        for _ in 0..200 {
            // Pin the assignment: brains re-decide, but the composition question is
            // about movement mechanics given the assignment, not neural choice.
            if w.ferries.legs.get(&0).is_none() {
                w.agents.action[0] = crate::ActionId::TRADE_ROUTE;
                w.agents.target[0] = 0;
            }
            w.step(false);
            if w.ferries.legs.contains_key(&0) {
                leg_seen = true;
                break;
            }
        }
        assert!(
            leg_seen,
            "TRADE_ROUTE across water must route through the ferry network"
        );
    }
}
