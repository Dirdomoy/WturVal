import math
import socket
import struct
import time

import bpy
from bpy.props import BoolProperty, EnumProperty, FloatProperty, IntProperty
from bpy_extras.view3d_utils import location_3d_to_region_2d
from mathutils import Quaternion, Vector

IS_BLENDER_280 = bpy.app.version >= (2, 80, 0)
IS_BLENDER_291 = bpy.app.version >= (2, 91, 0)

if IS_BLENDER_280:
    import gpu
    from gpu_extras.batch import batch_for_shader
else:
    import bgl

bl_info = {
    "name": "WturVal SpaceMouse",
    "author": "WturVal",
    "version": (0, 4, 0),
    "blender": (2, 79, 0),
    "location": "View3D > Sidebar (N) > WturVal",
    "description": "Smooth 6DoF viewport navigation from WturVal daemon over local UDP",
    "category": "3D View",
}

PACKET_MAGIC = b"WTV1"
PACKET_STRUCT = struct.Struct("<4s6f")
WATCHDOG_TIMEOUT_SECS = 0.15
MIN_REF_DIST = 0.5
MAX_ORBIT_DIST = 1000000.0
PIVOT_HOLD_SECS = 0.35
PIVOT_FADE_SECS = 0.25
ACTIVE_TIMER_INTERVAL = 0.001
IDLE_TIMER_INTERVAL = 0.015
INPUT_SMOOTH_TAU = 0.005
STOP_SMOOTH_TAU = 0.0025
RAYCAST_INTERVAL_SECS = 0.025
_TWO_PI = 2.0 * math.pi
_UNIT_CIRCLE = tuple(
    (math.cos(i * _TWO_PI / 16.0), math.sin(i * _TWO_PI / 16.0)) for i in range(16)
)
_RETICLE_DIRS_8 = (
    (1.0, 0.0),
    (-1.0, 0.0),
    (0.0, 1.0),
    (0.0, -1.0),
    (0.70710678, 0.70710678),
    (-0.70710678, 0.70710678),
    (0.70710678, -0.70710678),
    (-0.70710678, -0.70710678),
)

_sock = None
_bound_port = None
_axes = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
_last_packet_time = 0.0
_last_tick_time = 0.0
_disabled_ndof_items = []
_surface_pivot = None
_surface_pivot_dirty = True
_was_idle = True
_last_sel_signature = ()
_draw_handler = None
_active_pivot = None
_last_active_nav_time = 0.0
_smoothed_ref_dist = 5.0
_smoothed_axes = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
_cached_ray_hit = None
_last_raycast_time = 0.0
_modal_running = False
_modal_stop_requested = False


def _matmul(a, b):
    if IS_BLENDER_280:
        return a @ b
    return a * b


def _get_prefs():
    prefs_root = getattr(bpy.context, "preferences", None)
    if prefs_root is None:
        prefs_root = getattr(bpy.context, "user_preferences", None)
    if prefs_root is None:
        return None
    addon = prefs_root.addons.get(__package__ or __name__)
    return addon.preferences if addon else None


def _set_native_ndof_enabled(enable):
    global _disabled_ndof_items
    wm = getattr(bpy.context, "window_manager", None)
    if wm is None:
        return
    kc = wm.keyconfigs.user
    if kc is None:
        return

    if not enable:
        _disabled_ndof_items.clear()
        for km in kc.keymaps:
            for kmi in km.keymap_items:
                if kmi.active and (kmi.idname.startswith("view3d.ndof_") or "NDOF" in kmi.type):
                    _disabled_ndof_items.append((km.name, kmi.id))
                    kmi.active = False
    else:
        for km_name, kmi_id in _disabled_ndof_items:
            km = kc.keymaps.get(km_name)
            if km is not None:
                kmi = km.keymap_items.from_id(kmi_id)
                if kmi is not None:
                    kmi.active = True
        _disabled_ndof_items.clear()


def _close_socket():
    global _sock, _bound_port
    if _sock is not None:
        try:
            _sock.close()
        except OSError:
            pass
    _sock = None
    _bound_port = None


def _ensure_socket(port):
    global _sock, _bound_port
    if _sock is not None and _bound_port == port:
        return True
    _close_socket()
    try:
        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(("127.0.0.1", port))
        sock.setblocking(False)
        _sock = sock
        _bound_port = port
        return True
    except OSError:
        _sock = None
        _bound_port = None
        return False


