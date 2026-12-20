//! Detects a running game: Steam registry (Windows), program names, game folders and
//! command-line patterns.

use crate::config::{expand, Detection};
use regex::Regex;
use std::collections::HashMap;
use std::path::PathBuf;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// What we keep from a process for detection.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Proc {
    pub name: String,
    pub exe: String,
    pub cmd: String,
}

/// Rules compiled once from the settings.
pub struct Rules {
    patterns: Option<Regex>,
    appid: Regex,
    programs: Vec<String>,
    folders: Vec<String>,
    ignore: Vec<String>,
    steam: bool,
    steam_ignore: Vec<u32>,
}

/// What was found: a name to show, or a Steam app whose name is looked up afterwards.
#[derive(Debug, PartialEq)]
enum Hit {
    Name(String),
    Steam(u32),
}

fn normalize(path: &str) -> String {
    let s = path.replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

impl Rules {
    pub fn new(d: &Detection) -> Self {
        let patterns = if d.patterns.is_empty() {
            None
        } else {
            Regex::new(&d.patterns.join("|")).ok()
        };
        Self {
            patterns,
            appid: Regex::new(r"AppId=(\d+)").unwrap(),
            programs: d.programs.iter().map(|x| x.to_lowercase()).collect(),
            folders: d.folders.iter().map(|x| normalize(&expand(x))).collect(),
            ignore: d.ignore.iter().map(|x| x.to_lowercase()).collect(),
            steam: d.steam,
            steam_ignore: d
                .steam_ignore
                .iter()
                .filter_map(|x| x.parse().ok())
                .collect(),
        }
    }

    /// Returns the name of the game found among the processes, if any
    /// (Steam games as "Steam (id)": see `running_game` for their real name).
    #[cfg(test)]
    pub fn find(&self, procs: &[Proc]) -> Option<String> {
        self.find_hit(procs).map(|h| match h {
            Hit::Name(n) => n,
            Hit::Steam(id) => format!("Steam ({id})"),
        })
    }

    fn find_hit(&self, procs: &[Proc]) -> Option<Hit> {
        for p in procs {
            let name = p.name.to_lowercase();
            if self.ignore.contains(&name) {
                continue;
            }
            // 1. program added by hand
            if self.programs.contains(&name) {
                return Some(Hit::Name(p.name.clone()));
            }
            // 2. game folder: the game name is the folder right below it
            let exe = normalize(&p.exe);
            for d in &self.folders {
                if let Some(rest) = exe.strip_prefix(d.as_str()) {
                    if let Some(rest) = rest.strip_prefix('/') {
                        // keep the original case for display
                        let start = p.exe.len() - rest.len();
                        let game = p.exe[start..]
                            .split(['/', '\\'])
                            .next()
                            .unwrap_or(&p.name)
                            .to_string();
                        return Some(Hit::Name(game));
                    }
                }
            }
            // 3. command-line patterns
            if let Some(re) = &self.patterns {
                if p.cmd.contains("gpu-game-mode") || p.cmd.contains("mode-jeu") {
                    continue;
                }
                if re.is_match(&p.cmd) {
                    let id = self
                        .appid
                        .captures(&p.cmd)
                        .and_then(|c| c[1].parse::<u32>().ok());
                    match id {
                        Some(id) if self.steam_ignore.contains(&id) => continue,
                        Some(id) => return Some(Hit::Steam(id)),
                        None => return Some(Hit::Name(p.name.clone())),
                    }
                }
            }
        }
        None
    }

    /// Running Steam app, unless it is a tool from the ignore list.
    fn steam_app(&self) -> Option<u32> {
        if !self.steam {
            return None;
        }
        running_steam_game().filter(|id| !self.steam_ignore.contains(id))
    }
}

/// Snapshot of the machine's processes.
pub struct Snapshot {
    sys: System,
    /// Steam game names, looked up once per app.
    steam_names: HashMap<u32, String>,
}

impl Snapshot {
    pub fn new() -> Self {
        Self {
            sys: System::new(),
            steam_names: HashMap::new(),
        }
    }

    fn steam_name(&mut self, id: u32) -> String {
        self.steam_names
            .entry(id)
            .or_insert_with(|| steam_app_name(id).unwrap_or_else(|| format!("Steam ({id})")))
            .clone()
    }

    pub fn read(&mut self) -> Vec<Proc> {
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_exe(UpdateKind::OnlyIfNotSet)
                .with_cmd(UpdateKind::OnlyIfNotSet),
        );
        self.sys
            .processes()
            .values()
            .map(|p| Proc {
                name: p.name().to_string_lossy().into_owned(),
                exe: p
                    .exe()
                    .map(|e| e.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                cmd: p
                    .cmd()
                    .iter()
                    .map(|a| a.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" "),
            })
            .collect()
    }

    /// Running programs with a known executable, to add them as games from the app.
    pub fn running_programs(&mut self) -> Vec<Proc> {
        let mut v: Vec<Proc> = self
            .read()
            .into_iter()
            .filter(|p| !p.exe.is_empty() && !is_system(&p.exe))
            .collect();
        v.sort_by_key(|p| p.name.to_lowercase());
        v.dedup_by(|a, b| a.exe == b.exe);
        v
    }

    /// Kills every process with one of these names. Returns how many were stopped.
    pub fn kill(&mut self, names: &[String]) -> usize {
        self.read();
        let names: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
        self.sys
            .processes()
            .values()
            .filter(|p| names.contains(&p.name().to_string_lossy().to_lowercase()))
            .filter(|p| p.kill())
            .count()
    }
}

fn is_system(exe: &str) -> bool {
    let e = exe.replace('\\', "/").to_lowercase();
    [
        "c:/windows/",
        "c:/program files/windowsapps/microsoft.",
        "/usr/lib/systemd/",
        "/usr/libexec/",
        "/usr/sbin/",
        "/sbin/",
    ]
    .iter()
    .any(|d| e.starts_with(d))
}

/// Windows: id of the running Steam game, read from the registry.
#[cfg(windows)]
pub fn running_steam_game() -> Option<u32> {
    use winreg::enums::HKEY_CURRENT_USER;
    let key = winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .ok()?;
    let id: u32 = key.get_value("RunningAppID").ok()?;
    (id != 0).then_some(id)
}

/// Linux: Steam games are found through the `SteamLaunch AppId=` pattern.
#[cfg(not(windows))]
pub fn running_steam_game() -> Option<u32> {
    None
}

/// Looks for a running game, in processes then through Steam.
pub fn running_game(rules: &Rules, snap: &mut Snapshot) -> Option<String> {
    let procs = snap.read();
    match (rules.find_hit(&procs), rules.steam_app()) {
        (Some(Hit::Name(name)), _) => Some(name),
        (Some(Hit::Steam(id)), _) | (None, Some(id)) => Some(snap.steam_name(id)),
        (None, None) => None,
    }
}

// --- Steam game names, read from Steam's own files (no network) ------------------------------

/// Steam installation folders on this machine.
fn steam_roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        winreg::RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Valve\Steam")
            .and_then(|k| k.get_value::<String, _>("SteamPath"))
            .map(|p| vec![PathBuf::from(p)])
            .unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        let Some(home) = dirs::home_dir() else {
            return vec![];
        };
        [
            ".local/share/Steam",
            ".steam/steam",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        ]
        .iter()
        .map(|p| home.join(p))
        .collect()
    }
}

