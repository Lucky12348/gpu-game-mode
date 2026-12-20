# GPU Game Mode

A small tray app for **Windows and Linux** that **pauses your local AI (Ollama) when a game starts** and gives
the GPU back to it when you're done.

Running local LLMs on your gaming PC is great until a model sits in VRAM while you launch a game. GPU Game Mode
watches for games, stops Ollama so the game gets the whole card, and restarts it a couple of minutes after you quit.
You can also force game mode, or keep the AI available, in one click.

| Icon | Meaning |
|---|---|
| 🟢 green | AI available, no model loaded |
| 🟠 orange | A model is using the GPU (someone is using the AI) |
| 🔴 red | Game mode: AI paused |
| ⚪ grey | Ollama does not answer (stopped or unreachable) |

Built with Rust and [Tauri 2](https://tauri.app). About 7 MB, a few MB of RAM while you play.
Interface in English and French.

## Screenshots

![Dashboard: AI available, with GPU memory, loaded models and recent activity](docs/screenshots/dashboard.png)

| Game running (dark theme) | Games tab |
|---|---|
| ![Dashboard in game mode: AI paused while a game runs](docs/screenshots/dashboard-game.png) | ![Games tab: Steam, game programs and game folders](docs/screenshots/games.png) |
| **Local AI tab** | **Application tab (dark theme)** |
| ![Local AI tab: Ollama address and pause method](docs/screenshots/local-ai.png) | ![Application tab: language, updates and startup](docs/screenshots/application.png) |

The games, models and figures shown are example data.

## Features

- **Game detection**, all methods combined:
  - **Steam on Windows**: the running game is read from the registry (`HKCU\Software\Valve\Steam\RunningAppID`);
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
- **Dashboard** with GPU memory and load (`nvidia-smi`) and the models loaded in Ollama.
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
- **Other Linux distributions**: the `.AppImage` file.

On KDE Plasma the icon shows up in the system tray. On GNOME, install the "AppIndicator" extension.

The executables are not signed with a Windows certificate, so SmartScreen shows a warning on first launch
("More info", then "Run anyway").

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
| `src-tauri/src/system.rs` | commands, Ollama status (`/api/ps`), nvidia-smi, ntfy |
| `src-tauri/src/config.rs` | TOML settings, validation and per-OS defaults |
| `src-tauri/src/update.rs` | update check and install |
| `src-tauri/src/i18n.rs` | English and French texts on the Rust side |
| `ui/` | window (HTML, CSS and JavaScript, no dependency and no build step); `ui/i18n.js` holds the French texts |

## Releasing

First time: follow [PUBLISHING.md](PUBLISHING.md) (signing key and repository settings). Then:

1. bump the version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`;
2. write the changes in `CHANGELOG.md`;
3. `git commit -am "Release 0.2.0" && git tag v0.2.0 && git push && git push origin v0.2.0`.

The **Release** workflow builds and signs the installers, then publishes the release. Installed copies offer it at
their next start, or within 12 hours.

## Ideas

- show and control another machine (gaming PC or home server) from the same icon;
- schedules ("no local AI in the evening");
- unload models only, instead of stopping Ollama, for light games.

## License

MIT