def _poll_udp(now):
    global _axes, _last_packet_time
    prefs = _get_prefs()
    port = prefs.udp_port if prefs else 38412
    if not _ensure_socket(port) or _sock is None:
        return

    latest = None
    while True:
        try:
            data, _ = _sock.recvfrom(128)
        except BlockingIOError:
            break
        except OSError:
            break
        if len(data) == PACKET_STRUCT.size:
            magic, tx, ty, tz, rx, ry, rz = PACKET_STRUCT.unpack(data)
            if magic == PACKET_MAGIC:
                latest = (tx, ty, tz, rx, ry, rz)

    if latest is not None:
        _axes = latest
        _last_packet_time = now
    elif now - _last_packet_time > WATCHDOG_TIMEOUT_SECS:
        _axes = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0)


def _object_world_center(obj):
    if hasattr(obj, "bound_box") and obj.bound_box:
        acc = Vector((0.0, 0.0, 0.0))
        for corner in obj.bound_box:
            acc += _matmul(obj.matrix_world, Vector(corner))
        return acc / 8.0
    return obj.matrix_world.translation.copy()


def _selected_bbox_center():
    selected = getattr(bpy.context, "selected_objects", None) or []
    if selected:
        acc = Vector((0.0, 0.0, 0.0))
        for obj in selected:
            acc += _object_world_center(obj)
        return acc / float(len(selected))

    active = getattr(bpy.context, "active_object", None)
    if active is not None:
        return _object_world_center(active)

    return None


def _scene_raycast(scene, origin, direction, distance=10000.0):
    if IS_BLENDER_291:
        return scene.ray_cast(
            bpy.context.evaluated_depsgraph_get(), origin, direction, distance=distance
        )
    if IS_BLENDER_280:
        return scene.ray_cast(bpy.context.view_layer, origin, direction, distance=distance)
    return scene.ray_cast(origin, direction, distance)


def _raycast_viewport_center(eye, right, up, back, rv3d):
    scene = getattr(bpy.context, "scene", None)
    if scene is None:
        return None
    try:
        forward = -back.normalized()
        is_persp = rv3d.is_perspective
        ortho_span = max(rv3d.view_distance, 0.1)
        ortho_origin = rv3d.view_location + back.normalized() * max(ortho_span * 4.0, 100.0)

        orig0 = eye + forward * 0.02 if is_persp else ortho_origin
        res = _scene_raycast(scene, orig0, forward, 10000.0)
        if res[0]:
            return res[1].copy()

        # Center-priority reticle rings: innermost ring with a hit wins; closest depth breaks ties.
        for s in (0.03, 0.065, 0.11):
            best_loc = None
            best_dist = 10000.0
            for dx, dy in _RETICLE_DIRS_8:
                if is_persp:
                    ray_dir = (forward + right * (dx * s) + up * (dy * s)).normalized()
                    ray_orig = eye + ray_dir * 0.02
                else:
                    ray_dir = forward
                    ray_orig = ortho_origin + (right * dx + up * dy) * (s * ortho_span)
                res = _scene_raycast(scene, ray_orig, ray_dir, 10000.0)
                if res[0]:
                    loc = res[1]
                    d = (loc - ray_orig).dot(forward)
                    if 0.0 < d < best_dist:
                        best_dist = d
                        best_loc = loc.copy()
            if best_loc is not None:
                return best_loc
        return None
    except RuntimeError:
        return None


def _pivot_screen_offset(region, rv3d, eye, forward, pt_3d):
    to_p = pt_3d - eye
    if rv3d.is_perspective and to_p.dot(forward) <= 0.05:
        return True, 1.0
    if region is not None and region.width > 1 and region.height > 1:
        pt_2d = location_3d_to_region_2d(region, rv3d, pt_3d)
        if pt_2d is None:
            return True, 1.0
        nx = (pt_2d.x / float(region.width)) - 0.5
        ny = (pt_2d.y / float(region.height)) - 0.5
        return False, math.hypot(nx, ny)
    dist = to_p.length
    if dist < 1e-6:
        return False, 0.0
    cos_a = max(-1.0, min(1.0, to_p.dot(forward) / dist))
    return False, math.sqrt(max(0.0, 1.0 - cos_a * cos_a))


