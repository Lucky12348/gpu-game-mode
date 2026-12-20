//! Settings, stored as TOML and edited from the app. The file is created on first launch
//! with defaults suited to the operating system.
//!
//! Location: `%APPDATA%\gpu-game-mode\config.toml` on Windows,
//! `~/.config/gpu-game-mode/config.toml` on Linux.

use crate::i18n::t;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub detection: Detection,
    pub ai: Ai,
    pub ntfy: Ntfy,
    pub updates: Updates,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct General {
    /// Interface language: `auto` (follow the system), `en` or `fr`.
    pub language: String,
    /// Seconds between two checks.
    pub interval_s: u64,
    /// Seconds without a game before the AI is restarted (avoids flapping between two matches).
    pub end_delay_s: u64,
    /// Ollama address on this machine, used to show loaded models.
    pub ollama_url: String,
    /// Linux: path of the system `mode-jeu` script. When it exists, the app drives it
    /// instead of acting on its own.
    pub system_script: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Detection {
    /// Windows: read the running Steam game from the registry.
    pub steam: bool,
    /// Exact program names counted as games (case-insensitive).
    pub programs: Vec<String>,
    /// Regular expressions matched against each process command line.
    pub patterns: Vec<String>,
    /// Any program started from one of these folders counts as a game.
    pub folders: Vec<String>,
    /// Program names ignored even when they live in a game folder.
    pub ignore: Vec<String>,
    /// Steam apps that are not games (Wallpaper Engine…): their number in the Steam store.
    pub steam_ignore: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Ai {
    /// `process` (stop then restart a program), `docker` (containers) or `commands`.
    pub method: String,
    /// `process` method: names of the programs to stop.
    pub processes: Vec<String>,
    /// `process` method: program to start again after the game.
    pub restart: String,
    /// `docker` method: containers to stop then start.
    pub containers: Vec<String>,
    /// `commands` method: stop command (program then arguments).
    pub stop_command: Vec<String>,
    /// `commands` method: start command.
    pub start_command: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Ntfy {
    /// Full topic URL, for example `https://ntfy.example.com/homelab`. Empty: no notification.
    pub url: String,
    /// Optional access token.
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Updates {
    /// Look for a new version at startup, then every 12 hours.
    pub auto_check: bool,
    /// Install new versions without asking (otherwise: a button in the app).
    pub auto_install: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            auto_check: true,
            auto_install: false,
        }
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            interval_s: 3,
            end_delay_s: 120,
            ollama_url: "http://127.0.0.1:11434".into(),
            system_script: "/usr/local/bin/mode-jeu".into(),
        }
    }
}

fn v(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| s.to_string()).collect()
}

/// Steam tools that stay open for hours and report themselves as running apps:
/// Wallpaper Engine, Lossless Scaling, SteamVR, Soundpad.
fn steam_tools() -> Vec<String> {
    v(&["431960", "993090", "250820", "629520"])
}

impl Default for Detection {
    fn default() -> Self {
        if cfg!(windows) {
            Self {
                steam: true,
                programs: vec![],
                patterns: vec![],
                folders: v(&[
                    r"C:\Program Files (x86)\Steam\steamapps\common",
                    r"D:\SteamLibrary\steamapps\common",
                    r"E:\SteamLibrary\steamapps\common",
                    r"C:\Program Files\Epic Games",
                    r"C:\Program Files (x86)\GOG Galaxy\Games",
                    r"C:\GOG Games",
                    r"C:\XboxGames",
                    r"C:\Program Files\EA Games",
                    r"C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games",
                ]),
                ignore: v(&[
                    "EpicGamesLauncher.exe",
                    "EpicWebHelper.exe",
                    "CrashReportClient.exe",
                    "UnityCrashHandler64.exe",
                    "steamwebhelper.exe",
                    "steamservice.exe",
                ]),
                steam_ignore: steam_tools(),
            }
        } else {
            Self {
                steam: true,
                programs: vec![],
                patterns: v(&[
                    r"SteamLaunch AppId=[1-9]",
                    r"lutris-wrapper",
                    r"wine(64)?-preloader",
                    r"proton waitforexitandrun",
                    r"gamescope",
                ]),
                folders: v(&["~/.local/share/Steam/steamapps/common", "~/Games"]),
                ignore: v(&["steamwebhelper", "steam"]),
                steam_ignore: steam_tools(),
            }
        }
    }
}

