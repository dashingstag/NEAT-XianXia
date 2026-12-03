//! Two-Stage NEAT Decision Engine:
//!   Stage 1: Single allocation-free forward pass scores all ActionFamilies (no 64-cap starvation).
//!   Stage 2: Deterministic spatial target picker resolves the best concrete action & target
//!            inside the highest-scoring feasible family.
use neat_core::{SensorFrame, SensorId};
use sim_catalog::{ActionId, FamilyId, GoodId};

use crate::{
    agents::{DecisionRecord, NO_TARGET},
    education::Aspiration,
    World,
};

pub const FAMILY_COUNT: usize = 6;

#[derive(Clone, Debug)]
pub struct Decision {
    pub agent: usize,
    pub family: FamilyId,
    pub action: ActionId,
    pub target: u32,
    pub good: GoodId,
    pub family_scores: [f32; FAMILY_COUNT],
    pub aspiration_opportunity: bool,
    pub aspiration_aligned: bool,
}

impl Decision {
    pub fn to_record(&self, tick: u64, outcome: Option<String>) -> DecisionRecord {
        DecisionRecord {
            tick,
            family: self.family,
            action: self.action,
            target: self.target,
            good: self.good,
            family_scores: self.family_scores.to_vec(),
            outcome,
        }
    }
}

