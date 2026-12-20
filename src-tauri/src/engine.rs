//! Core of the app: decides whether the AI must be paused, and applies the decision.
//!
//! Two engines:
//! - `Local`: the app detects games and stops Ollama itself (Windows PC, or Linux without script);
//! - `Script`: a system service (`mode-jeu` script) does everything and the app is only a front end.

use crate::config::{expand, Config};
use crate::detection::{running_game, Rules, Snapshot};
use crate::gpu::{self, Gpu};
use crate::i18n::t;
use crate::system::{self, Model};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Detection decides.
    #[default]
    Auto,
    /// Game mode forced: AI paused.
    ForceOn,
    /// AI kept available, even while a game runs.
    ForceOff,
}

impl Mode {
    fn as_str(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::ForceOn => "force_on",
            Mode::ForceOff => "force_off",
        }
    }

    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "auto" => Some(Mode::Auto),
            "force_on" | "on" => Some(Mode::ForceOn),
            "force_off" | "off" => Some(Mode::ForceOff),
            _ => None,
        }
    }
}

/// Tray icon color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    /// Green: AI available, nothing loaded.
    Available,
    /// Orange: a model is using the card.
    Busy,
    /// Red: game mode, AI paused.
    Game,
    /// Grey: Ollama does not answer and we did not stop it.
    Unknown,
}

/// Everything the tray icon and the window display.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub source: String,
    pub script: bool,
    pub mode: Mode,
    pub active: bool,
    /// `manual`, `game` or `none`.
    pub reason: String,
    pub game: Option<String>,
    pub since: Option<String>,
    pub ollama_online: bool,
    pub models: Vec<Model>,
    pub gpu: Option<Gpu>,
    pub color: Color,
    pub error: Option<String>,
    pub log: Vec<String>,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            source: String::new(),
            script: false,
            mode: Mode::Auto,
            active: false,
            reason: "none".into(),
            game: None,
            since: None,
            ollama_online: false,
            models: vec![],
            gpu: None,
            color: Color::Unknown,
            error: None,
            log: vec![],
        }
    }
}

impl Status {
    pub fn short_text(&self) -> String {
        crate::i18n::punct(self.short_text_raw())
    }

