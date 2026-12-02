//! Organic footpaths & traffic trail field (M9, roads phase 1).
//!
//! Slime-mold deposit/decay trail field inspired by `labs/trail-lab` and
//! `labs/path-network-lab`: walked corridors accumulate trail intensity on a
//! coarse spatial grid, decay deterministically over time, grant a catalog-driven
//! speed bonus, and persist in optional `XXV2` chunk `"roads"` (v1).
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::map::{MapSize, WorldMap};
use crate::nav::NavGrid;

/// Minimum intensity for a cell to count as a visible footpath.
pub const FOOTPATH_THRESHOLD: f32 = 0.20;
/// Minimum intensity for a cell to graduate into a worn trunk trail.
pub const TRUNK_THRESHOLD: f32 = 0.60;
/// Per-cell-entry deposit. One crossing of a 32u cell yields ~1-2 entries, staying
/// invisible until traffic repeats; ~6 entries within a few days reach FOOTPATH_THRESHOLD.
const DEPOSIT_STEP: f32 = 0.035;
/// Decay per daily decay step (cadence: once per TICKS_PER_DAY in phase_economy_and_urban).
/// Equilibrium intensity ~= 5.67 x daily deposits: one crossing/day sustains a faint
/// path (~0.28), five crossings/day saturate; half-life ~4.3 days without traffic.
const DECAY_FACTOR: f32 = 0.85;
const PRUNE_EPS: f32 = 0.02;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Roads {
    pub cell_size: f32,
    pub cols: u32,
    pub rows: u32,
    /// Sparse trail intensity (`0.0..=1.0`) keyed by `cy * cols + cx`.
    pub trails: BTreeMap<u32, f32>,
    /// Constructed road segments (populated in M12; additive-ready).
    #[serde(default)]
    pub constructed: BTreeMap<u32, u8>,
}

impl Roads {
    pub fn for_map(map: &WorldMap) -> Self {
        let cell_size = NavGrid::cell_size_for(map.spec.size);
        let cols = (map.width() / cell_size).ceil() as u32;
        let rows = (map.height() / cell_size).ceil() as u32;
        Self {
            cell_size,
            cols,
            rows,
            trails: BTreeMap::new(),
            constructed: BTreeMap::new(),
        }
    }

    pub fn ensure_dims(&mut self, map: &WorldMap) {
        if self.cols == 0 || self.rows == 0 || self.cell_size <= 0.0 {
            let fresh = Self::for_map(map);
            self.cell_size = fresh.cell_size;
            self.cols = fresh.cols;
            self.rows = fresh.rows;
        }
    }

    #[inline]
    pub fn cell_index(&self, x: f32, y: f32) -> Option<u32> {
        if self.cols == 0 || self.rows == 0 || self.cell_size <= 0.0 {
            return None;
        }
        let cx = ((x / self.cell_size).floor() as i32).clamp(0, self.cols as i32 - 1) as u32;
        let cy = ((y / self.cell_size).floor() as i32).clamp(0, self.rows as i32 - 1) as u32;
        Some(cy * self.cols + cx)
    }

    #[inline]
    pub fn cell_center(&self, idx: u32) -> (f32, f32) {
        let cx = idx % self.cols.max(1);
        let cy = idx / self.cols.max(1);
        (
            (cx as f32 + 0.5) * self.cell_size,
            (cy as f32 + 0.5) * self.cell_size,
        )
    }

    /// Deposit foot traffic on the coarse cell containing `(x, y)`.
    pub fn deposit(&mut self, x: f32, y: f32) {
        let Some(idx) = self.cell_index(x, y) else {
            return;
        };
        let entry = self.trails.entry(idx).or_insert(0.0);
        *entry = (*entry + DEPOSIT_STEP).min(1.0);
    }

    /// Deterministic exponential decay + pruning of unused trails.
    pub fn decay_step(&mut self) {
        self.trails.retain(|_, v| {
            *v *= DECAY_FACTOR;
            *v >= PRUNE_EPS
        });
    }

    #[inline]
    pub fn intensity_at(&self, x: f32, y: f32) -> f32 {
        self.cell_index(x, y)
            .and_then(|idx| self.trails.get(&idx).copied())
            .unwrap_or(0.0)
    }

    /// Speed multiplier bonus (`>= 1.0`) from organic trail intensity (plus constructed road tier if any).
    #[inline]
    pub fn speed_bonus_at(&self, x: f32, y: f32, max_trail_bonus: f32) -> f32 {
        let Some(idx) = self.cell_index(x, y) else {
            return 1.0;
        };
        let constructed_tier = self.constructed.get(&idx).copied().unwrap_or(0);
        if constructed_tier > 0 {
            return 1.0 + (max_trail_bonus * 1.75).min(0.45);
        }
        let intensity = self.trails.get(&idx).copied().unwrap_or(0.0);
        if intensity < FOOTPATH_THRESHOLD {
            1.0
        } else {
            let norm =
                ((intensity - FOOTPATH_THRESHOLD) / (1.0 - FOOTPATH_THRESHOLD)).clamp(0.0, 1.0);
            1.0 + norm * max_trail_bonus.max(0.0)
        }
    }

    pub fn visible_footpath_count(&self) -> usize {
        self.trails
            .values()
            .filter(|&&v| v >= FOOTPATH_THRESHOLD)
            .count()
    }

