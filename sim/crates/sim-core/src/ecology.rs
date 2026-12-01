//! Owned wildlife & carcass subsystem driven by Catalog species definitions.
//!
//! M3 features:
//! - Per-animal NEAT brains (4 outputs: Graze, HuntPrey, Flee, ReturnDen)
//! - Den ranges, age-scaled lethality, and habitat-bounded reproduction (zero extinction)
//! - Finite conserved carcasses with meat portions and natural decay
use neat_core::{Compiled, Genome, Innovations, Rng, SensorFrame, SensorId};
use serde::{Deserialize, Serialize};
use sim_catalog::{ActionId, Catalog, SpeciesDef, SpeciesId};

use crate::{map::WorldMap, spatial::SpatialGrid};

pub const ANIMAL_OUTPUTS: u16 = 4;
pub const ANIMAL_SENSORS: [SensorId; 5] = [
    SensorId::HUNGER,
    SensorId::HEALTH,
    SensorId::NIGHT,
    SensorId::DREAD,
    SensorId::NEAR_PREY,
];
pub const ADULT_AGE_TICKS: u32 = 600;
pub const DEN_RANGE: f32 = 320.0;
pub const CARCASS_DECAY_TICKS: u32 = 900;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Animal {
    pub id: u32,
    pub species: SpeciesId,
    pub x: f32,
    pub y: f32,
    pub den_x: f32,
    pub den_y: f32,
    pub health: f32,
    pub hunger: f32,
    pub age_ticks: u32,
    pub repro_cooldown: u32,
    pub young: bool,
    pub alive: bool,
    pub action: ActionId,
    pub heading: f32,
    pub genome: Genome,
}

