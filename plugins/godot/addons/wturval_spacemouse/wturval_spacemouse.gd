@tool
extends EditorPlugin

const PACKET_MAGIC := "WTV1"
const PACKET_SIZE := 28
const DEFAULT_PORT := 38414
const WATCHDOG_TIMEOUT_MS := 150

enum NavMode { OBJECT, FLY }

var _udp := PacketPeerUDP.new()
var _listening := false
var _logged_first_packet := false
var _nav_mode: NavMode = NavMode.OBJECT
var _lock_horizon := false
var _move_speed := 1.6
var _rotate_speed := 5.0
var _zoom_speed := 3.5
var _orbit_distance := 5.0

var _pivot := Vector3.ZERO
var _has_pivot := false
var _last_selected_id := 0

var _axes := PackedFloat32Array([0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
var _last_packet_ms := 0

var _mode_btn: Button
var _horizon_btn: Button


func _enter_tree() -> void:
	_start_udp(DEFAULT_PORT)

	_mode_btn = Button.new()
	_mode_btn.flat = true
	_mode_btn.tooltip_text = "Toggle WturVal SpaceMouse mode (Object / Fly)"
	_mode_btn.pressed.connect(_on_toggle_mode)
	_update_mode_button()
	add_control_to_container(CONTAINER_SPATIAL_EDITOR_MENU, _mode_btn)

	_horizon_btn = Button.new()
	_horizon_btn.flat = true
	_horizon_btn.toggle_mode = true
	_horizon_btn.button_pressed = _lock_horizon
	_horizon_btn.text = "Horizon"
	_horizon_btn.tooltip_text = "Lock camera horizon (disable roll)"
	_horizon_btn.toggled.connect(_on_toggle_horizon)
	add_control_to_container(CONTAINER_SPATIAL_EDITOR_MENU, _horizon_btn)


func _exit_tree() -> void:
	if _mode_btn:
		remove_control_from_container(CONTAINER_SPATIAL_EDITOR_MENU, _mode_btn)
		_mode_btn.queue_free()
	if _horizon_btn:
		remove_control_from_container(CONTAINER_SPATIAL_EDITOR_MENU, _horizon_btn)
		_horizon_btn.queue_free()
	if _listening:
		_udp.close()
		_listening = false


func _start_udp(port: int) -> void:
	var err := _udp.bind(port, "127.0.0.1")
	_listening = (err == OK)
	if _listening:
		print("[WturVal] Listening on UDP 127.0.0.1:%d" % port)
	else:
		push_warning("[WturVal] Failed to bind UDP 127.0.0.1:%d (err=%d)" % [port, err])


func _on_toggle_mode() -> void:
	_nav_mode = NavMode.FLY if _nav_mode == NavMode.OBJECT else NavMode.OBJECT
	_update_mode_button()


func _on_toggle_horizon(pressed: bool) -> void:
	_lock_horizon = pressed


func _update_mode_button() -> void:
	if _mode_btn:
		_mode_btn.text = "SM: Object" if _nav_mode == NavMode.OBJECT else "SM: Fly"


func _process(delta: float) -> void:
	if not Engine.is_editor_hint() or not _listening:
		return

	_poll_packets()

	if Input.get_mouse_button_mask() != 0:
		return

	var tx := _axes[0]
	var ty := _axes[1]
	var tz := _axes[2]
	var rx := _axes[3]
	var ry := _axes[4]
	var rz := _axes[5]

	if absf(tx) < 1e-5 and absf(ty) < 1e-5 and absf(tz) < 1e-5 and absf(rx) < 1e-5 and absf(ry) < 1e-5 and absf(rz) < 1e-5:
		return

	var viewport := EditorInterface.get_editor_viewport_3d(0)
	if viewport == null:
		return
	var camera := viewport.get_camera_3d()
	if camera == null:
		return

	var dt := clampf(delta, 0.001, 0.05)
	if _nav_mode == NavMode.FLY:
		_apply_fly(camera, tx, ty, tz, rx, ry, rz, dt)
	else:
		_apply_object(camera, tx, ty, tz, rx, ry, rz, dt)


func _poll_packets() -> void:
	var now_ms := Time.get_ticks_msec()
	var got_packet := false

	while _udp.get_available_packet_count() > 0:
		var pkt := _udp.get_packet()
		if pkt.size() != PACKET_SIZE:
			continue
		if pkt.slice(0, 4).get_string_from_ascii() != PACKET_MAGIC:
			continue
		for i in range(6):
			_axes[i] = pkt.decode_float(4 + i * 4)
		got_packet = true

	if got_packet:
		_last_packet_ms = now_ms
		if not _logged_first_packet:
			_logged_first_packet = true
			print("[WturVal] Receiving 6DoF packets from wturval-daemon")
	elif now_ms - _last_packet_ms > WATCHDOG_TIMEOUT_MS:
		for i in range(6):
			_axes[i] = 0.0


func _compute_rot_quat(camera: Camera3D, rx: float, ry: float, rz: float, dt: float, mode_sign: float) -> Quaternion:
	var right := camera.global_basis.x.normalized()
	var up := camera.global_basis.y.normalized()
	var back := camera.global_basis.z.normalized()
	var yaw_axis := Vector3.UP if _lock_horizon else up

	# OBJECT mode (mode_sign = +1.0): wx = -rx, wy = +rz, wz = -ry.
	var wx := (-rx) * mode_sign
	var wy := rz * mode_sign
	var wz := 0.0 if _lock_horizon else (-ry) * mode_sign

	var omega := right * wx + yaw_axis * wy + back * wz
	var mag := omega.length()
	if mag < 1e-6:
		return Quaternion.IDENTITY
	return Quaternion(omega / mag, mag * _rotate_speed * dt)


func _resolve_pivot(camera: Camera3D) -> Vector3:
	var sel := EditorInterface.get_selection()
	if sel != null:
		for node in sel.get_selected_nodes():
			if node is Node3D:
				var nid := node.get_instance_id()
				if nid != _last_selected_id or not _has_pivot:
					_last_selected_id = nid
					_pivot = (node as Node3D).global_position
					_has_pivot = true
				return _pivot
	_last_selected_id = 0
	if not _has_pivot:
		var forward := -camera.global_basis.z.normalized()
		_pivot = camera.global_position + forward * _orbit_distance
		_has_pivot = true
	return _pivot


func _apply_object(camera: Camera3D, tx: float, ty: float, tz: float, rx: float, ry: float, rz: float, dt: float) -> void:
	var pivot := _resolve_pivot(camera)
	var cam_tx := camera.global_transform
	var offset := cam_tx.origin - pivot
	_orbit_distance = clampf(offset.length(), 0.1, 5000.0)

	var pan := (-cam_tx.basis.x * tx + cam_tx.basis.y * tz) * (_orbit_distance * _move_speed * dt)
	pivot += pan
	_pivot = pivot

	# Pulling puck toward you (ty > 0) zooms in cleanly in OBJECT mode.
	var zoom_scale := exp(-ty * _zoom_speed * dt)
	offset *= zoom_scale
	if offset.length() < 0.05:
		offset = offset.normalized() * 0.05
	elif offset.length() > 5000.0:
		offset = offset.normalized() * 5000.0
	_orbit_distance = offset.length()

	var q := _compute_rot_quat(camera, rx, ry, rz, dt, 1.0)
	var rot_basis := Basis(q)
	cam_tx.basis = (rot_basis * cam_tx.basis).orthonormalized()
	cam_tx.origin = pivot + rot_basis * offset
	camera.global_transform = cam_tx


func _apply_fly(camera: Camera3D, tx: float, ty: float, tz: float, rx: float, ry: float, rz: float, dt: float) -> void:
	var cam_tx := camera.global_transform
	var move := (cam_tx.basis.x * tx + cam_tx.basis.y * tz + cam_tx.basis.z * ty) * (_orbit_distance * _move_speed * dt)
	cam_tx.origin += move
	_pivot += move
	var q := _compute_rot_quat(camera, rx, ry, rz, dt, -1.0)
	cam_tx.basis = (Basis(q) * cam_tx.basis).orthonormalized()
	camera.global_transform = cam_tx
