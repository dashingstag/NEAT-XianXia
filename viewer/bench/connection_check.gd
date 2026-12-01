extends SceneTree

const SimClientScript = preload("res://net/sim_client.gd")

## Headless live connection smoke check against sim-runner v2.

var client := SimClientScript.new()
var got_catalog := false
var got_frame := false
var got_layers := false
var got_inspect := false
var got_ledger := false
var elapsed := 0.0


func _initialize() -> void:
	var port_env := OS.get_environment("XIANXIA_PORT")
	if port_env.is_empty():
		push_error("XIANXIA_PORT not set")
		quit(1)
		return
	client.connected_to_server.connect(func():
		client.send_command({"command": "map_layers", "terrain": true})
		client.send_command({"command": "inspect_agent", "id": 0})
		client.send_command({"command": "get_ledger"})
	)
	client.catalog_received.connect(func(_c): got_catalog = true)
	client.frame_received.connect(func(_f): got_frame = true)
	client.map_layers_received.connect(func(_l): got_layers = true)
	client.control_received.connect(func(r):
		var k := str(r.get("kind", ""))
		if k == "inspect_agent":
			got_inspect = true
		elif k == "ledger":
			got_ledger = int(r.get("coin_error", -1)) == 0
	)
	client.connect_to("127.0.0.1", int(port_env))


func _process(delta: float) -> bool:
	client.poll()
	elapsed += delta
	if got_catalog and got_frame and got_layers and got_inspect and got_ledger:
		print("Verified connected Godot v2 viewer")
		quit(0)
		return true
	if elapsed > 12.0:
		push_error("Timed out waiting for v2 handshake: cat=%s frame=%s layers=%s inspect=%s ledger=%s" % [
			got_catalog, got_frame, got_layers, got_inspect, got_ledger
		])
		quit(1)
		return true
	return false
