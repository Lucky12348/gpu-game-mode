//! System access: windowless commands, Ollama status, NVIDIA card, ntfy notifications.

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

/// Graphics card status, read with nvidia-smi.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Gpu {
    pub name: String,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub load_pct: u64,
}

pub fn gpu() -> Option<Gpu> {
    let out = command("nvidia-smi")
        .args([
            "--query-gpu=name,memory.used,memory.total,utilization.gpu",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_nvidia_smi(&String::from_utf8_lossy(&out.stdout))
}

fn parse_nvidia_smi(text: &str) -> Option<Gpu> {
    let line = text.lines().next()?;
    let c: Vec<&str> = line.split(',').map(str::trim).collect();
    if c.len() < 4 {
        return None;
    }
    Some(Gpu {
        name: c[0].to_string(),
        vram_used_mb: c[1].parse().ok()?,
        vram_total_mb: c[2].parse().ok()?,
        load_pct: c[3].parse().unwrap_or(0),
    })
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
    fn nvidia_smi() {
        let g = parse_nvidia_smi("NVIDIA GeForce RTX 5080, 1234, 16303, 7\n").unwrap();
        assert_eq!(g.name, "NVIDIA GeForce RTX 5080");
        assert_eq!(g.vram_used_mb, 1234);
        assert_eq!(g.vram_total_mb, 16303);
        assert_eq!(g.load_pct, 7);
        assert!(parse_nvidia_smi("").is_none());
    }

    #[test]
    fn failing_command() {
        let e = run(&["program-that-does-not-exist-ggm".into()]).unwrap_err();
        assert!(e.contains("program-that-does-not-exist-ggm"));
        assert!(run(&[]).is_err());
    }
}
