//! Detects a running game: Steam registry (Windows), program names, game folders and
//! command-line patterns.

use crate::config::{expand, Detection};
use regex::Regex;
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
        }
    }

    /// Returns the name of the game found among the processes, if any.
    pub fn find(&self, procs: &[Proc]) -> Option<String> {
        for p in procs {
            let name = p.name.to_lowercase();
            if self.ignore.contains(&name) {
                continue;
            }
            // 1. program added by hand
            if self.programs.contains(&name) {
                return Some(p.name.clone());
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
                        return Some(game);
                    }
                }
            }
            // 3. command-line patterns
            if let Some(re) = &self.patterns {
                if p.cmd.contains("gpu-game-mode") || p.cmd.contains("mode-jeu") {
                    continue;
                }
                if re.is_match(&p.cmd) {
                    let id = self.appid.captures(&p.cmd).map(|c| c[1].to_string());
                    return Some(match id {
                        Some(id) => format!("Steam ({id})"),
                        None => p.name.clone(),
                    });
                }
            }
        }
        None
    }

    pub fn steam(&self) -> bool {
        self.steam
    }
}

/// Snapshot of the machine's processes.
pub struct Snapshot {
    sys: System,
}

impl Snapshot {
    pub fn new() -> Self {
        Self { sys: System::new() }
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

/// Looks for a running game: Steam first, then processes.
pub fn running_game(rules: &Rules, snap: &mut Snapshot) -> Option<String> {
    let procs = snap.read();
    let found = rules.find(&procs);
    if rules.steam() {
        if let Some(id) = running_steam_game() {
            return Some(found.unwrap_or_else(|| format!("Steam ({id})")));
        }
    }
    found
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
    fn non_steam_pattern() {
        let r = rules(&["lutris-wrapper"], &[], &[]);
        let procs = vec![p("lutris-wrapper", "", "lutris-wrapper: Diablo")];
        assert_eq!(r.find(&procs).as_deref(), Some("lutris-wrapper"));
    }
}
