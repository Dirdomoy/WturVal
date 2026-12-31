# WturVal

WturVal is an open-source driver, LCD renderer, and Tauri v2 configurator for the **3Dconnexion SpaceMouse Enterprise** (`VID 0x256F`, `PID 0xC633`). It runs natively on Windows 10 and Windows 11 with **no 3DxWare and no Zadig driver replacement required**. Support for macOS 15 Sequoia+ is planned.

A modular `DeviceProfile` layer lets contributors add other SpaceMouse models later.

![WturVal — Helm & Buttons Configurator](docs/screenshot-main.png)

## Features

- **Full 6DoF Pipeline:** Isotropic 3D vector response curve (`Linear`, `Smooth Start` / exponential, or interactive `Custom` spline), per-axis sensitivity and inversion, deadzone, rotation/translation locks, and dominant-axis mode.
- **Global Profile Inheritance & Layers:** `Global` profile acts as a fallback and parent for all 19 base keys, optional per-key opt-in for LCD keys `1–12`, and split inheritance for 6DoF curve and axis settings.
- **640×150 Admiralty v7 LCD:** Hardware-safe Gerstner/Bayer parallax waves (0–5 FPS, auto-paused while moving the puck), `Classic` tile theme, `Media / Waveform` mode (Windows SMTC + WASAPI Loopback spectrum), and `JPG / PNG / GIF / Video` idle screensavers.
- **Silent PWM Brightness:** Eliminates high-frequency LCD coil whine by keeping hardware backlight at 100% and scaling pixel luminance in software.
- **Native Win32 Layer OSD:** Crisp borderless floating toast on the active monitor when switching layers (`NextLayer`, `SwitchLayer`, `ToggleGlobalLayer`) without stealing focus.
- **System Tray Daemon:** `wturval-daemon.exe` runs quietly in the tray; closing the configurator unloads WebView2 while keeping the daemon active.
- **One-Click 3D Integrations:** Built-in installer tab for **Blender 2.79 and 4.2+ / 5.x**, **Godot 4.x**, **Plasticity** (`siappdll.dll`), and **Nomad Sculpt** (`TDxNavLib.dll`).

## Download and Install (Windows x64)

Download the latest release from [GitHub Releases](https://github.com/Dirdomoy/WturVal/releases/latest):

1. **Installer (recommended):** `WturVal_1.0.1_x64-setup.exe`
   - Installs `WturVal.exe`, `wturval-daemon.exe`, compatibility DLLs, and Blender/Godot add-ons.
   - Automatically disables Windows USB/HID Selective Suspend for `VID_256F&PID_C633` to prevent sleep-wake disconnects.
2. **Portable ZIP:** `WturVal_1.0.1_windows_x64_portable.zip`
   - Extract anywhere and run `wturval-gui.exe` (which starts `wturval-daemon.exe` in the tray).
3. **Optional FFmpeg (for MP4/WebM/MKV/MOV/AVI video screensavers):**
   - Images (`JPG`, `PNG`) and animated `GIF`s work out of the box.
   - For video screensavers, install FFmpeg via `winget install --id Gyan.FFmpeg -e` or click **Install FFmpeg (winget)** inside the **Customization** tab.
4. **3D Apps:** Open the **Integrations** tab in WturVal to install add-ons/DLLs for Blender (2.79 or 4.2+ / 5.x), Godot 4, Plasticity, or Nomad Sculpt. In Blender 2.79, enable the add-on in `File → User Preferences → Add-ons → 3D View: WturVal SpaceMouse`.

## Local Ports

WturVal binds only to `127.0.0.1` on these local ports:

| Port | Protocol | Target |
|---|---|---|
| `38412` | UDP (`WTV1`) | Blender 2.79 and 4.2+ / 5.x add-on |
| `38413` | HTTP/JSON + WebSocket | Daemon IPC, live 6DoF GUI stream, and LCD Widget API |
| `38414` | UDP (`WTV1`) | Godot 4.x editor plugin |
| `38415` | UDP (`WTV1`) | Plasticity (`siappdll.dll`) |
| `38416` | UDP (`WTV1`) | Nomad Sculpt (`TDxNavLib.dll`) |

## Workspace Crates

- `crates/wturval-core`: Parses HID reports, runs the 6DoF axis pipeline, tracks 31 buttons, renders LCD frames and OSD toasts, and loads TOML config files.
- `crates/wturval-daemon`: Runs in the system tray, detects the active window, switches profiles, renders Win32 layer OSDs, captures SMTC + WASAPI audio, serves HTTP/WS IPC, and emits UDP `WTV1` packets.
- `crates/wturval-gui`: Tauri v2 + Svelte 5 + Tailwind CSS configurator (`src-tauri` + `src`).
- `crates/wturval-cli`: Hardware CLI tools for HID dumps, LED control, and LCD image output.
- `crates/wturval-siapp`: Builds `siappdll.dll` for S80 applications such as Plasticity.
- `crates/wturval-navlib`: Builds `TDxNavLib.dll` for NavLib applications such as Nomad Sculpt.

## Build and Test

Run all unit tests from the repository root:

```powershell
cargo test --workspace
cargo test --manifest-path crates/wturval-gui/src-tauri/Cargo.toml --features custom-protocol
```

Build release binaries and Windows NSIS installer:

```powershell
cargo build --release --workspace
npx --prefix crates/wturval-gui tauri build --bundles nsis
```

## Troubleshooting

- **3DxWare Coexistence:** Stop `3DxService` / `3DxWare` before running WturVal so both drivers do not send competing input or LCD frames to the device.
- **Device Unresponsive After Windows Sleep (Portable ZIP):** Run the NSIS installer once or disable USB Selective Suspend on `VID_256F&PID_C633` (`EnhancedPowerManagementEnabled = 0`, `AllowIdleIrpInD3 = 0`) in Device Manager / Registry.

## License

Licensed under the [MIT License](./LICENSE).

## Disclaimer and Interoperability

WturVal is an independent open-source project. It is not affiliated with, endorsed by, or sponsored by 3Dconnexion.

3Dconnexion and SpaceMouse are trademarks of their respective owners.

`wturval-siapp` and `wturval-navlib` are clean-room compatibility libraries for software interoperability. They contain no proprietary 3Dconnexion code or assets.
