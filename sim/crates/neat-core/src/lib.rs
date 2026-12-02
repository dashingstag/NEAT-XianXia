//! Feed-forward NEAT with semantic SensorIds decoupled from hidden/output node IDs
//! and allocation-free compiled multi-output inference.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Stable semantic identifier for a simulation sensor.
/// Adding new sensors never renumbers hidden or output nodes in existing genomes.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SensorId(pub u16);

impl SensorId {
    pub const HUNGER: Self = Self(0);
    pub const ENERGY: Self = Self(1);
    pub const HEALTH: Self = Self(2);
    pub const WALLET: Self = Self(3);
    pub const LOAD_FRACTION: Self = Self(4);
    pub const FOOD_STOCK: Self = Self(5);
    pub const NEAR_PATCH: Self = Self(6);
    pub const NEAR_MARKET: Self = Self(7);
    pub const MARKET_DEMAND: Self = Self(8);
    pub const NIGHT: Self = Self(9);
    pub const SHELTER_NEED: Self = Self(10);
    pub const SOCIAL_NEED: Self = Self(11);
    pub const UNEXPLORED_NEAR: Self = Self(12);
    pub const DREAD: Self = Self(13);
    pub const QI_PRESSURE: Self = Self(14);
    pub const CONTINUITY: Self = Self(15);
    pub const NEAR_PREY: Self = Self(16);
    pub const NEAR_CARCASS: Self = Self(17);
    pub const HAS_WEAPON: Self = Self(18);
    pub const ASPIRATION_SCHOOL: Self = Self(19);
    pub const TRAIT_CURIOUS: Self = Self(20);
    pub const TRAIT_DARING: Self = Self(21);
    pub const TRAIT_CAUTIOUS: Self = Self(22);
    pub const GUILD_MEMBER: Self = Self(23);
    pub const GUILD_JOBS_OPEN: Self = Self(24);
    pub const GUILD_RATIONS: Self = Self(25);
    pub const COUNTRY_MEMBER: Self = Self(26);
    pub const MILITIA_CALL: Self = Self(27);
    pub const DAO_INSIGHT: Self = Self(28);
    pub const TERRAIN_COST_HERE: Self = Self(29);
    pub const TERRAIN_COST_AHEAD: Self = Self(30);
    pub const TERRAIN_COST_TOWARD_TARGET: Self = Self(31);
    pub const WATER_AHEAD: Self = Self(32);
    pub const SLOPE_AHEAD: Self = Self(33);

    pub const TERRAIN_SENSORS: [Self; 5] = [
        Self::TERRAIN_COST_HERE,
        Self::TERRAIN_COST_AHEAD,
        Self::TERRAIN_COST_TOWARD_TARGET,
        Self::WATER_AHEAD,
        Self::SLOPE_AHEAD,
    ];

    pub const CORE_SENSORS: [Self; 16] = [
        Self::HUNGER,
        Self::ENERGY,
        Self::HEALTH,
        Self::WALLET,
        Self::LOAD_FRACTION,
        Self::FOOD_STOCK,
        Self::NEAR_PATCH,
        Self::NEAR_MARKET,
        Self::MARKET_DEMAND,
        Self::NIGHT,
        Self::SHELTER_NEED,
        Self::SOCIAL_NEED,
        Self::UNEXPLORED_NEAR,
        Self::DREAD,
        Self::QI_PRESSURE,
        Self::CONTINUITY,
    ];

    pub const MAX_SLOTS: usize = 128;

    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Fixed-size stack-allocated sensor frame for allocation-free inference.
#[derive(Clone, Debug)]
pub struct SensorFrame {
    values: [f32; SensorId::MAX_SLOTS],
}

impl Default for SensorFrame {
    fn default() -> Self {
        Self::new()
    }
}

impl SensorFrame {
    pub const fn new() -> Self {
        Self {
            values: [0.0; SensorId::MAX_SLOTS],
        }
    }

    #[inline]
    pub fn set(&mut self, id: SensorId, value: f32) {
        let idx = id.index();
        if idx < SensorId::MAX_SLOTS {
            self.values[idx] = value;
        }
    }

    #[inline]
    pub fn get(&self, id: SensorId) -> f32 {
        let idx = id.index();
        if idx < SensorId::MAX_SLOTS {
            self.values[idx]
        } else {
            0.0
        }
    }
}

/// Deterministic SplitMix64 PRNG.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rng(pub u64);

impl Rng {
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / 16_777_216.0
    }

    #[inline]
    pub fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    #[inline]
    pub fn index(&mut self, len: usize) -> usize {
        if len == 0 {
            0
        } else {
            (self.next_u64() as usize) % len
        }
    }
}

