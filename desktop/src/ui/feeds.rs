//! Updates, history and search across every source.

use super::widgets::*;
use crate::app::App;
use crate::model::Activity;
use crate::theme::MUTED;
use eframe::egui::{RichText, ScrollArea, Ui};

fn list(app: &mut App, ui: &mut Ui, items: &[Activity], resume_on_click: bool) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for a in items {
            let detail = if resume_on_click && !a.read { format!("{} · page {}", a.name, a.page + 1) } else { a.name.clone() };
            let (row, cover) = feed_row(app, ui, &a.manga, &detail, &ago(a.time), a.read);
            if row {
                app.resume(a);
            } else if cover {
                app.open_manga(a.manga.clone());
            }
        }
    });
}

pub fn updates(app: &mut App, ui: &mut Ui) {
    let mut check = false;
    header(ui, "Nouveaux chapitres", |ui| {
        check = ui.add(primary("Vérifier maintenant")).clicked();
        if ui.button("Actualiser").clicked() {
            app.refresh_feeds();
        }
    });
    if check {
        app.engine_action(|e| e.update_library());
        app.toast("Vérification lancée. Actualisez dans un instant.");
    }
    let items = app.updates.clone();
    if items.is_empty() {
        empty(ui, "Aucun chapitre. Ajoutez des séries en ligne à votre bibliothèque.");
    }
    list(app, ui, &items, false);
}

pub fn history(app: &mut App, ui: &mut Ui) {
    header(ui, "Historique", |_| {});
    let items = app.full_history();
    if items.is_empty() {
        empty(ui, "Rien de lu pour l'instant.");
    }
    list(app, ui, &items, true);
}

pub fn search(app: &mut App, ui: &mut Ui) {
    header(ui, "Recherche dans toutes les sources", |_| {});
    if app.search_results.is_empty() {
        empty(ui, "Tapez un titre en haut puis Entrée. La langue suit celle choisie dans Extensions.");
        return;
    }
    let mut open = None;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for (source, result) in app.search_results.clone() {
            ui.horizontal(|ui| section(ui, &source.name));
            match result {
                None => {
                    ui.spinner();
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(MUTED));
                }
                Some(Ok(found)) if found.is_empty() => {
                    ui.label(RichText::new("Aucun résultat").color(MUTED));
                }
                Some(Ok(found)) => {
                    ScrollArea::horizontal().id_salt(&source.id).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for manga in found.iter().take(20) {
                                if card(app, ui, manga, "", 135.0) {
                                    open = Some(manga.clone());
                                }
                            }
                        });
                    });
                }
            }
            ui.add_space(10.0);
        }
    });
    if let Some(manga) = open {
        app.open_manga(manga);
    }
}
