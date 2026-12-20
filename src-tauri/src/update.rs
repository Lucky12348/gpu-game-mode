//! Updates from the repository's GitHub releases.
//!
//! The repository and the signing public key are baked in at build time by the release
//! workflow (`GGM_REPOSITORY` and `GGM_PUBKEY` variables). A build made by hand, without
//! them, does not look for updates.

use crate::i18n::t;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime};
use tauri_plugin_updater::UpdaterExt;

pub const REPOSITORY: Option<&str> = option_env!("GGM_REPOSITORY");
const PUBKEY: Option<&str> = option_env!("GGM_PUBKEY");

#[derive(Debug, Clone, Serialize, Default)]
pub struct UpdateInfo {
    /// Are updates configured in this build?
    pub configured: bool,
    pub current_version: String,
    /// New version available, if any.
    pub new_version: Option<String>,
    pub notes: Option<String>,
    pub date: Option<String>,
    pub releases_page: Option<String>,
}

pub fn configured() -> bool {
    matches!((REPOSITORY, PUBKEY), (Some(r), Some(k)) if !r.is_empty() && !k.is_empty())
}

pub fn releases_page() -> Option<String> {
    REPOSITORY
        .filter(|r| !r.is_empty())
        .map(|r| format!("https://github.com/{r}/releases"))
}

async fn check_raw<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Option<tauri_plugin_updater::Update>, String> {
    let (Some(repo), Some(key)) = (REPOSITORY, PUBKEY) else {
        return Ok(None);
    };
    let url = format!("https://github.com/{repo}/releases/latest/download/latest.json");
    app.updater_builder()
        .pubkey(key)
        .endpoints(vec![url.parse().map_err(|e| format!("{e}"))?])
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| {
            format!(
                "{} : {e}",
                t(
                    "Could not check for updates",
                    "Recherche de mise à jour impossible"
                )
            )
        })
}

pub async fn check<R: Runtime>(app: &AppHandle<R>) -> Result<UpdateInfo, String> {
    let mut info = UpdateInfo {
        configured: configured(),
        current_version: app.package_info().version.to_string(),
        releases_page: releases_page(),
        ..Default::default()
    };
    if !info.configured {
        return Ok(info);
    }
    if let Some(u) = check_raw(app).await? {
        info.new_version = Some(u.version.clone());
        info.notes = u.body.clone();
        info.date = u.date.map(|d| d.to_string());
    }
    Ok(info)
}

/// Downloads and installs the new version, then restarts the app.
/// Progress is sent to the window through the `update-progress` event (0 to 100).
pub async fn install<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let u = check_raw(app).await?.ok_or(t(
        "No new version to install",
        "Aucune nouvelle version à installer",
    ))?;
    let mut received: u64 = 0;
    let app2 = app.clone();
    u.download_and_install(
        move |chunk, total| {
            received += chunk as u64;
            if let Some(total) = total.filter(|t| *t > 0) {
                let _ = app2.emit("update-progress", (received * 100 / total).min(100));
            }
        },
        || {},
    )
    .await
    .map_err(|e| {
        format!(
            "{} : {e}",
            t("Installation failed", "Installation impossible")
        )
    })?;
    app.restart();
}
