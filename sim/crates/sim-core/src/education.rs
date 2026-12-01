//! Owned Education & Aspiration subsystem (M3, issue #48).
//!
//! Stored in an optional `XXV2` chunk (`education.v1`) so worlds saved before M3
//! load cleanly with `Education::default()`.
use serde::{Deserialize, Serialize};
use sim_catalog::ActionId;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Aspiration {
    #[default]
    None,
    Service,
    Teacher,
    Hunter,
    Scholar,
}

impl Aspiration {
    /// Action that directly satisfies this aspiration when offered & chosen.
    pub fn aligned_action(self) -> Option<ActionId> {
        match self {
            Aspiration::None => None,
            Aspiration::Service => Some(ActionId::SOCIALIZE),
            Aspiration::Teacher => Some(ActionId::TEACH),
            Aspiration::Hunter => Some(ActionId::HUNT),
            Aspiration::Scholar => Some(ActionId::STUDY),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct School {
    pub id: u32,
    pub market: u32,
    pub x: f32,
    pub y: f32,
    pub sessions_taught: u32,
    pub students_trained: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AspirationProgress {
    pub aspiration: Aspiration,
    pub literacy: f32,
    pub teaching_skill: f32,
    pub opportunity_decisions: u32,
    pub aligned_choices: u32,
    pub lessons_taught: u32,
    pub goal_completed: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Education {
    pub schools: Vec<School>,
    pub agents: Vec<AspirationProgress>,
}

impl Education {
    pub fn ensure_len(&mut self, count: usize) {
        if self.agents.len() < count {
            self.agents.resize_with(count, AspirationProgress::default);
        }
    }

    pub fn is_teacher_eligible(&self, agent: usize) -> bool {
        self.agents
            .get(agent)
            .map(|p| p.literacy >= 0.5)
            .unwrap_or(false)
    }

    /// Return the nearest school to `(x, y)` (preferring `home_market` when present).
    pub fn school_for_market(&self, home_market: u32, x: f32, y: f32) -> Option<&School> {
        if let Some(s) = self.schools.iter().find(|s| s.market == home_market) {
            return Some(s);
        }
        self.schools.iter().min_by(|a, b| {
            let da = (a.x - x).hypot(a.y - y);
            let db = (b.x - x).hypot(b.y - y);
            da.total_cmp(&db).then_with(|| a.id.cmp(&b.id))
        })
    }

    pub fn add_school(&mut self, market: u32, x: f32, y: f32) -> u32 {
        let id = self.schools.len() as u32;
        self.schools.push(School {
            id,
            market,
            x,
            y,
            sessions_taught: 0,
            students_trained: 0,
        });
        id
    }

    /// Record a completed teaching lesson at `school_id` by `teacher`.
    pub fn record_lesson(&mut self, teacher: usize, school_id: u32) -> bool {
        self.ensure_len(teacher + 1);
        let Some(school) = self.schools.get_mut(school_id as usize) else {
            return false;
        };
        school.sessions_taught += 1;
        school.students_trained += 1;
        let p = &mut self.agents[teacher];
        p.lessons_taught += 1;
        p.teaching_skill = (p.teaching_skill + 0.15).min(1.0);
        if p.aspiration == Aspiration::Teacher && p.lessons_taught >= 1 {
            p.goal_completed = true;
        }
        true
    }

    /// Record a study session, raising literacy so an agent can become teacher-eligible.
    pub fn record_study(&mut self, student: usize) {
        self.ensure_len(student + 1);
        let p = &mut self.agents[student];
        p.literacy = (p.literacy + 0.2).min(1.0);
        if p.aspiration == Aspiration::Scholar && p.literacy >= 0.8 {
            p.goal_completed = true;
        }
    }

    /// Deterministic synthetic fixture setup for issue #48:
    /// Ensures a school exists at `market` and marks `pilot` as a literate Teacher-seeker.
    pub fn prepare_school_demo(
        &mut self,
        market: u32,
        market_x: f32,
        market_y: f32,
        pilot: usize,
        agent_count: usize,
    ) -> u32 {
        self.ensure_len(agent_count.max(pilot + 1));
        let school_id = if let Some(existing) = self.schools.iter().find(|s| s.market == market) {
            existing.id
        } else {
            self.add_school(market, market_x + 28.0, market_y + 16.0)
        };
        let p = &mut self.agents[pilot];
        p.aspiration = Aspiration::Teacher;
        p.literacy = p.literacy.max(0.8);
        p.teaching_skill = p.teaching_skill.max(0.4);
        school_id
    }
}
