use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

static REQ_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Default)]
pub struct PlaybackStatus {
    #[allow(dead_code)]
    pub title: String,
    pub pos_secs: f64,
    pub duration_secs: f64,
    pub paused: bool,
    pub volume: i32,
    pub muted: bool,
    #[allow(dead_code)]
    pub playlist_pos: Option<i64>,
}

pub struct Player {
    inner: Arc<PlayerInner>,
}

struct PlayerInner {
    process: Mutex<Option<Child>>,
    socket_path: String,
    log_path: String,
}

impl Clone for Player {
    fn clone(&self) -> Self {
        Self { inner: Arc::clone(&self.inner) }
    }
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player").field("socket_path", &self.inner.socket_path).finish()
    }
}

impl Player {
    pub async fn new() -> Result<Self> {
        let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
        let socket_path = format!("/tmp/yt-music-{user}-{}-mpv.sock", std::process::id());
        let log_path = crate::config::config_dir()
            .join("mpv.log")
            .to_string_lossy()
            .to_string();
        Ok(Self {
            inner: Arc::new(PlayerInner {
                process: Mutex::new(None),
                socket_path,
                log_path,
            }),
        })
    }

    /// Play a single (already downloaded) audio file with mpv.
    pub async fn play_file(&self, path: &Path, volume: i32, repeat: &str) -> Result<()> {
        self.stop().await?;

        if let Some(parent) = Path::new(&self.inner.log_path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let log_file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.inner.log_path)
            .ok();

        let mut cmd = Command::new("mpv");
        cmd.arg("--no-video")
            .arg(format!("--input-ipc-server={}", self.inner.socket_path))
            .arg(format!("--volume={volume}"));
        match repeat {
            "one" => {
                cmd.arg("--loop-file=inf");
            }
            _ => {}
        }
        cmd.arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .kill_on_drop(true);
        if let Some(f) = log_file {
            cmd.stderr(std::process::Stdio::from(f));
        } else {
            cmd.stderr(std::process::Stdio::null());
        }

        let child = cmd
            .spawn()
            .context("failed to start mpv (is mpv installed and on PATH?)")?;
        *self.inner.process.lock().await = Some(child);

        for _ in 0..20 {
            if Path::new(&self.inner.socket_path).exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    }

    pub async fn is_running(&self) -> bool {
        let mut guard = self.inner.process.lock().await;
        match guard.as_mut() {
            Some(child) => match child.try_wait() {
                Ok(None) => true,
                Ok(Some(_)) => {
                    *guard = None;
                    false
                }
                Err(_) => false,
            },
            None => false,
        }
    }

    pub async fn wait_exit(&self) {
        loop {
            if !self.is_running().await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    }

    pub async fn stop(&self) -> Result<()> {
        if let Some(mut child) = self.inner.process.lock().await.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        let _ = tokio::fs::remove_file(&self.inner.socket_path).await;
        Ok(())
    }

    pub async fn toggle_pause(&self) -> Result<()> {
        self.send(json!(["cycle", "pause"])).await
    }

    pub async fn seek(&self, delta_secs: i32) -> Result<()> {
        self.send(json!(["seek", delta_secs, "relative"])).await
    }

    pub async fn set_volume(&self, volume: i32) -> Result<()> {
        self.send(json!(["set_property", "volume", volume])).await
    }

    pub async fn toggle_mute(&self) -> Result<()> {
        self.send(json!(["cycle", "mute"])).await
    }

    pub async fn set_repeat(&self, mode: &str) -> Result<()> {
        let file = if matches!(mode, "one" | "all") { "inf" } else { "no" };
        self.send(json!(["set_property", "loop-file", file])).await?;
        Ok(())
    }

    /// Last non-empty line of the mpv log (for error reporting).
    pub fn last_log_line(&self) -> String {
        match std::fs::read_to_string(&self.inner.log_path) {
            Ok(content) => content
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().chars().take(220).collect())
                .unwrap_or_default(),
            Err(_) => String::new(),
        }
    }

    /// Query all playback properties over a single IPC connection.
    pub async fn status(&self) -> Option<PlaybackStatus> {
        if !Path::new(&self.inner.socket_path).exists() {
            return None;
        }
        let props = ["media-title", "time-pos", "duration", "pause", "volume", "mute", "playlist-pos"];
        let base = REQ_ID.fetch_add(props.len() as u64, Ordering::Relaxed);
        let mut stream = UnixStream::connect(&self.inner.socket_path).await.ok()?;
        let mut payload = String::new();
        for (i, name) in props.iter().enumerate() {
            payload.push_str(&format!(
                "{}\n",
                json!({ "command": ["get_property", name], "request_id": base + i as u64 })
            ));
        }
        stream.write_all(payload.as_bytes()).await.ok()?;
        let want: std::collections::HashSet<u64> = (0..props.len()).map(|i| base + i as u64).collect();
        let mut got: HashMap<u64, Value> = HashMap::new();
        let mut reader = BufReader::new(stream);
        let mut buf = String::new();
        let _ = tokio::time::timeout(Duration::from_millis(500), async {
            loop {
                buf.clear();
                match reader.read_line(&mut buf).await {
                    Ok(0) => break,
                    Ok(_) => {
                        if let Ok(v) = serde_json::from_str::<Value>(buf.trim()) {
                            if let Some(id) = v.get("request_id").and_then(|r| r.as_u64()) {
                                if want.contains(&id) {
                                    if let Some(data) = v.get("data").cloned() {
                                        got.insert(id, data);
                                    }
                                    if got.len() >= want.len() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        })
        .await;
        let get = |idx: usize| got.get(&(base + idx as u64));
        Some(PlaybackStatus {
            title: get(0).and_then(|v| v.as_str()).unwrap_or_default().to_string(),
            pos_secs: get(1).and_then(|v| v.as_f64()).unwrap_or(0.0),
            duration_secs: get(2).and_then(|v| v.as_f64()).unwrap_or(0.0),
            paused: get(3).and_then(|v| v.as_bool()).unwrap_or(false),
            volume: get(4).and_then(|v| v.as_f64()).unwrap_or(0.0) as i32,
            muted: get(5).and_then(|v| v.as_bool()).unwrap_or(false),
            playlist_pos: get(6).and_then(|v| v.as_i64()),
        })
    }

    async fn send(&self, command: Value) -> Result<()> {
        if let Ok(mut stream) = UnixStream::connect(&self.inner.socket_path).await {
            let line = format!("{}\n", json!({ "command": command }));
            let _ = stream.write_all(line.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
        Ok(())
    }
}
