use crate::app::{App, LyricsState, View};
use crate::config::{detect_browsers, BrowserOption, Config};
use crate::music::{current_lrc_line, parse_lrc};
use crate::player::Player;
use crate::types::{fmt_clock, Library, Track};
use anyhow::Result;
use eframe::egui;
use egui::{Align, Color32, FontId, Layout, RichText, Slider, Ui};
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const ACCENT: Color32 = Color32::from_rgb(255, 77, 79);
const ACCENT_DARK: Color32 = Color32::from_rgb(46, 24, 30);
const ACCENT_LIGHT: Color32 = Color32::from_rgb(255, 122, 124);
const BG: Color32 = Color32::from_rgb(13, 13, 17);
const PANEL: Color32 = Color32::from_rgb(20, 20, 26);
const PANEL_LIGHT: Color32 = Color32::from_rgb(30, 30, 38);
const PANEL_HOVER: Color32 = Color32::from_rgb(40, 40, 50);
const BORDER: Color32 = Color32::from_rgb(38, 38, 52);
const TEXT: Color32 = Color32::from_rgb(235, 235, 242);
const TEXT_DIM: Color32 = Color32::from_rgb(158, 158, 172);
const GREEN: Color32 = Color32::from_rgb(74, 222, 128);

const SVG_SEARCH: &str = include_str!("../assets/icons/search.svg");
const SVG_LIST: &str = include_str!("../assets/icons/list.svg");
const SVG_HEART: &str = include_str!("../assets/icons/heart.svg");
const SVG_MUSIC: &str = include_str!("../assets/icons/music.svg");
const SVG_HISTORY: &str = include_str!("../assets/icons/history.svg");
const SVG_PLAY: &str = include_str!("../assets/icons/play.svg");
const SVG_PAUSE: &str = include_str!("../assets/icons/pause.svg");
const SVG_PREV: &str = include_str!("../assets/icons/prev.svg");
const SVG_NEXT: &str = include_str!("../assets/icons/next.svg");
const SVG_SHUFFLE: &str = include_str!("../assets/icons/shuffle.svg");
const SVG_REPEAT: &str = include_str!("../assets/icons/repeat.svg");
const SVG_VOLUME: &str = include_str!("../assets/icons/volume.svg");
const SVG_MIC: &str = include_str!("../assets/icons/mic.svg");
const SVG_SETTINGS: &str = include_str!("../assets/icons/settings.svg");
const SVG_COOKIE: &str = include_str!("../assets/icons/cookie.svg");
const SVG_CHEVRON_LEFT: &str = include_str!("../assets/icons/chevron-left.svg");
const SVG_PLUS: &str = include_str!("../assets/icons/plus.svg");
const SVG_X: &str = include_str!("../assets/icons/x.svg");
const SVG_CHECK: &str = include_str!("../assets/icons/check.svg");
const SVG_LOGO: &str = include_str!("../assets/icons/logo.svg");
const SVG_HERO: &str = include_str!("../assets/banners/hero.svg");
const SVG_EMPTY: &str = include_str!("../assets/banners/empty.svg");

fn rasterize_svg(svg: &str, out_w: u32, out_h: u32, color: Option<Color32>) -> egui::ColorImage {
    let src = match color {
        Some(c) => svg.replace(
            "currentColor",
            &format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b()),
        ),
        None => svg.to_string(),
    };
    let tree = usvg::Tree::from_str(&src, &usvg::Options::default()).expect("invalid SVG asset");
    let mut pixmap = tiny_skia::Pixmap::new(out_w, out_h).expect("pixmap");
    let tree_size = tree.size();
    let scale = (out_w as f32 / tree_size.width()).min(out_h as f32 / tree_size.height());
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let pixels = pixmap
        .data()
        .chunks_exact(4)
        .map(|px| Color32::from_rgba_premultiplied(px[0], px[1], px[2], px[3]))
        .collect();
    egui::ColorImage {
        size: [out_w as usize, out_h as usize],
        pixels,
    }
}

fn sized_image(tex: &egui::TextureHandle, display: f32) -> egui::Image<'static> {
    egui::Image::new(egui::load::SizedTexture::new(
        tex.id(),
        egui::vec2(display, display),
    ))
}

fn sized_image_wh(tex: &egui::TextureHandle, w: f32, h: f32) -> egui::Image<'static> {
    egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(w, h)))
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
    for i in (1..v.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let j = (seed % ((i + 1) as u64)) as usize;
        v.swap(i, j);
    }
}

fn palette_for(track: &Track) -> Color32 {
    const PALETTE: [(u8, u8, u8); 7] = [
        (255, 77, 79),
        (139, 92, 246),
        (59, 130, 246),
        (16, 185, 129),
        (245, 158, 11),
        (236, 72, 153),
        (20, 184, 166),
    ];
    let sum: usize = track.id.bytes().map(|b| b as usize).sum::<usize>()
        + track.title.bytes().map(|b| b as usize).sum::<usize>();
    let (r, g, b) = PALETTE[sum % PALETTE.len()];
    Color32::from_rgb(r, g, b)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Modern artwork tile: solid palette color, gloss highlight on top,
/// soft shade at the bottom and a music glyph in the middle.
fn draw_art_tile(ui: &mut Ui, size: f32, base: Color32, tex: &egui::TextureHandle) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let radius = size * 0.28;
    let painter = ui.painter();
    painter.rect_filled(rect, radius, base);
    let gloss_h = size * 0.48;
    painter.rect_filled(
        egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + gloss_h)),
        egui::Rounding {
            nw: radius,
            ne: radius,
            sw: 0.0,
            se: 0.0,
        },
        lerp_color(base, Color32::WHITE, 0.28),
    );
    let shade_top = rect.bottom() - size * 0.34;
    painter.rect_filled(
        egui::Rect::from_min_max(egui::pos2(rect.left(), shade_top), rect.max),
        egui::Rounding {
            nw: 0.0,
            ne: 0.0,
            sw: radius,
            se: radius,
        },
        lerp_color(base, Color32::BLACK, 0.22),
    );
    painter.image(
        tex.id(),
        rect.shrink(size * 0.24),
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

fn draw_eq_bars(ui: &mut Ui, playing: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 16.0), egui::Sense::hover());
    let t = ui.ctx().input(|i| i.time) as f32;
    for k in 0..3 {
        let h = if playing {
            5.0 + 9.0 * (0.5 + 0.5 * (t * 5.0 + k as f32 * 1.9).sin())
        } else {
            5.0
        };
        let x = rect.left() + k as f32 * 7.0;
        ui.painter().rect_filled(
            egui::Rect::from_min_size(egui::pos2(x, rect.bottom() - h), egui::vec2(4.0, h)),
            2.0,
            GREEN,
        );
    }
}

fn ghost_button(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Button::new(text).fill(PANEL_LIGHT))
}

fn accent_button(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Button::new(text).fill(ACCENT))
}

pub struct GuiApp {
    #[allow(dead_code)]
    rt: tokio::runtime::Runtime,
    handle: tokio::runtime::Handle,
    app: App,
    search_text: String,
    detected_browsers: Vec<BrowserOption>,
    show_settings: bool,
    show_help: bool,
    show_new_playlist: bool,
    show_add_to_playlist: bool,
    new_playlist_text: String,
    pending_track: Option<Track>,
    last_poll: Instant,
    seek_drag: Option<f64>,
    lyrics_scrolled_for: Option<String>,
    hero_rect: Option<egui::Rect>,
    show_yt_create: bool,
    show_yt_chooser: bool,
    show_yt_signin: bool,
    yt_create_text: String,
    tex_cache: HashMap<String, egui::TextureHandle>,
    note_tex: egui::TextureHandle,
    logo_tex: egui::TextureHandle,
    cookie_tex: egui::TextureHandle,
    banner_tex: Option<egui::TextureHandle>,
    empty_tex: Option<egui::TextureHandle>,
    url_text: String,
}

