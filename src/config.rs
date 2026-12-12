use anyhow::Result;
use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub browser: Option<String>,
    pub volume: i32,
    pub download_dir: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            browser: None,
            volume: 100,
            download_dir: directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()).unwrap_or_default().join("Music").join("yt-music"),
        }
    }
}

impl Config {
    pub fn load() -> Result<Self> {
        let base = BaseDirs::new().ok_or_else(|| anyhow::anyhow!("Cannot determine base dirs"))?;
        let config_dir = base.config_dir().join("yt-music");
        let path = config_dir.join("config.yaml");

        if path.exists() {
            let content = fs::read_to_string(&path)?;
            Ok(serde_yaml::from_str(&content)?)
        } else {
            let cfg = Self::default();
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, serde_yaml::to_string(&cfg)?)?;
            Ok(cfg)
        }
    }

    pub fn save(&self) -> Result<()> {
        let base = BaseDirs::new().ok_or_else(|| anyhow::anyhow!("Cannot determine base dirs"))?;
        let config_dir = base.config_dir().join("yt-music");
        let path = config_dir.join("config.yaml");
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, serde_yaml::to_string(self)?)?;
        Ok(())
    }
}
