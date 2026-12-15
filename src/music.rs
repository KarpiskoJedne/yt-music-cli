use crate::types::{Lyrics, Track};
use anyhow::{anyhow, Context, Result};
use std::path::Path;
use std::process::Stdio;

const PRINT_FMT: &str = "%(id)s\t%(title)s\t%(uploader)s\t%(duration)s\t%(webpage_url)s";

async fn run_ytdlp(args: &[String]) -> Result<Vec<Track>> {
    let output = tokio::process::Command::new("yt-dlp")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .await
        .context("failed to run yt-dlp (is it installed and on PATH?)")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("yt-dlp failed");
        return Err(anyhow!("{tail}"));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_tracks(&stdout))
}

fn base_args(browser: Option<&str>) -> Vec<String> {
    let mut args = vec![
        "--flat-playlist".to_string(),
        "--no-warnings".to_string(),
        "--print".to_string(),
        PRINT_FMT.to_string(),
    ];
    if let Some(spec) = browser {
        if !spec.is_empty() {
            args.push("--cookies-from-browser".to_string());
            args.push(spec.to_string());
        }
    }
    args
}

pub async fn search(query: &str, browser: Option<&str>, limit: usize) -> Result<Vec<Track>> {
    if crate::youtube::oauth_signed_in() {
        if let Ok(tracks) =
            crate::youtube::search_songs(browser.unwrap_or(""), query, limit).await
        {
            if !tracks.is_empty() {
                return Ok(tracks);
            }
        }
    }
    let mut args = base_args(browser);
    args.push(format!("ytsearch{limit}:{query}"));
    run_ytdlp(&args).await
}

pub async fn load_playlist(url: &str, browser: Option<&str>) -> Result<Vec<Track>> {
    let mut args = base_args(browser);
    args.push(url.to_string());
    run_ytdlp(&args).await
}

pub async fn load_liked(browser: Option<&str>) -> Result<Vec<Track>> {
    if crate::youtube::oauth_signed_in() {
        if let Ok(tracks) = crate::youtube::liked_songs(browser.unwrap_or("")).await {
            return Ok(tracks);
        }
    }
    load_playlist("https://www.youtube.com/playlist?list=LL", browser).await
}

pub const PLAYLISTS_URL: &str = "https://www.youtube.com/feed/playlists";

pub fn is_playlist_url(url: &str) -> bool {
    url.contains("list=") && !url.contains("watch?v=")
}

pub fn parse_tracks(text: &str) -> Vec<Track> {
    let mut out = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 2 {
            continue;
        }
        let id = parts[0].trim().to_string();
        let title = parts[1].trim().to_string();
        if title.is_empty() || title == "NA" {
            continue;
        }
        let uploader = parts
            .get(2)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != "NA")
            .unwrap_or_default();
        let duration = parts
            .get(3)
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|d| *d > 0.0)
            .map(|d| d as u64);
        let mut url = parts
            .get(4)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if url.is_empty() || url == "NA" {
            if id.is_empty() {
                continue;
            }
            url = format!("https://www.youtube.com/watch?v={id}");
        }
        out.push(Track::new(id, title, uploader, duration, url));
    }
    out
}

/// Splits "Artist - Title" into (artist, title). Strips common suffix junk.
pub fn split_artist_title(title: &str) -> (Option<String>, String) {
    let clean = title
        .replace("(Official Video)", "")
        .replace("(Official Music Video)", "")
        .replace("(Official Audio)", "")
        .replace("[Official Video]", "")
        .trim()
        .to_string();
    for sep in [" - ", " – ", " — "] {
        if let Some((a, t)) = clean.split_once(sep) {
            let a = a.trim();
            let t = t.trim();
            if !a.is_empty() && !t.is_empty() && a.len() <= 60 {
                return (Some(a.to_string()), t.to_string());
            }
        }
    }
    (None, clean)
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn sanitize_id(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "track".to_string()
    } else {
        s
    }
}

