@tool
extends EditorPlugin

const PACKET_MAGIC := "WTV1"
const PACKET_SIZE := 28
const DEFAULT_PORT := 38414
const WATCHDOG_TIMEOUT_MS := 150
const SETTINGS_FILE_NAME := "wturval_spacemouse.cfg"
const MIN_REF_DIST := 0.5
const FREE_SPACE_MIN_DIST := 4.0
const MAX_ORBIT_DIST := 5000.0
const ROLL_UNWIND_RATE := 8.0
const BASE_PAN_SPEED := 2.0
const BASE_FLY_FWD_SPEED := 2.4
const BASE_ROTATE_SPEED := 5.0
const BASE_ZOOM_SPEED := 3.5
const WASD_SPEED_MULT := 1.4
const ZOOM_FREELOOK_MULTIPLIER := 1.08
const ZOOM_FREELOOK_MIN := 0.01
const ZOOM_FREELOOK_MAX := 10000.0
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

class _PreProcessSync extends Node:
	var sync_cb: Callable

	func _process(_delta: float) -> void:
		if sync_cb.is_valid():
			sync_cb.call()

var _udp := PacketPeerUDP.new()
var _listening := false
var _logged_first_packet := false
var _nav_mode: NavMode = NavMode.AUTO
var _last_active_profile := ""
var _mode_cfg: Dictionary = {
	"object": _default_profile_cfg("object"),
	"fly": _default_profile_cfg("fly"),
}
var _editing_profile := "object"
var _updating_ui := false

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
var _auto_free_space_pivot := false
var _last_auto_sel_key := 0
var _last_auto_sel_center := Vector3.INF
var _smoothed_auto_dist := 5.0
var _fly_scale := 6.0
var _was_flying := false
var _freelook_offset := Vector3.ZERO
var _freelook_base_tx := Transform3D.IDENTITY
var _applied_freelook_tx := Transform3D.IDENTITY
var _has_freelook_base := false
var _freelook_speed := 5.0
var _last_ed_base_speed := 5.0
var _pre_sync_node: _PreProcessSync
var _trimesh_cache: Dictionary = {}

var _lmb_down_pos := Vector2.ZERO
var _lmb_dragging_box := false
var _lmb_sel_transforms: Dictionary = {}

