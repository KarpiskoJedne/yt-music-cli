use crate::types::Library;
use anyhow::Result;
use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

fn default_volume() -> i32 {
    100
}
fn default_repeat() -> String {
    "off".to_string()
}
fn default_download_dir() -> PathBuf {
    BaseDirs::new()
        .map(|b| b.home_dir().to_path_buf())
        .unwrap_or_default()
        .join("Music")
        .join("yt-music")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub browser: Option<String>,
    /// True once the user has explicitly allowed browser cookies or chosen
    /// "public only" — the GUI shows the consent prompt only until a decision.
    #[serde(default)]
    pub cookies_decided: bool,
    #[serde(default = "default_volume")]
    pub volume: i32,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default = "default_repeat")]
    pub repeat: String,
    #[serde(default = "default_download_dir")]
    pub download_dir: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            browser: None,
            cookies_decided: false,
            volume: default_volume(),
            shuffle: false,
            repeat: default_repeat(),
            download_dir: default_download_dir(),
        }
    }
}

pub fn config_dir() -> PathBuf {
    BaseDirs::new()
        .map(|b| b.config_dir().to_path_buf())
        .unwrap_or_else(|| {
            BaseDirs::new()
                .map(|b| b.home_dir().join(".config"))
                .unwrap_or_else(|| PathBuf::from(".config"))
        })
        .join("yt-music")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.yaml")
}

pub fn library_path() -> PathBuf {
    config_dir().join("library.json")
}

pub fn lyrics_cache_dir() -> PathBuf {
    config_dir().join("lyrics")
}

pub fn cache_dir() -> PathBuf {
    config_dir().join("cache")
}

impl Config {
    pub fn load() -> Self {
        let path = config_path();
        let mut cfg: Config = match fs::read_to_string(&path) {
            Ok(content) => serde_yaml::from_str(&content).unwrap_or_default(),
            Err(_) => Config::default(),
        };
        if let Ok(spec) = std::env::var("YT_MUSIC_BROWSER") {
            if !spec.is_empty() {
                let spec = spec.trim().to_string();
                cfg.cookies_decided = true;
                cfg.browser = if spec.eq_ignore_ascii_case("NONE") {
                    None
                } else {
                    Some(spec)
                };
            }
        }
        if !(0..=130).contains(&cfg.volume) {
            cfg.volume = cfg.volume.clamp(0, 130);
        }
        if !matches!(cfg.repeat.as_str(), "off" | "all" | "one") {
            cfg.repeat = "off".to_string();
        }
        cfg
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, serde_yaml::to_string(self)?)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct BrowserOption {
    pub label: String,
    pub spec: Option<String>,
}

fn has_cmd(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|p| p.join(name).is_file()))
        .unwrap_or(false)
}

fn find_chromium_profile(base: PathBuf) -> Option<PathBuf> {
    if !base.is_dir() {
        return None;
    }
    let default = base.join("Default");
    if default.is_dir() {
        return Some(default);
    }
    if let Ok(entries) = fs::read_dir(&base) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("Profile "))
                    .unwrap_or(false)
            {
                return Some(p);
            }
        }
    }
    Some(base)
}

pub fn detect_browsers() -> Vec<BrowserOption> {
    let mut out: Vec<BrowserOption> = Vec::new();
    let home = BaseDirs::new()
        .map(|b| b.home_dir().to_path_buf())
        .unwrap_or_default();

    if let Some(prof) = find_chromium_profile(home.join(".config/net.imput.helium")) {
        out.push(BrowserOption {
            label: format!(
                "Helium ({})",
                prof.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("profile")
            ),
            spec: Some(format!("chromium:{}", prof.display())),
        });
    }
    if has_cmd("google-chrome")
        || has_cmd("google-chrome-stable")
        || home.join(".config/google-chrome").is_dir()
    {
        out.push(BrowserOption {
            label: "Google Chrome".into(),
            spec: Some("chrome".into()),
        });
    }
    if has_cmd("chromium") || has_cmd("chromium-browser") || home.join(".config/chromium").is_dir()
    {
        out.push(BrowserOption {
            label: "Chromium".into(),
            spec: Some("chromium".into()),
        });
    }
    if has_cmd("brave-browser")
        || has_cmd("brave")
        || home.join(".config/BraveSoftware/Brave-Browser").is_dir()
    {
        out.push(BrowserOption {
            label: "Brave".into(),
            spec: Some("brave".into()),
        });
    }
    if has_cmd("microsoft-edge")
        || has_cmd("microsoft-edge-stable")
        || home.join(".config/microsoft-edge").is_dir()
    {
        out.push(BrowserOption {
            label: "Microsoft Edge".into(),
            spec: Some("edge".into()),
        });
    }
    if has_cmd("vivaldi") || has_cmd("vivaldi-stable") || home.join(".config/vivaldi").is_dir() {
        out.push(BrowserOption {
            label: "Vivaldi".into(),
            spec: Some("vivaldi".into()),
        });
    }
    if has_cmd("opera") || home.join(".config/opera").is_dir() {
        out.push(BrowserOption {
            label: "Opera".into(),
            spec: Some("opera".into()),
        });
    }
    if has_cmd("firefox") || home.join(".mozilla/firefox").is_dir() {
        out.push(BrowserOption {
            label: "Firefox".into(),
            spec: Some("firefox".into()),
        });
    }
    out.push(BrowserOption {
        label: "No browser cookies (public only)".into(),
        spec: None,
    });
    out
}

pub fn load_library() -> Library {
    let path = library_path();
    match fs::read_to_string(&path) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => Library::default(),
    }
}

pub fn save_library(library: &Library) -> Result<()> {
    let path = library_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, serde_json::to_string_pretty(library)?)?;
    Ok(())
}
