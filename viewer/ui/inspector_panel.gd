extends VBoxContainer

## Displays selected agent vitals, two-stage NEAT family scores, and last_decision.

var _header: Label
var _body: RichTextLabel


func _ready() -> void:
	_header = Label.new()
	_header.text = "Person Inspector"
	add_child(_header)

	_body = RichTextLabel.new()
	_body.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_body.fit_content = false
	add_child(_body)


func render(store: Variant) -> void:
	var info: Dictionary = store.inspection
	if info.is_empty():
		_body.text = "Select an agent on the map or enter an ID."
		return
	var lines := PackedStringArray([
		"Agent #%d (%s)" % [int(info.get("id", 0)), "Alive" if info.get("alive", false) else "Dead"],
		"Action: %s (#%d)" % [str(info.get("action_label", "")), int(info.get("action_id", 0))],
		"Health: %.1f | Hunger: %.1f | Energy: %.1f | Happiness: %.0f%%" % [
			float(info.get("health", 0.0)),
			float(info.get("hunger", 0.0)),
			float(info.get("energy", 0.0)),
			float(info.get("happiness", 0.0)) * 100.0,
		],
		"Coins: %d | Food: %d | Cargo: %d (%s)" % [
			int(info.get("coins", 0)),
			int(info.get("food", 0)),
			int(info.get("cargo", 0)),
			str(info.get("cargo_good", "None")),
		],
		"History: %d meals · %d trades · %d gathers" % [
			int(info.get("meals", 0)),
			int(info.get("trades", 0)),
			int(info.get("gathers", 0)),
		],
		"Aspiration: %s (literacy %.2f, taught %d)" % [
			str(info.get("aspiration", "None")),
			float(info.get("literacy", 0.0)),
			int(info.get("lessons_taught", 0)),
		],
		"Traits: Curious %.2f · Daring %.2f · Cautious %.2f" % [
			float(info.get("trait_curious", 0.0)),
			float(info.get("trait_daring", 0.0)),
			float(info.get("trait_cautious", 0.0)),
		],
		"Guild: %s | Country: %s" % [
			("#%d" % int(info["guild_id"])) if info.get("guild_id", null) != null else "None",
			str(info["country_name"]) if info.get("country_name", null) != null else "Independent",
		],
		"Cultivation: %s · Qi %.1f · Insight %.1f" % [
			str(info.get("qi_realm", "Mortal")),
			float(info.get("qi_stored", 0.0)),
			float(info.get("dao_insight", 0.0)),
		],
		"Directive: %s" % [
			("%d waypoints (expires tick %d)" % [int(info.get("directive_remaining", 0)), int(info.get("directive_expires_tick", 0))])
			if int(info.get("directive_remaining", 0)) > 0 else "Autonomous (left-drag map to direct)"
		],
		"Genome: %d nodes, %d genes" % [
			int(info.get("genome_nodes", 0)),
			int(info.get("genome_genes", 0)),
		],
		"Ground: %s · Speed %.0f%%" % [
			str(info.get("terrain_name", "Unknown")),
			float(info.get("effective_speed_mult", 1.0)) * 100.0,
		],
		"",
		"Stage-1 Family Scores:",
	])
	for pair in info.get("family_scores", []):
		if pair is Array and pair.size() >= 2:
			lines.append("  %s: %.3f" % [str(pair[0]), float(pair[1])])
	var tsensors: Array = info.get("terrain_sensors", [])
	if not tsensors.is_empty():
		lines.append("")
		lines.append("Terrain Awareness Sensors:")
		for pair in tsensors:
			if pair is Array and pair.size() >= 2:
				lines.append("  %s: %.2f" % [str(pair[0]), float(pair[1])])
	var last_dec: Variant = info.get("last_decision", null)
	if last_dec is Dictionary:
		lines.append("")
		lines.append("Last Decision (tick %d): action #%d -> %s" % [
			int(last_dec.get("tick", 0)),
			int(last_dec.get("action", 0)),
			str(last_dec.get("outcome", "pending")),
		])
	_body.text = "\n".join(lines)