/// Values of a key in a Steam text file (`"path"   "D:\\SteamLibrary"`).
fn vdf_values(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.trim().split('"').collect();
            (parts.len() >= 4 && parts[1] == key).then(|| parts[3].replace("\\\\", "\\"))
        })
        .collect()
}

/// Name of a Steam app, from the `appmanifest_<id>.acf` file of the library holding it.
fn steam_app_name(id: u32) -> Option<String> {
    let mut libraries = vec![];
    for root in steam_roots() {
        if let Ok(text) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
            libraries.extend(vdf_values(&text, "path").into_iter().map(PathBuf::from));
        }
        libraries.push(root);
    }
    libraries.iter().find_map(|lib| {
        let text =
            std::fs::read_to_string(lib.join(format!("steamapps/appmanifest_{id}.acf"))).ok()?;
        vdf_values(&text, "name")
            .into_iter()
            .next()
            .filter(|n| !n.trim().is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, exe: &str, cmd: &str) -> Proc {
        Proc {
            name: name.into(),
            exe: exe.into(),
            cmd: cmd.into(),
        }
    }

    fn rules(patterns: &[&str], folders: &[&str], ignore: &[&str]) -> Rules {
        Rules::new(&Detection {
            steam: false,
            programs: vec!["Minecraft.exe".into()],
            patterns: patterns.iter().map(|s| s.to_string()).collect(),
            folders: folders.iter().map(|s| s.to_string()).collect(),
            ignore: ignore.iter().map(|s| s.to_string()).collect(),
            steam_ignore: vec!["431960".into()],
        })
    }

    #[test]
    fn nothing_without_a_game() {
        let r = Rules::new(&Detection::default());
        let procs = vec![
            p("firefox", "/usr/lib/firefox/firefox", "firefox"),
            p("explorer.exe", r"C:\Windows\explorer.exe", "explorer.exe"),
        ];
        assert_eq!(r.find(&procs), None);
    }

    #[test]
    fn folder_gives_the_game_name() {
        let r = rules(&[], &["/games/steamapps/common"], &[]);
        let procs = vec![p(
            "bg3",
            "/games/steamapps/common/Baldurs Gate 3/bin/bg3",
            "bg3",
        )];
        assert_eq!(r.find(&procs).as_deref(), Some("Baldurs Gate 3"));
    }

    #[test]
    fn sibling_folder_does_not_match() {
        let r = rules(&[], &["/games/common"], &[]);
        let procs = vec![p("x", "/games/common-tools/x", "x")];
        assert_eq!(r.find(&procs), None);
    }

    #[test]
    fn ignored_program() {
        let r = rules(&[], &["/games"], &["CrashReportClient.exe"]);
        let procs = vec![p(
            "crashreportclient.exe",
            "/games/Fortnite/CrashReportClient.exe",
            "",
        )];
        assert_eq!(r.find(&procs), None);
    }

    #[test]
    fn program_added_by_hand() {
        let r = rules(&[], &[], &[]);
        let procs = vec![p("minecraft.EXE", r"C:\Games\minecraft.exe", "")];
        assert_eq!(r.find(&procs).as_deref(), Some("minecraft.EXE"));
    }

    #[test]
    fn steam_pattern_on_linux() {
        let r = Rules::new(&Detection::default());
        let procs = vec![p(
            "reaper",
            "/home/l/.steam/ubuntu12_32/reaper",
            "reaper SteamLaunch AppId=1245620 -- proton waitforexitandrun",
        )];
        if cfg!(windows) {
            // no default pattern on Windows: the registry is used instead
            assert_eq!(r.find(&procs), None);
        } else {
            assert_eq!(r.find(&procs).as_deref(), Some("Steam (1245620)"));
        }
    }

    #[test]
    fn appid_zero_is_ignored() {
        let r = rules(&["SteamLaunch AppId=[1-9]"], &[], &[]);
        let procs = vec![p("reaper", "", "reaper SteamLaunch AppId=0")];
        assert_eq!(r.find(&procs), None);
    }

    #[test]
    fn does_not_detect_itself() {
        let r = rules(&["gamescope"], &[], &[]);
        let procs = vec![p("gpu-game-mode", "", "gpu-game-mode --test gamescope")];
        assert_eq!(r.find(&procs), None);
    }

    #[test]
    fn ignored_steam_app() {
        // Wallpaper Engine launched through Steam is not a game
        let r = rules(&["SteamLaunch AppId=[1-9]"], &[], &[]);
        let wallpaper = p(
            "reaper",
            "",
            "reaper SteamLaunch AppId=431960 -- wallpaper32",
        );
        let game = p("reaper", "", "reaper SteamLaunch AppId=1245620 -- proton");
        assert_eq!(r.find(std::slice::from_ref(&wallpaper)), None);
        assert_eq!(
            r.find(&[wallpaper, game]).as_deref(),
            Some("Steam (1245620)")
        );
    }

    #[test]
    fn steam_files() {
        let libraries = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t\t\"apps\"\n\t}\n}\n";
        assert_eq!(
            vdf_values(libraries, "path"),
            vec![r"C:\Program Files (x86)\Steam", r"D:\SteamLibrary"]
        );
        let manifest =
            "\"AppState\"\n{\n\t\"appid\"\t\t\"1245620\"\n\t\"name\"\t\t\"ELDEN RING\"\n}\n";
        assert_eq!(vdf_values(manifest, "name"), vec!["ELDEN RING"]);
        assert!(vdf_values(manifest, "missing").is_empty());
    }

    #[test]
    fn non_steam_pattern() {
        let r = rules(&["lutris-wrapper"], &[], &[]);
        let procs = vec![p("lutris-wrapper", "", "lutris-wrapper: Diablo")];
        assert_eq!(r.find(&procs).as_deref(), Some("lutris-wrapper"));
    }
}
