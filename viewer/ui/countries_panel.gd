extends VBoxContainer

## Displays Countries, settlement membership, pairwise treaties, and active militias (#62).

var _body: RichTextLabel


func _ready() -> void:
	var header := Label.new()
	header.text = "Countries, Diplomacy & Militia"
	add_child(header)

	_body = RichTextLabel.new()
	_body.size_flags_vertical = Control.SIZE_EXPAND_FILL
	add_child(_body)


func render(store: Variant) -> void:
	if _body == null:
		return
	var data: Dictionary = store.countries
	if data.is_empty():
		_body.text = "Waiting for country data..."
		return

	var lines := PackedStringArray(["Countries:"])
	var list: Array = data.get("countries", [])
	var membership: Dictionary = data.get("membership", {})
	if list.is_empty():
		lines.append("  All settlements are independent.")
	else:
		for c in list:
			var cid := int(c.get("id", 0))
			var members := PackedStringArray()
			for m_key in membership.keys():
				if int(membership[m_key]) == cid:
					members.append("m" + str(m_key))
			var charter: Dictionary = c.get("charter", {})
			lines.append("  #%d %s (capital m%d)" % [
				cid,
				str(c.get("name", "")),
				int(c.get("capital_market", 0)),
			])
			lines.append("    treasury=%d  dues=%dbps  members=[%s]" % [
				int(c.get("treasury", 0)),
				int(charter.get("dues_bps", 0)),
				", ".join(members),
			])

	var treaties: Array = data.get("treaties", [])
	lines.append("")
	lines.append("Treaties (%d):" % treaties.size())
	for t in treaties:
		lines.append("  C%d <-> C%d  %s (tick %d, active=%s)" % [
			int(t.get("a", 0)),
			int(t.get("b", 0)),
			str(t.get("kind", "")),
			int(t.get("signed_tick", 0)),
			str(t.get("active", true)),
		])

	var militias: Array = data.get("militias", [])
	lines.append("")
	lines.append("Militias (%d):" % militias.size())
	for m in militias:
		var m_members: Array = m.get("members", [])
		lines.append("  C%d %s active=%s members=%d escrow=%d rations=%d rem=%d" % [
			int(m.get("country", 0)),
			str(m.get("duty", "")),
			str(m.get("active", false)),
			m_members.size(),
			int(m.get("wage_escrow", 0)),
			int(m.get("rations", 0)),
			int(m.get("ticks_remaining", 0)),
		])
	_body.text = "\n".join(lines)
