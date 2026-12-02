//! Deterministic cost-aware navigation grid and hierarchical A* routing (M8).
//!
//! Pure function of `(WorldMap, Catalog)` rebuilt at init/load so it adds zero
//! save-format bytes while guaranteeing bit-identical replay. Cell size scales
//! with map tier so memory and worst-case pathing stay bounded at x100/x400.
use sim_catalog::Catalog;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use crate::map::{MapSize, WorldMap, CLIFF_SLOPE};

const MAX_EXPANSIONS: usize = 2048;
const MAX_CACHE_ENTRIES: usize = 4096;
const COST_SCALE: f32 = 1000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NavStep {
    Direct(f32, f32),
    Waypoint(f32, f32),
    Blocked,
}

#[derive(Clone, Debug)]
pub struct NavGrid {
    pub cols: u32,
    pub rows: u32,
    pub cell: f32,
    /// Traversal cost multiplier per cell (`f32::INFINITY` = impassable water/cliff).
    pub cost: Vec<f32>,
    /// Deterministic pure-function memoization cache `(start_cell, goal_cell) -> Option<next_cell>`.
    /// Never affects output semantics (cache hit == fresh A* compute), preserving bit-identical replay.
    step_cache: BTreeMap<(u32, u32), Option<u32>>,
}

impl NavGrid {
    pub fn cell_size_for(size: MapSize) -> f32 {
        match size {
            MapSize::Classic | MapSize::X4 => 32.0,
            MapSize::X25 => 64.0,
            MapSize::X100 => 128.0,
        }
    }

    pub fn from_map(map: &WorldMap, catalog: &Catalog) -> Self {
        let cell = Self::cell_size_for(map.spec.size);
        let cols = (map.width() / cell).ceil() as u32;
        let rows = (map.height() / cell).ceil() as u32;
        let total = (cols * rows) as usize;
        let mut cost = Vec::with_capacity(total);
        for r in 0..rows {
            let y = ((r as f32 + 0.5) * cell).min(map.height() - 1.0);
            for c in 0..cols {
                let x = ((c as f32 + 0.5) * cell).min(map.width() - 1.0);
                let sample = map.sample(x, y);
                let tdef = catalog.terrain(sample.terrain);
                let walkable = tdef.map(|t| t.walkable).unwrap_or(false);
                let sm = tdef.map(|t| t.speed_mult).unwrap_or(0.0);
                let slope = map.max_local_slope(x, y);
                if !walkable || sm <= 0.0 || slope >= CLIFF_SLOPE {
                    cost.push(f32::INFINITY);
                } else {
                    let slope_penalty = 1.0 + (slope * 90.0).min(0.6);
                    cost.push(slope_penalty / sm.max(0.1));
                }
            }
        }
        Self {
            cols,
            rows,
            cell,
            cost,
            step_cache: BTreeMap::new(),
        }
    }

    /// Construct directly from an explicit cost grid for deterministic synthetic fixtures.
    pub fn from_cells(cols: u32, rows: u32, cell: f32, cost: Vec<f32>) -> Self {
        assert_eq!(cost.len(), (cols * rows) as usize);
        Self {
            cols,
            rows,
            cell,
            cost,
            step_cache: BTreeMap::new(),
        }
    }

    #[inline]
    pub fn cell_of(&self, x: f32, y: f32) -> (u32, u32) {
        let cx = ((x / self.cell).floor() as i32).clamp(0, self.cols as i32 - 1) as u32;
        let cy = ((y / self.cell).floor() as i32).clamp(0, self.rows as i32 - 1) as u32;
        (cx, cy)
    }

    #[inline]
    pub fn idx(&self, cx: u32, cy: u32) -> u32 {
        cy * self.cols + cx
    }

    #[inline]
    pub fn cell_center(&self, idx: u32) -> (f32, f32) {
        let cx = idx % self.cols;
        let cy = idx / self.cols;
        ((cx as f32 + 0.5) * self.cell, (cy as f32 + 0.5) * self.cell)
    }

    #[inline]
    pub fn is_cell_walkable(&self, cx: u32, cy: u32) -> bool {
        self.cost[self.idx(cx, cy) as usize].is_finite()
    }

    /// Fast raycast check along `(x0, y0) -> (x1, y1)`.
    /// Returns `(clear, max_cost)` where `clear` is false if any sampled cell is impassable.
    pub fn line_profile(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> (bool, f32) {
        let dist = (x1 - x0).hypot(y1 - y0);
        let steps = ((dist / (self.cell * 0.5)).ceil() as usize).max(1);
        let mut max_c = 1.0f32;
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let px = x0 + (x1 - x0) * t;
            let py = y0 + (y1 - y0) * t;
            let (cx, cy) = self.cell_of(px, py);
            let c = self.cost[self.idx(cx, cy) as usize];
            if !c.is_finite() {
                return (false, f32::INFINITY);
            }
            max_c = max_c.max(c);
        }
        (true, max_c)
    }