def _resolve_pivot(region, rv3d, prefs, eye, right, up, back, rot_mag, trans_mag, dt, now):
    global _surface_pivot, _surface_pivot_dirty, _last_sel_signature, _cached_ray_hit, _last_raycast_time

    if prefs.pivot_mode == "VIEW":
        return rv3d.view_location.copy(), False, False

    sel_objs = getattr(bpy.context, "selected_objects", None) or []
    sel_sig = tuple(o.name for o in sel_objs)
    sel_changed = sel_sig != _last_sel_signature
    if sel_changed:
        _last_sel_signature = sel_sig

    if prefs.pivot_mode == "OBJECT":
        center = _selected_bbox_center()
        return (center, True, sel_changed) if center is not None else (rv3d.view_location.copy(), False, False)

    if sel_changed:
        _surface_pivot_dirty = True

    forward = -back.normalized()
    if _was_idle or _surface_pivot_dirty:
        hit = _raycast_viewport_center(eye, right, up, back, rv3d)
        _cached_ray_hit = hit
        _last_raycast_time = now
        if hit is not None:
            _surface_pivot = hit
        elif not sel_changed and _surface_pivot is not None:
            behind, r_screen = _pivot_screen_offset(region, rv3d, eye, forward, _surface_pivot)
            if behind or r_screen > 0.32:
                prev_d = min(max((eye - _surface_pivot).length, MIN_REF_DIST), MAX_ORBIT_DIST)
                _surface_pivot = eye + forward * prev_d
        else:
            _surface_pivot = _selected_bbox_center()
        _surface_pivot_dirty = False
        return (
            (_surface_pivot.copy(), True, True)
            if _surface_pivot is not None
            else (rv3d.view_location.copy(), False, True)
        )

    behind, r_screen = (
        _pivot_screen_offset(region, rv3d, eye, forward, _surface_pivot)
        if _surface_pivot is not None
        else (True, 1.0)
    )
    need_reacquire = (
        _surface_pivot is None
        or behind
        or r_screen > 0.18
        or (trans_mag >= 0.035 and trans_mag >= rot_mag * 0.85)
    )
    if need_reacquire:
        if _surface_pivot is None or behind or (now - _last_raycast_time >= RAYCAST_INTERVAL_SECS):
            _cached_ray_hit = _raycast_viewport_center(eye, right, up, back, rv3d)
            _last_raycast_time = now
        hit = _cached_ray_hit
        if hit is not None:
            if _surface_pivot is None or behind:
                _surface_pivot = hit
            else:
                off_factor = min(max((r_screen - 0.12) * 3.5, 0.0), 1.0)
                rate = 12.0 + 18.0 * off_factor
                _surface_pivot = _surface_pivot.lerp(hit, 1.0 - math.exp(-rate * dt))
        elif _surface_pivot is not None and (behind or r_screen > 0.30):
            prev_d = min(max((eye - _surface_pivot).length, MIN_REF_DIST), MAX_ORBIT_DIST)
            sky_anchor = eye + forward * prev_d
            _surface_pivot = (
                sky_anchor if behind else _surface_pivot.lerp(sky_anchor, 1.0 - math.exp(-8.0 * dt))
            )

    if _surface_pivot is not None:
        return _surface_pivot.copy(), True, False

    center = _selected_bbox_center()
    return (center, True, False) if center is not None else (rv3d.view_location.copy(), False, False)


def _compute_rotation_delta(rot, rx, ry, rz, rot_scale, prefs, mode_sign):
    right = _matmul(rot, Vector((1.0, 0.0, 0.0)))
    up = _matmul(rot, Vector((0.0, 1.0, 0.0)))
    back = _matmul(rot, Vector((0.0, 0.0, 1.0)))
    yaw_axis = Vector((0.0, 0.0, 1.0)) if prefs.lock_horizon else up

    sx = -1.0 if prefs.invert_rot_x else 1.0
    sy = -1.0 if prefs.invert_rot_y else 1.0
    sz = -1.0 if prefs.invert_rot_z else 1.0

    # OBJECT mode (mode_sign = +1.0): wx = -rx, wy = +rz, wz = -ry.
    wx = (-rx) * mode_sign * sx
    wy = rz * mode_sign * sy
    wz = 0.0 if prefs.lock_horizon else (-ry) * mode_sign * sz

    omega = right * wx + yaw_axis * wy + back * wz
    mag = omega.length
    if mag < 1e-6:
        return Quaternion((1.0, 0.0, 0.0, 0.0))
    return Quaternion(omega / mag, mag * rot_scale)


