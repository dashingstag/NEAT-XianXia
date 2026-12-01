//! Owned Countries, Diplomacy & Militia subsystem (M5, issue #62).
//!
//! Persisted in optional `XXV2` chunk `"countries"` (v1):
//! - Single authoritative settlement->CountryId membership map (no settlement can belong to two countries)
//! - Default new-game founding of two countries + independent crossing settlement; legacy saves without
//!   `"countries"` chunk default cleanly with all settlements independent
//! - Charters, council proposals (FoundCountry, Accession, ChangeDues, Withdraw) with revalidation
//! - Cooperation records, pairwise Treaties (TradeAccess, SharedInfrastructure, MutualAid), and dated events
//! - Paid volunteer Militia (one active unit per country) funded strictly from real treasury & Ledger rations.
use serde::{Deserialize, Serialize};
use sim_catalog::GoodId;
use std::collections::BTreeMap;

use crate::economy::{Ledger, Market};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CountryId(pub u32);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Charter {
    pub capital_market: u32,
    pub dues_bps: u16,
    pub requires_unanimity: bool,
    pub shared_obligations: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Country {
    pub id: CountryId,
    pub name: String,
    pub capital_market: u32,
    pub treasury: u64,
    pub charter: Charter,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ProposalKind {
    FoundCountry,
    Accession,
    ChangeDues,
    Withdraw,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CharterProposal {
    pub id: u32,
    pub kind: ProposalKind,
    pub sponsor_market: u32,
    pub target_market: u32,
    pub target_country: Option<CountryId>,
    pub proposed_name: String,
    pub dues_bps: u16,
    pub eligible_voters: Vec<u32>,
    pub votes: BTreeMap<u32, bool>,
    pub deadline_tick: u64,
    pub resolved: bool,
    pub approved: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum TreatyKind {
    TradeAccess,
    SharedInfrastructure,
    MutualAid,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Treaty {
    pub a: CountryId,
    pub b: CountryId,
    pub kind: TreatyKind,
    pub signed_tick: u64,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CooperationRecord {
    pub market_a: u32,
    pub market_b: u32,
    pub shipments: u32,
    pub shared_projects: u32,
    pub fulfilled: u32,
    pub missed: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DiplomaticEvent {
    pub tick: u64,
    pub summary: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum MilitiaDuty {
    EscortCaravan,
    GuardCrossing,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MilitiaUnit {
    pub country: CountryId,
    pub duty: MilitiaDuty,
    pub members: Vec<u32>,
    pub wage_escrow: u64,
    pub rations: u64,
    pub ticks_remaining: u32,
    pub active: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Countries {
    pub list: Vec<Country>,
    /// Single authoritative membership table: `market_id -> CountryId`.
    pub membership: BTreeMap<u32, CountryId>,
    pub proposals: Vec<CharterProposal>,
    pub treaties: Vec<Treaty>,
    pub cooperation: Vec<CooperationRecord>,
    pub events: Vec<DiplomaticEvent>,
    pub militias: Vec<MilitiaUnit>,
}

impl Countries {
    /// Default new-game two-country start: markets 0 & 1 found rival countries,
    /// leaving market 2+ as independent crossing settlements.
    pub fn seed_two_founding_countries(&mut self, markets: &mut [Market]) {
        if !self.list.is_empty() || markets.len() < 2 {
            return;
        }
        let specs = [
            (0usize, "Azure River State"),
            (1usize, "Golden Ridge Realm"),
        ];
        for (idx, name) in specs {
            let transfer = 300u64.min(markets[idx].coins / 4);
            markets[idx].coins -= transfer;
            let cid = CountryId(self.list.len() as u32);
            let m_id = markets[idx].id;
            self.list.push(Country {
                id: cid,
                name: name.to_string(),
                capital_market: m_id,
                treasury: transfer,
                charter: Charter {
                    capital_market: m_id,
                    dues_bps: 300,
                    requires_unanimity: true,
                    shared_obligations: vec!["crossing_ferry".into(), "caravan_escort".into()],
                },
            });
            self.membership.insert(m_id, cid);
        }
        self.events.push(DiplomaticEvent {
            tick: 0,
            summary: "Two founding countries chartered; crossing settlement remains independent"
                .to_string(),
        });
    }

    pub fn country_of(&self, market_id: u32) -> Option<CountryId> {
        self.membership.get(&market_id).copied()
    }

    pub fn members_of(&self, cid: CountryId) -> Vec<u32> {
        self.membership
            .iter()
            .filter_map(|(&m, &c)| if c == cid { Some(m) } else { None })
            .collect()
    }

    pub fn total_treasury_coins(&self) -> u64 {
        let country_coins: u64 = self.list.iter().map(|c| c.treasury).sum();
        let militia_escrow: u64 = self.militias.iter().map(|m| m.wage_escrow).sum();
        country_coins + militia_escrow
    }

    pub fn total_militia_rations(&self) -> u64 {
        self.militias.iter().map(|m| m.rations).sum()
    }

    pub fn record_cooperation(&mut self, a: u32, b: u32, shared_project: bool, fulfilled: bool) {
        let (ma, mb) = if a <= b { (a, b) } else { (b, a) };
        let rec = if let Some(r) = self
            .cooperation
            .iter_mut()
            .find(|r| r.market_a == ma && r.market_b == mb)
        {
            r
        } else {
            self.cooperation.push(CooperationRecord {
                market_a: ma,
                market_b: mb,
                shipments: 0,
                shared_projects: 0,
                fulfilled: 0,
                missed: 0,
            });
            self.cooperation.last_mut().unwrap()
        };
        if shared_project {
            rec.shared_projects += 1;
        } else {
            rec.shipments += 1;
        }
        if fulfilled {
            rec.fulfilled += 1;
        } else {
            rec.missed += 1;
        }
    }

    /// Submit a charter proposal (FoundCountry, Accession, ChangeDues, Withdraw).
    #[allow(clippy::too_many_arguments)]
    pub fn propose(
        &mut self,
        kind: ProposalKind,
        sponsor_market: u32,
        target_market: u32,
        target_country: Option<CountryId>,
        proposed_name: &str,
        dues_bps: u16,
        eligible_voters: Vec<u32>,
        deadline_tick: u64,
    ) -> u32 {
        let id = self.proposals.len() as u32;
        self.proposals.push(CharterProposal {
            id,
            kind,
            sponsor_market,
            target_market,
            target_country,
            proposed_name: proposed_name.to_string(),
            dues_bps,
            eligible_voters,
            votes: BTreeMap::new(),
            deadline_tick,
            resolved: false,
            approved: false,
        });
        id
    }

    pub fn cast_vote(&mut self, proposal_id: u32, voter_market: u32, yes: bool) -> bool {
        let Some(p) = self.proposals.get_mut(proposal_id as usize) else {
            return false;
        };
        if p.resolved || !p.eligible_voters.contains(&voter_market) {
            return false;
        }
        p.votes.insert(voter_market, yes);
        true
    }

    /// Revalidate and resolve a proposal once all votes are in (or deadline reached).
    pub fn resolve_proposal(&mut self, proposal_id: u32, tick: u64) -> bool {
        let Some(p) = self.proposals.get(proposal_id as usize).cloned() else {
            return false;
        };
        if p.resolved {
            return p.approved;
        }
        let all_yes = !p.eligible_voters.is_empty()
            && p.eligible_voters
                .iter()
                .all(|v| p.votes.get(v).copied() == Some(true));
        let mut applied = false;

        if all_yes {
            match p.kind {
                ProposalKind::Accession => {
                    // Revalidate: target_market must still be independent and country must exist.
                    if let Some(cid) = p.target_country {
                        if !self.membership.contains_key(&p.target_market)
                            && self.list.iter().any(|c| c.id == cid)
                        {
                            self.membership.insert(p.target_market, cid);
                            self.events.push(DiplomaticEvent {
                                tick,
                                summary: format!(
                                    "Settlement {} acceded to country {}",
                                    p.target_market, cid.0
                                ),
                            });
                            applied = true;
                        }
                    }
                }
                ProposalKind::FoundCountry => {
                    // Revalidate: all founding members must still be independent.
                    let all_independent = p
                        .eligible_voters
                        .iter()
                        .all(|m| !self.membership.contains_key(m));
                    if all_independent {
                        let cid = CountryId(self.list.len() as u32);
                        self.list.push(Country {
                            id: cid,
                            name: p.proposed_name.clone(),
                            capital_market: p.sponsor_market,
                            treasury: 0,
                            charter: Charter {
                                capital_market: p.sponsor_market,
                                dues_bps: p.dues_bps,
                                requires_unanimity: true,
                                shared_obligations: vec!["mutual_trade".into()],
                            },
                        });
                        for &m in &p.eligible_voters {
                            self.membership.insert(m, cid);
                        }
                        self.events.push(DiplomaticEvent {
                            tick,
                            summary: format!("Founded new country {} ({})", p.proposed_name, cid.0),
                        });
                        applied = true;
                    }
                }
                ProposalKind::ChangeDues => {
                    if let Some(cid) = p.target_country {
                        if let Some(c) = self.list.iter_mut().find(|c| c.id == cid) {
                            c.charter.dues_bps = p.dues_bps;
                            applied = true;
                        }
                    }
                }
                ProposalKind::Withdraw => {
                    if let Some(cid) = p.target_country {
                        if self.membership.get(&p.target_market) == Some(&cid) {
                            self.membership.remove(&p.target_market);
                            self.events.push(DiplomaticEvent {
                                tick,
                                summary: format!(
                                    "Settlement {} withdrew from country {}",
                                    p.target_market, cid.0
                                ),
                            });
                            applied = true;
                        }
                    }
                }
            }
        }

        if let Some(slot) = self.proposals.get_mut(proposal_id as usize) {
            slot.resolved = true;
            slot.approved = applied;
        }
        applied
    }

    /// Sign a pairwise treaty keyed canonically by `(min(a,b), max(a,b))`.
    pub fn sign_treaty(&mut self, a: CountryId, b: CountryId, kind: TreatyKind, tick: u64) -> bool {
        if a == b {
            return false;
        }
        let (ca, cb) = if a < b { (a, b) } else { (b, a) };
        if self
            .treaties
            .iter()
            .any(|t| t.a == ca && t.b == cb && t.kind == kind && t.active)
        {
            return false;
        }
        self.treaties.push(Treaty {
            a: ca,
            b: cb,
            kind,
            signed_tick: tick,
            active: true,
        });
        self.events.push(DiplomaticEvent {
            tick,
            summary: format!("Countries {} & {} signed {:?} treaty", ca.0, cb.0, kind),
        });
        true
    }

    /// Call up one active paid volunteer militia for `country`, funded strictly from
    /// `country.treasury` and local market Berries converted to conserved Rations.
    pub fn mobilize_militia(
        &mut self,
        cid: CountryId,
        duty: MilitiaDuty,
        volunteers: Vec<u32>,
        wage_per_member: u64,
        duration_ticks: u32,
        capital_market: &mut Market,
        ledger: &mut Ledger,
    ) -> bool {
        if volunteers.is_empty() || self.militias.iter().any(|m| m.country == cid && m.active) {
            return false;
        }
        let Some(country) = self.list.iter_mut().find(|c| c.id == cid) else {
            return false;
        };
        let total_wages = wage_per_member * (volunteers.len() as u64);
        let ration_qty = volunteers.len() as u64;
        let berry_price = capital_market.prices[GoodId::BERRIES.0 as usize].max(1);
        let ration_cost = ration_qty * berry_price;
        if country.treasury < total_wages + ration_cost
            || capital_market.stock[GoodId::BERRIES.0 as usize] < ration_qty
        {
            return false;
        }
        // Conserved transfers: wages escrowed; berries bought and converted to rations.
        country.treasury -= total_wages + ration_cost;
        capital_market.coins += ration_cost;
        capital_market.stock[GoodId::BERRIES.0 as usize] -= ration_qty;
        ledger.consumed[GoodId::BERRIES.0 as usize] += ration_qty;
        ledger.renewed[GoodId::RATION.0 as usize] += ration_qty;

        self.militias.push(MilitiaUnit {
            country: cid,
            duty,
            members: volunteers,
            wage_escrow: total_wages,
            rations: ration_qty,
            ticks_remaining: duration_ticks.max(1),
            active: true,
        });
        true
    }

    /// Step active militias; when duty ends, pay escrowed wages to volunteers and return unused rations/coins.
    pub fn step_militias(&mut self, agent_coins: &mut [u64], ledger: &mut Ledger) {
        for m in &mut self.militias {
            if !m.active {
                continue;
            }
            if m.ticks_remaining > 1 {
                m.ticks_remaining -= 1;
                continue;
            }
            // Consume 1 ration on duty completion if available; consume remaining cleanly when standing down.
            if m.rations > 0 {
                ledger.consumed[GoodId::RATION.0 as usize] += m.rations;
                m.rations = 0;
            }
            let count = m.members.len().max(1) as u64;
            let share = m.wage_escrow / count;
            let paid = share * (m.members.len() as u64);
            let remainder = m.wage_escrow - paid;
            m.wage_escrow = 0;
            for &aid in &m.members {
                if let Some(slot) = agent_coins.get_mut(aid as usize) {
                    *slot += share;
                }
            }
            if remainder > 0 {
                if let Some(c) = self.list.iter_mut().find(|c| c.id == m.country) {
                    c.treasury += remainder;
                }
            }
            m.ticks_remaining = 0;
            m.active = false;
        }
    }
}
