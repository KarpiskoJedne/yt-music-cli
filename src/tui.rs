use crate::app::{App, LyricsState, PromptKind, View};
use crate::music::{current_lrc_line, parse_lrc};
use crate::types::{fmt_clock, Track};
use ratatui::layout::Alignment;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

fn track_line(app: &App, t: &Track, idx: usize, show_index: bool) -> Line<'static> {
    let current = app.current_track().map(|c| c.same_as(t)).unwrap_or(false);
    let fav = app.library.is_favorite(t);
    let marker = if current { "▶" } else { " " };
    let heart = if fav { "♥" } else { " " };
    let num = if show_index {
        format!("{:>3}. ", idx + 1)
    } else {
        String::new()
    };
    let dur = format!("{:>7}", t.duration_str());
    let mut spans = vec![
        Span::styled(
            format!("{marker} "),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(heart.to_string(), Style::default().fg(Color::Red)),
        Span::raw(num),
        Span::styled(dur, Style::default().fg(Color::DarkGray)),
        Span::raw("  "),
        Span::styled(
            t.title.clone(),
            if current {
                Style::default().add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            },
        ),
    ];
    if !t.uploader.is_empty() {
        spans.push(Span::styled(
            format!("  — {}", t.uploader),
            Style::default().fg(Color::DarkGray),
        ));
    }
    Line::from(spans)
}

fn build_items(app: &App) -> Vec<ListItem<'static>> {
    match app.view {
        View::Search => {
            if app.search_results.is_empty() {
                vec![ListItem::new(Line::from(Span::styled(
                    "No results yet. Press / and type a query.",
                    Style::default().fg(Color::DarkGray),
                )))]
            } else {
                app.search_results
                    .iter()
                    .enumerate()
                    .map(|(i, t)| ListItem::new(track_line(app, t, i, false)))
                    .collect()
            }
        }
        View::Queue => {
            if app.queue.is_empty() {
                vec![ListItem::new(
                    "Queue is empty — press a on a track to add it.",
                )]
            } else {
                app.queue
                    .iter()
                    .enumerate()
                    .map(|(i, t)| ListItem::new(track_line(app, t, i, true)))
                    .collect()
            }
        }
        View::Favorites => {
            if app.library.favorites.is_empty() {
                vec![ListItem::new("No favorites yet — press f on a track.")]
            } else {
                app.library
                    .favorites
                    .iter()
                    .enumerate()
                    .map(|(i, t)| ListItem::new(track_line(app, t, i, false)))
                    .collect()
            }
        }
        View::History => {
            if app.library.history.is_empty() {
                vec![ListItem::new("History is empty.")]
            } else {
                app.library
                    .history
                    .iter()
                    .enumerate()
                    .map(|(i, t)| ListItem::new(track_line(app, t, i, false)))
                    .collect()
            }
        }
        View::Playlists => {
            if app.library.playlists.is_empty() {
                vec![ListItem::new("No local playlists. Press c to create one.")]
            } else {
                app.library
                    .playlists
                    .iter()
                    .map(|p| {
                        ListItem::new(Line::from(vec![
                            Span::styled(format!("{} ", "♪"), Style::default().fg(Color::Cyan)),
                            Span::raw(p.name.clone()),
                            Span::styled(
                                format!("  ({} tracks)", p.tracks.len()),
                                Style::default().fg(Color::DarkGray),
                            ),
                        ]))
                    })
                    .collect()
            }
        }
        View::PlaylistTracks => {
            let tracks: Vec<Track> = app
                .selected_playlist
                .and_then(|i| app.library.playlists.get(i))
                .map(|p| p.tracks.clone())
                .unwrap_or_default();
            if tracks.is_empty() {
                vec![ListItem::new(
                    "Playlist is empty. Press A on a track elsewhere to add it.",
                )]
            } else {
                tracks
                    .iter()
                    .enumerate()
                    .map(|(i, t)| ListItem::new(track_line(app, t, i, false)))
                    .collect()
            }
        }
        View::Browsers => app
            .browsers
            .iter()
            .map(|b| {
                let active = b.spec == app.config.browser
                    || (b.spec.is_none() && app.config.browser.is_none());
                let mark = if active { "●" } else { "○" };
                ListItem::new(Line::from(vec![
                    Span::styled(format!("{mark} "), Style::default().fg(Color::Cyan)),
                    Span::raw(b.label.clone()),
                    Span::styled(
                        format!("  [{}]", b.spec.clone().unwrap_or_else(|| "none".into())),
                        Style::default().fg(Color::DarkGray),
                    ),
                ]))
            })
            .collect(),
    }
}

