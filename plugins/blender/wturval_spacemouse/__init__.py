from __future__ import annotations

import math
import socket
import struct
import time

import bpy
from bpy.props import BoolProperty, EnumProperty, FloatProperty, IntProperty
from mathutils import Quaternion, Vector

bl_info = {
    "name": "WturVal SpaceMouse",
    "author": "WturVal",
    "version": (0, 2, 0),
    "blender": (4, 2, 0),
    "location": "View3D > Sidebar (N) > View > WturVal",
    "description": "Smooth 6DoF viewport navigation from WturVal daemon over local UDP",
    "category": "3D View",
}

PACKET_MAGIC = b"WTV1"
PACKET_STRUCT = struct.Struct("<4s6f")
WATCHDOG_TIMEOUT_SECS = 0.15

_sock: socket.socket | None = None
_bound_port: int | None = None
_axes: tuple[float, float, float, float, float, float] = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
_last_packet_time: float = 0.0
_last_tick_time: float = 0.0
_disabled_ndof_items: list[tuple[object, bool]] = []


def _get_prefs() -> WturValPreferences | None:
    addon = bpy.context.preferences.addons.get(__package__ or __name__)
    return addon.preferences if addon else None


def _set_native_ndof_enabled(enable: bool) -> None:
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
                if kmi.idname.startswith("view3d.ndof_") or "NDOF" in kmi.type:
                    _disabled_ndof_items.append((kmi, kmi.active))
                    kmi.active = False
    else:
        for kmi, prev_active in _disabled_ndof_items:
            try:
                kmi.active = prev_active
            except ReferenceError:
                pass
        _disabled_ndof_items.clear()


def _close_socket() -> None:
    global _sock, _bound_port
    if _sock is not None:
        try:
            _sock.close()
        except OSError:
            pass
    _sock = None
    _bound_port = None


def _ensure_socket(port: int) -> bool:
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


def _poll_udp(now: float) -> None:
    global _axes, _last_packet_time
    prefs = _get_prefs()
    port = prefs.udp_port if prefs else 38412
    if not _ensure_socket(port) or _sock is None:
        return

    latest: tuple[float, float, float, float, float, float] | None = None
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


def _rotate_quat(
    rot: Quaternion,
    rx: float,
    ry: float,
    rz: float,
    rot_scale: float,
    lock_horizon: bool,
    sign: float,
) -> Quaternion:
    if abs(rz) > 1e-5:
        if lock_horizon:
            q_yaw = Quaternion(Vector((0.0, 0.0, 1.0)), sign * rz * rot_scale)
        else:
            q_yaw = Quaternion(rot @ Vector((0.0, 1.0, 0.0)), sign * rz * rot_scale)
        rot = q_yaw @ rot

    if abs(rx) > 1e-5:
        q_pitch = Quaternion(rot @ Vector((1.0, 0.0, 0.0)), -sign * rx * rot_scale)
        rot = q_pitch @ rot

    if not lock_horizon and abs(ry) > 1e-5:
        q_roll = Quaternion(rot @ Vector((0.0, 0.0, 1.0)), sign * ry * rot_scale)
        rot = q_roll @ rot

    rot.normalize()
    return rot


def _apply_to_viewports(dt: float) -> None:
    prefs = _get_prefs()
    if prefs is None:
        return

    tx, ty, tz, rx, ry, rz = _axes
    if abs(tx) < 1e-5 and abs(ty) < 1e-5 and abs(tz) < 1e-5 and abs(rx) < 1e-5 and abs(ry) < 1e-5 and abs(rz) < 1e-5:
        return

    wm = getattr(bpy.context, "window_manager", None)
    if wm is None:
        return

    move_scale = prefs.move_speed * dt
    rot_scale = prefs.rotate_speed * 5.0 * dt
    zoom_sign = -1.0 if prefs.invert_zoom else 1.0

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

            rot = rv3d.view_rotation.copy()
            right = rot @ Vector((1.0, 0.0, 0.0))
            up = rot @ Vector((0.0, 1.0, 0.0))
            back = rot @ Vector((0.0, 0.0, 1.0))

            if prefs.nav_mode == "FLY":
                eye = rv3d.view_location + back * rv3d.view_distance
                eye += (right * tx - up * tz - back * (ty * zoom_sign)) * (max(rv3d.view_distance, 0.5) * 1.6 * move_scale)
                rot = _rotate_quat(rot, rx, ry, rz, rot_scale, prefs.lock_horizon, -1.0)
                rv3d.view_rotation = rot
                rv3d.view_location = eye - (rot @ Vector((0.0, 0.0, 1.0))) * rv3d.view_distance
            elif prefs.nav_mode == "CAMERA":
                pan_step = max(rv3d.view_distance, 0.1) * 1.6 * move_scale
                rv3d.view_location += (right * tx - up * tz) * pan_step
                zoom_factor = math.exp(-ty * zoom_sign * prefs.zoom_speed * 3.5 * dt)
                rv3d.view_distance = min(max(rv3d.view_distance * zoom_factor, 0.01), 1_000_000.0)
                rv3d.view_rotation = _rotate_quat(rot, rx, ry, rz, rot_scale, prefs.lock_horizon, -1.0)
            else:
                # OBJECT mode (matches 3DxWare / Plasticity: puck behaves like holding the model).
                pan_step = max(rv3d.view_distance, 0.1) * 1.6 * move_scale
                rv3d.view_location += (-right * tx + up * tz) * pan_step
                zoom_factor = math.exp(ty * zoom_sign * prefs.zoom_speed * 3.5 * dt)
                rv3d.view_distance = min(max(rv3d.view_distance * zoom_factor, 0.01), 1_000_000.0)
                rv3d.view_rotation = _rotate_quat(rot, rx, ry, rz, rot_scale, prefs.lock_horizon, 1.0)

            area.tag_redraw()