pub fn build_sensors(world: &World, i: usize) -> SensorFrame {
    let mut s = SensorFrame::new();
    let a = &world.agents;
    let x = a.x[i];
    let y = a.y[i];
    let home = a.home[i] as usize;
    let near_patch = !world.spatial.patches_near(x, y, 360.0, 4).is_empty();
    let near_market = !world.spatial.markets_near(x, y, 220.0, 2).is_empty();
    let hour = world.hour_of_day();
    let night = if !(6.0..20.0).contains(&hour) {
        1.0
    } else {
        0.0
    };
    let sample = world.map.sample(x, y);
    let dread = world
        .ecology
        .predator_dread_at(&world.spatial, &world.catalog, x, y);
    let near_prey = nearest_huntable_animal(world, x, y, 320.0).is_some();
    let near_carcass = nearest_carcass(world, x, y, 360.0).is_some();
    let has_weapon = a.weapon[i] != 0;
    let asp_school = world
        .education
        .agents
        .get(i)
        .map(|p| {
            matches!(p.aspiration, Aspiration::Teacher | Aspiration::Scholar)
                && world.education.school_for_market(a.home[i], x, y).is_some()
        })
        .unwrap_or(false);

    s.set(SensorId::HUNGER, (a.hunger[i] / 100.0).clamp(0.0, 1.0));
    s.set(SensorId::ENERGY, (a.energy[i] / 100.0).clamp(0.0, 1.0));
    s.set(SensorId::HEALTH, (a.health[i] / 100.0).clamp(0.0, 1.0));
    s.set(
        SensorId::WALLET,
        ((a.coins[i] as f32) / 200.0).clamp(0.0, 1.0),
    );
    s.set(
        SensorId::LOAD_FRACTION,
        (a.cargo[i] as f32 / 8.0).clamp(0.0, 1.0),
    );
    s.set(
        SensorId::FOOD_STOCK,
        (a.food[i] as f32 / 4.0).clamp(0.0, 1.0),
    );
    s.set(SensorId::NEAR_PATCH, if near_patch { 1.0 } else { 0.0 });
    s.set(SensorId::NEAR_MARKET, if near_market { 1.0 } else { 0.0 });
    let demand = world
        .economy
        .markets
        .get(home)
        .map(|m| {
            let low = m.stock.iter().filter(|&&q| q < 25).count() as f32;
            (low / m.stock.len().max(1) as f32).clamp(0.0, 1.0)
        })
        .unwrap_or(0.0);
    s.set(SensorId::MARKET_DEMAND, demand);
    s.set(SensorId::NIGHT, night);
    s.set(
        SensorId::SHELTER_NEED,
        if a.energy[i] < 35.0 { 1.0 } else { 0.0 },
    );
    s.set(
        SensorId::SOCIAL_NEED,
        (1.0 - a.happiness[i]).clamp(0.0, 1.0),
    );
    s.set(
        SensorId::UNEXPLORED_NEAR,
        if world.explored.is_explored(&world.map, x + 256.0, y) {
            0.0
        } else {
            1.0
        },
    );
    s.set(SensorId::DREAD, dread);
    s.set(
        SensorId::QI_PRESSURE,
        sample.qi.max(world.qi.qi_pressure_at(a.x[i], a.y[i])),
    );
    s.set(
        SensorId::CONTINUITY,
        if a.action[i] != ActionId::REST {
            0.5
        } else {
            0.0
        },
    );
    s.set(SensorId::NEAR_PREY, if near_prey { 1.0 } else { 0.0 });
    s.set(SensorId::NEAR_CARCASS, if near_carcass { 1.0 } else { 0.0 });
    s.set(SensorId::HAS_WEAPON, if has_weapon { 1.0 } else { 0.0 });
    s.set(
        SensorId::ASPIRATION_SCHOOL,
        if asp_school { 1.0 } else { 0.0 },
    );
    let tr = world.guild.traits.get(i).copied().unwrap_or_default();
    s.set(SensorId::TRAIT_CURIOUS, tr.curious);
    s.set(SensorId::TRAIT_DARING, tr.daring);
    s.set(SensorId::TRAIT_CAUTIOUS, tr.cautious);
    s.set(
        SensorId::GUILD_MEMBER,
        if world.guild.is_member(i as u32) {
            1.0
        } else {
            0.0
        },
    );
    let (open_jobs, guild_rations) = world
        .guild
        .halls
        .iter()
        .find(|h| h.market == a.home[i])
        .map(|h| {
            let open = h
                .contracts
                .iter()
                .filter(|c| c.claimed_by_party.is_none() && !c.settled)
                .count();
            (
                if open > 0 { 1.0 } else { 0.0 },
                (h.rations as f32 / 20.0).clamp(0.0, 1.0),
            )
        })
        .unwrap_or((0.0, 0.0));
    s.set(SensorId::GUILD_JOBS_OPEN, open_jobs);
    s.set(SensorId::GUILD_RATIONS, guild_rations);
    let country = world.countries.country_of(a.home[i]);
    s.set(
        SensorId::COUNTRY_MEMBER,
        if country.is_some() { 1.0 } else { 0.0 },
    );
    let militia_call = country
        .map(|cid| {
            world
                .countries
                .militias
                .iter()
                .any(|m| m.country == cid && m.active)
        })
        .unwrap_or(false);
    s.set(SensorId::MILITIA_CALL, if militia_call { 1.0 } else { 0.0 });
    let insight = world
        .qi
        .agents
        .get(i)
        .map(|q| (q.insight / 100.0).clamp(0.0, 1.0))
        .unwrap_or(0.0);
    s.set(SensorId::DAO_INSIGHT, insight);

    // M8 terrain awareness sensors (pure reads over WorldMap + Catalog, normalized 0..1).
    let (hdx, hdy) = world
        .resolve_destination(i, a.action[i], a.target[i])
        .map(|(tx, ty)| {
            let dx = tx - x;
            let dy = ty - y;
            let d = dx.hypot(dy);
            if d > 1e-4 {
                (dx / d, dy / d)
            } else {
                (1.0, 0.0)
            }
        })
        .unwrap_or((1.0, 0.0));
    let speed_here = world
        .map
        .effective_speed_mult(&world.catalog, x, y, hdx, hdy);
    let (ax1, ay1) = world.map.clamp_pos(x + hdx * 32.0, y + hdy * 32.0);
    let (ax2, ay2) = world.map.clamp_pos(x + hdx * 64.0, y + hdy * 64.0);
    let speed_ahead = world
        .map
        .effective_speed_mult(&world.catalog, ax1, ay1, hdx, hdy);
    let speed_toward = world
        .map
        .effective_speed_mult(&world.catalog, ax2, ay2, hdx, hdy);
    let water_ahead = if !world.map.is_walkable(ax1, ay1) || !world.map.is_walkable(ax2, ay2) {
        1.0
    } else {
        0.0
    };
    let slope_ahead = (world.map.slope_between(x, y, ax1, ay1).max(0.0) / crate::map::CLIFF_SLOPE)
        .clamp(0.0, 1.0);
    s.set(SensorId::TERRAIN_COST_HERE, speed_here.clamp(0.0, 1.0));
    s.set(SensorId::TERRAIN_COST_AHEAD, speed_ahead.clamp(0.0, 1.0));
    s.set(
        SensorId::TERRAIN_COST_TOWARD_TARGET,
        speed_toward.clamp(0.0, 1.0),
    );
    s.set(SensorId::WATER_AHEAD, water_ahead);
    s.set(SensorId::SLOPE_AHEAD, slope_ahead);
    s
}

