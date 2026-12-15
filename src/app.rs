use crate::config::{detect_browsers, save_library, BrowserOption, Config};
use crate::music::{self, DownloadEvent};
use crate::player::{PlaybackStatus, Player};
use crate::types::{Library, Lyrics, Track};
use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot};

pub enum Action {
    Quit,
    Continue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Search,
    Queue,
    Favorites,
    Playlists,
    PlaylistTracks,
    History,
    Browsers,
}

impl View {
    pub fn title(&self) -> &'static str {
        match self {
            View::Search => "Search",
            View::Queue => "Queue",
            View::Favorites => "Favorites",
            View::Playlists => "Playlists",
            View::PlaylistTracks => "Playlist",
            View::History => "History",
            View::Browsers => "Browser for cookies",
        }
    }
    fn cycle(self, forward: bool) -> View {
        let all = [
            View::Search,
            View::Queue,
            View::Favorites,
            View::Playlists,
            View::History,
        ];
        let cur = if matches!(self, View::Browsers | View::PlaylistTracks) {
            View::Search
        } else {
            self
        };
        let idx = all.iter().position(|v| *v == cur).unwrap_or(0);
        let next = if forward {
            (idx + 1) % all.len()
        } else {
            (idx + all.len() - 1) % all.len()
        };
        all[next]
    }
}

#[derive(Clone)]
pub enum PromptKind {
    Search,
    NewPlaylist,
    AddToPlaylist(Track),
    AddUrl,
}

#[derive(Clone)]
pub enum LyricsState {
    Idle,
    Loading,
    Loaded(Lyrics),
    Error(String),
}

pub struct App {
    pub config: Config,
    pub library: Library,
    pub player: Player,
    pub view: View,
    pub selected: usize,
    pub search_results: Vec<Track>,
    pub search_label: String,
    pub queue: Vec<Track>,
    pub current_index: Option<usize>,
    pub is_playing: bool,
    pub playback: Option<PlaybackStatus>,
    pub status: String,
    pub prompt: Option<PromptKind>,
    pub prompt_text: String,
    pub prompt_cursor: usize,
    pub show_help: bool,
    pub show_lyrics: bool,
    pub lyrics_state: LyricsState,
    pub lyrics_for: Option<String>,
    pub browsers: Vec<BrowserOption>,
    pub selected_playlist: Option<usize>,
    load_rx: Option<oneshot::Receiver<Result<Vec<Track>, String>>>,
    lyrics_rx: Option<oneshot::Receiver<Result<Lyrics, String>>>,
    last_poll: Instant,
    cache_dir: PathBuf,
    download_rx: Option<mpsc::Receiver<DownloadEvent>>,
    dl_current_stem: Option<String>,
    dl_queue: std::collections::VecDeque<Track>,
    want_stem: Option<String>,
    last_pct: i16,
    resolve_rx: Option<oneshot::Receiver<Result<Vec<Track>, String>>>,
    yt_rx: Option<oneshot::Receiver<Result<String, String>>>,
    yt_busy: bool,
    yt_list_rx: Option<oneshot::Receiver<Result<Vec<(String, String)>, String>>>,
    yt_log_rx: Option<mpsc::Receiver<String>>,
    pub yt_log_text: String,
    yt_list_busy: bool,
    pub youtube_playlists: Vec<(String, String)>,
    pub youtube_list_fresh: bool,
}

fn shuffle_vec<T>(v: &mut Vec<T>) {
    if v.len() < 2 {
        return;
    }
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e3779b97f4a7c15);
    if seed == 0 {
        seed = 0x2545F4914F6CDD1D;
    }
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for i in (1..v.len()).rev() {
        let j = (next() % ((i + 1) as u64)) as usize;
        v.swap(i, j);
    }
}

impl App {
    pub fn new(config: Config, library: Library, player: Player) -> Self {
        Self {
            config,
            library,
            player,
            view: View::Search,
            selected: 0,
            search_results: Vec::new(),
            search_label: "No search yet — press / to search".to_string(),
            queue: Vec::new(),
            current_index: None,
            is_playing: false,
            playback: None,
            status: "Ready. Press / to search, ? for help.".to_string(),
            prompt: None,
            prompt_text: String::new(),
            prompt_cursor: 0,
            show_help: false,
            show_lyrics: false,
            lyrics_state: LyricsState::Idle,
            lyrics_for: None,
            browsers: Vec::new(),
            selected_playlist: None,
            load_rx: None,
            lyrics_rx: None,
            last_poll: Instant::now(),
            cache_dir: crate::config::cache_dir(),
            download_rx: None,
            dl_current_stem: None,
            dl_queue: std::collections::VecDeque::new(),
            want_stem: None,
            last_pct: -1,
            resolve_rx: None,
            yt_rx: None,
            yt_busy: false,
            yt_list_rx: None,
            yt_log_rx: None,
            yt_log_text: String::new(),
            yt_list_busy: false,
            youtube_playlists: Vec::new(),
            youtube_list_fresh: false,
        }
    }

    pub fn save_lib(&self) {
        let _ = save_library(&self.library);
    }

    fn save_cfg(&self) {
        let _ = self.config.save();
    }

    pub fn current_track(&self) -> Option<Track> {
        self.current_index.and_then(|i| self.queue.get(i)).cloned()
    }

