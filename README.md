# WturVal

WturVal is an open-source driver and background daemon for the 3Dconnexion SpaceMouse Enterprise (`VID 0x256F`, `PID 0xC633`). It runs on Windows 10 and Windows 11 today. We plan support for macOS 15 Sequoia and newer.

A modular `DeviceProfile` layer lets contributors add other SpaceMouse models later.

## Workspace Crates

- `crates/wturval-core`: Parses HID reports, runs the 6DoF axis pipeline, tracks 31 buttons, renders LCD frames, and loads TOML config files.
- `crates/wturval-daemon`: Runs in the system tray, detects the active window, switches profiles, serves the HTTP IPC API, and emits UDP `WTV1` packets.
- `crates/wturval-cli`: Provides hardware tests for HID dumps, LED control, and LCD image output.
- `crates/wturval-siapp`: Builds `siappdll.dll` for S80 applications such as Plasticity.
- `crates/wturval-navlib`: Builds `TDxNavLib.dll` for NavLib applications such as Nomad Sculpt.

## Local Ports

WturVal binds only to `127.0.0.1` on these local ports:

| Port | Protocol | Target |
|---|---|---|
| `38412` | UDP (`WTV1`) | Blender 4.2+ and 5.x add-on |
| `38413` | HTTP/JSON | Daemon IPC and LCD Widget API |
| `38414` | UDP (`WTV1`) | Godot 4.x editor plugin |
| `38415` | UDP (`WTV1`) | Plasticity (`siappdll.dll`) |
| `38416` | UDP (`WTV1`) | Nomad Sculpt (`TDxNavLib.dll`) |

## Build and Test

Run all unit tests from the repository root:

```powershell
cargo test --workspace
```

Build release binaries and compatibility DLLs:

```powershell
cargo build --release --workspace
```

## Disclaimer and Interoperability

WturVal is an independent open-source project. It is not affiliated with, endorsed by, or sponsored by 3Dconnexion.

3Dconnexion and SpaceMouse are trademarks of their respective owners.

`wturval-siapp` and `wturval-navlib` are clean-room compatibility libraries for software interoperability. They contain no proprietary 3Dconnexion code or assets.