def _ring_tris(cx, cy, r_in, r_out):
    verts = []
    n = len(_UNIT_CIRCLE)
    for i in range(n):
        c0, s0 = _UNIT_CIRCLE[i]
        c1, s1 = _UNIT_CIRCLE[(i + 1) % n]
        ox0, oy0 = cx + c0 * r_out, cy + s0 * r_out
        ox1, oy1 = cx + c1 * r_out, cy + s1 * r_out
        if r_in <= 0.0:
            verts.extend(((cx, cy, 0.0), (ox0, oy0, 0.0), (ox1, oy1, 0.0)))
        else:
            ix0, iy0 = cx + c0 * r_in, cy + s0 * r_in
            ix1, iy1 = cx + c1 * r_in, cy + s1 * r_in
            verts.extend(((ix0, iy0, 0.0), (ox0, oy0, 0.0), (ox1, oy1, 0.0)))
            verts.extend(((ix0, iy0, 0.0), (ox1, oy1, 0.0), (ix1, iy1, 0.0)))
    return verts


def _draw_pivot_overlay():
    prefs = _get_prefs()
    if prefs is None or not prefs.show_pivot or _active_pivot is None:
        return

    elapsed = time.perf_counter() - _last_active_nav_time
    if elapsed < 0.0 or elapsed > PIVOT_HOLD_SECS + PIVOT_FADE_SECS:
        return

    alpha = 1.0 if elapsed <= PIVOT_HOLD_SECS else max(0.0, 1.0 - (elapsed - PIVOT_HOLD_SECS) / PIVOT_FADE_SECS)
    region = getattr(bpy.context, "region", None)
    rv3d = getattr(bpy.context, "region_data", None)
    if region is None or rv3d is None:
        return

    pt = location_3d_to_region_2d(region, rv3d, _active_pivot)
    if pt is None:
        return

    halo_verts = _ring_tris(pt.x, pt.y, 4.2, 8.8)
    fg_verts = _ring_tris(pt.x, pt.y, 5.2, 7.6) + _ring_tris(pt.x, pt.y, 0.0, 2.3)

    if IS_BLENDER_280:
        shader = gpu.shader.from_builtin("UNIFORM_COLOR")
        halo_batch = batch_for_shader(shader, "TRIS", {"pos": halo_verts})
        fg_batch = batch_for_shader(shader, "TRIS", {"pos": fg_verts})

        gpu.state.blend_set("ALPHA")
        try:
            shader.bind()
            shader.uniform_float("color", (0.0, 0.0, 0.0, 0.45 * alpha))
            halo_batch.draw(shader)
            shader.uniform_float("color", (0.15, 0.78, 1.0, 0.92 * alpha))
            fg_batch.draw(shader)
        finally:
            gpu.state.blend_set("NONE")
    else:
        bgl.glEnable(bgl.GL_BLEND)
        bgl.glBlendFunc(bgl.GL_SRC_ALPHA, bgl.GL_ONE_MINUS_SRC_ALPHA)
        try:
            bgl.glColor4f(0.0, 0.0, 0.0, 0.45 * alpha)
            bgl.glBegin(bgl.GL_TRIANGLES)
            for vx, vy, _vz in halo_verts:
                bgl.glVertex2f(vx, vy)
            bgl.glEnd()

            bgl.glColor4f(0.15, 0.78, 1.0, 0.92 * alpha)
            bgl.glBegin(bgl.GL_TRIANGLES)
            for vx, vy, _vz in fg_verts:
                bgl.glVertex2f(vx, vy)
            bgl.glEnd()
        finally:
            bgl.glDisable(bgl.GL_BLEND)