impl Default for Ai {
    fn default() -> Self {
        if cfg!(windows) {
            Self {
                method: "process".into(),
                processes: v(&["ollama app.exe", "ollama.exe", "llama-server.exe"]),
                restart: r"%LOCALAPPDATA%\Programs\Ollama\ollama app.exe".into(),
                containers: v(&["ollama"]),
                stop_command: vec![],
                start_command: vec![],
            }
        } else {
            Self {
                method: "commands".into(),
                processes: v(&["ollama"]),
                restart: String::new(),
                containers: v(&["ollama"]),
                stop_command: v(&["sudo", "-n", "systemctl", "stop", "ollama"]),
                start_command: v(&["sudo", "-n", "systemctl", "start", "ollama"]),
            }
        }
    }
}

pub fn dir() -> PathBuf {
    dirs::config_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".config")))
        .unwrap_or_else(std::env::temp_dir)
        .join("gpu-game-mode")
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

const HEADER: &str = "\
# GPU Game Mode settings. The easiest way to change them is from the app (Games, Local AI, Notifications tabs).
# This file stays readable and can be edited by hand; the app reads it at startup.
";

/// Reads the settings, or creates the file with defaults when it does not exist.
pub fn load() -> Result<Config, String> {
    let p = path();
    match std::fs::read_to_string(&p) {
        Ok(text) => {
            private(&p);
            parse(&text).map_err(|e| format!("{} : {e}", p.display()))
        }
        Err(_) => {
            let c = Config::default();
            let _ = save(&c);
            Ok(c)
        }
    }
}

pub fn parse(text: &str) -> Result<Config, String> {
    let c: Config = toml::from_str(text).map_err(|e| e.to_string())?;
    validate(&c)?;
    Ok(c)
}

/// Checks that the settings are consistent; the error message is shown as is in the app.
pub fn validate(c: &Config) -> Result<(), String> {
    if !["auto", "en", "fr"].contains(&c.general.language.as_str()) {
        return Err(t(
            "Language must be auto, en or fr",
            "La langue doit être auto, en ou fr",
        )
        .into());
    }
    if c.general.interval_s == 0 || c.general.interval_s > 60 {
        return Err(t(
            "The check interval must be between 1 and 60 seconds",
            "L'intervalle de vérification doit être compris entre 1 et 60 secondes",
        )
        .into());
    }
    if c.general.end_delay_s > 3600 {
        return Err(t(
            "The delay after a game cannot exceed one hour",
            "Le délai après la fin du jeu ne peut pas dépasser une heure",
        )
        .into());
    }
    if !c.general.ollama_url.starts_with("http://") && !c.general.ollama_url.starts_with("https://")
    {
        return Err(t(
            "The Ollama address must start with http:// or https://",
            "L'adresse d'Ollama doit commencer par http:// ou https://",
        )
        .into());
    }
    match c.ai.method.as_str() {
        "process" if c.ai.processes.is_empty() => {
            return Err(t(
                "Add at least one program to stop",
                "Indique au moins un programme à arrêter",
            )
            .into())
        }
        "docker" if c.ai.containers.is_empty() => {
            return Err(t(
                "Add at least one container to stop",
                "Indique au moins un conteneur à arrêter",
            )
            .into())
        }
        "commands" if c.ai.stop_command.is_empty() || c.ai.start_command.is_empty() => {
            return Err(t(
                "Enter both a stop command and a start command",
                "Indique une commande d'arrêt et une commande de démarrage",
            )
            .into())
        }
        "process" | "docker" | "commands" => {}
        other => {
            return Err(format!(
                "{} « {other} » (process, docker, commands)",
                t("Unknown method", "Méthode inconnue")
            ))
        }
    }
    if let Some(id) = c
        .detection
        .steam_ignore
        .iter()
        .find(|id| id.is_empty() || !id.chars().all(|ch| ch.is_ascii_digit()))
    {
        return Err(format!(
            "{} « {id} »",
            t(
                "An ignored Steam app must be a number, as in its store address:",
                "Une appli Steam ignorée doit être un numéro, comme dans son adresse du magasin :"
            )
        ));
    }
    // Docker reads a name starting with "-" as an option: only accept real container names.
    let container = regex::Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.-]*$").unwrap();
    if let Some(name) = c.ai.containers.iter().find(|n| !container.is_match(n)) {
        return Err(format!(
            "{} « {name} »",
            t("Invalid container name", "Nom de conteneur invalide")
        ));
    }
    for p in &c.detection.patterns {
        regex::Regex::new(p)
            .map_err(|e| format!("{} « {p} » : {e}", t("Invalid pattern", "Motif invalide")))?;
    }
    if !c.ntfy.url.is_empty()
        && !c.ntfy.url.starts_with("http://")
        && !c.ntfy.url.starts_with("https://")
    {
        return Err(t(
            "The ntfy address must start with http:// or https://",
            "L'adresse ntfy doit commencer par http:// ou https://",
        )
        .into());
    }
    Ok(())
}