impl GuiApp {
    fn new(_cc: &eframe::CreationContext<'_>, config: Config, library: Library) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to create tokio runtime");
        let handle = rt.handle().clone();
        let player = handle
            .block_on(Player::new())
            .expect("failed to create player");
        let mut app = App::new(config, library, player);
        app.status = "Welcome to yt-music. Search for a song to start.".to_string();
        app.search_label = "Type a query above and press Enter".to_string();
        let ctx = _cc.egui_ctx.clone();
        let note_tex = ctx.load_texture(
            "icon-music",
            rasterize_svg(SVG_MUSIC, 96, 96, Some(Color32::WHITE)),
            egui::TextureOptions::LINEAR,
        );
        let logo_tex = ctx.load_texture(
            "app-logo",
            rasterize_svg(SVG_LOGO, 256, 256, None),
            egui::TextureOptions::LINEAR,
        );
        let cookie_tex = ctx.load_texture(
            "icon-cookie",
            rasterize_svg(SVG_COOKIE, 128, 128, Some(Color32::from_rgb(227, 169, 62))),
            egui::TextureOptions::LINEAR,
        );
        let detected_browsers = detect_browsers();
        Self {
            rt,
            handle,
            app,
            search_text: String::new(),
            detected_browsers,
            show_settings: false,
            show_help: false,
            show_new_playlist: false,
            show_add_to_playlist: false,
            new_playlist_text: String::new(),
            pending_track: None,
            last_poll: Instant::now(),
            seek_drag: None,
            lyrics_scrolled_for: None,
            hero_rect: None,
            show_yt_create: false,
            show_yt_chooser: false,
            show_yt_signin: false,
            yt_create_text: String::new(),
            tex_cache: HashMap::new(),
            note_tex,
            logo_tex,
            cookie_tex,
            banner_tex: None,
            empty_tex: None,
            url_text: String::new(),
        }
    }

    fn needs_consent(&self) -> bool {
        !self.app.config.cookies_decided && self.detected_browsers.iter().any(|b| b.spec.is_some())
    }

    fn choose_browser(&mut self, spec: Option<String>, label: &str) {
        self.app.config.browser = spec;
        self.app.config.cookies_decided = true;
        let _ = self.app.config.save();
        self.app.status = format!("Browser cookies: {label}");
    }

    fn submit_search(&mut self) {
        let q = self.search_text.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.app.set_view(View::Search);
        let h = self.handle.clone();
        let _g = h.enter();
        self.app.start_search(q);
    }

    fn play_at(&mut self, view: View, idx: usize) {
        self.app.view = view;
        self.app.selected = idx;
        let h = self.handle.clone();
        h.block_on(self.app.play_selected());
        self.seek_drag = None;
        self.lyrics_scrolled_for = None;
    }

    fn spawn_cmd<F>(&self, fut: F)
    where
        F: std::future::Future<Output = Result<()>> + Send + 'static,
    {
        self.handle.spawn(async move {
            let _ = fut.await;
        });
    }

    fn toggle_pause(&mut self) {
        let p = self.app.player.clone();
        let h = self.handle.clone();
        let running = h.block_on(async move { p.is_running().await });
        if running {
            let p = self.app.player.clone();
            self.spawn_cmd(async move { p.toggle_pause().await });
        } else if self.app.selected_track().is_some() {
            let view = self.app.view;
            let idx = self.app.selected;
            self.play_at(view, idx);
        }
    }

    fn ensure_lyrics_current_or_selected(&mut self) {
        if let Some(t) = self
            .app
            .current_track()
            .or_else(|| self.app.selected_track())
        {
            let h = self.handle.clone();
            let _g = h.enter();
            self.app.ensure_lyrics(&t);
        }
    }

    fn toggle_lyrics(&mut self) {
        self.app.show_lyrics = !self.app.show_lyrics;
        if self.app.show_lyrics {
            self.ensure_lyrics_current_or_selected();
            if self.app.current_track().is_none() && self.app.selected_track().is_none() {
                self.app.lyrics_state = LyricsState::Error("Play or select a track first".into());
            }
        }
    }