    /// Returns the next deterministic movement target toward `(tx, ty)`.
    pub fn next_waypoint(&mut self, x: f32, y: f32, tx: f32, ty: f32) -> NavStep {
        let (sx, sy) = self.cell_of(x, y);
        let (gx, gy) = self.cell_of(tx, ty);
        let s_idx = self.idx(sx, sy);
        let g_idx = self.idx(gx, gy);

        if !self.cost[g_idx as usize].is_finite() {
            return NavStep::Blocked;
        }
        if s_idx == g_idx {
            return NavStep::Direct(tx, ty);
        }

        // Fast path: clear line without severe slow-terrain penalty -> go straight.
        let (clear, max_c) = self.line_profile(x, y, tx, ty);
        if clear && max_c <= 1.35 {
            return NavStep::Direct(tx, ty);
        }

        let next_cell = if let Some(&cached) = self.step_cache.get(&(s_idx, g_idx)) {
            cached
        } else {
            let computed = self.astar_first_step(s_idx, g_idx);
            if self.step_cache.len() >= MAX_CACHE_ENTRIES {
                self.step_cache.clear();
            }
            self.step_cache.insert((s_idx, g_idx), computed);
            computed
        };

        match next_cell {
            Some(nc) if nc == g_idx => NavStep::Direct(tx, ty),
            Some(nc) => {
                let (wx, wy) = self.cell_center(nc);
                NavStep::Waypoint(wx, wy)
            }
            None => {
                // If A* hit its expansion cap on a clear slow-terrain line, fall back to direct.
                if clear {
                    NavStep::Direct(tx, ty)
                } else {
                    NavStep::Blocked
                }
            }
        }
    }

