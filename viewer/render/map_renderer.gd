extends Control

## Modular map viewport: renders terrain raster, fog-of-war, markets, patches,
## agents, and wildlife from WorldStore using committed Xianxia textures with
## deterministic procedural fallbacks (#100).

signal agent_picked(agent_id: int)
signal agent_directed(agent_id: int, path: Array)
signal viewport_changed(rect: Rect2)
signal terrain_hovered(info: Dictionary)

const TEX_DIR := "res://assets/parked/"
const DRAG_THRESHOLD_PX := 5.0

var store: Variant
var camera_center := Vector2(1536.0, 960.0)
var zoom := 0.35
var map_width := 3072.0
var map_height := 1920.0
var _panning := false
var _pan_start := Vector2.ZERO
var _left_pressed := false
var _left_press_pos := Vector2.ZERO
var _dragging_path := false
var _drag_points: Array = []
var _terrain_tex: ImageTexture
var _tex_cache: Dictionary = {}


func _ready() -> void:
	mouse_filter = Control.MOUSE_FILTER_STOP
	clip_contents = true


func bind_store(s: Variant) -> void:
	store = s


func rebuild_terrain_texture() -> void:
	if store == null:
		return
	var layers: Dictionary = store.map_layers
	if layers.has("map"):
		map_width = float(layers["map"].get("width", map_width))
		map_height = float(layers["map"].get("height", map_height))
	var terrain: Dictionary = layers.get("terrain", {})
	if terrain.is_empty():
		return
	var cols := int(terrain.get("cols", 0))
	var rows := int(terrain.get("rows", 0))
	if cols <= 0 or rows <= 0:
		return
	var classes := Marshalls.base64_to_raw(str(terrain.get("classes", "")))
	var elev := Marshalls.base64_to_raw(str(terrain.get("elevation", "")))
	if classes.size() < cols * rows:
		return
	var img := Image.create(cols, rows, false, Image.FORMAT_RGBA8)
	for r in range(rows):
		for c in range(cols):
			var idx := r * cols + c
			var tid := int(classes[idx])
			var col: Color = store.terrain_color(tid)
			if idx < elev.size():
				var e := float(elev[idx]) / 255.0
				# Banded topographic shading makes hills and mountains readable at a glance.
				var shade := 0.78 + e * 0.40
				if tid == 0:
					shade = 0.72 + e * 0.65
				elif c > 0 and r > 0:
					var e_left := float(elev[idx - 1]) / 255.0
					var e_up := float(elev[idx - cols]) / 255.0
					var relief := clampf((e - e_left) * 2.2 + (e - e_up) * 2.2, -0.22, 0.22)
					shade += relief
				col = Color(clampf(col.r * shade, 0.0, 1.0), clampf(col.g * shade, 0.0, 1.0), clampf(col.b * shade, 0.0, 1.0), 1.0)
			img.set_pixel(c, r, col)
	_terrain_tex = ImageTexture.create_from_image(img)
	queue_redraw()


func world_to_screen(p: Vector2) -> Vector2:
	return (p - camera_center) * zoom + size * 0.5


func screen_to_world(p: Vector2) -> Vector2:
	return (p - size * 0.5) / max(zoom, 0.01) + camera_center


func current_world_rect() -> Rect2:
	var tl := screen_to_world(Vector2.ZERO)
	var br := screen_to_world(size)
	return Rect2(tl, br - tl)


func _gui_input(event: InputEvent) -> void:
	if event is InputEventMouseButton:
		if event.button_index == MOUSE_BUTTON_WHEEL_UP and event.pressed:
			zoom = clamp(zoom * 1.15, 0.08, 4.0)
			viewport_changed.emit(current_world_rect())
			queue_redraw()
		elif event.button_index == MOUSE_BUTTON_WHEEL_DOWN and event.pressed:
			zoom = clamp(zoom / 1.15, 0.08, 4.0)
			viewport_changed.emit(current_world_rect())
			queue_redraw()
		elif event.button_index == MOUSE_BUTTON_MIDDLE or event.button_index == MOUSE_BUTTON_RIGHT:
			_panning = event.pressed
			_pan_start = event.position
		elif event.button_index == MOUSE_BUTTON_LEFT:
			if event.pressed:
				_left_pressed = true
				_left_press_pos = event.position
				_dragging_path = false
				_drag_points.clear()
			else:
				if _dragging_path and _drag_points.size() >= 1 and store != null and int(store.selected_agent) >= 0:
					agent_directed.emit(int(store.selected_agent), _drag_points.duplicate())
				elif _left_pressed and not _dragging_path:
					_pick_agent_at(event.position)
				_left_pressed = false
				_dragging_path = false
				_drag_points.clear()
				queue_redraw()
	elif event is InputEventMouseMotion:
		if _panning:
			var delta: Vector2 = event.position - _pan_start
			_pan_start = event.position
			camera_center -= delta / max(zoom, 0.01)
			viewport_changed.emit(current_world_rect())
			queue_redraw()
		elif _left_pressed:
			var dist: float = Vector2(event.position).distance_to(_left_press_pos)
			if not _dragging_path and dist >= DRAG_THRESHOLD_PX:
				if store != null and int(store.selected_agent) >= 0:
					_dragging_path = true
					_drag_points.append(screen_to_world(_left_press_pos))
				else:
					_panning = true
					_pan_start = event.position
			if _dragging_path:
				var wp := screen_to_world(event.position)
				if _drag_points.is_empty() or wp.distance_to(_drag_points[_drag_points.size() - 1]) >= 24.0:
					if _drag_points.size() < 64:
						_drag_points.append(wp)
				queue_redraw()
		if not _panning and store != null:
			var wpos := screen_to_world(event.position)
			if wpos.x >= 0.0 and wpos.y >= 0.0 and wpos.x <= map_width and wpos.y <= map_height:
				var info: Dictionary = store.sample_terrain_at(wpos)
				if not info.is_empty():
					terrain_hovered.emit(info)