var _axes := PackedFloat32Array([0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
var _last_packet_ms := 0

var _toolbar_box: HBoxContainer
var _mode_btn: Button
var _horizon_btn: Button
var _settings_btn: Button
var _settings_popup: PopupPanel
var _tab_obj_btn: Button
var _tab_fly_btn: Button
var _profile_hint_lbl: Label
var _popup_horizon_btn: Button
var _zoom_lbl: Label
var _slider_rows: Dictionary = {}
var _inv_rot_btns: Dictionary = {}
var _inv_pan_btns: Dictionary = {}


static func _default_profile_cfg(profile: String) -> Dictionary:
	return {
		"lock_horizon": (profile == "fly"),
		"pan_speed": 1.0,
		"pan_accel": 2.4 if profile == "fly" else 1.8,
		"zoom_speed": 1.0,
		"rotate_speed": 1.0,
		"inv_rot_x": false,
		"inv_rot_y": false,
		"inv_rot_z": false,
		"inv_pan_x": false,
		"inv_pan_y": false,
		"inv_pan_z": false,
	}


func _settings_path() -> String:
	var paths := EditorInterface.get_editor_paths()
	if paths != null:
		return paths.get_config_dir().path_join(SETTINGS_FILE_NAME)
	return "user://" + SETTINGS_FILE_NAME


func _load_settings() -> void:
	var cfg := ConfigFile.new()
	if cfg.load(_settings_path()) != OK:
		return
	var saved_mode := int(cfg.get_value("general", "nav_mode", int(_nav_mode)))
	_nav_mode = clampi(saved_mode, int(NavMode.AUTO), int(NavMode.FLY)) as NavMode
	for profile_key in ["object", "fly"]:
		var profile: String = profile_key
		var defaults := _default_profile_cfg(profile)
		var out: Dictionary = {}
		for k in ["pan_speed", "zoom_speed", "rotate_speed"]:
			out[k] = clampf(float(cfg.get_value(profile, k, defaults[k])), 0.1, 5.0)
		out["pan_accel"] = clampf(float(cfg.get_value(profile, "pan_accel", defaults["pan_accel"])), 0.0, 5.0)
		for k in ["lock_horizon", "inv_rot_x", "inv_rot_y", "inv_rot_z", "inv_pan_x", "inv_pan_y", "inv_pan_z"]:
			out[k] = bool(cfg.get_value(profile, k, defaults[k]))
		_mode_cfg[profile] = out


func _save_settings() -> void:
	var cfg := ConfigFile.new()
	cfg.set_value("general", "nav_mode", int(_nav_mode))
	for profile_key in ["object", "fly"]:
		var profile: String = profile_key
		var pcfg: Dictionary = _mode_cfg[profile]
		for k in pcfg.keys():
			cfg.set_value(profile, str(k), pcfg[k])
	cfg.save(_settings_path())


func _editor_accent_color() -> Color:
	var th := EditorInterface.get_editor_theme()
	if th != null and th.has_color("accent_color", "Editor"):
		return th.get_color("accent_color", "Editor")
	return Color(0.26, 0.58, 0.98)


func _editor_icon(icon_name: String) -> Texture2D:
	var th := EditorInterface.get_editor_theme()
	if th != null and th.has_icon(icon_name, "EditorIcons"):
		return th.get_icon(icon_name, "EditorIcons")
	return null


func _apply_pill_toggle_style(btn: Button, active: bool) -> void:
	var accent := _editor_accent_color()
	var norm := StyleBoxFlat.new()
	norm.set_corner_radius_all(4)
	norm.set_border_width_all(1)
	norm.content_margin_left = 8
	norm.content_margin_right = 8
	norm.content_margin_top = 3
	norm.content_margin_bottom = 3

	var hov := norm.duplicate() as StyleBoxFlat
	if active:
		norm.bg_color = Color(accent.r, accent.g, accent.b, 0.24)
		norm.border_color = Color(accent.r, accent.g, accent.b, 0.85)
		hov.bg_color = Color(accent.r, accent.g, accent.b, 0.32)
		hov.border_color = Color(accent.r, accent.g, accent.b, 0.95)
	else:
		norm.bg_color = Color(1.0, 1.0, 1.0, 0.03)
		norm.border_color = Color(1.0, 1.0, 1.0, 0.12)
		hov.bg_color = Color(1.0, 1.0, 1.0, 0.09)
		hov.border_color = Color(1.0, 1.0, 1.0, 0.24)

	btn.add_theme_stylebox_override("normal", norm)
	btn.add_theme_stylebox_override("pressed", norm)
	btn.add_theme_stylebox_override("hover", hov)
	btn.add_theme_stylebox_override("hover_pressed", hov)

	var text_col := Color(0.92, 0.97, 1.0) if active else Color(0.78, 0.80, 0.84, 0.78)
	btn.add_theme_color_override("font_color", text_col)
	btn.add_theme_color_override("font_hover_color", text_col)
	btn.add_theme_color_override("font_pressed_color", text_col)
	btn.add_theme_color_override("font_hover_pressed_color", text_col)
	btn.add_theme_color_override("icon_normal_color", text_col)
	btn.add_theme_color_override("icon_hover_color", text_col)
	btn.add_theme_color_override("icon_pressed_color", text_col)
	btn.add_theme_color_override("icon_hover_pressed_color", text_col)


func _enter_tree() -> void:
	# Run after Node3DEditorViewport::_notification(PROCESS) so full 6DoF / roll renders cleanly.
	process_priority = 1000
	set_input_event_forwarding_always_enabled()
	_load_settings()
	_last_ed_base_speed = _read_editor_freelook_base_speed()
	_freelook_speed = _last_ed_base_speed
	_pre_sync_node = _PreProcessSync.new()
	_pre_sync_node.sync_cb = _on_pre_viewport_process
	_pre_sync_node.process_priority = -1000
	add_child(_pre_sync_node)
	_start_udp(DEFAULT_PORT)

	var ed_scale := EditorInterface.get_editor_scale()
	_toolbar_box = HBoxContainer.new()
	_toolbar_box.add_theme_constant_override("separation", int(round(4.0 * ed_scale)))

	_mode_btn = Button.new()
	_mode_btn.flat = true
	_mode_btn.custom_minimum_size.x = round(84.0 * ed_scale)
	_mode_btn.pressed.connect(_on_toggle_mode)
	_update_mode_button()
	_toolbar_box.add_child(_mode_btn)

	_horizon_btn = Button.new()
	_horizon_btn.toggle_mode = true
	_horizon_btn.custom_minimum_size.x = round(114.0 * ed_scale)
	_horizon_btn.toggled.connect(_on_toggle_horizon)
	_update_horizon_button()
	_toolbar_box.add_child(_horizon_btn)

	_settings_btn = Button.new()
	_settings_btn.flat = true
	var tools_icon := _editor_icon("Tools")
	if tools_icon != null:
		_settings_btn.icon = tools_icon
	else:
		_settings_btn.text = "Cfg"
	_settings_btn.tooltip_text = "SpaceMouse sensitivity, acceleration & axis inversion"
	_settings_btn.pressed.connect(_on_open_settings_popup)
	_toolbar_box.add_child(_settings_btn)

	_build_settings_popup()
	add_control_to_container(CONTAINER_SPATIAL_EDITOR_MENU, _toolbar_box)


func _exit_tree() -> void:
	if _pre_sync_node != null:
		_pre_sync_node.sync_cb = Callable()
		_pre_sync_node.queue_free()
		_pre_sync_node = null
	var vp := EditorInterface.get_editor_viewport_3d(0)
	if vp != null:
		var cam := vp.get_camera_3d()
		if cam != null:
			if _has_freelook_base and cam.global_transform.is_equal_approx(_freelook_base_tx):
				cam.global_transform = _applied_freelook_tx
			_set_render_camera_tx(cam, cam.global_transform)
	_has_freelook_base = false
	_freelook_offset = Vector3.ZERO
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
	_auto_free_space_pivot = false
	_last_auto_sel_key = 0
	_last_auto_sel_center = Vector3.INF
	_smoothed_auto_dist = 5.0
	_fly_scale = 6.0
	_was_flying = false
	_trimesh_cache.clear()
	_lmb_dragging_box = false
	_lmb_sel_transforms.clear()
	_slider_rows.clear()
	_inv_rot_btns.clear()
	_inv_pan_btns.clear()
	if _toolbar_box:
		remove_control_from_container(CONTAINER_SPATIAL_EDITOR_MENU, _toolbar_box)
		_toolbar_box.queue_free()
	_toolbar_box = null
	_mode_btn = null
	_horizon_btn = null
	_settings_btn = null
	_settings_popup = null
	_tab_obj_btn = null
	_tab_fly_btn = null
	_profile_hint_lbl = null
	_popup_horizon_btn = null
	_zoom_lbl = null
	_last_active_profile = ""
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


func _active_profile_name() -> String:
	if _nav_mode == NavMode.FLY:
		return "fly"
	if _nav_mode == NavMode.OBJECT:
		return "object"
	return "fly" if _selected_node3ds().is_empty() else "object"


func _profile_lock_horizon(profile: String) -> bool:
	var pcfg: Dictionary = _mode_cfg[profile]
	return bool(pcfg["lock_horizon"])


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
	_update_horizon_button()
	_save_settings()
	if _profile_lock_horizon(_active_profile_name()) and _owning_camera:
		var vp := EditorInterface.get_editor_viewport_3d(0)
		if vp != null:
			var cam := vp.get_camera_3d()
			if cam != null:
				_start_roll_unwind(cam)


func _on_toggle_horizon(pressed: bool) -> void:
	var prof := _active_profile_name()
	(_mode_cfg[prof] as Dictionary)["lock_horizon"] = pressed
	_update_horizon_button()
	if _settings_popup != null and _settings_popup.visible:
		_refresh_settings_popup_ui()
	_save_settings()
	if pressed and _owning_camera:
		var vp := EditorInterface.get_editor_viewport_3d(0)
		if vp != null:
			var cam := vp.get_camera_3d()
			if cam != null:
				_start_roll_unwind(cam)


func _update_horizon_button() -> void:
	if _horizon_btn == null:
		return
	var prof := _active_profile_name()
	var locked := _profile_lock_horizon(prof)
	var prof_label := "Fly" if prof == "fly" else "Object / Surface"
	_horizon_btn.set_pressed_no_signal(locked)
	_horizon_btn.text = "Horizon: ON" if locked else "Horizon: OFF"
	_horizon_btn.icon = _editor_icon("Lock" if locked else "Unlock")
	_horizon_btn.tooltip_text = "%s — Horizon %s (click to toggle for %s)" % [
		prof_label,
		"Locked" if locked else "Free",
		prof_label,
	]
	_apply_pill_toggle_style(_horizon_btn, locked)


func _update_mode_button() -> void:
	if _mode_btn == null:
		return
	var status := "Active" if _logged_first_packet else "Waiting"
	match _nav_mode:
		NavMode.AUTO:
			_mode_btn.text = "SM: Auto"
			_mode_btn.tooltip_text = "WturVal SpaceMouse v0.3.11 (UDP %d — %s) | Auto: AutoSurface when selected, WASD+QE (+RMB look) when unselected" % [DEFAULT_PORT, status]
		NavMode.OBJECT:
			_mode_btn.text = "SM: Object"
			_mode_btn.tooltip_text = "WturVal SpaceMouse v0.3.11 (UDP %d — %s) | Object: always orbit" % [DEFAULT_PORT, status]
		NavMode.FLY:
			_mode_btn.text = "SM: Fly"
			_mode_btn.tooltip_text = "WturVal SpaceMouse v0.3.11 (UDP %d — %s) | Fly: always fly camera" % [DEFAULT_PORT, status]


func _add_slider_row(parent: VBoxContainer, key: String, title: String, min_v: float, max_v: float, step_v: float) -> Label:
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 6)

	var lbl := Label.new()
	lbl.text = title
	lbl.custom_minimum_size.x = 105
	row.add_child(lbl)

	var slider := HSlider.new()
	slider.min_value = min_v
	slider.max_value = max_v
	slider.step = step_v
	slider.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	slider.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	row.add_child(slider)

	var spin := SpinBox.new()
	spin.min_value = min_v
	spin.max_value = max_v
	spin.step = step_v
	spin.custom_minimum_size.x = 72
	row.add_child(spin)

	slider.value_changed.connect(func(v: float) -> void:
		if _updating_ui:
			return
		_updating_ui = true
		spin.value = v
		(_mode_cfg[_editing_profile] as Dictionary)[key] = v
		_updating_ui = false
		_save_settings()
	)
	spin.value_changed.connect(func(v: float) -> void:
		if _updating_ui:
			return
		_updating_ui = true
		slider.value = v
		(_mode_cfg[_editing_profile] as Dictionary)[key] = v
		_updating_ui = false
		_save_settings()
	)

	_slider_rows[key] = [slider, spin]
	parent.add_child(row)
	return lbl


func _add_invert_row(parent: VBoxContainer, title: String, keys: Array[String], target: Dictionary) -> void:
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 4)

	var lbl := Label.new()
	lbl.text = title
	lbl.custom_minimum_size.x = 105
	row.add_child(lbl)

	var axes := ["X", "Y", "Z"]
	for i in range(3):
		var axis_name: String = axes[i]
		var cfg_key: String = keys[i]
		var btn := Button.new()
		btn.text = axis_name
		btn.toggle_mode = true
		btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		btn.toggled.connect(func(pressed: bool) -> void:
			if _updating_ui:
				return
			(_mode_cfg[_editing_profile] as Dictionary)[cfg_key] = pressed
			_apply_pill_toggle_style(btn, pressed)
			_save_settings()
		)
		target[cfg_key] = btn
		row.add_child(btn)

	parent.add_child(row)


