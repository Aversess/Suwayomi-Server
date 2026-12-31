use super::extra;
use super::widgets::*;
use crate::app::App;
use crate::model::Manga;
use crate::store::LibrarySort;
use eframe::egui::{ComboBox, ScrollArea, Ui};

pub fn show(app: &mut App, ui: &mut Ui) {
    let mut refresh = false;
    let before = (app.settings.sort, app.settings.only_unread, app.settings.only_downloaded);
    header(ui, "Bibliothèque", |ui| {
        refresh = ui.button("Actualiser").clicked();
        let sort = &mut app.settings.sort;
        let name = |s| match s {
            LibrarySort::Title => "Titre",
            LibrarySort::Unread => "Non lus",
            LibrarySort::Added => "Ajout récent",
        };
        ComboBox::from_id_salt("sort").selected_text(name(*sort)).show_ui(ui, |ui| {
            for s in [LibrarySort::Title, LibrarySort::Unread, LibrarySort::Added] {
                ui.selectable_value(sort, s, name(s));
            }
        });
        ui.toggle_value(&mut app.settings.only_downloaded, "Téléchargés");
        ui.toggle_value(&mut app.settings.only_unread, "Non lus");
        text_field(ui, &mut app.library_filter, "Filtrer…", 200.0);
    });
    if before != (app.settings.sort, app.settings.only_unread, app.settings.only_downloaded) {
        app.mark_dirty();
    }
    if refresh {
        app.scan_local();
        if app.engine().is_some() {
            app.refresh_remote();
        }
    }
    extra::categories(app, ui);
    let s = &app.settings;
    let mut shown: Vec<Manga> = app
        .remote
        .iter()
        .chain(&app.local)
        .filter(|m| matches(&m.title, &app.library_filter))
        .filter(|m| app.category.is_none_or(|c| m.categories.contains(&c)))
        .filter(|m| (!s.only_unread || m.unread > 0) && (!s.only_downloaded || m.downloads > 0))
        .cloned()
        .collect();
    match s.sort {
        LibrarySort::Title => shown.sort_by_cached_key(|m| m.title.to_lowercase()),
        LibrarySort::Unread => shown.sort_by_key(|m| std::cmp::Reverse(m.unread)),
        LibrarySort::Added => shown.sort_by_key(|m| std::cmp::Reverse(m.added)),
    }
    if shown.is_empty() {
        empty(ui, "Aucune série à afficher.\nAjoutez-en depuis Explorer, ou indiquez votre dossier dans Réglages.");
        return;
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if let Some(manga) = grid(app, ui, &shown) {
            app.open_manga(manga);
        }
    });
}
