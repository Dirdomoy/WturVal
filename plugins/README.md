# WturVal 3D Viewport Plugins

These plugins receive filtered 6DoF motion packets (`WTV1`) from `wturval-daemon` over local UDP (`127.0.0.1:38412` for Blender, `127.0.0.1:38414` for Godot).

## Blender 4.2 - 5.3+

1. Stop `3DxWare` and start `wturval-daemon.exe`.
2. Open Blender.
3. Open **Edit > Preferences > Get Extensions** (or **Add-ons**) and select **Install from Disk**.
4. Select `blender/wturval_spacemouse.zip`.
5. Enable **WturVal SpaceMouse**.
6. Press `N` in the 3D Viewport and open **View > WturVal SpaceMouse** to switch between `Object`, `Camera`, and `Fly`, toggle `Lock Horizon`, or adjust speed.

By default, the add-on disables Blender's built-in NDOF keymap items while active so raw `WM_INPUT` events do not cause double movement. Disabling the add-on restores your original NDOF bindings.

## Godot 4.x

1. Copy the `godot/addons/wturval_spacemouse` directory into the `addons/` folder of your Godot 4 project.
2. Open **Project > Project Settings > Plugins** and enable **WturVal SpaceMouse**.
3. Check the Output panel for `[WturVal] Listening on UDP 127.0.0.1:38414`.
4. Use the **SM: Object / SM: Fly** and **Horizon** buttons in the 3D editor toolbar.
