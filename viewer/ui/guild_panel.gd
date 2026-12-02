extends VBoxContainer

## Displays Adventurer Guild halls, roster, contracts, rations, active parties (#60),
## and urban infrastructure summary (buildings, banks, councils, ports, roads).

var _body: RichTextLabel


func _ready() -> void:
	var header := Label.new()
	header.text = "Adventurer Guild & Urban"
	add_child(header)

	_body = RichTextLabel.new()
	_body.size_flags_vertical = Control.SIZE_EXPAND_FILL
	add_child(_body)


func render(store: Variant) -> void:
	if _body == null:
		return
	var lines := PackedStringArray()
	var urban: Dictionary = store.urban
	if not urban.is_empty():
		lines.append("Urban: buildings=%d  banks=%d  ports=%d  roads=%d" % [
			int(urban.get("buildings", 0)),
			int(urban.get("banks", 0)),
			int(urban.get("ports", 0)),
			int(urban.get("road_cells", 0)),
		])
		var councils: Array = urban.get("councils", [])
		for c in councils:
			var members: Array = c.get("members", [])
			lines.append("  Council m%d [%s] members=%d tax=%dbps" % [
				int(c.get("market", 0)),
				str(c.get("promoted_tier", "")),
				members.size(),
				int(c.get("tax_bps", 0)),
			])
		lines.append("")

	var guild_data: Dictionary = store.guild
	var halls: Array = guild_data.get("halls", [])
	if halls.is_empty():
		lines.append("Adventurer Guild: no hall founded yet.")
	else:
		lines.append("Adventurer Guild Halls:")
		for h in halls:
			var roster: Array = h.get("roster", [])
			var contracts: Array = h.get("contracts", [])
			var parties: Array = h.get("parties", [])
			lines.append("  Hall #%d (market %d) treasury=%d rations=%d herbs=%d stones=%d" % [
				int(h.get("id", 0)),
				int(h.get("market", 0)),
				int(h.get("treasury", 0)),
				int(h.get("rations", 0)),
				int(h.get("spirit_herbs", 0)),
				int(h.get("spirit_stones", 0)),
			])
			lines.append("    roster=%d  contracts=%d  parties=%d  completed=%d" % [
				roster.size(),
				contracts.size(),
				parties.size(),
				int(h.get("completed_expeditions", 0)),
			])
			for p in parties:
				var p_members: Array = p.get("members", [])
				lines.append("    Party #%d [%s] size=%d rations=%d" % [
					int(p.get("id", 0)),
					str(p.get("state", "")),
					p_members.size(),
					int(p.get("rations_carried", 0)),
				])
	_body.text = "\n".join(lines)
