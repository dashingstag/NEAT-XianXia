extends VBoxContainer

## Displays catalog-driven settlement tiers (#99), market stocks, and on-demand Ledger/Wealth.

var _body: RichTextLabel


func _ready() -> void:
	var header := Label.new()
	header.text = "Economy & Settlements"
	add_child(header)

	_body = RichTextLabel.new()
	_body.size_flags_vertical = Control.SIZE_EXPAND_FILL
	add_child(_body)


func render(store: Variant) -> void:
	var meta: Dictionary = store.frame.get("meta", {})
	var lines := PackedStringArray([
		"Promotion rules: " + store.settlement_tier_summary(),
		"",
		"Markets:",
	])
	for m in meta.get("markets", []):
		lines.append("  %s [%s] pop=%d coins=%d shelters=%d sales=%d" % [
			str(m.get("name", "")),
			str(m.get("tier_name", "")),
			int(m.get("population", 0)),
			int(m.get("coins", 0)),
			int(m.get("shelters", 0)),
			int(m.get("sales_count", 0)),
		])
	if not store.ledger.is_empty():
		lines.append("")
		lines.append("Ledger coin_error=%d" % int(store.ledger.get("coin_error", 0)))
		for g in store.ledger.get("goods", []):
			lines.append("  %s: stock=%d consumed=%d err=%d" % [
				str(g.get("product", "")),
				int(g.get("stock", 0)),
				int(g.get("consumed", 0)),
				int(g.get("error", 0)),
			])
	_body.text = "\n".join(lines)
