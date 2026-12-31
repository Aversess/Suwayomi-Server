//! Full-window reader. Pages are decoded and sliced off the UI thread and only a small
//! window around the current position is kept in GPU memory.

use crate::app::{App, load_bytes};
use crate::model::ImageRef;
use crate::slicer::{self, Params};
use crate::store::ReaderMode;
use crate::theme::{ACCENT, MUTED, PANEL};
use eframe::egui::{self, Color32, ColorImage, Key, Rect, RichText, Sense, TextureHandle, TextureOptions, Ui, pos2, vec2};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_TEXTURE: u32 = 4096;
const KEEP_BEHIND: usize = 2;
const KEEP_AHEAD: usize = 3;
/// Height/width assumed for a page that is not loaded yet.
const PLACEHOLDER_ASPECT: f32 = 1.45;

pub struct Tile {
    texture: TextureHandle,
    size: egui::Vec2,
    blank: bool,
}

enum Page {
    Empty,
    Loading,
    Ready(Vec<Tile>),
    Failed(String),
}

pub struct Reader {
    pub token: u64,
    pub error: Option<String>,
    chapter: usize,
    title: String,
    sources: Vec<ImageRef>,
    pages: Vec<Page>,
    aspects: Vec<f32>,
    page: usize,
    /// Position inside the page: fraction of its height (strip) or slice index (paged).
    within: f32,
    slice: usize,
    ratio: f32,
    loaded: bool,
}

impl Reader {
    pub fn new(chapter: usize, title: String, page: usize) -> Self {
        static TOKEN: AtomicU64 = AtomicU64::new(1);
        Self {
            token: TOKEN.fetch_add(1, Ordering::Relaxed),
            error: None,
            chapter,
            title,
            sources: Vec::new(),
            pages: Vec::new(),
            aspects: Vec::new(),
            page,
            within: 0.0,
            slice: 0,
            ratio: 0.0,
            loaded: false,
        }
    }

    pub fn set_pages(&mut self, sources: Vec<ImageRef>) {
        self.pages = sources.iter().map(|_| Page::Empty).collect();
        self.aspects = vec![PLACEHOLDER_ASPECT; sources.len()];
        self.page = self.page.min(sources.len().saturating_sub(1));
        self.loaded = true;
        if sources.is_empty() {
            self.error = Some("Ce chapitre ne contient aucune page.".into());
        }
        self.sources = sources;
    }

    fn goto(&mut self, page: usize) {
        (self.page, self.within, self.slice) = (page.min(self.pages.len().saturating_sub(1)), 0.0, 0);
    }

    /// Moves by screen pixels in strip mode. Returns true when pushing past the end.
    fn scroll(&mut self, mut delta: f32, width: f32, viewport: f32) -> bool {
        let height = |r: &Self, i: usize| r.aspects[i] * width;
        let mut offset = self.within * height(self, self.page) + delta;
        delta = 0.0;
        while offset < delta && self.page > 0 {
            self.page -= 1;
            offset += height(self, self.page);
        }
        while offset >= height(self, self.page) && self.page + 1 < self.pages.len() {
            offset -= height(self, self.page);
            self.page += 1;
        }
        offset = offset.max(0.0);
        // Do not scroll further than the bottom of the last page.
        let mut left = -viewport;
        for i in self.page..self.pages.len() {
            left += height(self, i);
            if left > offset {
                break;
            }
        }
        let overshoot = offset > left.max(0.0) + 1.0 && self.page + 1 == self.pages.len();
        if self.page + 1 == self.pages.len() {
            offset = offset.min(left.max(0.0));
        }
        self.within = offset / height(self, self.page).max(1.0);
        overshoot
    }

    /// Next or previous slice in paged mode. Returns false at either end of the chapter.
    fn step(&mut self, forward: bool, skip_blank: bool) -> bool {
        let visible = |page: &Page| -> Vec<usize> {
            match page {
                Page::Ready(tiles) => (0..tiles.len()).filter(|&i| !(skip_blank && tiles[i].blank)).collect(),
                _ => Vec::new(),
            }
        };
        let here = visible(&self.pages[self.page]);
        let next = if forward {
            here.iter().copied().find(|&i| i > self.slice)
        } else {
            here.iter().copied().rev().find(|&i| i < self.slice)
        };
        if let Some(i) = next {
            self.slice = i;
        } else if forward && self.page + 1 < self.pages.len() {
            self.goto(self.page + 1);
        } else if !forward && self.page > 0 {
            self.goto(self.page - 1);
            // Resolved to the last slice once that page is available.
            self.slice = visible(&self.pages[self.page]).last().copied().unwrap_or(usize::MAX);
        } else {
            return false;
        }
        true
    }
}

