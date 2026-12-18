@tool
extends EditorPlugin

const PACKET_MAGIC := "WTV1"
const PACKET_SIZE := 28
const DEFAULT_PORT := 38414
const WATCHDOG_TIMEOUT_MS := 150
const MIN_REF_DIST := 0.5
const FREE_SPACE_MIN_DIST := 4.0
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
const RETICLE_RINGS := [0.03, 0.065, 0.11]
const RETICLE_DIRS_8 := [
	Vector2(1.0, 0.0),
	Vector2(-1.0, 0.0),
	Vector2(0.0, 1.0),
	Vector2(0.0, -1.0),
	Vector2(0.70710678, 0.70710678),
	Vector2(-0.70710678, 0.70710678),
	Vector2(0.70710678, -0.70710678),
	Vector2(-0.70710678, -0.70710678),
]

enum NavMode { AUTO, OBJECT, FLY }

var _udp := PacketPeerUDP.new()
var _listening := false
var _logged_first_packet := false
var _nav_mode: NavMode = NavMode.AUTO
var _lock_horizon := false
var _move_speed := 1.6
var _rotate_speed := 5.0
var _zoom_speed := 3.5

var _owning_camera := false
var _cam_tx := Transform3D.IDENTITY
var _view_loc := Vector3.ZERO
var _view_dist := 5.0
var _has_view_state := false
var _expected_origin := Vector3.ZERO
var _expected_back := Vector3.BACK

var _unwinding_roll := false
var _unwind_roll := 0.0
var _release_requested := false
var _rs_sync_frames := 0

var _last_sel_key := 0
var _smoothed_obj_pivot := Vector3.ZERO
var _has_smoothed_pivot := false
var _was_idle := true
var _auto_surface_pivot := Vector3.INF
var _auto_pivot_dirty := true
var _last_auto_sel_key := 0
var _last_auto_sel_center := Vector3.INF
var _smoothed_auto_dist := 5.0
var _fly_scale := 6.0
var _was_flying := false
var _trimesh_cache: Dictionary = {}

var _lmb_down_pos := Vector2.ZERO
var _lmb_dragging_box := false
var _lmb_sel_transforms: Dictionary = {}

