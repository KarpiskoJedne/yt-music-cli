use crossterm::event::{Event, KeyEvent};

pub struct EventHandler;

impl EventHandler {
    pub fn next() -> Result<Event, std::io::Error> {
        std::io::Result::Ok(crossterm::event::read()?)
    }
}
