<p align="center">
  <img src="docs/assets/banner.svg" alt="GPU Game Mode: pauses your local AI when a game starts, and gives the GPU back when you are done" width="100%">
</p>

<p align="center">
  <a href="https://github.com/Lucky12348/gpu-game-mode/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Lucky12348/gpu-game-mode?style=flat-square&color=3FCB7B&labelColor=121315"></a>
  <img alt="Windows 10 / 11" src="https://img.shields.io/badge/Windows-10%20%2F%2011-E9E9E7?style=flat-square&labelColor=121315">
  <img alt="Linux: deb, rpm, AppImage" src="https://img.shields.io/badge/Linux-deb%20%C2%B7%20rpm%20%C2%B7%20AppImage-E9E9E7?style=flat-square&labelColor=121315">
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-E9E9E7?style=flat-square&labelColor=121315"></a>
  <a href="https://tauri.app"><img alt="Made with Tauri 2" src="https://img.shields.io/badge/made%20with-Tauri%202-E9E9E7?style=flat-square&labelColor=121315"></a>
</p>

<p align="center">
  <a href="https://github.com/Lucky12348/gpu-game-mode/releases/latest"><b>Download</b></a> ·
  <a href="#supported-systems">Supported systems</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#using-the-app">Using the app</a>
</p>

---

A small tray app for **Windows and Linux** that **pauses your local AI (Ollama) when a game starts** and gives
the GPU back to it when you're done.

Running local LLMs on your gaming PC is great until a model sits in VRAM while you launch a game. GPU Game Mode
watches for games, stops Ollama so the game gets the whole card, and restarts it a couple of minutes after you quit.
You can also force game mode, or keep the AI available, in one click.

| Icon | Meaning |
|---|---|
| <img src="ui/state-available.png" alt="" width="20"> green | AI available, no model loaded |
| <img src="ui/state-busy.png" alt="" width="20"> orange | A model is using the GPU (someone is using the AI) |
| <img src="ui/state-game.png" alt="" width="20"> red | Game mode: AI paused |
| <img src="ui/state-unknown.png" alt="" width="20"> grey | Ollama does not answer (stopped or unreachable) |