func _build_settings_popup() -> void:
	_settings_popup = PopupPanel.new()
	_settings_btn.add_child(_settings_popup)

	var margin := MarginContainer.new()
	margin.add_theme_constant_override("margin_left", 12)
	margin.add_theme_constant_override("margin_right", 12)
	margin.add_theme_constant_override("margin_top", 10)
	margin.add_theme_constant_override("margin_bottom", 10)
	_settings_popup.add_child(margin)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 8)
	vbox.custom_minimum_size.x = 310
	margin.add_child(vbox)

	var tabs := HBoxContainer.new()
	tabs.add_theme_constant_override("separation", 6)
	vbox.add_child(tabs)

	_tab_obj_btn = Button.new()
	_tab_obj_btn.text = "Object / Surface"
	_tab_obj_btn.toggle_mode = true
	_tab_obj_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_tab_obj_btn.pressed.connect(func() -> void:
		_editing_profile = "object"
		_refresh_settings_popup_ui()
	)
	tabs.add_child(_tab_obj_btn)

	_tab_fly_btn = Button.new()
	_tab_fly_btn.text = "Fly / WASD"
	_tab_fly_btn.toggle_mode = true
	_tab_fly_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_tab_fly_btn.pressed.connect(func() -> void:
		_editing_profile = "fly"
		_refresh_settings_popup_ui()
	)
	tabs.add_child(_tab_fly_btn)

	_profile_hint_lbl = Label.new()
	_profile_hint_lbl.add_theme_color_override("font_color", Color(0.82, 0.85, 0.90, 0.68))
	vbox.add_child(_profile_hint_lbl)

	var hor_row := HBoxContainer.new()
	hor_row.add_theme_constant_override("separation", 6)
	var hor_lbl := Label.new()
	hor_lbl.text = "Horizon"
	hor_lbl.custom_minimum_size.x = 105
	hor_row.add_child(hor_lbl)

	_popup_horizon_btn = Button.new()
	_popup_horizon_btn.toggle_mode = true
	_popup_horizon_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_popup_horizon_btn.toggled.connect(func(pressed: bool) -> void:
		if _updating_ui:
			return
		(_mode_cfg[_editing_profile] as Dictionary)["lock_horizon"] = pressed
		_refresh_settings_popup_ui()
		_update_horizon_button()
		_save_settings()
		if pressed and _editing_profile == _active_profile_name() and _owning_camera:
			var vp := EditorInterface.get_editor_viewport_3d(0)
			if vp != null:
				var cam := vp.get_camera_3d()
				if cam != null:
					_start_roll_unwind(cam)
	)
	hor_row.add_child(_popup_horizon_btn)
	vbox.add_child(hor_row)

	vbox.add_child(HSeparator.new())

	_add_slider_row(vbox, "pan_speed", "Pan Speed", 0.1, 5.0, 0.05)
	_add_slider_row(vbox, "pan_accel", "Pan Accel", 0.0, 5.0, 0.1)
	_zoom_lbl = _add_slider_row(vbox, "zoom_speed", "Zoom Speed", 0.1, 5.0, 0.05)
	_add_slider_row(vbox, "rotate_speed", "Rotate Speed", 0.1, 5.0, 0.05)

	vbox.add_child(HSeparator.new())

	_add_invert_row(vbox, "Invert Rotate", ["inv_rot_x", "inv_rot_y", "inv_rot_z"], _inv_rot_btns)
	_add_invert_row(vbox, "Invert Pan", ["inv_pan_x", "inv_pan_y", "inv_pan_z"], _inv_pan_btns)

	var footer := HBoxContainer.new()
	vbox.add_child(footer)
	var reset_btn := Button.new()
	reset_btn.text = "Reset Mode Defaults"
	reset_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	reset_btn.pressed.connect(func() -> void:
		_mode_cfg[_editing_profile] = _default_profile_cfg(_editing_profile)
		_refresh_settings_popup_ui()
		_update_horizon_button()
		_save_settings()
	)
	footer.add_child(reset_btn)