fn list_title(app: &App) -> String {
    match app.view {
        View::Search => format!(" Search — {} ", app.search_label),
        View::Queue => format!(" Queue ({}) ", app.queue.len()),
        View::Favorites => format!(" Favorites ({}) ", app.library.favorites.len()),
        View::Playlists => format!(" Playlists ({}) ", app.library.playlists.len()),
        View::PlaylistTracks => {
            let name = app
                .selected_playlist
                .and_then(|i| app.library.playlists.get(i))
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Playlist".into());
            format!(" Playlist: {name} ")
        }
        View::History => format!(" History ({}) ", app.library.history.len()),
        View::Browsers => " Browser for cookies (Enter saves) ".to_string(),
    }
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(area);
    let title = Paragraph::new(Line::from(vec![
        Span::styled(
            "♪ yt-music",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!("   {}", app.view.title())),
    ]))
    .block(Block::default().borders(Borders::ALL));
    f.render_widget(title, chunks[0]);

    let browser = app
        .config
        .browser
        .clone()
        .unwrap_or_else(|| "public only".into());
    let info = format!(
        "vol {} · shuffle {} · repeat {} · {}",
        app.config.volume,
        if app.config.shuffle { "on" } else { "off" },
        app.config.repeat,
        browser
    );
    let right = Paragraph::new(info)
        .alignment(Alignment::Right)
        .block(Block::default().borders(Borders::ALL));
    f.render_widget(right, chunks[1]);
}

