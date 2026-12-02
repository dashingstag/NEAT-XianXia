extends Control

const SimClientScript = preload("res://net/sim_client.gd")
const WorldStoreScript = preload("res://state/world_store.gd")
const MapRendererScript = preload("res://render/map_renderer.gd")
const InspectorPanelScript = preload("res://ui/inspector_panel.gd")
const EconomyPanelScript = preload("res://ui/economy_panel.gd")
const GuildPanelScript = preload("res://ui/guild_panel.gd")
const CountriesPanelScript = preload("res://ui/countries_panel.gd")
const DaoPanelScript = preload("res://ui/dao_panel.gd")
const LegendPanelScript = preload("res://ui/legend_panel.gd")

## Thin composition root wiring SimClient -> WorldStore -> MapRenderer + UI panels.

var client := SimClientScript.new()
var store := WorldStoreScript.new()
var map_view: Control
var inspector: VBoxContainer
var economy: VBoxContainer
var guild_panel: VBoxContainer
var countries_panel: VBoxContainer
var dao_panel: VBoxContainer
var legend_panel: VBoxContainer
var status_label: Label
var hover_label: Label
var pause_btn: Button
var paused := true
var _inspect_timer := 0.0
var _panel_timer := 0.0
var run_dir := ""
var generation := 0
var _reload_timer := 0.0
var reload_error := ""


func _ready() -> void:
	var root := VBoxContainer.new()
	root.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	add_child(root)

	var bar := HBoxContainer.new()
	root.add_child(bar)

	var title := Label.new()
	title.text = "XIANXIA v2 · MODULAR OBSERVATORY"
	title.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	bar.add_child(title)

	status_label = Label.new()
	status_label.text = "Connecting..."
	bar.add_child(status_label)

	var controls := HBoxContainer.new()
	root.add_child(controls)

	pause_btn = Button.new()
	pause_btn.text = "Run"
	pause_btn.pressed.connect(func(): client.send_command({"command": "pause", "value": not paused}))
	controls.add_child(pause_btn)

	var step_btn := Button.new()
	step_btn.text = "Step 1s"
	step_btn.pressed.connect(func(): client.send_command({"command": "step", "ticks": 10}))
	controls.add_child(step_btn)

	var save_btn := Button.new()
	save_btn.text = "Save"
	save_btn.pressed.connect(func(): client.send_command({"command": "save"}))
	controls.add_child(save_btn)

	var load_btn := Button.new()
	load_btn.text = "Load"
	load_btn.pressed.connect(func(): client.send_command({"command": "load"}))
	controls.add_child(load_btn)

	var ledger_btn := Button.new()
	ledger_btn.text = "Audit Ledger"
	ledger_btn.pressed.connect(func(): client.send_command({"command": "get_ledger"}))
	controls.add_child(ledger_btn)

	var refresh_btn := Button.new()
	refresh_btn.text = "Refresh Panels"
	refresh_btn.pressed.connect(_request_domain_panels)
	controls.add_child(refresh_btn)

	run_dir = OS.get_environment("XIANXIA_RUN_DIR")
	if not run_dir.is_empty():
		var reload_btn := Button.new()
		reload_btn.text = "Reload build"
		reload_btn.tooltip_text = "Rebuild the backend and reconnect to a fresh world"
		reload_btn.pressed.connect(func(): _write_control("reload-request"))
		controls.add_child(reload_btn)
		var reload_viewer_btn := Button.new()
		reload_viewer_btn.text = "Reload viewer"
		reload_viewer_btn.tooltip_text = "Restart the Godot process (picks up GDScript edits)"
		reload_viewer_btn.pressed.connect(func(): _write_control("reload-viewer-request"))
		controls.add_child(reload_viewer_btn)

	var body := HSplitContainer.new()
	body.size_flags_vertical = Control.SIZE_EXPAND_FILL
	root.add_child(body)

	hover_label = Label.new()
	hover_label.text = "Hover map to inspect terrain & travel speed"
	root.add_child(hover_label)

	map_view = MapRendererScript.new()
	map_view.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	map_view.size_flags_vertical = Control.SIZE_EXPAND_FILL
	map_view.bind_store(store)
	map_view.agent_picked.connect(_on_agent_picked)
	map_view.agent_directed.connect(_on_agent_directed)
	map_view.viewport_changed.connect(_on_viewport_changed)
	map_view.terrain_hovered.connect(_on_terrain_hovered)
	body.add_child(map_view)

	var tabs := TabContainer.new()
	tabs.custom_minimum_size = Vector2(360, 0)
	body.add_child(tabs)

	inspector = InspectorPanelScript.new()
	inspector.name = "Person"
	tabs.add_child(inspector)

	economy = EconomyPanelScript.new()
	economy.name = "Economy"
	tabs.add_child(economy)

	guild_panel = GuildPanelScript.new()
	guild_panel.name = "Guild"
	tabs.add_child(guild_panel)

	countries_panel = CountriesPanelScript.new()
	countries_panel.name = "Countries"
	tabs.add_child(countries_panel)

	dao_panel = DaoPanelScript.new()
	dao_panel.name = "Dao"
	tabs.add_child(dao_panel)

	legend_panel = LegendPanelScript.new()
	legend_panel.name = "Legend"
	tabs.add_child(legend_panel)

	client.connected_to_server.connect(_on_connected)
	client.disconnected_from_server.connect(func(): status_label.text = "Disconnected")
	client.catalog_received.connect(_on_catalog)
	client.map_layers_received.connect(_on_map_layers)
	client.frame_received.connect(_on_frame)
	client.control_received.connect(_on_control)

	var port_env := OS.get_environment("XIANXIA_PORT")
	var port := int(port_env) if not port_env.is_empty() else 41234
	var current := _read_current()
	if not current.is_empty():
		port = int(current.get("port", port))
		generation = int(current.get("generation", 0))
	client.connect_to("127.0.0.1", port)