func _refresh_settings_popup_ui() -> void:
	var is_obj := (_editing_profile == "object")
	_updating_ui = true
	if _tab_obj_btn != null:
		_tab_obj_btn.set_pressed_no_signal(is_obj)
		_apply_pill_toggle_style(_tab_obj_btn, is_obj)
	if _tab_fly_btn != null:
		_tab_fly_btn.set_pressed_no_signal(not is_obj)
		_apply_pill_toggle_style(_tab_fly_btn, not is_obj)
	if _profile_hint_lbl != null:
		_profile_hint_lbl.text = (
			"Used in SM: Object & SM: Auto (selected)"
			if is_obj
			else "Used in SM: Auto (WASD / RMB) & SM: Fly"
		)
	if _zoom_lbl != null:
		_zoom_lbl.text = "Zoom Speed" if is_obj else "Forward Speed"

	var cfg: Dictionary = _mode_cfg[_editing_profile]
	if _popup_horizon_btn != null:
		var h_locked: bool = cfg["lock_horizon"]
		_popup_horizon_btn.set_pressed_no_signal(h_locked)
		_popup_horizon_btn.text = "Locked (ON)" if h_locked else "Free (OFF)"
		_popup_horizon_btn.icon = _editor_icon("Lock" if h_locked else "Unlock")
		_apply_pill_toggle_style(_popup_horizon_btn, h_locked)
	for key_var in _slider_rows.keys():
		var key: String = str(key_var)
		var pair: Array = _slider_rows[key]
		var val: float = cfg[key]
		(pair[0] as HSlider).value = val
		(pair[1] as SpinBox).value = val
	for key_var in _inv_rot_btns.keys():
		var key: String = str(key_var)
		var btn: Button = _inv_rot_btns[key]
		var pressed: bool = cfg[key]
		btn.set_pressed_no_signal(pressed)
		_apply_pill_toggle_style(btn, pressed)
	for key_var in _inv_pan_btns.keys():
		var key: String = str(key_var)
		var btn: Button = _inv_pan_btns[key]
		var pressed: bool = cfg[key]
		btn.set_pressed_no_signal(pressed)
		_apply_pill_toggle_style(btn, pressed)
	_updating_ui = false