async fn curl_get(url: &str) -> Result<String> {
    let output = tokio::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "12", "-A", "yt-music/0.3.0", url])
        .stdin(Stdio::null())
        .output()
        .await
        .context("failed to run curl")?;
    if !output.status.success() {
        return Err(anyhow!("request failed"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn lyrics_from_json(v: &serde_json::Value) -> Lyrics {
    let get = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty())
    };
    Lyrics {
        synced: get("syncedLyrics"),
        plain: get("plainLyrics"),
    }
}

pub async fn fetch_lyrics(track: &Track, cache_dir: &Path) -> Result<Lyrics> {
    let cache_file = cache_dir.join(format!("{}.json", sanitize_id(&track.id)));
    if let Ok(content) = tokio::fs::read_to_string(&cache_file).await {
        if let Ok(l) = serde_json::from_str::<Lyrics>(&content) {
            if l.synced.is_some() || l.plain.is_some() {
                return Ok(l);
            }
        }
    }

    let (artist, title) = split_artist_title(&track.title);
    let mut url = format!(
        "https://lrclib.net/api/get?track_name={}",
        url_encode(&title)
    );
    if let Some(a) = &artist {
        url.push_str(&format!("&artist_name={}", url_encode(a)));
    }
    if let Some(d) = track.duration {
        url.push_str(&format!("&duration={d}"));
    }

    let mut lyrics = match curl_get(&url).await {
        Ok(body) => serde_json::from_str::<serde_json::Value>(&body)
            .map(|v| lyrics_from_json(&v))
            .unwrap_or_default(),
        Err(_) => Lyrics::default(),
    };

    if lyrics.synced.is_none() && lyrics.plain.is_none() {
        let mut s_url = format!(
            "https://lrclib.net/api/search?track_name={}",
            url_encode(&title)
        );
        if let Some(a) = &artist {
            s_url.push_str(&format!("&artist_name={}", url_encode(a)));
        }
        if let Ok(body) = curl_get(&s_url).await {
            if let Ok(serde_json::Value::Array(items)) =
                serde_json::from_str::<serde_json::Value>(&body)
            {
                if let Some(first) = items.first() {
                    lyrics = lyrics_from_json(first);
                }
            }
        }
    }

    if lyrics.synced.is_some() || lyrics.plain.is_some() {
        let _ = tokio::fs::create_dir_all(cache_dir).await;
        if let Ok(s) = serde_json::to_string(&lyrics) {
            let _ = tokio::fs::write(&cache_file, s).await;
        }
        Ok(lyrics)
    } else {
        Err(anyhow!("No lyrics found for this track"))
    }
}

/// Parses LRC timestamped lines into (seconds, text).
pub fn parse_lrc(text: &str) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        let mut time: Option<f64> = None;
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            if let Some(t) = parse_lrc_tag(tag) {
                time = Some(t);
            } else {
                break;
            }
            rest = stripped[end + 1..].trim_start();
        }
        if let Some(t) = time {
            if !rest.is_empty() {
                out.push((t, rest.to_string()));
            }
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn parse_lrc_tag(tag: &str) -> Option<f64> {
    let (min, sec) = tag.split_once(':')?;
    let m: f64 = min.parse().ok()?;
    let s: f64 = sec.parse().ok()?;
    Some(m * 60.0 + s)
}

pub fn current_lrc_line(lines: &[(f64, String)], pos_secs: f64) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let mut cur = None;
    for (i, (t, _)) in lines.iter().enumerate() {
        if *t <= pos_secs {
            cur = Some(i);
        } else {
            break;
        }
    }
    cur
}


#[derive(Debug, Clone)]
pub enum DownloadEvent {
    Progress { stem: String, pct: u8 },
    Done {
        stem: String,
        result: std::result::Result<std::path::PathBuf, String>,
    },
}

pub fn cache_stem(track: &Track) -> String {
    if !track.id.is_empty() {
        return sanitize_id(&track.id);
    }
    let mut h: u64 = 0xcbf29ce484222325;
    for b in track.url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("u{h:016x}")
}

