use crate::config::{detect_browsers, save_library, BrowserOption, Config};
use crate::music;
use crate::player::{PlaybackStatus, Player};
use crate::types::{Library, Lyrics, Track};
use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::oneshot;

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

    pub fn poll_channels(&mut self) {
        self.poll_load();
        self.poll_lyrics();
    }

    pub async fn refresh_playback(&mut self) {
        if !self.player.is_running().await {
            if self.is_playing {
                self.is_playing = false;
                self.playback = None;
                self.status = "Playback finished.".to_string();
            }
            return;
        }
        if let Some(st) = self.player.status().await {
            let new_idx = st.playlist_pos.filter(|p| *p >= 0).map(|p| p as usize);
            self.playback = Some(st);
            if let Some(i) = new_idx {
                if i < self.queue.len() && self.current_index != Some(i) {
                    self.current_index = Some(i);
                    let t = self.queue[i].clone();
                    self.library.push_history(&t);
                    self.save_lib();
                    if self.show_lyrics {
                        self.ensure_lyrics(&t);
                    }
                }
            }
        }
    }

    pub async fn on_tick(&mut self) -> Result<()> {
        self.poll_load();
        self.poll_lyrics();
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

    pub async fn play_tracks_now(&mut self, start: usize) {
        let tracks = self.queue.clone();
        let browser = self.config.browser.clone();
        let volume = self.config.volume;
        let repeat = self.config.repeat.clone();
        match self
            .player
            .play_tracks(&tracks, start, browser.as_deref(), volume, &repeat)
            .await
        {
            Ok(()) => {
                self.is_playing = true;
                self.playback = None;
                self.last_poll = Instant::now();
                if let Some(t) = tracks.get(start) {
                    self.status = format!("Playing: {} — {}", t.title, t.uploader);
                    self.library.push_history(t);
                    self.save_lib();
                    if self.show_lyrics {
                        self.ensure_lyrics(t);
                    }
                }
            }
            Err(e) => {
                self.is_playing = false;
                self.status = format!("Error: {e:#}");
            }
        }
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
                    if self.is_playing {
                        let _ = self.player.jump(idx).await;
                        self.current_index = Some(idx);
                        self.status = format!("Queue position {}", idx + 1);
                        self.refresh_playback().await;
                    } else {
                        self.current_index = Some(idx);
                        self.play_tracks_now(idx).await;
                    }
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
                if self.is_playing {
                    let _ = self.player.next().await;
                    self.status = "Next track".to_string();
                    self.refresh_playback().await;
                }
            }
            KeyCode::Char('p') => {
                if self.is_playing {
                    let _ = self.player.prev().await;
                    self.status = "Previous track".to_string();
                    self.refresh_playback().await;
                }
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
