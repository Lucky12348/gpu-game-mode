//! System access: windowless commands, Ollama status, ntfy notifications.

use crate::i18n::t;
use serde::{Deserialize, Serialize};
use std::process::{Command, Output};
use std::time::Duration;

/// Builds a command that does not open a console window on Windows.
pub fn command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Starts a program without waiting for it. A thread collects its exit status, so it does not
/// stay behind as a zombie process on Linux.
pub fn spawn(mut c: Command) -> std::io::Result<()> {
    let mut child = c.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Runs a command (program then arguments) and returns a readable error when it fails.
pub fn run(args: &[String]) -> Result<Output, String> {
    let (prog, rest) = args
        .split_first()
        .ok_or(t("empty command", "commande vide"))?;
    let out = command(prog)
        .args(rest)
        .output()
        .map_err(|e| format!("{prog} : {e}"))?;
    if out.status.success() {
        Ok(out)
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(format!(
            "« {} » {} ({}){}",
            args.join(" "),
            t("failed", "a échoué"),
            out.status,
            if err.is_empty() {
                String::new()
            } else {
                format!(" : {err}")
            }
        ))
    }
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(true)
        .build()
        .into()
}

#[derive(Deserialize)]
struct Ps {
    #[serde(default)]
    models: Vec<PsModel>,
}

#[derive(Deserialize)]
struct PsModel {
    name: String,
    #[serde(default)]
    size_vram: u64,
}

/// Model loaded in memory by Ollama.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Model {
    pub name: String,
    pub vram_mb: u64,
}

/// Loaded models, or `None` when Ollama does not answer.
pub fn ollama_models(url: &str) -> Option<Vec<Model>> {
    let text = agent(Duration::from_secs(2))
        .get(&format!("{}/api/ps", url.trim_end_matches('/')))
        .call()
        .ok()?
        .body_mut()
        .read_to_string()
        .ok()?;
    parse_ps(&text)
}

fn parse_ps(text: &str) -> Option<Vec<Model>> {
    let ps: Ps = serde_json::from_str(text).ok()?;
    Some(
        ps.models
            .into_iter()
            .map(|m| Model {
                name: m.name,
                vram_mb: m.size_vram / 1_048_576,
            })
            .collect(),
    )
}

/// Ollama version at this address ("Test" button in the Local AI tab).
pub fn ollama_version(url: &str) -> Result<String, String> {
    let text = agent(Duration::from_secs(3))
        .get(&format!("{}/api/version", url.trim_end_matches('/')))
        .call()
        .map_err(|e| {
            format!(
                "{} : {e}",
                t("Ollama does not answer", "Ollama ne répond pas")
            )
        })?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(v["version"].as_str().unwrap_or("?").to_string())
}

/// Sends an ntfy notification and waits for the answer (used by the "Test" button).
pub fn ntfy_send(
    url: &str,
    token: &str,
    title: &str,
    message: &str,
    priority: u8,
) -> Result<(), String> {
    if url.is_empty() {
        return Err(t("No ntfy address", "Aucune adresse ntfy").into());
    }
    let mut r = agent(Duration::from_secs(10))
        .post(url)
        .header("Title", title)
        .header("Priority", &priority.to_string())
        .header("Tags", "video_game");
    if !token.is_empty() {
        r = r.header("Authorization", &format!("Bearer {token}"));
    }
    r.send(message.as_bytes())
        .map(|_| ())
        .map_err(|e| format!("ntfy : {e}"))
}

/// Sends an ntfy notification in the background. Never blocks, ignores errors.
pub fn ntfy(url: &str, token: &str, title: &str, message: &str, priority: u8) {
    if url.is_empty() {
        return;
    }
    let (url, token) = (url.to_string(), token.to_string());
    let (title, message) = (title.to_string(), message.to_string());
    std::thread::spawn(move || {
        let _ = ntfy_send(&url, &token, &title, &message, priority);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ollama_ps() {
        let t = r#"{"models":[{"name":"qwen3:8b","model":"qwen3:8b","size":6000000000,"size_vram":5242880000}]}"#;
        assert_eq!(
            parse_ps(t).unwrap(),
            vec![Model {
                name: "qwen3:8b".into(),
                vram_mb: 5000
            }]
        );
        assert_eq!(parse_ps(r#"{"models":[]}"#).unwrap(), vec![]);
        assert!(parse_ps("not json").is_none());
    }

    #[test]
    fn failing_command() {
        let e = run(&["program-that-does-not-exist-ggm".into()]).unwrap_err();
        assert!(e.contains("program-that-does-not-exist-ggm"));
        assert!(run(&[]).is_err());
    }
}