    fn short_text_raw(&self) -> String {
        match self.color {
            Color::Game => match &self.game {
                Some(g) => format!("{} : {g}", t("Game mode", "Mode jeu")),
                None => t("Game mode (forced)", "Mode jeu (forcé)").into(),
            },
            Color::Busy => format!(
                "{} ({})",
                t("AI in use", "IA en cours d'utilisation"),
                self.models
                    .iter()
                    .map(|m| m.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Color::Available => t("AI available", "IA disponible").into(),
            Color::Unknown => t("AI unreachable", "IA injoignable").into(),
        }
    }

    fn compute_color(&mut self) {
        self.color = if self.active {
            Color::Game
        } else if !self.ollama_online {
            Color::Unknown
        } else if self.models.is_empty() {
            Color::Available
        } else {
            Color::Busy
        };
    }
}

/// Latest events, shown in the window.
#[derive(Default)]
pub struct Log(VecDeque<String>);

impl Log {
    pub fn add(&mut self, msg: impl Into<String>) {
        let msg = crate::i18n::punct(msg.into());
        eprintln!("{msg}");
        let line = format!("{}  {}", chrono::Local::now().format("%d/%m %H:%M:%S"), msg);
        self.0.push_front(line);
        self.0.truncate(40);
    }
    fn lines(&self) -> Vec<String> {
        self.0.iter().cloned().collect()
    }
}

/// Should game mode be active? (pure function, tested below)
pub fn decide(
    mode: Mode,
    game_running: bool,
    active: bool,
    since_last_game: Option<Duration>,
    end_delay: Duration,
) -> bool {
    match mode {
        Mode::ForceOn => true,
        Mode::ForceOff => false,
        Mode::Auto => game_running || (active && since_last_game.is_some_and(|d| d < end_delay)),
    }
}

// ---------------------------------------------------------------------------------------------
// Local engine

pub struct Local {
    cfg: Config,
    rules: Rules,
    snap: Snapshot,
    mode: Mode,
    active: bool,
    reason: String,
    game: Option<String>,
    since: Option<String>,
    last_game: Option<Instant>,
    marker: PathBuf,
    mode_file: PathBuf,
    error: Option<String>,
    last_catch_up: Option<Instant>,
}

/// Where the app keeps its state between runs (paused AI, chosen mode).
fn state_dir() -> PathBuf {
    dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("gpu-game-mode")
}

impl Local {
    pub fn new(cfg: Config, log: &mut Log) -> Self {
        let marker = state_dir().join("ai-stopped");
        let mode_file = state_dir().join("mode");
        // A mode forced from the menu survives a restart of the app or of the PC.
        let mode = std::fs::read_to_string(&mode_file)
            .ok()
            .and_then(|m| Mode::parse(m.trim()))
            .unwrap_or_default();
        if mode != Mode::Auto {
            log.add(match mode {
                Mode::ForceOn => t(
                    "Game mode stays forced, as before the restart",
                    "Le mode jeu reste forcé, comme avant le redémarrage",
                ),
                _ => t(
                    "The AI stays available, as before the restart",
                    "L'IA reste disponible, comme avant le redémarrage",
                ),
            });
        }
        // If the app stopped in the middle of game mode, remember it so the AI gets restarted.
        let active = marker.exists();
        if active {
            log.add(t(
                "The AI was paused when the app last closed: checking",
                "L'IA était en pause à la dernière fermeture : vérification en cours",
            ));
        }
        Self {
            rules: Rules::new(&cfg.detection),
            cfg,
            snap: Snapshot::new(),
            mode,
            active,
            reason: if active { "game".into() } else { "none".into() },
            game: None,
            since: None,
            last_game: None,
            marker,
            mode_file,
            error: None,
            last_catch_up: None,
        }
    }

    fn stop_ai(&mut self) -> Result<String, String> {
        let ai = self.cfg.ai.clone();
        match ai.method.as_str() {
            "process" => {
                let n = self.snap.kill(&ai.processes);
                Ok(format!(
                    "{n} {}",
                    t("process(es) stopped", "processus arrêté(s)")
                ))
            }
            "docker" => {
                for c in &ai.containers {
                    let r = system::run(&[
                        "docker".into(),
                        "stop".into(),
                        "-t".into(),
                        "20".into(),
                        c.clone(),
                    ]);
                    if let Err(e) = r {
                        if !e.contains("No such container") {
                            return Err(e);
                        }
                    }
                }
                Ok(format!(
                    "{} : {}",
                    t("containers stopped", "conteneurs arrêtés"),
                    ai.containers.join(", ")
                ))
            }
            _ => system::run(&ai.stop_command)
                .map(|_| t("stop command run", "commande d'arrêt exécutée").into()),
        }
    }

    fn start_ai(&mut self) -> Result<String, String> {
        let ai = self.cfg.ai.clone();
        match ai.method.as_str() {
            "process" => {
                if ai.restart.trim().is_empty() {
                    return Ok(t("no program to restart", "aucun programme à relancer").into());
                }
                let p = expand(&ai.restart);
                system::spawn(system::command(&p))
                    .map(|_| format!("{p} {}", t("restarted", "relancé")))
                    .map_err(|e| {
                        format!(
                            "{} {p} : {e}",
                            t("cannot restart", "impossible de relancer")
                        )
                    })
            }
            "docker" => {
                for c in &ai.containers {
                    system::run(&["docker".into(), "start".into(), c.clone()])?;
                }
                Ok(format!(
                    "{} : {}",
                    t("containers started", "conteneurs relancés"),
                    ai.containers.join(", ")
                ))
            }
            _ => system::run(&ai.start_command)
                .map(|_| t("start command run", "commande de démarrage exécutée").into()),
        }
    }

    fn note_error(&mut self, e: String, log: &mut Log) {
        let e = crate::i18n::punct(e);
        if self.error.as_ref() != Some(&e) {
            log.add(format!("{} : {e}", t("Error", "Erreur")));
        }
        self.error = Some(e);
    }

    fn mark(&self, stopped: bool) {
        if stopped {
            if let Some(d) = self.marker.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(&self.marker, b"1");
        } else {
            let _ = std::fs::remove_file(&self.marker);
        }
    }

    pub fn tick(&mut self, log: &mut Log) -> Status {
        let game = running_game(&self.rules, &mut self.snap);
        if game.is_some() {
            self.last_game = Some(Instant::now());
            self.game = game.clone();
        }
        let wanted = decide(
            self.mode,
            game.is_some(),
            self.active,
            self.last_game.map(|t| t.elapsed()),
            Duration::from_secs(self.cfg.general.end_delay_s),
        );
        let ntfy = self.cfg.ntfy.clone();

        if wanted && !self.active {
            let reason = if self.mode == Mode::ForceOn {
                "manual"
            } else {
                "game"
            };
            match self.stop_ai() {
                Ok(detail) => {
                    self.active = true;
                    self.reason = reason.into();
                    self.since = Some(chrono::Local::now().to_rfc3339());
                    self.error = None;
                    self.mark(true);
                    // The stopped program may still answer for a moment: do not mistake it
                    // for a restart during the game right away.
                    self.last_catch_up = Some(Instant::now());
                    let why = match (&game, reason) {
                        (Some(g), "game") => format!("{g} {}", t("detected", "détecté")),
                        _ => t("forced from the menu", "forcé depuis le menu").into(),
                    };
                    log.add(format!(
                        "{} ({why}) : {detail}",
                        t("Game mode on", "Mode jeu activé")
                    ));
                    system::ntfy(
                        &ntfy.url,
                        &ntfy.token,
                        t("Game mode on", "Mode jeu activé"),
                        &format!("{} : {} ({why}).", host(), t("AI paused", "IA en pause")),
                        2,
                    );
                }
                Err(e) => self.note_error(e, log),
            }
        } else if !wanted && self.active {
            match self.start_ai() {
                Ok(detail) => {
                    self.active = false;
                    self.reason = "none".into();
                    self.game = None;
                    self.since = None;
                    self.error = None;
                    self.mark(false);
                    log.add(format!(
                        "{} : {detail}",
                        t(
                            "Game mode off, AI restarted",
                            "Mode jeu terminé, IA relancée"
                        )
                    ));
                    system::ntfy(
                        &ntfy.url,
                        &ntfy.token,
                        t("AI available again", "IA de nouveau disponible"),
                        &format!("{} : {}.", host(), t("game mode ended", "fin du mode jeu")),
                        2,
                    );
                }
                Err(e) => self.note_error(e, log),
            }
        } else if self.active && self.mode == Mode::ForceOn {
            self.reason = "manual".into();
        }

        let models = system::ollama_models(&self.cfg.general.ollama_url);
        // Catch-up: something restarted the AI during the game (an update, another tool).
        // At most every 30 s, so we do not insist if stopping has no effect.
        let may_catch_up = self
            .last_catch_up
            .is_none_or(|t| t.elapsed() > Duration::from_secs(30));
        if self.active && models.is_some() && may_catch_up {
            self.last_catch_up = Some(Instant::now());
            match self.stop_ai() {
                Ok(_) => log.add(t(
                    "Ollama came back during the game: paused again",
                    "Ollama relancé pendant le jeu : remis en pause",
                )),
                Err(e) => self.note_error(e, log),
            }
        }

        let mut s = Status {
            source: t("This machine", "Cette machine").into(),
            mode: self.mode,
            active: self.active,
            reason: self.reason.clone(),
            game: if self.active { self.game.clone() } else { None },
            since: self.since.clone(),
            ollama_online: models.is_some(),
            models: models.unwrap_or_default(),
            gpu: gpu::read(),
            error: self.error.clone(),
            log: log.lines(),
            ..Status::default()
        };
        s.compute_color();
        s
    }

    pub fn set_mode(&mut self, mode: Mode, log: &mut Log) {
        if mode != self.mode {
            log.add(match mode {
                Mode::Auto => t(
                    "Automatic detection restored",
                    "Détection automatique rétablie",
                ),
                Mode::ForceOn => t(
                    "Game mode forced from the menu",
                    "Mode jeu forcé depuis le menu",
                ),
                Mode::ForceOff => t(
                    "AI kept available, even if a game runs",
                    "IA gardée disponible, même si un jeu tourne",
                ),
            });
            let _ = std::fs::create_dir_all(state_dir());
            let _ = std::fs::write(&self.mode_file, mode.as_str());
        }
        self.mode = mode;
    }

    /// When the app closes: never leave the AI stopped behind us.
    pub fn release(&mut self, log: &mut Log) {
        if self.active {
            match self.start_ai() {
                Ok(_) => {
                    self.active = false;
                    self.mark(false);
                }
                Err(e) => log.add(format!(
                    "{} : {e}",
                    t("Error on exit", "Erreur à la fermeture")
                )),
            }
        }
    }
}

fn host() -> String {
    sysinfo::System::host_name().unwrap_or_else(|| "PC".into())
}

// ---------------------------------------------------------------------------------------------
// Script engine (system service)

/// JSON written by `mode-jeu etat --json` and /run/mode-jeu/etat.json.
/// The script keeps French field names: they are an external contract.
#[derive(Debug, Deserialize, PartialEq)]
pub struct ScriptStatus {
    #[serde(rename = "actif")]
    pub active: bool,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default, rename = "raison")]
    pub reason: String,
    #[serde(default, rename = "jeu")]
    pub game: Option<String>,
    #[serde(default, rename = "conteneurs_en_pause")]
    pub paused_containers: Vec<String>,
    #[serde(default, rename = "depuis")]
    pub since: Option<String>,
}