    pub fn list_len(&self) -> usize {
        match self.view {
            View::Search => self.search_results.len(),
            View::Queue => self.queue.len(),
            View::Favorites => self.library.favorites.len(),
            View::Playlists => self.library.playlists.len(),
            View::PlaylistTracks => self
                .selected_playlist
                .and_then(|i| self.library.playlists.get(i))
                .map(|p| p.tracks.len())
                .unwrap_or(0),
            View::History => self.library.history.len(),
            View::Browsers => self.browsers.len(),
        }
    }

    pub fn selected_track(&self) -> Option<Track> {
        match self.view {
            View::Search => self.search_results.get(self.selected).cloned(),
            View::Queue => self.queue.get(self.selected).cloned(),
            View::Favorites => self.library.favorites.get(self.selected).cloned(),
            View::PlaylistTracks => self
                .selected_playlist
                .and_then(|i| self.library.playlists.get(i))
                .and_then(|p| p.tracks.get(self.selected))
                .cloned(),
            View::History => self.library.history.get(self.selected).cloned(),
            View::Playlists | View::Browsers => None,
        }
    }

    pub fn tracks_of(&self, view: View) -> Vec<Track> {
        match view {
            View::Search => self.search_results.clone(),
            View::Queue => self.queue.clone(),
            View::Favorites => self.library.favorites.clone(),
            View::History => self.library.history.clone(),
            View::PlaylistTracks => self
                .selected_playlist
                .and_then(|i| self.library.playlists.get(i))
                .map(|p| p.tracks.clone())
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    pub fn set_view(&mut self, view: View) {
        self.view = view;
        self.selected = 0;
        if matches!(view, View::Browsers) {
            self.browsers = detect_browsers();
        }
    }

    pub fn clamp_selected(&mut self) {
        let len = self.list_len();
        if len == 0 {
            self.selected = 0;
        } else if self.selected >= len {
            self.selected = len - 1;
        }
    }

    fn move_sel(&mut self, delta: i32) {
        let len = self.list_len() as i32;
        if len == 0 {
            return;
        }
        let cur = self.selected as i32 + delta;
        self.selected = cur.clamp(0, len - 1) as usize;
    }

    fn open_prompt(&mut self, kind: PromptKind, initial: &str) {
        self.prompt = Some(kind);
        self.prompt_text = initial.to_string();
        self.prompt_cursor = self.prompt_text.chars().count();
    }

    pub fn start_search(&mut self, query: String) {
        let browser = self.config.browser.clone();
        let label = format!("Searching: {query}");
        let status = format!("Searching YouTube for \"{query}\"...");
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let _ = tx.send(
                music::search(&query, browser.as_deref(), 20)
                    .await
                    .map_err(|e| format!("{e:#}")),
            );
        });
        self.load_rx = Some(rx);
        self.search_label = label;
        self.status = status;
    }

