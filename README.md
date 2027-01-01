# PUBG GameLoop Lag Hunter

**A Windows performance analyzer for PUBG Mobile on GameLoop that monitors gameplay, detects stutters, and identifies their root causes.**

![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-blue)
![License](https://img.shields.io/badge/license-MIT-green)
![Version](https://img.shields.io/github/package-json/v/Ahmed-Hawass/pubg-gameloop-lag-hunter)
![Release](https://img.shields.io/github/v/release/Ahmed-Hawass/pubg-gameloop-lag-hunter)
![Rust](https://img.shields.io/badge/engine-Rust-orange?logo=rust)
[![CLI](https://img.shields.io/badge/CLI-laghunter-4c8bf5)](docs/CLI.md)

---

## See It in Action

The Monitor page is the scan, in three states: idle (the session plan
with its duration picker and Start), running (the radar with live CPU,
RAM, GPU, and disk every second, plus the session timeline and activity
feed), and result (one verdict with its supporting numbers). Shown
running, in the dark theme.

<p align="center">
  <img src="docs/screenshots/monitor-dark.png" width="560" alt="Monitor screen during a live scan, dark theme.">
</p>

---

## Why

Lag in PUBG Mobile on an emulator is rarely caused by a single thing.

It can be a **disk paging storm**, a **processor throttling under heat**, or a **GPU waking from power-saving at the wrong moment**.

Most tools show numbers.

**Lag Hunter shows what happened.**

It monitors CPU, RAM, GPU, and disk activity during gameplay, then identifies the events associated with detected stutters and explains the diagnosis in plain language.

---

## How to Use

**1. Start the game**

Open GameLoop and start PUBG Mobile.

**2. Start monitoring**

Press **Start**. If the game isn't running yet, the tool tells you.

**3. Play normally**

CPU, RAM, GPU, and disk are sampled every second while you play.

**4. Read the diagnosis**

Stop the scan, or let auto-stop finish it, and review the findings, key moments, and measurements.

The **Reports** tab keeps every finished session with its full report. **System** shows your rig as the tool sees it, **Processes** shows what's eating the machine right now, **Checks** shows your machine's most important settings (most fixes jump straight to their switch in **Tools**, the rest open the right Windows page), **Tools** holds every performance switch grouped by area (gaming, storage, virtual memory), including a disk cleanup that walks through scan, review, clean, and done as separate stages, and **Startup apps** lists every program that launches at sign-in with one state button per program. Closing the window hides it to the notification area (tray) instead of quitting, and the tray menu can start a quick scan or stop a running one.

> **Honest by design:** monitoring and diagnosis never change anything. A setting changes only when you flip its switch yourself, and every change is verified by re-reading Windows.

---

## What It Costs Your Machine

| Resource |                   Usage |
| -------- | ----------------------: |
| CPU      | Under 1% while scanning |
| RAM      |                  ~25 MB |
| Disk     |      ~200 KB per minute |
| Sessions |      Stop automatically |

---

## Requirements

* **Windows 10 or 11 (64-bit)**
* **GameLoop with PUBG Mobile** (classic v6 and Androws v7 clients, 32-bit and 64-bit)
* **NVIDIA GPU** for GPU counters

On AMD/Intel, GPU counter availability is limited. The tool reports this honestly and continues measuring everything else.

The interface speaks **English and Arabic**, with a **dark and light theme** (Settings tab). The window uses the Windows 11 material (Mica, or Acrylic on Windows 10, solid when transparency is off), and the accent color is the app green by default, or your Windows system accent when you pick it in Settings.

---

## Download

Download `pubg-gameloop-lag-hunter-<version>.exe` from the [Releases](https://github.com/Ahmed-Hawass/pubg-gameloop-lag-hunter/releases) page and run it.

For example:

```text
pubg-gameloop-lag-hunter-<version>.exe
```

**No installer. No setup.**

Every release includes `SHA256SUMS.txt` so you can verify the downloaded file.

Prefer the terminal? Every release also ships `laghunter-cli.exe` (same
engine, scanning only) with a stable `laghunter.cmd` alias beside it.
See [CLI and headless testing](docs/CLI.md).

The app also checks for updates itself and offers new releases from inside the About tab, same hash-verified files (SHA-256, no code signature), no auto-install, no restart.

### First Run on Windows 10

The app requires Microsoft's free **WebView2 Runtime**.

If it isn't installed, the app tells you and opens the official Microsoft download page.

The downloader is ~2 MB. The full runtime requires a few hundred MB of disk space.

Windows 11 has WebView2 built in.

### SmartScreen

The executable is currently **unsigned** because this is an independent project.

Windows may therefore show a blue **"Windows protected your PC"** warning on the first run.

If you trust the downloaded release:

**More info → Run anyway**

Each release also provides a SHA-256 hash for verification.

### Local Data

All application data lives in:

```text
%LOCALAPPDATA%\LagHunter\
```

Delete this folder to remove the locally stored application data.

---

## Build from Source

```bash
git clone https://github.com/Ahmed-Hawass/pubg-gameloop-lag-hunter.git
cd pubg-gameloop-lag-hunter
npm install
npx tauri dev
```

### Prerequisites

* [Node.js 22+](https://nodejs.org/) (the version the project is built and tested with)
* [Rust 1.77.2+](https://rustup.rs/) with the MSVC toolchain

### Release Build

```bash
npx tauri build --no-bundle
```

Binary:

```text
src-tauri/target/release/pubg-gameloop-lag-hunter-<version>.exe
```

The exe is already versioned, attach it to the release as-is.

---

## Going Deeper

* [Architecture](docs/ARCHITECTURE.md): how the engine is built and why
* [CLI and headless testing](docs/CLI.md): running the engine without the window
* [Specification](docs/SPEC.md): product guarantees and non-goals
* [Changelog](CHANGELOG.md)

---

## Contributing

[Issues](https://github.com/Ahmed-Hawass/pubg-gameloop-lag-hunter/issues) and pull requests are welcome.

For engineering ground rules, see [CONTRIBUTING.md](CONTRIBUTING.md).

---

## Support

Lag Hunter is free and independent. If it helped you find your stutter, you can support its development here:

**[paypal.me/ahmedhawass](https://paypal.me/ahmedhawass)**

---

## License

[MIT](LICENSE)

**Made with 💚 by Ahmed Hawass**
