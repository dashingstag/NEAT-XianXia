//! M6 scale profiling benchmark for x25 (`Province`) and x100 (`Empire`) worlds.
//!
//! Usage:
//!   cargo run --release --manifest-path sim/Cargo.toml -p sim-core --example profile_scale -- --agents 100000 --map empire --ticks 40
use sim_core::{map::MapSize, World};
use std::time::Instant;

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut agents = 100_000usize;
    let mut map_name = "x100".to_string();
    let mut ticks = 30usize;
    let mut seed = 42u64;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--agents" if i + 1 < args.len() => {
                agents = args[i + 1].parse().unwrap_or(agents);
                i += 2;
            }
            "--map" if i + 1 < args.len() => {
                map_name = args[i + 1].clone();
                i += 2;
            }
            "--ticks" if i + 1 < args.len() => {
                ticks = args[i + 1].parse().unwrap_or(ticks);
                i += 2;
            }
            "--seed" if i + 1 < args.len() => {
                seed = args[i + 1].parse().unwrap_or(seed);
                i += 2;
            }
            _ => i += 1,
        }
    }

    let size = MapSize::from_str_opt(&map_name).unwrap_or(MapSize::X100);
    let t_init = Instant::now();
    let mut world = World::new(agents, seed, size).expect("world init");
    let init_ms = t_init.elapsed().as_secs_f64() * 1000.0;

    // Spread distant agents across the wilderness chunks to exercise tiered macro scheduling.
    let w = world.map.width();
    let h = world.map.height();
    for a in 0..world.agents.len() {
        if a % 5 != 0 {
            let fx = (((a as u64).wrapping_mul(2654435761) % 1000) as f32) / 1000.0;
            let fy = (((a as u64).wrapping_mul(1597334677) % 1000) as f32) / 1000.0;
            let (x, y) = world
                .map
                .clamp_pos(w * (0.05 + fx * 0.90), h * (0.05 + fy * 0.90));
            world.agents.x[a] = x;
            world.agents.y[a] = y;
        }
    }

    // Warmup 2 ticks.
    for _ in 0..2 {
        world.step(true);
    }

    let mut samples = Vec::with_capacity(ticks);
    for _ in 0..ticks {
        let t0 = Instant::now();
        world.step(true);
        samples.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    let coin_err = world.audit_coins();
    let bad_goods = world
        .audit_goods()
        .into_iter()
        .filter(|g| g.error != 0)
        .count();

    let mean_ms = samples.iter().sum::<f64>() / (samples.len().max(1) as f64);
    samples.sort_by(|a, b| a.total_cmp(b));
    let p50 = percentile(&samples, 0.50);
    let p95 = percentile(&samples, 0.95);
    let p99 = percentile(&samples, 0.99);

    println!(
        "{{\"agents\":{},\"map\":\"{}\",\"ticks\":{},\"init_ms\":{:.2},\"mean_ms\":{:.2},\"p50_ms\":{:.2},\"p95_ms\":{:.2},\"p99_ms\":{:.2},\"full_ticked\":{},\"macro_ticked\":{},\"skipped\":{},\"coin_error\":{},\"bad_goods\":{}}}",
        agents,
        map_name,
        ticks,
        init_ms,
        mean_ms,
        p50,
        p95,
        p99,
        world.scheduler.last_full_ticked,
        world.scheduler.last_macro_ticked,
        world.scheduler.last_skipped,
        coin_err,
        bad_goods,
    );
    assert_eq!(coin_err, 0, "coin conservation failed");
    assert_eq!(bad_goods, 0, "goods conservation failed");
}
