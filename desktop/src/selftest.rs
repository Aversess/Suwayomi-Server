//! `--selftest`: drives the bundled engine end to end, used by CI on the packaged app.

use crate::engine::{Engine, Result};
use crate::model::{ChapterKey, ImageRef, MangaKey};
use crate::slicer::{self, Params};
use crate::store::{self, Settings};
use std::path::Path;

pub fn run() -> i32 {
    let result = steps();
    crate::engine::kill_all();
    match result {
        Ok(()) => {
            println!("SELFTEST OK");
            0
        }
        Err(e) => {
            println!("SELFTEST FAILED: {e}");
            1
        }
    }
}

fn steps() -> Result<()> {
    let settings = Settings::load();
    let engine = if settings.server_url.is_empty() {
        Engine::start(&settings.java, Path::new(&settings.engine_jar), &store::data_dir().join("engine"))?
    } else {
        Engine::connect(&settings.server_url)?
    };
    println!("ok engine started");
    engine.library()?;
    engine.categories()?;
    engine.create_category("selftest")?;
    let category = engine.categories()?.into_iter().find(|c| c.name == "selftest").ok_or("category missing")?;
    engine.delete_category(category.id)?;
    println!("ok categories");
    engine.downloads()?;
    engine.history()?;
    engine.updates()?;
    let server = engine.server_settings()?;
    engine.save_server_settings(&server)?;
    println!("ok history, updates, engine settings");
    println!("ok downloads, backup {} bytes", engine.create_backup()?.len());

    // Third-party network from here on.
    engine.add_repo(&settings.repo_url)?;
    let extensions = engine.extensions()?;
    println!("ok repository: {} extensions", extensions.len());
    let pkg = "eu.kanade.tachiyomi.extension.all.mangadex";
    engine.change_extension(pkg, "install")?;
    let sources = engine.sources()?;
    let source = sources.iter().find(|s| s.lang == "en").or(sources.first()).ok_or("no source after install")?;
    println!("ok installed {}", source.name);
    println!("ok {} filters, {} preferences", engine.filters(&source.id)?.len(), engine.preferences(&source.id)?.len());
    let (mangas, _) = engine.browse(&source.id, "POPULAR", "", 1, &[])?;
    println!("ok popular: {}", mangas.len());
    for manga in mangas.iter().take(5) {
        let MangaKey::Remote(id) = manga.key else { continue };
        let (_, chapters, _) = engine.details(id)?;
        let Some(ChapterKey::Remote(chapter)) = chapters.first().map(|c| c.key.clone()) else { continue };
        let pages = engine.pages(chapter)?;
        let Some(ImageRef::Url(url)) = pages.first() else { continue };
        let image = image::load_from_memory(&engine.download(url)?).map_err(|e| e.to_string())?.into_rgba8();
        let slices = slicer::slice(&image, Params { target_ratio: 1.5, max_height: 4096 });
        engine.set_progress(chapter, 0, false)?;
        engine.set_in_library(id, true)?;
        engine.mark_chapters(&[chapter], serde_json::json!({ "isRead": true, "isBookmarked": true }))?;
        let (history, updates, library) = (engine.history()?, engine.updates()?, engine.library()?);
        if history.is_empty() || updates.is_empty() || library.is_empty() {
            return Err(format!("empty feeds: {} {} {}", history.len(), updates.len(), library.len()));
        }
        engine.download_chapters(&[chapter])?;
        engine.restore_backup(&engine.create_backup()?)?;
        println!("ok library, marks, history {}, updates {}, download, restore", history.len(), updates.len());
        println!("ok read a page of {} ({} slices)", manga.title, slices.len());
        return Ok(());
    }
    Err("no readable chapter".into())
}