func _on_open_settings_popup() -> void:
	if _settings_popup == null or _toolbar_box == null or _settings_btn == null:
		return
	if _nav_mode == NavMode.FLY:
		_editing_profile = "fly"
	elif _nav_mode == NavMode.OBJECT:
		_editing_profile = "object"
	else:
		_editing_profile = "fly" if _selected_node3ds().is_empty() else "object"

	_refresh_settings_popup_ui()
	var win := _settings_btn.get_window()
	var embedded := win != null and win.gui_embed_subwindows
	var ed_scale := EditorInterface.get_editor_scale()
	_settings_popup.content_scale_factor = 1.0 if embedded else ed_scale
	_settings_popup.reset_size()
	var anchor := _toolbar_box.global_position if embedded else _toolbar_box.get_screen_position()
	var h_off := _toolbar_box.size.y * (1.0 if embedded else ed_scale) + 4.0
	_settings_popup.position = Vector2i(int(anchor.x), int(anchor.y + h_off))
	_settings_popup.popup()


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


func _read_editor_freelook_base_speed() -> float:
	var es := EditorInterface.get_editor_settings()
	if es != null and es.has_setting("editors/3d/freelook/freelook_base_speed"):
		return maxf(float(es.get_setting("editors/3d/freelook/freelook_base_speed")), ZOOM_FREELOOK_MIN)
	return 5.0


func _read_editor_freelook_scheme() -> int:
	var es := EditorInterface.get_editor_settings()
	if es != null and es.has_setting("editors/3d/freelook/freelook_navigation_scheme"):
		return int(es.get_setting("editors/3d/freelook/freelook_navigation_scheme"))
	return 0


func _read_editor_freelook_zoom_link() -> bool:
	var es := EditorInterface.get_editor_settings()
	if es != null and es.has_setting("editors/3d/freelook/freelook_speed_zoom_link"):
		return bool(es.get_setting("editors/3d/freelook/freelook_speed_zoom_link"))
	return false


func _is_freelook_active() -> bool:
	var mask := Input.get_mouse_button_mask()
	if (mask & MOUSE_BUTTON_MASK_RIGHT) != 0:
		return true
	return Input.mouse_mode == Input.MOUSE_MODE_CAPTURED and (mask & MOUSE_BUTTON_MASK_LEFT) == 0


