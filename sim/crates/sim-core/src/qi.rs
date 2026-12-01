//! Owned Qi Layer & Cultivation Discovery subsystem (M5).
//!
//! Persisted in optional `XXV2` chunk `"qi"` (v1):
//! - Conserved Qi veins (`qi_pool`, `max_pool`, `regen_rate`) feeding `SensorId::QI_PRESSURE`
//! - Hidden per-seed `DaoTable` of cultivation techniques discovered through experimentation
//! - Per-agent `CultivationState` (realm, stored Qi, insight, known techniques, inscribed scrolls)
//! - Gentle player nudge (`nudged_vein`) and `--dev` Dao Table inspection support.
use serde::{Deserialize, Serialize};

use crate::map::WorldMap;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum Realm {
    #[default]
    Mortal,
    QiCondensation,
    Foundation,
    CoreFormation,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct QiVein {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub qi_pool: f32,
    pub max_pool: f32,
    pub regen_rate: f32,
    pub spirit_beasts_awakened: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DaoTechnique {
    pub id: u32,
    pub name: String,
    pub element: String,
    pub required_qi: f32,
    pub potency: f32,
    pub discovered_by: Option<u32>,
    pub scroll_count: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct CultivationState {
    pub realm: Realm,
    pub qi_stored: f32,
    pub insight: f32,
    pub known_techniques: Vec<u32>,
    pub scrolls_held: u32,
    pub nudged_vein: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct QiSystem {
    pub veins: Vec<QiVein>,
    pub dao_table: Vec<DaoTechnique>,
    pub agents: Vec<CultivationState>,
    pub rumours_shared: u64,
}

impl QiSystem {
    pub fn seed_for_world(seed: u64, map: &WorldMap, agent_count: usize) -> Self {
        let mut h = seed ^ 0x51e1_cafe_1234_9876;
        let mut next_u64 = || -> u64 {
            h ^= h >> 12;
            h ^= h << 25;
            h ^= h >> 27;
            h.wrapping_mul(0x2545_f491_4f6c_dd1d)
        };
        let mut next_f32 = || -> f32 { ((next_u64() >> 40) as f32) / ((1u32 << 24) as f32) };

        let mut veins = Vec::new();
        for id in 0..6u32 {
            let x = map.width() * (0.15 + next_f32() * 0.70);
            let y = map.height() * (0.15 + next_f32() * 0.70);
            let max_pool = 400.0 + next_f32() * 400.0;
            veins.push(QiVein {
                id,
                x,
                y,
                qi_pool: max_pool * 0.75,
                max_pool,
                regen_rate: 0.4 + next_f32() * 0.4,
                spirit_beasts_awakened: 0,
            });
        }

        let elements = ["Wood", "Water", "Fire", "Metal", "Earth", "Wind"];
        let forms = [
            "Breath",
            "Circulation",
            "Step",
            "Palm",
            "Refining",
            "Resonance",
        ];
        let mut dao_table = Vec::new();
        for id in 0..6u32 {
            let el_idx = ((next_f32() * elements.len() as f32) as usize) % elements.len();
            let el = elements[el_idx];
            let fm = forms[id as usize % forms.len()];
            dao_table.push(DaoTechnique {
                id,
                name: format!("{el} {fm} Sutra"),
                element: el.to_string(),
                required_qi: 25.0 + (id as f32) * 18.0,
                potency: 1.0 + next_f32() * 1.5,
                discovered_by: None,
                scroll_count: 0,
            });
        }

        let mut sys = Self {
            veins,
            dao_table,
            agents: Vec::new(),
            rumours_shared: 0,
        };
        sys.ensure_len(agent_count);
        sys
    }

    pub fn ensure_len(&mut self, count: usize) {
        if self.agents.len() < count {
            self.agents.resize(count, CultivationState::default());
        }
    }

    /// Ambient Qi pressure at `(x, y)` in `[0.0, 1.0]`.
    pub fn qi_pressure_at(&self, x: f32, y: f32) -> f32 {
        let mut acc = 0.0f32;
        for v in &self.veins {
            let d = (v.x - x).hypot(v.y - y);
            if d < 280.0 {
                let falloff = 1.0 - (d / 280.0);
                acc += falloff * (v.qi_pool / v.max_pool.max(1.0));
            }
        }
        acc.clamp(0.0, 1.0)
    }

    pub fn nearest_vein(&self, x: f32, y: f32) -> Option<usize> {
        self.veins
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                (a.x - x)
                    .hypot(a.y - y)
                    .total_cmp(&(b.x - x).hypot(b.y - y))
            })
            .map(|(idx, _)| idx)
    }

    /// Regenerate finite Qi pools up to `max_pool` without exceeding capacity.
    pub fn step_veins(&mut self, dt: f32) {
        for v in &mut self.veins {
            v.qi_pool = (v.qi_pool + v.regen_rate * dt).min(v.max_pool);
        }
    }

    /// Absorb finite Qi from a vein into an agent's dantian (conserved transfer).
    pub fn cultivate_at_vein(&mut self, agent: usize, vein_idx: usize, amount: f32) -> f32 {
        self.ensure_len(agent + 1);
        let Some(v) = self.veins.get_mut(vein_idx) else {
            return 0.0;
        };
        let draw = amount.max(0.0).min(v.qi_pool);
        v.qi_pool -= draw;
        let st = &mut self.agents[agent];
        st.qi_stored += draw;
        st.insight += draw * 0.25;
        Self::check_realm_breakthrough(st);
        draw
    }

    fn check_realm_breakthrough(st: &mut CultivationState) {
        st.realm = if st.qi_stored >= 250.0 {
            Realm::CoreFormation
        } else if st.qi_stored >= 100.0 {
            Realm::Foundation
        } else if st.qi_stored >= 30.0 {
            Realm::QiCondensation
        } else {
            Realm::Mortal
        };
    }

    /// Experiment with stored Qi to discover the next undiscovered technique in the hidden DaoTable.
    pub fn experiment_dao(&mut self, agent: usize) -> Option<u32> {
        self.ensure_len(agent + 1);
        let stored = self.agents[agent].qi_stored;
        let tech_idx = self
            .dao_table
            .iter()
            .position(|t| t.discovered_by.is_none() && stored >= t.required_qi)?;
        let cost = self.dao_table[tech_idx].required_qi * 0.4;
        self.agents[agent].qi_stored = (self.agents[agent].qi_stored - cost).max(0.0);
        self.dao_table[tech_idx].discovered_by = Some(agent as u32);
        let tid = self.dao_table[tech_idx].id;
        if !self.agents[agent].known_techniques.contains(&tid) {
            self.agents[agent].known_techniques.push(tid);
        }
        self.agents[agent].insight += 15.0;
        self.rumours_shared += 1;
        Some(tid)
    }

    /// Inscribe a known Dao technique onto a scroll so other cultivators can learn it.
    pub fn inscribe_scroll(&mut self, agent: usize, technique_id: u32) -> bool {
        self.ensure_len(agent + 1);
        if !self.agents[agent].known_techniques.contains(&technique_id) {
            return false;
        }
        if let Some(t) = self.dao_table.iter_mut().find(|t| t.id == technique_id) {
            t.scroll_count += 1;
            self.agents[agent].scrolls_held += 1;
            return true;
        }
        false
    }

    /// Gentle player nudge directing an agent's curiosity toward a Qi vein.
    pub fn nudge_agent_to_vein(&mut self, agent: usize, vein_id: u32) -> bool {
        self.ensure_len(agent + 1);
        if !self.veins.iter().any(|v| v.id == vein_id) {
            return false;
        }
        self.agents[agent].nudged_vein = Some(vein_id);
        true
    }
}
