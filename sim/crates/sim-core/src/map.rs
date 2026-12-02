//! Deterministic procedural world map, terrain queries, chunked fog-of-war,
//! and raster export for Lane 1 (`map_layers`).
use serde::{Deserialize, Serialize};
use sim_catalog::{Catalog, TerrainId};
use std::collections::BTreeSet;

pub const BASE_WIDTH: f32 = 3072.0;
pub const BASE_HEIGHT: f32 = 1920.0;
pub const CHUNK_SIZE: f32 = 256.0;
pub const CLIFF_SLOPE: f32 = 0.0040;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum MapSize {
    #[default]
    Classic,
    X4,
    X25,
    X100,
}

impl MapSize {
    pub fn from_str_opt(s: &str) -> Result<Self, String> {
        match s {
            "classic" => Ok(Self::Classic),
            "x4" => Ok(Self::X4),
            "x25" => Ok(Self::X25),
            "x100" => Ok(Self::X100),
            _ => Err("map size must be classic|x4|x25|x100".into()),
        }
    }

    pub fn side_scale(self) -> f32 {
        match self {
            Self::Classic => 1.0,
            Self::X4 => 2.0,
            Self::X25 => 5.0,
            Self::X100 => 10.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MapSpec {
    pub seed: u64,
    pub size: MapSize,
    pub width: f32,
    pub height: f32,
    pub generator_version: u32,
}

impl MapSpec {
    pub fn new(seed: u64, size: MapSize) -> Self {
        let scale = size.side_scale();
        Self {
            seed,
            size,
            width: BASE_WIDTH * scale,
            height: BASE_HEIGHT * scale,
            generator_version: 2,
        }
    }

    pub fn chunk_dims(&self) -> (u32, u32) {
        (
            (self.width / CHUNK_SIZE).ceil() as u32,
            (self.height / CHUNK_SIZE).ceil() as u32,
        )
    }

    pub fn chunk_of(&self, x: f32, y: f32) -> u32 {
        let (cols, rows) = self.chunk_dims();
        let cx = ((x / CHUNK_SIZE).floor() as i32).clamp(0, cols as i32 - 1) as u32;
        let cy = ((y / CHUNK_SIZE).floor() as i32).clamp(0, rows as i32 - 1) as u32;
        cy * cols + cx
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TerrainSample {
    pub terrain: TerrainId,
    pub elevation: f32,
    pub moisture: f32,
    pub qi: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WorldMap {
    pub spec: MapSpec,
}

impl WorldMap {
    pub fn new(seed: u64, size: MapSize) -> Self {
        Self {
            spec: MapSpec::new(seed, size),
        }
    }

    #[inline]
    pub fn width(&self) -> f32 {
        self.spec.width
    }

    #[inline]
    pub fn height(&self) -> f32 {
        self.spec.height
    }

    #[inline]
    pub fn clamp_pos(&self, x: f32, y: f32) -> (f32, f32) {
        (
            x.clamp(16.0, self.spec.width - 16.0),
            y.clamp(16.0, self.spec.height - 16.0),
        )
    }

    /// Order-independent deterministic terrain sampling at any world coordinate.
    pub fn sample(&self, x: f32, y: f32) -> TerrainSample {
        let nx = x / 640.0;
        let ny = y / 640.0;
        let e = fbm(self.spec.seed ^ 0x51a1, nx, ny);
        let m = fbm(self.spec.seed ^ 0x9b23, nx * 1.15 + 17.3, ny * 1.15 - 9.1);

        // Homeland ring near map center stays habitable & low-qi.
        let cx = self.spec.width * 0.5;
        let cy = self.spec.height * 0.5;
        let dx = (x - cx) / (self.spec.width * 0.5);
        let dy = (y - cy) / (self.spec.height * 0.5);
        let dist = (dx * dx + dy * dy).sqrt();
        let homeland_lift = (1.0 - (dist * 1.4).min(1.0)) * 0.28;
        let edge_drop = ((dist - 0.82).max(0.0) * 1.6).min(0.6);
        let elevation = (e + homeland_lift - edge_drop).clamp(0.0, 1.0);
        let moisture = m.clamp(0.0, 1.0);

        let qi_raw = fbm(self.spec.seed ^ 0x77cc, nx * 0.9 - 5.2, ny * 0.9 + 11.4);
        let qi = if dist < 0.30 {
            0.0
        } else {
            ((qi_raw - 0.45).max(0.0) * 1.8 * ((dist - 0.30) / 0.5).min(1.0)).clamp(0.0, 1.0)
        };

        // River ribbon using ridge noise on a secondary field.
        let river_field =
            (fbm(self.spec.seed ^ 0x3311, nx * 0.7 + 3.1, ny * 0.7 - 4.7) - 0.5).abs();
        let terrain = if elevation < 0.24 {
            TerrainId(0) // water
        } else if elevation > 0.78 {
            TerrainId(1) // rock
        } else if river_field < 0.022 && elevation < 0.62 {
            TerrainId(6) // shallow river
        } else if elevation > 0.62 {
            TerrainId(7) // hills
        } else if elevation < 0.32 && moisture > 0.58 {
            TerrainId(2) // marsh
        } else if moisture > 0.56 {
            TerrainId(3) // forest
        } else if moisture > 0.40 && elevation < 0.58 {
            TerrainId(4) // fertile
        } else {
            TerrainId(5) // grass
        };

        TerrainSample {
            terrain,
            elevation,
            moisture,
            qi,
        }
    }

    /// Directional elevation slope from `(x0, y0)` to `(x1, y1)` in elevation units per world unit.
    /// Positive = uphill, negative = downhill.
    pub fn slope_between(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
        let dist = (x1 - x0).hypot(y1 - y0);
        if dist <= 1e-4 {
            return 0.0;
        }
        let e0 = self.sample(x0, y0).elevation;
        let e1 = self.sample(x1, y1).elevation;
        (e1 - e0) / dist
    }

    /// Maximum cardinal elevation gradient around `(x, y)` (pure deterministic finite difference).
    pub fn max_local_slope(&self, x: f32, y: f32) -> f32 {
        const STEP: f32 = 16.0;
        let e = self.sample(x, y).elevation;
        let mut max_s = 0.0f32;
        for (ox, oy) in [(STEP, 0.0), (-STEP, 0.0), (0.0, STEP), (0.0, -STEP)] {
            let (nx, ny) = self.clamp_pos(x + ox, y + oy);
            let d = (nx - x).hypot(ny - y);
            if d > 1e-3 {
                max_s = max_s.max((self.sample(nx, ny).elevation - e).abs() / d);
            }
        }
        max_s
    }

    /// Multiplier applied to travel speed based on directional elevation slope.
    /// Uphill slows smoothly down to 0.45x; gentle downhill grants up to 1.12x;
    /// sheer cliffs (`|slope| >= CLIFF_SLOPE`) return 0.0 (impassable).
    pub fn slope_speed_mult(slope: f32) -> f32 {
        if slope.abs() >= CLIFF_SLOPE {
            return 0.0;
        }
        if slope > 0.0 {
            (1.0 - slope * 140.0).clamp(0.45, 1.0)
        } else {
            (1.0 + (-slope) * 40.0).clamp(1.0, 1.12)
        }
    }

    /// Effective travel speed multiplier combining catalog terrain `speed_mult` and directional slope.
    /// Returns 0.0 on unwalkable water or cliffs.
    pub fn effective_speed_mult(&self, catalog: &Catalog, x: f32, y: f32, dx: f32, dy: f32) -> f32 {
        let here = self.sample(x, y);
        let Some(tdef) = catalog.terrain(here.terrain) else {
            return 1.0;
        };
        if !tdef.walkable || tdef.speed_mult <= 0.0 {
            return 0.0;
        }
        let len = dx.hypot(dy);
        let slope = if len > 1e-4 {
            let probe = 16.0f32;
            let (px, py) = self.clamp_pos(x + (dx / len) * probe, y + (dy / len) * probe);
            self.slope_between(x, y, px, py)
        } else {
            0.0
        };
        tdef.speed_mult * Self::slope_speed_mult(slope)
    }

    pub fn is_walkable(&self, x: f32, y: f32) -> bool {
        self.sample(x, y).terrain != TerrainId(0)
    }

    pub fn is_buildable(&self, x: f32, y: f32) -> bool {
        matches!(
            self.sample(x, y).terrain,
            TerrainId(3) | TerrainId(4) | TerrainId(5) | TerrainId(7)
        )
    }

    pub fn raster(&self, target_cols: u32) -> TerrainRaster {
        let cols = target_cols.clamp(64, 512);
        let cell = self.spec.width / cols as f32;
        let rows = (self.spec.height / cell).ceil() as u32;
        let total = (cols * rows) as usize;
        let mut classes = Vec::with_capacity(total);
        let mut elevation = Vec::with_capacity(total);
        let mut qi = Vec::with_capacity(total);
        for r in 0..rows {
            let y = (r as f32 + 0.5) * cell;
            for c in 0..cols {
                let x = (c as f32 + 0.5) * cell;
                let s = self.sample(x, y);
                classes.push(s.terrain.0);
                elevation.push((s.elevation * 255.0).round() as u8);
                qi.push((s.qi * 255.0).round() as u8);
            }
        }
        TerrainRaster {
            cols,
            rows,
            cell,
            classes,
            elevation,
            qi,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TerrainRaster {
    pub cols: u32,
    pub rows: u32,
    pub cell: f32,
    pub classes: Vec<u8>,
    pub elevation: Vec<u8>,
    pub qi: Vec<u8>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Exploration {
    pub visited_chunks: BTreeSet<u32>,
}

impl Exploration {
    pub fn mark_pos(&mut self, map: &WorldMap, x: f32, y: f32) -> bool {
        let chunk = map.spec.chunk_of(x, y);
        self.visited_chunks.insert(chunk)
    }

    pub fn is_explored(&self, map: &WorldMap, x: f32, y: f32) -> bool {
        self.visited_chunks.contains(&map.spec.chunk_of(x, y))
    }

    pub fn bitgrid(&self, map: &WorldMap) -> (u32, u32, Vec<u8>) {
        let (cols, rows) = map.spec.chunk_dims();
        let mut grid = vec![0u8; (cols * rows) as usize];
        for &c in &self.visited_chunks {
            if (c as usize) < grid.len() {
                grid[c as usize] = 1;
            }
        }
        (cols, rows, grid)
    }
}

fn hash2(seed: u64, ix: i32, iy: i32) -> f32 {
    let mut h = seed
        ^ (ix as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (iy as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 30)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    (h >> 40) as f32 / 16_777_216.0
}

fn value_noise(seed: u64, x: f32, y: f32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(seed, ix, iy);
    let b = hash2(seed, ix + 1, iy);
    let c = hash2(seed, ix, iy + 1);
    let d = hash2(seed, ix + 1, iy + 1);
    let top = a + (b - a) * ux;
    let bot = c + (d - c) * ux;
    top + (bot - top) * uy
}

fn fbm(seed: u64, x: f32, y: f32) -> f32 {
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut sum = 0.0;
    let mut norm = 0.0;
    for octave in 0..4u64 {
        sum += value_noise(seed.wrapping_add(octave * 1013), x * freq, y * freq) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / norm
}