fn draw_now_playing(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(3)])
        .split(area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Now playing ");
    let Some(track) = app.current_track() else {
        let p = Paragraph::new("Nothing playing.\n\nPress / to search, then Enter on a track.")
            .block(block)
            .wrap(Wrap { trim: true });
        f.render_widget(p, chunks[0]);
        f.render_widget(
            Paragraph::new("").block(Block::default().borders(Borders::ALL)),
            chunks[1],
        );
        return;
    };
    let paused = app.playback.as_ref().map(|p| p.paused).unwrap_or(false);
    let muted = app.playback.as_ref().map(|p| p.muted).unwrap_or(false);
    let (pos_s, dur_s) = match &app.playback {
        Some(p) if p.duration_secs > 0.0 => (fmt_clock(p.pos_secs), fmt_clock(p.duration_secs)),
        _ => ("0:00".into(), track.duration_str()),
    };
    let qpos = app
        .current_index
        .map(|i| format!("{} / {}", i + 1, app.queue.len()))
        .unwrap_or_else(|| "-".into());
    let state_line = if !app.is_playing {
        "⏹ Stopped".to_string()
    } else if paused {
        "⏸ Paused".to_string()
    } else {
        "▶ Playing".to_string()
    };
    let vol = app
        .playback
        .as_ref()
        .map(|p| p.volume)
        .unwrap_or(app.config.volume);
    let text = Text::from(vec![
        Line::from(Span::styled(
            track.title.clone(),
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(format!("— {}", track.uploader)),
        Line::from(""),
        Line::from(format!(
            "{state_line}   vol {} {}",
            vol,
            if muted { "(muted)" } else { "" }
        )),
        Line::from(format!("{pos_s} / {dur_s}    queue {qpos}")),
    ]);
    let p = Paragraph::new(text).block(block).wrap(Wrap { trim: true });
    f.render_widget(p, chunks[0]);

    let percent = match &app.playback {
        Some(pb) if pb.duration_secs > 0.0 => {
            ((pb.pos_secs / pb.duration_secs) * 100.0).clamp(0.0, 100.0) as u16
        }
        _ => 0,
    };
    let gauge = Gauge::default()
        .block(Block::default().borders(Borders::ALL).title(" Progress "))
        .gauge_style(Style::default().fg(Color::Cyan))
        .percent(percent);
    f.render_widget(gauge, chunks[1]);
}

fn draw_lyrics(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Lyrics (LRCLIB) ");
    let pos = app.playback.as_ref().map(|p| p.pos_secs).unwrap_or(0.0);
    let (lines, current): (Vec<Line<'static>>, Option<usize>) = match &app.lyrics_state {
        LyricsState::Idle => (
            vec![Line::from("Press l on a playing/selected track.")],
            None,
        ),
        LyricsState::Loading => (vec![Line::from("Fetching lyrics...")], None),
        LyricsState::Error(e) => (
            vec![Line::from(Span::styled(
                e.clone(),
                Style::default().fg(Color::Red),
            ))],
            None,
        ),
        LyricsState::Loaded(l) => {
            if let Some(synced) = &l.synced {
                let parsed = parse_lrc(synced);
                let cur = current_lrc_line(&parsed, pos);
                let height = area.height.saturating_sub(2) as usize;
                let start = cur.map(|c| c.saturating_sub(2)).unwrap_or(0);
                let visible: Vec<Line<'static>> = parsed
                    .iter()
                    .skip(start)
                    .take(height.max(1))
                    .enumerate()
                    .map(|(off, (_, text))| {
                        let is_cur = cur.map(|c| start + off == c).unwrap_or(false);
                        let style = if is_cur {
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default()
                        };
                        Line::from(Span::styled(text.clone(), style))
                    })
                    .collect();
                (visible, cur)
            } else if let Some(plain) = &l.plain {
                (
                    plain
                        .lines()
                        .map(|s| Line::from(s.to_string()))
                        .collect::<Vec<_>>(),
                    None,
                )
            } else {
                (vec![Line::from("No lyrics.")], None)
            }
        }
    };
    let _ = current;
    let p = Paragraph::new(Text::from(lines))
        .block(block)
        .wrap(Wrap { trim: false });
    f.render_widget(p, area);
}

const HELP: &str = "\
Navigation
  ↑/↓ or k/j .......... move          PgUp/PgDn ....... move by 10
  Tab / Shift+Tab ..... switch view   1-5 ............. Search/Queue/Favorites/Playlists/History
  / ................... search        Enter ........... play selected / open item
  Esc ................. back / close overlay

Playback
  Space ............... pause/resume (or play)    n / p .......... next / previous
  + / - ............... volume                    m .............. mute
  < / > or ←/→ ........ seek ∓10s                 s .............. stop
  S ................... toggle shuffle            r .............. repeat off→all→one

Library
  a ................... add to queue              x .............. remove from queue (Queue view)
  f ................... toggle favorite           A .............. add to playlist (name prompt)
  c ................... new playlist (Playlists)  d .............. delete (playlist/fav/history)
  D ................... delete playlist           L .............. load Liked Videos (needs browser cookies)
  P ................... load your YouTube playlists
  b ................... browser for cookies       l .............. lyrics (LRCLIB)

  ? ...... this help            q / Ctrl+C ...... quit";

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    let first = if let Some(kind) = &app.prompt {
        let label = match kind {
            PromptKind::Search => "Search: ",
            PromptKind::NewPlaylist => "New playlist name: ",
            PromptKind::AddToPlaylist(_) => "Playlist name (Enter adds): ",
            PromptKind::AddUrl => "Paste YouTube song/playlist URL: ",
        };
        let mut shown = String::new();
        for (i, ch) in app.prompt_text.chars().enumerate() {
            if i == app.prompt_cursor {
                shown.push('▌');
            }
            shown.push(ch);
        }
        if app.prompt_cursor >= app.prompt_text.chars().count() {
            shown.push('▌');
        }
        Line::from(vec![
            Span::styled(
                label,
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(shown),
        ])
    } else {
        Line::from(app.status.clone())
    };
    let hint =
        "  / search · Enter play · space pause · n/p next/prev · Tab views · ? help · q quit";
    let text = Text::from(vec![
        first,
        Line::from(Span::styled(hint, Style::default().fg(Color::DarkGray))),
    ]);
    let p = Paragraph::new(text).block(Block::default().borders(Borders::ALL).title(" Status "));
    f.render_widget(p, area);
}

pub fn draw(f: &mut Frame, app: &App) {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(4),
        ])
        .split(f.area());

    draw_header(f, app, vertical[0]);

    if app.show_help {
        let p = Paragraph::new(HELP)
            .block(Block::default().borders(Borders::ALL).title(" Help "))
            .wrap(Wrap { trim: false });
        f.render_widget(p, vertical[1]);
    } else {
        let horizontal = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
            .split(vertical[1]);

        let items = build_items(app);
        let mut state = ListState::default();
        if !items.is_empty() {
            state.select(Some(app.selected.min(items.len() - 1)));
        }
        let list = List::new(items)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(list_title(app)),
            )
            .highlight_style(
                Style::default()
                    .bg(Color::DarkGray)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("▸ ");
        f.render_stateful_widget(list, horizontal[0], &mut state);

        if app.show_lyrics {
            draw_lyrics(f, app, horizontal[1]);
        } else {
            draw_now_playing(f, app, horizontal[1]);
        }
    }

    draw_footer(f, app, vertical[2]);
}