/// Validates then writes the settings (atomically, through a temporary file).
pub fn save(c: &Config) -> Result<(), String> {
    validate(c)?;
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let text = format!(
        "{HEADER}\n{}",
        toml::to_string_pretty(c).map_err(|e| e.to_string())?
    );
    let tmp = path().with_extension("toml.tmp");
    write_private(&tmp, text.as_bytes()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path()).map_err(|e| e.to_string())
}

/// The file can hold the ntfy token: on Linux, only its owner may read it (0600).
#[cfg(unix)]
fn write_private(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let _ = std::fs::remove_file(path);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(data)
}

#[cfg(not(unix))]
fn write_private(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, data)
}

/// Settings files written by version 0.1.0 were readable by every account: tighten them.
#[cfg(unix)]
fn private(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(m) = std::fs::metadata(path) {
        if m.permissions().mode() & 0o077 != 0 {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

#[cfg(not(unix))]
fn private(_: &std::path::Path) {}

/// Splits a command line typed in the app (single or double quotes allowed).
pub fn split_command(line: &str) -> Vec<String> {
    let mut args = vec![];
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut in_arg = false;
    for ch in line.chars() {
        match (quote, ch) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"') | (None, '\'') => {
                quote = Some(ch);
                in_arg = true;
            }
            (None, c) if c.is_whitespace() => {
                if in_arg {
                    args.push(std::mem::take(&mut cur));
                    in_arg = false;
                }
            }
            (None, c) => {
                cur.push(c);
                in_arg = true;
            }
        }
    }
    if in_arg {
        args.push(cur);
    }
    args
}

/// Expands a leading `~` and `%NAME%` (Windows) or `$NAME` variables.
pub fn expand(path: &str) -> String {
    let mut s = path.to_string();
    if let Some(rest) = s.strip_prefix('~') {
        if let Some(h) = dirs::home_dir() {
            s = format!("{}{}", h.display(), rest);
        }
    }
    let re = regex::Regex::new(r"%([A-Za-z0-9_]+)%|\$\{?([A-Za-z_][A-Za-z0-9_]*)\}?").unwrap();
    re.replace_all(&s, |c: &regex::Captures| {
        let name = c.get(1).or_else(|| c.get(2)).unwrap().as_str();
        std::env::var(name).unwrap_or_else(|_| c[0].to_string())
    })
    .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_round_trip() {
        let c = Config::default();
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(parse(&text).unwrap(), c);
    }

    #[test]
    fn partial_file_filled_with_defaults() {
        let c = parse("[general]\nend_delay_s = 30\n").unwrap();
        assert_eq!(c.general.end_delay_s, 30);
        assert_eq!(c.general.interval_s, 3);
        assert_eq!(c.ai, Ai::default());
    }

    #[test]
    fn readable_errors() {
        assert!(parse("[ai]\nmethod = \"magic\"\n")
            .unwrap_err()
            .contains("magic"));
        assert!(parse("[ai]\nmethod = \"docker\"\ncontainers = []\n").is_err());
        assert!(parse("[general]\nollama_url = \"localhost\"\n").is_err());
        assert!(parse("[general]\nlanguage = \"de\"\n").is_err());
        assert!(parse("[detection]\npatterns = [\"(\"]\n").is_err());
        assert!(parse("[general]\ninterval_s = 0\n").is_err());
        assert!(parse("[ntfy]\nurl = \"httpfoo\"\n").is_err());
        assert!(parse("[detection]\nsteam_ignore = [\"Wallpaper\"]\n").is_err());
        assert!(parse("[ai]\nmethod = \"docker\"\ncontainers = [\"--help\"]\n").is_err());
        assert!(parse("[ai]\nmethod = \"docker\"\ncontainers = [\"my-ollama_2.0\"]\n").is_ok());
    }

    #[test]
    fn files_from_version_0_1_get_the_steam_tools() {
        // a 0.1.0 file has no steam_ignore key: the defaults fill it in
        let c = parse("[detection]\nsteam = true\nprograms = [\"game.exe\"]\n").unwrap();
        assert_eq!(c.detection.programs, vec!["game.exe"]);
        assert!(c.detection.steam_ignore.contains(&"431960".to_string()));
    }

    #[test]
    fn command_splitting() {
        assert_eq!(
            split_command("sc stop Ollama"),
            vec!["sc", "stop", "Ollama"]
        );
        assert_eq!(
            split_command(r#"sh -c "echo a b"  'x y' """#),
            vec!["sh", "-c", "echo a b", "x y", ""]
        );
        assert!(split_command("   ").is_empty());
    }

    #[test]
    fn variables() {
        std::env::set_var("GGM_TEST", "X");
        assert_eq!(expand(r"%GGM_TEST%\a"), r"X\a");
        assert_eq!(expand("$GGM_TEST/a"), "X/a");
        assert_eq!(expand("%GGM_MISSING%"), "%GGM_MISSING%");
    }
}
