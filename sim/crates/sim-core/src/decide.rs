//! Two-Stage NEAT Decision Engine:
//!   Stage 1: Single allocation-free forward pass scores all ActionFamilies (no 64-cap starvation).
//!   Stage 2: Deterministic spatial target picker resolves the best concrete action & target
//!            inside the highest-scoring feasible family.
use neat_core::{SensorFrame, SensorId};
use sim_catalog::{ActionId, FamilyId, GoodId};

use crate::{
    agents::{DecisionRecord, NO_TARGET},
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
    s.set(SensorId::QI_PRESSURE, sample.qi);
    s.set(
        SensorId::CONTINUITY,
        if a.action[i] != ActionId::REST {
            0.5
        } else {
            0.0
        },
    );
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
    scores[FamilyId::SURVIVAL.0 as usize] += (hunger * 0.9) + ((1.0 - energy) * 0.7);
    if world.agents.cargo[i] > 0 {
        scores[FamilyId::GATHER.0 as usize] += 0.6;
    }

    // Rank families deterministically (tie-break by FamilyId).
    let mut order = [0usize, 1, 2, 3, 4, 5];
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then_with(|| a.cmp(&b)));

    for fam_idx in order {
        let family = FamilyId(fam_idx as u16);
        if let Some((action, target, good)) = pick_target_for_family(world, i, family) {
            return Some(Decision {
                agent: i,
                family,
                action,
                target,
                good,
                family_scores: scores,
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
                    return Some((ActionId::FORAGE, pid, good));
                }
            }
            Some((ActionId::REST, home, GoodId::BERRIES))
        }
        FamilyId::GATHER => {
            if a.cargo[i] > 0 {
                return Some((ActionId::DELIVER, home, a.cargo_kind[i]));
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
        FamilyId::SOCIAL => Some((ActionId::SOCIALIZE, home, GoodId::BERRIES)),
        FamilyId::EXPLORE => Some((ActionId::EXPLORE_FRONTIER, NO_TARGET, GoodId::BERRIES)),
        _ => None,
    }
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
        if best
            .map(|b| d2 < b.0 || (d2 == b.0 && pid < b.1))
            .unwrap_or(true)
        {
            best = Some((d2, pid, p.good));
        }
    }
    best.map(|(_, pid, good)| (pid, good))
}
