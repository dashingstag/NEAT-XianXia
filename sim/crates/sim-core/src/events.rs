//! Small typed event queue decoupling cross-subsystem reactions between tick phases.
use serde::{Deserialize, Serialize};
use sim_catalog::GoodId;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum SimEvent {
    AgentDied {
        agent: u32,
        tick: u64,
    },
    SaleSettled {
        buyer: u32,
        market: u32,
        good: GoodId,
        quantity: u64,
        total_coins: u64,
    },
    SettlementFounded {
        market: u32,
        founder: u32,
        x: f32,
        y: f32,
    },
    ChunkExplored {
        agent: u32,
        chunk: u32,
    },
    AnimalKilled {
        hunter: u32,
        animal: u32,
        meat_portions: u64,
    },
    LessonTaught {
        teacher: u32,
        school: u32,
        tick: u64,
    },
}

#[derive(Clone, Debug, Default)]
pub struct EventQueue {
    events: Vec<SimEvent>,
}

impl EventQueue {
    pub fn push(&mut self, event: SimEvent) {
        self.events.push(event);
    }

    pub fn drain(&mut self) -> std::vec::Drain<'_, SimEvent> {
        self.events.drain(..)
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}
