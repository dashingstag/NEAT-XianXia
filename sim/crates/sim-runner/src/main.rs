//! NEAT Xianxia v2 runner: 3-lane TCP server (`serve`) + `verify`, `bench`, `soak` CLI.
use serde_json::{json, Value};
use sim_core::{map::MapSize, World, DT};
use sim_save::{load_world, save_world};
use sim_wire::{
    encode_catalog_reply, encode_control, encode_entity_frame, encode_map_layers_reply,
    parse_map_size_opt, ClientCommand, Viewport, MAX_FRAME_BYTES,
};
use std::{
    env, fs,
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone)]
struct Options {
    mode: String,
    agents: usize,
    steps: u32,
    seed: u64,
    seeds: u32,
    threads: usize,
    port: u16,
    out: Option<PathBuf>,
    checkpoint: PathBuf,
    load: bool,
    serial: bool,
    map: MapSize,
}

fn parse_options() -> Result<Options, String> {
    let mut args = env::args().skip(1);
    let mut o = Options {
        mode: args.next().unwrap_or_else(|| "serve".into()),
        agents: 512,
        steps: 300,
        seed: 42,
        seeds: 3,
        threads: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(8),
        port: 0,
        out: None,
        checkpoint: PathBuf::from("runs/viewer.snapshot"),
        load: false,
        serial: false,
        map: MapSize::Classic,
    };
    while let Some(k) = args.next() {
        match k.as_str() {
            "--load" => {
                o.load = true;
                continue;
            }
            "--serial" => {
                o.serial = true;
                continue;
            }
            _ => {}
        }
        let v = args
            .next()
            .ok_or_else(|| format!("Missing value for {k}"))?;
        match k.as_str() {
            "--agents" => o.agents = v.parse().map_err(|_| "Invalid --agents")?,
            "--steps" => o.steps = v.parse().map_err(|_| "Invalid --steps")?,
            "--seed" => o.seed = v.parse().map_err(|_| "Invalid --seed")?,
            "--seeds" => o.seeds = v.parse().map_err(|_| "Invalid --seeds")?,
            "--threads" => o.threads = v.parse().map_err(|_| "Invalid --threads")?,
            "--port" => o.port = v.parse().map_err(|_| "Invalid --port")?,
            "--out" => o.out = Some(v.into()),
            "--checkpoint" => o.checkpoint = v.into(),
            "--map" => o.map = MapSize::from_str_opt(&v)?,
            _ => return Err(format!("Unknown option {k}")),
        }
    }
    if !["serve", "verify", "bench", "soak"].contains(&o.mode.as_str()) {
        return Err("Usage: sim-runner serve|verify|bench|soak [options]".into());
    }
    if o.threads == 0 || o.threads > 256 {
        return Err("Invalid --threads".into());
    }
    Ok(o)
}