    /// Deterministic top visible trail hotspots `(x, y, intensity)` for live frame meta overlays.
    pub fn visible_hotspots(&self, limit: usize) -> Vec<[f32; 3]> {
        let mut cells: Vec<(u32, f32)> = self
            .trails
            .iter()
            .filter(|(_, &v)| v >= FOOTPATH_THRESHOLD)
            .map(|(&idx, &v)| (idx, v))
            .collect();
        // Sort deterministically by intensity descending, then cell index ascending.
        cells.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        cells.truncate(limit);
        cells
            .into_iter()
            .map(|(idx, v)| {
                let (x, y) = self.cell_center(idx);
                [x, y, v]
            })
            .collect()
    }

    /// Export a dense `0..=255` raster matching the map's trail grid (for Lane 1 `map_layers`).
    pub fn raster_bytes(&self) -> Vec<u8> {
        let total = (self.cols * self.rows) as usize;
        let mut out = vec![0u8; total];
        for (&idx, &v) in &self.trails {
            if (idx as usize) < total {
                out[idx as usize] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        out
    }

    pub fn cell_size_for_size(size: MapSize) -> f32 {
        NavGrid::cell_size_for(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> Roads {
        Roads {
            cell_size: 32.0,
            cols: 10,
            rows: 10,
            trails: BTreeMap::new(),
            constructed: BTreeMap::new(),
        }
    }

    #[test]
    fn deposit_accumulates_caps_and_thresholds_visibility() {
        let mut r = field();
        r.deposit(48.0, 48.0); // cell (1,1)
        let once = r.intensity_at(48.0, 48.0);
        assert!(
            once > 0.0 && once < FOOTPATH_THRESHOLD,
            "a single cell entry must stay invisible: {once}"
        );
        for _ in 0..40 {
            r.deposit(48.0, 48.0);
        }
        assert!(r.intensity_at(48.0, 48.0) >= TRUNK_THRESHOLD);
        for _ in 0..200 {
            r.deposit(48.0, 48.0);
        }
        assert_eq!(r.intensity_at(48.0, 48.0), 1.0, "intensity must cap at 1.0");
        // Neighbouring cells receive nothing.
        assert_eq!(r.intensity_at(80.0, 48.0), 0.0);
    }

    #[test]
    fn decay_fades_and_prunes_unused_trails() {
        let mut r = field();
        for _ in 0..20 {
            r.deposit(48.0, 48.0);
        }
        let before = r.intensity_at(48.0, 48.0);
        r.decay_step();
        let after = r.intensity_at(48.0, 48.0);
        assert!(after < before, "decay must reduce intensity");
        assert!((after - before * DECAY_FACTOR).abs() < 1e-6);
        // A faint deposit decays below the prune epsilon and is dropped entirely.
        let mut r2 = field();
        r2.deposit(48.0, 48.0);
        for _ in 0..40 {
            r2.decay_step();
        }
        assert_eq!(r2.intensity_at(48.0, 48.0), 0.0);
        assert!(
            r2.trails.is_empty(),
            "pruned cells must be removed from the map"
        );
    }

    #[test]
    fn speed_bonus_scales_with_intensity_and_respects_threshold() {
        let mut r = field();
        let max_bonus = 0.18;
        assert_eq!(r.speed_bonus_at(48.0, 48.0, max_bonus), 1.0);
        r.deposit(48.0, 48.0);
        assert_eq!(
            r.speed_bonus_at(48.0, 48.0, max_bonus),
            1.0,
            "sub-threshold intensity grants no bonus"
        );
        for _ in 0..400 {
            r.deposit(48.0, 48.0);
        }
        let saturated = r.speed_bonus_at(48.0, 48.0, max_bonus);
        assert!(
            (saturated - (1.0 + max_bonus)).abs() < 1e-6,
            "saturated trail must grant exactly the catalog bonus: {saturated}"
        );
        // Mid intensity yields a strictly intermediate bonus.
        let mut r2 = field();
        for _ in 0..15 {
            r2.deposit(48.0, 48.0);
        }
        let mid = r2.speed_bonus_at(48.0, 48.0, max_bonus);
        assert!(
            mid > 1.0 && mid < 1.0 + max_bonus,
            "mid bonus interpolation: {mid}"
        );
    }

    #[test]
    fn constructed_tier_overrides_trail_bonus() {
        let mut r = field();
        let idx = r.cell_index(48.0, 48.0).unwrap();
        r.constructed.insert(idx, 1);
        let bonus = r.speed_bonus_at(48.0, 48.0, 0.18);
        assert!(
            bonus > 1.0 + 0.18,
            "constructed road must outrank organic trail bonus"
        );
    }

    #[test]
    fn hotspots_are_deterministic_and_ordered() {
        let mut r = field();
        for _ in 0..30 {
            r.deposit(48.0, 48.0);
        }
        for _ in 0..20 {
            r.deposit(16.0, 16.0);
        }
        for _ in 0..25 {
            r.deposit(200.0, 200.0);
        }
        let a = r.visible_hotspots(8);
        let b = r.visible_hotspots(8);
        assert_eq!(a, b, "hotspot export must be deterministic");
        assert!(
            a.windows(2).all(|w| w[0][2] >= w[1][2]),
            "sorted by intensity desc"
        );
        assert!(a.iter().all(|s| s[2] >= FOOTPATH_THRESHOLD));
    }

    #[test]
    fn raster_export_dimensions_and_endianness() {
        let mut r = field();
        for _ in 0..400 {
            r.deposit(48.0, 48.0);
        }
        let raster = r.raster_bytes();
        assert_eq!(raster.len(), 100);
        let idx = r.cell_index(48.0, 48.0).unwrap() as usize;
        assert_eq!(raster[idx], 255);
        assert_eq!(raster[0], 0);
    }
}