func _on_pre_viewport_process() -> void:
	if not _has_freelook_base:
		return
	var vp := EditorInterface.get_editor_viewport_3d(0)
	if vp == null:
		_has_freelook_base = false
		_freelook_offset = Vector3.ZERO
		return
	var camera := vp.get_camera_3d()
	if camera == null:
		_has_freelook_base = false
		_freelook_offset = Vector3.ZERO
		return
	if not camera.global_transform.is_equal_approx(_applied_freelook_tx):
		_has_freelook_base = false
		_freelook_offset = Vector3.ZERO
		return
	if _is_freelook_active():
		camera.global_transform = _freelook_base_tx
	else:
		_has_freelook_base = false
		_freelook_offset = Vector3.ZERO
		_expected_origin = _applied_freelook_tx.origin
		_expected_back = _applied_freelook_tx.basis.z.normalized()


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
	var vp := EditorInterface.get_editor_viewport_3d(0)
	if vp == null or viewport_camera != vp.get_camera_3d():
		return EditorPlugin.AFTER_GUI_INPUT_PASS

	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.button_index == MOUSE_BUTTON_RIGHT and mb.pressed and not mb.alt_pressed and viewport_camera.projection != Camera3D.PROJECTION_ORTHOGONAL and Input.mouse_mode != Input.MOUSE_MODE_CAPTURED:
			if _read_editor_freelook_zoom_link():
				var min_s := maxf(viewport_camera.near * 4.0, ZOOM_FREELOOK_MIN)
				var max_s := minf(viewport_camera.far / 4.0, ZOOM_FREELOOK_MAX)
				_freelook_speed = clampf(_read_editor_freelook_base_speed() * _view_dist, min_s, max_s)
		elif (mb.button_index == MOUSE_BUTTON_WHEEL_UP or mb.button_index == MOUSE_BUTTON_WHEEL_DOWN) and _is_freelook_active():
			var zf := 1.0 + (ZOOM_FREELOOK_MULTIPLIER - 1.0) * mb.factor
			var min_s := maxf(viewport_camera.near * 4.0, ZOOM_FREELOOK_MIN)
			var max_s := minf(viewport_camera.far / 4.0, ZOOM_FREELOOK_MAX)
			if mb.button_index == MOUSE_BUTTON_WHEEL_UP:
				_freelook_speed = clampf(_freelook_speed * zf, min_s, max_s)
			else:
				_freelook_speed = clampf(_freelook_speed / zf, min_s, max_s)
	elif event is InputEventMagnifyGesture and _is_freelook_active():
		var mg := event as InputEventMagnifyGesture
		var min_s := maxf(viewport_camera.near * 4.0, ZOOM_FREELOOK_MIN)
		var max_s := minf(viewport_camera.far / 4.0, ZOOM_FREELOOK_MAX)
		_freelook_speed = clampf(_freelook_speed * mg.factor, min_s, max_s)

	if not (_owning_camera or _unwinding_roll):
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

	var cur_ed_base := _read_editor_freelook_base_speed()
	if not is_equal_approx(cur_ed_base, _last_ed_base_speed):
		_last_ed_base_speed = cur_ed_base
		_freelook_speed = cur_ed_base

	var mouse_mask := Input.get_mouse_button_mask()
	var freelook_active := _is_freelook_active()
	var mmb_held := (mouse_mask & MOUSE_BUTTON_MASK_MIDDLE) != 0
	var has_selection := not _selected_node3ds().is_empty()
	var axes_idle := _is_axes_idle()

	if not freelook_active and _has_freelook_base:
		_has_freelook_base = false
		_freelook_offset = Vector3.ZERO

	var cur_prof := _active_profile_name()
	if cur_prof != _last_active_profile:
		_last_active_profile = cur_prof
		_update_horizon_button()
		if axes_idle and _profile_lock_horizon(cur_prof) and _owning_camera:
			_start_roll_unwind(camera)

	var use_wasd := (_nav_mode == NavMode.AUTO and (not has_selection or freelook_active))
	if use_wasd:
		if _owning_camera:
			_start_roll_unwind(camera)
		_auto_pivot_dirty = true
		_auto_free_space_pivot = false
		_last_auto_sel_key = 0
		_last_auto_sel_center = Vector3.INF
		_was_idle = true
		_release_requested = false
		if mmb_held:
			if _unwinding_roll:
				_step_roll_unwind(viewport, camera, dt)
			return
		var base_tx := camera.global_transform
		var moved := false
		if not axes_idle:
			var move := _compute_wasd_move(base_tx.basis, _axes[0], _axes[1], _axes[2], _axes[3], _axes[4], dt)
			if not move.is_zero_approx():
				moved = true
				if freelook_active:
					_freelook_offset += move
				else:
					base_tx.origin += move
					camera.global_transform = base_tx
					_expected_origin = base_tx.origin
					_expected_back = base_tx.basis.z.normalized()
		if freelook_active and not _freelook_offset.is_zero_approx():
			_freelook_base_tx = base_tx
			_applied_freelook_tx = Transform3D(base_tx.basis, base_tx.origin + _freelook_offset)
			_has_freelook_base = true
			camera.global_transform = _applied_freelook_tx
			_expected_origin = _applied_freelook_tx.origin
			_expected_back = _applied_freelook_tx.basis.z.normalized()
		_view_loc = camera.global_position - camera.global_basis.z.normalized() * _view_dist
		if _unwinding_roll:
			_step_roll_unwind(viewport, camera, dt)
		elif moved or _has_freelook_base:
			_set_render_camera_tx(camera, camera.global_transform)
			if moved:
				_request_viewport_redraw(viewport)
		return

	if _has_freelook_base:
		_has_freelook_base = false
		_freelook_offset = Vector3.ZERO

	if (mouse_mask & NAV_MOUSE_MASK) != 0 or _release_requested:
		if _owning_camera:
			_start_roll_unwind(camera)
		_has_view_state = false
		_was_idle = true
		_release_requested = false
		if _unwinding_roll:
			_step_roll_unwind(viewport, camera, dt)
		return

	if axes_idle:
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
	_auto_free_space_pivot = false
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