pub fn cached_file(cache_dir: &Path, track: &Track) -> Option<std::path::PathBuf> {
    let stem = format!("{}.", cache_stem(track));
    let mut found: Vec<std::path::PathBuf> = std::fs::read_dir(cache_dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with(&stem) && !n.ends_with(".part"))
                .unwrap_or(false)
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

fn evict_cache(cache_dir: &Path, cap_bytes: u64) {
    let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = Vec::new();
    let mut total: u64 = 0;
    if let Ok(rd) = std::fs::read_dir(cache_dir) {
        for e in rd.flatten() {
            if let Ok(m) = e.metadata() {
                if m.is_file() {
                    total += m.len();
                    files.push((
                        m.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH),
                        m.len(),
                        e.path(),
                    ));
                }
            }
        }
    }
    files.sort();
    for (_, size, path) in files {
        if total <= cap_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

pub async fn download_track(
    track: &Track,
    cache_dir: &Path,
    browser: Option<&str>,
    tx: tokio::sync::mpsc::Sender<DownloadEvent>,
) {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let stem = cache_stem(track);
    if let Some(f) = cached_file(cache_dir, track) {
        let _ = tx
            .send(DownloadEvent::Done {
                stem,
                result: Ok(f),
            })
            .await;
        return;
    }
    let _ = tokio::fs::create_dir_all(cache_dir).await;
    evict_cache(cache_dir, 800 * 1024 * 1024);

    let out_tmpl = cache_dir
        .join(format!("{}.%(ext)s", cache_stem(track)))
        .to_string_lossy()
        .to_string();
    let mut cmd = tokio::process::Command::new("yt-dlp");
    cmd.arg("--no-warnings")
        .arg("--no-playlist")
        .arg("-f")
        .arg("bestaudio/best")
        .arg("-o")
        .arg(&out_tmpl);
    if let Some(spec) = browser {
        if !spec.is_empty() {
            cmd.arg("--cookies-from-browser").arg(spec);
        }
    }
    cmd.arg(&track.url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = tx
                .send(DownloadEvent::Done {
                    stem: stem.clone(),
                    result: Err(format!("Failed to run yt-dlp: {e}")),
                })
                .await;
            return;
        }
    };
    let stderr = child.stderr.take();
    let mut last_pct: i16 = -1;
    let mut tail: Vec<String> = Vec::new();
    if let Some(stderr) = stderr {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(pct) = line.split('%').next().and_then(|pre| {
                pre.split_whitespace()
                    .last()
                    .and_then(|t| t.parse::<f32>().ok())
            }) {
                let p = pct.clamp(0.0, 100.0) as u8;
                if p as i16 != last_pct {
                    last_pct = p as i16;
                    if tx
                        .send(DownloadEvent::Progress {
                            stem: stem.clone(),
                            pct: p,
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
            tail.push(line.trim().to_string());
            if tail.len() > 3 {
                tail.remove(0);
            }
        }
    }
    match child.wait().await {
        Ok(status) if status.success() => {
            if let Some(f) = cached_file(cache_dir, track) {
                let _ = tx
                    .send(DownloadEvent::Done {
                        stem: stem.clone(),
                        result: Ok(f),
                    })
                    .await;
            } else {
                let _ = tx
                    .send(DownloadEvent::Done {
                        stem: stem.clone(),
                        result: Err("yt-dlp finished but audio file not found".to_string()),
                    })
                    .await;
            }
        }
        _ => {
            let msg = tail.join(" ");
            let _ = tx
                .send(DownloadEvent::Done {
                    stem,
                    result: Err(if msg.is_empty() {
                        "Download failed".to_string()
                    } else {
                        format!("Download failed: {msg}")
                    }),
                })
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tracks() {
        let text = "abc123\tArtist - Song\tSome Channel\t213.5\thttps://www.youtube.com/watch?v=abc123\nxyz\tOther Title\t\tNA\t\nbadline\n";
        let tracks = parse_tracks(text);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].duration, Some(213));
        assert_eq!(tracks[0].uploader, "Some Channel");
        assert_eq!(tracks[1].url, "https://www.youtube.com/watch?v=xyz");
    }

    #[test]
    fn splits_artist_title() {
        let (a, t) = split_artist_title("Daft Punk - One More Time (Official Video)");
        assert_eq!(a.as_deref(), Some("Daft Punk"));
        assert_eq!(t, "One More Time");
        let (a2, t2) = split_artist_title("Just A Title");
        assert_eq!(a2, None);
        assert_eq!(t2, "Just A Title");
    }

    #[test]
    fn parses_lrc() {
        let lines = parse_lrc("[00:10.50]second\n[00:05.00]first\n[ti:title]ignored\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].1, "first");
        assert_eq!(current_lrc_line(&lines, 12.0), Some(1));
        assert_eq!(current_lrc_line(&lines, 3.0), None);
    }

    #[test]
    fn encodes_url() {
        assert_eq!(url_encode("a b&c"), "a%20b%26c");
    }
}