Built with Rust and [Tauri 2](https://tauri.app). About 7 MB, a few MB of RAM while you play.
Interface in English and French.

## Supported systems

| System | Download from the [latest release](https://github.com/Lucky12348/gpu-game-mode/releases/latest) |
|---|---|
| Windows 10 / 11 (x64) | `GPU.Game.Mode_x.y.z_x64-setup.exe`, or the `.msi` |
| Ubuntu, Debian and derivatives | `GPU.Game.Mode_x.y.z_amd64.deb` |
| Fedora, openSUSE and other RPM distributions | `GPU.Game.Mode-x.y.z-1.x86_64.rpm` |
| Any other Linux distribution | `GPU.Game.Mode_x.y.z_amd64.AppImage` |

You need [Ollama](https://ollama.com), installed directly or in Docker. Pausing the AI works with any graphics card.
The GPU memory and load readouts work with NVIDIA cards (Windows and Linux), AMD and Intel cards on Windows, and AMD
cards on Linux. See [Install](#install) for the details.

## Screenshots

<table>
  <tr>
    <td align="center"><sub>No game running: the GPU is lent to the AI</sub></td>
    <td align="center"><sub>A game is running: the AI is paused (dark theme)</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/dashboard.png" alt="Dashboard: AI available, with GPU memory, loaded models and recent activity"></td>
    <td width="50%"><img src="docs/screenshots/dashboard-game.png" alt="Dashboard in game mode: AI paused while a game runs"></td>
  </tr>
  <tr>
    <td align="center"><sub>How a game is recognized</sub></td>
    <td align="center"><sub>How the AI is paused</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/games.png" alt="Games tab: Steam, game programs and game folders"></td>
    <td width="50%"><img src="docs/screenshots/local-ai.png" alt="Local AI tab: Ollama address and pause method"></td>
  </tr>
</table>

The games, models and figures shown are example data.

## Features

- **Game detection**, all methods combined:
  - **Steam on Windows**: the running game is read from the registry (`HKCU\Software\Valve\Steam\RunningAppID`)
    and shown by its name. Steam tools that are not games (Wallpaper Engine, Lossless Scaling, SteamVR, Soundpad)
    are ignored, and you can add others;
  - **game folders**: any program started from a listed folder counts as a game, named after its sub-folder
    (Steam, Epic, GOG, Xbox, EA and Ubisoft folders are pre-filled);
  - **program names**, picked from a list of running programs;
  - **command-line patterns** (Linux defaults: `SteamLaunch AppId=`, Proton, Wine, Lutris, gamescope).
- **Pausing the AI**, three methods:
  - `process` (Windows default): stops `ollama app.exe`, `ollama.exe` and `llama-server.exe`, then starts
    `ollama app.exe` again;
  - `docker`: `docker stop` then `docker start` on the listed containers;
  - `commands` (Linux default): two custom commands, e.g. `sudo -n systemctl stop ollama`.
- **Safety nets**: if something restarts Ollama during a game (an update, another tool), it is paused again.
  If the app is closed during game mode, it restarts the AI. If it crashed, it remembers on next start.
  A mode forced from the menu is kept across restarts.
- **Dashboard** with GPU memory and load and the models loaded in Ollama. The readouts come from
  the performance counters on Windows (the ones Task Manager shows), and from `nvidia-smi` (NVIDIA) or the `amdgpu`
  driver (AMD) on Linux.
- **ntfy notifications** on every switch (optional).
- **Signed automatic updates** from GitHub releases.

## How it works

```mermaid
flowchart LR
  D["Detection<br/>every 3 s"] -->|game found| A["Game mode<br/>Ollama stopped"]
  A -->|no game for 2 min| R["AI restarted"]
  M["Menu: force / keep AI"] --> A
  M --> R
```

Tools that use the AI (an LLM proxy such as LiteLLM, a document pipeline…) simply see Ollama as unavailable during
the game and can fall back to another model. Nothing needs to change on their side.

### Optional system script (Linux)

On a Linux machine where several containers share the GPU, game detection is better done by a root service.
If `/usr/local/bin/mode-jeu` exists, the app **does not detect anything itself** and becomes a front end:
- it reads the state from `/run/mode-jeu/etat.json` (or `mode-jeu etat --json`);
- the menu choices run `sudo -n /usr/local/bin/mode-jeu on|off|auto`.

This needs a passwordless sudo rule:

```
# /etc/sudoers.d/mode-jeu
youruser ALL=(root) NOPASSWD: /usr/local/bin/mode-jeu
```

The script path can be changed in the Local AI tab. The JSON contract (French field names) is documented in
`src-tauri/src/engine.rs` (`ScriptStatus`).

## Install

Download the installer from the latest **Release**:

- **Windows**: `GPU.Game.Mode_x.y.z_x64-setup.exe` (per-user install, no admin rights needed).
  WebView2 ships with Windows 10 and 11.
- **Ubuntu, Debian**: `sudo apt install ./GPU.Game.Mode_x.y.z_amd64.deb`
- **Fedora, openSUSE**: `sudo dnf install ./GPU.Game.Mode-x.y.z-1.x86_64.rpm` (or `zypper install`)
- **Other Linux distributions**: the `.AppImage` file.

Each release has a `SHA256SUMS` file to check a download: `sha256sum -c SHA256SUMS --ignore-missing` on Linux,
`Get-FileHash .\GPU.Game.Mode_x.y.z_x64-setup.exe` in PowerShell (compare with the line in `SHA256SUMS`).

On KDE Plasma the icon shows up in the system tray. On GNOME, install the "AppIndicator" extension.

The executables are not signed with a Windows certificate, so SmartScreen shows a warning on first launch
("More info", then "Run anyway").

### If Windows Defender flags the app

Version 0.2.1 was once reported as `Trojan:Win32/Bearfoos.A!ml`. The `!ml` suffix means a machine learning guess,
not a known malware match: new, unsigned programs that few people use are the most exposed to it. The same file is
no longer detected with newer Defender definitions. If it happens to you:

1. check that the file comes from the [releases page](https://github.com/Lucky12348/gpu-game-mode/releases) and
   matches its `SHA256SUMS`. If it does not, delete it;
2. update the Defender definitions (Windows Security > Virus & threat protection > Protection updates) and scan again;
3. if it is still flagged, [open an issue](https://github.com/Lucky12348/gpu-game-mode/issues) with the version and
   the detection name, and report the file to [Microsoft](https://www.microsoft.com/wdsi/filesubmission) as
   incorrectly detected.

Please do not turn Defender off to install the app.

### What the app does on your system

- It reads the list of running programs, and the Steam registry key on Windows, to detect games.
- It stops and restarts Ollama with the method picked in the Local AI tab, and nothing else.
- It starts with the session only if you turn that on. The Windows uninstaller is in the installed apps list.
- Network: the Ollama address you set, GitHub to look for updates (can be turned off), and your ntfy topic if you
  set one. No telemetry.

## Using the app

Click the tray icon (or "Dashboard" in its menu) to open the window:

| Tab | Content |
|---|---|
| Dashboard | big status, mode switch, GPU memory and load, loaded models, recent activity |
| Games | Steam, game programs (with a running-program picker), game folders, ignored programs, end delay |
| Local AI | Ollama address with a "Test" button, pause method (program, Docker or commands) |
| Notifications | ntfy topic and token, with a test notification |
| Application | language, updates, start with the session, full activity log, reset to defaults |

Changes are validated and applied as soon as you click **Save**: no restart, and the AI is not restarted if a
game is running.

## Updates

The app looks for a new version at startup, then every 12 hours (can be turned off). When one is available, an
"Install and restart" button appears in the Application tab and in the tray menu; automatic install can also be
turned on. Before installing, the app gives the GPU back to the AI; the new version resumes detection on restart.

Updates are signed: the app refuses any file not signed with the repository's key. They work for the Windows
installer, the `.deb` (an admin password is asked) and the `.AppImage`.

## Settings file

Everything is set from the app. Settings are also stored in a readable file, handy for backups:
- Windows: `%APPDATA%\gpu-game-mode\config.toml`
- Linux: `~/.config/gpu-game-mode/config.toml`

**Ollama running as a Windows service** (e.g. with NSSM to expose it on the network): Local AI tab, "Commands"
method, with `sc stop Ollama` and `sc start Ollama`. The app then needs the right to control the service
(see `sc sdset`), or must run as administrator.

## Development

Requirements: stable Rust. On Linux:
```bash
sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev
```

```bash
cd src-tauri
cargo run                                   # run in development
cargo test                                  # unit tests
cargo clippy --all-targets -- -D warnings   # lint
npx @tauri-apps/cli@2 build                 # installers for the current OS (without updates)
```

Code layout:

| File | Role |
|---|---|
| `src-tauri/src/main.rs` | tray icon, menu, window commands, watcher thread |
| `src-tauri/src/engine.rs` | decision (pure `decide` function), local engine and system-script engine |
| `src-tauri/src/detection.rs` | game detection (Steam registry, programs, folders, patterns) |
| `src-tauri/src/system.rs` | commands, Ollama status (`/api/ps`), ntfy |
| `src-tauri/src/gpu.rs` | graphics card readouts: nvidia-smi, Windows performance counters, amdgpu |
| `src-tauri/src/config.rs` | TOML settings, validation and per-OS defaults |
| `src-tauri/src/update.rs` | update check and install |
| `src-tauri/src/i18n.rs` | English and French texts on the Rust side |
| `ui/` | window (HTML, CSS and JavaScript, no dependency and no build step); `ui/i18n.js` holds the French texts |

## Releasing

First time: follow [PUBLISHING.md](PUBLISHING.md) (signing key and the `release` environment). Then:

1. bump the version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`;
2. write the changes in `CHANGELOG.md`;
3. `git commit -am "Release 0.2.0" && git tag v0.2.0 && git push && git push origin v0.2.0`.

The **Release** workflow builds and signs the installers, publishes the release and adds its `SHA256SUMS` file.
Installed copies offer it at their next start, or within 12 hours.

The workflows pin every third-party action to a commit, and Dependabot proposes their updates. The CI also checks
the dependencies against the RustSec vulnerability database (`cargo audit`).

## Ideas

- show and control another machine (gaming PC or home server) from the same icon;
- schedules ("no local AI in the evening");
- unload models only, instead of stopping Ollama, for light games;
- Windows notifications, and a keyboard shortcut to force game mode.

## License

MIT