func _compute_next_basis(basis: Basis, rx: float, ry: float, rz: float, rot_rate: float, dt: float, mode_sign: float, lock_horizon: bool) -> Basis:
	if lock_horizon:
		var forward := -basis.z.normalized()
		var cur_pitch := asin(clampf(forward.y, -1.0, 1.0))
		var cur_yaw := atan2(-basis.x.z, basis.x.x) if absf(forward.y) > 0.999 else atan2(-forward.x, -forward.z)
		var level_prev := Basis.from_euler(Vector3(cur_pitch, cur_yaw, 0.0))
		var cur_roll := atan2(basis.x.dot(level_prev.y), basis.x.dot(level_prev.x))
		var next_roll := lerpf(cur_roll, 0.0, 1.0 - exp(-ROLL_UNWIND_RATE * dt))
		if absf(next_roll) < 0.002:
			next_roll = 0.0
		var new_pitch := clampf(cur_pitch + (-rx) * mode_sign * rot_rate * dt, -1.535, 1.535)
		var new_yaw := cur_yaw + (rz * mode_sign * rot_rate * dt)
		var next_level := Basis.from_euler(Vector3(new_pitch, new_yaw, 0.0))
		return (next_level * Basis(Vector3.BACK, next_roll)).orthonormalized()

	var omega := (
		basis.x.normalized() * ((-rx) * mode_sign)
		+ basis.y.normalized() * (rz * mode_sign)
		+ basis.z.normalized() * ((-ry) * mode_sign)
	)
	var mag := omega.length()
	if mag < 1e-6:
		return basis
	var q := Quaternion(omega / mag, mag * rot_rate * dt)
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
		_auto_free_space_pivot = false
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

	var sel_off := _pivot_screen_offset(camera, viewport, eye, sel_center)
	var sel_behind: bool = sel_off[0]
	var sel_r: float = sel_off[1]
	var sel_in_view := (not sel_behind and sel_r <= 0.65)
	var free_floor := clampf(maxf(absf(eye.y) * 1.5, FREE_SPACE_MIN_DIST), FREE_SPACE_MIN_DIST, MAX_ORBIT_DIST)
	var front_any := _raycast_front_geometry_dist(eye, forward)
	var min_free_dist := clampf(front_any, MIN_REF_DIST, free_floor) if is_finite(front_any) else free_floor

	if _was_idle or _auto_pivot_dirty:
		var hit := _raycast_selected_surface(camera, roots, eye, right, up, forward)
		if hit.is_finite():
			_auto_surface_pivot = hit
			_auto_free_space_pivot = false
		elif not sel_changed and _auto_surface_pivot.is_finite() and not _auto_free_space_pivot:
			var off_info := _pivot_screen_offset(camera, viewport, eye, _auto_surface_pivot)
			var behind_idle: bool = off_info[0]
			var r_idle: float = off_info[1]
			if not behind_idle and r_idle <= 0.35:
				_auto_free_space_pivot = false
			elif sel_in_view:
				_auto_surface_pivot = sel_center
				_auto_free_space_pivot = false
			else:
				_auto_surface_pivot = eye + forward * maxf(_view_dist, min_free_dist)
				_auto_free_space_pivot = true
		elif sel_in_view:
			_auto_surface_pivot = sel_center
			_auto_free_space_pivot = false
		else:
			_auto_surface_pivot = eye + forward * maxf(_view_dist, min_free_dist)
			_auto_free_space_pivot = true
		_auto_pivot_dirty = false
		snap_dist = true
	elif _auto_free_space_pivot:
		var hit := _raycast_selected_surface(camera, roots, eye, right, up, forward)
		if hit.is_finite():
			_auto_surface_pivot = hit
			_auto_free_space_pivot = false
			snap_dist = true
		elif sel_in_view:
			_auto_surface_pivot = _auto_surface_pivot.lerp(sel_center, 1.0 - exp(-10.0 * dt))
			_auto_free_space_pivot = false
		else:
			_auto_surface_pivot = eye + forward * maxf(_view_dist, min_free_dist)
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
				if sel_in_view:
					_auto_surface_pivot = (
						sel_center if behind else _auto_surface_pivot.lerp(sel_center, 1.0 - exp(-8.0 * dt))
					)
				else:
					var d_keep := clampf(maxf(eye.distance_to(_auto_surface_pivot), min_free_dist), min_free_dist, MAX_ORBIT_DIST)
					_auto_surface_pivot = eye + forward * d_keep
					_auto_free_space_pivot = true

	var cfg: Dictionary = _mode_cfg["object"]
	var pan_speed: float = cfg["pan_speed"]
	var pan_accel: float = cfg["pan_accel"]
	var zoom_speed: float = cfg["zoom_speed"]
	var rot_speed: float = cfg["rotate_speed"]
	var sx_t := -1.0 if bool(cfg["inv_pan_x"]) else 1.0
	var sy_t := -1.0 if bool(cfg["inv_pan_y"]) else 1.0
	var sz_t := -1.0 if bool(cfg["inv_pan_z"]) else 1.0
	var sx_r := -1.0 if bool(cfg["inv_rot_x"]) else 1.0
	var sy_r := -1.0 if bool(cfg["inv_rot_y"]) else 1.0
	var sz_r := -1.0 if bool(cfg["inv_rot_z"]) else 1.0

	var pivot := _auto_surface_pivot if _auto_surface_pivot.is_finite() else sel_center
	var target_ref := (
		maxf(maxf(eye.distance_to(pivot), _view_dist), min_free_dist)
		if _auto_free_space_pivot
		else maxf(eye.distance_to(pivot), MIN_REF_DIST)
	)
	if snap_dist or _was_idle:
		_smoothed_auto_dist = target_ref
	else:
		_smoothed_auto_dist = lerpf(_smoothed_auto_dist, target_ref, 1.0 - exp(-12.0 * dt))
	var ref_dist := _smoothed_auto_dist

	var new_basis := _compute_next_basis(old_basis, rx * sx_r, ry * sz_r, rz * sy_r, BASE_ROTATE_SPEED * rot_speed, dt, 1.0, bool(cfg["lock_horizon"]))
	var new_back := new_basis.z.normalized()
	var q_delta := (new_basis * old_basis.transposed()).orthonormalized().get_rotation_quaternion()

	var pan_mag := Vector2(tx, tz).length()
	var pan_boost := 1.0 + pan_accel * pan_mag * pan_mag
	var pan := (-old_basis.x * (tx * sx_t) + old_basis.y * (tz * sz_t)) * (ref_dist * BASE_PAN_SPEED * pan_speed * pan_boost * dt)
	eye = pivot + q_delta * (eye - pivot) + pan

	var zoom_scale := exp(-(ty * sy_t) * BASE_ZOOM_SPEED * zoom_speed * dt)
	var dolly_delta := ref_dist * (zoom_scale - 1.0)
	eye += new_back * dolly_delta

	if _auto_free_space_pivot:
		var base_d := maxf(_view_dist, min_free_dist)
		var next_d := base_d + dolly_delta
		if next_d < min_free_dist:
			next_d = min_free_dist
		_view_dist = clampf(next_d, min_free_dist, MAX_ORBIT_DIST)
		_auto_surface_pivot = eye - new_back * _view_dist
		_view_loc = _auto_surface_pivot
	else:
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

	var cfg: Dictionary = _mode_cfg["object"]
	var pan_speed: float = cfg["pan_speed"]
	var pan_accel: float = cfg["pan_accel"]
	var zoom_speed: float = cfg["zoom_speed"]
	var rot_speed: float = cfg["rotate_speed"]
	var sx_t := -1.0 if bool(cfg["inv_pan_x"]) else 1.0
	var sy_t := -1.0 if bool(cfg["inv_pan_y"]) else 1.0
	var sz_t := -1.0 if bool(cfg["inv_pan_z"]) else 1.0
	var sx_r := -1.0 if bool(cfg["inv_rot_x"]) else 1.0
	var sy_r := -1.0 if bool(cfg["inv_rot_y"]) else 1.0
	var sz_r := -1.0 if bool(cfg["inv_rot_z"]) else 1.0

	var old_basis := _cam_tx.basis
	var new_basis := _compute_next_basis(old_basis, rx * sx_r, ry * sz_r, rz * sy_r, BASE_ROTATE_SPEED * rot_speed, dt, 1.0, bool(cfg["lock_horizon"]))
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
	var pan_mag := Vector2(tx, tz).length()
	var pan_boost := 1.0 + pan_accel * pan_mag * pan_mag
	var pan := (-old_basis.x * (tx * sx_t) + old_basis.y * (tz * sz_t)) * (ref_dist * BASE_PAN_SPEED * pan_speed * pan_boost * dt)
	eye = pivot + q_delta * (eye - pivot) + pan

	var zoom_scale := exp(-(ty * sy_t) * BASE_ZOOM_SPEED * zoom_speed * dt)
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