fn main() {
    if let Err(err) = run() {
        eprintln!("ERROR: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let o = parse_options()?;
    rayon::ThreadPoolBuilder::new()
        .num_threads(o.threads)
        .build_global()
        .map_err(|e| e.to_string())?;

    if o.mode == "soak" {
        return run_soak(&o);
    }

    let mut world = if o.load && o.checkpoint.is_file() {
        load_world(&o.checkpoint)?
    } else {
        World::new(o.agents, o.seed, o.map)?
    };

    match o.mode.as_str() {
        "serve" => run_server(world, &o),
        "verify" => {
            for _ in 0..o.steps {
                world.step(!o.serial);
            }
            world.check_invariants()?;
            if o.checkpoint != PathBuf::from("runs/viewer.snapshot") {
                save_world(&world, &o.checkpoint)?;
            }
            let report = json!({
                "ok": true,
                "tick": world.tick,
                "seed": world.seed,
                "alive_agents": world.agents.alive_count(),
                "total_trades": world.economy.total_trades,
                "total_gathers": world.economy.total_gathers,
                "digest": format!("{:016x}", world.state_digest()),
            });
            write_or_print(&o.out, &report)?;
            Ok(())
        }
        "bench" => {
            let mut times_ms = Vec::with_capacity(o.steps as usize);
            for _ in 0..o.steps {
                let t0 = Instant::now();
                world.step(!o.serial);
                times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            world.check_invariants()?;
            times_ms.sort_by(|a, b| a.total_cmp(b));
            let pct = |p: f64| -> f64 {
                if times_ms.is_empty() {
                    return 0.0;
                }
                let idx = ((times_ms.len() - 1) as f64 * p).round() as usize;
                times_ms[idx]
            };
            let report = json!({
                "ok": true,
                "agents": world.agents.len(),
                "steps": o.steps,
                "p50_ms": pct(0.50),
                "p95_ms": pct(0.95),
                "p99_ms": pct(0.99),
                "digest": format!("{:016x}", world.state_digest()),
            });
            write_or_print(&o.out, &report)?;
            Ok(())
        }
        _ => unreachable!(),
    }
}

fn run_soak(o: &Options) -> Result<(), String> {
    let mut rows = Vec::new();
    for s in 0..o.seeds {
        let seed = o.seed + s as u64;
        let mut w = World::new(o.agents, seed, o.map)?;
        for _ in 0..o.steps {
            w.step(!o.serial);
        }
        w.check_invariants()?;
        rows.push(json!({
            "seed": seed,
            "tick": w.tick,
            "alive_agents": w.agents.alive_count(),
            "trades": w.economy.total_trades,
            "gathers": w.economy.total_gathers,
            "explored_chunks": w.explored.visited_chunks.len(),
            "ports": w.urban.buildings.iter().filter(|b| b.kind == sim_core::urban::BuildingKind::Port).count(),
            "ferry_trips": w.urban.ships.iter().map(|sh| sh.trips_completed).sum::<u32>(),
            "ferry_passengers_now": w.ferries.runtime.values().map(|rt| rt.passengers.len()).sum::<usize>(),
            "digest": format!("{:016x}", w.state_digest()),
        }));
    }
    let report = json!({ "ok": true, "seeds": rows });
    write_or_print(&o.out, &report)
}

fn write_or_print(out: &Option<PathBuf>, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    if let Some(path) = out {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        fs::write(path, &text).map_err(|e| e.to_string())?;
    } else {
        println!("{text}");
    }
    Ok(())
}

struct Client {
    stream: TcpStream,
    read_buf: Vec<u8>,
    viewport: Viewport,
    frame_dirty: bool,
}

impl Client {
    fn new(stream: TcpStream, viewport: Viewport) -> Result<Self, String> {
        stream.set_nonblocking(true).map_err(|e| e.to_string())?;
        let _ = stream.set_nodelay(true);
        Ok(Self {
            stream,
            read_buf: Vec::new(),
            viewport,
            frame_dirty: true,
        })
    }

    fn read_commands(&mut self) -> Result<Vec<Value>, String> {
        let mut tmp = [0u8; 8192];
        loop {
            match self.stream.read(&mut tmp) {
                Ok(0) => return Err("viewer disconnected".into()),
                Ok(n) => self.read_buf.extend_from_slice(&tmp[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(format!("read error: {e}")),
            }
        }
        let mut out = Vec::new();
        while self.read_buf.len() >= 4 {
            let len = u32::from_le_bytes([
                self.read_buf[0],
                self.read_buf[1],
                self.read_buf[2],
                self.read_buf[3],
            ]) as usize;
            if len > MAX_FRAME_BYTES {
                return Err("command frame exceeds limit".into());
            }
            if self.read_buf.len() < 4 + len {
                break;
            }
            let payload = self.read_buf[4..4 + len].to_vec();
            self.read_buf.drain(..4 + len);
            let val: Value =
                serde_json::from_slice(&payload).map_err(|e| format!("bad command json: {e}"))?;
            out.push(val);
        }
        Ok(out)
    }

    fn send_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let mut written = 0;
        let deadline = Instant::now() + Duration::from_secs(5);
        while written < bytes.len() {
            match self.stream.write(&bytes[written..]) {
                Ok(0) => return Err("viewer closed connection".into()),
                Ok(n) => written += n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    if Instant::now() > deadline {
                        return Err("viewer write timeout".into());
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(e) => return Err(format!("write error: {e}")),
            }
        }
        Ok(())
    }
}

fn run_server(mut world: World, o: &Options) -> Result<(), String> {
    let listener = TcpListener::bind(("127.0.0.1", o.port)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();

    if let Some(path) = env::var_os("XIANXIA_READY_FILE") {
        let path = PathBuf::from(path);
        let tmp = path.with_extension("tmp");
        let ready = json!({ "pid": std::process::id(), "port": port });
        fs::write(&tmp, ready.to_string()).map_err(|e| e.to_string())?;
        fs::rename(tmp, path).map_err(|e| e.to_string())?;
    }

    println!(
        "NEAT Xianxia v2 ready on 127.0.0.1:{port}; {} agents; {} workers. Starts paused.",
        world.agents.len(),
        o.threads
    );

    let mut client: Option<Client> = None;
    let mut paused = true;
    let mut speed = 1.0f32;
    let mut last_step = Instant::now();
    let mut last_frame = Instant::now();
    let mut acc = 0.0f32;

    loop {
        if client.is_none() {
            if let Ok((stream, _)) = listener.accept() {
                if let Ok(mut c) = Client::new(stream, Viewport::full_map(&world)) {
                    // Lane 1 handshake: send Catalog + initial XNV2 entity frame immediately.
                    // Drop the peer if it disconnects mid-handshake instead of exiting the server.
                    let cat_bytes = encode_catalog_reply(&world)?;
                    let frame = encode_entity_frame(&world, c.viewport, paused)?;
                    if c.send_bytes(&cat_bytes).is_ok() && c.send_bytes(&frame).is_ok() {
                        c.frame_dirty = false;
                        client = Some(c);
                        last_frame = Instant::now();
                    }
                }
            }
        }

        if let Some(c) = client.as_mut() {
            match c.read_commands() {
                Ok(cmds) => {
                    for val in cmds {
                        let reply = handle_command(val, &mut world, c, o, &mut paused, &mut speed);
                        match reply {
                            Ok(bytes) => {
                                if c.send_bytes(&bytes).is_err() {
                                    client = None;
                                    paused = true;
                                    break;
                                }
                            }
                            Err(msg) => {
                                let err_bytes = encode_control(&json!({
                                    "ok": false,
                                    "error": msg,
                                }))?;
                                if c.send_bytes(&err_bytes).is_err() {
                                    client = None;
                                    paused = true;
                                    break;
                                }
                            }
                        }
                    }
                }
                Err(_) => {
                    client = None;
                    paused = true;
                }
            }
        }

        let now = Instant::now();
        let dt_wall = now
            .saturating_duration_since(last_step)
            .as_secs_f32()
            .min(0.25);
        last_step = now;
        if !paused {
            acc += dt_wall * speed;
            let mut stepped = false;
            while acc >= DT {
                world.step(!o.serial);
                acc -= DT;
                stepped = true;
            }
            if stepped {
                if let Some(c) = client.as_mut() {
                    c.frame_dirty = true;
                }
            }
        }

        if let Some(c) = client.as_mut() {
            if c.frame_dirty
                && now.saturating_duration_since(last_frame) >= Duration::from_millis(80)
            {
                let frame = encode_entity_frame(&world, c.viewport, paused)?;
                if c.send_bytes(&frame).is_err() {
                    client = None;
                    paused = true;
                } else {
                    c.frame_dirty = false;
                    last_frame = now;
                }
            }
        }

        std::thread::sleep(Duration::from_millis(5));
    }
}

fn handle_command(
    val: Value,
    world: &mut World,
    client: &mut Client,
    o: &Options,
    paused: &mut bool,
    speed: &mut f32,
) -> Result<Vec<u8>, String> {
    let cmd: ClientCommand = serde_json::from_value(val).map_err(|e| format!("command: {e}"))?;
    match cmd {
        ClientCommand::GetCatalog => encode_catalog_reply(world),
        ClientCommand::MapLayers { terrain } => encode_map_layers_reply(world, terrain),
        ClientCommand::SetViewport {
            min_x,
            min_y,
            max_x,
            max_y,
            limit,
        } => {
            client.viewport = Viewport {
                min_x,
                min_y,
                max_x,
                max_y,
                limit,
            };
            world
                .scheduler
                .set_observed_rect(&world.map, min_x, min_y, max_x, max_y);
            client.frame_dirty = true;
            encode_control(&json!({ "ok": true, "kind": "viewport_updated" }))
        }
        ClientCommand::Pause { value } => {
            *paused = value;
            client.frame_dirty = true;
            encode_control(&json!({ "ok": true, "kind": "pause", "paused": *paused }))
        }
        ClientCommand::Step { ticks } => {
            let n = ticks.min(50_000);
            for _ in 0..n {
                world.step(!o.serial);
            }
            client.frame_dirty = true;
            encode_control(&json!({
                "ok": true,
                "kind": "step",
                "tick": world.tick,
                "digest": format!("{:016x}", world.state_digest()),
            }))
        }
        ClientCommand::Speed { value } => {
            *speed = value.clamp(0.25, 32.0);
            encode_control(&json!({ "ok": true, "kind": "speed", "speed": *speed }))
        }
        ClientCommand::Save => {
            save_world(world, &o.checkpoint)?;
            encode_control(&json!({
                "ok": true,
                "kind": "save",
                "tick": world.tick,
                "checkpoint": o.checkpoint.to_string_lossy(),
            }))
        }
        ClientCommand::Load => {
            *world = load_world(&o.checkpoint)?;
            client.viewport = Viewport::full_map(world);
            client.frame_dirty = true;
            encode_control(&json!({
                "ok": true,
                "kind": "load",
                "tick": world.tick,
                "seed": world.seed,
            }))
        }
        ClientCommand::Reset { agents, seed, map } => {
            let size = parse_map_size_opt(map.as_deref(), world.map.spec.size)?;
            *world = World::new(agents.clamp(1, 200_000), seed, size)?;
            *paused = true;
            client.viewport = Viewport::full_map(world);
            client.frame_dirty = true;
            encode_control(&json!({
                "ok": true,
                "kind": "reset",
                "tick": world.tick,
                "seed": world.seed,
                "agents": world.agents.len(),
            }))
        }
        ClientCommand::InspectAgent { id } => {
            let info = world
                .inspect_agent(id)
                .ok_or_else(|| format!("agent {id} out of range"))?;
            encode_control(&json!({
                "ok": true,
                "kind": "inspect_agent",
                "agent": info,
            }))
        }
        ClientCommand::WatchAgent { id } => {
            world.watched_agent = id;
            encode_control(&json!({
                "ok": true,
                "kind": "watch_agent",
                "id": id,
            }))
        }
        ClientCommand::DirectAgent { id, path } => {
            let pts: Vec<(f32, f32)> = path.into_iter().map(|p| (p[0], p[1])).collect();
            let accepted = world.direct_agent(id, pts)?;
            client.frame_dirty = true;
            encode_control(&json!({
                "ok": true,
                "kind": "direct_agent",
                "id": id,
                "accepted_waypoints": accepted,
            }))
        }
        ClientCommand::GetLedger => {
            let goods = world.audit_goods();
            let coin_error = world.audit_coins();
            encode_control(&json!({
                "ok": true,
                "kind": "ledger",
                "coin_error": coin_error,
                "goods": goods,
            }))
        }
        ClientCommand::GetWealth { limit } => {
            let rows: Vec<Value> = world
                .wealth_leaderboard(limit.clamp(1, 200))
                .into_iter()
                .map(|(id, coins, home)| json!({ "id": id, "coins": coins, "home": home }))
                .collect();
            encode_control(&json!({
                "ok": true,
                "kind": "wealth",
                "rows": rows,
            }))
        }
        ClientCommand::GetGuild => encode_control(&json!({
            "ok": true,
            "kind": "guild",
            "halls": world.guild.halls,
        })),
        ClientCommand::GetUrban => encode_control(&json!({
            "ok": true,
            "kind": "urban",
            "buildings": world.urban.buildings.len(),
            "banks": world.urban.banks.len(),
            "councils": world.urban.councils,
            "ports": world.urban.ships.len(),
            "road_cells": world.urban.road_cells.len(),
        })),
        ClientCommand::GetCountries => encode_control(&json!({
            "ok": true,
            "kind": "countries",
            "countries": world.countries.list,
            "membership": world.countries.membership,
            "treaties": world.countries.treaties,
            "militias": world.countries.militias,
        })),
        ClientCommand::GetDaoTable => {
            let dev_mode =
                std::env::args().any(|a| a == "--dev") || std::env::var("XIANXIA_DEV").is_ok();
            if dev_mode {
                encode_control(&json!({
                    "ok": true,
                    "kind": "dao_table",
                    "dev": true,
                    "veins": world.qi.veins,
                    "techniques": world.qi.dao_table,
                }))
            } else {
                let discovered: Vec<_> = world
                    .qi
                    .dao_table
                    .iter()
                    .filter(|t| t.discovered_by.is_some())
                    .collect();
                encode_control(&json!({
                    "ok": true,
                    "kind": "dao_table",
                    "dev": false,
                    "discovered_count": discovered.len(),
                    "techniques": discovered,
                }))
            }
        }
    }
}