    fn start_load_labelled(
        &mut self,
        label: String,
        fut: impl std::future::Future<Output = Result<Vec<Track>, String>> + Send + 'static,
    ) {
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let _ = tx.send(fut.await);
        });
        self.load_rx = Some(rx);
        self.search_label = label.clone();
        self.status = format!("Loading {label}...");
    }

    pub fn start_liked(&mut self) {
        let browser = self.config.browser.clone();
        self.start_load_labelled("Liked Videos".to_string(), async move {
            music::load_liked(browser.as_deref())
                .await
                .map_err(|e| format!("{e:#}"))
        });
    }

    pub fn start_playlists_index(&mut self) {
        let browser = self.config.browser.clone();
        self.start_load_labelled("Your YouTube playlists".to_string(), async move {
            music::load_playlist(music::PLAYLISTS_URL, browser.as_deref())
                .await
                .map_err(|e| format!("{e:#}"))
        });
    }

    fn start_playlist_url(&mut self, url: String, label: String) {
        let browser = self.config.browser.clone();
        self.start_load_labelled(label, async move {
            music::load_playlist(&url, browser.as_deref())
                .await
                .map_err(|e| format!("{e:#}"))
        });
    }

    fn poll_load(&mut self) {
        let mut finished: Option<Result<Vec<Track>, String>> = None;
        let mut closed = false;
        if let Some(rx) = &mut self.load_rx {
            match rx.try_recv() {
                Ok(res) => finished = Some(res),
                Err(oneshot::error::TryRecvError::Closed) => closed = true,
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        if finished.is_some() || closed {
            self.load_rx = None;
        }
        if let Some(res) = finished {
            match res {
                Ok(tracks) => {
                    let n = tracks.len();
                    self.search_results = tracks;
                    self.view = View::Search;
                    self.selected = 0;
                    self.status = format!("Loaded {n} tracks. Enter plays, a adds to queue.");
                }
                Err(e) => {
                    self.status = format!("Load failed: {e}");
                }
            }
        }
    }

    fn poll_lyrics(&mut self) {
        let mut finished: Option<Result<Lyrics, String>> = None;
        let mut closed = false;
        if let Some(rx) = &mut self.lyrics_rx {
            match rx.try_recv() {
                Ok(res) => finished = Some(res),
                Err(oneshot::error::TryRecvError::Closed) => closed = true,
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        if finished.is_some() || closed {
            self.lyrics_rx = None;
        }
        if let Some(res) = finished {
            self.lyrics_state = match res {
                Ok(l) => LyricsState::Loaded(l),
                Err(e) => LyricsState::Error(e),
            };
        }
    }

    pub fn ensure_lyrics(&mut self, track: &Track) {
        if self.lyrics_rx.is_some() && self.lyrics_for.as_deref() == Some(track.id.as_str()) {
            return;
        }
        if matches!(self.lyrics_state, LyricsState::Loaded(_))
            && self.lyrics_for.as_deref() == Some(track.id.as_str())
        {
            return;
        }
        let track = track.clone();
        let track_id = track.id.clone();
        let cache = crate::config::lyrics_cache_dir();
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let _ = tx.send(
                music::fetch_lyrics(&track, &cache)
                    .await
                    .map_err(|e| format!("{e:#}")),
            );
        });
        self.lyrics_rx = Some(rx);
        self.lyrics_for = Some(track_id);
        self.lyrics_state = LyricsState::Loading;
    }

    pub fn is_loading(&self) -> bool {
        self.load_rx.is_some()
    }

    pub async fn poll_channels(&mut self) {
        self.poll_load();
        self.poll_lyrics();
        self.poll_resolve();
        self.poll_yt();
        self.poll_yt_list();
        self.poll_yt_log();
        self.poll_downloads().await;
    }

    async fn poll_downloads(&mut self) {
        let mut events: Vec<DownloadEvent> = Vec::new();
        let mut closed = false;
        {
            if let Some(rx) = &mut self.download_rx {
                loop {
                    match rx.try_recv() {
                        Ok(ev) => events.push(ev),
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => {
                            closed = true;
                            break;
                        }
                    }
                }
            }
        }
        let mut done_events: Vec<(String, Result<PathBuf, String>)> = Vec::new();
        for ev in events {
            match ev {
                DownloadEvent::Progress { stem, pct } => {
                    if self.want_stem.as_deref() == Some(stem.as_str()) {
                        self.last_pct = pct as i16;
                        if let Some(t) = self.current_track() {
                            self.status = format!(
                                "Downloading {} ({}%) \u{2014} {}",
                                t.title, pct, t.uploader
                            );
                        }
                    }
                }
                DownloadEvent::Done { stem, result } => done_events.push((stem, result)),
            }
        }
        if closed {
            self.download_rx = None;
            self.dl_current_stem = None;
            if self.want_stem.is_some() {
                let was_want = self.want_stem.take();
                let _ = was_want;
                self.status = "Download interrupted".to_string();
            }
        }
        for (stem, result) in done_events {
            if self.dl_current_stem.as_deref() == Some(stem.as_str()) {
                self.dl_current_stem = None;
                self.download_rx = None;
            }
            match result {
                Ok(path) => {
                    if self.want_stem.as_deref() == Some(stem.as_str()) {
                        if let Some(t) = self.current_track() {
                            self.play_file_now(&t, &path).await;
                        }
                    }
                }
                Err(e) => {
                    if self.want_stem.as_deref() == Some(stem.as_str()) {
                        self.want_stem = None;
                        self.is_playing = false;
                        self.status =
                            format!("{e} \u{2014} check connection / browser cookies in Settings");
                    }
                }
            }
        }
        self.pump_downloads().await;
    }

    async fn pump_downloads(&mut self) {
        while self.dl_current_stem.is_none() {
            let Some(track) = self.dl_queue.pop_front() else {
                break;
            };
            let stem = music::cache_stem(&track);
            if let Some(path) = music::cached_file(&self.cache_dir, &track) {
                if self.want_stem.as_deref() == Some(stem.as_str()) {
                    if let Some(cur) = self.current_track() {
                        if cur.same_as(&track) {
                            self.play_file_now(&cur, &path).await;
                        }
                    }
                }
                continue;
            }
            let (tx, rx) = mpsc::channel(64);
            let cache = self.cache_dir.clone();
            let browser = self.config.browser.clone();
            let t2 = track.clone();
            tokio::spawn(async move {
                music::download_track(&t2, &cache, browser.as_deref(), tx).await;
            });
            self.download_rx = Some(rx);
            self.dl_current_stem = Some(stem);
        }
    }

    fn enqueue_prefetch(&mut self) {
        if let Some(ci) = self.current_index {
            let end = (ci + 3).min(self.queue.len());
            for idx in (ci + 1)..end {
                let t = self.queue[idx].clone();
                let stem = music::cache_stem(&t);
                if music::cached_file(&self.cache_dir, &t).is_none()
                    && self.dl_current_stem.as_deref() != Some(stem.as_str())
                    && !self.dl_queue.iter().any(|q| q.same_as(&t))
                {
                    self.dl_queue.push_back(t);
                }
            }
        }
    }

    pub fn download_progress(&self) -> Option<(String, u8)> {
        let want = self.want_stem.as_ref()?;
        let t = self.current_track()?;
        if music::cache_stem(&t) != *want {
            return None;
        }
        Some((t.title.clone(), self.last_pct.max(0) as u8))
    }

    fn poll_resolve(&mut self) {
        let mut finished: Option<Result<Vec<Track>, String>> = None;
        let mut closed = false;
        if let Some(rx) = &mut self.resolve_rx {
            match rx.try_recv() {
                Ok(res) => finished = Some(res),
                Err(oneshot::error::TryRecvError::Closed) => closed = true,
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        if finished.is_some() || closed {
            self.resolve_rx = None;
        }
        if let Some(res) = finished {
            match res {
                Ok(tracks) => {
                    let mut added = 0usize;
                    for t in tracks {
                        if !self.queue.iter().any(|q| q.same_as(&t)) {
                            self.queue.push(t);
                            added += 1;
                        }
                    }
                    self.status = format!(
                        "Added {added} track(s) to queue — open Queue and press Enter"
                    );
                }
                Err(e) => {
                    self.status = format!("Could not resolve URL: {e}");
                }
            }
        }
    }

    pub fn poll_yt(&mut self) {
        let mut finished: Option<Result<String, String>> = None;
        let mut closed = false;
        if let Some(rx) = &mut self.yt_rx {
            match rx.try_recv() {
                Ok(res) => finished = Some(res),
                Err(oneshot::error::TryRecvError::Closed) => closed = true,
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        if finished.is_some() || closed {
            self.yt_rx = None;
            self.yt_busy = false;
        }
        if let Some(res) = finished {
            self.status = match res {
                Ok(m) => m,
                Err(e) => format!("YouTube error: {e}"),
            };
        }
    }

    fn poll_yt_list(&mut self) {
        let mut finished: Option<Result<Vec<(String, String)>, String>> = None;
        let mut closed = false;
        if let Some(rx) = &mut self.yt_list_rx {
            match rx.try_recv() {
                Ok(res) => finished = Some(res),
                Err(oneshot::error::TryRecvError::Closed) => closed = true,
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        if finished.is_some() || closed {
            self.yt_list_rx = None;
            self.yt_list_busy = false;
        }
        if let Some(res) = finished {
            match res {
                Ok(list) => {
                    self.youtube_playlists = list;
                    self.youtube_list_fresh = true;
                    self.status = "Choose a YouTube playlist".to_string();
                }
                Err(e) => {
                    self.status = format!("YouTube error: {e}");
                }
            }
        }
    }

    pub fn start_yt_list_chooser(&mut self) {
        let Some(spec) = self.yt_spec() else {
            self.status =
                "Pick a browser for cookies first (sidebar \u{2192} Settings)".to_string();
            return;
        };
        if self.yt_list_busy {
            return;
        }
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let _ = tx.send(
                crate::youtube::list_playlists(&spec)
                    .await
                    .map_err(|e| format!("{e:#}")),
            );
        });
        self.yt_list_rx = Some(rx);
        self.yt_list_busy = true;
        self.status = "Loading your YouTube playlists\u{2026}".to_string();
    }

    pub fn start_yt_add(&mut self, playlist_id: String, video_id: String) {
        let Some(spec) = self.yt_spec() else {
            self.status =
                "Pick a browser for cookies first (sidebar \u{2192} Settings)".to_string();
            return;
        };
        self.start_yt_task(
            async move {
                crate::youtube::add_items(&spec, &playlist_id, &[video_id]).await?;
                Ok("Added to YouTube playlist".to_string())
            },
            "Adding to YouTube playlist\u{2026}",
        );
    }

    fn start_yt_task<F>(&mut self, fut: F, label: &str)
    where
        F: std::future::Future<Output = Result<String>> + Send + 'static,
    {
        if self.yt_busy {
            self.status = "YouTube task already running\u{2026}".to_string();
            return;
        }
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let _ = tx.send(fut.await.map_err(|e| format!("{e:#}")));
        });
        self.yt_rx = Some(rx);
        self.yt_busy = true;
        self.status = label.to_string();
    }

    fn yt_spec(&self) -> Option<String> {
        self.config.browser.clone()
    }

    pub fn yt_create_playlist(&mut self, title: String) {
        let Some(spec) = self.yt_spec() else {
            self.status =
                "Pick a browser for cookies first (sidebar → Settings)".to_string();
            return;
        };
        let t = title.clone();
        self.start_yt_task(
            async move {
                let id = crate::youtube::create_playlist(&spec, &t).await?;
                Ok(format!("YouTube: created private playlist '{t}' ({id})"))
            },
            "Creating YouTube playlist\u{2026}",
        );
    }

    pub fn yt_list_playlists(&mut self) {
        let Some(spec) = self.yt_spec() else {
            self.status =
                "Pick a browser for cookies first (sidebar → Settings)".to_string();
            return;
        };
        self.start_yt_task(
            async move {
                let pls = crate::youtube::list_playlists(&spec).await?;
                if pls.is_empty() {
                    Ok("YouTube: no playlists found on this account".to_string())
                } else {
                    let mut msg = format!("YouTube playlists ({}): ", pls.len());
                    msg.push_str(
                        &pls.iter()
                            .map(|(_, t)| t.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                    msg.truncate(300);
                    Ok(msg)
                }
            },
            "Loading your YouTube playlists\u{2026}",
        );
    }

    pub fn yt_sync_local(&mut self, name: String) {
        let Some(spec) = self.yt_spec() else {
            self.status =
                "Pick a browser for cookies first (sidebar → Settings)".to_string();
            return;
        };
        let Some(pl) = self
            .library
            .playlists
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(&name))
            .cloned()
        else {
            self.status = format!("Local playlist '{name}' not found");
            return;
        };
        let pname = pl.name.clone();
        self.start_yt_task(
            async move {
                crate::youtube::sync_local_to_youtube(&spec, &pname, &pl.tracks).await
            },
            "Syncing playlist to YouTube\u{2026}",
        );
    }

    pub fn yt_sync_from(&mut self) {
        let Some(spec) = self.yt_spec() else {
            self.status =
                "Pick a browser for cookies first (sidebar → Settings)".to_string();
            return;
        };
        let mut lib = self.library.clone();
        self.start_yt_task(
            async move {
                let liked = crate::music::load_liked(Some(spec.as_str()))
                    .await?;
                let mut added_favs = 0usize;
                for t in &liked {
                    if !lib.is_favorite(t) {
                        lib.favorites.push(t.clone());
                        added_favs += 1;
                    }
                }
                let index = crate::music::load_playlist(
                    crate::music::PLAYLISTS_URL,
                    Some(spec.as_str()),
                )
                .await?;
                let mut pl_count = 0usize;
                for entry in index.iter().take(15) {
                    if !crate::music::is_playlist_url(&entry.url) {
                        continue;
                    }
                    if let Ok(tracks) =
                        crate::music::load_playlist(&entry.url, Some(spec.as_str())).await
                    {
                        pl_count += 1;
                        if let Some(pl) = lib
                            .playlists
                            .iter_mut()
                            .find(|p| p.name.eq_ignore_ascii_case(&entry.title))
                        {
                            for t in tracks {
                                if !pl.tracks.iter().any(|x| x.same_as(&t)) {
                                    pl.tracks.push(t);
                                }
                            }
                        } else {
                            lib.playlists.push(crate::types::LocalPlaylist {
                                name: entry.title.clone(),
                                tracks,
                            });
                        }
                    }
                }
                crate::config::save_library(&lib)?;
                Ok(format!(
                    "Synced from YouTube: {} liked videos ({} new favorites), {} playlists imported",
                    liked.len(),
                    added_favs,
                    pl_count
                ))
            },
            "Syncing from YouTube\u{2026}",
        );
    }

    pub fn yt_signed_in(&self) -> bool {
        crate::youtube::oauth_signed_in()
    }

    pub fn yt_sign_out(&mut self) {
        let dir = crate::config::config_dir().join("yt-auth");
        for name in ["oauth.json", "cookies.txt", "auth.json"] {
            let _ = std::fs::remove_file(dir.join(name));
        }
        self.status = "Signed out of YouTube".to_string();
    }

    pub fn yt_sign_in(&mut self) {
        if self.yt_busy || self.yt_list_busy {
            self.status = "YouTube task already running\u{2026}".to_string();
            return;
        }
        let (tx, rx) = mpsc::channel(32);
        self.yt_log_rx = Some(rx);
        self.yt_busy = true;
        tokio::spawn(async move {
            match crate::youtube::sign_in_oauth_stream(tx.clone()).await {
                Ok(()) => {
                    let _ = tx.send("OAUTH_DONE".to_string()).await;
                }
                Err(e) => {
                    let _ = tx.send(format!("OAUTH_ERR {e:#}")).await;
                }
            }
        });
        self.status =
            "Opening your browser for YouTube sign-in \u{2014} enter the code shown there\u{2026}"
                .to_string();
    }

    fn poll_yt_log(&mut self) {
        let mut lines: Vec<String> = Vec::new();
        let mut closed = false;
        {
            if let Some(rx) = &mut self.yt_log_rx {
                loop {
                    match rx.try_recv() {
                        Ok(line) => lines.push(line),
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => {
                            closed = true;
                            break;
                        }
                    }
                }
            }
        }
        let mut finished: Option<String> = None;
        for line in &lines {
            self.yt_log_text = line.clone();
            if line == "OAUTH_DONE" {
                finished = Some("Signed in to YouTube \u{2014} playlist creation/sync enabled.".to_string());
            } else if let Some(rest) = line.strip_prefix("OAUTH_ERR") {
                finished = Some(format!("Sign-in failed: {}", rest.trim()));
            } else {
                self.status = line.chars().take(240).collect();
            }
        }
        if finished.is_some() || closed {
            self.yt_log_rx = None;
            if self.yt_busy && finished.is_none() {
                self.yt_busy = false;
            }
        }
        if let Some(msg) = finished {
            self.yt_busy = false;
            self.status = msg;
        }
    }

    pub fn start_resolve_url(&mut self, url: String) {
        let browser = self.config.browser.clone();
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let _ = tx.send(
                music::load_playlist(&url, browser.as_deref())
                    .await
                    .map_err(|e| format!("{e:#}")),
            );
        });
        self.resolve_rx = Some(rx);
        self.status = "Resolving URL…".to_string();
    }

    pub async fn next_track(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let target = match self.current_index {
            Some(i) if i + 1 < self.queue.len() => i + 1,
            Some(_) => {
                if self.config.repeat == "all" {
                    0
                } else {
                    self.status = "End of queue".to_string();
                    return;
                }
            }
            None => 0,
        };
        self.play_tracks_now(target).await;
    }

    pub async fn prev_track(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let target = match self.current_index {
            Some(i) if i > 0 => i - 1,
            Some(_) => {
                if self.config.repeat == "all" {
                    self.queue.len() - 1
                } else {
                    0
                }
            }
            None => 0,
        };
        self.play_tracks_now(target).await;
    }

    pub async fn refresh_playback(&mut self) {
        if !self.player.is_running().await {
            if self.is_playing && self.want_stem.is_none() {
                self.is_playing = false;
                let early = matches!(&self.playback, Some(pb) if pb.duration_secs > 0.0 && pb.pos_secs < pb.duration_secs * 0.9);
                self.playback = None;
                let idx = self.current_index;
                match self.config.repeat.as_str() {
                    "one" => {
                        if let Some(i) = idx {
                            self.play_tracks_now(i).await;
                            return;
                        }
                    }
                    "all" => {
                        if !self.queue.is_empty() {
                            self.play_tracks_now(0).await;
                            return;
                        }
                    }
                    _ => {
                        if let Some(i) = idx.filter(|i| *i + 1 < self.queue.len()) {
                            self.play_tracks_now(i + 1).await;
                            return;
                        }
                    }
                }
                self.status = if early {
                    let tail = self.player.last_log_line();
                    if tail.is_empty() {
                        "Playback stopped unexpectedly.".into()
                    } else {
                        format!("Playback stopped: {tail}")
                    }
                } else {
                    "Finished.".into()
                };
            }
            return;
        }
        if let Some(st) = self.player.status().await {
            self.playback = Some(st);
        }
    }

    pub async fn on_tick(&mut self) -> Result<()> {
        self.poll_channels().await;
        if self.last_poll.elapsed() >= Duration::from_millis(500) {
            self.last_poll = Instant::now();
            self.refresh_playback().await;
        }
        Ok(())
    }

    pub async fn play_list(&mut self, mut list: Vec<Track>, start: usize) {
        if list.is_empty() {
            self.status = "Nothing to play.".to_string();
            return;
        }
        let start = start.min(list.len() - 1);
        if self.config.shuffle && list.len() > 1 {
            let head = list.remove(start);
            shuffle_vec(&mut list);
            list.insert(0, head);
            self.queue = list;
            self.current_index = Some(0);
            self.play_tracks_now(0).await;
        } else {
            self.queue = list;
            self.current_index = Some(start);
            self.play_tracks_now(start).await;
        }
    }

    async fn play_file_now(&mut self, track: &Track, path: &std::path::Path) {
        match self
            .player
            .play_file(path, self.config.volume, &self.config.repeat)
            .await
        {
            Ok(()) => {
                self.want_stem = None;
                self.is_playing = true;
                self.playback = None;
                self.last_poll = Instant::now();
                self.status = format!("Playing: {} — {}", track.title, track.uploader);
                self.library.push_history(track);
                self.save_lib();
                self.enqueue_prefetch();
                if self.show_lyrics {
                    self.ensure_lyrics(track);
                }
            }
            Err(e) => {
                self.is_playing = false;
                self.status = format!("Playback error: {e:#}");
            }
        }
    }

    pub async fn play_tracks_now(&mut self, start: usize) {
        let Some(track) = self.queue.get(start).cloned() else {
            return;
        };
        self.current_index = Some(start);
        self.last_pct = -1;
        let stem = music::cache_stem(&track);
        self.want_stem = Some(stem);
        if let Some(path) = music::cached_file(&self.cache_dir, &track) {
            self.play_file_now(&track, &path).await;
            return;
        }
        // Switch immediately: stop current playback while the new track downloads.
        let _ = self.player.stop().await;
        self.is_playing = false;
        self.playback = None;
        self.status = format!("Downloading: {} \u{2014} {}", track.title, track.uploader);
        self.dl_queue.retain(|t| !t.same_as(&track));
        self.dl_queue.push_front(track);
        self.pump_downloads().await;
    }

    pub async fn play_selected(&mut self) {
        match self.view {
            View::Playlists => {
                if let Some(pl) = self.library.playlists.get(self.selected) {
                    self.selected_playlist = Some(self.selected);
                    self.view = View::PlaylistTracks;
                    self.selected = 0;
                    self.status = format!("Playlist: {} ({} tracks)", pl.name, pl.tracks.len());
                }
            }
            View::Browsers => {
                if let Some(b) = self.browsers.get(self.selected) {
                    self.config.browser = b.spec.clone();
                    self.save_cfg();
                    let label = b.label.clone();
                    self.view = View::Search;
                    self.status = format!("Cookie browser set: {label}");
                }
            }
            View::Queue => {
                let idx = self.selected;
                if idx < self.queue.len() {
                    self.play_tracks_now(idx).await;
                }
            }
            View::Search => {
                if let Some(t) = self.search_results.get(self.selected).cloned() {
                    if music::is_playlist_url(&t.url) {
                        let label = t.title.clone();
                        self.start_playlist_url(t.url.clone(), label);
                    } else {
                        let idx = self.selected;
                        self.play_list(self.search_results.clone(), idx).await;
                    }
                }
            }
            View::Favorites | View::History | View::PlaylistTracks => {
                let idx = self.selected;
                let list = self.tracks_of(self.view);
                self.play_list(list, idx).await;
            }
        }
    }

    async fn on_prompt_key(&mut self, key: KeyEvent) -> Result<Action> {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if let KeyCode::Char('c') = key.code {
                return Ok(Action::Quit);
            }
        }
        match key.code {
            KeyCode::Esc => {
                self.prompt = None;
                self.prompt_text.clear();
            }
            KeyCode::Backspace => {
                let mut chars: Vec<char> = self.prompt_text.chars().collect();
                if self.prompt_cursor > 0 && self.prompt_cursor <= chars.len() {
                    chars.remove(self.prompt_cursor - 1);
                    self.prompt_cursor -= 1;
                    self.prompt_text = chars.into_iter().collect();
                }
            }
            KeyCode::Left => {
                self.prompt_cursor = self.prompt_cursor.saturating_sub(1);
            }
            KeyCode::Right => {
                let max = self.prompt_text.chars().count();
                if self.prompt_cursor < max {
                    self.prompt_cursor += 1;
                }
            }
            KeyCode::Enter => {
                let kind = self.prompt.take();
                let text = self.prompt_text.trim().to_string();
                self.prompt_text.clear();
                self.prompt_cursor = 0;
                match kind {
                    Some(PromptKind::Search) => {
                        if !text.is_empty() {
                            self.view = View::Search;
                            self.selected = 0;
                            self.start_search(text);
                        }
                    }
                    Some(PromptKind::AddUrl) => {
                        if !text.is_empty() {
                            self.start_resolve_url(text);
                        }
                    }
                    Some(PromptKind::NewPlaylist) => {
                        if !text.is_empty() {
                            if self.library.create_playlist(&text) {
                                self.save_lib();
                                self.status = format!("Created playlist \"{text}\"");
                            } else {
                                self.status = format!("Playlist \"{text}\" already exists");
                            }
                        }
                    }
                    Some(PromptKind::AddToPlaylist(track)) => {
                        if !text.is_empty() {
                            let added = self.library.add_to_playlist(&text, &track);
                            self.save_lib();
                            self.status = if added {
                                format!("Added \"{}\" to \"{text}\"", track.title)
                            } else {
                                format!("Already in playlist \"{text}\"")
                            };
                        }
                    }
                    None => {}
                }
            }
            KeyCode::Char(c) => {
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT)
                {
                    let byte_pos = self
                        .prompt_text
                        .char_indices()
                        .nth(self.prompt_cursor)
                        .map(|(i, _)| i)
                        .unwrap_or(self.prompt_text.len());
                    self.prompt_text.insert(byte_pos, c);
                    self.prompt_cursor += 1;
                }
            }
            _ => {}
        }
        Ok(Action::Continue)
    }

    pub async fn on_key(&mut self, key: KeyEvent) -> Result<Action> {
        if self.prompt.is_some() {
            return self.on_prompt_key(key).await;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if let KeyCode::Char('c') = key.code {
                return Ok(Action::Quit);
            }
        }

        match key.code {
            KeyCode::Char('q') => return Ok(Action::Quit),
            KeyCode::Esc => {
                if self.show_help {
                    self.show_help = false;
                } else if self.show_lyrics {
                    self.show_lyrics = false;
                } else if self.view == View::PlaylistTracks {
                    self.set_view(View::Playlists);
                } else if self.view != View::Search {
                    self.set_view(View::Search);
                }
            }
            KeyCode::Char('?') => {
                self.show_help = !self.show_help;
            }
            KeyCode::Tab => {
                let v = self.view.cycle(true);
                self.set_view(v);
            }
            KeyCode::BackTab => {
                let v = self.view.cycle(false);
                self.set_view(v);
            }
            KeyCode::Char('1') => self.set_view(View::Search),
            KeyCode::Char('2') => self.set_view(View::Queue),
            KeyCode::Char('3') => self.set_view(View::Favorites),
            KeyCode::Char('4') => self.set_view(View::Playlists),
            KeyCode::Char('5') => self.set_view(View::History),
            KeyCode::Char('/') => {
                self.open_prompt(PromptKind::Search, "");
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_sel(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_sel(1),
            KeyCode::PageUp => self.move_sel(-10),
            KeyCode::PageDown => self.move_sel(10),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => {
                let len = self.list_len();
                self.selected = if len == 0 { 0 } else { len - 1 };
            }
            KeyCode::Enter => self.play_selected().await,
            KeyCode::Char(' ') => {
                if self.is_playing {
                    if self.player.is_running().await {
                        let _ = self.player.toggle_pause().await;
                        self.refresh_playback().await;
                        let paused = self.playback.as_ref().map(|p| p.paused).unwrap_or(false);
                        self.status = if paused {
                            "Paused".into()
                        } else {
                            "Playing".into()
                        };
                    }
                } else {
                    self.play_selected().await;
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                self.next_track().await;
            }
            KeyCode::Char('p') => {
                self.prev_track().await;
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                self.config.volume = (self.config.volume + 5).clamp(0, 130);
                self.save_cfg();
                let _ = self.player.set_volume(self.config.volume).await;
                self.status = format!("Volume {}", self.config.volume);
                self.refresh_playback().await;
            }
            KeyCode::Char('-') | KeyCode::Char('_') => {
                self.config.volume = (self.config.volume - 5).clamp(0, 130);
                self.save_cfg();
                let _ = self.player.set_volume(self.config.volume).await;
                self.status = format!("Volume {}", self.config.volume);
                self.refresh_playback().await;
            }
            KeyCode::Char('m') | KeyCode::Char('M') => {
                let _ = self.player.toggle_mute().await;
                self.status = "Mute toggled".to_string();
                self.refresh_playback().await;
            }
            KeyCode::Char('<') | KeyCode::Left => {
                let _ = self.player.seek(-10).await;
                self.status = "Back 10s".to_string();
            }
            KeyCode::Char('>') | KeyCode::Right => {
                let _ = self.player.seek(10).await;
                self.status = "Forward 10s".to_string();
            }
            KeyCode::Char('s') => {
                let _ = self.player.stop().await;
                self.is_playing = false;
                self.playback = None;
                self.status = "Stopped".to_string();
            }
            KeyCode::Char('S') => {
                self.config.shuffle = !self.config.shuffle;
                self.save_cfg();
                self.status = if self.config.shuffle {
                    "Shuffle ON (applies to playback)".into()
                } else {
                    "Shuffle OFF".into()
                };
                if self.is_playing {
                    if let Some(cur_idx) = self.current_index {
                        if let Some(cur) = self.queue.get(cur_idx).cloned() {
                            let mut rest: Vec<Track> = self
                                .queue
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| *i != cur_idx)
                                .map(|(_, t)| t.clone())
                                .collect();
                            if self.config.shuffle {
                                shuffle_vec(&mut rest);
                            }
                            let mut new_queue = vec![cur];
                            new_queue.extend(rest);
                            self.queue = new_queue;
                            self.current_index = Some(0);
                            self.play_tracks_now(0).await;
                        }
                    }
                }
            }
            KeyCode::Char('r') => {
                self.config.repeat = match self.config.repeat.as_str() {
                    "off" => "all".to_string(),
                    "all" => "one".to_string(),
                    _ => "off".to_string(),
                };
                self.save_cfg();
                let _ = self.player.set_repeat(&self.config.repeat).await;
                self.status = format!("Repeat: {}", self.config.repeat);
            }
            KeyCode::Char('a') => {
                if let Some(t) = self.selected_track() {
                    if self.queue.iter().any(|q| q.same_as(&t)) {
                        self.status = format!("\"{}\" already in queue", t.title);
                    } else {
                        self.status = format!("Added to queue: {}", t.title);
                        self.queue.push(t);
                    }
                }
            }
            KeyCode::Char('x') => {
                if matches!(self.view, View::Queue) && self.selected < self.queue.len() {
                    let removed = self.queue.remove(self.selected);
                    if let Some(ci) = self.current_index {
                        if ci > self.selected {
                            self.current_index = Some(ci - 1);
                        } else if ci == self.selected {
                            self.current_index = None;
                        }
                    }
                    self.clamp_selected();
                    self.status = format!("Removed from queue: {}", removed.title);
                }
            }
            KeyCode::Char('f') => {
                if let Some(t) = self.selected_track() {
                    let now = self.library.toggle_favorite(&t);
                    self.save_lib();
                    self.status = if now {
                        format!("Favorite added: {}", t.title)
                    } else {
                        format!("Favorite removed: {}", t.title)
                    };
                    self.clamp_selected();
                }
            }
            KeyCode::Char('A') => {
                if let Some(t) = self.selected_track() {
                    let name = self
                        .library
                        .playlists
                        .first()
                        .map(|p| p.name.clone())
                        .unwrap_or_default();
                    self.open_prompt(PromptKind::AddToPlaylist(t), &name);
                }
            }
            KeyCode::Char('c') => {
                if matches!(self.view, View::Playlists) {
                    self.open_prompt(PromptKind::NewPlaylist, "");
                }
            }
            KeyCode::Char('D') => {
                if matches!(self.view, View::Playlists)
                    && self.selected < self.library.playlists.len()
                {
                    let pl = self.library.playlists.remove(self.selected);
                    self.save_lib();
                    self.clamp_selected();
                    self.status = format!("Deleted playlist \"{}\"", pl.name);
                }
            }
            KeyCode::Char('d') => match self.view {
                View::PlaylistTracks => {
                    if let Some(pi) = self.selected_playlist {
                        if let Some(pl) = self.library.playlists.get_mut(pi) {
                            if self.selected < pl.tracks.len() {
                                let t = pl.tracks.remove(self.selected);
                                self.save_lib();
                                self.clamp_selected();
                                self.status = format!("Removed \"{}\" from playlist", t.title);
                            }
                        }
                    }
                }
                View::Favorites => {
                    if let Some(t) = self.library.favorites.get(self.selected).cloned() {
                        self.library.toggle_favorite(&t);
                        self.save_lib();
                        self.clamp_selected();
                        self.status = format!("Removed favorite: {}", t.title);
                    }
                }
                View::History => {
                    if self.selected < self.library.history.len() {
                        let t = self.library.history.remove(self.selected);
                        self.save_lib();
                        self.clamp_selected();
                        self.status = format!("Removed from history: {}", t.title);
                    }
                }
                _ => {}
            },
            KeyCode::Char('u') => {
                self.open_prompt(PromptKind::AddUrl, "");
            }
            KeyCode::Char('L') => {
                self.start_liked();
            }
            KeyCode::Char('P') => {
                self.start_playlists_index();
            }
            KeyCode::Char('b') => {
                self.set_view(View::Browsers);
            }
            KeyCode::Char('l') => {
                self.show_lyrics = !self.show_lyrics;
                if self.show_lyrics {
                    let t = self.current_track().or_else(|| self.selected_track());
                    if let Some(t) = t {
                        self.ensure_lyrics(&t);
                    } else {
                        self.lyrics_state =
                            LyricsState::Error("Play or select a track first".into());
                    }
                }
            }
            _ => {}
        }
        Ok(Action::Continue)
    }
}
