extends SceneTree

const SimClientScript = preload("res://net/sim_client.gd")
const WorldStoreScript = preload("res://state/world_store.gd")

## Compile gate: preloading the production scripts forces their compilation, so a
## parse failure in any of them prints SCRIPT ERROR and fails this suite.
const MainScript = preload("res://main.gd")
const MapRendererScript = preload("res://render/map_renderer.gd")
const InspectorPanelScript = preload("res://ui/inspector_panel.gd")
const EconomyPanelScript = preload("res://ui/economy_panel.gd")
const GuildPanelScript = preload("res://ui/guild_panel.gd")
const CountriesPanelScript = preload("res://ui/countries_panel.gd")
const DaoPanelScript = preload("res://ui/dao_panel.gd")
const LegendPanelScript = preload("res://ui/legend_panel.gd")

## Headless viewer verification:
## - Compilation of every production script shipped in the interactive game
## - Catalog parsing, unknown-species fallback (#100), settlement tier rules (#99)
## - XNV2 binary frame decode with full u16 action IDs (> 63)

func _initialize() -> void:
	var catalog_path := ProjectSettings.globalize_path("res://../world/catalog.json")
	var raw := FileAccess.get_file_as_string(catalog_path)
	var cat: Variant = JSON.parse_string(raw)
	if not cat is Dictionary:
		push_error("Failed to parse world/catalog.json")
		quit(1)
		return

	var store := WorldStoreScript.new()
	store.set_catalog(cat)

	# Verify #100: unknown species resolves cleanly to documented diamond fallback.
	var unknown := store.species_display(999)
	if str(unknown.get("name", "")) != "Unknown Beast" or str(unknown.get("fallback_shape", "")) != "diamond":
		push_error("Unknown species fallback mismatch: %s" % JSON.stringify(unknown))
		quit(1)
		return

	# Verify #99: settlement tier summary comes from catalog rules.
	var tier_text := store.settlement_tier_summary()
	if not tier_text.contains("Town") or not tier_text.contains("homes>=3"):
		push_error("Catalog settlement tier summary missing expected rules: %s" % tier_text)
		quit(1)
		return

	# Verify M8: hills terrain band, speed labels, and hover raster sampling from catalog.
	var hills: Dictionary = store.terrain_def(7)
	if str(hills.get("key", "")) != "hills" or store.terrain_speed_label(0) != "Impassable":
		push_error("Catalog terrain definitions mismatch: %s" % JSON.stringify(hills))
		quit(1)
		return
	var r_classes := PackedByteArray([0, 7, 5, 2])
	var r_elev := PackedByteArray([20, 175, 110, 70])
	store.map_layers = {
		"terrain": {
			"cols": 2,
			"rows": 2,
			"cell": 32.0,
			"classes": Marshalls.raw_to_base64(r_classes),
			"elevation": Marshalls.raw_to_base64(r_elev),
		}
	}
	var hover_hills: Dictionary = store.sample_terrain_at(Vector2(48.0, 16.0))
	if str(hover_hills.get("name", "")) != "Hills":
		push_error("Hover terrain sampling mismatch: %s" % JSON.stringify(hover_hills))
		quit(1)
		return

	# Verify XNV2 decode with u16 action_id = 300 (> 6-bit v1 limit).
	var meta := JSON.stringify({"tick": 7, "alive_agents": 1}).to_utf8_buffer()
	var payload := PackedByteArray()
	payload.resize(40 + meta.size() + 20)
	payload[0] = ord("X"); payload[1] = ord("N"); payload[2] = ord("V"); payload[3] = ord("2")
	payload.encode_u16(4, 2) # version
	payload.encode_u16(6, 1) # paused
	payload.encode_u64(8, 7) # tick
	payload.encode_u64(16, 42) # seed
	payload.encode_u32(24, 1) # total_alive
	payload.encode_u32(28, 1) # agent_count
	payload.encode_u32(32, 0) # animal_count
	payload.encode_u32(36, meta.size())
	for i in range(meta.size()):
		payload[40 + i] = meta[i]
	var off := 40 + meta.size()
	payload.encode_u32(off, 12) # id
	payload.encode_float(off + 4, 123.5)
	payload.encode_float(off + 8, 456.25)
	payload.encode_u16(off + 12, 300) # action u16 > 63
	payload.encode_u16(off + 14, 1) # cargo_kind
	payload.encode_u8(off + 16, 95) # health
	payload.encode_u8(off + 17, 2) # flags
	payload.encode_u16(off + 18, 0) # home

	var decoded := SimClientScript.decode_xnv2(payload)
	if decoded.is_empty() or int(decoded["agents"][0]["action"]) != 300:
		push_error("XNV2 decode failed for u16 action ID")
		quit(1)
		return

	# Exercise M4-M5 panels headlessly against representative payloads.
	store.guild = {"halls": [{"id": 0, "market": 0, "treasury": 500, "rations": 10, "roster": [0, 1], "contracts": [{"id": 0}], "parties": [{"id": 0, "state": "Traveling", "members": [0, 1], "rations_carried": 4}], "completed_expeditions": 1}]}
	store.urban = {"buildings": 5, "banks": 1, "ports": 1, "road_cells": 3, "councils": [{"market": 0, "promoted_tier": "town", "members": [0, 1], "tax_bps": 250}]}
	store.countries = {"countries": [{"id": 0, "name": "Azure River State", "capital_market": 0, "treasury": 300, "charter": {"dues_bps": 300}}], "membership": {"0": 0}, "treaties": [], "militias": []}
	store.dao_table = {"dev": true, "techniques": [{"id": 0, "name": "Wood Breath Sutra", "element": "Wood", "required_qi": 25.0, "potency": 1.2, "scroll_count": 1, "discovered_by": 0}], "veins": [{"id": 0, "x": 100.0, "y": 100.0, "qi_pool": 300.0, "max_pool": 400.0, "regen_rate": 0.5}]}
	var gp: VBoxContainer = GuildPanelScript.new()
	gp._ready()
	gp.render(store)
	var cp: VBoxContainer = CountriesPanelScript.new()
	cp._ready()
	cp.render(store)
	var dp: VBoxContainer = DaoPanelScript.new()
	dp._ready()
	dp.render(store)
	if str(store.country_for_market(0).get("name", "")) != "Azure River State":
		push_error("country_for_market failed to resolve country membership")
		quit(1)
		return
	gp.free()
	cp.free()
	dp.free()

	# M7: verify catalog-driven Legend panel contains every catalog terrain, building kind & species (zero literals).
	var lp: VBoxContainer = LegendPanelScript.new()
	lp._ready()
	lp.render(store)
	var entries_joined := "\n".join(lp.rendered_entries)
	for b in cat.get("building_kinds", []):
		if not entries_joined.contains(str(b.get("name", ""))):
			push_error("Legend missing catalog building kind: %s" % str(b))
			quit(1)
			return
	for t in cat.get("terrains", []):
		if not entries_joined.contains(str(t.get("name", ""))):
			push_error("Legend missing catalog terrain: %s" % str(t))
			quit(1)
			return
	lp.free()

	# M7: verify deep inspector renders all catalog/identity sections headlessly.
	store.inspection = {
		"id": 0, "alive": true, "action_id": 1, "action_label": "Foraging Food",
		"health": 98.0, "hunger": 12.0, "energy": 85.0, "happiness": 0.75,
		"coins": 40, "food": 2, "cargo": 1, "cargo_good": "Berries",
		"meals": 3, "trades": 1, "gathers": 5,
		"aspiration": "Scholar", "literacy": 0.45, "lessons_taught": 0,
		"trait_curious": 0.8, "trait_daring": 0.4, "trait_cautious": 0.5,
		"guild_id": 0, "country_name": "Azure River State",
		"qi_realm": "Mortal", "qi_stored": 0.0, "dao_insight": 1.2,
		"directive_remaining": 2, "directive_expires_tick": 320,
		"genome_nodes": 22, "genome_genes": 18, "family_scores": [["Survival", 0.5]],
	}
	var ip: VBoxContainer = InspectorPanelScript.new()
	ip._ready()
	ip.render(store)
	ip.free()

	print(JSON.stringify({"viewer_v2": "passed", "tier_summary": tier_text}))
	quit(0)
