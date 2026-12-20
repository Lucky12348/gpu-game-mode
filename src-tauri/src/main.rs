// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod detection;
mod engine;
mod gpu;
mod i18n;
mod system;
mod update;

use engine::{Color, Engine, Log, Mode, Status};
use i18n::t;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent, Wry};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

const TRAY_ID: &str = "main";

/// Orders sent to the watcher thread.
enum Order {
    Mode(Mode),
    Reload,
    /// Give the GPU back to the AI before an update, without quitting.
    Release,
    Quit,
}

struct Shared {
    status: Mutex<Status>,
    orders: Mutex<Sender<Order>>,
}

impl Shared {
    fn send(&self, o: Order) {
        if let Ok(tx) = self.orders.lock() {
            let _ = tx.send(o);
        }
    }
}

/// Tray menu items, updated on every check and when the language changes.
#[derive(Clone)]
struct Menus {
    status: MenuItem<Wry>,
    gpu: MenuItem<Wry>,
    auto: CheckMenuItem<Wry>,
    force_on: CheckMenuItem<Wry>,
    force_off: CheckMenuItem<Wry>,
    dashboard: MenuItem<Wry>,
    settings: MenuItem<Wry>,
    update: MenuItem<Wry>,
    autostart: CheckMenuItem<Wry>,
    quit: MenuItem<Wry>,
}

impl Menus {
    /// Static labels, in the current language.
    fn set_labels(&self) {
        let _ = self
            .auto
            .set_text(t("Automatic detection", "Détection automatique"));
        let _ = self
            .force_on
            .set_text(t("Force game mode", "Forcer le mode jeu"));
        let _ = self
            .force_off
            .set_text(t("Keep the AI available", "Garder l'IA disponible"));
        let _ = self.dashboard.set_text(t("Dashboard", "Tableau de bord"));
        let _ = self.settings.set_text(t("Settings…", "Réglages…"));
        let _ = self
            .update
            .set_text(t("Check for updates", "Rechercher une mise à jour"));
        let _ = self
            .autostart
            .set_text(t("Start with the session", "Lancer avec la session"));
        let _ = self.quit.set_text(t("Quit", "Quitter"));
    }
}

fn icon(c: Color) -> Image<'static> {
    let bytes: &'static [u8] = match c {
        Color::Available => include_bytes!("../icons/state-available.png"),
        Color::Busy => include_bytes!("../icons/state-busy.png"),
        Color::Game => include_bytes!("../icons/state-game.png"),
        Color::Unknown => include_bytes!("../icons/state-unknown.png"),
    };
    Image::from_bytes(bytes).expect("embedded PNG icon")
}

fn gpu_text(s: &Status) -> String {
    match &s.gpu {
        Some(g) => format!(
            "{} : {} / {} GB, {} %",
            t("GPU", "Carte"),
            gb(g.vram_used_mb),
            gb(g.vram_total_mb),
            g.load_pct
        ),
        None => t(
            "GPU: no readings for this card",
            "Carte : pas de relevés pour cette carte",
        )
        .into(),
    }
}

fn gb(mb: u64) -> String {
    let s = format!("{:.1}", mb as f64 / 1024.0);
    if i18n::current() == i18n::Lang::Fr {
        s.replace('.', ",")
    } else {
        s
    }
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Shows the window on a given tab.
fn navigate(app: &AppHandle, tab: &str) {
    show_window(app);
    let _ = app.emit("navigate", tab);
}

fn open_path(path: &std::path::Path) -> Result<(), String> {
    let mut c = if cfg!(windows) {
        system::command("notepad.exe")
    } else {
        system::command("xdg-open")
    };
    c.arg(path);
    system::spawn(c).map_err(|e| {
        format!(
            "{} {} : {e}",
            t("cannot open", "impossible d'ouvrir"),
            path.display()
        )
    })
}

/// Looks for an update 20 s after startup, then every 12 hours.
fn watch_updates(app: AppHandle, item: MenuItem<Wry>) {
    if !update::configured() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        sleep(Duration::from_secs(20)).await;
        loop {
            let cfg = config::load().unwrap_or_default();
            if cfg.updates.auto_check {
                if let Ok(info) = update::check(&app).await {
                    if let Some(v) = &info.new_version {
                        let _ = item.set_text(format!(
                            "{} {v}",
                            t("Update to version", "Mettre à jour vers la version")
                        ));
                        let _ = app.emit("update-available", &info);
                        if cfg.updates.auto_install {
                            app.state::<Shared>().send(Order::Release);
                            sleep(Duration::from_secs(5)).await;
                            let _ = update::install(&app).await;
                        }
                    }
                }
            }
            sleep(Duration::from_secs(12 * 3600)).await;
        }
    });
}

/// Async sleep without depending on tokio directly.
async fn sleep(d: Duration) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(d)).await;
}

// --- Commands called by the window ------------------------------------------------------------

