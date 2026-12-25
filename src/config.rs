use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeColors {
    pub accent: String,
    pub accent_soft: String,
    pub surface: String,
    pub surface_elevated: String,
    pub ai_bubble: String,
    pub user_bubble: String,
    pub text: String,
    pub muted: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub cursor_path: String,
    pub cursor_size: u32,
    pub stay_visible: bool,
    pub restore_cursor: bool,
    pub dialog_width: u32,
    pub dialog_height: u32,
    pub typewriter_ms: u32,
    #[serde(default = "default_handoff_threshold")]
    pub handoff_threshold_tokens: u64,
    pub preset: String,
    pub theme: ThemeColors,
}

fn default_handoff_threshold() -> u64 {
    200_000
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cursor_path: String::new(),
            cursor_size: 44,
            stay_visible: true,
            restore_cursor: true,
            dialog_width: 400,
            dialog_height: 300,
            typewriter_ms: 28,
            handoff_threshold_tokens: default_handoff_threshold(),
            preset: "Obsidian Cyan".to_owned(),
            theme: preset_theme("Obsidian Cyan"),
        }
    }
}

pub fn preset_theme(name: &str) -> ThemeColors {
    match name {
        "Rose Glass" => ThemeColors {
            accent: "#FB7185".into(),
            accent_soft: "rgba(251, 113, 133, 0.16)".into(),
            surface: "rgba(20, 13, 18, 0.86)".into(),
            surface_elevated: "rgba(38, 22, 33, 0.90)".into(),
            ai_bubble: "rgba(255, 255, 255, 0.06)".into(),
            user_bubble: "rgba(251, 113, 133, 0.22)".into(),
            text: "#FDF2F8".into(),
            muted: "#F9A8D4".into(),
        },
        "Emerald Slate" => ThemeColors {
            accent: "#34D399".into(),
            accent_soft: "rgba(52, 211, 153, 0.16)".into(),
            surface: "rgba(9, 19, 16, 0.86)".into(),
            surface_elevated: "rgba(17, 36, 30, 0.90)".into(),
            ai_bubble: "rgba(255, 255, 255, 0.06)".into(),
            user_bubble: "rgba(52, 211, 153, 0.20)".into(),
            text: "#ECFDF5".into(),
            muted: "#6EE7B7".into(),
        },
        "Amber Noir" => ThemeColors {
            accent: "#FBBF24".into(),
            accent_soft: "rgba(251, 191, 36, 0.16)".into(),
            surface: "rgba(20, 16, 10, 0.88)".into(),
            surface_elevated: "rgba(36, 28, 16, 0.92)".into(),
            ai_bubble: "rgba(255, 255, 255, 0.06)".into(),
            user_bubble: "rgba(251, 191, 36, 0.20)".into(),
            text: "#FFFBEB".into(),
            muted: "#FCD34D".into(),
        },
        "Frosted Light" => ThemeColors {
            accent: "#2563EB".into(),
            accent_soft: "rgba(37, 99, 235, 0.12)".into(),
            surface: "rgba(248, 250, 252, 0.88)".into(),
            surface_elevated: "rgba(255, 255, 255, 0.95)".into(),
            ai_bubble: "rgba(15, 23, 42, 0.06)".into(),
            user_bubble: "rgba(37, 99, 235, 0.14)".into(),
            text: "#0F172A".into(),
            muted: "#475569".into(),
        },
        _ => ThemeColors {
            accent: "#22D3EE".into(),
            accent_soft: "rgba(34, 211, 238, 0.16)".into(),
            surface: "rgba(11, 15, 25, 0.86)".into(),
            surface_elevated: "rgba(20, 27, 45, 0.92)".into(),
            ai_bubble: "rgba(255, 255, 255, 0.06)".into(),
            user_bubble: "rgba(34, 211, 238, 0.18)".into(),
            text: "#F1F5F9".into(),
            muted: "#94A3B8".into(),
        },
    }
}

pub fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    let cwd_cfg = PathBuf::from("config.json");
    if cwd_cfg.exists() {
        cwd_cfg
    } else {
        app_dir().join("config.json")
    }
}

pub fn load(path: &Path) -> Config {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, cfg: &Config) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(path, json)
}
