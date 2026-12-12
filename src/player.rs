use anyhow::Result;
use std::process::{Command, Stdio};
use std::sync::Arc;
use tokio::sync::Mutex;
use std::fmt;

pub struct Player {
    inner: Arc<PlayerInner>,
}

struct PlayerInner {
    process: Mutex<Option<std::process::Child>>,
    socket_path: String,
}

impl Clone for Player {
    fn clone(&self) -> Self {
        Self { inner: Arc::clone(&self.inner) }
    }
}

impl fmt::Debug for Player {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Player").field("socket_path", &self.inner.socket_path).finish()
    }
}

impl Player {
    pub async fn new() -> Result<Self> {
        let socket_path = format!("/tmp/yt-music-{}-mpv.sock", std::env::var("USER").unwrap_or_else(|_| "user".into()));
        Ok(Self {
            inner: Arc::new(PlayerInner {
                process: Mutex::new(None),
                socket_path,
            }),
        })
    }

    pub async fn play(&self, url: &str) -> Result<()> {
        self.stop().await.ok();

        let mut child = Command::new("mpv")
            .arg("--no-video")
            .arg(format!("--input-ipc-server={}", self.inner.socket_path))
            .arg("--ytdl-format=bestaudio*/best")
            .arg(url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;

        *self.inner.process.lock().await = Some(child);
        Ok(())
    }

    pub async fn pause(&self) -> Result<()> {
        self.send_ipc(r#"{"command":["cycle","pause"]}"#).await
    }

    pub async fn next(&self) -> Result<()> {
        self.send_ipc(r#"{"command":["playlist-next"]}"#).await
    }

    pub async fn prev(&self) -> Result<()> {
        self.send_ipc(r#"{"command":["playlist-prev"]}"#).await
    }

    pub async fn volume_up(&self) -> Result<()> {
        self.send_ipc(r#"{"command":["add","volume",5]}"#).await
    }

    pub async fn volume_down(&self) -> Result<()> {
        self.send_ipc(r#"{"command":["add","volume",-5]}"#).await
    }

    pub async fn mute(&self) -> Result<()> {
        self.send_ipc(r#"{"command":["cycle","mute"]}"#).await
    }

    pub async fn stop(&self) -> Result<()> {
        if let Some(mut child) = self.inner.process.lock().await.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        Ok(())
    }

    async fn send_ipc(&self, cmd: &str) -> Result<()> {
        let socket = self.inner.socket_path.clone();
        let cmd = cmd.to_string();
        tokio::spawn(async move {
            let _ = std::process::Command::new("sh")
                .arg("-c")
                .arg(format!("echo '{}' | socat - {}", cmd, socket))
                .spawn();
        });
        Ok(())
    }
}
