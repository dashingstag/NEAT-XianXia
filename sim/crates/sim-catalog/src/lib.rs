//! Single source of truth for goods, wildlife species, terrains, action families,
//! actions, and settlement promotion rules. Loaded from `world/catalog.json` and
//! sent once to viewers on handshake (eliminating magic-int drift, #99 & #100).
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

pub const EMBEDDED_CATALOG_JSON: &str = include_str!("../../../../world/catalog.json");

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GoodId(pub u16);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpeciesId(pub u16);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TerrainId(pub u8);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FamilyId(pub u16);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActionId(pub u16);

impl GoodId {
    pub const BERRIES: Self = Self(0);
    pub const TIMBER: Self = Self(1);
    pub const STONE: Self = Self(2);
    pub const FISH: Self = Self(3);
    pub const GOLD_ORE: Self = Self(4);
    pub const SILVER_ORE: Self = Self(5);
    pub const COPPER_ORE: Self = Self(6);
    pub const IRON: Self = Self(7);
    pub const RICE: Self = Self(8);
    pub const WOOD_AXE: Self = Self(9);
    pub const PICKAXE: Self = Self(10);
    pub const MEAT: Self = Self(11);
    pub const SPIRIT_HERB: Self = Self(12);
    pub const SPEAR: Self = Self(13);
    pub const BOW: Self = Self(14);
    pub const RATION: Self = Self(15);
    pub const SPIRIT_STONE: Self = Self(16);
}

impl FamilyId {
    pub const SURVIVAL: Self = Self(0);
    pub const GATHER: Self = Self(1);
    pub const TRADE: Self = Self(2);
    pub const BUILD: Self = Self(3);
    pub const SOCIAL: Self = Self(4);
    pub const EXPLORE: Self = Self(5);
}

