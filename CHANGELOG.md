# Changelog

## 0.2.2

- Fix: the Windows program and installers named "github" as their publisher, a default value taken from the app
  identifier. They now name the real publisher (Lucky12348), with a copyright notice, the license and the home page.
- README: what to do when Windows Defender flags the app by mistake, what the app does on the system, and what it
  sends over the network.
- If you installed the app in a custom folder on Windows, check the folder shown by the installer: this version does
  not find the previous choice by itself.

## 0.2.1

- Fix: on Windows, the app no longer runs `nvidia-smi` every few seconds. On PCs where a driver keeps finished
  processes in memory, this slowly filled the RAM (tens of thousands of leftover processes after two days). NVIDIA
  cards are now read through the Windows performance counters, like AMD and Intel ones, without launching a program.
- The GPU readouts on Windows recover by themselves after a graphics driver restart or update.

## 0.2.0

- GPU readouts for AMD and Intel cards: Windows performance counters (the ones Task Manager shows) when
  `nvidia-smi` is not there, and the `amdgpu` driver on Linux. With several NVIDIA cards, the biggest one is shown.
- Steam games are shown by their name instead of their number.
- Steam tools that are not games no longer hold game mode on: Wallpaper Engine, Lossless Scaling, SteamVR and
  Soundpad are ignored by default, and the list can be edited in the Games tab.
- A mode forced from the menu ("Force game mode", "Keep the AI available") is kept when the app or the PC restarts.
- Fix: the activity log no longer says "Ollama came back during the game" right when a game starts.
- Fix: programs started by the app (Ollama, the settings file, the releases page) no longer stay behind as zombie
  processes on Linux.
- Security: the settings file, which can hold the ntfy token, is now readable by its owner only on Linux; a warning
  shows when the token would travel over plain http://; container names and the ntfy address are checked more
  strictly; the window can no longer ask the app to open an arbitrary link; stricter content security policy.
- Releases: a `SHA256SUMS` file to check the downloads; signing key kept in a `release` environment limited to
  version tags; third-party actions pinned to a commit; dependency audit in the CI.

## 0.1.0

First public release.

- Tray icon in four colors (available, in use, game mode, unreachable) and tray menu.
- Game detection: Steam registry on Windows, game folders, program names (with a running-program picker),
  command-line patterns.
- Pauses Ollama during games (program, Docker or custom commands) and restarts it after a configurable delay.
- Front end for an optional Linux system script (`mode-jeu`).
- Full window: dashboard, Games, Local AI, Notifications and Application tabs; every setting is edited from the app.
- "Test" buttons for Ollama and ntfy.
- English and French interface, following the system language by default.
- Signed updates from GitHub releases, automatic or one click.
- Release workflow building Windows and Linux installers on every `v*` tag.
