@tool
extends EditorPlugin

const PACKET_MAGIC := "WTV1"
const PACKET_SIZE := 28
const DEFAULT_PORT := 38414
const WATCHDOG_TIMEOUT_MS := 150
const MIN_REF_DIST := 0.5
const MAX_ORBIT_DIST := 5000.0
const ROLL_UNWIND_RATE := 10.0

enum NavMode { OBJECT, FLY }

var _udp := PacketPeerUDP.new()
var _listening := false
var _logged_first_packet := false
var _nav_mode: NavMode = NavMode.OBJECT
var _lock_horizon := false
var _move_speed := 1.6
var _rotate_speed := 5.0
var _zoom_speed := 3.5

var _owning_camera := false
var _cam_tx := Transform3D.IDENTITY
var _view_loc := Vector3.ZERO
var _view_dist := 5.0
var _expected_origin := Vector3.ZERO
var _expected_back := Vector3.BACK

var _unwinding_roll := false
var _unwind_roll := 0.0
var _release_requested := false

var _axes := PackedFloat32Array([0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
var _last_packet_ms := 0

var _mode_btn: Button
var _horizon_btn: Button


func _enter_tree() -> void:
	# Run after Node3DEditorViewport::_notification(PROCESS) so full 6DoF / roll is not overwritten before render.
	process_priority = 1000
	_start_udp(DEFAULT_PORT)

	_mode_btn = Button.new()
	_mode_btn.flat = true
	_mode_btn.tooltip_text = "WturVal SpaceMouse v0.3.1 (UDP %d — Waiting)" % DEFAULT_PORT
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
	_owning_camera = false
	_unwinding_roll = false
	_unwind_roll = 0.0
	_release_requested = false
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


func _is_axes_idle() -> bool:
	return (
		absf(_axes[0]) < 1e-5
		and absf(_axes[1]) < 1e-5
		and absf(_axes[2]) < 1e-5
		and absf(_axes[3]) < 1e-5
		and absf(_axes[4]) < 1e-5
		and absf(_axes[5]) < 1e-5
	)


func _external_camera_changed(camera: Camera3D) -> bool:
	# Node3DEditorViewport::_sync_cursor_from_transform strips roll but preserves origin and basis.z.
	return (
		camera.global_position.distance_to(_expected_origin) > 0.01
		or camera.global_basis.z.normalized().dot(_expected_back) < 0.998
	)


func _input(event: InputEvent) -> void:
	if not _owning_camera or not _is_axes_idle():
		return
	if event is InputEventMouseButton or (event is InputEventKey and event.pressed and not event.echo):
		_release_requested = true


func _start_roll_unwind(camera: Camera3D) -> void:
	var live_basis := camera.global_basis.orthonormalized()
	var roll := atan2(_cam_tx.basis.x.dot(live_basis.y), _cam_tx.basis.x.dot(live_basis.x))
	_owning_camera = false
	_release_requested = false
	if absf(roll) > 0.005:
		_unwind_roll = roll
		_unwinding_roll = true


func _step_roll_unwind(camera: Camera3D, dt: float) -> void:
	_unwind_roll = lerpf(_unwind_roll, 0.0, 1.0 - exp(-ROLL_UNWIND_RATE * dt))
	if absf(_unwind_roll) < 0.002:
		_unwind_roll = 0.0
		_unwinding_roll = false
		return
	# Apply residual roll only on the rendering RID so View3DController never detects an external move.
	var live_tx := camera.global_transform
	var rolled := Transform3D((live_tx.basis * Basis(Vector3.BACK, _unwind_roll)).orthonormalized(), live_tx.origin)
	RenderingServer.camera_set_transform(camera.get_camera_rid(), rolled)


func _process(delta: float) -> void:
	if not Engine.is_editor_hint() or not _listening:
		return

	var dt := clampf(delta, 0.001, 0.05)
	_poll_packets()

	var viewport := EditorInterface.get_editor_viewport_3d(0)
	if viewport == null:
		return
	var camera := viewport.get_camera_3d()
	if camera == null:
		return

	if Input.get_mouse_button_mask() != 0 or _release_requested:
		if _owning_camera:
			_start_roll_unwind(camera)
		_release_requested = false
		if _unwinding_roll:
			_step_roll_unwind(camera, dt)
		return

	if _owning_camera and _external_camera_changed(camera):
		_start_roll_unwind(camera)

	if _is_axes_idle():
		if _owning_camera:
			if not camera.global_basis.is_equal_approx(_cam_tx.basis):
				camera.global_transform = _cam_tx
			else:
				_owning_camera = false
		elif _unwinding_roll:
			_step_roll_unwind(camera, dt)
		return

	if not _owning_camera:
		var start_tx := camera.global_transform
		if _unwinding_roll:
			start_tx.basis = (start_tx.basis * Basis(Vector3.BACK, _unwind_roll)).orthonormalized()
			_unwinding_roll = false
			_unwind_roll = 0.0
		_begin_camera_ownership(start_tx)

	var tx := _axes[0]
	var ty := _axes[1]
	var tz := _axes[2]
	var rx := _axes[3]
	var ry := _axes[4]
	var rz := _axes[5]

	if _nav_mode == NavMode.FLY:
		_apply_fly(tx, ty, tz, rx, ry, rz, dt)
	else:
		_apply_object(tx, ty, tz, rx, ry, rz, dt)

	camera.global_transform = _cam_tx
	_expected_origin = _cam_tx.origin
	_expected_back = _cam_tx.basis.z.normalized()


func _begin_camera_ownership(start_tx: Transform3D) -> void:
	_cam_tx = start_tx
	_cam_tx.basis = _cam_tx.basis.orthonormalized()
	var back := _cam_tx.basis.z.normalized()
	_view_dist = 5.0
	var sel_pos := _selected_center()
	if sel_pos.is_finite():
		var d := _cam_tx.origin.distance_to(sel_pos)
		if d >= MIN_REF_DIST and d <= MAX_ORBIT_DIST:
			_view_dist = d
	_view_loc = _cam_tx.origin - back * _view_dist
	_expected_origin = _cam_tx.origin
	_expected_back = back
	_owning_camera = true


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
			if _mode_btn:
				_mode_btn.tooltip_text = "WturVal SpaceMouse v0.3.1 (UDP %d — Active)" % DEFAULT_PORT
			print("[WturVal] Receiving 6DoF packets from wturval-daemon")
	elif now_ms - _last_packet_ms > WATCHDOG_TIMEOUT_MS:
		for i in range(6):
			_axes[i] = 0.0


func _selected_center() -> Vector3:
	var sel := EditorInterface.get_selection()
	if sel == null:
		return Vector3.INF
	var acc := Vector3.ZERO
	var count := 0
	for node in sel.get_selected_nodes():
		if node is Node3D:
			acc += (node as Node3D).global_position
			count += 1
	if count > 0:
		return acc / float(count)
	return Vector3.INF


func _compute_next_basis(basis: Basis, rx: float, ry: float, rz: float, dt: float, mode_sign: float) -> Basis:
	if _lock_horizon:
		var forward := -basis.z.normalized()
		var cur_pitch := asin(clampf(forward.y, -1.0, 1.0))
		var cur_yaw := atan2(-basis.x.z, basis.x.x) if absf(forward.y) > 0.999 else atan2(-forward.x, -forward.z)
		var new_pitch := clampf(cur_pitch + (-rx) * mode_sign * _rotate_speed * dt, -1.535, 1.535)
		var new_yaw := cur_yaw + (rz * mode_sign * _rotate_speed * dt)
		return Basis.from_euler(Vector3(new_pitch, new_yaw, 0.0)).orthonormalized()

	var omega := (
		basis.x.normalized() * ((-rx) * mode_sign)
		+ basis.y.normalized() * (rz * mode_sign)
		+ basis.z.normalized() * ((-ry) * mode_sign)
	)
	var mag := omega.length()
	if mag < 1e-6:
		return basis
	var q := Quaternion(omega / mag, mag * _rotate_speed * dt)
	return (Basis(q) * basis).orthonormalized()


func _apply_object(tx: float, ty: float, tz: float, rx: float, ry: float, rz: float, dt: float) -> void:
	var sel_pos := _selected_center()
	var has_obj_pivot := sel_pos.is_finite()
	var pivot := sel_pos if has_obj_pivot else _view_loc

	var old_basis := _cam_tx.basis
	var new_basis := _compute_next_basis(old_basis, rx, ry, rz, dt, 1.0)
	var new_back := new_basis.z.normalized()
	var q_delta := (new_basis * old_basis.transposed()).orthonormalized().get_rotation_quaternion()

	var eye := _cam_tx.origin
	var ref_dist := maxf(eye.distance_to(pivot), MIN_REF_DIST) if has_obj_pivot else maxf(_view_dist, MIN_REF_DIST)
	var pan := (-old_basis.x * tx + old_basis.y * tz) * (ref_dist * _move_speed * dt)
	eye = pivot + q_delta * (eye - pivot) + pan

	var zoom_scale := exp(-ty * _zoom_speed * dt)
	var dolly_delta := ref_dist * (zoom_scale - 1.0)
	eye += new_back * dolly_delta

	_view_dist = (
		clampf(eye.distance_to(pivot), MIN_REF_DIST, MAX_ORBIT_DIST)
		if has_obj_pivot
		else clampf(_view_dist + dolly_delta, MIN_REF_DIST, MAX_ORBIT_DIST)
	)
	_view_loc = eye - new_back * _view_dist
	_cam_tx.basis = new_basis
	_cam_tx.origin = eye


func _apply_fly(tx: float, ty: float, tz: float, rx: float, ry: float, rz: float, dt: float) -> void:
	var b := _cam_tx.basis
	var move := (b.x * tx + b.y * tz + b.z * ty) * (maxf(_view_dist, MIN_REF_DIST) * _move_speed * dt)
	_cam_tx.origin += move
	_cam_tx.basis = _compute_next_basis(b, rx, ry, rz, dt, -1.0)
	_view_loc = _cam_tx.origin - _cam_tx.basis.z.normalized() * _view_dist