def _apply_to_viewports(dt, now):
    global _was_idle, _active_pivot, _last_active_nav_time, _smoothed_ref_dist, _smoothed_axes, _cached_ray_hit
    prefs = _get_prefs()
    if prefs is None:
        return False

    wm = getattr(bpy.context, "window_manager", None)
    raw_idle = all(abs(v) < 1e-5 for v in _axes)
    tau = STOP_SMOOTH_TAU if raw_idle else INPUT_SMOOTH_TAU
    alpha = 1.0 - math.exp(-dt / tau)
    next_axes = []
    for s_val, r_val in zip(_smoothed_axes, _axes):
        v = s_val + (r_val - s_val) * alpha
        if raw_idle and abs(v) < 1e-4:
            v = 0.0
        next_axes.append(v)
    _smoothed_axes = (
        next_axes[0],
        next_axes[1],
        next_axes[2],
        next_axes[3],
        next_axes[4],
        next_axes[5],
    )
    tx, ty, tz, rx, ry, rz = _smoothed_axes
    trans_mag = math.sqrt(tx * tx + ty * ty + tz * tz)
    rot_mag = math.sqrt(rx * rx + ry * ry + rz * rz)
    if trans_mag < 1e-5 and rot_mag < 1e-5:
        _was_idle = True
        _cached_ray_hit = None
        if wm is not None and prefs.show_pivot and _active_pivot is not None:
            elapsed = now - _last_active_nav_time
            if 0.0 <= elapsed <= PIVOT_HOLD_SECS + PIVOT_FADE_SECS + 0.05:
                for window in wm.windows:
                    screen = window.screen
                    if screen is None:
                        continue
                    for area in screen.areas:
                        if area.type == "VIEW_3D":
                            area.tag_redraw()
                return True
        return False

    if wm is None:
        return False

    move_scale = prefs.move_speed * dt
    pan_mag = min(math.hypot(tx, tz), 1.0)
    fly_mag = min(trans_mag, 1.0)
    pan_boost = 1.0 + prefs.pan_accel * pan_mag * pan_mag
    fly_boost = 1.0 + prefs.pan_accel * fly_mag * fly_mag
    rot_scale = prefs.rotate_speed * 5.0 * dt
    pan_sx = -1.0 if prefs.invert_pan_x else 1.0
    pan_sy = -1.0 if prefs.invert_pan_y else 1.0
    pan_sz = -1.0 if prefs.invert_pan_z else 1.0

    for window in wm.windows:
        screen = window.screen
        if screen is None:
            continue
        for area in screen.areas:
            if area.type != "VIEW_3D":
                continue
            space = area.spaces.active
            if space is None or space.type != "VIEW_3D":
                continue
            rv3d = space.region_3d
            if rv3d is None:
                continue
            window_region = next((r for r in area.regions if r.type == "WINDOW"), None)

            rot = rv3d.view_rotation.copy()
            right = _matmul(rot, Vector((1.0, 0.0, 0.0)))
            up = _matmul(rot, Vector((0.0, 1.0, 0.0)))
            back = _matmul(rot, Vector((0.0, 0.0, 1.0)))
            eye = rv3d.view_location + back * rv3d.view_distance

            if prefs.nav_mode == "FLY":
                _active_pivot = None
                q_delta = _compute_rotation_delta(rot, rx, ry, rz, rot_scale, prefs, -1.0)
                eye += (
                    right * (tx * pan_sx)
                    + up * (tz * pan_sz)
                    + back * (ty * pan_sy)
                ) * (max(rv3d.view_distance, MIN_REF_DIST) * 1.6 * move_scale * fly_boost)
                new_rot = _matmul(q_delta, rot).normalized()
                rv3d.view_rotation = new_rot
                rv3d.view_location = eye - _matmul(new_rot, Vector((0.0, 0.0, 1.0))) * rv3d.view_distance
            elif prefs.nav_mode == "CAMERA":
                _active_pivot = None
                q_delta = _compute_rotation_delta(rot, rx, ry, rz, rot_scale, prefs, -1.0)
                new_rot = _matmul(q_delta, rot).normalized()
                new_back = _matmul(new_rot, Vector((0.0, 0.0, 1.0)))
                zoom_factor = math.exp(ty * pan_sy * prefs.zoom_speed * 3.5 * dt)
                if rv3d.is_perspective:
                    ref_dist = max(rv3d.view_distance, MIN_REF_DIST)
                    pan_delta = (right * (tx * pan_sx) + up * (tz * pan_sz)) * (ref_dist * 1.6 * move_scale * pan_boost)
                    dolly_delta = ref_dist * (zoom_factor - 1.0)
                    eye += pan_delta + new_back * dolly_delta
                    new_dist = min(max(rv3d.view_distance + dolly_delta, MIN_REF_DIST), MAX_ORBIT_DIST)
                    rv3d.view_rotation = new_rot
                    rv3d.view_distance = new_dist
                    rv3d.view_location = eye - new_back * new_dist
                else:
                    ref_dist = max(rv3d.view_distance, 0.1)
                    rv3d.view_location += (right * (tx * pan_sx) + up * (tz * pan_sz)) * (ref_dist * 1.6 * move_scale * pan_boost)
                    rv3d.view_rotation = new_rot
                    rv3d.view_distance = min(max(rv3d.view_distance * zoom_factor, 0.05), MAX_ORBIT_DIST)
            else:
                # OBJECT mode (matches 3DxWare / Plasticity: puck holds the model; Auto Surface orbits geometry).
                pivot, has_obj_pivot, snap_dist = _resolve_pivot(
                    window_region, rv3d, prefs, eye, right, up, back, rot_mag, trans_mag, dt, now
                )
                _active_pivot = pivot.copy()
                _last_active_nav_time = now
                q_delta = _compute_rotation_delta(rot, rx, ry, rz, rot_scale, prefs, 1.0)
                new_rot = _matmul(q_delta, rot).normalized()
                new_back = _matmul(new_rot, Vector((0.0, 0.0, 1.0)))
                zoom_factor = math.exp(-ty * pan_sy * prefs.zoom_speed * 3.5 * dt)
                if rv3d.is_perspective:
                    target_ref_dist = (
                        max((eye - pivot).length, MIN_REF_DIST)
                        if has_obj_pivot
                        else max(rv3d.view_distance, MIN_REF_DIST)
                    )
                    if snap_dist or _was_idle:
                        _smoothed_ref_dist = target_ref_dist
                    else:
                        _smoothed_ref_dist += (target_ref_dist - _smoothed_ref_dist) * (1.0 - math.exp(-12.0 * dt))
                    ref_dist = _smoothed_ref_dist
                    pan_delta = (-right * (tx * pan_sx) + up * (tz * pan_sz)) * (ref_dist * 1.6 * move_scale * pan_boost)
                    eye = pivot + _matmul(q_delta, eye - pivot) + pan_delta
                    dolly_delta = ref_dist * (zoom_factor - 1.0)
                    eye += new_back * dolly_delta
                    new_dist = (
                        min(max((eye - pivot).length, MIN_REF_DIST), MAX_ORBIT_DIST)
                        if has_obj_pivot
                        else min(max(rv3d.view_distance + dolly_delta, MIN_REF_DIST), MAX_ORBIT_DIST)
                    )
                    rv3d.view_rotation = new_rot
                    rv3d.view_distance = new_dist
                    rv3d.view_location = eye - new_back * new_dist
                else:
                    ref_dist = max(rv3d.view_distance, 0.1)
                    pan_delta = (-right * (tx * pan_sx) + up * (tz * pan_sz)) * (ref_dist * 1.6 * move_scale * pan_boost)
                    rv3d.view_location = pivot + _matmul(q_delta, rv3d.view_location - pivot) + pan_delta
                    rv3d.view_rotation = new_rot
                    rv3d.view_distance = min(max(rv3d.view_distance * zoom_factor, 0.05), MAX_ORBIT_DIST)

            area.tag_redraw()

    _was_idle = False
    return True