    fn poll(&mut self) {
        let h = self.handle.clone();
        h.block_on(self.app.poll_channels());
        if self.last_poll.elapsed() >= Duration::from_millis(500) {
            self.last_poll = Instant::now();
            let h = self.handle.clone();
            h.block_on(self.app.refresh_playback());
        }
        self.app.clamp_selected();
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let pressed = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::N),
                i.key_pressed(egui::Key::P),
                i.key_pressed(egui::Key::L),
                i.key_pressed(egui::Key::F),
            )
        });
        if pressed.0 {
            self.toggle_pause();
        }
        if pressed.1 && self.app.is_playing {
            let h = self.handle.clone();
                        h.block_on(self.app.next_track());
        }
        if pressed.2 && self.app.is_playing {
            let h = self.handle.clone();
                        h.block_on(self.app.prev_track());
        }
        if pressed.3 {
            self.toggle_lyrics();
        }
        if pressed.4 {
            if let Some(t) = self.app.selected_track() {
                self.app.library.toggle_favorite(&t);
                self.app.save_lib();
            }
        }
    }

    fn icon_texture(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        svg: &str,
        color: Color32,
    ) -> egui::TextureHandle {
        let cache_key = format!(
            "{key}-{:02x}{:02x}{:02x}",
            color.r(),
            color.g(),
            color.b()
        );
        if let Some(t) = self.tex_cache.get(&cache_key) {
            return t.clone();
        }
        let tex = ctx.load_texture(
            format!("icon-{cache_key}"),
            rasterize_svg(svg, 72, 72, Some(color)),
            egui::TextureOptions::LINEAR,
        );
        self.tex_cache.insert(cache_key, tex.clone());
        tex
    }

    fn icon_image(&mut self, ui: &mut Ui, key: &str, svg: &str, color: Color32, display: f32) {
        let ctx = ui.ctx().clone();
        let tex = self.icon_texture(&ctx, key, svg, color);
        ui.add(sized_image(&tex, display));
    }

    fn icon_button(
        &mut self,
        ui: &mut Ui,
        key: &str,
        svg: &str,
        color: Color32,
        fill: Color32,
        display: f32,
        pad_x: f32,
    ) -> bool {
        let resp = egui::Frame::none()
            .fill(fill)
            .rounding(egui::Rounding::same(999.0))
            .inner_margin(egui::Margin::symmetric(pad_x, 7.0))
            .show(ui, |ui| {
                let ctx = ui.ctx().clone();
                let tex = self.icon_texture(&ctx, key, svg, color);
                ui.add(sized_image(&tex, display));
            });
        let rect = resp.response.rect;
        ui.put(rect, egui::Button::new("").frame(false).min_size(rect.size()))
            .clicked()
    }

    fn icon_text_button(
        &mut self,
        ui: &mut Ui,
        key: &str,
        svg: &str,
        icon_color: Color32,
        label: &str,
        fill: Color32,
        text_color: Color32,
    ) -> bool {
        let resp = egui::Frame::none()
            .fill(fill)
            .rounding(egui::Rounding::same(999.0))
            .inner_margin(egui::Margin::symmetric(13.0, 6.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let ctx = ui.ctx().clone();
                    let tex = self.icon_texture(&ctx, key, svg, icon_color);
                    ui.add(sized_image(&tex, 14.0));
                    ui.add_space(2.0);
                    ui.label(RichText::new(label).size(13.5).color(text_color));
                });
            });
        let rect = resp.response.rect;
        ui.put(rect, egui::Button::new("").frame(false).min_size(rect.size()))
            .clicked()
    }

    fn with_rt<F: FnOnce(&mut App)>(&mut self, f: F) {
        let h = self.handle.clone();
        let _g = h.enter();
        f(&mut self.app);
    }

    fn draw_consent_card(&mut self, ui: &mut Ui) {
        if !self.needs_consent() {
            return;
        }
        let browsers: Vec<BrowserOption> = self
            .detected_browsers
            .iter()
            .filter(|b| b.spec.is_some())
            .cloned()
            .collect();
        egui::Frame::none()
            .fill(PANEL_LIGHT)
            .rounding(egui::Rounding::same(16.0))
            .inner_margin(egui::Margin::same(18.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(sized_image(&self.cookie_tex, 46.0));
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Browser cookies — your choice").strong().size(16.0).color(TEXT));
                        ui.label(
                            RichText::new(
                                "yt-music can automatically use cookies from your browser (via yt-dlp, locally on this computer) \
                                 for Liked Videos and your private playlists. Public playback works without them. \
                                 Nothing is uploaded anywhere. You can change this anytime in Settings.",
                            )
                            .color(TEXT_DIM)
                            .size(13.0),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    for b in &browsers {
                        let short = b.label.split('(').next().unwrap_or(&b.label).trim().to_string();
                        if accent_button(ui, RichText::new(format!("Allow {short} cookies")).strong().color(Color32::WHITE)).clicked() {
                            self.choose_browser(b.spec.clone(), &b.label.clone());
                        }
                    }
                    if ghost_button(ui, RichText::new("Continue without cookies").color(TEXT)).clicked() {
                        self.choose_browser(None, "public only");
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new("Tip: close the selected browser before loading private playlists (Chromium locks its cookie database).").color(TEXT_DIM).size(12.0));
            });
        ui.add_space(14.0);
    }

    fn draw_sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("sidebar")
            .resizable(true)
            .default_width(216.0)
            .frame(
                egui::Frame::none()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(14.0, 16.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.label(RichText::new("LIBRARY").color(TEXT_DIM).size(11.0).strong());
                ui.add_space(8.0);
                let nav: [(View, &str, &str, &str); 5] = [
                    (View::Search, "search", SVG_SEARCH, "Search"),
                    (View::Queue, "list", SVG_LIST, "Queue"),
                    (View::Favorites, "heart", SVG_HEART, "Favorites"),
                    (View::Playlists, "music", SVG_MUSIC, "Playlists"),
                    (View::History, "history", SVG_HISTORY, "History"),
                ];
                for (view, icon_key, icon_svg, label) in nav {
                    let count = match view {
                        View::Search => self.app.search_results.len(),
                        View::Queue => self.app.queue.len(),
                        View::Favorites => self.app.library.favorites.len(),
                        View::Playlists => self.app.library.playlists.len(),
                        View::History => self.app.library.history.len(),
                        _ => 0,
                    };
                    let active = self.app.view == view
                        || (view == View::Playlists && self.app.view == View::PlaylistTracks);
                    let fill = if active { ACCENT } else { Color32::TRANSPARENT };
                    let icon_color = if active { Color32::WHITE } else { TEXT };
                    let resp = egui::Frame::none()
                        .fill(fill)
                        .rounding(egui::Rounding::same(999.0))
                        .inner_margin(egui::Margin::symmetric(12.0, 7.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let ctx = ui.ctx().clone();
                                let tex = self.icon_texture(&ctx, icon_key, icon_svg, icon_color);
                                ui.add(sized_image(&tex, 16.0));
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(label).size(14.5).strong().color(if active {
                                        Color32::WHITE
                                    } else {
                                        TEXT
                                    }),
                                );
                                if count > 0 {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(count.to_string()).size(12.0).color(
                                                if active { Color32::WHITE } else { TEXT_DIM },
                                            ),
                                        );
                                    });
                                }
                            });
                        });
                    let rect = resp.response.rect;
                    if ui
                        .put(rect, egui::Button::new("").frame(false).min_size(rect.size()))
                        .clicked()
                    {
                        self.app.set_view(view);
                    }
                }

                ui.add_space(18.0);
                ui.label(
                    RichText::new("YOUR PLAYLISTS")
                        .color(TEXT_DIM)
                        .size(11.0)
                        .strong(),
                );
                ui.add_space(6.0);
                let names: Vec<String> = self
                    .app
                    .library
                    .playlists
                    .iter()
                    .map(|p| p.name.clone())
                    .collect();
                let mut open_idx: Option<usize> = None;
                let mut delete_idx: Option<usize> = None;
                for (i, name) in names.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let active = self.app.view == View::PlaylistTracks
                            && self.app.selected_playlist == Some(i);
                        let fill = if active {
                            PANEL_HOVER
                        } else {
                            Color32::TRANSPARENT
                        };
                        let pl_resp = egui::Frame::none()
                            .fill(fill)
                            .rounding(egui::Rounding::same(999.0))
                            .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let ctx = ui.ctx().clone();
                                    let tex = self.icon_texture(
                                        &ctx,
                                        "music",
                                        SVG_MUSIC,
                                        if active { ACCENT_LIGHT } else { TEXT_DIM },
                                    );
                                    ui.add(sized_image(&tex, 14.0));
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(name.clone()).size(13.5).color(TEXT),
                                    );
                                });
                            });
                        let rect = pl_resp.response.rect;
                        if ui
                            .put(rect, egui::Button::new("").frame(false).min_size(rect.size()))
                            .clicked()
                        {
                            open_idx = Some(i);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.icon_button(ui, "x", SVG_X, TEXT_DIM, PANEL_LIGHT, 11.0, 6.0) {
                                delete_idx = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = delete_idx {
                    if i < self.app.library.playlists.len() {
                        let pl = self.app.library.playlists.remove(i);
                        if self.app.selected_playlist == Some(i) {
                            self.app.selected_playlist = None;
                            if self.app.view == View::PlaylistTracks {
                                self.app.set_view(View::Playlists);
                            }
                        }
                        self.app.save_lib();
                        self.app.status = format!("Deleted playlist \"{}\"", pl.name);
                        self.app.clamp_selected();
                    }
                }
                if let Some(i) = open_idx {
                    self.app.selected_playlist = Some(i);
                    self.app.set_view(View::PlaylistTracks);
                }
                if self.icon_text_button(ui, "plus", SVG_PLUS, TEXT, "New playlist", PANEL_LIGHT, TEXT) {
                    self.new_playlist_text.clear();
                    self.show_new_playlist = true;
                }

                ui.add_space(16.0);
                ui.separator();
                ui.add_space(8.0);
                ui.add_space(14.0);
                ui.label(RichText::new("YOUTUBE").color(TEXT_DIM).size(11.0).strong());
                ui.add_space(4.0);
                if self.icon_text_button(ui, "list", SVG_LIST, TEXT, "Your playlists", PANEL_LIGHT, TEXT) {
                    self.with_rt(|app| app.yt_list_playlists());
                }
                if self.app.yt_signed_in() {
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                        ui.painter().circle_filled(rect.center(), 5.0, GREEN);
                        ui.label(RichText::new("Zalogowany (OAuth)").color(TEXT).size(13.5));
                    });
                    if ghost_button(ui, RichText::new("Wyloguj").size(13.0)).clicked() {
                        self.app.yt_sign_out();
                    }
                } else if self.icon_text_button(
                    ui,
                    "check",
                    SVG_CHECK,
                    GREEN,
                    "Zaloguj się do YouTube",
                    PANEL_LIGHT,
                    TEXT,
                ) {
                    self.show_yt_signin = true;
                    self.with_rt(|app| app.yt_sign_in());
                }
                                ui.add_space(14.0);
                ui.label(RichText::new("COOKIES").color(TEXT_DIM).size(11.0).strong());
                ui.add_space(4.0);
                let browser_label = match &self.app.config.browser {
                    None => "public only".to_string(),
                    Some(spec) => match spec.strip_prefix("chromium:") {
                        Some(path) => {
                            let profile = path.rsplit('/').next().unwrap_or("profile");
                            if path.contains("net.imput.helium") {
                                format!("Helium \u{00B7} {profile}")
                            } else {
                                format!("Chromium \u{00B7} {profile}")
                            }
                        }
                        None => spec.clone(),
                    },
                };
                ui.label(RichText::new(browser_label).size(13.0).color(TEXT_DIM));
                ui.add_space(4.0);
                if self.icon_text_button(ui, "settings", SVG_SETTINGS, TEXT, "Settings", PANEL_LIGHT, TEXT) {
                    self.show_settings = true;
                }
ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.label(
                        RichText::new(format!("yt-music v{}", env!("CARGO_PKG_VERSION")))
                            .color(TEXT_DIM)
                            .size(11.0),
                    );
                });
                });
            });
    }

    fn draw_track_row(&mut self, ui: &mut Ui, view: View, idx: usize, track: &Track) {
        let fav = self.app.library.is_favorite(track);
        let current = self
            .app
            .current_track()
            .map(|c| c.same_as(track))
            .unwrap_or(false);
        let paused = self
            .app
            .playback
            .as_ref()
            .map(|p| p.paused)
            .unwrap_or(false);
        let row_width = ui.available_width();
        let row_rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(row_width, 66.0));
        let hovered = ui
            .ctx()
            .input(|i| i.pointer.hover_pos())
            .map(|pos| row_rect.contains(pos))
            .unwrap_or(false);
        let bg = if current {
            ACCENT_DARK
        } else if hovered {
            PANEL_HOVER
        } else {
            Color32::TRANSPARENT
        };
        let frame_resp = egui::Frame::none()
            .fill(bg)
            .stroke(egui::Stroke::new(
                1.0_f32,
                if current { ACCENT } else { BORDER },
            ))
            .rounding(egui::Rounding::same(14.0))
            .inner_margin(egui::Margin::symmetric(12.0, 9.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    draw_art_tile(ui, 46.0, palette_for(track), &self.note_tex);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.set_min_width(240.0);
                        let title_style = if current {
                            RichText::new(track.title.clone())
                                .strong()
                                .color(ACCENT_LIGHT)
                                .size(15.0)
                        } else {
                            RichText::new(track.title.clone()).size(15.0).color(TEXT)
                        };
                        if ui.add(egui::Label::new(title_style).truncate().sense(egui::Sense::click())).clicked() {
                            self.play_at(view, idx);
                        }
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new(track.uploader.clone())
                                        .color(TEXT_DIM)
                                        .size(12.5),
                                )
                                .truncate().sense(egui::Sense::click()),
                            )
                            .clicked()
                        {
                            self.play_at(view, idx);
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(track.duration_str())
                            .color(TEXT_DIM)
                            .font(FontId::monospace(13.0)),
                    );
                    if current {
                        ui.add_space(6.0);
                        draw_eq_bars(ui, !paused);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.icon_button(
                            ui,
                            "heart",
                            SVG_HEART,
                            if fav { ACCENT_LIGHT } else { TEXT_DIM },
                            PANEL_LIGHT,
                            15.0,
                            9.0,
                        ) {
                            self.app.library.toggle_favorite(track);
                            if matches!(self.app.view, View::Favorites) {
                                self.app.clamp_selected();
                            }
                            self.app.save_lib();
                        }
                        if ghost_button(ui, RichText::new("Playlist").size(12.5).color(TEXT))
                            .clicked()
                        {
                            self.pending_track = Some(track.clone());
                            self.show_add_to_playlist = true;
                        }
                        if ghost_button(ui, RichText::new("+ Queue").size(12.5).color(TEXT))
                            .clicked()
                        {
                            if self.app.queue.iter().any(|q| q.same_as(track)) {
                                self.app.status = format!("\"{}\" already in queue", track.title);
                            } else {
                                self.app.queue.push(track.clone());
                                self.app.status = format!("Added to queue: {}", track.title);
                            }
                        }
                        if self.icon_button(
                            ui,
                            if current { "pause" } else { "play" },
                            if current { SVG_PAUSE } else { SVG_PLAY },
                            Color32::WHITE,
                            ACCENT,
                            15.0,
                            10.0,
                        ) {
                            if current && matches!(view, View::Queue) {
                                self.toggle_pause();
                            } else {
                                self.play_at(view, idx);
                            }
                        }
                    });
                });
            });
        let track_menu = track.clone();
        let fav_label = if fav {
            "\u{2665}  Remove from favorites"
        } else {
            "\u{2665}  Add to favorites"
        };
        frame_resp.response.context_menu(|ui| {
            if ui.button("\u{25B6}  Play").clicked() {
                self.play_at(view, idx);
                ui.close_menu();
            }
            if ui.button("+  Add to queue").clicked() {
                if self.app.queue.iter().any(|q| q.same_as(&track_menu)) {
                    self.app.status = format!("\"{}\" already in queue", track_menu.title);
                } else {
                    self.app.queue.push(track_menu.clone());
                    self.app.status = format!("Added to queue: {}", track_menu.title);
                }
                ui.close_menu();
            }
            if ui.button(fav_label).clicked() {
                self.app.library.toggle_favorite(&track_menu);
                self.app.save_lib();
                ui.close_menu();
            }
            if ui.button("\u{266A}  Add to playlist\u{2026}").clicked() {
                self.pending_track = Some(track_menu.clone());
                self.show_add_to_playlist = true;
                ui.close_menu();
            }
            if ui.button("Add to YouTube playlist\u{2026}").clicked() {
                self.pending_track = Some(track_menu.clone());
                self.with_rt(|app| app.start_yt_list_chooser());
                ui.close_menu();
            }
            if ui.button("Copy URL").clicked() {
                ui.ctx().copy_text(track_menu.url.clone());
                ui.close_menu();
            }
        });
        ui.add_space(2.0);
    }

    fn draw_hero(&mut self, ui: &mut Ui) {
        let deep = Color32::from_rgb(34, 22, 38);
        let prev_rect = self.hero_rect;
        let resp = egui::Frame::none()
            .fill(deep)
            .rounding(egui::Rounding::same(20.0))
            .inner_margin(egui::Margin::same(26.0))
            .show(ui, |ui| {
                if let Some(rect) = prev_rect {
                    if self.banner_tex.is_none() {
                        self.banner_tex = Some(ui.ctx().load_texture(
                            "banner-hero",
                            rasterize_svg(SVG_HERO, 1200, 420, None),
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                    if let Some(tex) = &self.banner_tex {
                        ui.painter().image(
                            tex.id(),
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                }
                let text_w = (ui.available_width() * 0.55).max(260.0);
                ui.set_max_width(text_w);
                ui.vertical(|ui| {
                    ui.label(RichText::new("Your music, without the browser").size(28.0).strong().color(Color32::WHITE));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Search millions of songs, build your queue, save favorites and playlists — locally and lightweight.")
                            .color(Color32::from_rgb(230, 220, 228))
                            .size(13.5),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if self.icon_text_button(ui, "play", SVG_PLAY, Color32::WHITE, "Liked Videos", ACCENT, Color32::WHITE) {
                            self.app.set_view(View::Search);
                            let h = self.handle.clone();
                            let _g = h.enter();
                            self.app.start_liked();
                        }
                        if ghost_button(ui, RichText::new("Browse my playlists").color(TEXT)).clicked() {
                            self.app.set_view(View::Search);
                            let h = self.handle.clone();
                            let _g = h.enter();
                            self.app.start_playlists_index();
                        }
                    });
                    ui.add_space(16.0);
                    ui.horizontal_wrapped(|ui| {
                        for chip in ["Zero-GPU audio", "Synced lyrics", "Local playlists"] {
                            egui::Frame::none()
                                .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 18))
                                .rounding(egui::Rounding::same(999.0))
                                .inner_margin(egui::Margin::symmetric(12.0, 5.0))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(chip).size(12.0).color(Color32::from_rgba_unmultiplied(255, 255, 255, 215)));
                                });
                        }
                    });
                });
            });
        self.hero_rect = Some(resp.response.rect);
    }

    fn draw_center(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(egui::Margin::same(20.0)))
            .show(ctx, |ui| {
                self.draw_consent_card(ui);

                let view = self.app.view;
                match view {
                    View::Playlists => {
                        ui.heading(RichText::new("Playlists").size(30.0).strong().color(TEXT));
                        ui.label(RichText::new("Your local playlists").color(TEXT_DIM).size(13.0));
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if self.icon_text_button(ui, "plus", SVG_PLUS, TEXT, "New YouTube playlist", PANEL_LIGHT, TEXT) {
                                self.yt_create_text.clear();
                                self.show_yt_create = true;
                            }
                            if self.icon_text_button(ui, "history", SVG_HISTORY, TEXT, "Sync from YouTube", PANEL_LIGHT, TEXT) {
                                self.with_rt(|app| app.yt_sync_from());
                            }
                            if self.icon_text_button(ui, "list", SVG_LIST, TEXT, "List YouTube playlists", PANEL_LIGHT, TEXT) {
                                self.with_rt(|app| app.yt_list_playlists());
                            }
                        });
                        ui.add_space(10.0);
                    }
                    View::PlaylistTracks => {
                        let name = self
                            .app
                            .selected_playlist
                            .and_then(|i| self.app.library.playlists.get(i))
                            .map(|p| p.name.clone())
                            .unwrap_or_else(|| "Playlist".into());
                        let n = self
                            .app
                            .selected_playlist
                            .and_then(|i| self.app.library.playlists.get(i))
                            .map(|p| p.tracks.len())
                            .unwrap_or(0);
                        ui.horizontal(|ui| {
                            if self.icon_text_button(ui, "chevron-left", SVG_CHEVRON_LEFT, TEXT, "Playlists", PANEL_LIGHT, TEXT) {
                                self.app.set_view(View::Playlists);
                            }
                            ui.heading(RichText::new(name).size(30.0).strong().color(TEXT));
                        });
                        ui.label(RichText::new(format!("{n} tracks")).color(TEXT_DIM).size(13.0));
                        ui.add_space(14.0);
                    }
                    View::Search => {
                        if self.app.search_results.is_empty() && !self.app.is_loading() {
                            self.draw_hero(ui);
                            ui.add_space(16.0);
                        } else {
                            let label = self.app.search_label.clone();
                            let heading = label
                                .strip_prefix("Searching: ")
                                .map(|q| q.to_string())
                                .filter(|q| !q.is_empty() && !q.starts_with("Type a query"))
                                .unwrap_or_else(|| "Search".to_string());
                            ui.horizontal(|ui| {
                                ui.heading(RichText::new(heading).size(30.0).strong().color(TEXT));
                                if self.app.is_loading() {
                                    ui.spinner();
                                }
                            });
                            let sub = if self.app.is_loading() {
                                "Loading…".to_string()
                            } else {
                                format!("{} results", self.app.search_results.len())
                            };
                            ui.label(RichText::new(sub).color(TEXT_DIM).size(13.0));
                            ui.add_space(14.0);
                        }
                    }
                    _ => {
                        let (title, sub) = match view {
                            View::Queue => ("Queue", format!("{} tracks", self.app.queue.len())),
                            View::Favorites => ("Favorites", format!("{} tracks", self.app.library.favorites.len())),
                            View::History => ("History", format!("{} played", self.app.library.history.len())),
                            _ => ("", String::new()),
                        };
                        ui.horizontal(|ui| {
                            ui.heading(RichText::new(title).size(30.0).strong().color(TEXT));
                            if self.app.is_loading() {
                                ui.spinner();
                            }
                        });
                        ui.label(RichText::new(sub).color(TEXT_DIM).size(13.0));
                        ui.add_space(14.0);
                    }
                }

                            if matches!(view, View::Queue) {
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.url_text)
                            .hint_text("Paste a YouTube song or playlist URL\u{2026}")
                            .desired_width(460.0),
                    );
                    let submit = (resp.lost_focus()
                        && ctx.input(|i| i.key_pressed(egui::Key::Enter)))
                        || accent_button(
                            ui,
                            RichText::new("Add to queue").strong().color(Color32::WHITE),
                        )
                        .clicked();
                    if submit {
                        let u = self.url_text.trim().to_string();
                        if !u.is_empty() {
                            self.url_text.clear();
                            let h = self.handle.clone();
                            let _g = h.enter();
                            self.app.start_resolve_url(u);
                        }
                    }
                });
                ui.add_space(12.0);
            }

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    match view {
                        View::Playlists => {
                            let pls: Vec<(String, usize)> = self
                                .app
                                .library
                                .playlists
                                .iter()
                                .map(|p| (p.name.clone(), p.tracks.len()))
                                .collect();
                            if pls.is_empty() {
                                ui.label(RichText::new("No local playlists yet. Create one in the sidebar with \"+ New playlist\".").color(TEXT_DIM));
                            }
                            for (i, (name, count)) in pls.iter().enumerate() {
                                egui::Frame::none()
                                    .fill(PANEL)
                                    .rounding(egui::Rounding::same(14.0))
                                    .inner_margin(egui::Margin::symmetric(16.0, 12.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            auto_tile(ui, name, &self.note_tex);
                                            ui.add_space(6.0);
                                            ui.vertical(|ui| {
                                                ui.label(RichText::new(name.clone()).size(16.0).strong().color(TEXT));
                                                ui.label(RichText::new(format!("{count} tracks")).color(TEXT_DIM).size(12.5));
                                            });
                                            if ghost_button(ui, RichText::new("Sync to YouTube").size(12.5)).clicked() {
                                                let pname = name.clone();
                                                self.with_rt(|app| app.yt_sync_local(pname));
                                            }
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if accent_button(ui, RichText::new("Open").color(Color32::WHITE)).clicked() {
                                                    self.app.selected_playlist = Some(i);
                                                    self.app.set_view(View::PlaylistTracks);
                                                }
                                            });
                                        });
                                    });
                                ui.add_space(8.0);
                            }
                        }
                        View::Browsers => {
                            ui.label("Use Settings to choose a cookie browser.");
                        }
                        _ => {
                            let tracks = self.app.tracks_of(view);
                            if tracks.is_empty() && !(view == View::Search && !self.app.is_loading()) {
                                let hint = match view {
                                    View::Queue => "Your queue is empty. Use \"+ Queue\" on any track.",
                                    View::Favorites => "No favorites yet. Click the heart on a track.",
                                    View::History => "Nothing played yet.",
                                    _ => "",
                                };
                                if !hint.is_empty() {
                                    ui.add_space(24.0);
                                    ui.vertical_centered(|ui| {
                                        if self.empty_tex.is_none() {
                                            self.empty_tex = Some(ui.ctx().load_texture(
                                                "banner-empty",
                                                rasterize_svg(SVG_EMPTY, 480, 320, None),
                                                egui::TextureOptions::LINEAR,
                                            ));
                                        }
                                        if let Some(tex) = &self.empty_tex {
                                            ui.add(sized_image_wh(tex, 260.0, 173.0));
                                        }
                                        ui.add_space(10.0);
                                        ui.label(
                                            RichText::new(hint)
                                                .color(TEXT_DIM)
                                                .size(14.0),
                                        );
                                    });
                                }
                            }
                            let mut to_delete: Option<usize> = None;
                            for (i, track) in tracks.iter().enumerate() {
                                self.draw_track_row(ui, view, i, track);
                                if matches!(view, View::PlaylistTracks | View::Favorites | View::History) {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("").size(8.0));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui.small_button("Remove").clicked() {
                                                to_delete = Some(i);
                                            }
                                        });
                                    });
                                }
                            }
                            if let Some(i) = to_delete {
                                match view {
                                    View::PlaylistTracks => {
                                        if let Some(pi) = self.app.selected_playlist {
                                            if let Some(pl) = self.app.library.playlists.get_mut(pi) {
                                                if i < pl.tracks.len() {
                                                    pl.tracks.remove(i);
                                                }
                                            }
                                        }
                                    }
                                    View::Favorites => {
                                        if i < self.app.library.favorites.len() {
                                            self.app.library.favorites.remove(i);
                                        }
                                    }
                                    View::History => {
                                        if i < self.app.library.history.len() {
                                            self.app.library.history.remove(i);
                                        }
                                    }
                                    _ => {}
                                }
                                self.app.save_lib();
                                self.app.clamp_selected();
                            }
                        }
                    }
                });
            });
    }

    fn draw_player_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("player")
            .min_height(118.0)
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(17, 17, 23))
                    .inner_margin(egui::Margin::symmetric(20.0, 12.0)),
            )
            .show(ctx, |ui| {
                let current = self.app.current_track();
                let playback = self.app.playback.clone();
                let paused = playback.as_ref().map(|p| p.paused).unwrap_or(false);

                // Accent hairline across the top of the player bar.
                let area = ui.max_rect();
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(area.min, egui::vec2(area.width(), 2.0)),
                    0.0,
                    ACCENT,
                );
                ui.add_space(8.0);

                // Row 1: now playing | transport | volume + lyrics
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(270.0);
                        ui.horizontal(|ui| {
                            if let Some(t) = &current {
                                draw_art_tile(ui, 52.0, palette_for(t), &self.note_tex);
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(t.title.clone())
                                                .strong()
                                                .size(14.5)
                                                .color(TEXT),
                                        )
                                        .truncate(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(t.uploader.clone())
                                                .color(TEXT_DIM)
                                                .size(12.5),
                                        )
                                        .truncate(),
                                    );
                                    if self.app.is_playing {
                                        draw_eq_bars(ui, !paused);
                                    }
                                });
                            } else {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new("Nothing playing")
                                            .color(TEXT)
                                            .size(14.0)
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new("Pick a track from search to start")
                                            .color(TEXT_DIM)
                                            .size(12.0),
                                    );
                                });
                            }
                        });
                    });

                    let avail = ui.available_width();
                    let spacer = ((avail - 380.0) / 2.0).max(8.0);
                    ui.add_space(spacer);

                    if self.icon_button(ui, "prev", SVG_PREV, TEXT, PANEL_LIGHT, 16.0, 10.0)
                        && self.app.is_playing
                    {
                        let h = self.handle.clone();
                        h.block_on(self.app.prev_track());
                    }
                    let (play_key, play_svg) = if paused || !self.app.is_playing {
                        ("play", SVG_PLAY)
                    } else {
                        ("pause", SVG_PAUSE)
                    };
                    if self.icon_button(
                        ui,
                        play_key,
                        play_svg,
                        Color32::WHITE,
                        ACCENT,
                        20.0,
                        17.0,
                    ) {
                        self.toggle_pause();
                    }
                    if self.icon_button(ui, "next", SVG_NEXT, TEXT, PANEL_LIGHT, 16.0, 10.0)
                        && self.app.is_playing
                    {
                        let h = self.handle.clone();
                        h.block_on(self.app.next_track());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!("{}", self.app.config.volume))
                                .color(TEXT_DIM)
                                .font(FontId::monospace(12.0)),
                        );
                        ui.allocate_ui(egui::vec2(120.0, 24.0), |ui| {
                            let mut vol = self.app.config.volume;
                            let resp =
                                ui.add(Slider::new(&mut vol, 0..=130).show_value(false).text(""));
                            if resp.drag_stopped() {
                                self.app.config.volume = vol;
                                let _ = self.app.config.save();
                                let p = self.app.player.clone();
                                self.spawn_cmd(async move { p.set_volume(vol).await });
                            }
                        });
                        self.icon_image(ui, "volume", SVG_VOLUME, TEXT_DIM, 16.0);
                    });
                });

                ui.add_space(6.0);

                // Row 2: progress (or download progress while fetching)
                if let Some((dl_title, dl_pct)) = self.app.download_progress() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(format!("Pobieranie: {dl_title}"))
                                .color(TEXT)
                                .size(13.0),
                        );
                        ui.add(
                            egui::ProgressBar::new(dl_pct as f32 / 100.0)
                                .desired_width(240.0)
                                .text(format!("{dl_pct}%")),
                        );
                    });
                } else {
                    let (pos, dur) = match (&playback, &current) {
                        (Some(pb), _) if pb.duration_secs > 0.0 => (pb.pos_secs, pb.duration_secs),
                        (_, Some(t)) => (0.0, t.duration.unwrap_or(0) as f64),
                        _ => (0.0, 0.0),
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(fmt_clock(pos))
                                .color(TEXT_DIM)
                                .font(FontId::monospace(12.0)),
                        );
                        if dur > 0.0 {
                            let mut val = self.seek_drag.unwrap_or(pos);
                            let resp = ui.add(Slider::new(&mut val, 0.0..=dur).show_value(false));
                            if resp.drag_started() || resp.dragged() {
                                self.seek_drag = Some(val);
                            }
                            if resp.drag_stopped() {
                                let delta = (val - pos).round() as i32;
                                self.seek_drag = None;
                                if delta != 0 && self.app.is_playing {
                                    let p = self.app.player.clone();
                                    self.spawn_cmd(async move { p.seek(delta).await });
                                }
                            }
                        } else {
                            let mut zero = 0.0f64;
                            ui.add(Slider::new(&mut zero, 0.0..=1.0).show_value(false));
                        }
                        ui.label(
                            RichText::new(fmt_clock(dur))
                                .color(TEXT_DIM)
                                .font(FontId::monospace(12.0)),
                        );
                    });
                }

                // Row 3: status + queue position
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(self.app.status.clone())
                                .color(TEXT_DIM)
                                .size(12.0),
                        )
                        .truncate(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let shuffle_on = self.app.config.shuffle;
                    if self.icon_text_button(
                        ui,
                        "shuffle",
                        SVG_SHUFFLE,
                        if shuffle_on { GREEN } else { TEXT_DIM },
                        "Shuffle",
                        PANEL_LIGHT,
                        TEXT,
                    ) {
                        self.app.config.shuffle = !self.app.config.shuffle;
                        let _ = self.app.config.save();
                        if self.app.is_playing {
                            if let Some(cur_idx) = self.app.current_index {
                                if let Some(cur) = self.app.queue.get(cur_idx).cloned() {
                                    let mut rest: Vec<Track> = self
                                        .app
                                        .queue
                                        .iter()
                                        .enumerate()
                                        .filter(|(i, _)| *i != cur_idx)
                                        .map(|(_, t)| t.clone())
                                        .collect();
                                    if self.app.config.shuffle {
                                        shuffle_vec(&mut rest);
                                    }
                                    let mut q = vec![cur];
                                    q.extend(rest);
                                    self.app.queue = q;
                                    self.app.current_index = Some(0);
                                    let h = self.handle.clone();
                                    h.block_on(self.app.play_tracks_now(0));
                                }
                            }
                        } else {
                            self.app.status = if self.app.config.shuffle {
                                "Shuffle ON".into()
                            } else {
                                "Shuffle OFF".into()
                            };
                        }
                    }
                    let repeat_label = format!("Repeat: {}", self.app.config.repeat);
                    if self.icon_text_button(
                        ui,
                        "repeat",
                        SVG_REPEAT,
                        TEXT,
                        &repeat_label,
                        PANEL_LIGHT,
                        TEXT,
                    ) {
                        self.app.config.repeat = match self.app.config.repeat.as_str() {
                            "off" => "all".to_string(),
                            "all" => "one".to_string(),
                            _ => "off".to_string(),
                        };
                        let _ = self.app.config.save();
                        let p = self.app.player.clone();
                        let r = self.app.config.repeat.clone();
                        self.spawn_cmd(async move { p.set_repeat(&r).await });
                        self.app.status = format!("Repeat: {}", self.app.config.repeat);
                    }

                        let lyrics_on = self.app.show_lyrics;
                        if self.icon_text_button(
                            ui,
                            "mic",
                            SVG_MIC,
                            if lyrics_on { Color32::WHITE } else { TEXT_DIM },
                            "Lyrics",
                            if lyrics_on { ACCENT } else { PANEL_LIGHT },
                            if lyrics_on { Color32::WHITE } else { TEXT },
                        ) {
                            self.toggle_lyrics();
                        }
                        if let Some(ci) = self.app.current_index {
                            ui.label(
                                RichText::new(format!(
                                    "track {} / {} in queue",
                                    ci + 1,
                                    self.app.queue.len()
                                ))
                                .color(TEXT_DIM)
                                .size(12.0),
                            );
                        }
                    });
                });
            });
    }

    fn draw_lyrics_panel(&mut self, ctx: &egui::Context) {
        if !self.app.show_lyrics {
            return;
        }
        egui::SidePanel::right("lyrics")
            .resizable(true)
            .default_width(330.0)
            .frame(
                egui::Frame::none()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::same(18.0)),
            )
            .show(ctx, |ui| {
                if let Some(t) = self.app.current_track() {
                    ui.horizontal(|ui| {
                        draw_art_tile(ui, 44.0, palette_for(&t), &self.note_tex);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Lyrics").size(18.0).strong().color(TEXT));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(t.title.clone()).color(TEXT_DIM).size(12.5),
                                )
                                .truncate(),
                            );
                        });
                    });
                } else {
                    ui.heading(RichText::new("Lyrics").size(18.0).strong().color(TEXT));
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match &self.app.lyrics_state {
                        LyricsState::Idle => {
                            ui.label(
                                RichText::new("Press Lyrics on a playing track.").color(TEXT_DIM),
                            );
                        }
                        LyricsState::Loading => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Fetching lyrics from LRCLIB…");
                            });
                        }
                        LyricsState::Error(e) => {
                            ui.label(RichText::new(e.clone()).color(ACCENT_LIGHT));
                        }
                        LyricsState::Loaded(l) => {
                            let pos = self
                                .app
                                .playback
                                .as_ref()
                                .map(|p| p.pos_secs)
                                .unwrap_or(0.0);
                            let cur_id = self
                                .app
                                .current_track()
                                .map(|t| t.id.clone())
                                .unwrap_or_default();
                            if let Some(synced) = &l.synced {
                                let lines = parse_lrc(synced);
                                let cur = current_lrc_line(&lines, pos);
                                for (i, (_, text)) in lines.iter().enumerate() {
                                    let is_cur = cur == Some(i);
                                    let mut resp_opt = None;
                                    ui.horizontal(|ui| {
                                        if is_cur {
                                            let (rect, _) = ui.allocate_exact_size(
                                                egui::vec2(4.0, 18.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().rect_filled(rect, 2.0, ACCENT);
                                        } else {
                                            ui.add_space(4.0);
                                        }
                                        let style = if is_cur {
                                            RichText::new(text.clone())
                                                .size(16.5)
                                                .strong()
                                                .color(ACCENT_LIGHT)
                                        } else {
                                            RichText::new(text.clone())
                                                .size(14.5)
                                                .color(Color32::from_rgb(198, 198, 212))
                                        };
                                        resp_opt = Some(ui.add(egui::Label::new(style)));
                                    });
                                    if is_cur {
                                        if self.lyrics_scrolled_for.as_deref()
                                            != Some(cur_id.as_str())
                                        {
                                            if let Some(resp) = resp_opt {
                                                resp.scroll_to_me(Some(Align::Center));
                                            }
                                            self.lyrics_scrolled_for = Some(cur_id.clone());
                                        }
                                    }
                                    ui.add_space(3.0);
                                }
                            } else if let Some(plain) = &l.plain {
                                for line in plain.lines() {
                                    ui.label(
                                        RichText::new(line.to_string())
                                            .color(Color32::from_rgb(198, 198, 212))
                                            .size(14.5),
                                    );
                                    ui.add_space(2.0);
                                }
                            } else {
                                ui.label(RichText::new("No lyrics found.").color(TEXT_DIM));
                            }
                        }
                    });
            });
    }

    fn draw_windows(&mut self, ctx: &egui::Context) {
        if self.show_settings {
            let mut open = self.show_settings;
            egui::Window::new("Settings")
                .open(&mut open)
                .resizable(false)
                .default_width(540.0)
                .show(ctx, |ui| {
                    ui.heading(RichText::new("Browser cookies").size(18.0).strong().color(TEXT));
                    ui.label(
                        RichText::new(
                            "Automatically use cookies from this browser for Liked Videos and private playlists \
                             (via yt-dlp, locally). Close the browser first if loading fails.",
                        )
                        .color(TEXT_DIM)
                        .size(13.0),
                    );
                    ui.add_space(8.0);
                    let mut chosen: Option<Option<String>> = None;
                    let mut chosen_label = String::new();
                    for b in self.detected_browsers.clone() {
                        let active = b.spec == self.app.config.browser
                            || (b.spec.is_none() && self.app.config.browser.is_none());
                        let row_label = format!("{}  [{}]", b.label, b.spec.clone().unwrap_or_else(|| "none".into()));
                        if ui.selectable_label(active, RichText::new(row_label).size(13.5)).clicked() {
                            chosen = Some(b.spec.clone());
                            chosen_label = b.label.clone();
                        }
                    }
                    if let Some(spec) = chosen {
                        self.choose_browser(spec, &chosen_label);
                    }
                    ui.add_space(6.0);
                    if ghost_button(ui, RichText::new("Refresh detected browsers")).clicked() {
                        self.detected_browsers = detect_browsers();
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.heading(RichText::new("Konto YouTube").size(18.0).strong().color(TEXT));
                    if self.app.yt_signed_in() {
                        ui.label(
                            RichText::new("\u{2713} Zalogowany przez OAuth \u{2014} tworzenie playlist i synchronizacja działają.")
                                .color(GREEN)
                                .size(13.0),
                        );
                        if ghost_button(ui, RichText::new("Wyloguj").size(13.0)).clicked() {
                            self.app.yt_sign_out();
                        }
                    } else {
                        ui.label(
                            RichText::new("Wylogowany. Zaloguj się, aby tworzyć playlisty i synchronizować z YouTube przez oficjalne API (InnerTube).")
                                .color(TEXT_DIM)
                                .size(13.0),
                        );
                        if self.icon_text_button(
                            ui,
                            "check",
                            SVG_CHECK,
                            GREEN,
                            "Zaloguj się do YouTube",
                            PANEL_LIGHT,
                            TEXT,
                        ) {
                            self.show_yt_signin = true;
                            self.with_rt(|app| app.yt_sign_in());
                        }
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.heading(RichText::new("Playback").size(18.0).strong().color(TEXT));
                    let mut shuffle = self.app.config.shuffle;
                    if ui.checkbox(&mut shuffle, "Shuffle by default").changed() {
                        self.app.config.shuffle = shuffle;
                        let _ = self.app.config.save();
                    }
                    let mut repeat = self.app.config.repeat.clone();
                    ui.horizontal(|ui| {
                        ui.label("Repeat:");
                        for mode in ["off", "all", "one"] {
                            if ui.selectable_label(repeat == mode, mode).clicked() {
                                repeat = mode.to_string();
                            }
                        }
                    });
                    if repeat != self.app.config.repeat {
                        self.app.config.repeat = repeat;
                        let _ = self.app.config.save();
                        let p = self.app.player.clone();
                        let r = self.app.config.repeat.clone();
                        self.spawn_cmd(async move { p.set_repeat(&r).await });
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("Config: {}", crate::config::config_path().display())).color(TEXT_DIM).size(12.0));
                    ui.label(RichText::new(format!("yt-music v{}", env!("CARGO_PKG_VERSION"))).color(TEXT_DIM).size(12.0));
                });
            self.show_settings = open;
        }

        if self.show_help {
            let mut open = self.show_help;
            egui::Window::new("Help")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(
                            "Space — pause/resume · N/P — next/prev · L — lyrics · F — favorite\n\
                             Click a title or ▶ to play. Use + Queue to queue a track.\n\
                             Top bar: search, Liked Videos, your YouTube playlists.\n\
                             Settings: browser cookies, shuffle, repeat.",
                        )
                        .size(13.5),
                    );
                });
            self.show_help = open;
        }

        if self.show_new_playlist {
            let mut open = self.show_new_playlist;
            egui::Window::new("New playlist")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.new_playlist_text)
                                .hint_text("Playlist name"),
                        );
                        let enter = resp.lost_focus()
                            && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
                        if enter
                            || accent_button(ui, RichText::new("Create").color(Color32::WHITE))
                                .clicked()
                        {
                            let name = self.new_playlist_text.trim().to_string();
                            if !name.is_empty() {
                                if self.app.library.create_playlist(&name) {
                                    self.app.save_lib();
                                    self.app.status = format!("Created playlist \"{name}\"");
                                } else {
                                    self.app.status = format!("Playlist \"{name}\" already exists");
                                }
                                self.show_new_playlist = false;
                            }
                        }
                        if ghost_button(ui, "Cancel").clicked() {
                            self.show_new_playlist = false;
                        }
                    });
                });
            if !open {
                self.show_new_playlist = false;
            }
        }

        if self.show_add_to_playlist {
            let mut open = self.show_add_to_playlist;
            let pending = self.pending_track.clone();
            egui::Window::new("Add to playlist")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    if let Some(t) = &pending {
                        ui.label(RichText::new(t.title.clone()).strong().color(TEXT));
                    }
                    ui.add_space(6.0);
                    let names: Vec<String> = self
                        .app
                        .library
                        .playlists
                        .iter()
                        .map(|p| p.name.clone())
                        .collect();
                    for name in &names {
                        if ui.button(name.clone()).clicked() {
                            if let Some(t) = self.pending_track.clone() {
                                let added = self.app.library.add_to_playlist(name, &t);
                                self.app.save_lib();
                                self.app.status = if added {
                                    format!("Added to \"{name}\"")
                                } else {
                                    format!("Already in \"{name}\"")
                                };
                            }
                            self.show_add_to_playlist = false;
                        }
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_playlist_text)
                                .hint_text("New playlist name"),
                        );
                        if accent_button(ui, RichText::new("Create & add").color(Color32::WHITE))
                            .clicked()
                        {
                            let name = self.new_playlist_text.trim().to_string();
                            if !name.is_empty() {
                                if let Some(t) = self.pending_track.clone() {
                                    self.app.library.add_to_playlist(&name, &t);
                                    self.app.save_lib();
                                    self.app.status = format!("Added to \"{name}\"");
                                }
                                self.show_add_to_playlist = false;
                            }
                        }
                    });
                });
            if !open {
                self.show_add_to_playlist = false;
            }
        }

        if self.app.youtube_list_fresh {
            self.app.youtube_list_fresh = false;
            self.show_yt_chooser = true;
        }
        if self.show_yt_chooser {
            let mut open = self.show_yt_chooser;
            let pls = self.app.youtube_playlists.clone();
            egui::Window::new("Add to YouTube playlist")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    if let Some(t) = &self.pending_track {
                        ui.label(RichText::new(t.title.clone()).strong().color(TEXT));
                        ui.add_space(6.0);
                    }
                    if pls.is_empty() {
                        ui.label(
                            RichText::new("No playlists on your YouTube account yet — create one in the Playlists view.")
                                .color(TEXT_DIM),
                        );
                    }
                    for (id, title) in &pls {
                        if ui.button(title.clone()).clicked() {
                            if let Some(t) = self.pending_track.clone() {
                                if !t.id.is_empty() {
                                    let pid = id.clone();
                                    let vid = t.id.clone();
                                    self.with_rt(|app| app.start_yt_add(pid, vid));
                                }
                            }
                            self.show_yt_chooser = false;
                        }
                    }
                });
            if !open {
                self.show_yt_chooser = false;
            }
        }

        if self.show_yt_signin {
            let mut open = self.show_yt_signin;
            egui::Window::new("Logowanie do YouTube")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("Otworzyła się przeglądarka z logowaniem do konta Google.");
                    ui.label("Wpisz widoczny tam kod weryfikacyjny, aby dokończyć logowanie.");
                    ui.add_space(10.0);
                    let log = self.app.yt_log_text.clone();
                    if self.app.yt_signed_in() {
                        ui.label(
                            RichText::new("\u{2713} Zalogowano pomyślnie \u{2014} możesz zamknąć to okno.")
                                .color(GREEN)
                                .strong(),
                        );
                    } else if !log.is_empty() {
                        ui.label(
                            RichText::new(&log)
                                .font(egui::FontId::monospace(13.0))
                                .color(TEXT),
                        );
                        ui.add_space(8.0);
                        if ghost_button(
                            ui,
                            RichText::new("Otwórz stronę logowania").size(13.0),
                        )
                        .clicked()
                        {
                            ui.ctx()
                                .open_url(egui::OpenUrl::new_tab("https://www.google.com/device"));
                        }
                    } else {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Czekam na instrukcje logowania\u{2026}");
                        });
                    }
                });
            if !open {
                self.show_yt_signin = false;
            }
        }

        if self.show_yt_create {
            let mut open = self.show_yt_create;
            egui::Window::new("New YouTube playlist")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.yt_create_text)
                            .hint_text("Playlist name"),
                    );
                    let enter = resp.lost_focus()
                        && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
                    if enter
                        || accent_button(
                            ui,
                            RichText::new("Create").strong().color(Color32::WHITE),
                        )
                        .clicked()
                    {
                        let name = self.yt_create_text.trim().to_string();
                        if !name.is_empty() {
                            self.yt_create_text.clear();
                            self.show_yt_create = false;
                            self.with_rt(|app| app.yt_create_playlist(name));
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Creates a private playlist on your YouTube account. Requires browser cookies (sidebar \u{2192} Settings).",
                        )
                        .color(TEXT_DIM)
                        .size(12.0),
                    );
                });
            if !open {
                self.show_yt_create = false;
            }
        }
    }
}