func _pick_agent_at(screen_pos: Vector2) -> void:
	if store == null:
		return
	var best_id := -1
	var best_d2 := 24.0 * 24.0
	for a in store.frame.get("agents", []):
		var sp := world_to_screen(Vector2(float(a["x"]), float(a["y"])))
		var d2 := sp.distance_squared_to(screen_pos)
		if d2 < best_d2:
			best_d2 = d2
			best_id = int(a["id"])
	if best_id >= 0:
		agent_picked.emit(best_id)


func _tex(rel_path: String) -> Texture2D:
	if rel_path.is_empty():
		return null
	if _tex_cache.has(rel_path):
		return _tex_cache[rel_path]
	var full := TEX_DIR + rel_path
	var tex: Texture2D = null
	if FileAccess.file_exists(full):
		var img := Image.load_from_file(ProjectSettings.globalize_path(full))
		if img != null and not img.is_empty():
			tex = ImageTexture.create_from_image(img)
	_tex_cache[rel_path] = tex
	return tex


func _draw() -> void:
	draw_rect(Rect2(Vector2.ZERO, size), Color(0.05, 0.08, 0.07, 1.0), true)
	if store == null:
		return
	var tl := world_to_screen(Vector2.ZERO)
	var br := world_to_screen(Vector2(map_width, map_height))
	var map_rect := Rect2(tl, br - tl)
	if _terrain_tex != null:
		draw_texture_rect(_terrain_tex, map_rect, false)
	else:
		draw_rect(map_rect, Color(0.18, 0.27, 0.20, 1.0), true)

	var meta: Dictionary = store.frame.get("meta", {})

	# Organic footpaths / traffic trails overlay (M9).
	var trail_cell := float(meta.get("trail_cell_size", 32.0))
	var trail_px := maxf(trail_cell * zoom * 0.72, 2.0)
	for th in meta.get("trail_hotspots", []):
		if th is Array and th.size() >= 3:
			var tpos := world_to_screen(Vector2(float(th[0]), float(th[1])))
			var tint := clampf(float(th[2]), 0.0, 1.0)
			var tcol := Color(0.56, 0.45, 0.30, 0.25 + tint * 0.55)
			draw_rect(Rect2(tpos - Vector2(trail_px * 0.5, trail_px * 0.5), Vector2(trail_px, trail_px)), tcol, true)

	# Ships (M10): hull-colored rotated squares, white rim when sailing with passengers.
	for sh in meta.get("ships", []):
		var shpos := world_to_screen(Vector2(float(sh["x"]), float(sh["y"])))
		var sz := maxf(7.0 * zoom, 3.0)
		var hull := Color(0.62, 0.44, 0.24, 0.95)
		if bool(sh.get("sailing", false)):
			hull = Color(0.72, 0.52, 0.28, 0.95)
		var r := Rect2(shpos - Vector2(sz * 0.5, sz * 0.5), Vector2(sz, sz))
		draw_rect(r, hull, true)
		if int(sh.get("passengers", 0)) > 0:
			draw_rect(r, Color(0.95, 0.92, 0.8, 0.9), false, 1.5)

	# Resource patches (catalog texture with procedural fallback).
	for p in meta.get("patches", []):
		var pos := world_to_screen(Vector2(float(p["x"]), float(p["y"])))
		var gdef: Dictionary = store.good_def(int(p.get("good_id", 0)))
		var tex := _tex(str(gdef.get("glyph", "")))
		var r := clampf(12.0 * zoom, 4.0, 18.0)
		if tex != null:
			draw_texture_rect(tex, Rect2(pos - Vector2(r, r), Vector2(r * 2.0, r * 2.0)), false)
		else:
			draw_circle(pos, r * 0.65, Color.html(str(gdef.get("fallback_color", "#7ec48a"))))

	# Buildings (zoom-scaled kind-colored squares from catalog building_kinds, M7).
	for b in meta.get("buildings", []):
		var bpos := world_to_screen(Vector2(float(b["x"]), float(b["y"])))
		var bdef: Dictionary = store.building_kind_def(int(b.get("kind_id", 0)))
		var bcol := Color.html(str(bdef.get("color", "#d9a066")))
		var bs := clampf(float(bdef.get("size", 11.0)) * zoom, 3.0, 16.0)
		var brect := Rect2(bpos - Vector2(bs * 0.5, bs * 0.5), Vector2(bs, bs))
		draw_rect(brect, bcol, true)
		draw_rect(brect, Color(0.12, 0.10, 0.08, 0.85), false, 1.0)

	# Markets / settlements (with political country ring when member of a country #62).
	var market_tex := _tex("site-glyphs-xianxia/market.png")
	for m in meta.get("markets", []):
		var pos := world_to_screen(Vector2(float(m["x"]), float(m["y"])))
		var r := clampf(22.0 * zoom, 8.0, 28.0)
		var mid := int(m.get("id", -1))
		var country: Dictionary = store.country_for_market(mid)
		var tag := str(m.get("tier_name", ""))
		if not country.is_empty():
			var c_col: Color = store.country_color(int(country.get("id", 0)))
			draw_arc(pos, r + 4.0, 0.0, TAU, 24, c_col, 2.5)
			tag = "%s · %s" % [tag, str(country.get("name", ""))]
		if market_tex != null:
			draw_texture_rect(market_tex, Rect2(pos - Vector2(r, r), Vector2(r * 2.0, r * 2.0)), false)
		else:
			draw_rect(Rect2(pos - Vector2(r * 0.6, r * 0.6), Vector2(r * 1.2, r * 1.2)), Color.html("#e5c985"), true)
		draw_string(ThemeDB.fallback_font, pos + Vector2(-30, -r - 6),
			"%s (%s)" % [str(m.get("name", "")), tag],
			HORIZONTAL_ALIGNMENT_LEFT, -1, 12, Color(0.95, 0.93, 0.86))

	# Dev-mode Qi veins overlay when present.
	var dao_data: Dictionary = store.dao_table
	if bool(dao_data.get("dev", false)):
		for v in dao_data.get("veins", []):
			var vpos := world_to_screen(Vector2(float(v.get("x", 0.0)), float(v.get("y", 0.0))))
			var vr := clampf(16.0 * zoom, 5.0, 22.0)
			draw_arc(vpos, vr, 0.0, TAU, 20, Color(0.42, 0.89, 0.94, 0.75), 2.0)

	# Wildlife (catalog species + explicit procedural fallback #100).
	for an in store.frame.get("animals", []):
		var pos := world_to_screen(Vector2(float(an["x"]), float(an["y"])))
		var sp: Dictionary = store.species_display(int(an.get("species", 0)))
		var col := Color.html(str(sp.get("fallback_color", "#d066e0")))
		var r := clampf(6.0 * zoom, 2.5, 9.0)
		var shape := str(sp.get("fallback_shape", "circle"))
		if shape == "diamond":
			var pts := PackedVector2Array([
				pos + Vector2(0, -r), pos + Vector2(r, 0),
				pos + Vector2(0, r), pos + Vector2(-r, 0),
			])
			draw_colored_polygon(pts, col)
		elif shape == "triangle":
			var pts := PackedVector2Array([
				pos + Vector2(0, -r), pos + Vector2(r, r), pos + Vector2(-r, r),
			])
			draw_colored_polygon(pts, col)
		else:
			draw_circle(pos, r, col)

	# Agents.
	for a in store.frame.get("agents", []):
		var pos := world_to_screen(Vector2(float(a["x"]), float(a["y"])))
		var col: Color = store.action_color(int(a.get("action", 0)))
		var r := clampf(5.0 * zoom, 2.0, 8.0)
		draw_circle(pos, r, col)
		if int(a["id"]) == store.selected_agent:
			draw_arc(pos, r + 4.0, 0.0, TAU, 20, Color.WHITE, 2.0)

	# Active directive path for selected agent + live drag-path preview (M7).
	var insp: Dictionary = store.inspection
	var active_pts: Array = insp.get("directive_waypoints", [])
	if active_pts.size() >= 1 and int(insp.get("id", -1)) == store.selected_agent:
		var prev := world_to_screen(Vector2(float(insp.get("x", 0.0)), float(insp.get("y", 0.0))))
		for wp in active_pts:
			if wp is Array and wp.size() >= 2:
				var cur := world_to_screen(Vector2(float(wp[0]), float(wp[1])))
				draw_line(prev, cur, Color(0.95, 0.86, 0.35, 0.85), 2.0)
				draw_circle(cur, 3.0, Color(0.95, 0.86, 0.35, 0.9))
				prev = cur
	if _dragging_path and _drag_points.size() >= 2:
		for i in range(_drag_points.size() - 1):
			var p0 := world_to_screen(_drag_points[i])
			var p1 := world_to_screen(_drag_points[i + 1])
			draw_line(p0, p1, Color(0.45, 0.95, 0.90, 0.9), 2.5)
