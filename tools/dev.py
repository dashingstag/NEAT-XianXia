"""Local entry point shared by contributors, skills and CI. Requires Python 3.11+."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import tomllib

ROOT = Path(__file__).resolve().parents[1]
CONFIG = tomllib.loads((ROOT / "project.toml").read_text())
SCENARIOS = tomllib.loads((ROOT / CONFIG["project"]["world"]).read_text())
CONTRACT = CONFIG["contracts"]
sys.path.insert(0, str(ROOT / "testing/protocol"))
FLAGS = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0


def record(path, data):
    path.write_text(json.dumps(data, indent=2), encoding="utf-8")


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def cargo(*args):
    subprocess.run(["cargo", *args, "--locked", "--manifest-path",
                    ROOT / CONFIG["project"]["sim"]], cwd=ROOT, check=True,
                    stdout=sys.stdout, stderr=sys.stderr)


def backend():
    name = "sim-runner.exe" if os.name == "nt" else "sim-runner"
    bundled = ROOT / "bin" / name
    if bundled.exists():
        return bundled
    cargo("build", "--release")
    return (Path(os.getenv("CARGO_TARGET_DIR", ROOT / "sim/target")) / "release" / name).resolve()


def godot():
    configured = os.getenv("GODOT_BIN") or shutil.which("godot")
    if configured:
        return configured
    if os.name == "nt":
        filename = f"Godot_v{CONFIG['toolchain']['godot']}-stable_win64.exe"
        downloads = Path.home() / "Downloads"
        for candidate in (downloads / filename, downloads / filename / filename):
            if candidate.is_file():
                return candidate
    return "godot"


@contextmanager
def server(binary, folder, checkpoint=None, scenario="protocol"):
    folder.mkdir(parents=True, exist_ok=True)
    ready = folder / "ready.json"
    save = checkpoint or folder / "world.snapshot"
    settings = SCENARIOS[scenario]
    command = [binary, "serve", "--port", "0", "--agents", str(settings["agents"]),
               "--seed", str(settings["seed"]), "--threads", "2", "--checkpoint", save]
    if settings.get("map"):
        command += ["--map", str(settings["map"])]
    if save.is_file():
        command.append("--load")
    with (folder / "backend.log").open("w") as log:
        proc = subprocess.Popen(command, cwd=folder, stdout=log, stderr=subprocess.STDOUT,
                                env={**os.environ, "XIANXIA_READY_FILE": str(ready)},
                                creationflags=FLAGS)
        try:
            deadline = time.monotonic() + 90
            while not ready.exists():
                if proc.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError(f"Backend startup failed. See {log.name}")
                time.sleep(0.05)
            info = json.loads(ready.read_text())
            if info["pid"] != proc.pid or proc.poll() is not None:
                raise RuntimeError("Unexpected backend readiness record")
            yield info["port"]
        finally:
            if proc.poll() is None:
                proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


def connect(port, retries=1):
    for attempt in range(retries):
        try:
            return socket.create_connection(("127.0.0.1", port), timeout=60)
        except ConnectionRefusedError:
            if attempt == retries - 1:
                raise
            time.sleep(1)


def protocol_suite(run):
    import check_protocol
    binary = backend()
    with server(binary, run / "fresh") as port, connect(port) as stream:
        check_protocol.check(stream)


def isolation(run):
    from check_protocol import recv_frame, send, snapshot
    binary = backend()
    with server(binary, run / "survivor") as first, connect(first) as survivor:
        recv_frame(survivor)  # catalog handshake
        recv_frame(survivor)  # initial frame
        send(survivor, {"command": "reset", "agents": 80, "seed": 11})
        send(survivor, {"command": "save"})
        before = digest(run / "survivor/world.snapshot")
        class DeliberateFailure(Exception):
            pass
        try:
            with server(binary, run / "interrupted") as second, connect(second) as peer:
                assert first != second
                recv_frame(peer)
                recv_frame(peer)
                send(peer, {"command": "reset", "agents": 96, "seed": 22})
                send(peer, {"command": "save"})
                assert snapshot(peer)["seed"] == 22
                raise DeliberateFailure()
        except DeliberateFailure:
            pass
        with socket.socket() as probe:
            probe.settimeout(2)
            assert probe.connect_ex(("127.0.0.1", second)) != 0
        send(survivor, {"command": "load"})
        assert snapshot(survivor)["seed"] == 11
        assert digest(run / "survivor/world.snapshot") == before
        send(survivor, {"command": "step", "ticks": 1})
        assert snapshot(survivor)["tick"] == 1
        record(run / "isolation.json", {"ports": [first, second], "surviving_save_sha256": before})


def replay(run):
    from check_protocol import recv_frame, send
    save = run / "world.snapshot"
    with server(backend(), run, save) as port, connect(port) as stream:
        recv_frame(stream)  # catalog handshake
        recv_frame(stream)  # initial frame
        send(stream, {"command": "step", "ticks": 25})
        send(stream, {"command": "save"})
        midpoint = run / "midpoint.snapshot"
        shutil.copyfile(save, midpoint)
        c_reply = send(stream, {"command": "step", "ticks": 50})
        send(stream, {"command": "save"})
        continuous = digest(save)
        shutil.copyfile(midpoint, save)
        send(stream, {"command": "load"})
        r_reply = send(stream, {"command": "step", "ticks": 50})
        send(stream, {"command": "save"})
        resumed = digest(save)
        record(run / "replay.json", {
            "continuous": continuous,
            "resumed": resumed,
            "continuous_digest": c_reply["digest"],
            "resumed_digest": r_reply["digest"],
            "ticks": 50,
        })
        assert c_reply["digest"] == r_reply["digest"], "World state digests diverged after replay"
        assert continuous == resumed, "Serialized worlds diverged after replay"


def viewer(run, preview=False):
    command = [godot(), "--path", ROOT / CONFIG["project"]["viewer"], "--log-file", run / "godot.log"]
    if not preview:
        command += ["--headless", "--quit-after", "150"]
    command += ["--script", "res://bench/verify_v2.gd"]
    result = subprocess.run(command, capture_output=True, text=True, errors="replace", check=False)
    output = result.stdout + result.stderr
    (run / "viewer.txt").write_text(output, encoding="utf-8")
    if result.returncode or "SCRIPT ERROR" in output or '"viewer_v2":"passed"' not in output:
        raise RuntimeError(f"Viewer check failed. See {run / 'viewer.txt'}")


def labs():
    for folder in sorted((ROOT / "labs").iterdir()):
        tests = sorted(folder.glob("*.tests.mjs")) + [p for p in [folder / "tests.mjs"] if p.is_file()]
        if tests:
            subprocess.run(["node", "--test", *tests], cwd=folder, check=True,
                           stdout=sys.stdout, stderr=sys.stderr)


def connection_check(run):
    with server(backend(), run / "connected-viewer") as port:
        result = subprocess.run([godot(), "--headless", "--path", ROOT / "viewer", "--log-file",
                                 run / "connected-godot.log", "--script", "res://bench/connection_check.gd"],
                                env={**os.environ, "XIANXIA_PORT": str(port)}, capture_output=True,
                                text=True, errors="replace", timeout=35)
        output = result.stdout + result.stderr
        (run / "connected-viewer.txt").write_text(output, encoding="utf-8")
        if result.returncode or "SCRIPT ERROR" in output or "Verified connected Godot v2 viewer" not in output:
            raise RuntimeError(f"Live viewer smoke check failed. See {run / 'connected-viewer.txt'}")


def await_generation(run, want_gen, timeout=180):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        current = run / "current.json"
        if current.exists():
            data = json.loads(current.read_text())
            if data.get("generation", 0) >= want_gen:
                return data
        time.sleep(0.5)
    raise RuntimeError(f"Supervisor never reached generation {want_gen}")


def reload_check(run):
    """Headless end-to-end fixture for the build-reload supervisor (M6.5).

    Asserts: generation increments across a reload, the new port accepts TCP,
    the failure path keeps the old server alive and surfaces reload-error."""
    env = {**os.environ, "XIANXIA_NO_VIEWER": "1", "XIANXIA_PLAYER_DIR": str(run / "player")}
    proc = subprocess.Popen([sys.executable, "-u", str(ROOT / "tools/dev.py"), "play",
                             "--scenario", "protocol"], cwd=ROOT, env=env,
                            stdout=(run / "supervise.log").open("w"), stderr=subprocess.STDOUT)
    try:
        # The child creates its own evidence dir; parse it from the log banner.
        deadline = time.monotonic() + 30
        child_run = None
        while time.monotonic() < deadline:
            log_text = (run / "supervise.log").read_text(errors="replace") if (run / "supervise.log").exists() else ""
            for line in log_text.splitlines():
                if line.startswith("Run evidence:"):
                    child_run = Path(line.split("Run evidence:", 1)[1].strip())
                    break
            if child_run is not None:
                break
            if proc.poll() is not None:
                raise RuntimeError(f"Supervisor exited before startup. See {run / 'supervise.log'}")
            time.sleep(0.3)
        if child_run is None:
            raise RuntimeError("Never learned the supervisor's run directory")
        gen1 = await_generation(child_run, 1)
        assert gen1["port"] > 0, "generation 1 port missing"
        with connect(gen1["port"], retries=30):
            pass

        # Happy path: reload reaches generation 2 on a fresh port.
        (child_run / "reload-request").write_text(str(time.time()))
        gen2 = await_generation(child_run, 2)
        assert gen2["port"] != gen1["port"], "generation 2 must use a fresh port"
        assert not (child_run / "reload-error").exists(), "unexpected reload-error on happy path"
        with connect(gen2["port"], retries=30):
            pass

        # Failure path: poisoned build never kills the running generation.
        (child_run / "fail-build").write_text("1")
        (child_run / "reload-request").write_text(str(time.time()))
        deadline = time.monotonic() + 60
        while not (child_run / "reload-error").exists():
            if time.monotonic() > deadline:
                raise RuntimeError("poisoned build never surfaced reload-error")
            time.sleep(0.5)
        still = json.loads((child_run / "current.json").read_text())
        assert still["generation"] == 2, f"poisoned build advanced the generation: {still}"
        with connect(gen2["port"], retries=30):
            pass  # old server survived the failed reload
        (child_run / "fail-build").unlink()
        print("reload fixture: generation increment, fresh port, failure survival all verified", flush=True)
    finally:
        if (child_run / "fail-build").exists():
            (child_run / "fail-build").unlink()
        (child_run / "stop-request").write_text("1")
        try:
            proc.wait(timeout=15)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


@contextmanager
def player_lock(folder):
    # OS releases the lock when the process exits, including after a crash.
    with (folder / "session.lock").open("a+b") as lock:
        if os.name == "nt":
            import msvcrt
            lock.seek(0)
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield


def build_info():
    packaged = ROOT / "viewer/build-info.json"
    if packaged.is_file():
        return json.loads(packaged.read_text(encoding="utf-8"))

    def git(*args):
        try:
            return subprocess.check_output(
                ["git", *args], cwd=ROOT, stderr=subprocess.DEVNULL,
                encoding="utf-8", errors="replace", creationflags=FLAGS,
            ).strip()
        except (OSError, subprocess.CalledProcessError):
            return ""

    revision = git("rev-parse", "--verify", "HEAD")
    if not revision:
        return {}
    pr = re.fullmatch(r"refs/pull/(\d+)/(?:merge|head)", os.getenv("GITHUB_REF", ""))
    if not pr or os.getenv("GITHUB_SHA") != revision:
        subject = git("log", "--first-parent", "-1", "--format=%s", "--extended-regexp",
                      r"--grep=^(Merge pull request #[0-9]+|.* \(#[0-9]+\)$)")
        pr = re.search(r"^Merge pull request #(\d+)\b|\(#(\d+)\)$", subject)
    return {
        "commit": revision[:8],
        "pr": next((number for number in pr.groups() if number), "") if pr else "",
        "dirty": bool(git("status", "--porcelain", "--untracked-files=normal")),
    }


def release_binary():
    name = "sim-runner.exe" if os.name == "nt" else "sim-runner"
    return (Path(os.getenv("CARGO_TARGET_DIR", ROOT / "sim/target")) / "release" / name).resolve()


def spawn_server(binary, run, checkpoint, scenario, tag):
    """Spawn one backend generation and wait for readiness. Caller owns the lifecycle."""
    ready = run / f"ready.{tag}.json"
    if ready.exists():
        ready.unlink()
    settings = SCENARIOS[scenario]
    command = [str(binary), "serve", "--port", "0", "--agents", str(settings["agents"]),
               "--seed", str(settings["seed"]), "--threads", "2", "--checkpoint", str(checkpoint)]
    if settings.get("map"):
        command += ["--map", str(settings["map"])]
    if Path(checkpoint).is_file():
        command.append("--load")
    log = (run / f"backend.{tag}.log").open("w")
    proc = subprocess.Popen(command, cwd=run, stdout=log, stderr=subprocess.STDOUT,
                            env={**os.environ, "XIANXIA_READY_FILE": str(ready)},
                            creationflags=FLAGS)
    deadline = time.monotonic() + 90
    while not ready.exists():
        if proc.poll() is not None or time.monotonic() > deadline:
            log.close()
            raise RuntimeError(f"Backend startup failed. See {run / f'backend.{tag}.log'}")
        time.sleep(0.05)
    info = json.loads(ready.read_text())
    if info["pid"] != proc.pid or proc.poll() is not None:
        log.close()
        raise RuntimeError("Unexpected backend readiness record")
    return proc, info["port"], log


def stop_server(proc, log):
    if proc.poll() is None:
        proc.terminate()
    try:
        proc.wait(timeout=10)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
    log.close()


def rebuild_release():
    return subprocess.run(["cargo", "build", "--release", "--locked", "--manifest-path",
                           str(ROOT / CONFIG["project"]["sim"])],
                          cwd=ROOT, capture_output=True, text=True, errors="replace")


def write_current(run, data):
    tmp = run / "current.json.tmp"
    record(tmp, data)
    os.replace(tmp, run / "current.json")


def supervise(run, folder, scenario):
    """Owns backend generations and the reload control channel for one play session.

    Control channel files in the run directory:
      reload-request        viewer asks for a backend rebuild + fresh generation
      reload-viewer-request viewer asks to restart the Godot process itself
      stop-request          asks the whole session to shut down
      current.json          supervisor-written {port, generation, commit} for the live backend
      reload-error          build/boot failure detail; the old generation keeps running
    """
    name = "sim-runner.exe" if os.name == "nt" else "sim-runner"
    binary = backend()  # ensures the release build exists before generation 1

    def start_generation(gen):
        target = run / f"{Path(name).stem}.gen{gen}{Path(name).suffix}"
        shutil.copy2(release_binary() if release_binary().exists() else binary, target)
        checkpoint = folder / "world.snapshot" if gen == 1 else run / f"world.gen{gen}.snapshot"
        proc, port, log = spawn_server(target, run, checkpoint, scenario, f"gen{gen}")
        write_current(run, {"port": port, "generation": gen,
                            "commit": build_info().get("commit", "")})
        return proc, port, log

    generation = 1
    proc, port, log = start_generation(generation)
    viewer_env = {**os.environ, "XIANXIA_PORT": str(port), "XIANXIA_RUN_DIR": str(run),
                  "XIANXIA_BUILD_INFO": json.dumps(build_info())}
    viewer_command = [godot(), "--path", ROOT / "viewer", "--log-file", run / "viewer.log"]
    headless = os.getenv("XIANXIA_NO_VIEWER")
    godot_proc = None if headless else subprocess.Popen(viewer_command, env=viewer_env)

    def stop_viewer():
        if godot_proc is not None and godot_proc.poll() is None:
            godot_proc.terminate()
            try:
                godot_proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                godot_proc.kill()
                godot_proc.wait()

    rc = 0
    try:
        while True:
            if godot_proc is not None and godot_proc.poll() is not None:
                rc = godot_proc.returncode or 0
                return rc
            if (run / "stop-request").exists():
                (run / "stop-request").unlink()
                return 0
            if (run / "reload-viewer-request").exists():
                (run / "reload-viewer-request").unlink()
                if godot_proc is not None:
                    stop_viewer()
                    godot_proc = subprocess.Popen(viewer_command, env=viewer_env)
            if (run / "reload-request").exists():
                (run / "reload-request").unlink()
                build = rebuild_release()
                if (run / "fail-build").exists():  # test hook: simulate a broken build
                    build = subprocess.CompletedProcess([], 1, "", "simulated build failure (fail-build marker)")
                if build.returncode != 0:
                    tail = (build.stderr or build.stdout or "build failed")[-2000:]
                    (run / "reload-error").write_text(tail, encoding="utf-8")
                else:
                    try:
                        nproc, nport, nlog = start_generation(generation + 1)
                    except RuntimeError as exc:
                        (run / "reload-error").write_text(str(exc), encoding="utf-8")
                    else:
                        stop_server(proc, log)
                        proc, port, log = nproc, nport, nlog
                        generation += 1
                        if (run / "reload-error").exists():
                            (run / "reload-error").unlink()
                        viewer_env["XIANXIA_PORT"] = str(port)
            time.sleep(1)
    finally:
        stop_server(proc, log)
        stop_viewer()


def play(run, scenario="founders", fresh=False):
    folder = run / "player" if fresh else Path(
        os.getenv("XIANXIA_PLAYER_DIR", Path.home() / ".xianxia-handoff")
    ).resolve()
    folder.mkdir(parents=True, exist_ok=True)
    if fresh:
        print(f"Fresh game profile: {folder}", flush=True)
    with player_lock(folder):
        supervise(run, folder, scenario)


def package(run):
    stage = run / "xianxia"
    (stage / "bin").mkdir(parents=True)
    shutil.copy2(backend(), stage / "bin")
    for name in ["viewer", "tools", "testing", "world"]:
        shutil.copytree(ROOT / name, stage / name, ignore=shutil.ignore_patterns(".godot", "__pycache__"))
    for name in ["project.toml", "README.md", "LICENSE"]:
        shutil.copy2(ROOT / name, stage)
    shutil.copy2(ROOT / "docs/PLAY.md", stage / "PLAY.md")
    build = build_info()
    record(stage / "viewer/build-info.json", build)
    record(stage / "release.json", {"contracts": CONTRACT, "toolchain": CONFIG["toolchain"],
           "platform": platform.platform(), "build": build, "backend_sha256": digest(next((stage / "bin").iterdir()))})
    print(shutil.make_archive(str(run / "xianxia"), "zip", run, "xianxia"))


def doctor():
    for name, program, expected in [("Rust", "rustc", CONFIG["toolchain"]["rust"]),
                                    ("Godot", godot(), CONFIG["toolchain"]["godot"]),
                                    ("Node", "node", str(CONFIG["toolchain"]["node_major"]))]:
        result = subprocess.check_output([program, "--version"], text=True).strip()
        print(f"{name}: {result}")
        version = result.removeprefix("rustc ").removeprefix("v").split()[0]
        if version != expected and not version.startswith(expected + "."):
            raise RuntimeError(f"Expected {name} {expected}. Set GODOT_BIN for a custom Godot path.")
    print("Python:", sys.version.split()[0])


def spawn_detached(command, cwd, log_path, env):
    flags = subprocess.DETACHED_PROCESS | subprocess.CREATE_NEW_PROCESS_GROUP if os.name == "nt" else 0
    with log_path.open("ab") as log:
        options = dict(cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT)
        if os.name == "nt":
            try:
                return subprocess.Popen(command, **options,
                                        creationflags=flags | subprocess.CREATE_BREAKAWAY_FROM_JOB)
            except PermissionError:
                return subprocess.Popen(command, **options, creationflags=flags)
        return subprocess.Popen(command, **options, start_new_session=True)


def start_background(run, arguments):
    source = run / "source"
    source.mkdir()
    ignore = shutil.ignore_patterns("target", ".godot", "node_modules", "__pycache__", ".work")
    for directory in ("sim", "viewer", "world", "tools", "testing", "labs"):
        shutil.copytree(ROOT / directory, source / directory, ignore=ignore)
    shutil.copy2(ROOT / "project.toml", source)
    env = {**os.environ, "XIANXIA_BACKGROUND_RUN": str(run), "CARGO_TARGET_DIR": str(run / "target")}
    env.setdefault("CARGO_BUILD_JOBS", "2")
    if env.get("CARGO_HOME"):
        env["CARGO_HOME"] = str((ROOT / env["CARGO_HOME"]).resolve())
    worker = spawn_detached(
        [sys.executable, "-u", source / "tools/dev.py", *arguments],
        source, run / "run.log", env,
    )
    record(run / "job.json", {"pid": worker.pid, "command": arguments, "source": str(source)})
    print(f"Background job {worker.pid}. Log: {run / 'run.log'}")
    print(f"Result when finished: {run / 'result.json'}", flush=True)
    return worker


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    tests = sub.add_parser("test")
    tests.add_argument("suite", choices=["fmt", "sim", "viewer", "connection", "protocol", "replay", "isolation", "labs", "world", "reload", "all"])
    for name in ["doctor", "package"]:
        sub.add_parser(name)
    play_command = sub.add_parser("play")
    play_command.add_argument("--fresh", action="store_true",
                              help="Start with a new profile in this run's evidence folder")
    play_command.add_argument(
        "--scenario", default="founders",
        choices=[k for k, v in SCENARIOS.items() if "agents" in v])
    sub.add_parser("preview").add_argument("--fixture", choices=["town-shop"], default="town-shop")
    bench = sub.add_parser("bench")
    bench.add_argument("--scenario", choices=["mature-town"], default="mature-town")
    soak = sub.add_parser("soak")
    soak.add_argument("--map", choices=["classic", "x4", "x25", "x100"], default="x4")
    soak.add_argument("--agents", type=int, default=32)
    soak.add_argument("--seed", type=int, default=42)
    soak.add_argument("--seeds", type=int, default=5)
    soak.add_argument("--steps", type=int, default=300_000)
    soak.add_argument("--threads", type=int, default=1)
    for command in (tests, bench, soak):
        command.add_argument("--background", action="store_true",
                             help="Run in a detached process from a private source snapshot")
    queue = sub.add_parser("queue", help="Run verification jobs in order from the evolving checkout")
    actions = queue.add_subparsers(dest="queue_action", required=True)
    actions.add_parser("list")
    actions.add_parser("worker", help=argparse.SUPPRESS)
    for action in ("add", "edit"):
        entry = actions.add_parser(action)
        if action == "edit":
            entry.add_argument("id", type=int)
        entry.add_argument("job", nargs=argparse.REMAINDER, metavar="test|bench|soak ...")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Run without Python optimization so assertions are active")
    if args.command == "queue":
        from dev_queue import manage_queue
        base = Path(os.getenv("XIANXIA_RUNS", ROOT / ".work")).resolve()
        if args.queue_action in ("add", "edit"):
            if not args.job or args.job[0] not in ("test", "bench", "soak") or "--background" in args.job:
                parser.error("Queue a test, benchmark, or soak command without --background")
            parser.parse_args(args.job)
        manage_queue(args, base / "queue", ROOT, spawn_detached, start_background)
        return
    worker_run = os.environ.get("XIANXIA_BACKGROUND_RUN")
    if worker_run:
        run = Path(worker_run)
    else:
        base = Path(os.getenv("XIANXIA_RUNS", ROOT / ".work")).resolve()
        base.mkdir(parents=True, exist_ok=True)
        run = Path(tempfile.mkdtemp(prefix=args.command + "-", dir=base))
    print(f"Run evidence: {run}", flush=True)
    try:
        if args.command in ("test", "bench", "soak") and args.background:
            start_background(run, [arg for arg in sys.argv[1:] if arg != "--background"])
            return
        if args.command == "test":
            suites = {
                "fmt": lambda: subprocess.run(
                    ["cargo", "fmt", "--all", "--manifest-path", ROOT / CONFIG["project"]["sim"], "--", "--check"],
                    cwd=ROOT, check=True, stdout=sys.stdout, stderr=sys.stderr,
                ),
                "sim": lambda: cargo("test", "--workspace"),
                "labs": labs,
                "world": lambda: cargo("test", "-p", "sim-core", "frontier"),
                "viewer": lambda: viewer(run),
                "connection": lambda: connection_check(run),
                "isolation": lambda: isolation(run),
                "replay": lambda: replay(run),
                "protocol": lambda: protocol_suite(run),
                "reload": lambda: reload_check(run),
            }
            # Issue #104: `sim` already runs all sim-core tests; omit redundant `world` from `all`.
            all_order = ["fmt", "sim", "labs", "viewer", "connection", "isolation", "replay", "protocol", "reload"]
            for name in all_order if args.suite == "all" else [args.suite]:
                suites[name]()
        elif args.command == "bench":
            scenario = SCENARIOS[args.scenario]
            with (run / "benchmark.log").open("w") as log:
                subprocess.run([backend(), "bench", "--agents", str(scenario["agents"]),
                                "--seed", str(scenario["seed"]), "--map", str(scenario.get("map", "classic")),
                                "--steps", str(scenario["steps"]), "--out", run / "benchmark.json"],
                               stdout=log, check=True)
        elif args.command == "soak":
            command = [backend(), "soak", "--map", args.map, "--agents", str(args.agents),
                       "--seed", str(args.seed), "--seeds", str(args.seeds), "--steps", str(args.steps),
                       "--threads", str(args.threads), "--out", run / "soak.json"]
            if args.threads == 1:
                command.append("--serial")
            with (run / "soak.log").open("w") as log:
                subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)
        elif args.command == "doctor":
            doctor()
        elif args.command == "preview":
            viewer(run, preview=True)
        elif args.command == "package":
            package(run)
        else:
            play(run, scenario=args.scenario, fresh=args.fresh)
    except Exception as error:
        record(run / "result.json", {"args": vars(args), "passed": False, "error": repr(error)})
        raise
    record(run / "result.json", {"args": vars(args), "passed": True})


if __name__ == "__main__":
    main()
