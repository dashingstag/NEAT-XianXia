extends VBoxContainer

## Collapsible catalog-driven Legend panel (M7 + M8).
## Every entry is generated strictly from WorldStore.catalog with zero hardcoded literals.

var _sections: VBoxContainer
var rendered_entries: PackedStringArray = PackedStringArray()


func _ready() -> void:
	var header := Label.new()
	header.text = "Map Legend (Catalog)"
	add_child(header)

	var scroll := ScrollContainer.new()
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	add_child(scroll)

	_sections = VBoxContainer.new()
	_sections.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	scroll.add_child(_sections)


func _clear_sections() -> void:
	if _sections == null:
		return
	for child in _sections.get_children():
		child.queue_free()


func _add_section(title: String, rows: Array) -> void:
	var box := VBoxContainer.new()
	var toggle := Button.new()
	toggle.text = "[-] %s (%d)" % [title, rows.size()]
	toggle.alignment = HORIZONTAL_ALIGNMENT_LEFT
	var body := VBoxContainer.new()
	toggle.pressed.connect(func():
		body.visible = not body.visible
		toggle.text = ("%s %s (%d)" % ["[-]" if body.visible else "[+]", title, rows.size()])
	)
	box.add_child(toggle)
	for row in rows:
		var h := HBoxContainer.new()
		var swatch := ColorRect.new()
		swatch.custom_minimum_size = Vector2(14, 14)
		swatch.color = row["color"]
		h.add_child(swatch)
		var lbl := Label.new()
		lbl.text = "%s %s" % [str(row.get("shape", "")), str(row["label"])]
		h.add_child(lbl)
		body.add_child(h)
		rendered_entries.append(str(row["label"]))
	box.add_child(body)
	_sections.add_child(box)


func render(store: Variant) -> void:
	if _sections == null or store == null:
		return
	_clear_sections()
	rendered_entries.clear()
	var cat: Dictionary = store.catalog
	if cat.is_empty():
		return

	# 1. Terrain & travel speed (M8 catalog entries)
	var terrain_rows: Array = []
	for t in cat.get("terrains", []):
		var tid := int(t.get("id", -1))
		var name := str(t.get("name", ""))
		var walkable := bool(t.get("walkable", true))
		var sm := float(t.get("speed_mult", 1.0))
		var speed_str := "Impassable" if (not walkable or sm <= 0.0) else ("%d%% speed" % int(round(sm * 100.0)))
		terrain_rows.append({
			"color": Color.html(str(t.get("color", "#53754a"))),
			"shape": "[Tile]",
			"label": "%s — %s" % [name, speed_str],
		})
	_add_section("Terrain & Speed", terrain_rows)

	# 2. Buildings (Squares, M7 catalog entries)
	var bldg_rows: Array = []
	for b in cat.get("building_kinds", []):
		bldg_rows.append({
			"color": Color.html(str(b.get("color", "#d9a066"))),
			"shape": "[Square]",
			"label": str(b.get("name", "")),
		})
	if not bldg_rows.is_empty():
		_add_section("Buildings (Squares)", bldg_rows)

	# 3. Wildlife Species (Shapes)
	var sp_rows: Array = []
	for s in cat.get("species", []):
		sp_rows.append({
			"color": Color.html(str(s.get("fallback_color", "#d066e0"))),
			"shape": "[%s]" % str(s.get("fallback_shape", "circle")),
			"label": "%s%s" % [str(s.get("name", "")), " (Predator)" if bool(s.get("predator", false)) else ""],
		})
	var fb: Dictionary = cat.get("unknown_species_fallback", {})
	if not fb.is_empty():
		sp_rows.append({
			"color": Color.html(str(fb.get("fallback_color", "#d066e0"))),
			"shape": "[%s]" % str(fb.get("fallback_shape", "diamond")),
			"label": str(fb.get("name", "Unknown")),
		})
	_add_section("Wildlife Species", sp_rows)

	# 4. Agent Actions (Circles)
	var act_rows: Array = []
	for a in cat.get("actions", []):
		act_rows.append({
			"color": Color.html(str(a.get("color", "#e5c985"))),
			"shape": "(Dot)",
			"label": str(a.get("label", "")),
		})
	_add_section("Agent Actions", act_rows)

	# 5. Goods / Resource Patches
	var good_rows: Array = []
	for g in cat.get("goods", []):
		good_rows.append({
			"color": Color.html(str(g.get("fallback_color", "#7ec48a"))),
			"shape": "[Patch]",
			"label": str(g.get("name", "")),
		})
	_add_section("Resource Patches & Goods", good_rows)