impl Animal {
    /// Age-scaled lethality: young animals are weak; mature predators reach full strength.
    pub fn lethality(&self, sp: &SpeciesDef) -> f32 {
        if !sp.predator {
            return 0.0;
        }
        let maturity = if self.young {
            0.35
        } else {
            (0.65 + 0.35 * (self.age_ticks as f32 / ADULT_AGE_TICKS as f32).min(1.0)).min(1.0)
        };
        (sp.max_health as f32 * 0.22) * maturity
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Carcass {
    pub id: u32,
    pub species: SpeciesId,
    pub x: f32,
    pub y: f32,
    pub portions: u32,
    pub decay_ticks: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Ecology {
    pub animals: Vec<Animal>,
    pub carcasses: Vec<Carcass>,
    pub next_carcass_id: u32,
    pub innovations: Innovations,
    #[serde(skip)]
    pub brains: Vec<Compiled>,
}

/// Summary of ledger-relevant ecology events produced during `Ecology::step`.
#[derive(Clone, Debug, Default)]
pub struct EcologyStepReport {
    pub meat_spawned: u64,
    pub meat_decayed: u64,
    pub agent_damage: Vec<(usize, f32)>,
}

impl Ecology {
    pub fn seed_initial(map: &WorldMap, catalog: &Catalog, count: usize, rng: &mut Rng) -> Self {
        let mut animals = Vec::with_capacity(count);
        let mut brains = Vec::with_capacity(count);
        let mut innovations = Innovations::default();
        if catalog.species.is_empty() {
            return Self::default();
        }
        for i in 0..count {
            let mut x = map.width() * (0.1 + 0.8 * rng.unit());
            let mut y = map.height() * (0.1 + 0.8 * rng.unit());
            for _ in 0..12 {
                if map.is_walkable(x, y) {
                    break;
                }
                x = map.width() * (0.1 + 0.8 * rng.unit());
                y = map.height() * (0.1 + 0.8 * rng.unit());
            }
            let sp = &catalog.species[i % catalog.species.len()];
            let young = rng.unit() < 0.2;
            let genome = Genome::minimal(&ANIMAL_SENSORS, ANIMAL_OUTPUTS, &mut innovations, rng);
            let brain = Compiled::compile(&genome, ANIMAL_OUTPUTS);
            animals.push(Animal {
                id: i as u32,
                species: SpeciesId(sp.id),
                x,
                y,
                den_x: x,
                den_y: y,
                health: sp.max_health as f32,
                hunger: 15.0,
                age_ticks: if young { 0 } else { ADULT_AGE_TICKS },
                repro_cooldown: 200,
                young,
                alive: true,
                action: ActionId::REST,
                heading: rng.unit() * std::f32::consts::TAU,
                genome,
            });
            brains.push(brain);
        }
        Self {
            animals,
            carcasses: Vec::new(),
            next_carcass_id: 0,
            innovations,
            brains,
        }
    }

    pub fn rebuild_brains(&mut self) {
        self.brains = self
            .animals
            .iter()
            .map(|a| Compiled::compile(&a.genome, ANIMAL_OUTPUTS))
            .collect();
    }

    /// Kill an animal and spawn a finite carcass, returning the meat portions added to the world.
    pub fn kill_animal(&mut self, animal_idx: usize, catalog: &Catalog) -> u64 {
        let Some(a) = self.animals.get_mut(animal_idx) else {
            return 0;
        };
        if !a.alive {
            return 0;
        }
        a.alive = false;
        a.health = 0.0;
        let portions = catalog
            .species(a.species)
            .map(|s| s.meat_portions)
            .unwrap_or(2);
        if portions > 0 {
            let cid = self.next_carcass_id;
            self.next_carcass_id = self.next_carcass_id.wrapping_add(1);
            self.carcasses.push(Carcass {
                id: cid,
                species: a.species,
                x: a.x,
                y: a.y,
                portions,
                decay_ticks: CARCASS_DECAY_TICKS,
            });
        }
        portions as u64
    }

    pub fn total_carcass_meat(&self) -> u64 {
        self.carcasses.iter().map(|c| c.portions as u64).sum()
    }

    pub fn alive_count(&self) -> usize {
        self.animals.iter().filter(|a| a.alive).count()
    }

    pub fn species_alive_counts(&self, catalog: &Catalog) -> Vec<usize> {
        let mut counts = vec![0usize; catalog.species.len()];
        for a in &self.animals {
            if a.alive {
                let idx = a.species.0 as usize;
                if idx < counts.len() {
                    counts[idx] += 1;
                }
            }
        }
        counts
    }

    /// Compute predator dread intensity in [0, 1] at a world position.
    pub fn predator_dread_at(
        &self,
        spatial: &SpatialGrid,
        catalog: &Catalog,
        x: f32,
        y: f32,
    ) -> f32 {
        let mut max_dread = 0.0f32;
        for aid in spatial.animals_near(x, y, 240.0, 12) {
            let Some(a) = self.animals.get(aid as usize) else {
                continue;
            };
            if !a.alive {
                continue;
            }
            let Some(sp) = catalog.species(a.species) else {
                continue;
            };
            if !sp.predator {
                continue;
            }
            let dist = (a.x - x).hypot(a.y - y);
            let proximity = (1.0 - dist / 240.0).clamp(0.0, 1.0);
            let threat = (a.lethality(sp) / 25.0).clamp(0.2, 1.0);
            max_dread = max_dread.max(proximity * threat);
        }
        max_dread
    }

    pub fn step(
        &mut self,
        map: &WorldMap,
        catalog: &Catalog,
        spatial: &SpatialGrid,
        hour: f32,
        dt: f32,
        rng: &mut Rng,
    ) -> EcologyStepReport {
        if self.brains.len() != self.animals.len() {
            self.rebuild_brains();
        }
        let mut report = EcologyStepReport::default();
        let night = if !(6.0..20.0).contains(&hour) {
            1.0
        } else {
            0.0
        };
        let mut pending_kills: Vec<usize> = Vec::new();
        let mut species_counts = self.species_alive_counts(catalog);
        let target_per_species = (self.animals.len() / catalog.species.len().max(1)).max(4);

        let n = self.animals.len();
        for i in 0..n {
            if !self.animals[i].alive {
                continue;
            }
            let sp_id = self.animals[i].species;
            let Some(sp) = catalog.species(sp_id) else {
                continue;
            };
            let ax = self.animals[i].x;
            let ay = self.animals[i].y;
            let den_dist = (self.animals[i].den_x - ax).hypot(self.animals[i].den_y - ay);

            self.animals[i].age_ticks = self.animals[i].age_ticks.saturating_add(1);
            if self.animals[i].young && self.animals[i].age_ticks >= ADULT_AGE_TICKS {
                self.animals[i].young = false;
            }
            self.animals[i].repro_cooldown = self.animals[i].repro_cooldown.saturating_sub(1);
            self.animals[i].hunger = (self.animals[i].hunger + dt * 0.25).min(100.0);

            // Check nearby hunters (agents) and prey (herbivores).
            let near_agents = spatial.agents_near(ax, ay, 180.0, 4);
            let dread = if near_agents.is_empty() { 0.0 } else { 1.0 };
            let mut prey_target: Option<(usize, f32, f32)> = None;
            if sp.predator && self.animals[i].hunger > 35.0 {
                for aid in spatial.animals_near(ax, ay, 220.0, 8) {
                    let j = aid as usize;
                    if j == i || !self.animals.get(j).map(|o| o.alive).unwrap_or(false) {
                        continue;
                    }
                    let other_sp = self.animals[j].species;
                    if catalog
                        .species(other_sp)
                        .map(|s| s.predator)
                        .unwrap_or(true)
                    {
                        continue;
                    }
                    // Keep at least 2 of every prey species alive as ecological floor.
                    if species_counts
                        .get(other_sp.0 as usize)
                        .copied()
                        .unwrap_or(0)
                        <= 2
                    {
                        continue;
                    }
                    prey_target = Some((j, self.animals[j].x, self.animals[j].y));
                    break;
                }
            }

            let mut sensors = SensorFrame::new();
            sensors.set(SensorId::HUNGER, self.animals[i].hunger / 100.0);
            sensors.set(
                SensorId::HEALTH,
                (self.animals[i].health / sp.max_health.max(1) as f32).clamp(0.0, 1.0),
            );
            sensors.set(SensorId::NIGHT, night);
            sensors.set(SensorId::DREAD, dread);
            sensors.set(
                SensorId::NEAR_PREY,
                if prey_target.is_some() { 1.0 } else { 0.0 },
            );

            let mut out = [0.0f32; ANIMAL_OUTPUTS as usize];
            self.brains[i].evaluate(&sensors, &mut out);
            // Bias den return when outside den range, and fleeing for herbivores near humans.
            if den_dist > DEN_RANGE {
                out[3] += 1.5;
            }
            if !sp.predator && dread > 0.5 {
                out[2] += 0.9;
            }
            if sp.predator && prey_target.is_some() && self.animals[i].hunger > 50.0 {
                out[1] += 0.8;
            }

            let mut best_act = 0usize;
            for k in 1..out.len() {
                if out[k] > out[best_act] {
                    best_act = k;
                }
            }

            let mut speed = sp.speed;
            match best_act {
                1 if sp.predator => {
                    if let Some((prey_idx, px, py)) = prey_target {
                        let dx = px - ax;
                        let dy = py - ay;
                        let dist = dx.hypot(dy);
                        self.animals[i].heading = dy.atan2(dx);
                        self.animals[i].action = ActionId::HUNT;
                        if dist < 18.0 {
                            let dmg = self.animals[i].lethality(sp);
                            self.animals[prey_idx].health -= dmg;
                            if self.animals[prey_idx].health <= 0.0 {
                                pending_kills.push(prey_idx);
                                self.animals[i].hunger = (self.animals[i].hunger - 45.0).max(0.0);
                            }
                        }
                    } else if let Some(&aid) = near_agents.first() {
                        // Predator threatens very close villagers if starving.
                        if self.animals[i].hunger > 75.0 && !self.animals[i].young {
                            report
                                .agent_damage
                                .push((aid as usize, self.animals[i].lethality(sp) * 0.35));
                        }
                    }
                }
                2 => {
                    speed *= 1.15;
                    self.animals[i].action = ActionId::EXPLORE_FRONTIER;
                    if rng.unit() < 0.25 {
                        self.animals[i].heading = (self.animals[i].heading + rng.signed() * 0.8)
                            .rem_euclid(std::f32::consts::TAU);
                    }
                }
                3 => {
                    let dx = self.animals[i].den_x - ax;
                    let dy = self.animals[i].den_y - ay;
                    self.animals[i].heading = dy.atan2(dx);
                    self.animals[i].action = ActionId::REST;
                }
                _ => {
                    self.animals[i].action = ActionId::FORAGE;
                    if !sp.predator {
                        self.animals[i].hunger = (self.animals[i].hunger - dt * 0.5).max(0.0);
                    }
                    if rng.unit() < 0.08 {
                        self.animals[i].heading = (self.animals[i].heading + rng.signed() * 1.1)
                            .rem_euclid(std::f32::consts::TAU);
                    }
                }
            }

            let nx = ax + self.animals[i].heading.cos() * speed * dt;
            let ny = ay + self.animals[i].heading.sin() * speed * dt;
            let (cx, cy) = map.clamp_pos(nx, ny);
            if map.is_walkable(cx, cy) {
                self.animals[i].x = cx;
                self.animals[i].y = cy;
            } else {
                self.animals[i].heading = (self.animals[i].heading + std::f32::consts::PI * 0.75)
                    .rem_euclid(std::f32::consts::TAU);
            }
        }

        for dead_idx in pending_kills {
            if let Some(a) = self.animals.get(dead_idx) {
                if a.alive {
                    let sidx = a.species.0 as usize;
                    if sidx < species_counts.len() {
                        species_counts[sidx] = species_counts[sidx].saturating_sub(1);
                    }
                }
            }
            report.meat_spawned += self.kill_animal(dead_idx, catalog);
        }

        // Habitat-bounded reproduction: reuse dead slots so species replenish cleanly without extinction.
        for i in 0..n {
            if self.animals[i].alive {
                continue;
            }
            let sp_id = self.animals[i].species;
            let sidx = sp_id.0 as usize;
            if species_counts.get(sidx).copied().unwrap_or(0) >= target_per_species {
                continue;
            }
            // Find a healthy mature parent of the same species to reproduce from.
            let parent_idx = (0..n).find(|&p| {
                self.animals[p].alive
                    && self.animals[p].species == sp_id
                    && !self.animals[p].young
                    && self.animals[p].repro_cooldown == 0
            });
            if let Some(p) = parent_idx {
                let mut child_genome = self.animals[p].genome.clone();
                child_genome.mutate(&ANIMAL_SENSORS, &mut self.innovations, rng);
                let child_brain = Compiled::compile(&child_genome, ANIMAL_OUTPUTS);
                let sp_hp = catalog.species(sp_id).map(|s| s.max_health).unwrap_or(40) as f32;
                let (px, py) = (self.animals[p].den_x, self.animals[p].den_y);
                self.animals[p].repro_cooldown = 400;
                self.animals[i] = Animal {
                    id: i as u32,
                    species: sp_id,
                    x: px,
                    y: py,
                    den_x: px,
                    den_y: py,
                    health: sp_hp,
                    hunger: 10.0,
                    age_ticks: 0,
                    repro_cooldown: 300,
                    young: true,
                    alive: true,
                    action: ActionId::REST,
                    heading: rng.unit() * std::f32::consts::TAU,
                    genome: child_genome,
                };
                self.brains[i] = child_brain;
                if sidx < species_counts.len() {
                    species_counts[sidx] += 1;
                }
            }
        }

        // Decay carcasses deterministically and account decayed meat back to Ledger.
        for c in &mut self.carcasses {
            c.decay_ticks = c.decay_ticks.saturating_sub(1);
            if c.decay_ticks == 0 && c.portions > 0 {
                report.meat_decayed += c.portions as u64;
                c.portions = 0;
            }
        }
        self.carcasses.retain(|c| c.portions > 0);

        report
    }
}
