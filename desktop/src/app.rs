//! Application state, background jobs and navigation.

use crate::engine::{Engine, Result};
use crate::local;
use crate::model::*;
use crate::store::{self, Progress, Settings};
use crate::theme;
use crate::ui::reader::Reader;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Work done off the UI thread returns a closure that applies its result to the app.
type Apply = Box<dyn FnOnce(&mut App) + Send>;
type Job = Box<dyn FnOnce() -> Apply + Send>;

struct Pool(Sender<Job>);

impl Pool {
    fn new(threads: usize, results: &Sender<Apply>, ctx: &egui::Context) -> Self {
        let (tx, rx) = channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..threads {
            let (rx, results, ctx) = (rx.clone(), results.clone(), ctx.clone());
            std::thread::spawn(move || {
                loop {
                    let job = rx.lock().unwrap().recv();
                    let Ok(job) = job else { break };
                    // A bad image or answer must not take a worker thread down with it.
                    let apply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or_else(|_| {
                        Box::new(|app: &mut App| app.toast("Une opération a échoué (détails dans crash.log)."))
                    });
                    if results.send(apply).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self(tx)
    }

    fn run(&self, job: impl FnOnce() -> Apply + Send + 'static) {
        let _ = self.0.send(Box::new(job));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Library,
    Updates,
    History,
    Search,
    Browse,
    Extensions,
    Downloads,
    Settings,
}

pub enum EngineState {
    Off(String),
    Starting,
    Ready(Arc<Engine>),
}

pub enum Cover {
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub struct Details {
    pub manga: Manga,
    pub chapters: Vec<Chapter>,
    pub loading: bool,
}

#[derive(Default)]
pub struct Browse {
    pub source: Option<Source>,
    pub source_filter: String,
    pub query: String,
    pub kind: &'static str,
    pub results: Vec<Manga>,
    pub page: u32,
    pub has_next: bool,
    pub filters: Vec<Filter>,
    pub show_filters: bool,
    pub loading: bool,
    generation: u64,
}

pub struct App {
    pub settings: Settings,
    pub tab: Tab,
    pub engine: EngineState,
    engine_generation: u64,
    pub local: Vec<Manga>,
    pub remote: Vec<Manga>,
    pub library_filter: String,
    pub history: Vec<Activity>,
    pub updates: Vec<Activity>,
    pub search_query: String,
    /// One entry per source searched; `None` while waiting.
    pub search_results: Vec<(Source, Option<Result<Vec<Manga>>>)>,
    search_generation: u64,
    pub server: Option<ServerSettings>,
    pub fullscreen: bool,
    pub chapter_filter: String,
    pub chapters_ascending: bool,
    /// Chapter to open as soon as the series opened from a feed has loaded.
    wanted_chapter: Option<ChapterKey>,
    pub categories: Vec<Category>,
    pub category: Option<i64>,
    pub new_category: String,
    pub preferences: Option<(Source, Vec<Preference>)>,
    pub downloads: Vec<Download>,
    pub downloader_running: bool,
    pub backup_path: String,
    downloads_polled: Option<Instant>,
    pub details: Option<Details>,
    pub reader: Option<Reader>,
    pub sources: Vec<Source>,
    pub browse: Browse,
    pub extensions: Vec<Extension>,
    pub extension_filter: String,
    pub extension_lang: String,
    pub extensions_loading: bool,
    pub busy_extensions: HashSet<String>,
    covers: HashMap<ImageRef, Cover>,
    toast: Option<(String, Instant)>,
    dirty_since: Option<Instant>,
    results: Receiver<Apply>,
    api: Pool,
    images: Pool,
    /// Single thread so progress updates reach the engine in order.
    sync: Pool,
    pub ctx: egui::Context,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::apply(&ctx);
        let (tx, results) = channel();
        let mut app = Self {
            settings: Settings::load(),
            tab: Tab::Home,
            engine: EngineState::Off(String::new()),
            engine_generation: 0,
            local: Vec::new(),
            remote: Vec::new(),
            library_filter: String::new(),
            history: Vec::new(),
            updates: Vec::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            search_generation: 0,
            server: None,
            fullscreen: false,
            chapter_filter: String::new(),
            chapters_ascending: false,
            wanted_chapter: None,
            categories: Vec::new(),
            category: None,
            new_category: String::new(),
            preferences: None,
            downloads: Vec::new(),
            downloader_running: false,
            backup_path: String::new(),
            downloads_polled: None,
            details: None,
            reader: None,
            sources: Vec::new(),
            browse: Browse::default(),
            extensions: Vec::new(),
            extension_filter: String::new(),
            extension_lang: "fr".into(),
            extensions_loading: false,
            busy_extensions: HashSet::new(),
            covers: HashMap::new(),
            toast: None,
            dirty_since: None,
            results,
            api: Pool::new(3, &tx, &ctx),
            images: Pool::new(4, &tx, &ctx),
            sync: Pool::new(1, &tx, &ctx),
            ctx,
        };
        app.scan_local();
        app.start_engine();
        app
    }

    pub fn toast(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), Instant::now()));
    }

    pub fn mark_dirty(&mut self) {
        self.dirty_since.get_or_insert_with(Instant::now);
    }

    pub fn engine(&self) -> Option<Arc<Engine>> {
        match &self.engine {
            EngineState::Ready(e) => Some(e.clone()),
            _ => None,
        }
    }

    /// Runs `work` against the engine and hands the result back to `done` on the UI thread.
    fn call<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&Engine) -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut App, Result<T>) + Send + 'static,
    ) {
        let Some(engine) = self.engine() else {
            return done(self, Err("Le moteur d'extensions n'est pas démarré (voir Réglages).".into()));
        };
        self.api.run(move || {
            let result = work(&engine);
            Box::new(move |app| done(app, result))
        });
    }

    pub fn scan_local(&mut self) {
        let dir = PathBuf::from(&self.settings.library_dir);
        self.covers.retain(|k, _| matches!(k, ImageRef::Url(_)));
        self.api.run(move || {
            let found = local::scan(&dir);
            Box::new(move |app| app.local = found)
        });
    }

    pub fn start_engine(&mut self) {
        if let Some(old) = self.engine() {
            old.stop();
        }
        self.engine_generation += 1;
        let generation = self.engine_generation;
        let url = self.settings.server_url.trim().to_owned();
        let java = self.settings.java.clone();
        let jar = PathBuf::from(self.settings.engine_jar.trim());
        self.remote.clear();
        self.sources.clear();
        self.extensions.clear();
        self.categories.clear();
        self.history.clear();
        self.updates.clear();
        self.server = None;
        self.search_results.clear();
        self.preferences = None;
        self.browse = Browse::default();
        if url.is_empty() && jar.as_os_str().is_empty() {
            self.engine = EngineState::Off("Aucun moteur configuré : seuls les fichiers locaux sont disponibles.".into());
            return;
        }
        self.engine = EngineState::Starting;
        self.api.run(move || {
            let started = if url.is_empty() {
                Engine::start(&java, &jar, &store::data_dir().join("engine"))
            } else {
                Engine::connect(&url)
            };
            Box::new(move |app| {
                // A newer start replaced this one; dropping the engine stops it.
                if generation != app.engine_generation {
                    return;
                }
                match started {
                    Ok(engine) => {
                        app.engine = EngineState::Ready(Arc::new(engine));
                        app.refresh_remote();
                        app.refresh_feeds();
                    }
                    Err(e) => app.engine = EngineState::Off(e),
                }
            })
        });
    }

    pub fn refresh_remote(&mut self) {
        self.call(
            |e| Ok((e.library()?, e.sources()?, e.categories()?)),
            |app, result| match result {
                Ok((library, sources, categories)) => (app.remote, app.sources, app.categories) = (library, sources, categories),
                Err(e) => app.toast(e),
            },
        );
    }

    /// Cached cover texture, requesting it on first use.
    pub fn cover(&mut self, image: &ImageRef) -> Option<TextureHandle> {
        match self.covers.get(image) {
            Some(Cover::Ready(t)) => return Some(t.clone()),
            Some(_) => return None,
            None => {}
        }
        self.covers.insert(image.clone(), Cover::Loading);
        let (key, engine, ctx) = (image.clone(), self.engine(), self.ctx.clone());
        self.images.run(move || {
            let texture = load_bytes(&key, engine.as_deref())
                .and_then(|b| image::load_from_memory(&b).map_err(|e| e.to_string()))
                .map(|img| {
                    let small = img.thumbnail(360, 540).to_rgba8();
                    let size = [small.width() as usize, small.height() as usize];
                    ctx.load_texture("cover", ColorImage::from_rgba_unmultiplied(size, &small), TextureOptions::LINEAR)
                });
            Box::new(move |app| {
                app.covers.insert(key, texture.map_or(Cover::Failed, Cover::Ready));
            })
        });
        None
    }

    pub fn run_image_job(&self, job: impl FnOnce() -> Apply + Send + 'static) {
        self.images.run(job);
    }

    // ----- series -----

    pub fn open_manga(&mut self, manga: Manga) {
        let key = manga.key.clone();
        self.details = Some(Details { manga, chapters: Vec::new(), loading: true });
        match key {
            MangaKey::Local(path) => {
                let mut chapters = local::chapters(&path);
                for c in &mut chapters {
                    if let ChapterKey::Local(p) = &c.key
                        && let Some(progress) = self.settings.progress.get(&*p.to_string_lossy())
                    {
                        (c.read, c.last_page) = (progress.read, progress.page);
                    }
                }
                if let Some(d) = &mut self.details {
                    (d.chapters, d.loading) = (chapters, false);
                }
                self.open_wanted();
            }
            MangaKey::Remote(id) => self.call(
                move |e| e.details(id),
                move |app, result| {
                    let Some(d) = app.details.as_mut().filter(|d| d.manga.key == MangaKey::Remote(id)) else { return };
                    d.loading = false;
                    match result {
                        Ok((manga, chapters, warning)) => {
                            (d.manga, d.chapters) = (manga, chapters);
                            if let Some(w) = warning {
                                app.toast(format!("Actualisation impossible : {w}"));
                            }
                        }
                        Err(e) => app.toast(e),
                    }
                    app.open_wanted();
                },
            ),
        }
    }

    pub fn resume(&mut self, activity: &Activity) {
        self.wanted_chapter = Some(activity.chapter.clone());
        self.open_manga(activity.manga.clone());
    }

    fn open_wanted(&mut self) {
        let Some(wanted) = self.wanted_chapter.take() else { return };
        if let Some(i) = self.details.as_ref().and_then(|d| d.chapters.iter().position(|c| c.key == wanted)) {
            self.open_chapter(i);
        }
    }

    pub fn refresh_feeds(&mut self) {
        if self.engine().is_none() {
            return;
        }
        self.call(
            |e| Ok((e.history()?, e.updates()?)),
            |app, result| match result {
                Ok((history, updates)) => (app.history, app.updates) = (history, updates),
                Err(e) => app.toast(e),
            },
        );
    }

    /// Engine and local reading history, newest first.
    pub fn full_history(&self) -> Vec<Activity> {
        let local = self.settings.history.iter().filter_map(|h| {
            let manga = self.local.iter().find(|m| m.key == MangaKey::Local(h.series.clone()))?;
            let progress = self.settings.progress.get(&*h.chapter.to_string_lossy()).copied().unwrap_or_default();
            Some(Activity {
                manga: manga.clone(),
                chapter: ChapterKey::Local(h.chapter.clone()),
                name: h.chapter.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                page: progress.page,
                read: progress.read,
                time: h.time,
            })
        });
        let mut all: Vec<Activity> = self.history.iter().cloned().chain(local).collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.time));
        all
    }

    pub fn mark_chapters(&mut self, ids: Vec<i64>, read: Option<bool>, bookmarked: Option<bool>) {
        let mut patch = serde_json::Map::new();
        if let Some(r) = read {
            patch.insert("isRead".into(), r.into());
            patch.insert("lastPageRead".into(), 0.into());
        }
        if let Some(b) = bookmarked {
            patch.insert("isBookmarked".into(), b.into());
        }
        self.apply_marks(|c| matches!(c.key, ChapterKey::Remote(id) if ids.contains(&id)), read, bookmarked);
        self.engine_action(move |e| e.mark_chapters(&ids, patch.into()));
    }

    pub fn mark_local(&mut self, path: PathBuf, read: bool) {
        self.apply_marks(|c| c.key == ChapterKey::Local(path.clone()), Some(read), None);
        self.settings.progress.insert(path.to_string_lossy().into_owned(), Progress { page: 0, read });
        self.mark_dirty();
    }

    fn apply_marks(&mut self, wanted: impl Fn(&Chapter) -> bool, read: Option<bool>, bookmarked: Option<bool>) {
        for c in self.details.iter_mut().flat_map(|d| &mut d.chapters).filter(|c| wanted(c)) {
            if let Some(r) = read {
                (c.read, c.last_page) = (r, 0);
            }
            if let Some(b) = bookmarked {
                c.bookmarked = b;
            }
        }
    }

    /// Searches every source of the chosen language at once.
    pub fn global_search(&mut self) {
        let query = self.search_query.trim().to_owned();
        let Some(engine) = self.engine() else { return };
        if query.is_empty() {
            return;
        }
        self.search_generation += 1;
        let generation = self.search_generation;
        let lang = self.extension_lang.clone();
        let sources: Vec<Source> =
            self.sources.iter().filter(|s| lang.is_empty() || s.lang == lang || s.lang == "all").take(30).cloned().collect();
        self.search_results = sources.iter().map(|s| (s.clone(), None)).collect();
        for (i, source) in sources.into_iter().enumerate() {
            let (engine, query) = (engine.clone(), query.clone());
            self.api.run(move || {
                let found = engine.browse(&source.id, "SEARCH", &query, 1, &[]).map(|r| r.0);
                Box::new(move |app| {
                    if generation == app.search_generation
                        && let Some(slot) = app.search_results.get_mut(i)
                    {
                        slot.1 = Some(found);
                    }
                })
            });
        }
    }

    pub fn load_server_settings(&mut self) {
        self.server = Some(ServerSettings::default());
        self.call(Engine::server_settings, |app, result| match result {
            Ok(s) => app.server = Some(s),
            Err(e) => app.toast(e),
        });
    }

    pub fn save_server_settings(&mut self) {
        let Some(s) = self.server.clone() else { return };
        self.call(
            move |e| e.save_server_settings(&s),
            |app, result| match result {
                Ok(()) => app.toast("Réglages du moteur enregistrés."),
                Err(e) => app.toast(e),
            },
        );
    }

    pub fn toggle_library(&mut self, id: i64, value: bool) {
        self.call(
            move |e| e.set_in_library(id, value),
            move |app, result| match result {
                Ok(()) => {
                    if let Some(d) = app.details.as_mut().filter(|d| d.manga.key == MangaKey::Remote(id)) {
                        d.manga.in_library = value;
                    }
                    app.refresh_remote();
                }
                Err(e) => app.toast(e),
            },
        );
    }

    // ----- reader -----

    pub fn open_chapter(&mut self, index: usize) {
        let Some(chapter) = self.details.as_ref().and_then(|d| d.chapters.get(index)).cloned() else { return };
        if let (Some(MangaKey::Local(series)), ChapterKey::Local(path)) = (self.details.as_ref().map(|d| d.manga.key.clone()), &chapter.key) {
            self.settings.remember(series, path.clone());
            self.mark_dirty();
        }
        let resume = if chapter.read { 0 } else { chapter.last_page };
        let reader = Reader::new(index, chapter.name.clone(), resume);
        let token = reader.token;
        self.reader = Some(reader);
        let done = move |app: &mut App, pages: Result<Vec<ImageRef>>| {
            let Some(r) = app.reader.as_mut().filter(|r| r.token == token) else { return };
            match pages {
                Ok(pages) => r.set_pages(pages),
                Err(e) => r.error = Some(e),
            }
        };
        match chapter.key {
            ChapterKey::Local(path) => self.api.run(move || {
                let pages = local::pages(Path::new(&path)).map_err(|e| e.to_string());
                Box::new(move |app| done(app, pages))
            }),
            ChapterKey::Remote(id) => self.call(move |e| e.pages(id), done),
        }
    }

    pub fn save_progress(&mut self, chapter: usize, page: usize, read: bool) {
        let Some(c) = self.details.as_mut().and_then(|d| d.chapters.get_mut(chapter)) else { return };
        // Re-reading never un-marks a finished chapter.
        let read = read || c.read;
        (c.last_page, c.read) = (page, read);
        match c.key.clone() {
            ChapterKey::Local(path) => {
                self.settings.progress.insert(path.to_string_lossy().into_owned(), Progress { page, read });
                self.mark_dirty();
            }
            ChapterKey::Remote(id) => {
                let Some(engine) = self.engine() else { return };
                self.sync.run(move || {
                    let result = engine.set_progress(id, page, read);
                    Box::new(move |app| {
                        if let Err(e) = result {
                            app.toast(format!("Progression non enregistrée : {e}"));
                        }
                    })
                });
            }
        }
    }

    // ----- sources & extensions -----

    pub fn browse(&mut self, page: u32) {
        let Some(source) = self.browse.source.clone() else { return };
        self.browse.generation += 1;
        let generation = self.browse.generation;
        self.browse.loading = true;
        if page == 1 {
            self.browse.results.clear();
        }
        let (kind, query) = (self.browse.kind, self.browse.query.clone());
        let filters = crate::engine::extra::filter_changes(&self.browse.filters);
        self.call(
            move |e| e.browse(&source.id, kind, &query, page, &filters),
            move |app, result| {
                if generation != app.browse.generation {
                    return;
                }
                app.browse.loading = false;
                match result {
                    Ok((mangas, has_next)) => {
                        app.browse.results.extend(mangas);
                        (app.browse.page, app.browse.has_next) = (page, has_next);
                    }
                    Err(e) => app.toast(e),
                }
            },
        );
    }

    pub fn load_extensions(&mut self, add_repo: Option<String>) {
        self.extensions_loading = true;
        self.call(
            move |e| {
                if let Some(url) = add_repo {
                    e.add_repo(&url)?;
                }
                e.extensions()
            },
            |app, result| {
                app.extensions_loading = false;
                match result {
                    Ok(list) => app.extensions = list,
                    Err(e) => app.toast(e),
                }
            },
        );
    }

    pub fn change_extension(&mut self, pkg: String, action: &'static str) {
        self.busy_extensions.insert(pkg.clone());
        let id = pkg.clone();
        self.call(
            move |e| e.change_extension(&id, action),
            move |app, result| {
                app.busy_extensions.remove(&pkg);
                if let Err(e) = result {
                    app.toast(e);
                }
                app.load_extensions(None);
                app.refresh_remote();
            },
        );
    }

    /// A change on the engine, followed by a library refresh.
    pub fn engine_action(&mut self, work: impl FnOnce(&Engine) -> Result<()> + Send + 'static) {
        self.call(work, |app, result| {
            if let Err(e) = result {
                app.toast(e);
            }
            app.downloads_polled = None;
            app.refresh_remote();
        });
    }

    pub fn open_source(&mut self, source: Source) {
        let id = source.id.clone();
        self.browse.source = Some(source);
        self.browse.kind = "POPULAR";
        self.browse.query.clear();
        self.browse.filters.clear();
        self.browse(1);
        let wanted = id.clone();
        self.call(
            move |e| e.filters(&id),
            move |app, result| {
                if app.browse.source.as_ref().is_some_and(|s| s.id == wanted) {
                    match result {
                        Ok(filters) => app.browse.filters = filters,
                        Err(e) => app.toast(e),
                    }
                }
            },
        );
    }

    pub fn open_preferences(&mut self, source: Source) {
        let id = source.id.clone();
        self.preferences = Some((source, Vec::new()));
        self.call(move |e| e.preferences(&id), Self::preferences_loaded);
    }

    pub fn set_preference(&mut self, position: usize, kind: PreferenceKind) {
        let Some((source, _)) = &self.preferences else { return };
        let id = source.id.clone();
        self.call(move |e| e.set_preference(&id, position, &kind), Self::preferences_loaded);
    }

    fn preferences_loaded(&mut self, result: Result<Vec<Preference>>) {
        match result {
            Ok(list) => {
                if let Some((_, current)) = &mut self.preferences {
                    *current = list;
                }
            }
            Err(e) => self.toast(e),
        }
    }

    /// Refreshes the queue about once a second while it is on screen.
    pub fn poll_downloads(&mut self) {
        self.ctx.request_repaint_after(Duration::from_secs(1));
        if self.downloads_polled.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        self.downloads_polled = Some(Instant::now());
        self.call(Engine::downloads, |app, result| match result {
            Ok((running, queue)) => (app.downloader_running, app.downloads) = (running, queue),
            Err(e) => app.toast(e),
        });
    }

    pub fn save_backup(&mut self) {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let path = store::data_dir().join(format!("sauvegarde-{stamp}.tachibk"));
        self.call(
            move |e| {
                let bytes = e.create_backup()?;
                std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                Ok(path)
            },
            |app, result| match result {
                Ok(path) => app.toast(format!("Sauvegarde : {}", path.display())),
                Err(e) => app.toast(e),
            },
        );
    }

    pub fn restore_backup(&mut self) {
        let path = PathBuf::from(self.backup_path.trim().trim_matches('"'));
        self.call(
            move |e| e.restore_backup(&std::fs::read(&path).map_err(|e| e.to_string())?),
            |app, result| match result {
                Ok(()) => app.toast("Restauration lancée, actualisez la bibliothèque dans un instant."),
                Err(e) => app.toast(e),
            },
        );
    }

    fn show_toast(&mut self, ctx: &egui::Context) {
        let Some((message, at)) = &self.toast else { return };
        if at.elapsed() > Duration::from_secs(6) {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::unique("toast")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -60.0]).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::new().fill(theme::HOVER).corner_radius(theme::RADIUS).inner_margin(14.0).show(ui, |ui| {
                ui.set_max_width(520.0);
                ui.label(message);
            });
        });
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(apply) = self.results.try_recv() {
            apply(self);
        }
        // Batch progress writes instead of hitting the disk on every page turn.
        if self.dirty_since.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
            self.dirty_since = None;
            if let Err(e) = self.settings.save() {
                self.toast(format!("Impossible d'enregistrer : {e}"));
            }
        } else if self.dirty_since.is_some() {
            ctx.request_repaint_after(Duration::from_secs(2));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.reader.is_some() {
            crate::ui::reader::show(self, ui);
        } else {
            crate::ui::shell(self, ui);
        }
        self.show_toast(&ui.ctx().clone());
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.settings.save();
        crate::engine::kill_all();
    }
}

pub fn load_bytes(image: &ImageRef, engine: Option<&Engine>) -> Result<Vec<u8>> {
    match image {
        ImageRef::File(p) => std::fs::read(p).map_err(|e| e.to_string()),
        ImageRef::Zip(archive, name) => local::read_zip(archive, name).map_err(|e| e.to_string()),
        ImageRef::Url(url) => engine.ok_or("Moteur arrêté")?.download(url),
    }
}