impl ActionId {
    pub const REST: Self = Self(0);
    pub const FORAGE: Self = Self(1);
    pub const BUY_FOOD: Self = Self(2);
    pub const GATHER_RESOURCE: Self = Self(3);
    pub const DELIVER: Self = Self(4);
    pub const TRADE_ROUTE: Self = Self(5);
    pub const MINT_ORE: Self = Self(6);
    pub const BUILD_SHELTER: Self = Self(7);
    pub const FOUND_CAMP: Self = Self(8);
    pub const SOCIALIZE: Self = Self(9);
    pub const EXPLORE_FRONTIER: Self = Self(10);
    pub const HUNT: Self = Self(11);
    pub const BUTCHER_CARCASS: Self = Self(12);
    pub const CRAFT_WEAPON: Self = Self(13);
    pub const STUDY: Self = Self(14);
    pub const TEACH: Self = Self(15);
    pub const BUILD_SHOP: Self = Self(16);
    pub const BUILD_WORKSHOP: Self = Self(17);
    pub const BUILD_PORT: Self = Self(18);
    pub const JOIN_GUILD: Self = Self(19);
    pub const CRAFT_RATION: Self = Self(20);
    pub const JOIN_EXPEDITION: Self = Self(21);
    pub const INVESTIGATE: Self = Self(22);
    pub const RETURN_GUILD: Self = Self(23);
    pub const CULTIVATE: Self = Self(24);
    pub const EXPERIMENT_DAO: Self = Self(25);
    pub const INSCRIBE_SCROLL: Self = Self(26);
    pub const MILITIA_ESCORT: Self = Self(27);
    pub const SEND_ENVOY: Self = Self(28);
    pub const FISH: Self = Self(29);
    pub const CRAFT_BOAT: Self = Self(30);
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GoodDef {
    pub id: u16,
    pub key: String,
    pub name: String,
    pub weight: u32,
    pub mint_value: u64,
    pub nutrition: u32,
    pub glyph: String,
    pub fallback_color: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SpeciesDef {
    pub id: u16,
    pub key: String,
    pub name: String,
    pub predator: bool,
    pub max_health: u32,
    pub speed: f32,
    pub meat_portions: u32,
    pub glyph: String,
    pub fallback_color: String,
    pub fallback_shape: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UnknownSpeciesFallback {
    pub name: String,
    pub fallback_color: String,
    pub fallback_shape: String,
    pub glyph: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TerrainDef {
    pub id: u8,
    pub key: String,
    pub name: String,
    pub walkable: bool,
    pub buildable: bool,
    pub speed_mult: f32,
    pub color: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ActionFamilyDef {
    pub id: u16,
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ActionDef {
    pub id: u16,
    pub key: String,
    pub family: u16,
    pub label: String,
    pub pose: String,
    pub color: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BuildingKindDef {
    pub id: u16,
    pub key: String,
    pub name: String,
    pub color: String,
    pub size: f32,
    #[serde(default)]
    pub glyph: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SettlementTierRule {
    pub tier: String,
    pub name: String,
    pub min_population: u32,
    pub min_homes: u32,
    pub min_shops: u32,
    pub min_workshops: u32,
}

fn default_trail_speed_bonus() -> f32 {
    0.18
}

fn default_ship_speed() -> f32 {
    3.5
}

fn default_ship_dock_wait() -> u32 {
    240
}

fn default_ferry_fare() -> u64 {
    2
}
fn default_ship_capacity() -> u32 {
    8
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WorldRules {
    pub max_markets: usize,
    pub settlement_tiers: Vec<SettlementTierRule>,
    pub gazette_copper: u64,
    pub lease_review_copper: u64,
    #[serde(default = "default_trail_speed_bonus")]
    pub trail_speed_bonus: f32,
    #[serde(default = "default_ship_speed")]
    pub ship_speed: f32,
    #[serde(default = "default_ship_dock_wait")]
    pub ship_dock_wait_ticks: u32,
    #[serde(default = "default_ferry_fare")]
    pub ferry_fare_copper: u64,
    #[serde(default = "default_ship_capacity")]
    pub ship_capacity: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Catalog {
    pub version: u32,
    pub goods: Vec<GoodDef>,
    pub species: Vec<SpeciesDef>,
    pub unknown_species_fallback: UnknownSpeciesFallback,
    pub terrains: Vec<TerrainDef>,
    pub action_families: Vec<ActionFamilyDef>,
    pub actions: Vec<ActionDef>,
    #[serde(default)]
    pub building_kinds: Vec<BuildingKindDef>,
    pub rules: WorldRules,
}

impl Catalog {
    pub fn default_embedded() -> Self {
        Self::from_json_str(EMBEDDED_CATALOG_JSON)
            .expect("embedded world/catalog.json must be valid")
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("read catalog: {e}"))?;
        Self::from_json_str(&text)
    }

    pub fn from_json_str(text: &str) -> Result<Self, String> {
        let cat: Self = serde_json::from_str(text).map_err(|e| format!("parse catalog: {e}"))?;
        cat.validate()?;
        Ok(cat)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.goods.is_empty() {
            return Err("catalog must define at least one good".into());
        }
        for (i, g) in self.goods.iter().enumerate() {
            if g.id as usize != i {
                return Err(format!("good {} id mismatch: expected {i}", g.key));
            }
        }
        for (i, s) in self.species.iter().enumerate() {
            if s.id as usize != i {
                return Err(format!("species {} id mismatch: expected {i}", s.key));
            }
        }
        for (i, t) in self.terrains.iter().enumerate() {
            if t.id as usize != i {
                return Err(format!("terrain {} id mismatch: expected {i}", t.key));
            }
        }
        for (i, f) in self.action_families.iter().enumerate() {
            if f.id as usize != i {
                return Err(format!("action family {} id mismatch: expected {i}", f.key));
            }
        }
        for (i, a) in self.actions.iter().enumerate() {
            if a.id as usize != i {
                return Err(format!("action {} id mismatch: expected {i}", a.key));
            }
            if a.family as usize >= self.action_families.len() {
                return Err(format!(
                    "action {} references unknown family {}",
                    a.key, a.family
                ));
            }
        }
        if self.rules.settlement_tiers.is_empty() {
            return Err("catalog must define settlement_tiers".into());
        }
        Ok(())
    }

    #[inline]
    pub fn good(&self, id: GoodId) -> Option<&GoodDef> {
        self.goods.get(id.0 as usize)
    }

    #[inline]
    pub fn species(&self, id: SpeciesId) -> Option<&SpeciesDef> {
        self.species.get(id.0 as usize)
    }

    /// Resolves known species or returns the documented fallback metadata (#100).
    pub fn species_display(&self, id: SpeciesId) -> (&str, &str, &str) {
        if let Some(s) = self.species(id) {
            (&s.name, &s.fallback_color, &s.fallback_shape)
        } else {
            (
                &self.unknown_species_fallback.name,
                &self.unknown_species_fallback.fallback_color,
                &self.unknown_species_fallback.fallback_shape,
            )
        }
    }

    #[inline]
    pub fn terrain(&self, id: TerrainId) -> Option<&TerrainDef> {
        self.terrains.get(id.0 as usize)
    }

    #[inline]
    pub fn action(&self, id: ActionId) -> Option<&ActionDef> {
        self.actions.get(id.0 as usize)
    }

    pub fn settlement_tier(
        &self,
        population: u32,
        homes: u32,
        shops: u32,
        workshops: u32,
    ) -> &SettlementTierRule {
        let mut best = &self.rules.settlement_tiers[0];
        for rule in &self.rules.settlement_tiers {
            if population >= rule.min_population
                && homes >= rule.min_homes
                && shops >= rule.min_shops
                && workshops >= rule.min_workshops
            {
                best = rule;
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_catalog_validates_and_resolves_unknown_species() {
        let cat = Catalog::default_embedded();
        assert_eq!(cat.good(GoodId::BERRIES).unwrap().key, "berries");
        assert_eq!(cat.species_display(SpeciesId(0)).0, "Rabbit");
        let (name, color, shape) = cat.species_display(SpeciesId(999));
        assert_eq!(name, "Unknown Beast");
        assert_eq!(shape, "diamond");
        assert!(!color.is_empty());
    }

    #[test]
    fn settlement_tier_rules_come_from_catalog() {
        let cat = Catalog::default_embedded();
        assert_eq!(cat.settlement_tier(5, 0, 0, 0).tier, "camp");
        assert_eq!(cat.settlement_tier(15, 2, 1, 0).tier, "village");
        assert_eq!(cat.settlement_tier(35, 3, 3, 3).tier, "town");
    }
}
