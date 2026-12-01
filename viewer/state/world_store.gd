extends RefCounted

## Authoritative client-side store fed by SimClient.
## Drives labels, colors, species fallbacks (#100), and settlement rules (#99) from Catalog.

var catalog: Dictionary = {}
var map_layers: Dictionary = {}
var frame: Dictionary = {}
var selected_agent := 0
var inspection: Dictionary = {}
var ledger: Dictionary = {}
var wealth: Array = []

var _goods_by_id: Dictionary = {}
var _species_by_id: Dictionary = {}
var _actions_by_id: Dictionary = {}
var _terrains_by_id: Dictionary = {}


## Clears per-world state when reconnecting to a fresh backend generation.
## UI-local state (selected agent id, camera) intentionally survives.
func reset_world() -> void:
	map_layers = {}
	frame = {}
	inspection = {}
	ledger = {}
	wealth = []


func set_catalog(cat: Dictionary) -> void:
	catalog = cat
	_goods_by_id.clear()
	_species_by_id.clear()
	_actions_by_id.clear()
	_terrains_by_id.clear()
	for g in cat.get("goods", []):
		_goods_by_id[int(g.get("id", -1))] = g
	for s in cat.get("species", []):
		_species_by_id[int(s.get("id", -1))] = s
	for a in cat.get("actions", []):
		_actions_by_id[int(a.get("id", -1))] = a
	for t in cat.get("terrains", []):
		_terrains_by_id[int(t.get("id", -1))] = t


func action_label(action_id: int) -> String:
	if _actions_by_id.has(action_id):
		return str(_actions_by_id[action_id].get("label", "Action %d" % action_id))
	return "Action %d" % action_id


func action_color(action_id: int) -> Color:
	if _actions_by_id.has(action_id):
		return Color.html(str(_actions_by_id[action_id].get("color", "#e5c985")))
	return Color.html("#e5c985")


func good_def(good_id: int) -> Dictionary:
	return _goods_by_id.get(good_id, {})


## Resolves known wildlife species or the catalog's explicit fallback (#100).
func species_display(species_id: int) -> Dictionary:
	if _species_by_id.has(species_id):
		return _species_by_id[species_id]
	var fb: Dictionary = catalog.get("unknown_species_fallback", {})
	return {
		"id": species_id,
		"name": str(fb.get("name", "Unknown Beast")),
		"fallback_color": str(fb.get("fallback_color", "#d066e0")),
		"fallback_shape": str(fb.get("fallback_shape", "diamond")),
		"glyph": str(fb.get("glyph", "")),
	}


func terrain_color(terrain_id: int) -> Color:
	if _terrains_by_id.has(terrain_id):
		return Color.html(str(_terrains_by_id[terrain_id].get("color", "#53754a")))
	return Color.html("#53754a")


## Renders town promotion requirements directly from Catalog rules (#99).
func settlement_tier_summary() -> String:
	var rules: Dictionary = catalog.get("rules", {})
	var tiers: Array = rules.get("settlement_tiers", [])
	var parts: PackedStringArray = []
	for t in tiers:
		parts.append("%s (pop>=%d, homes>=%d, shops>=%d, workshops>=%d)" % [
			str(t.get("name", "")),
			int(t.get("min_population", 0)),
			int(t.get("min_homes", 0)),
			int(t.get("min_shops", 0)),
			int(t.get("min_workshops", 0)),
		])
	return " -> ".join(parts)