    /// Pure deterministic A* returning the first cell to step toward (smoothed by LOS along the path).
    fn astar_first_step(&self, start: u32, goal: u32) -> Option<u32> {
        let gx = (goal % self.cols) as i32;
        let gy = (goal / self.cols) as i32;
        let heuristic = |idx: u32| -> u32 {
            let cx = (idx % self.cols) as i32;
            let cy = (idx / self.cols) as i32;
            let dx = (cx - gx).abs() as f32;
            let dy = (cy - gy).abs() as f32;
            // Octile distance scaled by COST_SCALE (admissible since min cell cost >= 1.0).
            let oct = dx.max(dy) + 0.41421356 * dx.min(dy);
            (oct * COST_SCALE) as u32
        };

        let mut g_score: BTreeMap<u32, u32> = BTreeMap::new();
        let mut came_from: BTreeMap<u32, u32> = BTreeMap::new();
        let mut open: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
        g_score.insert(start, 0);
        open.push(Reverse((heuristic(start), start)));

        // Fixed neighbor order for determinism (4 cardinal, then 4 diagonal).
        const DIRS: [(i32, i32, f32); 8] = [
            (1, 0, 1.0),
            (-1, 0, 1.0),
            (0, 1, 1.0),
            (0, -1, 1.0),
            (1, 1, 1.4142135),
            (1, -1, 1.4142135),
            (-1, 1, 1.4142135),
            (-1, -1, 1.4142135),
        ];

        let mut expansions = 0usize;
        let mut found = false;
        while let Some(Reverse((_, cur))) = open.pop() {
            if cur == goal {
                found = true;
                break;
            }
            expansions += 1;
            if expansions > MAX_EXPANSIONS {
                break;
            }
            let cur_g = match g_score.get(&cur) {
                Some(&v) => v,
                None => continue,
            };
            let cx = (cur % self.cols) as i32;
            let cy = (cur / self.cols) as i32;

            for &(ox, oy, dist_mul) in &DIRS {
                let nx = cx + ox;
                let ny = cy + oy;
                if nx < 0 || ny < 0 || nx >= self.cols as i32 || ny >= self.rows as i32 {
                    continue;
                }
                let n_idx = self.idx(nx as u32, ny as u32);
                let n_cost = self.cost[n_idx as usize];
                if !n_cost.is_finite() {
                    continue;
                }
                // Prevent diagonal corner-cutting across water/cliffs.
                if ox != 0 && oy != 0 {
                    let c1 = self.cost[self.idx((cx + ox) as u32, cy as u32) as usize];
                    let c2 = self.cost[self.idx(cx as u32, (cy + oy) as u32) as usize];
                    if !c1.is_finite() || !c2.is_finite() {
                        continue;
                    }
                }
                let step_cost = ((n_cost * dist_mul * COST_SCALE).round() as u32).max(1);
                let cand_g = cur_g.saturating_add(step_cost);
                let prev_g = g_score.get(&n_idx).copied().unwrap_or(u32::MAX);
                if cand_g < prev_g {
                    g_score.insert(n_idx, cand_g);
                    came_from.insert(n_idx, cur);
                    open.push(Reverse((cand_g.saturating_add(heuristic(n_idx)), n_idx)));
                }
            }
        }

        if !found {
            return None;
        }

        // Reconstruct path from goal back to start (excluding start).
        let mut path = Vec::new();
        let mut cur = goal;
        while cur != start {
            path.push(cur);
            cur = *came_from.get(&cur)?;
        }
        path.reverse();

        // Pick the farthest early waypoint along the path with a clear walkable LOS (up to 4 hops).
        let (sx, sy) = self.cell_center(start);
        let mut best = path[0];
        for &node in path.iter().take(4).skip(1) {
            let (nx, ny) = self.cell_center(node);
            let (clear, _) = self.line_profile(sx, sy, nx, ny);
            if clear {
                best = node;
            } else {
                break;
            }
        }
        Some(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detours_around_water_barrier_deterministically() {
        // 12x9 grid with a vertical water wall at x=5, y=1..7 (open gaps at y=0 and y=8).
        let (cols, rows, cell) = (12u32, 9u32, 32.0f32);
        let mut costs = vec![1.0f32; (cols * rows) as usize];
        for y in 1..8 {
            costs[(y * cols + 5) as usize] = f32::INFINITY;
        }
        let mut nav = NavGrid::from_cells(cols, rows, cell, costs);
        let (mut x, mut y) = nav.cell_center(nav.idx(2, 4));
        let (gx, gy) = nav.cell_center(nav.idx(9, 4));

        // Walk to goal using next_waypoint, asserting we never step into water.
        let mut steps = 0;
        while (gx - x).hypot(gy - y) > 16.0 && steps < 200 {
            let (tx, ty) = match nav.next_waypoint(x, y, gx, gy) {
                NavStep::Direct(wx, wy) | NavStep::Waypoint(wx, wy) => (wx, wy),
                NavStep::Blocked => panic!("barrier has open gaps; path must exist"),
            };
            let dx = tx - x;
            let dy = ty - y;
            let d = dx.hypot(dy).max(1e-4);
            let step = 12.0f32.min(d);
            x += (dx / d) * step;
            y += (dy / d) * step;
            let (cx, cy) = nav.cell_of(x, y);
            assert!(
                nav.is_cell_walkable(cx, cy),
                "stepped into water at ({cx},{cy})"
            );
            steps += 1;
        }
        assert!(
            (gx - x).hypot(gy - y) <= 16.0,
            "did not reach goal around barrier"
        );
    }

    #[test]
    fn enclosed_target_reports_blocked_instead_of_grinding() {
        let (cols, rows, cell) = (10u32, 10u32, 32.0f32);
        let mut costs = vec![1.0f32; (cols * rows) as usize];
        // Water ring enclosing (7, 7).
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if dx != 0 || dy != 0 {
                    let cx = (7 + dx) as u32;
                    let cy = (7 + dy) as u32;
                    costs[(cy * cols + cx) as usize] = f32::INFINITY;
                }
            }
        }
        let mut nav = NavGrid::from_cells(cols, rows, cell, costs);
        let (sx, sy) = nav.cell_center(nav.idx(1, 1));
        let (gx, gy) = nav.cell_center(nav.idx(7, 7));
        assert_eq!(nav.next_waypoint(sx, sy, gx, gy), NavStep::Blocked);
    }

    #[test]
    fn prefers_fast_open_detour_over_slow_marsh_wall() {
        // Direct row y=3 has slow marsh (cost 2.5) at x=4..6; row y=2 is fast open grass (1.0).
        let (cols, rows, cell) = (10u32, 7u32, 32.0f32);
        let mut costs = vec![1.0f32; (cols * rows) as usize];
        for x in 3..7 {
            costs[(3 * cols + x) as usize] = 2.5;
        }
        let mut nav = NavGrid::from_cells(cols, rows, cell, costs);
        let (sx, sy) = nav.cell_center(nav.idx(2, 3));
        let (gx, gy) = nav.cell_center(nav.idx(7, 3));
        let step = nav.next_waypoint(sx, sy, gx, gy);
        match step {
            NavStep::Waypoint(_, wy) => {
                // Must steer off the marsh row (y=3 -> wy != sy).
                assert!(
                    (wy - sy).abs() > 1.0,
                    "expected detour around marsh, got {step:?}"
                );
            }
            other => panic!("expected waypoint detour around slow marsh, got {other:?}"),
        }
    }
}
