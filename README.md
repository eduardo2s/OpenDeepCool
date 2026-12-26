<p align="center">
  <img src="assets/opendeepcool.svg" width="96" alt="OpenDeepCool Logo" />
</p>

<h1 align="center">OpenDeepCool</h1>

<p align="center">
  <strong>Cross-platform native Rust desktop studio & background daemon for DeepCool Digital & LP-Series coolers (Linux & Windows).</strong><br/>
  Real-time telemetry, interactive 14×14 Pixel Studio, arcade animations, GIF/PNG importer, split-screen Temp + Music equalizer, System Tray, and multi-language UI.
</p>

<p align="center">
  <strong>English</strong> · <a href="README.pt-BR.md">Português (BR)</a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/UI-GTK4-10B981?logo=gtk" alt="GTK4" />
  <img src="https://img.shields.io/badge/Platform-Linux%20%7C%20Windows-blue" alt="Linux & Windows" />
  <img src="https://img.shields.io/badge/License-GPL--3.0-green" alt="GPL-3.0" />
</p>

---

## Screenshots

<p align="center">
  <img src="docs/screenshots/en/01_telemetry.png" width="88%" alt="Telemetry & Live 14x14 Preview" />
</p>

<details>
  <summary>More screenshots (Animations & Speed Control, Multi-Language & System)</summary>
  <br/>
  <p align="center">
    <img src="docs/screenshots/en/04_animations.png" width="88%" alt="Animations (Space Invader), Marquee & GIF Importer" />
  </p>
  <p align="center">
    <img src="docs/screenshots/en/06_system_i18n.png" width="88%" alt="System, Autostart & Language Selector" />
  </p>
</details>

---

## Features

- **Full DeepCool LP-Series 14×14 Dot-Matrix Engine (`LP240` / `LP360`, USB `3633:000C`):**
  - **Telemetry & Clock:** Real-time CPU/GPU temperature (°C / °F), utilization (%), power draw (W) in single-row or dual-row layouts, digital clock (`HH:MM`), and `0° / 90° / 180° / 270°` rotation.
  - **Split-Screen Temp + Music Combo:** Show CPU/GPU temperature on the top half + a live **14-band audio spectrum equalizer** (or scrolling track title) on the bottom half.
  - **Music & Audio Visualizer:**
    - **Linux:** Native **MPRIS** (D-Bus) + on-demand 14-band PipeWire/PulseAudio spectrum analyzer.
    - **Windows:** Native **GSMTC** (Global System Media Transport Controls) + 14-band **WASAPI Loopback** equalizer.
    - Automatic fallback to temperature when music pauses.
  - **12 Procedural & Arcade Animations:** *Space Invader*, *Snake*, *Pac-Man*, *Pong*, *Matrix Rain*, *Sine Wave*, *Heartbeat*, *Pixel Fire*, *Bouncing Ball*, *Spinning Fan*, *Sonar Radar*, and *Game of Life* — with smooth speed control (`0.20×` – `2.50×`).
  - **Interactive Pixel Studio 14×14:** Click/drag to paint, right-click/drag to erase, hover ring, invert, mirror, rotate 90°, and built-in presets synced live to your cooler.
  - **Marquee Text & Async GIF/Image Importer:** Scroll custom text (with accent normalization) or import `.gif`, `.png`, `.jpg`, or `.webp` files (decoded off-thread, streamed & memory-capped against decompression bombs).
  - **Auto-Cycle Playlist:** Rotate between Telemetry, Clock, Music, Animation, and Pixel Art on a configurable interval (`5s / 8s / 15s / 30s`).
- **Multi-Model DeepCool Support (faithful USB HID `0x3633` protocols):**
  - **LP240 / LP360** (`0x000C`) — Full 14×14 LED Matrix
  - **AK400 / AK500 / AK620 Digital, SE & Pro**, **AG400 / AG620 Digital**
  - **LS520 / LS720 SE Digital**, **LD240 / LD360**, **LQ240 / LQ360**, **Assassin IV VC Vision**
  - **CH360 / CH510 Mesh Digital / CH560 / CH170 / CH270 / CH690 / Morpheus**
- **System Tray, Autostart & Daemon:**
  - Close-to-tray (`ksni` on Linux, `tray-icon` on Windows) with quick scene switcher and single-instance window focus.
  - Cross-platform **Start with system** toggle (`XDG autostart` on Linux; elevated Task Scheduler without UAC prompt on Windows).
  - Headless background daemon (`opendeepcool --daemon`) with exclusive USB lock (`File::try_lock`) and atomic `config.toml` hot-reload.
