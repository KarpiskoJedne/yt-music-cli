use crate::types::Track;
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;

const AUTH_SCRIPT: &str = r##"
import sys, time, hashlib, json
cookies_path, auth_path = sys.argv[1], sys.argv[2]
parts, sapisid = [], ""
for line in open(cookies_path, encoding="utf-8", errors="ignore"):
    if line.startswith("#") or not line.strip():
        continue
    f = line.rstrip("\n").split("\t")
    if len(f) < 7:
        continue
    domain, name, value = f[0], f[5], f[6]
    if "youtube.com" not in domain and "google.com" not in domain:
        continue
    parts.append(f"{name}={value}")
    if name in ("SAPISID", "__Secure-3PAPISID") and value:
        sapisid = value
cookie = "; ".join(parts)
if not sapisid:
    sys.exit("SAPISID cookie not found (are you signed in to YouTube in that browser?)")
ts = str(int(time.time()))
origin = "https://music.youtube.com"
h = hashlib.sha1(f"{ts} {sapisid} {origin}".encode()).hexdigest()
headers = {
    "Cookie": cookie,
    "Authorization": f"SAPISIDHASH {ts}_{h}",
    "X-Goog-AuthUser": "0",
    "Content-Type": "application/json",
    "User-Agent": "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120 Safari/537.36",
    "Origin": origin,
}
open(auth_path, "w").write(json.dumps(headers))
"##;

pub fn python_exe() -> PathBuf {
    if let Ok(p) = std::env::var("YT_MUSIC_PYTHON") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    let venv_py = crate::config::config_dir().join("venv").join("bin").join("python3");
    if venv_py.exists() {
        venv_py
    } else {
        PathBuf::from("python3")
    }
}

pub async fn check_available() -> Result<()> {
    let py = python_exe();
    let out = tokio::process::Command::new(&py)
        .args(["-c", "import ytmusicapi"])
        .stdin(Stdio::null())
        .output()
        .await
        .with_context(|| format!("failed to run {}", py.display()))?;
    if !out.status.success() {
        bail!(
            "Python library ytmusicapi is not installed. Install it with: {} -m pip install ytmusicapi (install.sh sets this up in ~/.config/yt-music/venv)",
            py.display()
        );
    }
    Ok(())
}

async fn export_auth(browser: &str, workdir: &Path) -> Result<PathBuf> {
    tokio::fs::create_dir_all(workdir).await?;
    let cookies = workdir.join("cookies.txt");
    let auth = workdir.join("auth.json");
    let cookies_str = cookies.to_string_lossy().to_string();
    // yt-dlp exits nonzero on the unsupported URL but still writes the cookies file.
    let _status = tokio::process::Command::new("yt-dlp")
        .args(["--cookies-from-browser", browser, "--cookies", &cookies_str])
        .arg("--skip-download")
        .arg("https://music.youtube.com")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .context("failed to run yt-dlp")?;
    let out = tokio::process::Command::new("python3")
        .arg("-c")
        .arg(AUTH_SCRIPT)
        .arg(&cookies)
        .arg(&auth)
        .stdin(Stdio::null())
        .output()
        .await
        .context("failed to run python3")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        bail!(
            "Could not build YouTube auth from browser cookies: {err}. Make sure you are signed in to YouTube in that browser and close the browser, then try again."
        );
    }
    Ok(auth)
}

