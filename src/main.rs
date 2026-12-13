mod app;
mod config;
#[cfg(feature = "gui")]
mod gui;
mod music;
mod player;
mod tui;
mod types;

use anyhow::Result;
use crossterm::event::{self, Event};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::ExecutableCommand;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io::stdout;
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;

use app::App;
use player::Player;
use tui::draw;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn print_usage() {
    println!("yt-music {VERSION} — YouTube Music player (GUI + TUI)\n");
    println!("USAGE:");
    println!("  yt-music                  start the GUI (fallback: TUI without a display)");
    println!("  yt-music gui              start the GUI");
    println!("  yt-music tui              start the terminal TUI");
    println!("  yt-music search <query>   search and print results");
    println!("  yt-music play <query|URL> search first hit (or URL) and play via mpv");
    println!("  yt-music --help           this help");
    println!("  yt-music --version        version\n");
    println!("ENV:");
    println!(
        "  YT_MUSIC_BROWSER=<spec>   yt-dlp cookies-from-browser spec, e.g. chrome, brave, firefox"
    );
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rt = Runtime::new()?;
    match args.first().map(|s| s.as_str()) {
        Some("--help" | "-h" | "help") => {
            print_usage();
            Ok(())
        }
        Some("--version" | "-v" | "version") => {
            println!("yt-music {VERSION}");
            Ok(())
        }
        Some("search") => rt.block_on(cli_search(&args[1..].join(" "))),
        Some("play") => rt.block_on(cli_play(&args[1..].join(" "))),
        Some("tui" | "--tui") => rt.block_on(run_tui()),
        Some("gui" | "--gui") => launch_gui(),
        _ => launch_default(&rt),
    }
}

fn has_display() -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|k| std::env::var(k).map(|v| !v.is_empty()).unwrap_or(false))
}

fn launch_default(rt: &Runtime) -> Result<()> {
    #[cfg(feature = "gui")]
    {
        if has_display() {
            return match gui::run(config::Config::load(), config::load_library()) {
                Ok(()) => Ok(()),
                Err(e) => {
                    eprintln!("yt-music: GUI failed to start ({e:#}); falling back to TUI.");
                    rt.block_on(run_tui())
                }
            };
        }
    }
    rt.block_on(run_tui())
}

fn launch_gui() -> Result<()> {
    #[cfg(feature = "gui")]
    {
        gui::run(config::Config::load(), config::load_library())
    }
    #[cfg(not(feature = "gui"))]
    {
        anyhow::bail!(
            "this build has no GUI (built with --no-default-features); use `yt-music tui`"
        )
    }
}

fn require_query(q: &str) -> Result<()> {
    if q.trim().is_empty() {
        anyhow::bail!("missing query, e.g.: yt-music search daft punk");
    }
    Ok(())
}

async fn cli_search(query: &str) -> Result<()> {
    require_query(query)?;
    let cfg = config::Config::load();
    let tracks = music::search(query, cfg.browser.as_deref(), 15).await?;
    if tracks.is_empty() {
        println!("No results.");
        return Ok(());
    }
    for (i, t) in tracks.iter().enumerate() {
        println!(
            "{}. {} — {}  [{}]",
            i + 1,
            t.title,
            t.uploader,
            t.duration_str()
        );
        println!("   {}", t.url);
    }
    Ok(())
}

async fn cli_play(query: &str) -> Result<()> {
    require_query(query)?;
    let cfg = config::Config::load();
    let player = Player::new().await?;
    let url = if query.starts_with("http://") || query.starts_with("https://") {
        query.to_string()
    } else {
        let tracks = music::search(query, cfg.browser.as_deref(), 1).await?;
        let first = tracks
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("No results for: {query}"))?;
        eprintln!("Playing: {} — {}", first.title, first.uploader);
        first.url
    };
    player
        .play_url(&url, cfg.browser.as_deref(), cfg.volume)
        .await?;
    eprintln!("Press Ctrl+C to stop.");
    player.wait_exit().await;
    Ok(())
}

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = stdout().execute(LeaveAlternateScreen);
}

async fn run_tui() -> Result<()> {
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        original_hook(info);
    }));

    stdout().execute(EnterAlternateScreen)?;
    enable_raw_mode()?;

    let backend = CrosstermBackend::new(stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.hide_cursor()?;

    let cfg = config::Config::load();
    let library = config::load_library();
    let player = Player::new().await?;
    let mut app = App::new(cfg, library, player);

    let tick_rate = Duration::from_millis(250);
    let mut last_tick = Instant::now();
    let mut result: Result<()> = Ok(());

    loop {
        if let Err(e) = terminal.draw(|f| draw(f, &app)) {
            result = Err(e.into());
            break;
        }

        let timeout = tick_rate.saturating_sub(last_tick.elapsed());
        match crossterm::event::poll(timeout) {
            Ok(true) => match event::read() {
                Ok(Event::Key(key)) => match app.on_key(key).await {
                    Ok(app::Action::Quit) => break,
                    Ok(app::Action::Continue) => {}
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                },
                Ok(_) => {}
                Err(e) => {
                    result = Err(e.into());
                    break;
                }
            },
            Ok(false) => {}
            Err(e) => {
                result = Err(e.into());
                break;
            }
        }

        if last_tick.elapsed() >= tick_rate {
            if let Err(e) = app.on_tick().await {
                result = Err(e);
                break;
            }
            last_tick = Instant::now();
        }
    }

    let _ = app.player.stop().await;
    restore_terminal();
    terminal.show_cursor()?;

    result
}