/// Evaluate one agent using Stage 1 (NEAT family scores) + Stage 2 (spatial target picker).
pub fn decide_agent(world: &World, i: usize) -> Option<Decision> {
    if !world.agents.alive[i] {
        return None;
    }
    let sensors = build_sensors(world, i);
    let mut scores = [0.0f32; FAMILY_COUNT];
    world.brains[i].evaluate(&sensors, &mut scores);

    // Light physiological urgency shaping so freshly initialized brains survive
    // while still letting NEAT weights steer specialization.
    let hunger = world.agents.hunger[i] / 100.0;
    let energy = world.agents.energy[i] / 100.0;
    let dread = sensors.get(SensorId::DREAD);
    scores[FamilyId::SURVIVAL.0 as usize] += (hunger * 0.9) + ((1.0 - energy) * 0.7) + dread * 0.6;
    if world.agents.cargo[i] > 0 {
        scores[FamilyId::GATHER.0 as usize] += 0.6;
    }

    // Check whether the agent has an aspiration-aligned feasible opportunity this tick.
    let (aspiration, goal_completed) = world
        .education
        .agents
        .get(i)
        .map(|p| (p.aspiration, p.goal_completed))
        .unwrap_or((Aspiration::None, false));
    let aligned_target = aspiration.aligned_action();
    let mut aspiration_opportunity = false;
    if let Some(target_act) = aligned_target {
        for fam_idx in 0..FAMILY_COUNT {
            if let Some((act, _, _)) = pick_target_for_family(world, i, FamilyId(fam_idx as u16)) {
                if act == target_act {
                    aspiration_opportunity = true;
                    // Aspiration motivation when physiological needs are met.
                    if hunger < 0.65 && energy > 0.35 && dread < 0.3 {
                        scores[fam_idx] += if goal_completed { 0.45 } else { 1.35 };
                    }
                    break;
                }
            }
        }
    }

    // Rank families deterministically (tie-break by FamilyId).
    let mut order = [0usize, 1, 2, 3, 4, 5];
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then_with(|| a.cmp(&b)));

    for fam_idx in order {
        let family = FamilyId(fam_idx as u16);
        if let Some((action, target, good)) = pick_target_for_family(world, i, family) {
            let aspiration_aligned = aligned_target == Some(action);
            return Some(Decision {
                agent: i,
                family,
                action,
                target,
                good,
                family_scores: scores,
                aspiration_opportunity,
                aspiration_aligned,
            });
        }
    }

    Some(Decision {
        agent: i,
        family: FamilyId::SURVIVAL,
        action: ActionId::REST,
        target: world.agents.home[i],
        good: GoodId::BERRIES,
        family_scores: scores,
        aspiration_opportunity,
        aspiration_aligned: aligned_target == Some(ActionId::REST),
    })
}