fn request_pages(app: &mut App) {
    // Weak GPUs accept smaller textures than 4096; uploading a larger one aborts the program.
    let limit = app.ctx.input(|i| i.max_texture_side).clamp(512, MAX_TEXTURE as usize) as u32;
    let params = Params { target_ratio: app.settings.slice_ratio, max_height: limit };
    let engine = app.engine();
    let ctx = app.ctx.clone();
    let Some(r) = &mut app.reader else { return };
    // Re-slice when the setting changes.
    if r.ratio != params.target_ratio {
        r.ratio = params.target_ratio;
        r.pages.iter_mut().for_each(|p| *p = Page::Empty);
    }
    let window = r.page.saturating_sub(KEEP_BEHIND)..(r.page + KEEP_AHEAD + 1).min(r.pages.len());
    for (i, page) in r.pages.iter_mut().enumerate() {
        if !window.contains(&i) && matches!(page, Page::Ready(_)) {
            *page = Page::Empty;
        }
    }
    // Current page first, then ahead, then behind.
    let order = (r.page..window.end).chain((window.start..r.page).rev());
    let wanted: Vec<usize> = order.filter(|&i| matches!(r.pages[i], Page::Empty)).collect();
    let token = r.token;
    let jobs: Vec<(usize, ImageRef)> = wanted
        .into_iter()
        .map(|i| {
            r.pages[i] = Page::Loading;
            (i, r.sources[i].clone())
        })
        .collect();
    for (i, source) in jobs {
        let (engine, ctx) = (engine.clone(), ctx.clone());
        app.run_image_job(move || {
            let result = prepare(&source, engine, params, &ctx);
            Box::new(move |app| {
                let Some(r) = app.reader.as_mut().filter(|r| r.token == token && r.ratio == params.target_ratio) else {
                    return;
                };
                match result {
                    Ok((tiles, aspect)) => {
                        r.aspects[i] = aspect;
                        r.pages[i] = Page::Ready(tiles);
                    }
                    Err(e) => r.pages[i] = Page::Failed(e),
                }
            })
        });
    }
}

fn prepare(
    source: &ImageRef,
    engine: Option<Arc<crate::engine::Engine>>,
    params: Params,
    ctx: &egui::Context,
) -> Result<(Vec<Tile>, f32), String> {
    let bytes = load_bytes(source, engine.as_deref())?;
    let mut img = image::load_from_memory(&bytes).map_err(|e| format!("Image illisible : {e}"))?;
    if img.width() > params.max_height {
        img = img.resize(params.max_height, u32::MAX, image::imageops::FilterType::Triangle);
    }
    let rgba = img.into_rgba8();
    let width = rgba.width() as usize;
    let tiles = slicer::slice(&rgba, params)
        .into_iter()
        .map(|s| {
            let row = width * 4;
            let pixels = &rgba.as_raw()[s.y as usize * row..(s.y + s.height) as usize * row];
            let size = [width, s.height as usize];
            Tile {
                texture: ctx.load_texture("page", ColorImage::from_rgba_unmultiplied(size, pixels), TextureOptions::LINEAR),
                size: vec2(width as f32, s.height as f32),
                blank: s.blank,
            }
        })
        .collect();
    Ok((tiles, rgba.height() as f32 / width.max(1) as f32))
}

fn draw(ui: &Ui, tile: &Tile, rect: Rect) {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().image(tile.texture.id(), rect, uv, Color32::WHITE);
}

fn status(ui: &Ui, rect: Rect, page: &Page) {
    let text = match page {
        Page::Failed(e) => e.as_str(),
        _ => "Chargement…",
    };
    let y = rect.center().y.clamp(ui.max_rect().top() + 40.0, ui.max_rect().bottom() - 40.0);
    let font = egui::FontId::proportional(14.0);
    ui.painter().text(pos2(rect.center().x, y), egui::Align2::CENTER_CENTER, text, font, MUTED);
}