/// Maps the script's reason (`manuel`, `jeu`, `aucune`) to ours.
fn script_reason(r: &str) -> &'static str {
    match r {
        "manuel" | "manual" => "manual",
        "jeu" | "game" => "game",
        _ => "none",
    }
}

pub struct Script {
    path: String,
    ollama_url: String,
    status_file: PathBuf,
    error: Option<String>,
    last_active: Option<bool>,
}

impl Script {
    pub fn new(cfg: &Config) -> Self {
        Self {
            path: cfg.general.system_script.clone(),
            ollama_url: cfg.general.ollama_url.clone(),
            status_file: PathBuf::from("/run/mode-jeu/etat.json"),
            error: None,
            last_active: None,
        }
    }

    fn read_status(&self) -> Result<ScriptStatus, String> {
        let text = match std::fs::read_to_string(&self.status_file) {
            Ok(t) => t,
            Err(_) => {
                let out = system::run(&[self.path.clone(), "etat".into(), "--json".into()])?;
                String::from_utf8_lossy(&out.stdout).into_owned()
            }
        };
        serde_json::from_str(text.trim()).map_err(|e| {
            format!(
                "{} : {e}",
                t("unreadable script status", "état du script illisible")
            )
        })
    }

    pub fn tick(&mut self, log: &mut Log) -> Status {
        let models = system::ollama_models(&self.ollama_url);
        let mut s = Status {
            source: format!("{} ({})", t("System script", "Script système"), self.path),
            script: true,
            ollama_online: models.is_some(),
            models: models.unwrap_or_default(),
            gpu: gpu::read(),
            ..Status::default()
        };
        match self.read_status() {
            Ok(st) => {
                if self.last_active.is_some() && self.last_active != Some(st.active) {
                    log.add(if st.active {
                        format!(
                            "{} ({}) : {} {}",
                            t("Game mode on", "Mode jeu activé"),
                            st.game.clone().unwrap_or_else(|| st.reason.clone()),
                            t("paused", "en pause"),
                            st.paused_containers.join(", ")
                        )
                    } else {
                        t(
                            "Game mode off, AI restarted",
                            "Mode jeu terminé, IA relancée",
                        )
                        .into()
                    });
                }
                self.last_active = Some(st.active);
                s.active = st.active;
                s.mode = st.mode.as_deref().and_then(Mode::parse).unwrap_or_default();
                s.reason = script_reason(&st.reason).into();
                s.game = st.game;
                s.since = st.since;
                s.error = self.error.clone();
            }
            Err(err) => {
                if self.error.as_ref() != Some(&err) {
                    log.add(format!("{} : {err}", t("Error", "Erreur")));
                }
                let err = crate::i18n::punct(err);
                self.error = Some(err.clone());
                s.error = Some(err);
            }
        }
        s.log = log.lines();
        s.compute_color();
        s
    }

