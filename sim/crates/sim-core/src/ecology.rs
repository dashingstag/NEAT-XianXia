//! Owned wildlife & carcass subsystem driven by Catalog species definitions.
use neat_core::Rng;
use serde::{Deserialize, Serialize};
use sim_catalog::{ActionId, Catalog, SpeciesId};

use crate::map::WorldMap;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Animal {
    pub id: u32,
    pub species: SpeciesId,
    pub x: f32,
    pub y: f32,
    pub den_x: f32,
    pub den_y: f32,
    pub health: f32,
    pub young: bool,
    pub alive: bool,
    pub action: ActionId,
    pub heading: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Carcass {
    pub id: u32,
    pub species: SpeciesId,
    pub x: f32,
    pub y: f32,
    pub portions: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Ecology {
    pub animals: Vec<Animal>,
    pub carcasses: Vec<Carcass>,
}

impl Ecology {
    pub fn seed_initial(map: &WorldMap, catalog: &Catalog, count: usize, rng: &mut Rng) -> Self {
        let mut animals = Vec::with_capacity(count);
        if catalog.species.is_empty() {
            return Self::default();
        }
        for i in 0..count {
            let mut x = map.width() * (0.1 + 0.8 * rng.unit());
            let mut y = map.height() * (0.1 + 0.8 * rng.unit());
            for _ in 0..12 {
                if map.is_walkable(x, y) {
                    break;
                }
                x = map.width() * (0.1 + 0.8 * rng.unit());
                y = map.height() * (0.1 + 0.8 * rng.unit());
            }
            let sp = &catalog.species[i % catalog.species.len()];
            animals.push(Animal {
                id: i as u32,
                species: SpeciesId(sp.id),
                x,
                y,
                den_x: x,
                den_y: y,
                health: sp.max_health as f32,
                young: rng.unit() < 0.2,
                alive: true,
                action: ActionId::REST,
                heading: rng.unit() * std::f32::consts::TAU,
            });
        }
        Self {
            animals,
            carcasses: Vec::new(),
        }
    }

    pub fn step(&mut self, map: &WorldMap, catalog: &Catalog, dt: f32, rng: &mut Rng) {
        for a in &mut self.animals {
            if !a.alive {
                continue;
            }
            let speed = catalog.species(a.species).map(|s| s.speed).unwrap_or(24.0);
            if rng.unit() < 0.08 {
                let dx = a.den_x - a.x;
                let dy = a.den_y - a.y;
                if dx * dx + dy * dy > 320.0 * 320.0 {
                    a.heading = dy.atan2(dx);
                } else {
                    a.heading = (a.heading + rng.signed() * 1.1).rem_euclid(std::f32::consts::TAU);
                }
            }
            let nx = a.x + a.heading.cos() * speed * dt;
            let ny = a.y + a.heading.sin() * speed * dt;
            let (cx, cy) = map.clamp_pos(nx, ny);
            if map.is_walkable(cx, cy) {
                a.x = cx;
                a.y = cy;
            } else {
                a.heading =
                    (a.heading + std::f32::consts::PI * 0.75).rem_euclid(std::f32::consts::TAU);
            }
        }
    }
}
