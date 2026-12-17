@tool
extends EditorPlugin

const PACKET_MAGIC := "WTV1"
const PACKET_SIZE := 28
const DEFAULT_PORT := 38412
const WATCHDOG_TIMEOUT_MS := 150

enum NavMode { ORBIT, FLY }

var _udp := PacketPeerUDP.new()
var _listening := false
var _nav_mode: NavMode = NavMode.ORBIT
var _lock_horizon := true
var _move_speed := 1.0
var _rotate_speed := 2.2
var _zoom_speed := 1.8
var _orbit_distance := 5.0

var _axes := PackedFloat32Array([0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
var _last_packet_ms := 0

var _mode_btn: Button
var _horizon_btn: Button


func _enter_tree() -> void:
	_start_udp(DEFAULT_PORT)

	_mode_btn = Button.new()
	_mode_btn.flat = true
	_mode_btn.tooltip_text = "Toggle WturVal SpaceMouse mode (Orbit / Fly)"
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
	if not _listening:
		push_warning("WturVal SpaceMouse: failed to bind UDP 127.0.0.1:%d (err=%d)" % [port, err])


func _on_toggle_mode() -> void:
	_nav_mode = NavMode.FLY if _nav_mode == NavMode.ORBIT else NavMode.ORBIT
	_update_mode_button()


func _on_toggle_horizon(pressed: bool) -> void:
	_lock_horizon = pressed


func _update_mode_button() -> void:
	if _mode_btn:
		_mode_btn.text = "SM: Orbit" if _nav_mode == NavMode.ORBIT else "SM: Fly"


func _process(delta: float) -> void:
	if not Engine.is_editor_hint() or not _listening:
		return

	_poll_packets()

	# Skip while the user manipulates the viewport with mouse buttons to avoid fighting Godot's camera state.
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
		_apply_orbit(camera, tx, ty, tz, rx, ry, rz, dt)


func _poll_packets() -> void:
	var now_ms := Time.get_ticks_msec()
	var got_packet := false

	while _udp.get_available_packet_count() > 0:
		var pkt := _udp.get_packet()
		if pkt.size() != PACKET_SIZE:
			continue
		if pkt.slice(0, 4).get_string_from_ascii() != PACKET_MAGIC:
			continue
		var sp := StreamPeerBuffer.new()
		sp.big_endian = false
		sp.data_array = pkt.slice(4, PACKET_SIZE)
		for i in range(6):
			_axes[i] = sp.get_float()
		got_packet = true

	if got_packet:
		_last_packet_ms = now_ms
	elif now_ms - _last_packet_ms > WATCHDOG_TIMEOUT_MS:
		for i in range(6):
			_axes[i] = 0.0


func _build_rot_basis(camera: Camera3D, rx: float, ry: float, rz: float, dt: float) -> Basis:
	var rot := Basis.IDENTITY
	var step := _rotate_speed * dt
	if absf(rz) > 1e-5:
		var yaw_axis := Vector3.UP if _lock_horizon else camera.global_basis.y
		rot = Basis(yaw_axis.normalized(), -rz * step) * rot
	if absf(rx) > 1e-5:
		rot = Basis(camera.global_basis.x.normalized(), rx * step) * rot
	if not _lock_horizon and absf(ry) > 1e-5:
		rot = Basis(camera.global_basis.z.normalized(), -ry * step) * rot
	return rot


func _selected_pivot(camera: Camera3D) -> Vector3:
	var sel := EditorInterface.get_selection()
	if sel != null:
		for node in sel.get_selected_nodes():
			if node is Node3D:
				return (node as Node3D).global_position
	var forward := -camera.global_basis.z.normalized()
	return camera.global_position + forward * _orbit_distance


func _apply_orbit(camera: Camera3D, tx: float, ty: float, tz: float, rx: float, ry: float, rz: float, dt: float) -> void:
	var pivot := _selected_pivot(camera)
	var offset := camera.global_position - pivot
	_orbit_distance = clampf(offset.length(), 0.1, 5000.0)

	var pan := (camera.global_basis.x * tx + camera.global_basis.y * tz) * (_orbit_distance * 0.45 * _move_speed * dt)
	pivot += pan

	var zoom_scale := exp(-ty * _zoom_speed * dt)
	offset *= zoom_scale
	if offset.length() < 0.05:
		offset = offset.normalized() * 0.05
	elif offset.length() > 5000.0:
		offset = offset.normalized() * 5000.0
	_orbit_distance = offset.length()

	var rot := _build_rot_basis(camera, rx, ry, rz, dt)
	camera.global_basis = (rot * camera.global_basis).orthonormalized()
	camera.global_position = pivot + rot * offset


func _apply_fly(camera: Camera3D, tx: float, ty: float, tz: float, rx: float, ry: float, rz: float, dt: float) -> void:
	var move := (camera.global_basis.x * tx + camera.global_basis.y * tz + camera.global_basis.z * (-ty)) * (_orbit_distance * 0.45 * _move_speed * dt)
	camera.global_position += move
	var rot := _build_rot_basis(camera, rx, ry, rz, dt)
	camera.global_basis = (rot * camera.global_basis).orthonormalized()
