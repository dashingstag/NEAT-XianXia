//! Owned Adventurer Guild subsystem (M4, issue #60).
//!
//! Persisted in optional `XXV2` chunk `"guild"` (v1):
//! - Per-agent traits (`Curious`, `Daring`, `Cautious`) fed into NEAT via `SensorId`
//! - `GuildHall`: treasury (conserved), roster, rations (conserved), known sites, contracts, parties
//! - 1..=5 member `ExpeditionParty` state machine:
//!   Assembling -> Provisioning -> Traveling -> Investigating -> Returning -> Reporting -> Completed/Disbanded
//! - Rations crafted from market-purchased Berries via `Ledger`, reserved per party, consumed on trip,
//!   and returned unused on arrival
//! - Encounters (SpiritBeast / UnstableCrossing), partial survey reports, follow-up contracts, and
//!   idempotent settlement (save/reload cannot duplicate loot or pay).
use serde::{Deserialize, Serialize};
use sim_catalog::GoodId;

use crate::economy::{Ledger, Market};

pub const MAX_PARTY_SIZE: usize = 5;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AgentTraits {
    pub curious: f32,
    pub daring: f32,
    pub cautious: f32,
}

impl AgentTraits {
    pub fn deterministic(seed: u64, agent_id: usize) -> Self {
        let mut h = seed ^ ((agent_id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut next = || -> f32 {
            h ^= h >> 12;
            h ^= h << 25;
            h ^= h >> 27;
            let v = h.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40;
            (v as f32) / ((1u32 << 24) as f32)
        };
        Self {
            curious: next(),
            daring: next(),
            cautious: next(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ContractKind {
    SurveyRumoredSite,
    RetrieveSample,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RumoredSite {
    pub id: u32,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub has_spirit_beast: bool,
    pub has_hazard: bool,
    pub surveyed: bool,
    pub hazard_mapped: bool,
    pub beast_observed: bool,
    pub sample_remaining: u64,
    pub spirit_stones_remaining: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GuildContract {
    pub id: u32,
    pub kind: ContractKind,
    pub sponsor_market: u32,
    pub site_id: u32,
    pub reward_coins: u64,
    pub claimed_by_party: Option<u32>,
    pub settled: bool,
    pub follow_up_unlocked: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PartyState {
    Assembling,
    Provisioning,
    Traveling,
    Investigating,
    Returning,
    Reporting,
    Completed,
    Disbanded,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum EncounterChoice {
    Observe,
    Bypass,
    Engage,
    Retreat,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExpeditionParty {
    pub id: u32,
    pub guild_id: u32,
    pub contract_id: u32,
    pub leader: u32,
    pub members: Vec<u32>,
    pub state: PartyState,
    pub x: f32,
    pub y: f32,
    pub rations_carried: u64,
    pub loot_herbs: u64,
    pub loot_stones: u64,
    pub report_useful: bool,
    pub retreated: bool,
    pub last_encounter: Option<EncounterChoice>,
    pub progress_ticks: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GuildHall {
    pub id: u32,
    pub market: u32,
    pub x: f32,
    pub y: f32,
    pub treasury: u64,
    pub roster: Vec<u32>,
    pub rations: u64,
    pub spirit_herbs: u64,
    pub spirit_stones: u64,
    pub known_sites: Vec<RumoredSite>,
    pub contracts: Vec<GuildContract>,
    pub parties: Vec<ExpeditionParty>,
    pub completed_expeditions: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct GuildSystem {
    pub halls: Vec<GuildHall>,
    pub traits: Vec<AgentTraits>,
}

impl GuildSystem {
    pub fn ensure_traits(&mut self, seed: u64, agent_count: usize) {
        while self.traits.len() < agent_count {
            let id = self.traits.len();
            self.traits.push(AgentTraits::deterministic(seed, id));
        }
    }

    pub fn is_member(&self, agent_id: u32) -> bool {
        self.halls.iter().any(|h| h.roster.contains(&agent_id))
    }

    pub fn total_treasury_coins(&self) -> u64 {
        self.halls.iter().map(|h| h.treasury).sum()
    }

    pub fn total_goods(&self, good: GoodId) -> u64 {
        match good {
            GoodId::RATION => self
                .halls
                .iter()
                .map(|h| h.rations + h.parties.iter().map(|p| p.rations_carried).sum::<u64>())
                .sum(),
            GoodId::SPIRIT_HERB => self
                .halls
                .iter()
                .map(|h| h.spirit_herbs + h.parties.iter().map(|p| p.loot_herbs).sum::<u64>())
                .sum(),
            GoodId::SPIRIT_STONE => self
                .halls
                .iter()
                .map(|h| h.spirit_stones + h.parties.iter().map(|p| p.loot_stones).sum::<u64>())
                .sum(),
            _ => 0,
        }
    }

    /// Found an Adventurer Guild in `market`, funded by transferring existing coins from `market`.
    pub fn found_guild(
        &mut self,
        market: &mut Market,
        seed_treasury: u64,
        grove_x: f32,
        grove_y: f32,
    ) -> Option<u32> {
        if let Some(existing) = self.halls.iter().find(|h| h.market == market.id) {
            return Some(existing.id);
        }
        let transfer = seed_treasury.min(market.coins / 2);
        if transfer == 0 {
            return None;
        }
        market.coins -= transfer;
        let id = self.halls.len() as u32;
        let site = RumoredSite {
            id: 0,
            name: "Mistveil Spirit-Grass Grove".to_string(),
            x: grove_x,
            y: grove_y,
            has_spirit_beast: true,
            has_hazard: true,
            surveyed: false,
            hazard_mapped: false,
            beast_observed: false,
            sample_remaining: 3,
            spirit_stones_remaining: 2,
        };
        let contract = GuildContract {
            id: 0,
            kind: ContractKind::SurveyRumoredSite,
            sponsor_market: market.id,
            site_id: 0,
            reward_coins: 120,
            claimed_by_party: None,
            settled: false,
            follow_up_unlocked: false,
        };
        self.halls.push(GuildHall {
            id,
            market: market.id,
            x: market.x + 24.0,
            y: market.y - 20.0,
            treasury: transfer,
            roster: Vec::new(),
            rations: 0,
            spirit_herbs: 0,
            spirit_stones: 0,
            known_sites: vec![site],
            contracts: vec![contract],
            parties: Vec::new(),
            completed_expeditions: 0,
        });
        Some(id)
    }

    /// Recruit a villager into the guild roster (idempotent).
    pub fn recruit(&mut self, guild_id: u32, agent_id: u32) -> bool {
        let Some(h) = self.halls.get_mut(guild_id as usize) else {
            return false;
        };
        if !h.roster.contains(&agent_id) {
            h.roster.push(agent_id);
        }
        true
    }

    /// Buy local berries from `market` using guild `treasury` and craft conserved `RATION`s.
    pub fn craft_rations(
        &mut self,
        guild_id: u32,
        market: &mut Market,
        ledger: &mut Ledger,
        count: u64,
    ) -> u64 {
        let Some(h) = self.halls.get_mut(guild_id as usize) else {
            return 0;
        };
        let unit_price = market.prices[GoodId::BERRIES.0 as usize].max(1);
        let affordable = h.treasury / unit_price;
        let available = market.stock[GoodId::BERRIES.0 as usize];
        let qty = count.min(affordable).min(available);
        if qty == 0 {
            return 0;
        }
        // Conserved coin transfer: guild treasury -> market coins.
        let cost = qty * unit_price;
        h.treasury -= cost;
        market.coins += cost;
        market.sales_count += 1;
        market.revenue_total += cost;
        // Conserved transformation: Berries consumed -> Rations renewed.
        market.stock[GoodId::BERRIES.0 as usize] -= qty;
        ledger.consumed[GoodId::BERRIES.0 as usize] += qty;
        ledger.renewed[GoodId::RATION.0 as usize] += qty;
        h.rations += qty;
        qty
    }

    /// Estimate rations needed for a party based on party size, round-trip distance, and reserve.
    pub fn estimate_rations(party_size: usize, distance: f32) -> u64 {
        let leg = ((distance / 240.0).ceil() as u64).max(1);
        let reserve = 1u64;
        (party_size as u64) * (leg + reserve)
    }

    /// Claim an open contract and form a new expedition party led by `leader`.
    /// Prevents double-claiming a contract.
    pub fn form_party(&mut self, guild_id: u32, contract_id: u32, leader: u32) -> Option<u32> {
        let h = self.halls.get_mut(guild_id as usize)?;
        if !h.roster.contains(&leader) {
            return None;
        }
        let c = h.contracts.iter_mut().find(|c| c.id == contract_id)?;
        if c.claimed_by_party.is_some() || c.settled {
            return None;
        }
        let pid = h.parties.len() as u32;
        c.claimed_by_party = Some(pid);
        h.parties.push(ExpeditionParty {
            id: pid,
            guild_id,
            contract_id,
            leader,
            members: vec![leader],
            state: PartyState::Assembling,
            x: h.x,
            y: h.y,
            rations_carried: 0,
            loot_herbs: 0,
            loot_stones: 0,
            report_useful: false,
            retreated: false,
            last_encounter: None,
            progress_ticks: 0,
        });
        Some(pid)
    }

    /// Add a guild member to an assembling party (enforcing MAX_PARTY_SIZE = 5).
    pub fn join_party(&mut self, guild_id: u32, party_id: u32, agent_id: u32) -> bool {
        let Some(h) = self.halls.get_mut(guild_id as usize) else {
            return false;
        };
        if !h.roster.contains(&agent_id) {
            return false;
        }
        let Some(p) = h.parties.get_mut(party_id as usize) else {
            return false;
        };
        if p.state != PartyState::Assembling
            || p.members.len() >= MAX_PARTY_SIZE
            || p.members.contains(&agent_id)
        {
            return false;
        }
        p.members.push(agent_id);
        true
    }

    /// Handle a member withdrawing or dying; if the party empties, release the contract & return rations.
    pub fn remove_member(&mut self, guild_id: u32, party_id: u32, agent_id: u32) -> bool {
        let Some(h) = self.halls.get_mut(guild_id as usize) else {
            return false;
        };
        let Some(p) = h.parties.get_mut(party_id as usize) else {
            return false;
        };
        let before = p.members.len();
        p.members.retain(|&m| m != agent_id);
        if p.members.len() == before {
            return false;
        }
        if p.members.is_empty() {
            // Return any carried rations back to guild inventory and release the contract.
            h.rations += p.rations_carried;
            p.rations_carried = 0;
            p.state = PartyState::Disbanded;
            let cid = p.contract_id;
            if let Some(c) = h.contracts.iter_mut().find(|c| c.id == cid) {
                if !c.settled {
                    c.claimed_by_party = None;
                }
            }
        } else if p.leader == agent_id {
            p.leader = p.members[0];
        }
        true
    }

    /// Provision rations from guild inventory and transition party to `Traveling`.
    pub fn provision_and_depart(&mut self, guild_id: u32, party_id: u32) -> bool {
        let Some(h) = self.halls.get_mut(guild_id as usize) else {
            return false;
        };
        let Some(p) = h.parties.get(party_id as usize) else {
            return false;
        };
        if !matches!(p.state, PartyState::Assembling | PartyState::Provisioning)
            || p.members.is_empty()
        {
            return false;
        }
        let cid = p.contract_id;
        let site_id = match h.contracts.iter().find(|c| c.id == cid) {
            Some(c) => c.site_id,
            None => return false,
        };
        let dist = h
            .known_sites
            .get(site_id as usize)
            .map(|s| (s.x - h.x).hypot(s.y - h.y))
            .unwrap_or(240.0);
        let needed = Self::estimate_rations(p.members.len(), dist);
        if h.rations < needed {
            if let Some(p_mut) = h.parties.get_mut(party_id as usize) {
                p_mut.state = PartyState::Provisioning;
            }
            return false;
        }
        h.rations -= needed;
        if let Some(p_mut) = h.parties.get_mut(party_id as usize) {
            p_mut.rations_carried += needed;
            p_mut.state = PartyState::Traveling;
            p_mut.progress_ticks = 0;
        }
        true
    }

    /// Step all active expedition parties forward deterministically, consuming rations,
    /// resolving encounters, collecting conserved loot, returning unused rations, and settling pay.
    pub fn step_parties(
        &mut self,
        ledger: &mut Ledger,
        agent_coins: &mut [u64],
        agent_alive: &[bool],
        dt: f32,
    ) {
        let speed = 42.0 * dt;
        for h in &mut self.halls {
            let mut new_contracts: Vec<GuildContract> = Vec::new();
            for p in &mut h.parties {
                // Prune any dead members.
                p.members
                    .retain(|&m| agent_alive.get(m as usize).copied().unwrap_or(false));
                if p.members.is_empty()
                    && !matches!(p.state, PartyState::Completed | PartyState::Disbanded)
                {
                    h.rations += p.rations_carried;
                    p.rations_carried = 0;
                    p.state = PartyState::Disbanded;
                    let cid = p.contract_id;
                    if let Some(c) = h.contracts.iter_mut().find(|c| c.id == cid) {
                        if !c.settled {
                            c.claimed_by_party = None;
                        }
                    }
                    continue;
                }

                let cid = p.contract_id;
                let Some(c_idx) = h.contracts.iter().position(|c| c.id == cid) else {
                    continue;
                };
                let site_id = h.contracts[c_idx].site_id as usize;
                let Some((sx, sy)) = h.known_sites.get(site_id).map(|s| (s.x, s.y)) else {
                    continue;
                };

                match p.state {
                    PartyState::Assembling | PartyState::Provisioning => {
                        let dist = (sx - h.x).hypot(sy - h.y);
                        let needed = Self::estimate_rations(p.members.len(), dist);
                        if h.rations >= needed {
                            h.rations -= needed;
                            p.rations_carried += needed;
                            p.state = PartyState::Traveling;
                        }
                    }
                    PartyState::Traveling => {
                        p.progress_ticks += 1;
                        let dx = sx - p.x;
                        let dy = sy - p.y;
                        let dist = dx.hypot(dy);
                        if dist <= 16.0 {
                            // Consume 1 ration per leg if carried.
                            if p.rations_carried > 0 {
                                p.rations_carried -= 1;
                                ledger.consumed[GoodId::RATION.0 as usize] += 1;
                            }
                            p.state = PartyState::Investigating;
                            p.progress_ticks = 0;
                        } else {
                            p.x += (dx / dist) * speed.min(dist);
                            p.y += (dy / dist) * speed.min(dist);
                        }
                    }
                    PartyState::Investigating => {
                        p.progress_ticks += 1;
                        if p.progress_ticks >= 5 {
                            let daring = self
                                .traits
                                .get(p.leader as usize)
                                .map(|t| t.daring)
                                .unwrap_or(0.5);
                            let site = &mut h.known_sites[site_id];
                            let well_supplied = p.rations_carried >= 1;
                            if !well_supplied
                                || (site.has_spirit_beast && daring < 0.2 && p.members.len() == 1)
                            {
                                // Retreat with a useful survey report!
                                p.retreated = true;
                                p.report_useful = true;
                                p.last_encounter = Some(EncounterChoice::Retreat);
                                site.surveyed = true;
                                site.beast_observed = site.has_spirit_beast;
                                site.hazard_mapped = site.has_hazard;
                            } else {
                                // Bypass hazard / observe or engage beast and collect finite loot.
                                p.report_useful = true;
                                p.last_encounter = Some(if daring > 0.5 {
                                    EncounterChoice::Engage
                                } else {
                                    EncounterChoice::Bypass
                                });
                                site.surveyed = true;
                                site.beast_observed = site.has_spirit_beast;
                                site.hazard_mapped = site.has_hazard;
                                if site.sample_remaining > 0 {
                                    site.sample_remaining -= 1;
                                    ledger.renewed[GoodId::SPIRIT_HERB.0 as usize] += 1;
                                    p.loot_herbs += 1;
                                }
                                if site.spirit_stones_remaining > 0 {
                                    site.spirit_stones_remaining -= 1;
                                    ledger.renewed[GoodId::SPIRIT_STONE.0 as usize] += 1;
                                    p.loot_stones += 1;
                                }
                            }
                            p.state = PartyState::Returning;
                        }
                    }
                    PartyState::Returning => {
                        let dx = h.x - p.x;
                        let dy = h.y - p.y;
                        let dist = dx.hypot(dy);
                        if dist <= 16.0 {
                            p.x = h.x;
                            p.y = h.y;
                            p.state = PartyState::Reporting;
                        } else {
                            p.x += (dx / dist) * speed.min(dist);
                            p.y += (dy / dist) * speed.min(dist);
                        }
                    }
                    PartyState::Reporting => {
                        // Return unused rations and deposit loot into guild inventory.
                        h.rations += p.rations_carried;
                        p.rations_carried = 0;
                        h.spirit_herbs += p.loot_herbs;
                        p.loot_herbs = 0;
                        h.spirit_stones += p.loot_stones;
                        p.loot_stones = 0;

                        // Idempotent settlement: contract can only settle once (safe across save/reload).
                        let next_contract_id = (h.contracts.len() + new_contracts.len()) as u32;
                        let c = &mut h.contracts[c_idx];
                        if !c.settled {
                            c.settled = true;
                            let base_pay = if p.retreated {
                                c.reward_coins / 2
                            } else {
                                c.reward_coins
                            };
                            let total_pay = base_pay.min(h.treasury);
                            let share = total_pay / (p.members.len().max(1) as u64);
                            let paid = share * (p.members.len() as u64);
                            h.treasury -= paid;
                            for &m in &p.members {
                                if let Some(slot) = agent_coins.get_mut(m as usize) {
                                    *slot += share;
                                }
                            }
                            h.completed_expeditions += 1;
                            // Unlock a follow-up RetrieveSample contract after a survey report!
                            if c.kind == ContractKind::SurveyRumoredSite
                                && p.report_useful
                                && !c.follow_up_unlocked
                                && h.known_sites[site_id].sample_remaining > 0
                            {
                                c.follow_up_unlocked = true;
                                new_contracts.push(GuildContract {
                                    id: next_contract_id,
                                    kind: ContractKind::RetrieveSample,
                                    sponsor_market: c.sponsor_market,
                                    site_id: c.site_id,
                                    reward_coins: 160,
                                    claimed_by_party: None,
                                    settled: false,
                                    follow_up_unlocked: false,
                                });
                            }
                        }
                        p.state = PartyState::Completed;
                    }
                    PartyState::Completed | PartyState::Disbanded => {}
                }
            }
            h.contracts.extend(new_contracts);
        }
    }
}
