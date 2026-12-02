extends VBoxContainer

## Displays discovered Dao techniques and, in --dev mode, the full hidden Dao table and Qi veins.

var _body: RichTextLabel


func _ready() -> void:
	var header := Label.new()
	header.text = "Qi & Dao Discovery"
	add_child(header)

	_body = RichTextLabel.new()
	_body.size_flags_vertical = Control.SIZE_EXPAND_FILL
	add_child(_body)


func render(store: Variant) -> void:
	if _body == null:
		return
	var data: Dictionary = store.dao_table
	if data.is_empty():
		_body.text = "Waiting for Dao table..."
		return

	var dev_mode := bool(data.get("dev", false))
	var techniques: Array = data.get("techniques", [])
	var lines := PackedStringArray([
		"Mode: %s" % ("DEV (full hidden Dao table)" if dev_mode else "Standard (discovered only)"),
		"",
		"Techniques (%d):" % techniques.size(),
	])
	if techniques.is_empty():
		lines.append("  No Dao techniques discovered yet.")
	else:
		for t in techniques:
			var disc: Variant = t.get("discovered_by", null)
			var disc_label := "hidden" if disc == null else "agent #%d" % int(disc)
			lines.append("  #%d %s [%s] req_qi=%.0f potency=%.2f scrolls=%d (%s)" % [
				int(t.get("id", 0)),
				str(t.get("name", "")),
				str(t.get("element", "")),
				float(t.get("required_qi", 0.0)),
				float(t.get("potency", 1.0)),
				int(t.get("scroll_count", 0)),
				disc_label,
			])

	if dev_mode:
		var veins: Array = data.get("veins", [])
		lines.append("")
		lines.append("Qi Veins (%d):" % veins.size())
		for v in veins:
			lines.append("  Vein #%d (%.0f, %.0f) pool=%.1f/%.1f regen=%.2f" % [
				int(v.get("id", 0)),
				float(v.get("x", 0.0)),
				float(v.get("y", 0.0)),
				float(v.get("qi_pool", 0.0)),
				float(v.get("max_pool", 0.0)),
				float(v.get("regen_rate", 0.0)),
			])
	_body.text = "\n".join(lines)