#[tauri::command]
fn status(s: State<Shared>) -> Status {
    s.status.lock().map(|x| x.clone()).unwrap_or_default()
}

#[tauri::command]
fn set_mode(mode: String, s: State<Shared>) -> Result<(), String> {
    let m = Mode::parse(&mode).ok_or(format!("unknown mode: {mode}"))?;
    s.send(Order::Mode(m));
    Ok(())
}

#[tauri::command]
fn load_settings() -> Result<config::Config, String> {
    config::load()
}

#[tauri::command]
fn default_settings() -> config::Config {
    config::Config::default()
}

#[tauri::command]
fn save_settings(settings: config::Config, s: State<Shared>) -> Result<(), String> {
    config::save(&settings).map_err(i18n::punct)?;
    // Switch language right away so the window can ask for it before the watcher reloads.
    i18n::set(i18n::resolve(&settings.general.language));
    s.send(Order::Reload);
    Ok(())
}

#[tauri::command]
fn split_command(line: String) -> Vec<String> {
    config::split_command(&line)
}

#[tauri::command]
fn open_settings_file() -> Result<(), String> {
    let _ = config::load();
    open_path(&config::path())
}

#[tauri::command]
async fn running_programs() -> Vec<detection::Proc> {
    tauri::async_runtime::spawn_blocking(|| detection::Snapshot::new().running_programs())
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn test_ollama(url: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || system::ollama_version(&url))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn test_ntfy(url: String, token: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        system::ntfy_send(
            &url,
            &token,
            "GPU Game Mode",
            t(
                "Test notification: everything works.",
                "Notification de test : tout fonctionne.",
            ),
            2,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<update::UpdateInfo, String> {
    update::check(&app).await
}

#[tauri::command]
async fn install_update(app: AppHandle, s: State<'_, Shared>) -> Result<(), String> {
    // Give the GPU back to the AI before restarting: the new version resumes detection.
    s.send(Order::Release);
    update::install(&app).await
}

#[derive(serde::Serialize)]
struct AppInfo {
    version: String,
    os: String,
    language: String,
    settings_file: String,
    releases_page: Option<String>,
}

#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        language: i18n::code().into(),
        settings_file: config::path().display().to_string(),
        releases_page: update::releases_page(),
    }
}

/// Opens the releases page. The address is built into the app: the window cannot pass one.
#[tauri::command]
fn open_releases() -> Result<(), String> {
    let url = update::releases_page().ok_or("no releases page in this build")?;
    let mut c = system::command(if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    });
    c.arg(&url);
    system::spawn(c).map_err(|e| e.to_string())
}

#[tauri::command]
fn autostart(app: AppHandle, enabled: Option<bool>) -> Result<bool, String> {
    let al = app.autolaunch();
    match enabled {
        Some(true) => al.enable().map_err(|e| e.to_string())?,
        Some(false) => al.disable().map_err(|e| e.to_string())?,
        None => {}
    }
    al.is_enabled().map_err(|e| e.to_string())
}

// --- Watcher thread ---------------------------------------------------------------------------