def _timer_tick():
    global _last_tick_time
    now = time.perf_counter()
    if _last_tick_time > 0.0:
        raw_dt = now - _last_tick_time
        max_dt = 0.008 if _was_idle else 0.05
        dt = min(max(raw_dt, 0.0005), max_dt)
    else:
        dt = 0.008
    _last_tick_time = now

    _poll_udp(now)
    active = _apply_to_viewports(dt, now)
    return ACTIVE_TIMER_INTERVAL if active else IDLE_TIMER_INTERVAL


def _on_disable_native_update(self, _context):
    _set_native_ndof_enabled(not self.disable_native_ndof)


_PREF_PROPS = {
    "udp_port": IntProperty(
        name="UDP Port",
        description="Local UDP port matching wturval-daemon Blender profile",
        default=38412,
        min=1024,
        max=65535,
    ),
    "nav_mode": EnumProperty(
        name="Navigation Mode",
        items=[
            ("OBJECT", "Object", "Puck moves the model in front of you (3DxWare / Plasticity style)"),
            ("CAMERA", "Camera", "Puck orbits the camera directly"),
            ("FLY", "Fly", "Fly camera freely through the 3D scene"),
        ],
        default="OBJECT",
    ),
    "pivot_mode": EnumProperty(
        name="Pivot Mode",
        items=[
            ("SURFACE", "Auto Surface", "Orbit the geometry surface at viewport center (like 3DxWare), falling back to selected object"),
            ("OBJECT", "Object Center", "Orbit the bounding-box center of the selected object"),
            ("VIEW", "View Center", "Orbit Blender's viewport focus point"),
        ],
        default="SURFACE",
    ),
    "show_pivot": BoolProperty(
        name="Show Pivot",
        description="Display the active 3D rotation pivot point while navigating",
        default=True,
    ),
    "lock_horizon": BoolProperty(
        name="Lock Horizon",
        description="Keep horizon level instead of free 6DoF roll",
        default=False,
    ),
    "move_speed": FloatProperty(name="Pan Speed", default=1.0, min=0.05, max=10.0),
    "pan_accel": FloatProperty(
        name="Pan Accel",
        description="Non-linear acceleration boost on strong puck deflection (0 = linear)",
        default=1.8,
        min=0.0,
        max=5.0,
    ),
    "rotate_speed": FloatProperty(name="Rotate Speed", default=1.0, min=0.05, max=10.0),
    "zoom_speed": FloatProperty(name="Zoom Speed", default=1.0, min=0.05, max=10.0),
    "invert_rot_x": BoolProperty(name="X", description="Invert Pitch (Rx)", default=False),
    "invert_rot_y": BoolProperty(name="Y", description="Invert Yaw (Rz / screen Y)", default=False),
    "invert_rot_z": BoolProperty(name="Z", description="Invert Roll (Ry / screen Z)", default=False),
    "invert_pan_x": BoolProperty(name="X", description="Invert Pan X", default=False),
    "invert_pan_y": BoolProperty(name="Y", description="Invert Zoom / Depth", default=False),
    "invert_pan_z": BoolProperty(name="Z", description="Invert Pan Up/Down", default=False),
    "disable_native_ndof": BoolProperty(
        name="Disable Native Blender NDOF",
        description="Disable built-in Raw Input NDOF bindings to prevent double camera motion",
        default=True,
        update=_on_disable_native_update,
    ),
}


