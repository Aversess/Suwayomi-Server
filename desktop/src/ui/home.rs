//! Landing page: a featured series, what you were reading and the latest chapters.

use super::widgets::*;
use crate::app::{App, Tab};
use crate::model::*;
use crate::theme::{ACCENT, MUTED, PANEL, TEXT};
use eframe::egui::{self, Color32, Rect, RichText, ScrollArea, Sense, Ui, vec2};

fn banner(app: &mut App, ui: &mut Ui, manga: &Manga, resume: Option<&Activity>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 270.0), Sense::hover());
    ui.painter().rect_filled(rect, 16.0, PANEL);
    // The cover, stretched and darkened, as a backdrop.
    paint_cover(app, ui, rect, manga, Color32::from_gray(45));
    let cover = Rect::from_min_size(rect.min + vec2(26.0, 25.0), vec2(150.0, 220.0));
    paint_cover(app, ui, cover, manga, Color32::WHITE);
    let area = Rect::from_min_max(rect.min + vec2(204.0, 28.0), rect.max - vec2(24.0, 20.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    let ui = &mut child;
    ui.label(RichText::new(if resume.is_some() { "REPRENDRE LA LECTURE" } else { "À LA UNE" }).color(ACCENT).strong().size(12.0));
    ui.add(egui::Label::new(RichText::new(&manga.title).size(30.0).strong().color(Color32::WHITE)).truncate());
    if let Some(a) = resume {
        ui.label(RichText::new(format!("{} · page {}", a.name, a.page + 1)).color(TEXT));
    }
    let summary: String = manga.description.chars().take(230).collect();
    ui.label(RichText::new(summary).color(Color32::from_gray(205)));
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if let Some(a) = resume
            && ui.add(primary("▶  Continuer")).clicked()
        {
            app.resume(a);
        }
        if ui.button("Voir la fiche").clicked() {
            app.open_manga(manga.clone());
        }
    });
}

/// Horizontal strip of cards. Returns the index of the clicked one.
fn strip(app: &mut App, ui: &mut Ui, id: &str, items: &[(Manga, String)]) -> Option<usize> {
    let mut clicked = None;
    ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for (i, (manga, line)) in items.iter().enumerate() {
                if card(app, ui, manga, line, 150.0) {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let history = app.full_history();
    let library: Vec<Manga> = app.remote.iter().chain(&app.local).cloned().collect();
    let featured = history.first().map(|a| a.manga.clone()).or_else(|| library.first().cloned());
    let Some(featured) = featured else {
        empty(ui, "Bienvenue ! Votre bibliothèque est vide.");
        ui.vertical_centered(|ui| {
            if ui.add(primary("Ajouter des extensions")).clicked() {
                super::go(app, Tab::Extensions);
            }
        });
        return;
    };
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        banner(app, ui, &featured, history.first());
        if !history.is_empty() {
            ui.add_space(18.0);
            ui.horizontal(|ui| section(ui, "Continuer la lecture"));
            let items: Vec<_> = history.iter().take(15).map(|a| (a.manga.clone(), a.name.clone())).collect();
            if let Some(i) = strip(app, ui, "continue", &items) {
                app.resume(&history[i]);
            }
        }
        if !app.updates.is_empty() {
            ui.add_space(14.0);
            ui.horizontal(|ui| section(ui, "Derniers chapitres"));
            let updates: Vec<Activity> = app.updates.iter().take(20).cloned().collect();
            let items: Vec<_> = updates.iter().map(|a| (a.manga.clone(), format!("{} · {}", a.name, ago(a.time)))).collect();
            if let Some(i) = strip(app, ui, "updates", &items) {
                app.open_manga(updates[i].manga.clone());
            }
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            section(ui, "Ma bibliothèque");
            ui.label(RichText::new(format!("{} séries", library.len())).color(MUTED));
        });
        if let Some(manga) = grid(app, ui, &library) {
            app.open_manga(manga);
        }
    });
}