func _compute_wasd_move(
	b: Basis,
	tx: float,
	ty: float,
	tz: float,
	rx: float,
	ry: float,
	dt: float
) -> Vector3:
	var cfg: Dictionary = _mode_cfg["fly"]
	var pan_speed: float = cfg["pan_speed"]
	var pan_accel: float = cfg["pan_accel"]
	var fwd_speed: float = cfg["zoom_speed"]
	var sx_t := -1.0 if bool(cfg["inv_pan_x"]) else 1.0
	var sy_t := -1.0 if bool(cfg["inv_pan_y"]) else 1.0
	var sz_t := -1.0 if bool(cfg["inv_pan_z"]) else 1.0
	var sx_r := -1.0 if bool(cfg["inv_rot_x"]) else 1.0
	var sz_r := -1.0 if bool(cfg["inv_rot_z"]) else 1.0

	var raw_stick := Vector2(
		tx * sx_t + (-ry) * sz_r,
		(-ty) * sy_t + (-rx) * sx_r
	)
	var stick := raw_stick.limit_length(1.0)
	var horiz_mag := stick.length()

	var raw_up := (-tz) * sz_t
	var dz_up := 0.05 + 0.18 * horiz_mag
	var up_val := 0.0
	if absf(raw_up) > dz_up:
		up_val = signf(raw_up) * clampf((absf(raw_up) - dz_up) / (1.0 - dz_up), 0.0, 1.0)

	var move_mag := Vector3(stick.x, up_val, stick.y).limit_length(1.0).length()
	if move_mag < 1e-5:
		return Vector3.ZERO

	var scheme := _read_editor_freelook_scheme()
	var forward_dir := -b.z.normalized()
	if scheme == 2:
		var flat_fwd := Vector3(forward_dir.x, 0.0, forward_dir.z)
		if flat_fwd.length_squared() > 1e-6:
			forward_dir = flat_fwd.normalized()
	var right_dir := b.x.normalized()
	var up_dir := Vector3.UP if (scheme == 1 or scheme == 2) else b.y.normalized()

	var move_boost := 1.0 + pan_accel * move_mag * move_mag
	var speed := _freelook_speed * WASD_SPEED_MULT * move_boost
	var dir := (
		right_dir * (stick.x * pan_speed)
		+ up_dir * (up_val * pan_speed)
		+ forward_dir * (stick.y * fwd_speed)
	)
	return dir * (speed * dt)


func _apply_fly(tx: float, ty: float, tz: float, rx: float, ry: float, rz: float, dt: float) -> void:
	var cfg: Dictionary = _mode_cfg["fly"]
	var pan_speed: float = cfg["pan_speed"]
	var pan_accel: float = cfg["pan_accel"]
	var fwd_speed: float = cfg["zoom_speed"]
	var rot_speed: float = cfg["rotate_speed"]
	var sx_t := -1.0 if bool(cfg["inv_pan_x"]) else 1.0
	var sy_t := -1.0 if bool(cfg["inv_pan_y"]) else 1.0
	var sz_t := -1.0 if bool(cfg["inv_pan_z"]) else 1.0
	var sx_r := -1.0 if bool(cfg["inv_rot_x"]) else 1.0
	var sy_r := -1.0 if bool(cfg["inv_rot_y"]) else 1.0
	var sz_r := -1.0 if bool(cfg["inv_rot_z"]) else 1.0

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

	var move_mag := Vector3(tx, ty, tz).length()
	var move_boost := 1.0 + pan_accel * move_mag * move_mag
	var lateral := (b.x * (tx * sx_t) - b.y * (tz * sz_t)) * (BASE_PAN_SPEED * pan_speed)
	var forward_vec := (b.z * (ty * sy_t)) * (BASE_FLY_FWD_SPEED * fwd_speed)
	var move := (lateral + forward_vec) * (_fly_scale * move_boost * dt)
	_cam_tx.origin += move
	_cam_tx.basis = _compute_next_basis(b, rx * sx_r, ry * sz_r, rz * sy_r, BASE_ROTATE_SPEED * rot_speed, dt, -1.0, bool(cfg["lock_horizon"]))
	_view_dist = _fly_scale
	_view_loc = _cam_tx.origin - _cam_tx.basis.z.normalized() * _view_dist
