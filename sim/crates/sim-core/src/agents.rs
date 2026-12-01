//! Column-oriented SoA agent state + decision audit records.
use serde::{Deserialize, Serialize};
use sim_catalog::{ActionId, FamilyId, GoodId};

pub const NO_TARGET: u32 = u32::MAX;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DecisionRecord {
    pub tick: u64,
    pub family: FamilyId,
    pub action: ActionId,
    pub target: u32,
    pub good: GoodId,
    pub family_scores: Vec<f32>,
    pub outcome: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Agents {
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    pub health: Vec<f32>,
    pub hunger: Vec<f32>,
    pub energy: Vec<f32>,
    pub alive: Vec<bool>,
    pub sleeping: Vec<bool>,
    pub coins: Vec<u64>,
    pub food: Vec<u32>,
    pub cargo: Vec<u32>,
    pub cargo_kind: Vec<GoodId>,
    pub weapon: Vec<u16>,
    pub home: Vec<u32>,
    pub action: Vec<ActionId>,
    pub target: Vec<u32>,
    pub timer: Vec<f32>,
    pub age_ticks: Vec<u32>,
    pub happiness: Vec<f32>,
    pub meals: Vec<u32>,
    pub trades: Vec<u32>,
    pub gathers: Vec<u32>,
    pub last_decision_tick: Vec<u64>,
}

impl Agents {
    pub fn with_capacity(n: usize) -> Self {
        Self {
            x: Vec::with_capacity(n),
            y: Vec::with_capacity(n),
            health: Vec::with_capacity(n),
            hunger: Vec::with_capacity(n),
            energy: Vec::with_capacity(n),
            alive: Vec::with_capacity(n),
            sleeping: Vec::with_capacity(n),
            coins: Vec::with_capacity(n),
            food: Vec::with_capacity(n),
            cargo: Vec::with_capacity(n),
            cargo_kind: Vec::with_capacity(n),
            weapon: Vec::with_capacity(n),
            home: Vec::with_capacity(n),
            action: Vec::with_capacity(n),
            target: Vec::with_capacity(n),
            timer: Vec::with_capacity(n),
            age_ticks: Vec::with_capacity(n),
            happiness: Vec::with_capacity(n),
            meals: Vec::with_capacity(n),
            trades: Vec::with_capacity(n),
            gathers: Vec::with_capacity(n),
            last_decision_tick: Vec::with_capacity(n),
        }
    }

    pub fn push_spawn(&mut self, x: f32, y: f32, home: u32, coins: u64, food: u32) -> u32 {
        let id = self.x.len() as u32;
        self.x.push(x);
        self.y.push(y);
        self.health.push(100.0);
        self.hunger.push(15.0);
        self.energy.push(90.0);
        self.alive.push(true);
        self.sleeping.push(false);
        self.coins.push(coins);
        self.food.push(food);
        self.cargo.push(0);
        self.cargo_kind.push(GoodId::BERRIES);
        self.weapon.push(0);
        self.home.push(home);
        self.action.push(ActionId::REST);
        self.target.push(NO_TARGET);
        self.timer.push(0.0);
        self.age_ticks.push(0);
        self.happiness.push(0.65);
        self.meals.push(0);
        self.trades.push(0);
        self.gathers.push(0);
        self.last_decision_tick.push(0);
        id
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.x.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }

    pub fn alive_count(&self) -> usize {
        self.alive.iter().filter(|&&a| a).count()
    }
}
