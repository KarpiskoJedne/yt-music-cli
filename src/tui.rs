use crate::app::App;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

pub fn draw(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(3),
        ])
        .split(f.size());

    let title = Paragraph::new(Text::from(Span::styled(
        "yt-music — Rust TUI",
        Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
    )))
    .block(Block::default().borders(Borders::ALL).title("yt-music"));
    f.render_widget(title, chunks[0]);

    let body_text = if app.show_search {
        format!("Search: {}", app.search_query)
    } else {
        "Controls: / search | space pause | n next | p prev | +/- volume | m mute | s stop | q quit".to_string()
    };
    let body = Paragraph::new(Text::from(Span::raw(body_text)))
        .block(Block::default().borders(Borders::ALL));
    f.render_widget(body, chunks[1]);

    let status = Paragraph::new(Text::from(Span::raw(&app.status)))
        .block(Block::default().borders(Borders::ALL).title("Status"));
    f.render_widget(status, chunks[2]);
}
