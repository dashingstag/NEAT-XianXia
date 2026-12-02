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

/// Static ship registry record — original urban.v1 shape, unchanged for save compat.
/// Ferry runtime state (state machine, route, passengers) lives in `Ferries`,
/// persisted in the additive optional `ships.v1` chunk (M10).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Ship {
    pub id: u32,
    pub home_port: u32,
    pub x: f32,
    pub y: f32,
    pub trips_completed: u32,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum ShipState {
    #[default]
    Docked,
    Sailing,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ShipRuntime {
    #[serde(default)]
    pub state: ShipState,
    #[serde(default)]
    pub dest_port: Option<u32>,
    #[serde(default)]
    pub wait_ticks: u32,
    /// Agent ids currently aboard (M10 ferry passengers).
    #[serde(default)]
    pub passengers: Vec<u32>,
}

/// An agent's ferry journey leg (M10). Agents do not resume a memorized intent after
/// disembarking — their NEAT brain re-decides from current needs, which reproducibly
/// reconstructs cross-water intent because needs persist through the ride.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum FerryLeg {
    /// Travelling overland toward the departure port.
    ToPort { port: u32 },
    /// Waiting at the port for a docked ship with capacity.
    Waiting { port: u32 },
    /// Aboard a ship; disembarks when it docks anywhere other than `boarded_port`.
    Aboard { ship: u32, boarded_port: u32 },
}

/// Ferry runtime state keyed by ship id — additive optional `ships.v1` chunk.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Ferries {
    pub runtime: std::collections::BTreeMap<u32, ShipRuntime>,
    /// Active ferry journey legs keyed by agent id.
    #[serde(default)]
    pub legs: std::collections::BTreeMap<u32, FerryLeg>,
}

impl Ferries {
    pub fn runtime_for(&mut self, ship_id: u32) -> &mut ShipRuntime {
        self.runtime.entry(ship_id).or_default()
    }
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

    /// Per-tick ship sailing: deterministic docked-wait, route selection (nearest other
    /// port, ties by lower port id), water-constrained movement with fixed deflection
    /// order, arrival within docking radius. Ships never cross land: a candidate step
    /// must end in non-walkable water unless the ship is currently beached.
    pub fn step_ships(
        &mut self,
        ferries: &mut Ferries,
        map: &crate::map::WorldMap,
        speed: f32,
        dock_wait: u32,
    ) {
        const DOCK_RADIUS: f32 = 28.0;
        const DEFLECTIONS: &[f32] = &[0.0, 0.5, -0.5, 1.0, -1.0, 1.57, -1.57];
        let ports: Vec<(u32, f32, f32)> = self
            .buildings
            .iter()
            .filter(|b| b.kind == BuildingKind::Port)
            .map(|b| (b.id, b.x, b.y))
            .collect();
        if ports.len() < 2 {
            return;
        }
        for ship in &mut self.ships {
            let rt = ferries.runtime_for(ship.id).clone();
            let mut rt = rt;
            match rt.state {
                ShipState::Docked => {
                    rt.wait_ticks += 1;
                    if rt.wait_ticks >= dock_wait {
                        let mut best: Option<(u32, f32)> = None;
                        for &(pid, px, py) in &ports {
                            if pid == ship.home_port {
                                continue;
                            }
                            let d = (px - ship.x).hypot(py - ship.y);
                            let better = match best {
                                None => true,
                                Some((bp, bd)) => {
                                    d < bd - 1e-4 || ((d - bd).abs() < 1e-4 && pid < bp)
                                }
                            };
                            if better {
                                best = Some((pid, d));
                            }
                        }
                        if let Some((pid, _)) = best {
                            rt.dest_port = Some(pid);
                            rt.state = ShipState::Sailing;
                            rt.wait_ticks = 0;
                        }
                    }
                }
                ShipState::Sailing => {
                    let Some(dest) = rt.dest_port else {
                        rt.state = ShipState::Docked;
                        ferries.runtime.insert(ship.id, rt);
                        continue;
                    };
                    let target = ports.iter().find(|&&(pid, _, _)| pid == dest).copied();
                    let Some((_, tx, ty)) = target else {
                        rt.state = ShipState::Docked;
                        rt.dest_port = None;
                        ferries.runtime.insert(ship.id, rt);
                        continue;
                    };
                    let dist = (tx - ship.x).hypot(ty - ship.y);
                    if dist <= DOCK_RADIUS {
                        ship.home_port = dest;
                        rt.dest_port = None;
                        rt.state = ShipState::Docked;
                        rt.wait_ticks = 0;
                        ship.trips_completed += 1;
                    } else {
                        let base = (ty - ship.y).atan2(tx - ship.x);
                        let beached = map.is_walkable(ship.x, ship.y);
                        let mut moved = false;
                        for &off in DEFLECTIONS {
                            let ang = base + off;
                            let nx = ship.x + ang.cos() * speed;
                            let ny = ship.y + ang.sin() * speed;
                            let (nx, ny) = map.clamp_pos(nx, ny);
                            // Water-only movement unless escaping a beached position.
                            if beached || !map.is_walkable(nx, ny) {
                                ship.x = nx;
                                ship.y = ny;
                                moved = true;
                                break;
                            }
                        }
                        if !moved {
                            rt.wait_ticks = rt.wait_ticks.saturating_add(1);
                        }
                        // Passengers ride with the ship.
                        for &agent in &rt.passengers {
                            let _ = agent; // positions synced by the world ferry step (M10 phase 2)
                        }
                    }
                }
            }
            ferries.runtime.insert(ship.id, rt);
        }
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
