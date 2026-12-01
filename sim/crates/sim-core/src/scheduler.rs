//! Multi-frequency tiered chunk scheduler for x25/x100 world scale (M6).
//!
//! - `Full` tier (stride 1): chunks containing settlements/guilds/parties or inside the
//!   observed viewport run every tick.
//! - `Macro` tier (stride `MACRO_STRIDE`): distant unobserved wilderness chunks run on a
//!   deterministic staggered phase (`tick % stride == chunk % stride`) with `dt * stride`
//!   so CPU work scales with active/observed density while preserving exact conservation
//!   and deterministic replay.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::map::{MapSize, WorldMap};

pub const DEFAULT_MACRO_STRIDE: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChunkTier {
    Full,
    Macro,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ChunkScheduler {
    pub enabled: bool,
    pub macro_stride: u32,
    pub active_chunks: BTreeSet<u32>,
    pub observed_chunks: BTreeSet<u32>,
    pub last_full_ticked: u32,
    pub last_macro_ticked: u32,
    pub last_skipped: u32,
}

impl ChunkScheduler {
    pub fn for_map_size(size: MapSize) -> Self {
        let enabled = matches!(size, MapSize::X25 | MapSize::X100);
        Self {
            enabled,
            macro_stride: DEFAULT_MACRO_STRIDE,
            active_chunks: BTreeSet::new(),
            observed_chunks: BTreeSet::new(),
            last_full_ticked: 0,
            last_macro_ticked: 0,
            last_skipped: 0,
        }
    }

    pub fn refresh_active_positions(
        &mut self,
        map: &WorldMap,
        positions: impl Iterator<Item = (f32, f32)>,
    ) {
        self.active_chunks.clear();
        if !self.enabled {
            return;
        }
        for (x, y) in positions {
            let cid = map.spec.chunk_of(x, y);
            self.active_chunks.insert(cid);
        }
    }

    pub fn set_observed_rect(
        &mut self,
        map: &WorldMap,
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
    ) {
        self.observed_chunks.clear();
        if !self.enabled {
            return;
        }
        let step = 256.0f32;
        let mut y = min_y.max(0.0);
        let y_end = max_y.min(map.height());
        let x_start = min_x.max(0.0);
        let x_end = max_x.min(map.width());
        while y <= y_end {
            let mut x = x_start;
            while x <= x_end {
                self.observed_chunks.insert(map.spec.chunk_of(x, y));
                x += step;
            }
            y += step;
        }
    }

    #[inline]
    pub fn tier_of(&self, chunk: u32) -> ChunkTier {
        if !self.enabled
            || self.active_chunks.contains(&chunk)
            || self.observed_chunks.contains(&chunk)
        {
            ChunkTier::Full
        } else {
            ChunkTier::Macro
        }
    }

    /// Returns `Some(dt_scale)` if `chunk` should step on `tick`, or `None` if it is on an off-stride tick.
    #[inline]
    pub fn step_scale(&self, chunk: u32, tick: u64) -> Option<f32> {
        match self.tier_of(chunk) {
            ChunkTier::Full => Some(1.0),
            ChunkTier::Macro => {
                let stride = self.macro_stride.max(1) as u64;
                if tick % stride == (chunk as u64) % stride {
                    Some(stride as f32)
                } else {
                    None
                }
            }
        }
    }
}