- **Multi-Language UI & Tray (Zero-Dependency i18n):**
  - Auto-detects system locale + instant switching: full translations for **English**, **Português (BR)**, and **Español**, plus community-extensible translations (with English fallback) for **Deutsch**, **Français**, **简体中文**, and **日本語**.

---

## Hardware Safety

OpenDeepCool **only** sends fixed 64-byte volatile display framebuffer / segment packets over USB HID (rate-limited ≤ 15 FPS and dirty-checked). It **never** writes to device flash/EEPROM, never opens unrecognized USB PIDs, and never touches pump or fan PWM/voltage control (which remain managed by your motherboard headers).

---

## Installation

### Windows 10 / 11
Download the latest release from **GitHub Releases**:
- **`OpenDeepCool-Setup-x86_64.exe`** — Inno Setup installer (bundles GTK4 runtime + `PawnIOLib` for accurate Ryzen/Intel CPU temperatures + optional logon autostart).
- **`OpenDeepCool-windows-x86_64-portable.zip`** — Portable self-contained bundle.

Or build from source on Windows (MSYS2 UCRT64 + Rust + Inno Setup):
```powershell
.\scripts\build-windows.ps1
```

### Linux (Arch / CachyOS / Fedora / Ubuntu)
Prerequisites: Rust (`rustc`/`cargo`), `gtk4`, `hidapi`/`libudev`, and PipeWire/PulseAudio (`pactl`/`parec`) for the optional audio equalizer.

```bash
git clone https://github.com/eduardo2s/OpenDeepCool.git
cd OpenDeepCool
cargo build --release
./target/release/opendeepcool
```

Install binary, secure `uaccess` udev rule, desktop icon, autostart & user systemd service:
```bash
chmod +x scripts/install-service.sh
./scripts/install-service.sh
```

> **Note:** If you previously installed `deepcool-digital-linux`, disable its legacy service so it doesn't compete over USB:
> ```bash
> sudo systemctl disable --now deepcool-digital.service
> ```

### CLI Flags
- `opendeepcool` — Launch the desktop GUI (minimizes to system tray on Close).
- `opendeepcool --tray` — Start minimized directly in the system tray.
- `opendeepcool --daemon` — Headless background mode driven by `config.toml`.

---

## Architecture

```text
src/
├── main.rs                # CLI entry (--daemon / --tray / GUI)
├── config.rs              # Hardened atomic TOML config + sanitization
├── autostart.rs           # Cross-platform logon autostart (XDG / Task Scheduler)
├── i18n.rs                # Zero-dependency 7-language localization
├── daemon.rs              # Headless background daemon with hot-reload
├── devices/
│   ├── mod.rs             # USB HID discovery, exclusive lock, rate-limit & dirty-check
│   ├── lp_series.rs       # 14x14 Dot-Matrix engine, 12 animations, async GIF & combos
│   └── segment_displays.rs# AK/AG/LS/LD/LQ/AK Pro/CH/CH Gen2/CH510 encoders
├── monitor/
│   ├── cpu.rs             # CPU temp, usage & power (Linux hwmon/RAPL, Windows PawnIO/WMI)
│   ├── gpu.rs             # NVIDIA / AMD GPU telemetry
│   ├── intel_gpu.rs       # Intel GPU telemetry
│   ├── pawnio.rs          # Windows PawnIO MSR/SMU sensor reader
│   ├── media.rs           # Linux MPRIS D-Bus / Windows GSMTC Now Playing
│   └── audio.rs           # 14-band Goertzel spectrum (PipeWire / WASAPI loopback)
└── ui/
    ├── mod.rs             # GTK4 Obsidian Minimal Pro desktop studio
    ├── matrix_widget.rs   # Cairo 14x14 live preview & interactive pixel canvas
    ├── tray.rs            # Linux ksni / Windows tray-icon system tray
    └── style.css          # Theme tokens & styling
```

---

## License, Credits & Inspiration

Licensed under **GPL-3.0-or-later** — see [LICENSE](LICENSE).

- **[Nortank12/deepcool-digital-linux](https://github.com/Nortank12/deepcool-digital-linux)** — OpenDeepCool started directly from using `deepcool-digital-linux` on Linux (CachyOS). All DeepCool USB HID protocol mappings (LP, AK, AG, LS, LD, LQ, CH, and CH510 series) are adapted from Nortank12's awesome GPL-3.0 reverse-engineering work.
- **OpenLogi** — UX inspiration for a fast, native Rust desktop hardware studio with persistent live preview and system tray integration.
- **[PawnIO](https://pawnio.eu/)** — Signed sensor modules used on Windows for accurate AMD Ryzen and Intel CPU telemetry (see [assets/pawnio/LICENSE-PawnIO.Modules.txt](assets/pawnio/LICENSE-PawnIO.Modules.txt)).