class WturValPreferences(bpy.types.AddonPreferences):
    bl_idname = __package__ or __name__

    def draw(self, _context):
        _draw_settings(self.layout, self)


if IS_BLENDER_280:
    WturValPreferences.__annotations__ = dict(_PREF_PROPS)
else:
    for _prop_name, _prop_def in _PREF_PROPS.items():
        setattr(WturValPreferences, _prop_name, _prop_def)


def _draw_settings(layout, prefs):
    layout.prop(prefs, "nav_mode", expand=True)
    layout.prop(prefs, "pivot_mode")
    layout.prop(prefs, "show_pivot")
    layout.prop(prefs, "lock_horizon")
    layout.prop(prefs, "move_speed")
    layout.prop(prefs, "pan_accel")
    layout.prop(prefs, "rotate_speed")
    layout.prop(prefs, "zoom_speed")

    layout.label(text="Invert Axis (Rotation):")
    row = layout.row(align=True)
    row.prop(prefs, "invert_rot_x", toggle=True)
    row.prop(prefs, "invert_rot_y", toggle=True)
    row.prop(prefs, "invert_rot_z", toggle=True)

    layout.label(text="Invert Pan / Zoom:")
    row = layout.row(align=True)
    row.prop(prefs, "invert_pan_x", toggle=True)
    row.prop(prefs, "invert_pan_y", toggle=True)
    row.prop(prefs, "invert_pan_z", toggle=True)

    layout.prop(prefs, "udp_port")
    layout.prop(prefs, "disable_native_ndof")


def _start_modal_loop_279():
    global _modal_stop_requested
    if IS_BLENDER_280 or _modal_running:
        return False
    _modal_stop_requested = False
    try:
        res = bpy.ops.wturval.modal_loop("INVOKE_DEFAULT")
        return "RUNNING_MODAL" in res
    except Exception:
        return False


class WTURVAL_OT_modal_loop(bpy.types.Operator):
    bl_idname = "wturval.modal_loop"
    bl_label = "WturVal 6DoF Modal Loop"
    bl_options = {"INTERNAL"}

    _timer = None

    def modal(self, context, event):
        global _modal_running
        if _modal_stop_requested:
            wm = getattr(context, "window_manager", None)
            if wm is not None and self._timer is not None:
                wm.event_timer_remove(self._timer)
                self._timer = None
            _modal_running = False
            return {"CANCELLED"}
        if event.type == "TIMER":
            _timer_tick()
        return {"PASS_THROUGH"}

    def invoke(self, context, _event):
        global _modal_running
        if _modal_running:
            return {"CANCELLED"}
        wm = getattr(context, "window_manager", None)
        win = getattr(context, "window", None)
        if win is None and wm is not None and len(wm.windows) > 0:
            win = wm.windows[0]
        if wm is None or win is None:
            return {"CANCELLED"}
        self._timer = wm.event_timer_add(0.008, win)
        wm.modal_handler_add(self)
        _modal_running = True
        return {"RUNNING_MODAL"}


