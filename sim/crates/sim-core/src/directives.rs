//! Bounded player movement directives (M7).
//!
//! Stored in optional `XXV2` chunk `"directives"` (v1) so existing saves keep loading cleanly.
//! Agents remain NEAT-autonomous: directives are bounded in duration/length, enforce a short
//! cooldown, and yield automatically to critical survival needs (starvation, collapse, low health).
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::map::WorldMap;

pub const MAX_DIRECTIVE_POINTS: usize = 64;
/// Default directive lifetime in ticks (300 ticks = 30s at 1x, ~840 world units max range).
pub const DIRECTIVE_DURATION_TICKS: u64 = 300;
/// Short cooldown between directives on the same agent after expiry/completion.
pub const DIRECTIVE_COOLDOWN_TICKS: u64 = 15;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PlayerDirective {
    pub waypoints: Vec<(f32, f32)>,
    pub cursor: usize,
    pub issued_tick: u64,
    pub expires_tick: u64,
}

impl PlayerDirective {
    pub fn current_target(&self) -> Option<(f32, f32)> {
        self.waypoints.get(self.cursor).copied()
    }

    pub fn remaining_waypoints(&self) -> usize {
        self.waypoints.len().saturating_sub(self.cursor)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Directives {
    pub active: BTreeMap<u32, PlayerDirective>,
    pub cooldown_until: BTreeMap<u32, u64>,
}

impl Directives {
    /// Assign a bounded path directive to an agent. Clamps coordinates to map bounds and skips
    /// unwalkable deep-water points. Returns the number of accepted walkable waypoints.
    pub fn assign(
        &mut self,
        agent_id: u32,
        raw_path: Vec<(f32, f32)>,
        tick: u64,
        map: &WorldMap,
    ) -> Result<usize, String> {
        if raw_path.is_empty() {
            return Err("directive path must contain at least one point".into());
        }
        if let Some(&until) = self.cooldown_until.get(&agent_id) {
            if tick < until {
                return Err(format!(
                    "agent {agent_id} directive on cooldown until tick {until}"
                ));
            }
        }
        let mut waypoints = Vec::with_capacity(raw_path.len().min(MAX_DIRECTIVE_POINTS));
        for (px, py) in raw_path.into_iter().take(MAX_DIRECTIVE_POINTS) {
            if !px.is_finite() || !py.is_finite() {
                continue;
            }
            let (cx, cy) = map.clamp_pos(px, py);
            if map.is_walkable(cx, cy) {
                waypoints.push((cx, cy));
            }
        }
        if waypoints.is_empty() {
            return Err("directive path had no walkable points".into());
        }
        let count = waypoints.len();
        // Expiry scales with path length so long drags complete across slow terrain (D1).
        let expires = tick + DIRECTIVE_DURATION_TICKS + (count as u64) * 40;
        self.active.insert(
            agent_id,
            PlayerDirective {
                waypoints,
                cursor: 0,
                issued_tick: tick,
                expires_tick: expires,
            },
        );
        Ok(count)
    }

    /// Returns the active directive target if present, unexpired, and not interrupted by critical needs.
    pub fn active_target(
        &mut self,
        agent_id: u32,
        tick: u64,
        critical_need: bool,
    ) -> Option<(f32, f32)> {
        if critical_need {
            if self.active.remove(&agent_id).is_some() {
                self.cooldown_until
                    .insert(agent_id, tick + DIRECTIVE_COOLDOWN_TICKS);
            }
            return None;
        }
        let expired = self
            .active
            .get(&agent_id)
            .map(|d| tick >= d.expires_tick || d.cursor >= d.waypoints.len())
            .unwrap_or(false);
        if expired {
            self.active.remove(&agent_id);
            self.cooldown_until
                .insert(agent_id, tick + DIRECTIVE_COOLDOWN_TICKS);
            return None;
        }
        self.active.get(&agent_id).and_then(|d| d.current_target())
    }

    /// Advance cursor once the agent reaches the current waypoint; returns true when path completed.
    pub fn advance_if_reached(&mut self, agent_id: u32, x: f32, y: f32, tick: u64) -> bool {
        let Some(dir) = self.active.get_mut(&agent_id) else {
            return false;
        };
        while let Some((wx, wy)) = dir.current_target() {
            if (wx - x).hypot(wy - y) <= 18.0 {
                dir.cursor += 1;
            } else {
                break;
            }
        }
        if dir.cursor >= dir.waypoints.len() {
            self.active.remove(&agent_id);
            self.cooldown_until
                .insert(agent_id, tick + DIRECTIVE_COOLDOWN_TICKS);
            true
        } else {
            false
        }
    }

    pub fn get(&self, agent_id: u32) -> Option<&PlayerDirective> {
        self.active.get(&agent_id)
    }
}
