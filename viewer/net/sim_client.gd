extends RefCounted

## Lane 1/2/3 TCP transport and binary XNV2 decoder for NEAT Xianxia v2.

signal connected_to_server
signal disconnected_from_server
signal catalog_received(catalog: Dictionary)
signal map_layers_received(layers: Dictionary)
signal frame_received(frame: Dictionary)
signal control_received(reply: Dictionary)

const MAX_FRAME_BYTES := 8 * 1024 * 1024
const AGENT_RECORD_BYTES := 20
const ANIMAL_RECORD_BYTES := 20

var tcp := StreamPeerTCP.new()
var incoming := PackedByteArray()
var is_connected := false
var port := 41234
var host := "127.0.0.1"


func connect_to(target_host: String, target_port: int) -> void:
	host = target_host
	port = target_port
	if tcp != null and tcp.get_status() == StreamPeerTCP.STATUS_CONNECTED:
		tcp.disconnect_from_host()
	incoming.clear()
	is_connected = false
	tcp = StreamPeerTCP.new()
	tcp.connect_to_host(host, port)


func send_command(cmd: Dictionary) -> void:
	if not is_connected:
		return
	var body := JSON.stringify(cmd).to_utf8_buffer()
	var header := PackedByteArray()
	header.resize(4)
	header.encode_u32(0, body.size())
	tcp.put_data(header)
	tcp.put_data(body)


func poll() -> void:
	tcp.poll()
	var st := tcp.get_status()
	if st == StreamPeerTCP.STATUS_CONNECTED:
		if not is_connected:
			is_connected = true
			connected_to_server.emit()
		var avail := tcp.get_available_bytes()
		if avail > 0:
			var res := tcp.get_partial_data(avail)
			if res[0] == OK and res[1] is PackedByteArray:
				incoming.append_array(res[1])
				_drain_frames()
	elif st == StreamPeerTCP.STATUS_ERROR or st == StreamPeerTCP.STATUS_NONE:
		if is_connected:
			is_connected = false
			disconnected_from_server.emit()


func _drain_frames() -> void:
	while incoming.size() >= 4:
		var length := incoming.decode_u32(0)
		if length > MAX_FRAME_BYTES:
			incoming.clear()
			return
		if incoming.size() < 4 + length:
			return
		var payload := incoming.slice(4, 4 + length)
		incoming = incoming.slice(4 + length)
		_dispatch_payload(payload)


func _dispatch_payload(payload: PackedByteArray) -> void:
	if payload.size() < 4:
		return
	var magic := payload.slice(0, 4).get_string_from_ascii()
	if magic == "XNC2":
		var parsed: Variant = JSON.parse_string(payload.slice(4).get_string_from_utf8())
		if parsed is Dictionary:
			var kind := str(parsed.get("kind", ""))
			if kind == "catalog" and parsed.has("catalog"):
				catalog_received.emit(parsed["catalog"])
			elif kind == "map_layers" and parsed.has("map_layers"):
				map_layers_received.emit(parsed["map_layers"])
			control_received.emit(parsed)
	elif magic == "XNV2":
		var frame := decode_xnv2(payload)
		if not frame.is_empty():
			frame_received.emit(frame)


static func decode_xnv2(payload: PackedByteArray) -> Dictionary:
	if payload.size() < 36:
		return {}
	var version := payload.decode_u16(4)
	var flags := payload.decode_u16(6)
	var tick := payload.decode_u64(8)
	var seed := payload.decode_u64(16)
	var total_alive := payload.decode_u32(24)
	var agent_count := payload.decode_u32(28)
	var animal_count := payload.decode_u32(32)
	if payload.size() < 40:
		return {}
	# Header is 4+2+2+8+8+4+4+4+4 = 40 bytes? Let's match sim-wire exact layout:
	# 0..4 magic, 4..6 ver, 6..8 flags, 8..16 tick, 16..24 seed,
	# 24..28 alive, 28..32 agent_count, 32..36 animal_count, 36..40 meta_len.
	var meta_len := payload.decode_u32(36)
	var meta_end := 40 + meta_len
	if payload.size() < meta_end:
		return {}
	var meta: Variant = JSON.parse_string(payload.slice(40, meta_end).get_string_from_utf8())
	if not meta is Dictionary:
		meta = {}

	var agents: Array = []
	var pos := meta_end
	for _i in range(agent_count):
		if pos + AGENT_RECORD_BYTES > payload.size():
			break
		agents.append({
			"id": payload.decode_u32(pos),
			"x": payload.decode_float(pos + 4),
			"y": payload.decode_float(pos + 8),
			"action": payload.decode_u16(pos + 12),
			"cargo_kind": payload.decode_u16(pos + 14),
			"health": payload.decode_u8(pos + 16),
			"flags": payload.decode_u8(pos + 17),
			"home": payload.decode_u16(pos + 18),
		})
		pos += AGENT_RECORD_BYTES

	var animals: Array = []
	for _i in range(animal_count):
		if pos + ANIMAL_RECORD_BYTES > payload.size():
			break
		animals.append({
			"id": payload.decode_u32(pos),
			"x": payload.decode_float(pos + 4),
			"y": payload.decode_float(pos + 8),
			"species": payload.decode_u16(pos + 12),
			"action": payload.decode_u16(pos + 14),
			"health": payload.decode_u8(pos + 16),
			"flags": payload.decode_u8(pos + 17),
			"heading": float(payload.decode_u16(pos + 18)) / 65535.0 * TAU,
		})
		pos += ANIMAL_RECORD_BYTES

	return {
		"version": version,
		"paused": (flags & 1) != 0,
		"tick": tick,
		"seed": seed,
		"total_alive": total_alive,
		"meta": meta,
		"agents": agents,
		"animals": animals,
	}
