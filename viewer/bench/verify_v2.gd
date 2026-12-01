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

	print(JSON.stringify({"viewer_v2": "passed", "tier_summary": tier_text}))
	quit(0)
