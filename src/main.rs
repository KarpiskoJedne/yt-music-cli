mod app;
mod config;
#[cfg(feature = "gui")]
mod gui;
mod music;
mod player;
mod tui;
mod types;
mod youtube;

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
    println!("  yt-music yt-create <name> create a private YouTube playlist (needs browser cookies)");
    println!("  yt-music yt-list          list your YouTube playlists");
    println!("  yt-music yt-sync <name>   create/update the YouTube playlist from a local playlist");
    println!("  yt-music yt-signin        sign in to YouTube with OAuth (device flow)");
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
        Some("yt-create") => rt.block_on(cli_yt_create(&args[1..].join(" "))),
        Some("yt-list") => rt.block_on(cli_yt_list()),
        Some("yt-signin") => rt.block_on(cli_yt_signin()),
        Some("yt-sync") => rt.block_on(cli_yt_sync(&args[1..].join(" "))),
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
    let track = if query.starts_with("http://") || query.starts_with("https://") {
        let tracks = music::load_playlist(query, cfg.browser.as_deref()).await?;
        tracks
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("No playable track at this URL"))?
    } else {
        let tracks = music::search(query, cfg.browser.as_deref(), 1).await?;
        tracks
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("No results for: {query}"))?
    };
    eprintln!("Downloading: {} — {}", track.title, track.uploader);
    let cache = config::cache_dir();
    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let t2 = track.clone();
    let cache2 = cache.clone();
    let browser = cfg.browser.clone();
    let handle = tokio::spawn(async move {
        music::download_track(&t2, &cache2, browser.as_deref(), tx).await;
    });
    let mut path_opt = None;
    while let Some(ev) = rx.recv().await {
        match ev {
            music::DownloadEvent::Progress { pct, .. } => eprint!("\rDownloaded {pct}%   "),
            music::DownloadEvent::Done { result: Ok(path), .. } => {
                path_opt = Some(path);
                break;
            }
            music::DownloadEvent::Done { result: Err(e), .. } => anyhow::bail!("{e}"),
        }
    }
    let _ = handle.await;
    let path = path_opt.ok_or_else(|| anyhow::anyhow!("Download did not produce a file"))?;
    eprintln!("\nPlaying: {} — {}", track.title, track.uploader);
    player.play_file(&path, cfg.volume, "off").await?;
    eprintln!("Press Ctrl+C to stop.");
    player.wait_exit().await;
    Ok(())
}

async fn yt_browser_spec() -> Result<String> {
    let cfg = config::Config::load();
    cfg.browser
        .clone()
        .ok_or_else(|| anyhow::anyhow!("No browser cookie source configured. Run the GUI once and allow cookies (or set YT_MUSIC_BROWSER)."))
}

async fn cli_yt_create(title: &str) -> Result<()> {
    require_query(title)?;
    let spec = yt_browser_spec().await?;
    let id = youtube::create_playlist(&spec, title.trim()).await?;
    println!("Created YouTube playlist: {title}\nPlaylist ID: {id}");
    Ok(())
}

async fn cli_yt_signin() -> Result<()> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let handle = tokio::spawn(youtube::sign_in_oauth_stream(tx));
    while let Some(line) = rx.recv().await {
        println!("{line}");
    }
    match handle.await {
        Ok(Ok(())) => {
            println!("Signed in to YouTube.");
            Ok(())
        }
        Ok(Err(e)) => Err(e),
        Err(e) => Err(anyhow::anyhow!("{e}")),
    }
}

async fn cli_yt_list() -> Result<()> {
    let spec = yt_browser_spec().await?;
    let pls = youtube::list_playlists(&spec).await?;
    if pls.is_empty() {
        println!("No YouTube playlists found.");
    }
    for (id, title) in pls {
        println!("{title}  [{id}]");
    }
    Ok(())
}

async fn cli_yt_sync(name: &str) -> Result<()> {
    require_query(name)?;
    let spec = yt_browser_spec().await?;
    let lib = config::load_library();
    let name = name.trim();
    let pl = lib
        .playlists
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| anyhow::anyhow!("Local playlist '{name}' not found"))?;
    let msg = youtube::sync_local_to_youtube(&spec, &pl.name, &pl.tracks).await?;
    println!("{msg}");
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
