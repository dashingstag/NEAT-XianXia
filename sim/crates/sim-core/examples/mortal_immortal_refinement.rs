//! Synthetic mortal/immortal aspiration experiment harness (Issue #48).
//!
//! Usage:
//!   cargo run --release --locked --manifest-path sim/Cargo.toml -p sim-core \
//!     --example mortal_immortal_refinement -- --archetype immortal --iteration all
//!
//! Seeds a synthetic town with a school and a teacher-eligible Teacher-seeker pilot
//! via `Education::prepare_school_demo` and emits one JSONL line per seed (17, 42, 77)
//! with `aspiration_opportunity_decisions`, `aspiration_aligned_choices`,
//! `aspiration_goal_completed`, and `aspiration_completed_during_trial`.
use sim_core::{map::MapSize, World};

fn main() -> Result<(), String> {
    let mut archetype = "immortal".to_string();
    let mut iteration = "all".to_string();
    let mut steps: usize = 240;
    let mut seeds: Vec<u64> = vec![17, 42, 77];

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--archetype" => {
                if let Some(v) = args.next() {
                    archetype = v;
                }
            }
            "--iteration" => {
                if let Some(v) = args.next() {
                    iteration = v;
                }
            }
            "--steps" => {
                if let Some(v) = args.next() {
                    steps = v.parse().map_err(|e| format!("invalid --steps: {e}"))?;
                }
            }
            "--seeds" => {
                if let Some(v) = args.next() {
                    seeds = v
                        .split(',')
                        .map(|s| s.trim().parse::<u64>())
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|e| format!("invalid --seeds: {e}"))?;
                }
            }
            _ => {}
        }
    }

    for seed in seeds {
        let mut world = World::new(48, seed, MapSize::Classic)?;
        let pilot = 0usize;
        let market = world.agents.home[pilot];
        let (mx, my) = (
            world.economy.markets[market as usize].x,
            world.economy.markets[market as usize].y,
        );
        let school_id =
            world
                .education
                .prepare_school_demo(market, mx, my, pilot, world.agents.len());
        // Place pilot near the school with calm physiological state so Teach is feasible.
        let (sx, sy) = (
            world.education.schools[school_id as usize].x,
            world.education.schools[school_id as usize].y,
        );
        world.agents.x[pilot] = sx - 8.0;
        world.agents.y[pilot] = sy - 8.0;
        world.agents.hunger[pilot] = 10.0;
        world.agents.energy[pilot] = 95.0;

        let before_completed = world.education.agents[pilot].goal_completed;
        for _ in 0..steps {
            world.step(false);
        }
        world.check_invariants()?;

        let progress = &world.education.agents[pilot];
        let completed_during_trial = !before_completed && progress.goal_completed;
        println!(
            "{{\"archetype\":\"{archetype}\",\"iteration\":\"{iteration}\",\"seed\":{seed},\"school_id\":{school_id},\"aspiration\":\"Teacher\",\"aspiration_opportunity_decisions\":{},\"aspiration_aligned_choices\":{},\"aspiration_goal_completed\":{},\"aspiration_completed_during_trial\":{},\"lessons_taught\":{}}}",
            progress.opportunity_decisions,
            progress.aligned_choices,
            progress.goal_completed,
            completed_during_trial,
            progress.lessons_taught,
        );
    }

    Ok(())
}