fn auto_tile(ui: &mut Ui, name: &str, tex: &egui::TextureHandle) {
    let sum: usize = name.bytes().map(|b| b as usize).sum();
    const PALETTE: [(u8, u8, u8); 5] = [
        (255, 77, 79),
        (139, 92, 246),
        (59, 130, 246),
        (16, 185, 129),
        (245, 158, 11),
    ];
    let (r, g, b) = PALETTE[sum % PALETTE.len()];
    draw_art_tile(ui, 46.0, Color32::from_rgb(r, g, b), tex);
}

impl eframe::App for GuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(500));
        self.poll();
        self.handle_shortcuts(ctx);

        egui::TopBottomPanel::top("topbar")
            .frame(
                egui::Frame::none()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(16.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(sized_image(&self.logo_tex, 34.0));
                    ui.add_space(4.0);
                    ui.label(RichText::new("yt-music").size(19.0).strong().color(TEXT));
                    ui.add_space(12.0);
                    let mut submit = false;
                    egui::Frame::none()
                        .fill(PANEL_LIGHT)
                        .rounding(egui::Rounding::same(999.0))
                        .inner_margin(egui::Margin::symmetric(14.0, 5.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                self.icon_image(ui, "search", SVG_SEARCH, TEXT_DIM, 15.0);
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.search_text)
                                        .frame(false)
                                        .hint_text("Search songs, artists...")
                                        .desired_width(380.0),
                                );
                                submit = resp.lost_focus()
                                    && ctx.input(|i| i.key_pressed(egui::Key::Enter));
                            });
                        });
                    submit = submit
                        || accent_button(
                            ui,
                            RichText::new("Search").strong().color(Color32::WHITE),
                        )
                        .clicked();
                    if submit {
                        self.submit_search();
                    }
                    if self.icon_text_button(ui, "heart", SVG_HEART, ACCENT_LIGHT, "Liked", PANEL_LIGHT, TEXT) {
                        self.app.set_view(View::Search);
                        let h = self.handle.clone();
                        let _g = h.enter();
                        self.app.start_liked();
                    }
                    if ghost_button(ui, RichText::new("My playlists").color(TEXT)).clicked() {
                        self.app.set_view(View::Search);
                        let h = self.handle.clone();
                        let _g = h.enter();
                        self.app.start_playlists_index();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_button(ui, RichText::new("Help").color(TEXT)).clicked() {
                            self.show_help = true;
                        }
                        if self.icon_text_button(ui, "settings", SVG_SETTINGS, TEXT, "Settings", PANEL_LIGHT, TEXT) {
                            self.show_settings = true;
                        }
                    });
                });
            });

        self.draw_sidebar(ctx);
        self.draw_lyrics_panel(ctx);
        self.draw_player_bar(ctx);
        self.draw_center(ctx);
        self.draw_windows(ctx);
    }
}