fn pick_target_for_family(
    world: &World,
    i: usize,
    family: FamilyId,
) -> Option<(ActionId, u32, GoodId)> {
    let a = &world.agents;
    let x = a.x[i];
    let y = a.y[i];
    let home = a.home[i];

    match family {
        FamilyId::SURVIVAL => {
            if a.energy[i] < 30.0 {
                return Some((ActionId::REST, home, GoodId::BERRIES));
            }
            if a.hunger[i] > 45.0 && a.food[i] == 0 {
                if let Some(m) = world.economy.markets.get(home as usize) {
                    let price = m.prices[GoodId::BERRIES.0 as usize];
                    if m.stock[GoodId::BERRIES.0 as usize] > 0 && a.coins[i] >= price {
                        return Some((ActionId::BUY_FOOD, home, GoodId::BERRIES));
                    }
                }
                if let Some((pid, good)) = nearest_patch(world, x, y, true) {
                    // Boats work the shallows: with a boat, fishing outranks berry foraging
                    // when a fish patch is in range — triple portions per trip.
                    if world.boats.contains(&(i as u32)) {
                        if let Some(fp) = nearest_fish_patch(world, x, y) {
                            return Some((ActionId::FISH, fp, crate::GoodId::FISH));
                        }
                    }
                    return Some((ActionId::FORAGE, pid, good));
                }
            }
            Some((ActionId::REST, home, GoodId::BERRIES))
        }
        FamilyId::GATHER => {
            if a.cargo[i] > 0 {
                return Some((ActionId::DELIVER, home, a.cargo_kind[i]));
            }
            if let Some(cid) = nearest_carcass(world, x, y, 360.0) {
                return Some((ActionId::BUTCHER_CARCASS, cid, GoodId::MEAT));
            }
            if a.weapon[i] != 0 || a.health[i] > 70.0 {
                if let Some(aid) = nearest_huntable_animal(world, x, y, 280.0) {
                    return Some((ActionId::HUNT, aid, GoodId::MEAT));
                }
            }
            let (pid, good) = nearest_patch(world, x, y, false)?;
            Some((ActionId::GATHER_RESOURCE, pid, good))
        }
        FamilyId::TRADE => {
            if world.economy.markets.len() < 2 {
                return None;
            }
            let other = (home as usize + 1) % world.economy.markets.len();
            Some((ActionId::TRADE_ROUTE, other as u32, GoodId::TIMBER))
        }
        FamilyId::BUILD => {
            let m = world.economy.markets.get(home as usize)?;
            if !world.boats.contains(&(i as u32))
                && m.stock[crate::GoodId::TIMBER.0 as usize] >= 4
                && world
                    .economy
                    .patches
                    .iter()
                    .any(|p| p.good == crate::GoodId::FISH && p.stock > 0)
            {
                return Some((ActionId::CRAFT_BOAT, home, crate::GoodId::TIMBER));
            }
            if !world.urban.has_port(home)
                && world
                    .urban
                    .water_blocks
                    .iter()
                    .any(|w| w.market == home && w.hits >= 3)
                && m.stock[GoodId::TIMBER.0 as usize] >= 6
            {
                return Some((ActionId::BUILD_PORT, home, GoodId::TIMBER));
            }
            if m.shops < 3 && m.stock[GoodId::TIMBER.0 as usize] >= 4 {
                return Some((ActionId::BUILD_SHOP, home, GoodId::TIMBER));
            }
            if m.workshops < 3 && m.stock[GoodId::STONE.0 as usize] >= 4 {
                return Some((ActionId::BUILD_WORKSHOP, home, GoodId::STONE));
            }
            if a.weapon[i] == 0 && m.stock[GoodId::TIMBER.0 as usize] >= 2 {
                return Some((ActionId::CRAFT_WEAPON, home, GoodId::SPEAR));
            }
            if m.stock[GoodId::TIMBER.0 as usize] >= 4 {
                return Some((ActionId::BUILD_SHELTER, home, GoodId::TIMBER));
            }
            if world.economy.markets.len() < world.catalog.rules.max_markets
                && a.coins[i] >= 80
                && world.agents.alive_count() >= 40
            {
                return Some((ActionId::FOUND_CAMP, NO_TARGET, GoodId::TIMBER));
            }
            None
        }
        FamilyId::SOCIAL => {
            if let Some(school) = world.education.school_for_market(home, x, y) {
                let asp = world
                    .education
                    .agents
                    .get(i)
                    .map(|p| p.aspiration)
                    .unwrap_or(Aspiration::None);
                if world.education.is_teacher_eligible(i)
                    && (asp == Aspiration::Teacher || school.sessions_taught == 0)
                {
                    return Some((ActionId::TEACH, school.id, GoodId::BERRIES));
                }
                if asp == Aspiration::Scholar {
                    return Some((ActionId::STUDY, school.id, GoodId::BERRIES));
                }
            }
            Some((ActionId::SOCIALIZE, home, GoodId::BERRIES))
        }
        FamilyId::EXPLORE => Some((ActionId::EXPLORE_FRONTIER, NO_TARGET, GoodId::BERRIES)),
        _ => None,
    }
}