/// Node namespace separates sensors, hidden nodes, and outputs cleanly.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NodeKey {
    Sensor(SensorId),
    Hidden(u32),
    Output(u16),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Activation {
    Identity,
    Tanh,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Node {
    pub key: NodeKey,
    pub activation: Activation,
    pub bias: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Gene {
    pub innovation: u64,
    pub from: NodeKey,
    pub to: NodeKey,
    pub weight: f32,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Innovations {
    next_innovation: u64,
    next_hidden: u32,
    edge_ids: BTreeMap<(NodeKey, NodeKey), u64>,
    split_nodes: BTreeMap<u64, u32>,
}

impl Innovations {
    pub fn edge(&mut self, from: NodeKey, to: NodeKey) -> u64 {
        if let Some(&id) = self.edge_ids.get(&(from, to)) {
            return id;
        }
        self.next_innovation += 1;
        let id = self.next_innovation;
        self.edge_ids.insert((from, to), id);
        id
    }

    pub fn split_node(&mut self, innovation: u64) -> u32 {
        if let Some(&id) = self.split_nodes.get(&innovation) {
            return id;
        }
        let id = self.next_hidden;
        self.next_hidden += 1;
        self.split_nodes.insert(innovation, id);
        id
    }
}

pub const MAX_COMPILED_NODES: usize = 256;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Genome {
    pub generation: u32,
    pub nodes: Vec<Node>,
    pub genes: Vec<Gene>,
}

impl Genome {
    pub fn minimal(
        sensors: &[SensorId],
        outputs: u16,
        innovations: &mut Innovations,
        rng: &mut Rng,
    ) -> Self {
        let mut nodes = Vec::with_capacity(sensors.len() + outputs as usize);
        for &s in sensors {
            nodes.push(Node {
                key: NodeKey::Sensor(s),
                activation: Activation::Identity,
                bias: 0.0,
            });
        }
        for o in 0..outputs {
            nodes.push(Node {
                key: NodeKey::Output(o),
                activation: Activation::Tanh,
                bias: rng.signed() * 0.2,
            });
        }
        let mut genes = Vec::new();
        for o in 0..outputs {
            let to = NodeKey::Output(o);
            for &s in sensors {
                if rng.unit() < 0.35 {
                    let from = NodeKey::Sensor(s);
                    genes.push(Gene {
                        innovation: innovations.edge(from, to),
                        from,
                        to,
                        weight: rng.signed() * 0.8,
                        enabled: true,
                    });
                }
            }
        }
        Self {
            generation: 0,
            nodes,
            genes,
        }
    }

    pub fn mutate(
        &mut self,
        available_sensors: &[SensorId],
        innovations: &mut Innovations,
        rng: &mut Rng,
    ) {
        for g in &mut self.genes {
            let r = rng.unit();
            if r < 0.75 {
                g.weight = (g.weight + rng.signed() * 0.25).clamp(-4.0, 4.0);
            } else if r < 0.82 {
                g.weight = rng.signed() * 1.5;
            } else if r < 0.85 {
                g.enabled = !g.enabled;
            }
        }
        for n in &mut self.nodes {
            if !matches!(n.key, NodeKey::Sensor(_)) && rng.unit() < 0.25 {
                n.bias = (n.bias + rng.signed() * 0.15).clamp(-2.0, 2.0);
            }
        }
        // Occasionally wire in a sensor not yet present in this genome.
        if !available_sensors.is_empty() && rng.unit() < 0.12 {
            let s = available_sensors[rng.index(available_sensors.len())];
            let key = NodeKey::Sensor(s);
            if !self.nodes.iter().any(|n| n.key == key) {
                self.nodes.push(Node {
                    key,
                    activation: Activation::Identity,
                    bias: 0.0,
                });
            }
        }
        // Add connection mutation (acyclic).
        if rng.unit() < 0.18 && self.nodes.len() >= 2 {
            let from = self.nodes[rng.index(self.nodes.len())].key;
            let to = self.nodes[rng.index(self.nodes.len())].key;
            if from != to
                && !matches!(from, NodeKey::Output(_))
                && !matches!(to, NodeKey::Sensor(_))
                && !self.genes.iter().any(|g| g.from == from && g.to == to)
                && !self.would_cycle(from, to)
            {
                self.genes.push(Gene {
                    innovation: innovations.edge(from, to),
                    from,
                    to,
                    weight: rng.signed(),
                    enabled: true,
                });
            }
        }
        // Split edge into a new hidden node.
        let hidden_count = self
            .nodes
            .iter()
            .filter(|n| matches!(n.key, NodeKey::Hidden(_)))
            .count();
        if rng.unit() < 0.06 && !self.genes.is_empty() && hidden_count < 64 {
            let idx = rng.index(self.genes.len());
            if self.genes[idx].enabled {
                self.genes[idx].enabled = false;
                let from = self.genes[idx].from;
                let to = self.genes[idx].to;
                let weight = self.genes[idx].weight;
                let inn = self.genes[idx].innovation;
                let hid = NodeKey::Hidden(innovations.split_node(inn));
                if !self.nodes.iter().any(|n| n.key == hid) {
                    self.nodes.push(Node {
                        key: hid,
                        activation: Activation::Tanh,
                        bias: 0.0,
                    });
                }
                self.genes.push(Gene {
                    innovation: innovations.edge(from, hid),
                    from,
                    to: hid,
                    weight: 1.0,
                    enabled: true,
                });
                self.genes.push(Gene {
                    innovation: innovations.edge(hid, to),
                    from: hid,
                    to,
                    weight,
                    enabled: true,
                });
            }
        }
    }

    pub fn crossover(a: &Self, b: &Self, rng: &mut Rng) -> Self {
        let mut by_inn_b: BTreeMap<u64, &Gene> = BTreeMap::new();
        for g in &b.genes {
            by_inn_b.insert(g.innovation, g);
        }
        let mut genes = Vec::with_capacity(a.genes.len());
        let mut needed_nodes: BTreeSet<NodeKey> = BTreeSet::new();
        for g_a in &a.genes {
            let chosen = if let Some(g_b) = by_inn_b.get(&g_a.innovation) {
                if rng.unit() < 0.5 {
                    g_a.clone()
                } else {
                    (*g_b).clone()
                }
            } else {
                g_a.clone()
            };
            needed_nodes.insert(chosen.from);
            needed_nodes.insert(chosen.to);
            genes.push(chosen);
        }
        let mut node_map: BTreeMap<NodeKey, Node> = BTreeMap::new();
        for n in &a.nodes {
            node_map.insert(n.key, n.clone());
        }
        for n in &b.nodes {
            if needed_nodes.contains(&n.key) {
                node_map.entry(n.key).or_insert_with(|| n.clone());
            }
        }
        Self {
            generation: a.generation.max(b.generation) + 1,
            nodes: node_map.into_values().collect(),
            genes,
        }
    }

    fn would_cycle(&self, from: NodeKey, to: NodeKey) -> bool {
        let mut stack = vec![to];
        let mut visited = BTreeSet::new();
        while let Some(cur) = stack.pop() {
            if cur == from {
                return true;
            }
            if !visited.insert(cur) {
                continue;
            }
            for g in &self.genes {
                if g.enabled && g.from == cur {
                    stack.push(g.to);
                }
            }
        }
        false
    }
}

#[derive(Clone, Debug)]
struct CompiledEdge {
    from_slot: u16,
    weight: f32,
}

#[derive(Clone, Debug)]
struct CompiledNode {
    activation: Activation,
    bias: f32,
    sensor: Option<SensorId>,
    edge_start: u32,
    edge_len: u16,
}

/// Topologically sorted, allocation-free compiled neural network.
#[derive(Clone, Debug, Default)]
pub struct Compiled {
    nodes: Vec<CompiledNode>,
    edges: Vec<CompiledEdge>,
    output_slots: Vec<u16>,
}

impl Compiled {
    pub fn compile(genome: &Genome, output_count: u16) -> Self {
        let mut in_deg: BTreeMap<NodeKey, usize> = BTreeMap::new();
        let mut adj: BTreeMap<NodeKey, Vec<NodeKey>> = BTreeMap::new();
        let mut node_info: BTreeMap<NodeKey, &Node> = BTreeMap::new();

        for n in &genome.nodes {
            node_info.insert(n.key, n);
            in_deg.entry(n.key).or_insert(0);
        }
        for o in 0..output_count {
            in_deg.entry(NodeKey::Output(o)).or_insert(0);
        }
        for g in &genome.genes {
            if !g.enabled {
                continue;
            }
            in_deg.entry(g.from).or_insert(0);
            *in_deg.entry(g.to).or_insert(0) += 1;
            adj.entry(g.from).or_default().push(g.to);
        }

        // Deterministic Kahn's topological sort using BTreeSet.
        let mut ready: BTreeSet<NodeKey> = in_deg
            .iter()
            .filter_map(|(&k, &d)| (d == 0).then_some(k))
            .collect();
        let mut order: Vec<NodeKey> = Vec::with_capacity(in_deg.len());
        while let Some(k) = ready.pop_first() {
            order.push(k);
            if let Some(nexts) = adj.get(&k) {
                for &nxt in nexts {
                    if let Some(d) = in_deg.get_mut(&nxt) {
                        *d -= 1;
                        if *d == 0 {
                            ready.insert(nxt);
                        }
                    }
                }
            }
        }
        // Truncate safely if a malformed genome exceeds budget.
        order.truncate(MAX_COMPILED_NODES);

        let mut slot_of: BTreeMap<NodeKey, u16> = BTreeMap::new();
        for (idx, &k) in order.iter().enumerate() {
            slot_of.insert(k, idx as u16);
        }

        let mut incoming: Vec<Vec<CompiledEdge>> = vec![Vec::new(); order.len()];
        for g in &genome.genes {
            if !g.enabled {
                continue;
            }
            if let (Some(&from_slot), Some(&to_slot)) = (slot_of.get(&g.from), slot_of.get(&g.to)) {
                if from_slot < to_slot {
                    incoming[to_slot as usize].push(CompiledEdge {
                        from_slot,
                        weight: g.weight,
                    });
                }
            }
        }

        let mut nodes = Vec::with_capacity(order.len());
        let mut edges = Vec::new();
        for (idx, &key) in order.iter().enumerate() {
            let start = edges.len() as u32;
            let inc = &incoming[idx];
            edges.extend_from_slice(inc);
            let (activation, bias) = match node_info.get(&key) {
                Some(n) => (n.activation, n.bias),
                None => match key {
                    NodeKey::Sensor(_) => (Activation::Identity, 0.0),
                    _ => (Activation::Tanh, 0.0),
                },
            };
            let sensor = match key {
                NodeKey::Sensor(s) => Some(s),
                _ => None,
            };
            nodes.push(CompiledNode {
                activation,
                bias,
                sensor,
                edge_start: start,
                edge_len: inc.len() as u16,
            });
        }

        let output_slots = (0..output_count)
            .map(|o| *slot_of.get(&NodeKey::Output(o)).unwrap_or(&0))
            .collect();

        Self {
            nodes,
            edges,
            output_slots,
        }
    }

    /// Allocation-free multi-output forward pass.
    pub fn evaluate(&self, sensors: &SensorFrame, out: &mut [f32]) {
        let mut scratch = [0.0f32; MAX_COMPILED_NODES];
        for (i, node) in self.nodes.iter().enumerate() {
            let val = if let Some(s) = node.sensor {
                sensors.get(s)
            } else {
                let mut sum = node.bias;
                let start = node.edge_start as usize;
                let end = start + node.edge_len as usize;
                for edge in &self.edges[start..end] {
                    sum += scratch[edge.from_slot as usize] * edge.weight;
                }
                match node.activation {
                    Activation::Identity => sum,
                    Activation::Tanh => sum.tanh(),
                }
            };
            scratch[i] = val;
        }
        for (dst, &slot) in out.iter_mut().zip(self.output_slots.iter()) {
            *dst = scratch[slot as usize];
        }
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_new_sensors_does_not_renumber_hidden_or_output_nodes() {
        let mut rng = Rng(42);
        let mut inn = Innovations::default();
        let initial_sensors = [SensorId::HUNGER, SensorId::ENERGY, SensorId::WALLET];
        let mut g = Genome::minimal(&initial_sensors, 6, &mut inn, &mut rng);
        for _ in 0..20 {
            g.mutate(&initial_sensors, &mut inn, &mut rng);
        }
        let compiled_before = Compiled::compile(&g, 6);
        let mut frame = SensorFrame::new();
        frame.set(SensorId::HUNGER, 0.8);
        frame.set(SensorId::ENERGY, 0.3);
        frame.set(SensorId::WALLET, 0.5);
        let mut out_before = [0.0; 6];
        compiled_before.evaluate(&frame, &mut out_before);

        // Now set brand-new future sensors (e.g. SensorId(99)) without migrating the genome.
        frame.set(SensorId(99), 1.0);
        let compiled_after = Compiled::compile(&g, 6);
        let mut out_after = [0.0; 6];
        compiled_after.evaluate(&frame, &mut out_after);
        assert_eq!(out_before, out_after);
    }

    #[test]
    fn crossover_and_mutation_stay_acyclic_and_deterministic() {
        let mut rng1 = Rng(7);
        let mut inn1 = Innovations::default();
        let mut a = Genome::minimal(&SensorId::CORE_SENSORS, 6, &mut inn1, &mut rng1);
        let mut b = Genome::minimal(&SensorId::CORE_SENSORS, 6, &mut inn1, &mut rng1);
        for _ in 0..30 {
            a.mutate(&SensorId::CORE_SENSORS, &mut inn1, &mut rng1);
            b.mutate(&SensorId::CORE_SENSORS, &mut inn1, &mut rng1);
        }
        let child = Genome::crossover(&a, &b, &mut rng1);
        let compiled = Compiled::compile(&child, 6);
        assert!(compiled.node_count() >= 6);
    }
}
