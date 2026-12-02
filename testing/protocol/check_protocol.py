"""Protocol checks for the NEAT Xianxia v2 3-lane wire contract (XNC2 / XNV2)."""
import json
import struct


def _recv_exact(stream, n):
    buf = bytearray()
    while len(buf) < n:
        chunk = stream.recv(n - len(buf))
        if not chunk:
            raise EOFError("Connection closed while reading frame")
        buf.extend(chunk)
    return bytes(buf)


def recv_frame(stream):
    length = struct.unpack("<I", _recv_exact(stream, 4))[0]
    payload = _recv_exact(stream, length)
    magic = payload[:4]
    if magic == b"XNC2":
        return "XNC2", json.loads(payload[4:].decode("utf-8"))
    if magic == b"XNV2":
        ver, flags, tick, seed, alive, acount, wcount, meta_len = struct.unpack_from("<HHQQIIII", payload, 4)
        meta = json.loads(payload[40:40 + meta_len].decode("utf-8"))
        return "XNV2", {
            "version": ver,
            "paused": bool(flags & 1),
            "tick": tick,
            "seed": seed,
            "alive": alive,
            "agent_count": acount,
            "animal_count": wcount,
            "meta": meta,
        }
    raise AssertionError(f"Unknown wire magic: {magic!r}")


def send(stream, command):
    body = json.dumps(command).encode("utf-8")
    stream.sendall(struct.pack("<I", len(body)) + body)
    while True:
        kind, payload = recv_frame(stream)
        if kind == "XNC2":
            assert payload.get("ok"), f"Command failed: {payload}"
            return payload


def snapshot(stream):
    while True:
        kind, payload = recv_frame(stream)
        if kind == "XNV2":
            return payload


def check(stream):
    # Lane 1 handshake: server pushes Catalog then initial XNV2 frame on connect.
    kind1, cat_msg = recv_frame(stream)
    assert kind1 == "XNC2" and cat_msg.get("kind") == "catalog", f"Expected catalog handshake, got {kind1} {cat_msg}"
    catalog = cat_msg["catalog"]
    assert len(catalog["goods"]) >= 10
    assert len(catalog.get("building_kinds", [])) >= 6
    assert catalog["unknown_species_fallback"]["fallback_shape"] == "diamond"
    assert any(t["tier"] == "town" for t in catalog["rules"]["settlement_tiers"])

    kind2, frame = recv_frame(stream)
    assert kind2 == "XNV2" and frame["version"] == 2
    assert frame["paused"] is True

    # Lane 1: map_layers RPC
    layers = send(stream, {"command": "map_layers", "terrain": True})
    assert layers["kind"] == "map_layers"
    assert layers["map_layers"]["terrain"]["cols"] >= 64
    # M9: trail layer ships a dense coarse-grid intensity raster matching map dims.
    trails = layers["map_layers"]["trails"]
    assert trails["cols"] >= 1 and trails["rows"] >= 1 and trails["cell"] > 0

    # Lane 3: step + inspect_agent + get_ledger + get_wealth + set_viewport
    step_reply = send(stream, {"command": "step", "ticks": 30})
    assert step_reply["tick"] == 30

    insp = send(stream, {"command": "inspect_agent", "id": 0})
    assert len(insp["agent"]["family_scores"]) == 6
    assert "aspiration" in insp["agent"] and "qi_realm" in insp["agent"]

    # M7: direct_agent RPC
    ax, ay = insp["agent"]["x"], insp["agent"]["y"]
    direct = send(stream, {"command": "direct_agent", "id": 0, "path": [[ax + 30.0, ay], [ax + 60.0, ay]]})
    assert direct["kind"] == "direct_agent" and direct["accepted_waypoints"] >= 1

    ledger = send(stream, {"command": "get_ledger"})
    assert ledger["coin_error"] == 0
    assert all(g["error"] == 0 for g in ledger["goods"])

    wealth = send(stream, {"command": "get_wealth", "limit": 10})
    assert len(wealth["rows"]) > 0

    guild = send(stream, {"command": "get_guild"})
    assert guild["kind"] == "guild" and isinstance(guild["halls"], list)

    urban = send(stream, {"command": "get_urban"})
    assert urban["kind"] == "urban" and "buildings" in urban

    countries = send(stream, {"command": "get_countries"})
    assert countries["kind"] == "countries" and len(countries["countries"]) == 2

    dao = send(stream, {"command": "get_dao_table"})
    assert dao["kind"] == "dao_table" and isinstance(dao["techniques"], list)

    send(stream, {"command": "set_viewport", "min_x": 0.0, "min_y": 0.0, "max_x": 512.0, "max_y": 512.0, "limit": 64})
    culled = snapshot(stream)
    assert culled["tick"] == 30
    assert culled["agent_count"] <= 64
