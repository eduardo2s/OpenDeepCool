# Windows Porting Guide — OpenDeepCool

This guide explains how to add native **Windows 10/11** support to OpenDeepCool when working on a Windows machine, reusing ~85% of the existing Rust codebase unchanged.

## What Already Works Cross-Platform (Zero Changes Needed)

| Module | Status on Windows | Notes |
|---|---|---|
| `src/devices/mod.rs` (`hidapi`) | **Ready** | `hidapi` uses native Win32 `hid.dll` automatically. No udev rules or admin rights needed on Windows for HID! |
| `src/devices/lp_series.rs` | **Ready** | Pure Rust 14×14 framebuffer, 12 animations, GIF/PNG streaming importer, Temp+Music split-screen. |
| `src/devices/segment_displays.rs` | **Ready** | Pure Rust 64-byte HID packet encoders for AK/AG/LS/LD/LQ/CH. |
| `src/i18n.rs` | **Ready** | Pure Rust 7-language table. Only add Windows locale detection fallback (`windows::Win32::Globalization::GetUserDefaultLocaleName`) alongside `LC_ALL`/`LANG`. |
| `src/config.rs` | **Minor cfg** | `dirs::config_dir()` already resolves to `%APPDATA%\opendeepcool\config.toml`. Guard Unix `DirBuilderExt`/`OpenOptionsExt` (`0o700`/`0o600`) with `#[cfg(unix)]`. |

---

## What Needs a Windows Backend (`#[cfg(target_os = "windows")]`)

### 1. Hardware Telemetry (`src/monitor/cpu.rs` & `src/monitor/gpu.rs`)
- **CPU Usage:** `sysinfo` crate (cross-platform) or Win32 `GetSystemTimes`.
- **CPU Temp & Power:** Windows does not expose CPU package temperature to non-admin apps via standard Win32 APIs. Two clean options:
  1. **LibreHardwareMonitor** sidecar / WMI (`root\LibreHardwareMonitor` namespace via `wmi` crate) — best accuracy for Ryzen & Intel without writing a kernel driver.
  2. **PawnIO / WinRing0** or optional fallback to `MSAcpu_ThermalZoneTemperature` (`root\WMI`).
- **GPU Temp / Usage / Power:**
  - **NVIDIA:** `nvml-wrapper` (loads `nvml.dll` directly, zero subprocess spawning) or `nvidia-smi.exe` (already works if in PATH!).
  - **AMD:** ADL / ADLX SDK or LibreHardwareMonitor WMI.

### 2. Now Playing Media (`src/monitor/media.rs`)
- Replace Linux MPRIS D-Bus with **Windows Global System Media Transport Controls (GSMTC)** via the `windows` crate:
  - `GlobalSystemMediaTransportControlsSessionManager::RequestAsync()`
  - Read `GetCurrentSession()` → `TryGetMediaPropertiesAsync()` (`Title()`, `Artist()`) and `GetPlaybackInfo().PlaybackStatus()`.
  - Works natively with Spotify, YouTube Music (Chrome/Edge/Firefox), Apple Music, VLC, etc.

### 3. Real-Time 14-Band Audio Equalizer (`src/monitor/audio.rs`)
- Replace `parec` with **WASAPI Loopback Capture** using the `wasapi` or `cpal` crate:
  - Open default render endpoint in loopback mode (`AUDCLNT_STREAMFLAGS_LOOPBACK`).
  - Feed mono `f32` samples directly into the existing **14-band Goertzel filter bank** in `src/monitor/audio.rs` (zero changes to the DSP math!).

### 4. System Tray (`src/ui/tray.rs`)
- Gate `ksni` behind `[target.'cfg(target_os = "linux")'.dependencies]` in `Cargo.toml`.
- Add `tray-icon` (from Tauri) under `[target.'cfg(target_os = "windows")'.dependencies]`:
  - Reuse the exact same `TrayCommand` enum and 64×64 RGBA icon generator!

### 5. Desktop GUI (`gtk4` on Windows)
- `gtk4-rs` compiles natively on Windows via **MSYS2 (`mingw-w64-ucrt-x86_64-gtk4`)** or **gvsbuild** (MSVC), keeping 100% of `src/ui/mod.rs`, `matrix_widget.rs`, and `style.css` identical across Linux and Windows!
- Add `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` to `src/main.rs` so launching the GUI on Windows doesn't open a console window.

---

## Recommended `Cargo.toml` Target Split

```toml
[target.'cfg(target_os = "linux")'.dependencies]
ksni = "0.2"

[target.'cfg(target_os = "windows")'.dependencies]
tray-icon = "0.19"
wasapi = "0.16"
windows = { version = "0.58", features = [
    "Media_Control",
    "Foundation",
    "Win32_Globalization",
] }
```

## Publishing Checklist for GitHub
1. Verify `cargo test` passes on both Linux and Windows.
2. Add GitHub Actions workflow (`.github/workflows/ci.yml`) building Linux `.tar.gz` / `.AppImage` and Windows `.zip` / `.msi` releases.
3. Add screenshots from `tests/visual_snapshot.rs` into `docs/screenshots/` and embed them in `README.md`.
4. Tag `v0.3.0` and publish under **GPL-3.0-or-later**.
