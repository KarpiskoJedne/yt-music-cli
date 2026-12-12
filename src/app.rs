use crate::config::Config;
use crate::player::Player;
use crossterm::event::{KeyCode, KeyEvent};

pub enum Action {
    Quit,
    Continue,
}

pub struct App {
    pub config: Config,
    pub player: Player,
    pub search_query: String,
    pub show_search: bool,
    pub status: String,
}

impl App {
    pub fn new(config: Config, player: Player) -> Self {
        Self {
            config,
            player,
            search_query: String::new(),
            show_search: false,
            status: String::from("Ready"),
        }
    }

    pub async fn on_key(&mut self, key: KeyEvent) -> Result<Action, anyhow::Error> {
        if self.show_search {
            return self.on_search_key(key);
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return Ok(Action::Quit),
            KeyCode::Char('/') => { self.show_search = true; self.status = "Searching...".into(); }
            KeyCode::Char(' ') => { self.player.pause().await.ok(); self.status = "Toggled pause".into(); }
            KeyCode::Char('n') => { self.player.next().await.ok(); self.status = "Next".into(); }
            KeyCode::Char('p') => { self.player.prev().await.ok(); self.status = "Prev".into(); }
            KeyCode::Char('+') => { self.player.volume_up().await.ok(); self.status = "Volume up".into(); }
            KeyCode::Char('-') => { self.player.volume_down().await.ok(); self.status = "Volume down".into(); }
            KeyCode::Char('m') => { self.player.mute().await.ok(); self.status = "Mute toggled".into(); }
            KeyCode::Char('s') => { self.status = "Stopped".into(); self.player.stop().await.ok(); }
            _ => {}
        }
        Ok(Action::Continue)
    }

    fn on_search_key(&mut self, key: KeyEvent) -> Result<Action, anyhow::Error> {
        match key.code {
            KeyCode::Esc => { self.show_search = false; self.status = "Ready".into(); }
            KeyCode::Enter => {
                let query = self.search_query.trim().to_string();
                self.show_search = false;
                self.search_query.clear();
                if !query.is_empty() {
                    self.status = format!("Playing: {}", query);
                    let player = self.player.clone();
                    tokio::spawn(async move {
                        let _ = player.play(&format!("ytdl://ytsearch1:{}", query)).await;
                    });
                }
                self.status = "Ready".into();
            }
            KeyCode::Backspace => { self.search_query.pop(); }
            KeyCode::Char(c) => { self.search_query.push(c); }
            _ => {}
        }
        Ok(Action::Continue)
    }

    pub async fn on_tick(&mut self) -> Result<(), anyhow::Error> {
        Ok(())
    }
}