class WTURVAL_OT_reconnect(bpy.types.Operator):
    bl_idname = "wturval.reconnect"
    bl_label = "Reconnect UDP"

    def execute(self, _context):
        prefs = _get_prefs()
        port = prefs.udp_port if prefs else 38412
        _close_socket()
        ok = _ensure_socket(port)
        if not IS_BLENDER_280:
            _start_modal_loop_279()
        self.report(
            {"INFO"} if ok else {"WARNING"},
            "UDP 127.0.0.1:{} {}".format(port, "listening" if ok else "failed"),
        )
        return {"FINISHED"}


class VIEW3D_PT_wturval(bpy.types.Panel):
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_label = "WturVal SpaceMouse"

    def draw(self, _context):
        layout = self.layout
        prefs = _get_prefs()
        if prefs is None:
            layout.label(text="Preferences unavailable")
            return

        status = "UDP 127.0.0.1:{}".format(_bound_port) if _sock is not None else "UDP Disconnected"
        layout.label(text=status, icon="LINKED" if _sock is not None else "UNLINKED")
        _draw_settings(layout, prefs)
        layout.operator("wturval.reconnect", icon="FILE_REFRESH")


if IS_BLENDER_280:
    VIEW3D_PT_wturval.bl_category = "WturVal"


CLASSES = (
    WturValPreferences,
    WTURVAL_OT_modal_loop,
    WTURVAL_OT_reconnect,
    VIEW3D_PT_wturval,
)


@bpy.app.handlers.persistent
def _on_load_post(_dummy):
    if not IS_BLENDER_280:
        _start_modal_loop_279()


def _on_scene_update_post(_scene):
    if IS_BLENDER_280 or _modal_running:
        handlers = getattr(bpy.app.handlers, "scene_update_post", None)
        if handlers is not None and _on_scene_update_post in handlers:
            handlers.remove(_on_scene_update_post)
        return
    _start_modal_loop_279()


def register():
    global _draw_handler
    for cls in CLASSES:
        bpy.utils.register_class(cls)

    prefs = _get_prefs()
    if prefs is None or prefs.disable_native_ndof:
        _set_native_ndof_enabled(False)
    _ensure_socket(prefs.udp_port if prefs else 38412)

    if _draw_handler is None:
        _draw_handler = bpy.types.SpaceView3D.draw_handler_add(
            _draw_pivot_overlay, (), "WINDOW", "POST_PIXEL"
        )

    if IS_BLENDER_280:
        if not bpy.app.timers.is_registered(_timer_tick):
            bpy.app.timers.register(_timer_tick, first_interval=0.008, persistent=True)
    else:
        if _on_load_post not in bpy.app.handlers.load_post:
            bpy.app.handlers.load_post.append(_on_load_post)
        if not _start_modal_loop_279():
            scene_handlers = getattr(bpy.app.handlers, "scene_update_post", None)
            if scene_handlers is not None and _on_scene_update_post not in scene_handlers:
                scene_handlers.append(_on_scene_update_post)


def unregister():
    global _draw_handler, _active_pivot, _last_active_nav_time, _smoothed_ref_dist, _surface_pivot, _surface_pivot_dirty, _was_idle, _last_sel_signature, _smoothed_axes, _cached_ray_hit, _last_raycast_time, _modal_running, _modal_stop_requested
    if IS_BLENDER_280:
        if bpy.app.timers.is_registered(_timer_tick):
            bpy.app.timers.unregister(_timer_tick)
    else:
        _modal_stop_requested = True
        _modal_running = False
        if _on_load_post in bpy.app.handlers.load_post:
            bpy.app.handlers.load_post.remove(_on_load_post)
        scene_handlers = getattr(bpy.app.handlers, "scene_update_post", None)
        if scene_handlers is not None and _on_scene_update_post in scene_handlers:
            scene_handlers.remove(_on_scene_update_post)

    if _draw_handler is not None:
        bpy.types.SpaceView3D.draw_handler_remove(_draw_handler, "WINDOW")
        _draw_handler = None

    _close_socket()
    _set_native_ndof_enabled(True)
    _active_pivot = None
    _last_active_nav_time = 0.0
    _smoothed_ref_dist = 5.0
    _surface_pivot = None
    _surface_pivot_dirty = True
    _was_idle = True
    _last_sel_signature = ()
    _smoothed_axes = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
    _cached_ray_hit = None
    _last_raycast_time = 0.0

    for cls in reversed(CLASSES):
        bpy.utils.unregister_class(cls)