fn nearest_carcass(world: &World, x: f32, y: f32, radius: f32) -> Option<u32> {
    let r2 = radius * radius;
    let mut best: Option<(f32, u32)> = None;
    for c in &world.ecology.carcasses {
        if c.portions == 0 {
            continue;
        }
        let d2 = (c.x - x).powi(2) + (c.y - y).powi(2);
        if d2 <= r2
            && best
                .map(|b| d2 < b.0 || (d2 == b.0 && c.id < b.1))
                .unwrap_or(true)
        {
            best = Some((d2, c.id));
        }
    }
    best.map(|(_, cid)| cid)
}

fn nearest_huntable_animal(world: &World, x: f32, y: f32, radius: f32) -> Option<u32> {
    let r2 = radius * radius;
    let mut best: Option<(f32, u32)> = None;
    for aid in world.spatial.animals_near(x, y, radius, 16) {
        let Some(a) = world.ecology.animals.get(aid as usize) else {
            continue;
        };
        if !a.alive {
            continue;
        }
        let d2 = (a.x - x).powi(2) + (a.y - y).powi(2);
        if d2 <= r2
            && best
                .map(|b| d2 < b.0 || (d2 == b.0 && aid < b.1))
                .unwrap_or(true)
        {
            best = Some((d2, aid));
        }
    }
    best.map(|(_, aid)| aid)
}

fn nearest_fish_patch(world: &World, x: f32, y: f32) -> Option<u32> {
    let mut best: Option<(f32, u32)> = None;
    for p in &world.economy.patches {
        if p.good != crate::GoodId::FISH || p.stock == 0 {
            continue;
        }
        let d = (p.x - x).hypot(p.y - y);
        if d > 900.0 {
            continue;
        }
        if best.map(|(bd, _)| d < bd).unwrap_or(true) {
            best = Some((d, p.id));
        }
    }
    best.map(|(_, id)| id)
}

fn nearest_patch(world: &World, x: f32, y: f32, food_only: bool) -> Option<(u32, GoodId)> {
    let mut best: Option<(f32, u32, GoodId)> = None;
    let candidates = world.spatial.patches_near(x, y, 900.0, 24);
    let check_ids: Vec<u32> = if candidates.is_empty() {
        (0..world.economy.patches.len().min(32) as u32).collect()
    } else {
        candidates
    };
    for pid in check_ids {
        let Some(p) = world.economy.patches.get(pid as usize) else {
            continue;
        };
        if p.stock == 0 {
            continue;
        }
        if food_only {
            let nut = world.catalog.good(p.good).map(|g| g.nutrition).unwrap_or(0);
            if nut == 0 {
                continue;
            }
        }
        let d2 = (p.x - x).powi(2) + (p.y - y).powi(2);
        // Weight distance by midpoint terrain cost so nearer-and-faster dry routes win deterministically.
        let mx = (x + p.x) * 0.5;
        let my = (y + p.y) * 0.5;
        let mid_mult = world
            .map
            .effective_speed_mult(&world.catalog, mx, my, p.x - x, p.y - y)
            .max(0.2);
        let eff_d2 = d2 / (mid_mult * mid_mult);
        if best
            .map(|b| eff_d2 < b.0 || (eff_d2 == b.0 && pid < b.1))
            .unwrap_or(true)
        {
            best = Some((eff_d2, pid, p.good));
        }
    }
    best.map(|(_, pid, good)| (pid, good))
}
