use crate::types::Track;
use anyhow::{Context, Result};
use serde_json::{json, Value};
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
    pub playlist_pos: Option<i64>,
}

pub struct Player {
    inner: Arc<PlayerInner>,
}

struct PlayerInner {
    process: Mutex<Option<Child>>,
    socket_path: String,
}

impl Clone for Player {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player")
            .field("socket_path", &self.inner.socket_path)
            .finish()
    }
}

impl Player {
    pub async fn new() -> Result<Self> {
        let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
        let socket_path = format!("/tmp/yt-music-{user}-{}-mpv.sock", std::process::id());
        Ok(Self {
            inner: Arc::new(PlayerInner {
                process: Mutex::new(None),
                socket_path,
            }),
        })
    }

    pub async fn play_tracks(
        &self,
        tracks: &[Track],
        start: usize,
        browser: Option<&str>,
        volume: i32,
        repeat: &str,
    ) -> Result<()> {
        if tracks.is_empty() {
            return Ok(());
        }
        self.stop().await?;

        let mut cmd = Command::new("mpv");
        cmd.arg("--no-video")
            .arg("--ytdl-format=bestaudio*/best")
            .arg(format!("--input-ipc-server={}", self.inner.socket_path))
            .arg(format!("--volume={volume}"))
            .arg(format!("--playlist-start={start}"));
        match repeat {
            "one" => {
                cmd.arg("--loop-file=inf");
            }
            "all" => {
                cmd.arg("--loop-playlist=inf");
            }
            _ => {}
        }
        if let Some(spec) = browser {
            if !spec.is_empty() {
                cmd.arg(format!("--ytdl-raw-options=cookies-from-browser={spec}"));
            }
        }
        for t in tracks {
            cmd.arg(&t.url);
        }
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);

        let child = cmd
            .spawn()
            .context("failed to start mpv (is mpv installed and on PATH?)")?;
        *self.inner.process.lock().await = Some(child);

        // Wait briefly for the IPC socket to appear.
        for _ in 0..20 {
            if Path::new(&self.inner.socket_path).exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(())
    }

    pub async fn play_url(&self, url: &str, browser: Option<&str>, volume: i32) -> Result<()> {
        let track = Track::new(
            String::new(),
            url.to_string(),
            String::new(),
            None,
            url.to_string(),
        );
        self.play_tracks(&[track], 0, browser, volume, "off").await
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

    pub async fn next(&self) -> Result<()> {
        self.send(json!(["playlist-next"])).await
    }

    pub async fn prev(&self) -> Result<()> {
        self.send(json!(["playlist-prev"])).await
    }

    pub async fn jump(&self, index: usize) -> Result<()> {
        self.send(json!(["set_property", "playlist-pos", index]))
            .await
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
        let (file, list) = match mode {
            "one" => ("inf", "no"),
            "all" => ("no", "inf"),
            _ => ("no", "no"),
        };
        self.send(json!(["set_property", "loop-file", file]))
            .await?;
        self.send(json!(["set_property", "loop-playlist", list]))
            .await?;
        Ok(())
    }

    pub async fn status(&self) -> Option<PlaybackStatus> {
        if !Path::new(&self.inner.socket_path).exists() {
            return None;
        }
        let title = self
            .get_property("media-title")
            .await
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .unwrap_or_default();
        let pos = self
            .get_property("time-pos")
            .await
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let dur = self
            .get_property("duration")
            .await
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let paused = self
            .get_property("pause")
            .await
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let volume = self
            .get_property("volume")
            .await
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as i32;
        let muted = self
            .get_property("mute")
            .await
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let playlist_pos = self
            .get_property("playlist-pos")
            .await
            .and_then(|v| v.as_i64());
        Some(PlaybackStatus {
            title,
            pos_secs: pos,
            duration_secs: dur,
            paused,
            volume,
            muted,
            playlist_pos,
        })
    }

    async fn send(&self, command: Value) -> Result<()> {
        let stream = UnixStream::connect(&self.inner.socket_path).await;
        if let Ok(mut stream) = stream {
            let line = format!("{}\n", json!({ "command": command }));
            let _ = stream.write_all(line.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
        Ok(())
    }

    async fn get_property(&self, name: &str) -> Option<Value> {
        let req_id = REQ_ID.fetch_add(1, Ordering::Relaxed);
        let mut stream = UnixStream::connect(&self.inner.socket_path).await.ok()?;
        let line = format!(
            "{}\n",
            json!({ "command": ["get_property", name], "request_id": req_id })
        );
        stream.write_all(line.as_bytes()).await.ok()?;
        let mut reader = BufReader::new(stream);
        let mut buf = String::new();
        let read = tokio::time::timeout(Duration::from_millis(300), async {
            loop {
                buf.clear();
                match reader.read_line(&mut buf).await {
                    Ok(0) => return None,
                    Ok(_) => {
                        if let Ok(v) = serde_json::from_str::<Value>(buf.trim()) {
                            if v.get("request_id").and_then(|r| r.as_u64()) == Some(req_id) {
                                return v.get("data").cloned();
                            }
                        }
                    }
                    Err(_) => return None,
                }
            }
        })
        .await;
        read.ok().flatten()
    }
}