def _timer_tick() -> float:
    global _last_tick_time
    now = time.monotonic()
    dt = min(max(now - _last_tick_time, 0.001), 0.05) if _last_tick_time > 0.0 else 0.008
    _last_tick_time = now

    _poll_udp(now)
    _apply_to_viewports(dt)
    return 0.008


def _on_disable_native_update(self: WturValPreferences, _context: object) -> None:
    _set_native_ndof_enabled(not self.disable_native_ndof)


class WturValPreferences(bpy.types.AddonPreferences):
    bl_idname = __package__ or __name__

    udp_port: IntProperty(
        name="UDP Port",
        description="Local UDP port matching wturval-daemon Blender profile",
        default=38412,
        min=1024,
        max=65535,
    )
    nav_mode: EnumProperty(
        name="Navigation Mode",
        items=[
            ("OBJECT", "Object", "Puck moves the model in front of you (3DxWare / Plasticity style)"),
            ("CAMERA", "Camera", "Puck orbits the camera directly"),
            ("FLY", "Fly", "Fly camera freely through the 3D scene"),
        ],
        default="OBJECT",
    )
    lock_horizon: BoolProperty(
        name="Lock Horizon",
        description="Keep horizon level instead of free 6DoF roll",
        default=False,
    )
    move_speed: FloatProperty(name="Move Speed", default=1.0, min=0.05, max=10.0)
    rotate_speed: FloatProperty(name="Rotate Speed", default=1.0, min=0.05, max=10.0)
    zoom_speed: FloatProperty(name="Zoom Speed", default=1.0, min=0.05, max=10.0)
    invert_zoom: BoolProperty(name="Invert Zoom", default=False)
    disable_native_ndof: BoolProperty(
        name="Disable Native Blender NDOF",
        description="Disable built-in Raw Input NDOF bindings to prevent double camera motion",
        default=True,
        update=_on_disable_native_update,
    )

    def draw(self, _context: object) -> None:
        layout = self.layout
        layout.prop(self, "udp_port")
        layout.prop(self, "nav_mode")
        layout.prop(self, "lock_horizon")
        layout.prop(self, "move_speed")
        layout.prop(self, "rotate_speed")
        layout.prop(self, "zoom_speed")
        layout.prop(self, "invert_zoom")
        layout.prop(self, "disable_native_ndof")


class WTURVAL_OT_reconnect(bpy.types.Operator):
    bl_idname = "wturval.reconnect"
    bl_label = "Reconnect UDP"

    def execute(self, _context: object) -> set[str]:
        prefs = _get_prefs()
        port = prefs.udp_port if prefs else 38412
        _close_socket()
        ok = _ensure_socket(port)
        self.report({"INFO"} if ok else {"WARNING"}, f"UDP 127.0.0.1:{port} {'listening' if ok else 'failed'}")
        return {"FINISHED"}


class VIEW3D_PT_wturval(bpy.types.Panel):
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "View"
    bl_label = "WturVal SpaceMouse"

    def draw(self, _context: object) -> None:
        layout = self.layout
        prefs = _get_prefs()
        if prefs is None:
            layout.label(text="Preferences unavailable")
            return

        status = f"UDP 127.0.0.1:{_bound_port}" if _sock is not None else "UDP Disconnected"
        layout.label(text=status, icon="LINKED" if _sock is not None else "UNLINKED")
        layout.prop(prefs, "nav_mode", expand=True)
        layout.prop(prefs, "lock_horizon")
        layout.prop(prefs, "move_speed")
        layout.prop(prefs, "rotate_speed")
        layout.prop(prefs, "zoom_speed")
        layout.prop(prefs, "invert_zoom")
        layout.prop(prefs, "disable_native_ndof")
        layout.operator("wturval.reconnect", icon="FILE_REFRESH")


CLASSES = (
    WturValPreferences,
    WTURVAL_OT_reconnect,
    VIEW3D_PT_wturval,
)


def register() -> None:
    for cls in CLASSES:
        bpy.utils.register_class(cls)

    prefs = _get_prefs()
    if prefs is None or prefs.disable_native_ndof:
        _set_native_ndof_enabled(False)
    _ensure_socket(prefs.udp_port if prefs else 38412)

    if not bpy.app.timers.is_registered(_timer_tick):
        bpy.app.timers.register(_timer_tick, first_interval=0.008, persistent=True)


def unregister() -> None:
    if bpy.app.timers.is_registered(_timer_tick):
        bpy.app.timers.unregister(_timer_tick)

    _close_socket()
    _set_native_ndof_enabled(True)

    for cls in reversed(CLASSES):
        bpy.utils.unregister_class(cls)