#[derive(PartialEq)]
enum Action {
    None,
    Close,
    NextChapter,
    PreviousChapter,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    request_pages(app);
    let chapters = app.details.as_ref().map_or(0, |d| d.chapters.len());
    let mut mode = app.settings.mode;
    let mut width_setting = app.settings.strip_width;
    let skip_blank = app.settings.skip_blank;
    let mut rtl = app.settings.right_to_left;
    let mut fullscreen = app.fullscreen;
    let Some(r) = &mut app.reader else { return };
    let before = (r.page, r.chapter);
    let mut action = Action::None;
    let mut retry = false;

    let bar = egui::Frame::new().fill(PANEL).inner_margin(10.0);
    egui::Panel::top("reader-top").frame(bar).show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.button("← Fermer").clicked() {
                action = Action::Close;
            }
            ui.label(RichText::new(&r.title).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.selectable_value(&mut mode, ReaderMode::Paged, "Page");
                ui.selectable_value(&mut mode, ReaderMode::Strip, "Bande");
                if ui.button("Plein écran (F)").clicked() {
                    fullscreen = !fullscreen;
                }
                if mode == ReaderMode::Paged {
                    ui.toggle_value(&mut rtl, "Droite → gauche");
                }
                if mode == ReaderMode::Strip {
                    ui.add(egui::Slider::new(&mut width_setting, 360.0..=1600.0).show_value(false).text("largeur"));
                }
            });
        });
    });
    egui::Panel::bottom("reader-bottom").frame(bar).show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.add_enabled(r.chapter > 0, egui::Button::new("⏮ Chapitre")).clicked() {
                action = Action::PreviousChapter;
            }
            if ui.add_enabled(r.chapter + 1 < chapters, egui::Button::new("Chapitre ⏭")).clicked() {
                action = Action::NextChapter;
            }
            if !r.pages.is_empty() {
                ui.label(format!("{} / {}", r.page + 1, r.pages.len()));
                let mut page = r.page;
                ui.spacing_mut().slider_width = (ui.available_width() - 20.0).max(80.0);
                ui.visuals_mut().selection.bg_fill = ACCENT;
                let slider = egui::Slider::new(&mut page, 0..=r.pages.len() - 1).show_value(false).trailing_fill(true);
                if ui.add(slider).changed() {
                    r.goto(page);
                }
            }
        });
    });

    let black = egui::Frame::new().fill(Color32::from_rgb(6, 6, 9));
    egui::CentralPanel::default().frame(black).show(ui, |ui| {
        let area = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(area, Sense::click_and_drag());
        ui.set_clip_rect(area);
        if let Some(error) = &r.error {
            ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, error, egui::FontId::proportional(15.0), MUTED);
            return;
        }
        if !r.loaded || r.pages.is_empty() {
            ui.put(Rect::from_center_size(area.center(), vec2(30.0, 30.0)), egui::Spinner::new());
            return;
        }
        let (next_key, prev_key, down, up, page_down, wheel, zoomless) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::Space),
                i.key_pressed(Key::ArrowLeft),
                i.key_down(Key::ArrowDown),
                i.key_down(Key::ArrowUp),
                i.key_pressed(Key::PageDown),
                i.smooth_scroll_delta().y,
                i.stable_dt.min(0.05),
            )
        });
        if matches!(r.pages[r.page], Page::Failed(_)) && ui.input(|i| i.key_pressed(Key::R)) {
            retry = true;
        }
        if ui.input(|i| i.key_pressed(Key::F) || i.key_pressed(Key::F11)) {
            fullscreen = !fullscreen;
        }
        // Ctrl + wheel zooms the strip.
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 {
            width_setting = (width_setting * zoom).clamp(360.0, 1600.0);
        }
        match mode {
            ReaderMode::Strip => {
                let width = width_setting.min(area.width());
                let mut delta = -wheel - response.drag_delta().y;
                if down || up {
                    delta += if down { 1.0 } else { -1.0 } * 1400.0 * zoomless;
                    ui.ctx().request_repaint();
                }
                if next_key || page_down {
                    delta += area.height() * 0.85;
                }
                if prev_key {
                    delta -= area.height() * 0.85;
                }
                let past_end = r.scroll(delta, width, area.height());
                if past_end && (next_key || page_down) && r.chapter + 1 < chapters {
                    action = Action::NextChapter;
                }
                let mut y = area.top() - r.within * r.aspects[r.page] * width;
                let x = area.center().x - width / 2.0;
                for i in r.page..r.pages.len() {
                    if y > area.bottom() {
                        break;
                    }
                    let height = r.aspects[i] * width;
                    let rect = Rect::from_min_size(pos2(x, y), vec2(width, height));
                    match &r.pages[i] {
                        Page::Ready(tiles) => {
                            let mut top = y;
                            for tile in tiles {
                                let h = tile.size.y / tile.size.x * width;
                                draw(ui, tile, Rect::from_min_size(pos2(x, top), vec2(width, h)));
                                top += h;
                            }
                        }
                        page => status(ui, rect, page),
                    }
                    y += height;
                }
            }
            ReaderMode::Paged => {
                let clicked = response.clicked().then(|| response.interact_pointer_pos()).flatten();
                // Right-to-left reading mirrors the arrows and the click zones.
                let (ahead, behind) = if rtl { (prev_key, next_key) } else { (next_key, prev_key) };
                let click_ahead = clicked.map(|p| (p.x > area.center().x) != rtl);
                let forward = ahead || page_down || wheel < -20.0 || click_ahead == Some(true);
                let backward = behind || wheel > 20.0 || click_ahead == Some(false);
                // One turn per wheel gesture, not one per frame of smooth scrolling.
                let now = ui.input(|i| i.time);
                let last: f64 = ui.data(|d| d.get_temp(response.id)).unwrap_or(0.0);
                let ready = wheel == 0.0 || now - last > 0.25;
                if ready && (forward || backward) {
                    ui.data_mut(|d| d.insert_temp(response.id, now));
                    if !r.step(forward, skip_blank) && forward && r.chapter + 1 < chapters {
                        action = Action::NextChapter;
                    }
                }
                match &r.pages[r.page] {
                    Page::Ready(tiles) if !tiles.is_empty() => {
                        r.slice = r.slice.min(tiles.len() - 1);
                        if skip_blank && tiles[r.slice].blank {
                            r.slice = tiles.iter().position(|t| !t.blank).unwrap_or(r.slice);
                        }
                        let tile = &tiles[r.slice];
                        let scale = (area.width() / tile.size.x).min(area.height() / tile.size.y);
                        draw(ui, tile, Rect::from_center_size(area.center(), tile.size * scale));
                        if tiles.len() > 1 {
                            let label = format!("tranche {} / {}", r.slice + 1, tiles.len());
                            let font = egui::FontId::proportional(12.0);
                            ui.painter().text(area.right_bottom() - vec2(10.0, 8.0), egui::Align2::RIGHT_BOTTOM, label, font, MUTED);
                        }
                    }
                    page => status(ui, area, page),
                }
            }
        }
    });

    if ui.input(|i| i.key_pressed(Key::Escape)) {
        if fullscreen { fullscreen = false } else { action = Action::Close }
    }
    if retry {
        r.pages[r.page] = Page::Empty;
    }
    let (chapter, page, total) = (r.chapter, r.page, r.pages.len());
    // The last page counts as read once it has actually been displayed.
    let finished = total > 0 && page + 1 == total && matches!(r.pages[page], Page::Ready(_));
    let finished_key = egui::Id::unique(("finished", r.token));
    let newly_finished = finished && !ui.data(|d| d.get_temp::<bool>(finished_key).unwrap_or(false));
    if newly_finished {
        ui.data_mut(|d| d.insert_temp(finished_key, true));
    }

    if rtl != app.settings.right_to_left {
        app.settings.right_to_left = rtl;
        app.mark_dirty();
    }
    if action == Action::Close {
        fullscreen = false;
    }
    if fullscreen != app.fullscreen {
        app.fullscreen = fullscreen;
        app.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
    }
    if mode != app.settings.mode || width_setting != app.settings.strip_width {
        (app.settings.mode, app.settings.strip_width) = (mode, width_setting);
        app.mark_dirty();
    }
    if total > 0 && ((page, chapter) != before || newly_finished) {
        app.save_progress(chapter, page, finished);
    }
    match action {
        Action::None => {}
        Action::Close => {
            app.reader = None;
            app.refresh_remote();
            app.refresh_feeds();
        }
        Action::NextChapter => app.open_chapter(chapter + 1),
        Action::PreviousChapter => app.open_chapter(chapter - 1),
    }
}