fn apply_theme(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/fonts/Inter.ttf")),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".to_owned());
    ctx.set_fonts(fonts);

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = Color32::from_rgb(10, 10, 13);
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
    visuals.hyperlink_color = ACCENT_LIGHT;
    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.noninteractive.rounding = egui::Rounding::same(12.0);
    visuals.widgets.inactive.bg_fill = PANEL_LIGHT;
    visuals.widgets.inactive.weak_bg_fill = PANEL_LIGHT;
    visuals.widgets.inactive.rounding = egui::Rounding::same(999.0);
    visuals.widgets.hovered.bg_fill = PANEL_HOVER;
    visuals.widgets.hovered.rounding = egui::Rounding::same(999.0);
    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.rounding = egui::Rounding::same(999.0);
    visuals.widgets.open.bg_fill = PANEL_HOVER;
    visuals.widgets.open.rounding = egui::Rounding::same(999.0);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.button_padding = egui::vec2(14.0, 7.0);
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.scroll.bar_width = 10.0;
    style.spacing.scroll.floating = true;
    style.visuals.window_rounding = egui::Rounding::same(14.0);
    ctx.set_style(style);
}

pub fn run(config: Config, library: Library) -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1220.0, 780.0])
            .with_min_inner_size([920.0, 600.0])
            .with_title("yt-music"),
        ..Default::default()
    };
    match eframe::run_native(
        "yt-music",
        options,
        Box::new(move |cc| {
            apply_theme(&cc.egui_ctx);
            Ok(Box::new(GuiApp::new(cc, config, library)) as Box<dyn eframe::App>)
        }),
    ) {
        Ok(()) => Ok(()),
        Err(e) => Err(anyhow::anyhow!("GUI failed to start: {e}")),
    }
}