fn watch(app: AppHandle, menus: Menus, rx: Receiver<Order>) {
    let mut log = Log::default();
    let (mut cfg, err) = match config::load() {
        Ok(c) => (c, None),
        Err(e) => (config::Config::default(), Some(e)),
    };
    i18n::set(i18n::resolve(&cfg.general.language));
    menus.set_labels();
    if let Some(e) = err {
        log.add(format!(
            "{} : {e}",
            t(
                "Unreadable settings, using defaults",
                "Réglages illisibles, valeurs par défaut utilisées"
            )
        ));
    }
    let mut engine = Engine::select(cfg.clone(), &mut log);
    let mut last_color = None;
    let mut last_status = String::new();
    let mut last_gpu = String::new();

    loop {
        match rx.recv_timeout(Duration::from_secs(cfg.general.interval_s)) {
            Ok(Order::Mode(m)) => engine.set_mode(m, &mut log),
            Ok(Order::Reload) => match config::load() {
                Ok(c) => {
                    cfg = c;
                    i18n::set(i18n::resolve(&cfg.general.language));
                    menus.set_labels();
                    last_status.clear();
                    last_gpu.clear();
                    engine.reload(cfg.clone(), &mut log);
                }
                Err(e) => log.add(format!(
                    "{} : {e}",
                    t("Settings not reloaded", "Réglages non rechargés")
                )),
            },
            Ok(Order::Release) => engine.release(&mut log),
            Ok(Order::Quit) | Err(RecvTimeoutError::Disconnected) => {
                engine.release(&mut log);
                app.exit(0);
                return;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }

        let s = engine.tick(&mut log);

        if let Some(tray) = app.tray_by_id(TRAY_ID) {
            if last_color != Some(s.color) {
                let _ = tray.set_icon(Some(icon(s.color)));
                last_color = Some(s.color);
            }
            let _ = tray.set_tooltip(Some(format!("GPU Game Mode : {}", s.short_text())));
        }
        let text = match &s.error {
            Some(_) => format!(
                "{} ({})",
                s.short_text(),
                t("error, see the window", "erreur, voir la fenêtre")
            ),
            None => s.short_text(),
        };
        if text != last_status {
            let _ = menus.status.set_text(&text);
            last_status = text;
        }
        let g = gpu_text(&s);
        if g != last_gpu {
            let _ = menus.gpu.set_text(&g);
            last_gpu = g;
        }
        let _ = menus.auto.set_checked(s.mode == Mode::Auto);
        let _ = menus.force_on.set_checked(s.mode == Mode::ForceOn);
        let _ = menus.force_off.set_checked(s.mode == Mode::ForceOff);

        let _ = app.emit("status", &s);
        if let Ok(mut p) = app.state::<Shared>().status.lock() {
            *p = s;
        }
    }
}

// --- Startup ----------------------------------------------------------------------------------

fn main() {
    // Set the language early so the first menu labels are right.
    i18n::set(i18n::resolve(
        &config::load()
            .map(|c| c.general.language)
            .unwrap_or_default(),
    ));
    let (tx, rx) = channel::<Order>();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_window(app)
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .manage(Shared {
            status: Mutex::new(Status::default()),
            orders: Mutex::new(tx),
        })
        .invoke_handler(tauri::generate_handler![
            status,
            set_mode,
            load_settings,
            default_settings,
            save_settings,
            split_command,
            open_settings_file,
            running_programs,
            test_ollama,
            test_ntfy,
            check_update,
            install_update,
            app_info,
            open_releases,
            autostart
        ])
        .setup(move |app| {
            let h = app.handle();
            let none = None::<&str>;
            let status = MenuItem::with_id(h, "status", "…", false, none)?;
            let gpu = MenuItem::with_id(h, "gpu", "…", false, none)?;
            let auto = CheckMenuItem::with_id(h, "auto", "", true, true, none)?;
            let force_on = CheckMenuItem::with_id(h, "force_on", "", true, false, none)?;
            let force_off = CheckMenuItem::with_id(h, "force_off", "", true, false, none)?;
            let enabled = h.autolaunch().is_enabled().unwrap_or(false);
            let autostart_item = CheckMenuItem::with_id(h, "autostart", "", true, enabled, none)?;
            let dashboard = MenuItem::with_id(h, "dashboard", "", true, none)?;
            let settings = MenuItem::with_id(h, "settings", "", true, none)?;
            let update_item = MenuItem::with_id(h, "update", "", true, none)?;
            let quit = MenuItem::with_id(h, "quit", "", true, none)?;
            let sep = || PredefinedMenuItem::separator(h);
            let menu = Menu::with_items(
                h,
                &[
                    &status,
                    &gpu,
                    &sep()?,
                    &auto,
                    &force_on,
                    &force_off,
                    &sep()?,
                    &dashboard,
                    &settings,
                    &update_item,
                    &autostart_item,
                    &sep()?,
                    &quit,
                ],
            )?;
            let menus = Menus {
                status,
                gpu,
                auto,
                force_on,
                force_off,
                dashboard,
                settings,
                update: update_item.clone(),
                autostart: autostart_item.clone(),
                quit,
            };
            menus.set_labels();

            TrayIconBuilder::with_id(TRAY_ID)
                .icon(icon(Color::Unknown))
                .tooltip("GPU Game Mode")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, ev| {
                    let s = app.state::<Shared>();
                    match ev.id().as_ref() {
                        "auto" => s.send(Order::Mode(Mode::Auto)),
                        "force_on" => s.send(Order::Mode(Mode::ForceOn)),
                        "force_off" => s.send(Order::Mode(Mode::ForceOff)),
                        "dashboard" => navigate(app, "dashboard"),
                        "settings" => navigate(app, "games"),
                        "update" => navigate(app, "app"),
                        "autostart" => {
                            let al = app.autolaunch();
                            let on = al.is_enabled().unwrap_or(false);
                            let _ = if on { al.disable() } else { al.enable() };
                            let _ = autostart_item.set_checked(al.is_enabled().unwrap_or(false));
                        }
                        "quit" => s.send(Order::Quit),
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = ev
                    {
                        show_window(tray.app_handle());
                    }
                })
                .build(h)?;

            watch_updates(h.clone(), update_item);
            let app_thread = h.clone();
            std::thread::Builder::new()
                .name("watcher".into())
                .spawn(move || watch(app_thread, menus, rx))?;
            Ok(())
        })
        .on_window_event(|w, ev| {
            // Closing the window hides it: the app stays in the notification area.
            if let WindowEvent::CloseRequested { api, .. } = ev {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("application startup")
        .run(|_app, ev| {
            if let RunEvent::ExitRequested { api, code, .. } = ev {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
