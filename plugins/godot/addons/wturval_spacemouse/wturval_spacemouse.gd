@tool
extends EditorPlugin

const PACKET_MAGIC := "WTV1"
const PACKET_SIZE := 28
const DEFAULT_PORT := 38414
const WATCHDOG_TIMEOUT_MS := 150
const MIN_REF_DIST := 0.5
const MAX_ORBIT_DIST := 5000.0
const ROLL_UNWIND_RATE := 8.0
const NAV_MOUSE_MASK := MOUSE_BUTTON_MASK_RIGHT | MOUSE_BUTTON_MASK_MIDDLE
const NAV_MOUSE_BUTTONS := [
	MOUSE_BUTTON_RIGHT,
	MOUSE_BUTTON_MIDDLE,
	MOUSE_BUTTON_WHEEL_UP,
	MOUSE_BUTTON_WHEEL_DOWN,
]
const NAV_VIEW_KEYS := [
	KEY_F,
	KEY_O,
	KEY_KP_1,
	KEY_KP_3,
	KEY_KP_5,
	KEY_KP_7,
	KEY_KP_9,
]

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
var _rs_sync_frames := 0

var _axes := PackedFloat32Array([0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
var _last_packet_ms := 0

var _mode_btn: Button
var _horizon_btn: Button


func _enter_tree() -> void:
	# Run after Node3DEditorViewport::_notification(PROCESS) so full 6DoF / roll renders cleanly.
	process_priority = 1000
	_start_udp(DEFAULT_PORT)

	_mode_btn = Button.new()
	_mode_btn.flat = true
	_mode_btn.tooltip_text = "WturVal SpaceMouse v0.3.3 (UDP %d — Waiting)" % DEFAULT_PORT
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
	var vp := EditorInterface.get_editor_viewport_3d(0)
	if vp != null:
		var cam := vp.get_camera_3d()
		if cam != null:
			_set_render_camera_tx(cam, cam.global_transform)
	_owning_camera = false
	_unwinding_roll = false
	_unwind_roll = 0.0
	_release_requested = false
	_rs_sync_frames = 0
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
	return (
		camera.global_position.distance_to(_expected_origin) > 0.01
		or camera.global_basis.z.normalized().dot(_expected_back) < 0.998
	)


func _request_viewport_redraw(viewport: SubViewport) -> void:
	# Keep editor rendering smoothly even when Low Processor Usage Mode is enabled.
	if _mode_btn:
		_mode_btn.queue_redraw()
	var parent := viewport.get_parent()
	if parent is Control:
		(parent as Control).queue_redraw()


func _set_render_camera_tx(camera: Camera3D, tx: Transform3D) -> void:
	# Flush pending Node3D transform notification first so SceneTree does not overwrite our RID later in the frame.
	camera.force_update_transform()
	RenderingServer.camera_set_transform(camera.get_camera_rid(), tx)


func _godot_level_tx(tx: Transform3D) -> Transform3D:
	var e := tx.basis.get_euler()
	return Transform3D(Basis.from_euler(Vector3(e.x, e.y, 0.0)).orthonormalized(), tx.origin)


func _input(event: InputEvent) -> void:
	if not _owning_camera or not _is_axes_idle():
		return
	if event is InputEventMouseButton and event.pressed and event.button_index in NAV_MOUSE_BUTTONS:
		_release_requested = true
	elif event is InputEventKey and event.pressed and not event.echo and event.keycode in NAV_VIEW_KEYS:
		_release_requested = true


func _start_roll_unwind(camera: Camera3D) -> void:
	var live_basis := camera.global_basis.orthonormalized()
	var roll := atan2(_cam_tx.basis.x.dot(live_basis.y), _cam_tx.basis.x.dot(live_basis.x))
	_owning_camera = false
	_release_requested = false
	_rs_sync_frames = 0
	if absf(roll) > 0.005:
		_unwind_roll = roll
		_unwinding_roll = true


func _step_roll_unwind(viewport: SubViewport, camera: Camera3D, dt: float) -> void:
	_unwind_roll = lerpf(_unwind_roll, 0.0, 1.0 - exp(-ROLL_UNWIND_RATE * dt))
	if absf(_unwind_roll) < 0.002:
		_unwind_roll = 0.0
		_unwinding_roll = false
		_set_render_camera_tx(camera, camera.global_transform)
		_request_viewport_redraw(viewport)
		return
	var live_tx := camera.global_transform
	var rolled := Transform3D((live_tx.basis * Basis(Vector3.BACK, _unwind_roll)).orthonormalized(), live_tx.origin)
	_set_render_camera_tx(camera, rolled)
	_request_viewport_redraw(viewport)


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

	if (Input.get_mouse_button_mask() & NAV_MOUSE_MASK) != 0 or _release_requested:
		if _owning_camera:
			_start_roll_unwind(camera)
		_release_requested = false
		if _unwinding_roll:
			_step_roll_unwind(viewport, camera, dt)
		return

	if _owning_camera and _external_camera_changed(camera):
		_start_roll_unwind(camera)

	if _is_axes_idle():
		if _owning_camera:
			if _rs_sync_frames > 0:
				_set_render_camera_tx(camera, _cam_tx)
				_rs_sync_frames -= 1
			if camera.global_basis.is_equal_approx(_cam_tx.basis):
				_owning_camera = false
		elif _unwinding_roll:
			_step_roll_unwind(viewport, camera, dt)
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

	var godot_tx := _godot_level_tx(_cam_tx)
	camera.global_transform = godot_tx
	_set_render_camera_tx(camera, _cam_tx)
	_rs_sync_frames = 2
	_expected_origin = godot_tx.origin
	_expected_back = godot_tx.basis.z.normalized()
	if not godot_tx.basis.is_equal_approx(_cam_tx.basis):
		_request_viewport_redraw(viewport)


func _begin_camera_ownership(start_tx: Transform3D) -> void:
	_cam_tx = start_tx
	_cam_tx.basis = _cam_tx.basis.orthonormalized()
	var back := _cam_tx.basis.z.normalized()
	var sel_pos := _selected_center()
	if sel_pos.is_finite():
		_view_dist = clampf(_cam_tx.origin.distance_to(sel_pos), MIN_REF_DIST, MAX_ORBIT_DIST)
	else:
		_view_dist = _estimate_scene_distance(_cam_tx.origin, -back)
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
				_mode_btn.tooltip_text = "WturVal SpaceMouse v0.3.3 (UDP %d — Active)" % DEFAULT_PORT
			print("[WturVal] Receiving 6DoF packets from wturval-daemon")
	elif now_ms - _last_packet_ms > WATCHDOG_TIMEOUT_MS:
		for i in range(6):
			_axes[i] = 0.0


func _node_visual_center(node: Node3D) -> Vector3:
	if node is VisualInstance3D:
		var aabb := (node as VisualInstance3D).get_aabb()
		if aabb.size.length_squared() > 1e-6:
			return node.global_transform * aabb.get_center()
	return node.global_position


func _selected_center() -> Vector3:
	var sel := EditorInterface.get_selection()
	if sel == null:
		return Vector3.INF
	var acc := Vector3.ZERO
	var count := 0
	for node in sel.get_selected_nodes():
		if node is Node3D:
			acc += _node_visual_center(node as Node3D)
			count += 1
	if count > 0:
		return acc / float(count)
	return Vector3.INF


func _estimate_scene_distance(eye: Vector3, forward: Vector3) -> float:
	var root := EditorInterface.get_edited_scene_root()
	var best_front := INF
	var best_any := INF
	if root != null:
		var stack: Array[Node] = [root]
		var visited := 0
		while not stack.is_empty() and visited < 256:
			var n: Node = stack.pop_back()
			visited += 1
			if n is Node3D and not (n as Node3D).is_visible_in_tree():
				continue
			if n is VisualInstance3D:
				var c := _node_visual_center(n as Node3D)
				var to_c := c - eye
				var d := to_c.length()
				if d < best_any:
					best_any = d
				if to_c.dot(forward) > 0.0 and d < best_front:
					best_front = d
			for child in n.get_children():
				stack.push_back(child)
	if is_finite(best_front):
		return clampf(best_front, MIN_REF_DIST, MAX_ORBIT_DIST)
	if is_finite(best_any):
		return clampf(best_any, MIN_REF_DIST, MAX_ORBIT_DIST)
	if eye.length() > MIN_REF_DIST:
		return clampf(eye.length(), MIN_REF_DIST, MAX_ORBIT_DIST)
	return 5.0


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