func _write_control(filename: String) -> void:
	if run_dir.is_empty():
		return
	var f := FileAccess.open(run_dir.path_join(filename), FileAccess.WRITE)
	if f:
		f.store_string(str(Time.get_unix_time_from_system()))
		f.close()


func _read_current() -> Dictionary:
	if run_dir.is_empty():
		return {}
	var path := run_dir.path_join("current.json")
	if not FileAccess.file_exists(path):
		return {}
	var parsed: Variant = JSON.parse_string(FileAccess.get_file_as_string(path))
	return parsed if parsed is Dictionary else {}


func _process(delta: float) -> void:
	client.poll()
	_inspect_timer += delta
	_panel_timer += delta
	if client.is_connected and _inspect_timer >= 0.4:
		_inspect_timer = 0.0
		client.send_command({"command": "inspect_agent", "id": store.selected_agent})
	if client.is_connected and _panel_timer >= 1.0:
		_panel_timer = 0.0
		_request_domain_panels()
	if not run_dir.is_empty():
		_reload_timer += delta
		if _reload_timer >= 1.5:
			_reload_timer = 0.0
			_poll_supervisor()


func _request_domain_panels() -> void:
	if not client.is_connected:
		return
	client.send_command({"command": "get_guild"})
	client.send_command({"command": "get_urban"})
	client.send_command({"command": "get_countries"})
	client.send_command({"command": "get_dao_table"})


func _poll_supervisor() -> void:
	var error_path := run_dir.path_join("reload-error")
	reload_error = FileAccess.get_file_as_string(error_path).strip_edges() if FileAccess.file_exists(error_path) else ""
	var current := _read_current()
	if current.is_empty():
		return
	var gen := int(current.get("generation", 0))
	if gen > generation:
		generation = gen
		store.reset_world()
		status_label.text = "Reloading to generation %d..." % gen
		client.connect_to("127.0.0.1", int(current.get("port", 41234)))


func _on_connected() -> void:
	status_label.text = "Connected"
	client.send_command({"command": "map_layers", "terrain": true})
	client.send_command({"command": "watch_agent", "id": store.selected_agent})
	client.send_command({"command": "inspect_agent", "id": store.selected_agent})
	client.send_command({"command": "get_ledger"})
	_request_domain_panels()


func _on_catalog(cat: Dictionary) -> void:
	store.set_catalog(cat)
	economy.render(store)
	legend_panel.render(store)


func _on_map_layers(layers: Dictionary) -> void:
	store.map_layers = layers
	map_view.rebuild_terrain_texture()


func _on_frame(frame: Dictionary) -> void:
	store.frame = frame
	paused = bool(frame.get("paused", true))
	pause_btn.text = "Run" if paused else "Pause"
	var meta: Dictionary = frame.get("meta", {})
	status_label.text = "Tick %d · %d alive · %d trades%s" % [
		int(frame.get("tick", 0)),
		int(meta.get("alive_agents", 0)),
		int(meta.get("total_trades", 0)),
		" · RELOAD FAILED: " + reload_error.left(120) if not reload_error.is_empty() else "",
	]
	map_view.queue_redraw()
	economy.render(store)


func _on_control(reply: Dictionary) -> void:
	var kind := str(reply.get("kind", ""))
	if kind == "inspect_agent" and reply.has("agent"):
		store.inspection = reply["agent"]
		inspector.render(store)
	elif kind == "ledger":
		store.ledger = reply
		economy.render(store)
	elif kind == "guild":
		store.guild = reply
		guild_panel.render(store)
	elif kind == "urban":
		store.urban = reply
		guild_panel.render(store)
	elif kind == "countries":
		store.countries = reply
		countries_panel.render(store)
		map_view.queue_redraw()
	elif kind == "dao_table":
		store.dao_table = reply
		dao_panel.render(store)
		map_view.queue_redraw()


func _on_agent_picked(agent_id: int) -> void:
	store.selected_agent = agent_id
	client.send_command({"command": "watch_agent", "id": agent_id})
	client.send_command({"command": "inspect_agent", "id": agent_id})
	map_view.queue_redraw()


func _on_agent_directed(agent_id: int, path: Array) -> void:
	var pts: Array = []
	for p in path:
		if p is Vector2:
			pts.append([p.x, p.y])
	if pts.is_empty():
		return
	client.send_command({
		"command": "direct_agent",
		"id": agent_id,
		"path": pts,
	})
	client.send_command({"command": "inspect_agent", "id": agent_id})


func _on_terrain_hovered(info: Dictionary) -> void:
	hover_label.text = "Terrain: %s · %s · Elev %d%% · %s" % [
		str(info.get("name", "")),
		str(info.get("speed_label", "")),
		int(round(float(info.get("elevation", 0.0)) * 100.0)),
		str(info.get("steepness", "Flat")),
	]


func _on_viewport_changed(rect: Rect2) -> void:
	client.send_command({
		"command": "set_viewport",
		"min_x": rect.position.x,
		"min_y": rect.position.y,
		"max_x": rect.end.x,
		"max_y": rect.end.y,
		"limit": 4096,
	})
