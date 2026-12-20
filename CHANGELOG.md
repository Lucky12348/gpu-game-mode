# Changelog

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
