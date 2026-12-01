extends PanelContainer

var body := RichTextLabel.new()

func _ready() -> void:
	custom_minimum_size = Vector2(300, 140)
	var vbox := VBoxContainer.new()
	var title := Label.new()
	title.text = "Adventurer Guild"
	title.add_theme_font_size_override("font_size", 15)
	vbox.add_child(title)
	body.fit_content = true
	body.scroll_active = false
	body.size_flags_vertical = Control.SIZE_EXPAND_FILL
	vbox.add_child(body)
	add_child(vbox)

func render_guild(payload: Dictionary) -> void:
	var halls: Array = payload.get("halls", [])
	if halls.is_empty():
		body.text = "No Adventurer Guild founded yet."
		return
	var lines: Array[String] = []
	for h in halls:
		var roster: Array = h.get("roster", [])
		var contracts: Array = h.get("contracts", [])
		var parties: Array = h.get("parties", [])
		lines.append("Guild #%s (Market %s) | Treasury %s | Rations %s" % [
			str(h.get("id", 0)),
			str(h.get("market", 0)),
			str(h.get("treasury", 0)),
			str(h.get("rations", 0)),
		])
		lines.append("  Members: %d | Jobs: %d | Parties: %d | Completed: %s" % [
			roster.size(),
			contracts.size(),
			parties.size(),
			str(h.get("completed_expeditions", 0)),
		])
	body.text = "\n".join(lines)
