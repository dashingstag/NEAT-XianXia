//! Owned Urban Economy, Governance & Infrastructure subsystem (M4).
//!
//! Persisted in optional `XXV2` chunk `"urban"` (v1):
//! - Zoned districts (`Residential`, `Commercial`, `Industrial`) & buildings
//! - Municipal councils & town banks (vault coins conserved in `Ledger`)
//! - Water-block reports -> Ports & Ships
//! - Daytime road traffic census
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::economy::{Ledger, Market};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum DistrictKind {
    Residential,
    Commercial,
    Industrial,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum BuildingKind {
    Home,
    Shop,
    Workshop,
    Bank,
    Port,
    GuildHall,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Building {
    pub id: u32,
    pub market: u32,
    pub kind: BuildingKind,
    pub district: DistrictKind,
    pub x: f32,
    pub y: f32,
    pub owner: Option<u32>,
    pub lease_copper: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TownBank {
    pub market: u32,
    pub vault_coins: u64,
    pub active_loans: BTreeMap<u32, u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MunicipalCouncil {
    pub market: u32,
    pub members: Vec<u32>,
    pub tax_bps: u16,
    pub promoted_tier: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WaterBlock {
    pub market: u32,
    pub x: f32,
    pub y: f32,
    pub hits: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Ship {
    pub id: u32,
    pub home_port: u32,
    pub x: f32,
    pub y: f32,
    pub trips_completed: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Urban {
    pub buildings: Vec<Building>,
    pub banks: Vec<TownBank>,
    pub councils: Vec<MunicipalCouncil>,
    pub water_blocks: Vec<WaterBlock>,
    pub ships: Vec<Ship>,
    /// Daytime road traffic census keyed by coarse cell `(gx << 16) | gy`.
    pub traffic_census: BTreeMap<u32, u32>,
    pub road_cells: Vec<(i32, i32)>,
}

impl Urban {
    pub fn total_bank_coins(&self) -> u64 {
        self.banks.iter().map(|b| b.vault_coins).sum()
    }

    pub fn add_building(
        &mut self,
        market: u32,
        kind: BuildingKind,
        x: f32,
        y: f32,
        owner: Option<u32>,
        lease_copper: u64,
    ) -> u32 {
        let id = self.buildings.len() as u32;
        let district = match kind {
            BuildingKind::Home => DistrictKind::Residential,
            BuildingKind::Shop | BuildingKind::Bank | BuildingKind::GuildHall => {
                DistrictKind::Commercial
            }
            BuildingKind::Workshop | BuildingKind::Port => DistrictKind::Industrial,
        };
        self.buildings.push(Building {
            id,
            market,
            kind,
            district,
            x,
            y,
            owner,
            lease_copper,
        });
        id
    }

    /// Open a town bank funded strictly by transferring existing coins from `market` (0 coin creation).
    pub fn open_bank(
        &mut self,
        market: &mut Market,
        seed_coins: u64,
        ledger: &mut Ledger,
    ) -> Option<usize> {
        let _ = ledger; // Transfer is internal between market and bank vault.
        if self.banks.iter().any(|b| b.market == market.id) {
            return self.banks.iter().position(|b| b.market == market.id);
        }
        let transfer = seed_coins.min(market.coins / 2);
        if transfer == 0 {
            return None;
        }
        market.coins -= transfer;
        let idx = self.banks.len();
        self.banks.push(TownBank {
            market: market.id,
            vault_coins: transfer,
            active_loans: BTreeMap::new(),
        });
        self.add_building(
            market.id,
            BuildingKind::Bank,
            market.x - 24.0,
            market.y + 18.0,
            None,
            0,
        );
        Some(idx)
    }

    /// Issue a conserved loan from a town bank to an agent's coin balance.
    pub fn issue_loan(
        &mut self,
        market_id: u32,
        borrower: u32,
        amount: u64,
        agent_coins: &mut u64,
    ) -> bool {
        let Some(bank) = self.banks.iter_mut().find(|b| b.market == market_id) else {
            return false;
        };
        if bank.vault_coins < amount || amount == 0 {
            return false;
        }
        bank.vault_coins -= amount;
        *agent_coins += amount;
        *bank.active_loans.entry(borrower).or_insert(0) += amount;
        true
    }

    /// Repay a conserved loan from an agent's coin balance back to the town bank vault.
    pub fn repay_loan(
        &mut self,
        market_id: u32,
        borrower: u32,
        amount: u64,
        agent_coins: &mut u64,
    ) -> u64 {
        let Some(bank) = self.banks.iter_mut().find(|b| b.market == market_id) else {
            return 0;
        };
        let owed = bank.active_loans.get(&borrower).copied().unwrap_or(0);
        let pay = amount.min(owed).min(*agent_coins);
        if pay == 0 {
            return 0;
        }
        *agent_coins -= pay;
        bank.vault_coins += pay;
        let rem = owed - pay;
        if rem == 0 {
            bank.active_loans.remove(&borrower);
        } else {
            bank.active_loans.insert(borrower, rem);
        }
        pay
    }

    /// Record a shoreline water-block hit; repeated hits unlock port planning for that market.
    pub fn report_water_block(&mut self, market: u32, x: f32, y: f32) -> u32 {
        if let Some(wb) = self
            .water_blocks
            .iter_mut()
            .find(|w| w.market == market && (w.x - x).hypot(w.y - y) < 96.0)
        {
            wb.hits += 1;
            return wb.hits;
        }
        self.water_blocks.push(WaterBlock {
            market,
            x,
            y,
            hits: 1,
        });
        1
    }

    pub fn has_port(&self, market: u32) -> bool {
        self.buildings
            .iter()
            .any(|b| b.market == market && b.kind == BuildingKind::Port)
    }

    pub fn build_port(&mut self, market: u32, x: f32, y: f32) -> u32 {
        let port_id = self.add_building(market, BuildingKind::Port, x, y, None, 0);
        let ship_id = self.ships.len() as u32;
        self.ships.push(Ship {
            id: ship_id,
            home_port: port_id,
            x,
            y,
            trips_completed: 0,
        });
        port_id
    }

    /// Record daytime foot traffic on a 64-unit cell; high-traffic cells graduate into roads.
    pub fn record_daytime_traffic(&mut self, x: f32, y: f32) {
        let gx = (x / 64.0).floor() as i32;
        let gy = (y / 64.0).floor() as i32;
        let key = (((gx & 0xffff) as u32) << 16) | ((gy & 0xffff) as u32);
        let count = self.traffic_census.entry(key).or_insert(0);
        *count = count.saturating_add(1);
        if *count == 40 && !self.road_cells.contains(&(gx, gy)) {
            self.road_cells.push((gx, gy));
        }
    }

    pub fn update_council(&mut self, market: u32, tier: &str, members: Vec<u32>) {
        if let Some(c) = self.councils.iter_mut().find(|c| c.market == market) {
            c.promoted_tier = tier.to_string();
            if c.members.is_empty() && !members.is_empty() {
                c.members = members;
            }
            return;
        }
        self.councils.push(MunicipalCouncil {
            market,
            members,
            tax_bps: 250,
            promoted_tier: tier.to_string(),
        });
    }
}
