//! Series page: banner, actions and chapter list.

use super::widgets::*;
use crate::app::App;
use crate::model::*;
use crate::theme::{ACCENT, CARD, HOVER, MUTED, PANEL, RADIUS, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, ScrollArea, Sense, Ui, vec2};

fn remote_id(c: &Chapter) -> Option<i64> {
    match c.key {
        ChapterKey::Remote(id) => Some(id),
        ChapterKey::Local(_) => None,
    }
}

fn actions(app: &mut App, ui: &mut Ui, manga: &Manga, chapters: &[Chapter], open: &mut Option<usize>) {
    let next = chapters.iter().position(|c| !c.read);
    ui.horizontal_wrapped(|ui| {
        if let Some(i) = next.or((!chapters.is_empty()).then_some(0)) {
            let started = chapters.iter().any(|c| c.read || c.last_page > 0);
            if ui.add(primary(if started { "▶  Reprendre" } else { "▶  Commencer" })).clicked() {
                *open = Some(i);
            }
        }
        let MangaKey::Remote(id) = manga.key else { return };
        let label = if manga.in_library { "✔ Dans la bibliothèque" } else { "+ Ajouter à la bibliothèque" };
        if ui.button(label).clicked() {
            app.toggle_library(id, !manga.in_library);
        }
        if manga.in_library && !app.categories.is_empty() {
            ui.menu_button("Catégories", |ui| {
                for c in app.categories.clone() {
                    let mut member = manga.categories.contains(&c.id);
                    if ui.checkbox(&mut member, &c.name).changed() {
                        if let Some(d) = &mut app.details {
                            d.manga.categories.retain(|x| *x != c.id);
                            if member {
                                d.manga.categories.push(c.id);
                            }
                        }
                        app.engine_action(move |e| e.set_category(id, c.id, member));
                    }
                }
            });
        }
        let missing: Vec<i64> = chapters.iter().filter(|c| !c.read && !c.downloaded).filter_map(remote_id).collect();
        if !missing.is_empty() && ui.button("⬇ Télécharger les non lus").clicked() {
            app.toast(format!("{} chapitre(s) ajoutés à la file", missing.len()));
            app.engine_action(move |e| e.download_chapters(&missing));
        }
        if ui.button("Tout marquer lu").clicked() {
            app.mark_chapters(chapters.iter().filter_map(remote_id).collect(), Some(true), None);
        }
    });
}

fn chapter_menu(app: &mut App, response: &egui::Response, chapters: &[Chapter], i: usize) {
    let chapter = &chapters[i];
    response.context_menu(|ui| {
        let read_label = if chapter.read { "Marquer non lu" } else { "Marquer lu" };
        match &chapter.key {
            ChapterKey::Local(path) => {
                if ui.button(read_label).clicked() {
                    app.mark_local(path.clone(), !chapter.read);
                    ui.close();
                }
            }
            ChapterKey::Remote(id) => {
                let id = *id;
                if ui.button(read_label).clicked() {
                    app.mark_chapters(vec![id], Some(!chapter.read), None);
                    ui.close();
                }
                if ui.button("Marquer les précédents comme lus").clicked() {
                    app.mark_chapters(chapters[..i].iter().filter_map(remote_id).collect(), Some(true), None);
                    ui.close();
                }
                let mark = if chapter.bookmarked { "Retirer le marque-page" } else { "Ajouter un marque-page" };
                if ui.button(mark).clicked() {
                    app.mark_chapters(vec![id], None, Some(!chapter.bookmarked));
                    ui.close();
                }
                let label = if chapter.downloaded { "Supprimer le téléchargement" } else { "Télécharger" };
                if ui.button(label).clicked() {
                    if chapter.downloaded {
                        app.engine_action(move |e| e.delete_download(id));
                    } else {
                        app.engine_action(move |e| e.download_chapters(&[id]));
                    }
                    ui.close();
                }
            }
        }
    });
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(d) = &app.details else { return };
    let (manga, loading, chapters) = (d.manga.clone(), d.loading, d.chapters.clone());
    if ui.button("← Retour").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.details = None;
        return;
    }
    ui.add_space(8.0);
    let next = chapters.iter().position(|c| !c.read);
    let mut open = None;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 300.0), Sense::hover());
        ui.painter().rect_filled(rect, 16.0, PANEL);
        paint_cover(app, ui, rect, &manga, Color32::from_gray(38));
        let cover = Rect::from_min_size(rect.min + vec2(24.0, 24.0), vec2(170.0, 252.0));
        paint_cover(app, ui, cover, &manga, Color32::WHITE);
        let area = Rect::from_min_max(rect.min + vec2(218.0, 30.0), rect.max - vec2(24.0, 20.0));
        let mut banner = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let title = banner.add(egui::Label::new(RichText::new(&manga.title).size(28.0).strong().color(Color32::WHITE)).wrap());
        title.context_menu(|ui| {
            if ui.button("Copier le titre").clicked() {
                ui.ctx().copy_text(manga.title.clone());
                ui.close();
            }
        });
        if !manga.author.is_empty() {
            banner.label(RichText::new(&manga.author).color(Color32::from_gray(200)));
        }
        banner.horizontal_wrapped(|ui| {
            for genre in manga.genres.iter().take(12) {
                egui::Frame::new().fill(CARD).corner_radius(20).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
                    ui.label(RichText::new(genre).size(12.0));
                });
            }
        });
        banner.add_space(10.0);
        actions(app, &mut banner, &manga, &chapters, &mut open);

        ui.add_space(12.0);
        if !manga.description.is_empty() {
            ui.horizontal(|ui| section(ui, "Synopsis"));
            ui.label(&manga.description);
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            section(ui, &format!("Chapitres ({})", chapters.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let order = if app.chapters_ascending { "Plus anciens d'abord" } else { "Plus récents d'abord" };
                if ui.button(order).clicked() {
                    app.chapters_ascending = !app.chapters_ascending;
                }
                text_field(ui, &mut app.chapter_filter, "Chercher un chapitre…", 200.0);
            });
        });
        if loading {
            ui.spinner();
        }
        let mut order: Vec<usize> = (0..chapters.len()).filter(|&i| matches(&chapters[i].name, &app.chapter_filter)).collect();
        if !app.chapters_ascending {
            order.reverse();
        }
        for i in order {
            let chapter = &chapters[i];
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
            chapter_menu(app, &response, &chapters, i);
            if !ui.is_rect_visible(rect) {
                continue;
            }
            ui.painter().rect_filled(rect, RADIUS, if response.hovered() { HOVER } else { CARD });
            if next == Some(i) {
                let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 11.0), vec2(3.0, 20.0));
                ui.painter().rect_filled(bar, 2.0, ACCENT);
            }
            let font = FontId::proportional(14.0);
            let colour = if chapter.read { MUTED } else { TEXT };
            let name = if chapter.bookmarked { format!("★ {}", chapter.name) } else { chapter.name.clone() };
            ui.painter().text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, name, font.clone(), colour);
            let mut status = if chapter.read {
                "Lu".to_owned()
            } else if chapter.last_page > 0 {
                format!("Page {}", chapter.last_page + 1)
            } else {
                String::new()
            };
            if chapter.downloaded {
                status = format!("⬇ {status}");
            }
            ui.painter().text(rect.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, status, font, MUTED);
            if response.clicked() {
                open = Some(i);
            }
        }
    });
    if let Some(i) = open {
        app.open_chapter(i);
    }
}