    pub fn set_mode(&mut self, mode: Mode, log: &mut Log) {
        let arg = match mode {
            Mode::Auto => "auto",
            Mode::ForceOn => "on",
            Mode::ForceOff => "off",
        };
        match system::run(&["sudo".into(), "-n".into(), self.path.clone(), arg.into()]) {
            Ok(_) => {
                self.error = None;
                log.add(format!(
                    "{} : {} {arg}",
                    t(
                        "Command sent to the system script",
                        "Commande envoyée au script système"
                    ),
                    self.path
                ));
            }
            Err(e) => {
                let msg = if e.contains("password") || e.contains("mot de passe") {
                    format!(
                        "{} /etc/sudoers.d/mode-jeu : {} ALL=(root) NOPASSWD: {}",
                        t(
                            "sudo asks for a password. Add to",
                            "sudo demande un mot de passe. Ajoute dans"
                        ),
                        std::env::var("USER").unwrap_or_else(|_| "user".into()),
                        self.path
                    )
                } else {
                    e
                };
                log.add(format!("{} : {msg}", t("Error", "Erreur")));
                self.error = Some(crate::i18n::punct(msg));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------

pub enum Engine {
    Local(Box<Local>),
    Script(Script),
}

fn script_available(cfg: &Config) -> bool {
    cfg!(unix) && Path::new(&cfg.general.system_script).exists()
}

impl Engine {
    /// Picks the engine: the system script when installed (Linux), the local engine otherwise.
    pub fn select(cfg: Config, log: &mut Log) -> Self {
        if script_available(&cfg) {
            log.add(format!(
                "{} {} : {}",
                t("Script", "Script"),
                cfg.general.system_script,
                t("found, the app drives it", "trouvé, l'appli le pilote")
            ));
            Engine::Script(Script::new(&cfg))
        } else {
            log.add(t(
                "Game detection by the app",
                "Détection des jeux par l'appli",
            ));
            Engine::Local(Box::new(Local::new(cfg, log)))
        }
    }

    /// Applies new settings without restarting the AI when the engine stays the same.
    pub fn reload(&mut self, cfg: Config, log: &mut Log) {
        let script = script_available(&cfg);
        match self {
            Engine::Local(m) if !script => {
                m.rules = Rules::new(&cfg.detection);
                m.cfg = cfg;
                log.add(t("Settings applied", "Réglages appliqués"));
            }
            _ => {
                self.release(log);
                *self = Engine::select(cfg, log);
            }
        }
    }

    pub fn tick(&mut self, log: &mut Log) -> Status {
        match self {
            Engine::Local(m) => m.tick(log),
            Engine::Script(m) => m.tick(log),
        }
    }

    pub fn set_mode(&mut self, mode: Mode, log: &mut Log) {
        match self {
            Engine::Local(m) => m.set_mode(mode, log),
            Engine::Script(m) => m.set_mode(mode, log),
        }
    }

    pub fn release(&mut self, log: &mut Log) {
        if let Engine::Local(m) = self {
            m.release(log)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: Duration = Duration::from_secs(120);

    #[test]
    fn forced_modes() {
        assert!(decide(Mode::ForceOn, false, false, None, D));
        assert!(!decide(Mode::ForceOff, true, true, None, D));
    }

    #[test]
    fn auto_follows_the_game() {
        assert!(decide(Mode::Auto, true, false, None, D));
        assert!(!decide(Mode::Auto, false, false, None, D));
    }

    #[test]
    fn auto_waits_for_the_end_delay() {
        let recent = Some(Duration::from_secs(30));
        let old = Some(Duration::from_secs(200));
        assert!(decide(Mode::Auto, false, true, recent, D));
        assert!(!decide(Mode::Auto, false, true, old, D));
        // back to auto after a forced mode without a game: restart right away
        assert!(!decide(Mode::Auto, false, true, None, D));
    }

    #[test]
    fn system_script_json() {
        let j = r#"{"actif":true,"mode":"auto","raison":"jeu","jeu":"Steam (12345)","conteneurs_en_pause":["ollama","immich-ml"],"depuis":"2026-12-12T13:24:45+00:00"}"#;
        let s: ScriptStatus = serde_json::from_str(j).unwrap();
        assert!(s.active);
        assert_eq!(s.game.as_deref(), Some("Steam (12345)"));
        assert_eq!(script_reason(&s.reason), "game");
        assert_eq!(Mode::parse(s.mode.as_deref().unwrap()), Some(Mode::Auto));
        let idle: ScriptStatus =
            serde_json::from_str(r#"{"actif":false,"raison":"aucune","jeu":null}"#).unwrap();
        assert!(!idle.active);
        assert_eq!(script_reason(&idle.reason), "none");
    }

    #[test]
    fn colors() {
        let mut s = Status {
            ollama_online: true,
            ..Status::default()
        };
        s.compute_color();
        assert_eq!(s.color, Color::Available);
        s.models = vec![Model {
            name: "qwen3:8b".into(),
            vram_mb: 5000,
        }];
        s.compute_color();
        assert_eq!(s.color, Color::Busy);
        s.active = true;
        s.compute_color();
        assert_eq!(s.color, Color::Game);
        let mut u = Status::default();
        u.compute_color();
        assert_eq!(u.color, Color::Unknown);
    }
}
