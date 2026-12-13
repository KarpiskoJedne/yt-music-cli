use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub uploader: String,
    #[serde(default)]
    pub duration: Option<u64>,
    pub url: String,
}

impl Track {
    pub fn new(
        id: String,
        title: String,
        uploader: String,
        duration: Option<u64>,
        url: String,
    ) -> Self {
        Self {
            id,
            title,
            uploader,
            duration,
            url,
        }
    }

    pub fn duration_str(&self) -> String {
        match self.duration {
            Some(s) => fmt_duration(s),
            None => "--:--".to_string(),
        }
    }

    /// Two tracks are considered the same if they share a video id or URL.
    pub fn same_as(&self, other: &Track) -> bool {
        (!self.id.is_empty() && self.id == other.id) || self.url == other.url
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalPlaylist {
    pub name: String,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub history: Vec<Track>,
    #[serde(default)]
    pub favorites: Vec<Track>,
    #[serde(default)]
    pub playlists: Vec<LocalPlaylist>,
}

const HISTORY_CAP: usize = 200;

impl Library {
    pub fn push_history(&mut self, track: &Track) {
        self.history.retain(|t| !t.same_as(track));
        self.history.insert(0, track.clone());
        self.history.truncate(HISTORY_CAP);
    }

    pub fn is_favorite(&self, track: &Track) -> bool {
        self.favorites.iter().any(|t| t.same_as(track))
    }

    /// Returns true if the track is now a favorite.
    pub fn toggle_favorite(&mut self, track: &Track) -> bool {
        if let Some(pos) = self.favorites.iter().position(|t| t.same_as(track)) {
            self.favorites.remove(pos);
            false
        } else {
            self.favorites.insert(0, track.clone());
            true
        }
    }

    /// Adds track to a playlist (created on demand). Returns true if newly added.
    pub fn add_to_playlist(&mut self, name: &str, track: &Track) -> bool {
        let pl = match self
            .playlists
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(name))
        {
            Some(p) => p,
            None => {
                self.playlists.push(LocalPlaylist {
                    name: name.to_string(),
                    tracks: Vec::new(),
                });
                self.playlists.last_mut().unwrap()
            }
        };
        if pl.tracks.iter().any(|t| t.same_as(track)) {
            return false;
        }
        pl.tracks.push(track.clone());
        true
    }

    pub fn create_playlist(&mut self, name: &str) -> bool {
        if self
            .playlists
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(name))
        {
            return false;
        }
        self.playlists.push(LocalPlaylist {
            name: name.to_string(),
            tracks: Vec::new(),
        });
        true
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Lyrics {
    #[serde(default)]
    pub synced: Option<String>,
    #[serde(default)]
    pub plain: Option<String>,
}

pub fn fmt_duration(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

pub fn fmt_clock(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".to_string();
    }
    fmt_duration(secs as u64)
}
