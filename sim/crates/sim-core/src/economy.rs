//! Single-owner Economy & integer-conserved Ledger with idempotent Reservations
//! (shared foundation for trade, Adventurer Guild #60, and Countries #62).
use serde::{Deserialize, Serialize};
use sim_catalog::{Catalog, GoodId};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Reservation {
    pub id: u64,
    pub market: u32,
    pub good: Option<GoodId>,
    pub quantity: u64,
    pub coins: u64,
    pub owner_tag: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GoodAccount {
    pub good_id: u16,
    pub product: String,
    pub initial: u64,
    pub renewed: u64,
    pub stock: u64,
    pub reserved: u64,
    pub consumed: u64,
    pub construction: u64,
    pub minted: u64,
    pub error: i128,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Ledger {
    pub initial: Vec<u64>,
    pub renewed: Vec<u64>,
    pub consumed: Vec<u64>,
    pub construction: Vec<u64>,
    pub minted: Vec<u64>,
    pub coins_initial: u64,
    pub coins_minted: u64,
    pub next_reservation_id: u64,
    pub reservations: BTreeMap<u64, Reservation>,
}

impl Ledger {
    pub fn new(good_count: usize) -> Self {
        Self {
            initial: vec![0; good_count],
            renewed: vec![0; good_count],
            consumed: vec![0; good_count],
            construction: vec![0; good_count],
            minted: vec![0; good_count],
            coins_initial: 0,
            coins_minted: 0,
            next_reservation_id: 1,
            reservations: BTreeMap::new(),
        }
    }

    pub fn reserve_coins(
        &mut self,
        market: &mut Market,
        amount: u64,
        owner_tag: &str,
    ) -> Option<u64> {
        if market.coins < amount {
            return None;
        }
        market.coins -= amount;
        let id = self.next_reservation_id;
        self.next_reservation_id += 1;
        self.reservations.insert(
            id,
            Reservation {
                id,
                market: market.id,
                good: None,
                quantity: 0,
                coins: amount,
                owner_tag: owner_tag.to_string(),
            },
        );
        Some(id)
    }

    pub fn reserve_good(
        &mut self,
        market: &mut Market,
        good: GoodId,
        quantity: u64,
        owner_tag: &str,
    ) -> Option<u64> {
        let idx = good.0 as usize;
        if idx >= market.stock.len() || market.stock[idx] < quantity {
            return None;
        }
        market.stock[idx] -= quantity;
        let id = self.next_reservation_id;
        self.next_reservation_id += 1;
        self.reservations.insert(
            id,
            Reservation {
                id,
                market: market.id,
                good: Some(good),
                quantity,
                coins: 0,
                owner_tag: owner_tag.to_string(),
            },
        );
        Some(id)
    }

    /// Idempotent release: returns reserved coins/goods to the market if still open.
    pub fn release_reservation(&mut self, id: u64, markets: &mut [Market]) -> bool {
        let Some(res) = self.reservations.remove(&id) else {
            return false;
        };
        if let Some(m) = markets.get_mut(res.market as usize) {
            m.coins += res.coins;
            if let Some(g) = res.good {
                if let Some(slot) = m.stock.get_mut(g.0 as usize) {
                    *slot += res.quantity;
                }
            }
        }
        true
    }

    /// Idempotent consume: permanently consumes reserved goods for construction or consumption.
    pub fn commit_good_consumption(&mut self, id: u64, as_construction: bool) -> bool {
        let Some(res) = self.reservations.remove(&id) else {
            return false;
        };
        if let Some(g) = res.good {
            let idx = g.0 as usize;
            if as_construction {
                self.construction[idx] += res.quantity;
            } else {
                self.consumed[idx] += res.quantity;
            }
        }
        true
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ResourcePatch {
    pub id: u32,
    pub good: GoodId,
    pub x: f32,
    pub y: f32,
    pub stock: u64,
    pub capacity: u64,
    pub renewal: f64,
    pub growth: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Market {
    pub id: u32,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub coins: u64,
    pub stock: Vec<u64>,
    pub prices: Vec<u64>,
    pub sales_count: u64,
    pub revenue_total: u64,
    pub shelters: u32,
    pub homes: u32,
    pub shops: u32,
    pub workshops: u32,
}

impl Market {
    pub fn new(id: u32, name: String, x: f32, y: f32, good_count: usize, coins: u64) -> Self {
        Self {
            id,
            name,
            x,
            y,
            coins,
            stock: vec![0; good_count],
            prices: vec![4; good_count],
            sales_count: 0,
            revenue_total: 0,
            shelters: 1,
            homes: 1,
            shops: 0,
            workshops: 0,
        }
    }

    pub fn update_prices(&mut self) {
        for (stock, price) in self.stock.iter().zip(self.prices.iter_mut()) {
            *price = if *stock < 10 {
                8
            } else if *stock < 40 {
                5
            } else if *stock < 120 {
                3
            } else {
                2
            };
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Economy {
    pub ledger: Ledger,
    pub markets: Vec<Market>,
    pub patches: Vec<ResourcePatch>,
    pub total_trades: u64,
    pub total_gathers: u64,
}

impl Economy {
    pub fn new(catalog: &Catalog) -> Self {
        Self {
            ledger: Ledger::new(catalog.goods.len()),
            markets: Vec::new(),
            patches: Vec::new(),
            total_trades: 0,
            total_gathers: 0,
        }
    }

    pub fn audit_goods(
        &self,
        catalog: &Catalog,
        agent_food_berries: u64,
        agent_cargo: &[u64],
    ) -> Vec<GoodAccount> {
        let mut out = Vec::with_capacity(catalog.goods.len());
        for (i, g) in catalog.goods.iter().enumerate() {
            let mut stock: u64 = self
                .markets
                .iter()
                .map(|m| m.stock.get(i).copied().unwrap_or(0))
                .sum();
            stock += self
                .patches
                .iter()
                .filter(|p| p.good.0 as usize == i)
                .map(|p| p.stock)
                .sum::<u64>();
            stock += agent_cargo.get(i).copied().unwrap_or(0);
            if i == GoodId::BERRIES.0 as usize {
                stock += agent_food_berries;
            }
            let reserved: u64 = self
                .ledger
                .reservations
                .values()
                .filter(|r| r.good == Some(GoodId(i as u16)))
                .map(|r| r.quantity)
                .sum();
            let supply = self.ledger.initial[i] as i128 + self.ledger.renewed[i] as i128;
            let accounted = stock as i128
                + reserved as i128
                + self.ledger.consumed[i] as i128
                + self.ledger.construction[i] as i128
                + self.ledger.minted[i] as i128;
            out.push(GoodAccount {
                good_id: g.id,
                product: g.name.clone(),
                initial: self.ledger.initial[i],
                renewed: self.ledger.renewed[i],
                stock,
                reserved,
                consumed: self.ledger.consumed[i],
                construction: self.ledger.construction[i],
                minted: self.ledger.minted[i],
                error: supply - accounted,
            });
        }
        out
    }

    pub fn audit_coins(&self, agent_coins: u64) -> i128 {
        let market_coins: u64 = self.markets.iter().map(|m| m.coins).sum();
        let reserved_coins: u64 = self.ledger.reservations.values().map(|r| r.coins).sum();
        let supply = self.ledger.coins_initial as i128 + self.ledger.coins_minted as i128;
        let held = agent_coins as i128 + market_coins as i128 + reserved_coins as i128;
        supply - held
    }
}