async fn run_script(browser: &str, script: &str, args: &[String]) -> Result<String> {
    check_available().await?;
    let workdir = crate::config::config_dir().join("yt-auth");
    let oauth = workdir.join("oauth.json");
    let auth = if oauth.exists() {
        oauth
    } else {
        export_auth(browser, &workdir).await?
    };
    let py = python_exe();
    let out = tokio::process::Command::new(&py)
        .arg("-c")
        .arg(script)
        .arg(&auth)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .await
        .with_context(|| format!("failed to run {}", py.display()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("YouTube API error");
        if tail.to_lowercase().contains("signed in") {
            bail!("{tail} — YouTube rejected cookie auth for write operations. Use the \u{201C}Sign in to YouTube\u{201D} button (sidebar) to sign in with OAuth, then try again.");
        }
        bail!("{tail}");
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub async fn create_playlist(browser: &str, title: &str) -> Result<String> {
    let out = run_script(
        browser,
        "import sys, ytmusicapi\nyt = ytmusicapi.YTMusic(auth=sys.argv[1])\nr = yt.create_playlist(sys.argv[2], 'Created with yt-music', privacy_status='PRIVATE')
print(r if isinstance(r, str) else r.get('playlistId', ''))",
        &[title.to_string()],
    )
    .await?;
    Ok(out.lines().last().unwrap_or_default().trim().to_string())
}

pub async fn list_playlists(browser: &str) -> Result<Vec<(String, String)>> {
    let out = run_script(
        browser,
        "import sys, ytmusicapi\nyt = ytmusicapi.YTMusic(auth=sys.argv[1])\nfor p in yt.get_library_playlists(limit=100):\n    print(f\"{p['playlistId']}\\t{p['title']}\")",
        &[],
    )
    .await?;
    let mut v = Vec::new();
    for line in out.lines() {
        if let Some((id, title)) = line.split_once('\t') {
            v.push((id.trim().to_string(), title.trim().to_string()));
        }
    }
    Ok(v)
}

pub async fn add_items(browser: &str, playlist_id: &str, video_ids: &[String]) -> Result<()> {
    let mut args = vec![playlist_id.to_string()];
    args.extend(video_ids.iter().cloned());
    run_script(
        browser,
        "import sys, ytmusicapi\nyt = ytmusicapi.YTMusic(auth=sys.argv[1])\nyt.add_playlist_items(sys.argv[2], sys.argv[3:])\nprint('OK')",
        &args,
    )
    .await?;
    Ok(())
}

pub async fn sync_local_to_youtube(browser: &str, title: &str, tracks: &[Track]) -> Result<String> {
    let ids: Vec<String> = tracks
        .iter()
        .map(|t| t.id.clone())
        .filter(|i| !i.is_empty())
        .collect();
    let script = r#"import sys, ytmusicapi
yt = ytmusicapi.YTMusic(auth=sys.argv[1])
title = sys.argv[2]
ids = sys.argv[3:]
target = None
for p in yt.get_library_playlists(limit=100):
    if p["title"].strip().lower() == title.strip().lower():
        target = p["playlistId"]
        break
created = 0
if not target:
    r = yt.create_playlist(title, "Created with yt-music", privacy_status="PRIVATE")
    target = r if isinstance(r, str) else r.get('playlistId', '')
    created = 1
existing = set()
try:
    pl = yt.get_playlist(target)
    existing = {t.get("videoId") for t in pl.get("tracks", [])}
except Exception:
    pass
missing = [v for v in ids if v not in existing]
if missing:
    yt.add_playlist_items(target, missing)
print(f"SYNCED created={created} added={len(missing)} total={len(ids)}")"#;
    let mut args = vec![title.to_string()];
    args.extend(ids);
    let out = run_script(browser, script, &args).await?;
    let created = out.contains("created=1");
    let added: usize = out
        .split("added=")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Ok(format!(
        "YouTube: '{}' synced — {} track(s) added{}",
        title,
        added,
        if created { " (new private playlist created)" } else { "" }
    ))
}

pub async fn sign_in_oauth_stream(tx: tokio::sync::mpsc::Sender<String>) -> Result<()> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    check_available().await?;
    let workdir = crate::config::config_dir().join("yt-auth");
    tokio::fs::create_dir_all(&workdir).await?;
    let oauth = workdir.join("oauth.json");
    let script = "import sys, ytmusicapi\nyt = ytmusicapi.setup_oauth(filepath=sys.argv[1], open_browser=True)\nprint('OAUTH_DONE', flush=True)";
    let mut child = tokio::process::Command::new(python_exe())
        .arg("-c")
        .arg(script)
        .arg(&oauth)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("failed to start python for OAuth sign-in")?;
    let stdout = child.stdout.take();
    if let Some(stdout) = stdout {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let line = line.trim().to_string();
            if !line.is_empty() {
                let short: String = line.chars().take(220).collect();
                if tx.send(short).await.is_err() {
                    break;
                }
            }
        }
    }
    let status = child.wait().await.context("python sign-in process failed")?;
    if oauth.exists() {
        Ok(())
    } else if status.success() {
        Ok(())
    } else {
        bail!("OAuth sign-in did not complete (the browser approval may have timed out or been cancelled)")
    }
}