var _axes := PackedFloat32Array([0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
var _last_packet_ms := 0

var _mode_btn: Button
var _horizon_btn: Button


func _enter_tree() -> void:
	# Run after Node3DEditorViewport::_notification(PROCESS) so full 6DoF / roll renders cleanly.
	process_priority = 1000
	set_input_event_forwarding_always_enabled()
	_start_udp(DEFAULT_PORT)

	_mode_btn = Button.new()
	_mode_btn.flat = true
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
	_has_view_state = false
	_unwinding_roll = false
	_unwind_roll = 0.0
	_release_requested = false
	_rs_sync_frames = 0
	_has_smoothed_pivot = false
	_last_sel_key = 0
	_was_idle = true
	_auto_surface_pivot = Vector3.INF
	_auto_pivot_dirty = true
	_last_auto_sel_key = 0
	_last_auto_sel_center = Vector3.INF
	_smoothed_auto_dist = 5.0
	_fly_scale = 6.0
	_was_flying = false
	_trimesh_cache.clear()
	_lmb_dragging_box = false
	_lmb_sel_transforms.clear()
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
	match _nav_mode:
		NavMode.AUTO:
			_nav_mode = NavMode.OBJECT
		NavMode.OBJECT:
			_nav_mode = NavMode.FLY
		NavMode.FLY:
			_nav_mode = NavMode.AUTO
	_auto_pivot_dirty = true
	_was_flying = false
	_update_mode_button()


func _on_toggle_horizon(pressed: bool) -> void:
	_lock_horizon = pressed


func _update_mode_button() -> void:
	if _mode_btn == null:
		return
	var status := "Active" if _logged_first_packet else "Waiting"
	match _nav_mode:
		NavMode.AUTO:
			_mode_btn.text = "SM: Auto"
			_mode_btn.tooltip_text = "WturVal SpaceMouse v0.3.6 (UDP %d — %s) | Auto: AutoSurface when selected, Fly when unselected" % [DEFAULT_PORT, status]
		NavMode.OBJECT:
			_mode_btn.text = "SM: Object"
			_mode_btn.tooltip_text = "WturVal SpaceMouse v0.3.6 (UDP %d — %s) | Object: always orbit" % [DEFAULT_PORT, status]
		NavMode.FLY:
			_mode_btn.text = "SM: Fly"
			_mode_btn.tooltip_text = "WturVal SpaceMouse v0.3.6 (UDP %d — %s) | Fly: always fly camera" % [DEFAULT_PORT, status]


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
		camera.global_position.distance_to(_expected_origin) > maxf(0.05, _view_dist * 0.005)
		or camera.global_basis.z.normalized().dot(_expected_back) < 0.995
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


func _visual_camera_tx(camera: Camera3D) -> Transform3D:
	if _owning_camera:
		return Transform3D(_cam_tx.basis, camera.global_position)
	if _unwinding_roll:
		var tx := camera.global_transform
		return Transform3D((tx.basis * Basis(Vector3.BACK, _unwind_roll)).orthonormalized(), tx.origin)
	return camera.global_transform


func _current_roll_angle(camera: Camera3D) -> float:
	if _owning_camera:
		var level_basis := _godot_level_tx(_cam_tx).basis
		return atan2(_cam_tx.basis.x.dot(level_basis.y), _cam_tx.basis.x.dot(level_basis.x))
	if _unwinding_roll:
		return _unwind_roll
	return 0.0


func _did_lmb_transforms_change() -> bool:
	for node in _lmb_sel_transforms.keys():
		if is_instance_valid(node) and node is Node3D:
			if not (node as Node3D).global_transform.is_equal_approx(_lmb_sel_transforms[node]):
				return true
	return false


func _node_in_screen_rect(node: Node3D, root: Node, camera: Camera3D, rect: Rect2) -> bool:
	if node is VisualInstance3D:
		var aabb := (node as VisualInstance3D).get_aabb()
		var center := node.global_transform * aabb.get_center()
		if not camera.is_position_behind(center) and rect.has_point(camera.unproject_position(center)):
			return true
		if aabb.size.length_squared() > 1e-6:
			for i in range(8):
				var ep := node.global_transform * aabb.get_endpoint(i)
				if not camera.is_position_behind(ep) and rect.has_point(camera.unproject_position(ep)):
					return true
		return false
	if node != root and (node is Light3D or node is Camera3D or node is Marker3D or node.get_child_count() == 0):
		var p := node.global_position
		return not camera.is_position_behind(p) and rect.has_point(camera.unproject_position(p))
	return false


func _apply_rolled_box_select(camera: Camera3D, visual_tx: Transform3D, rect: Rect2, append: bool, prev_sel: Array[Node]) -> void:
	if not is_instance_valid(camera):
		return
	var root := EditorInterface.get_edited_scene_root()
	if root == null:
		return
	var sel := EditorInterface.get_selection()
	if sel == null:
		return

	var saved_tx := camera.global_transform
	camera.global_transform = visual_tx
	camera.force_update_transform()

	var hits: Array[Node] = []
	var stack: Array[Node] = [root]
	var visited := 0
	while not stack.is_empty() and visited < 512:
		var n: Node = stack.pop_back()
		visited += 1
		if n is Node3D:
			var n3d := n as Node3D
			if not n3d.is_visible_in_tree():
				continue
			if _node_in_screen_rect(n3d, root, camera, rect):
				hits.append(n3d)
		for child in n.get_children():
			stack.push_back(child)

	camera.global_transform = saved_tx
	_set_render_camera_tx(camera, visual_tx if (_owning_camera or _unwinding_roll) else saved_tx)

	sel.clear()
	if append:
		for node in prev_sel:
			if is_instance_valid(node):
				sel.add_node(node)
	for node in hits:
		sel.add_node(node)


func _forward_3d_gui_input(viewport_camera: Camera3D, event: InputEvent) -> int:
	if not (_owning_camera or _unwinding_roll):
		return EditorPlugin.AFTER_GUI_INPUT_PASS
	var vp := EditorInterface.get_editor_viewport_3d(0)
	if vp == null or viewport_camera != vp.get_camera_3d():
		return EditorPlugin.AFTER_GUI_INPUT_PASS

	if event is InputEventMouseButton and event.button_index == MOUSE_BUTTON_LEFT:
		var visual_tx := _visual_camera_tx(viewport_camera)
		viewport_camera.global_transform = visual_tx
		viewport_camera.force_update_transform()
		_rs_sync_frames = 2

		if event.pressed:
			_lmb_down_pos = event.position
			_lmb_dragging_box = false
			_lmb_sel_transforms.clear()
			var sel := EditorInterface.get_selection()
			if sel != null:
				for node in sel.get_selected_nodes():
					if node is Node3D:
						_lmb_sel_transforms[node] = (node as Node3D).global_transform
		else:
			if _lmb_dragging_box and absf(_current_roll_angle(viewport_camera)) > 0.03 and not _did_lmb_transforms_change():
				var rect := Rect2(_lmb_down_pos, Vector2.ZERO).expand(event.position)
				var prev_sel: Array[Node] = []
				var sel := EditorInterface.get_selection()
				if sel != null:
					prev_sel = sel.get_selected_nodes().duplicate()
				call_deferred("_apply_rolled_box_select", viewport_camera, visual_tx, rect, event.shift_pressed, prev_sel)
			_lmb_dragging_box = false
			_lmb_sel_transforms.clear()
	elif event is InputEventMouseMotion and (event.button_mask & MOUSE_BUTTON_MASK_LEFT) != 0:
		viewport_camera.global_transform = _visual_camera_tx(viewport_camera)
		viewport_camera.force_update_transform()
		_rs_sync_frames = 2
		if event.position.distance_to(_lmb_down_pos) > 10.0:
			_lmb_dragging_box = true

	return EditorPlugin.AFTER_GUI_INPUT_PASS


func _input(event: InputEvent) -> void:
	if not _owning_camera or not _is_axes_idle():
		return
	if event is InputEventMouseButton and event.pressed and event.button_index in NAV_MOUSE_BUTTONS:
		_release_requested = true
	elif event is InputEventKey and event.pressed and not event.echo and event.keycode in NAV_VIEW_KEYS:
		_release_requested = true


func _start_roll_unwind(camera: Camera3D) -> void:
	var live_basis := _godot_level_tx(camera.global_transform).basis
	var roll := atan2(_cam_tx.basis.x.dot(live_basis.y), _cam_tx.basis.x.dot(live_basis.x))
	_owning_camera = false
	_has_view_state = false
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
		_has_view_state = false
		_was_idle = true
		_release_requested = false
		if _unwinding_roll:
			_step_roll_unwind(viewport, camera, dt)
		return

	if _is_axes_idle():
		_was_idle = true
		if _owning_camera and _external_camera_changed(camera):
			_start_roll_unwind(camera)
		elif not _owning_camera and _has_view_state and _external_camera_changed(camera):
			_has_view_state = false
		if _owning_camera:
			if _rs_sync_frames > 0:
				_set_render_camera_tx(camera, _cam_tx)
				_rs_sync_frames -= 1
			if _godot_level_tx(_cam_tx).basis.is_equal_approx(_cam_tx.basis):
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

	match _nav_mode:
		NavMode.AUTO:
			_apply_auto(camera, viewport, tx, ty, tz, rx, ry, rz, dt)
		NavMode.FLY:
			_apply_fly(tx, ty, tz, rx, ry, rz, dt)
		NavMode.OBJECT:
			_apply_object(tx, ty, tz, rx, ry, rz, dt)
	_was_idle = false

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
	_has_smoothed_pivot = false
	_last_sel_key = 0
	_was_idle = true
	_auto_surface_pivot = Vector3.INF
	_auto_pivot_dirty = true
	_last_auto_sel_key = 0
	_last_auto_sel_center = Vector3.INF
	_smoothed_auto_dist = 5.0
	_fly_scale = 6.0
	_was_flying = false
	_trimesh_cache.clear()
	var back := _cam_tx.basis.z.normalized()
	var sel_pos: Vector3 = _selection_key_and_center()[1]
	if sel_pos.is_finite():
		_view_dist = clampf(_cam_tx.origin.distance_to(sel_pos), MIN_REF_DIST, MAX_ORBIT_DIST)
	elif not _has_view_state:
		_view_dist = _estimate_scene_distance(_cam_tx.origin, -back)
	_has_view_state = true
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
			_update_mode_button()
			print("[WturVal] Receiving 6DoF packets from wturval-daemon")
	elif now_ms - _last_packet_ms > WATCHDOG_TIMEOUT_MS:
		for i in range(6):
			_axes[i] = 0.0


func _node_visual_center(node: Node3D) -> Vector3:
	if node is VisualInstance3D:
		var aabb := (node as VisualInstance3D).get_aabb()
		if aabb.size.length_squared() > 1e-6:
			return node.global_transform * aabb.get_center()
	var acc := Vector3.ZERO
	var count := 0
	var stack: Array[Node] = [node]
	var visited := 0
	while not stack.is_empty() and visited < 32:
		var n: Node = stack.pop_back()
		visited += 1
		if n is Node3D and not (n as Node3D).is_visible_in_tree():
			continue
		if n != node and n is GeometryInstance3D:
			var gaabb := (n as GeometryInstance3D).get_aabb()
			if gaabb.size.length_squared() > 1e-6:
				acc += (n as Node3D).global_transform * gaabb.get_center()
				count += 1
		for child in n.get_children():
			stack.push_back(child)
	if count > 0:
		return acc / float(count)
	return node.global_position


func _selected_node3ds() -> Array[Node3D]:
	var out: Array[Node3D] = []
	var sel := EditorInterface.get_selection()
	if sel == null:
		return out
	for node in sel.get_selected_nodes():
		if is_instance_valid(node) and node is Node3D and (node as Node3D).is_visible_in_tree():
			out.append(node as Node3D)
	return out


func _selection_key_and_center() -> Array:
	var nodes := _selected_node3ds()
	if nodes.is_empty():
		return [0, Vector3.INF]
	var acc := Vector3.ZERO
	var key := 0
	for n3d in nodes:
		acc += _node_visual_center(n3d)
		key = hash([key, n3d.get_instance_id()])
	return [key, acc / float(nodes.size())]


func _estimate_scene_distance(eye: Vector3, forward: Vector3) -> float:
	var root := EditorInterface.get_edited_scene_root()
	var best_front := INF
	if root != null:
		var stack: Array[Node] = [root]
		var visited := 0
		while not stack.is_empty() and visited < 256:
			var n: Node = stack.pop_back()
			visited += 1
			if n is Node3D and not (n as Node3D).is_visible_in_tree():
				continue
			if n is GeometryInstance3D:
				var c := _node_visual_center(n as Node3D)
				var to_c := c - eye
				var d := to_c.length()
				if to_c.dot(forward) > 0.0 and d < best_front:
					best_front = d
			for child in n.get_children():
				stack.push_back(child)
	if is_finite(best_front):
		return clampf(best_front, MIN_REF_DIST, MAX_ORBIT_DIST)
	if absf(forward.y) > 0.08:
		var t := -eye.y / forward.y
		if t > 0.0:
			return clampf(t, FREE_SPACE_MIN_DIST, 200.0)
	return clampf(maxf(absf(eye.y) * 1.5, 5.0), 5.0, MAX_ORBIT_DIST)


func _raycast_front_geometry_dist(eye: Vector3, forward: Vector3) -> float:
	var root := EditorInterface.get_edited_scene_root()
	if root == null:
		return INF
	var best := INF
	var stack: Array[Node] = [root]
	var visited := 0
	while not stack.is_empty() and visited < 256:
		var n: Node = stack.pop_back()
		visited += 1
		if n is Node3D and not (n as Node3D).is_visible_in_tree():
			continue
		if n is GeometryInstance3D:
			var g := n as GeometryInstance3D
			var aabb := g.get_aabb().grow(0.05)
			if aabb.size.length_squared() > 1e-6:
				var inv_tx := g.global_transform.affine_inverse()
				var local_from := inv_tx * eye
				if not aabb.has_point(local_from):
					var local_dir := (inv_tx.basis * forward).normalized()
					if local_dir.length_squared() > 0.5:
						var hit_local = aabb.intersects_ray(local_from, local_dir)
						if hit_local != null:
							var world_hit: Vector3 = g.global_transform * (hit_local as Vector3)
							var d := (world_hit - eye).dot(forward)
							if d > 0.05 and d < best:
								best = d
		for child in n.get_children():
			stack.push_back(child)
	return best


func _get_cached_trimesh(mesh: Mesh) -> TriangleMesh:
	var id := mesh.get_instance_id()
	var cur_aabb := mesh.get_aabb()
	if _trimesh_cache.has(id):
		var entry: Array = _trimesh_cache[id]
		var cached_aabb: AABB = entry[0]
		if cached_aabb.is_equal_approx(cur_aabb):
			return entry[1] as TriangleMesh
	if _trimesh_cache.size() >= 64:
		_trimesh_cache.clear()
	var tm := mesh.generate_triangle_mesh()
	_trimesh_cache[id] = [cur_aabb, tm]
	return tm


func _collect_selected_geometries(roots: Array[Node3D]) -> Array[GeometryInstance3D]:
	var out: Array[GeometryInstance3D] = []
	var seen: Dictionary = {}
	var stack: Array[Node] = []
	for r in roots:
		stack.push_back(r)
	var visited := 0
	while not stack.is_empty() and visited < 64:
		var n: Node = stack.pop_back()
		visited += 1
		if n is Node3D and not (n as Node3D).is_visible_in_tree():
			continue
		if n is GeometryInstance3D:
			var gid := n.get_instance_id()
			if not seen.has(gid):
				seen[gid] = true
				out.append(n as GeometryInstance3D)
		for child in n.get_children():
			stack.push_back(child)
	return out


func _raycast_geometries_single(geoms: Array[GeometryInstance3D], orig: Vector3, ray_dir: Vector3, forward: Vector3) -> Vector3:
	var best_loc := Vector3.INF
	var best_dist := INF
	for g in geoms:
		var aabb := g.get_aabb().grow(0.02)
		if aabb.size.length_squared() <= 1e-6:
			continue
		var inv_tx := g.global_transform.affine_inverse()
		var local_orig := inv_tx * orig
		var local_vec := inv_tx.basis * ray_dir
		var local_len := local_vec.length()
		if local_len <= 1e-6:
			continue
		var local_dir := local_vec / local_len
		if not aabb.has_point(local_orig) and aabb.intersects_ray(local_orig, local_dir) == null:
			continue
		var used_trimesh := false
		if g is MeshInstance3D:
			var mesh := (g as MeshInstance3D).mesh
			if mesh != null:
				var tm := _get_cached_trimesh(mesh)
				if tm != null:
					used_trimesh = true
					var hit: Dictionary = tm.intersect_ray(local_orig, local_dir)
					if not hit.is_empty():
						var hit_pos: Vector3 = hit["position"]
						var world_hit: Vector3 = g.global_transform * hit_pos
						var d := (world_hit - orig).dot(forward)
						if d > 0.0 and d < best_dist:
							best_dist = d
							best_loc = world_hit
		if not used_trimesh and not aabb.has_point(local_orig):
			var aabb_hit = aabb.intersects_ray(local_orig, local_dir)
			if aabb_hit != null:
				var world_hit: Vector3 = g.global_transform * (aabb_hit as Vector3)
				var d := (world_hit - orig).dot(forward)
				if d > 0.0 and d < best_dist:
					best_dist = d
					best_loc = world_hit
	return best_loc


func _raycast_selected_surface(
	camera: Camera3D,
	roots: Array[Node3D],
	eye: Vector3,
	right: Vector3,
	up: Vector3,
	forward: Vector3
) -> Vector3:
	var geoms := _collect_selected_geometries(roots)
	if geoms.is_empty():
		return Vector3.INF
	var is_ortho := camera.projection == Camera3D.PROJECTION_ORTHOGONAL
	var ortho_span := maxf(camera.size, 0.1)
	var ortho_base := eye - forward * maxf(ortho_span * 2.0, 50.0)
	var orig0 := ortho_base if is_ortho else (eye + forward * 0.02)
	var hit0 := _raycast_geometries_single(geoms, orig0, forward, forward)
	if hit0.is_finite():
		return hit0
	for s_val in RETICLE_RINGS:
		var s: float = s_val
		var best_loc := Vector3.INF
		var best_dist := INF
		for d_val in RETICLE_DIRS_8:
			var dir2: Vector2 = d_val
			var ray_dir := forward
			var ray_orig := orig0
			if is_ortho:
				ray_orig = ortho_base + (right * dir2.x + up * dir2.y) * (s * ortho_span)
			else:
				ray_dir = (forward + right * (dir2.x * s) + up * (dir2.y * s)).normalized()
				ray_orig = eye + ray_dir * 0.02
			var loc := _raycast_geometries_single(geoms, ray_orig, ray_dir, forward)
			if loc.is_finite():
				var d := (loc - ray_orig).dot(forward)
				if d < best_dist:
					best_dist = d
					best_loc = loc
		if best_loc.is_finite():
			return best_loc
	return Vector3.INF


func _pivot_screen_offset(camera: Camera3D, viewport: SubViewport, eye: Vector3, pt_3d: Vector3) -> Array:
	var local_p := _cam_tx.basis.transposed() * (pt_3d - eye)
	var vp_size := Vector2(viewport.size)
	var aspect := vp_size.x / maxf(vp_size.y, 1.0)
	if camera.projection == Camera3D.PROJECTION_ORTHOGONAL:
		var h := maxf(camera.size, 0.01)
		var w := maxf(h * aspect, 0.01)
		if camera.keep_aspect == Camera3D.KEEP_WIDTH:
			w = maxf(camera.size, 0.01)
			h = maxf(w / maxf(aspect, 0.01), 0.01)
		return [false, Vector2(local_p.x / w, local_p.y / h).length()]
	var z_depth := -local_p.z
	if z_depth <= 0.05:
		return [true, 1.0]
	var tan_half := tan(deg_to_rad(camera.fov) * 0.5)
	var half_h := z_depth * tan_half
	var half_w := half_h * aspect
	if camera.keep_aspect == Camera3D.KEEP_WIDTH:
		half_w = z_depth * tan_half
		half_h = half_w / maxf(aspect, 0.01)
	var nx := local_p.x / maxf(2.0 * half_w, 1e-5)
	var ny := local_p.y / maxf(2.0 * half_h, 1e-5)
	return [false, Vector2(nx, ny).length()]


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


func _apply_auto(
	camera: Camera3D,
	viewport: SubViewport,
	tx: float,
	ty: float,
	tz: float,
	rx: float,
	ry: float,
	rz: float,
	dt: float
) -> void:
	var roots := _selected_node3ds()
	if roots.is_empty():
		_auto_pivot_dirty = true
		_last_auto_sel_key = 0
		_last_auto_sel_center = Vector3.INF
		_apply_fly(tx, ty, tz, rx, ry, rz, dt)
		return

	_was_flying = false
	var acc := Vector3.ZERO
	var sel_key := 0
	for n3d in roots:
		acc += _node_visual_center(n3d)
		sel_key = hash([sel_key, n3d.get_instance_id()])
	var sel_center := acc / float(roots.size())

	var sel_changed := sel_key != _last_auto_sel_key
	if sel_changed:
		_last_auto_sel_key = sel_key
		_auto_pivot_dirty = true
	elif _last_auto_sel_center.is_finite() and _auto_surface_pivot.is_finite():
		var delta_sel := sel_center - _last_auto_sel_center
		if delta_sel.length_squared() > 1e-8:
			_auto_surface_pivot += delta_sel
	_last_auto_sel_center = sel_center

	var old_basis := _cam_tx.basis
	var eye := _cam_tx.origin
	var right := old_basis.x.normalized()
	var up := old_basis.y.normalized()
	var forward := -old_basis.z.normalized()
	var trans_mag := Vector3(tx, ty, tz).length()
	var rot_mag := Vector3(rx, ry, rz).length()
	var snap_dist := false

	if _was_idle or _auto_pivot_dirty:
		var hit := _raycast_selected_surface(camera, roots, eye, right, up, forward)
		if hit.is_finite():
			_auto_surface_pivot = hit
		elif not sel_changed and _auto_surface_pivot.is_finite():
			var off_info := _pivot_screen_offset(camera, viewport, eye, _auto_surface_pivot)
			var behind_idle: bool = off_info[0]
			var r_idle: float = off_info[1]
			if behind_idle or r_idle > 0.35:
				_auto_surface_pivot = sel_center
		else:
			_auto_surface_pivot = sel_center
		_auto_pivot_dirty = false
		snap_dist = true
	else:
		var behind := true
		var r_screen := 1.0
		if _auto_surface_pivot.is_finite():
			var off_info := _pivot_screen_offset(camera, viewport, eye, _auto_surface_pivot)
			behind = off_info[0]
			r_screen = off_info[1]
		var need_reacquire := (
			not _auto_surface_pivot.is_finite()
			or behind
			or r_screen > 0.18
			or (trans_mag >= 0.035 and trans_mag >= rot_mag * 0.85)
		)
		if need_reacquire:
			var hit := _raycast_selected_surface(camera, roots, eye, right, up, forward)
			if hit.is_finite():
				if not _auto_surface_pivot.is_finite() or behind:
					_auto_surface_pivot = hit
				else:
					var off_factor := clampf((r_screen - 0.12) * 3.5, 0.0, 1.0)
					var rate := 12.0 + 18.0 * off_factor
					_auto_surface_pivot = _auto_surface_pivot.lerp(hit, 1.0 - exp(-rate * dt))
			elif _auto_surface_pivot.is_finite() and (behind or r_screen > 0.32):
				var fallback_target := (
					sel_center
					if (sel_center - eye).dot(forward) > 0.05
					else (eye + forward * clampf(eye.distance_to(_auto_surface_pivot), MIN_REF_DIST, MAX_ORBIT_DIST))
				)
				_auto_surface_pivot = (
					fallback_target if behind else _auto_surface_pivot.lerp(fallback_target, 1.0 - exp(-8.0 * dt))
				)

	var pivot := _auto_surface_pivot if _auto_surface_pivot.is_finite() else sel_center
	var target_ref := maxf(eye.distance_to(pivot), MIN_REF_DIST)
	if snap_dist or _was_idle:
		_smoothed_auto_dist = target_ref
	else:
		_smoothed_auto_dist = lerpf(_smoothed_auto_dist, target_ref, 1.0 - exp(-12.0 * dt))
	var ref_dist := _smoothed_auto_dist

	var new_basis := _compute_next_basis(old_basis, rx, ry, rz, dt, 1.0)
	var new_back := new_basis.z.normalized()
	var q_delta := (new_basis * old_basis.transposed()).orthonormalized().get_rotation_quaternion()

	var pan := (-old_basis.x * tx + old_basis.y * tz) * (ref_dist * _move_speed * dt)
	eye = pivot + q_delta * (eye - pivot) + pan

	var zoom_scale := exp(-ty * _zoom_speed * dt)
	var dolly_delta := ref_dist * (zoom_scale - 1.0)
	eye += new_back * dolly_delta

	_view_dist = clampf(eye.distance_to(pivot), MIN_REF_DIST, MAX_ORBIT_DIST)
	_view_loc = eye - new_back * _view_dist
	_cam_tx.basis = new_basis
	_cam_tx.origin = eye


func _apply_object(tx: float, ty: float, tz: float, rx: float, ry: float, rz: float, dt: float) -> void:
	_was_flying = false
	var sel_info := _selection_key_and_center()
	var sel_key: int = sel_info[0]
	var sel_pos: Vector3 = sel_info[1]
	var has_obj_pivot := sel_pos.is_finite()
	var pivot := _view_loc
	if has_obj_pivot:
		if not _has_smoothed_pivot:
			_smoothed_obj_pivot = sel_pos
			_has_smoothed_pivot = true
			_last_sel_key = sel_key
		elif sel_key != _last_sel_key:
			_last_sel_key = sel_key
			_smoothed_obj_pivot = _smoothed_obj_pivot.lerp(sel_pos, 1.0 - exp(-12.0 * dt))
		else:
			_smoothed_obj_pivot = _smoothed_obj_pivot.lerp(sel_pos, 1.0 - exp(-16.0 * dt))
		pivot = _smoothed_obj_pivot
	else:
		_has_smoothed_pivot = false
		_last_sel_key = 0

	var old_basis := _cam_tx.basis
	var new_basis := _compute_next_basis(old_basis, rx, ry, rz, dt, 1.0)
	var new_back := new_basis.z.normalized()
	var q_delta := (new_basis * old_basis.transposed()).orthonormalized().get_rotation_quaternion()

	var eye := _cam_tx.origin
	var min_free_dist := MIN_REF_DIST
	if not has_obj_pivot:
		var free_floor := clampf(maxf(absf(eye.y) * 1.5, FREE_SPACE_MIN_DIST), FREE_SPACE_MIN_DIST, MAX_ORBIT_DIST)
		var front_hit := _raycast_front_geometry_dist(eye, -old_basis.z.normalized())
		min_free_dist = clampf(front_hit, MIN_REF_DIST, free_floor) if is_finite(front_hit) else free_floor
		if _view_dist < min_free_dist:
			var recover_rate := 16.0 if ty < -0.02 else 7.0
			_view_dist = lerpf(_view_dist, min_free_dist, 1.0 - exp(-recover_rate * dt))
			if min_free_dist - _view_dist < 0.02:
				_view_dist = min_free_dist

	var ref_dist := maxf(eye.distance_to(pivot), MIN_REF_DIST) if has_obj_pivot else maxf(_view_dist, MIN_REF_DIST)
	var pan := (-old_basis.x * tx + old_basis.y * tz) * (ref_dist * _move_speed * dt)
	eye = pivot + q_delta * (eye - pivot) + pan

	var zoom_scale := exp(-ty * _zoom_speed * dt)
	var dolly_delta := ref_dist * (zoom_scale - 1.0)
	eye += new_back * dolly_delta

	if has_obj_pivot:
		_view_dist = clampf(eye.distance_to(pivot), MIN_REF_DIST, MAX_ORBIT_DIST)
	else:
		var next_dist := _view_dist + dolly_delta
		if next_dist < min_free_dist:
			next_dist = maxf(_view_dist, min_free_dist) if _view_dist >= min_free_dist else _view_dist
		_view_dist = clampf(next_dist, MIN_REF_DIST, MAX_ORBIT_DIST)
	_view_loc = eye - new_back * _view_dist
	_cam_tx.basis = new_basis
	_cam_tx.origin = eye


func _apply_fly(tx: float, ty: float, tz: float, rx: float, ry: float, rz: float, dt: float) -> void:
	var b := _cam_tx.basis
	if not _was_flying:
		_fly_scale = clampf(_view_dist, 2.5, 50.0)
		_was_flying = true
	var front_hit := _raycast_front_geometry_dist(_cam_tx.origin, -b.z.normalized())
	if is_finite(front_hit):
		var target_scale := clampf(front_hit * 0.85, 2.5, 60.0)
		_fly_scale = lerpf(_fly_scale, target_scale, 1.0 - exp(-4.0 * dt))
	elif _fly_scale < 6.0:
		_fly_scale = lerpf(_fly_scale, 6.0, 1.0 - exp(-3.0 * dt))
	var move := (b.x * tx - b.y * tz + b.z * ty) * (_fly_scale * _move_speed * dt)
	_cam_tx.origin += move
	_cam_tx.basis = _compute_next_basis(b, rx, ry, rz, dt, -1.0)
	_view_dist = _fly_scale
	_view_loc = _cam_tx.origin - _cam_tx.basis.z.normalized() * _view_dist
