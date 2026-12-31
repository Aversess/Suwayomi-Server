//! Source filters and preferences, categories and the download queue.

use super::views::{header, need_engine, primary};
use crate::app::App;
use crate::model::*;
use crate::theme::{CARD, MUTED, RADIUS};
use eframe::egui::{self, ComboBox, RichText, ScrollArea, TextEdit, Ui};

fn filter_widget(ui: &mut Ui, f: &mut Filter) {
    let name = f.name.clone();
    match &mut f.kind {
        FilterKind::Label => {
            ui.label(RichText::new(name).color(MUTED));
        }
        FilterKind::Select(values, selected) => {
            ComboBox::from_label(name)
                .selected_text(values.get(*selected).cloned().unwrap_or_default())
                .show_ui(ui, |ui| {
                    for (i, v) in values.iter().enumerate() {
                        ui.selectable_value(selected, i, v);
                    }
                });
        }
        FilterKind::Text(value) => {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.text_edit_singleline(value);
            });
        }
        FilterKind::Check(value) => {
            ui.checkbox(value, name);
        }
        FilterKind::Tri(value) => {
            let (mark, next) = match value {
                Tri::Ignore => ("☐", Tri::Include),
                Tri::Include => ("✔", Tri::Exclude),
                Tri::Exclude => ("✖", Tri::Ignore),
            };
            if ui.button(format!("{mark}  {name}")).clicked() {
                *value = next;
            }
        }
        FilterKind::Sort(values, selection) => {
            ui.label(name);
            ui.horizontal_wrapped(|ui| {
                for (i, v) in values.iter().enumerate() {
                    let current = selection.filter(|s| s.0 == i);
                    let arrow = match current {
                        Some((_, true)) => " ↑",
                        Some((_, false)) => " ↓",
                        None => "",
                    };
                    if ui.selectable_label(current.is_some(), format!("{v}{arrow}")).clicked() {
                        *selection = Some((i, current.is_some_and(|c| !c.1)));
                    }
                }
            });
        }
        FilterKind::Group(children) => {
            ui.collapsing(name, |ui| children.iter_mut().for_each(|c| filter_widget(ui, c)));
        }
    }
}

/// Side panel of the source browser. Returns true when the search must run.
pub fn filters(app: &mut App, ui: &mut Ui) -> bool {
    let mut apply = false;
    let frame = egui::Frame::new().fill(crate::theme::PANEL).inner_margin(12.0).corner_radius(RADIUS);
    egui::Panel::right("filters").frame(frame).default_size(280.0).show(ui, |ui| {
        ui.horizontal(|ui| {
            apply = ui.add(primary("Appliquer")).clicked();
            if ui.button("Réinitialiser").clicked() {
                fn reset(f: &mut Filter) {
                    if let FilterKind::Group(children) = &mut f.kind {
                        children.iter_mut().for_each(reset);
                    } else {
                        f.kind = f.initial.clone();
                    }
                }
                app.browse.filters.iter_mut().for_each(reset);
            }
        });
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if app.browse.filters.is_empty() {
                ui.label(RichText::new("Cette source n'a pas de filtres.").color(MUTED));
            }
            app.browse.filters.iter_mut().for_each(|f| filter_widget(ui, f));
        });
    });
    apply
}

pub fn preferences(app: &mut App, ui: &mut Ui) {
    let Some((source, _)) = &app.preferences else { return };
    let title = format!("Réglages de {}", source.name);
    let mut close = false;
    header(ui, &title, |ui| close = ui.button("← Retour").clicked());
    let mut change = None;
    if let Some((_, list)) = &mut app.preferences {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if list.is_empty() {
                ui.label(RichText::new("Chargement, ou aucun réglage.").color(MUTED));
            }
            for p in list {
                egui::Frame::new().fill(CARD).corner_radius(RADIUS).inner_margin(12.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&p.title).strong());
                    if !p.summary.is_empty() && p.summary != "%s" {
                        ui.label(RichText::new(&p.summary).color(MUTED).size(12.0));
                    }
                    let changed = match &mut p.kind {
                        PreferenceKind::Switch(v) | PreferenceKind::Check(v) => ui.checkbox(v, "Activé").changed(),
                        PreferenceKind::Text(v) => ui.add(TextEdit::singleline(v).desired_width(400.0)).lost_focus(),
                        PreferenceKind::List(value, entries) => {
                            let mut changed = false;
                            let shown = entries.iter().find(|e| e.1 == *value).map(|e| e.0.clone()).unwrap_or_default();
                            ComboBox::from_id_salt(p.position).selected_text(shown).show_ui(ui, |ui| {
                                for (label, v) in entries.iter() {
                                    changed |= ui.selectable_value(value, v.clone(), label).changed();
                                }
                            });
                            changed
                        }
                        PreferenceKind::Multi(values, entries) => {
                            let mut changed = false;
                            ui.horizontal_wrapped(|ui| {
                                for (label, v) in entries.iter() {
                                    let mut on = values.contains(v);
                                    if ui.checkbox(&mut on, label).changed() {
                                        values.retain(|x| x != v);
                                        if on {
                                            values.push(v.clone());
                                        }
                                        changed = true;
                                    }
                                }
                            });
                            changed
                        }
                    };
                    if changed {
                        change = Some((p.position, p.kind.clone()));
                    }
                });
            }
        });
    }
    if let Some((position, kind)) = change {
        app.set_preference(position, kind);
    }
    if close {
        app.preferences = None;
    }
}

/// Category tabs above the library.
pub fn categories(app: &mut App, ui: &mut Ui) {
    if app.engine().is_none() {
        return;
    }
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut app.category, None, "Tout");
        for c in &app.categories {
            let tab = ui.selectable_value(&mut app.category, Some(c.id), &c.name);
            tab.context_menu(|ui| {
                if ui.button("Supprimer la catégorie").clicked() {
                    action = Some(Err(c.id));
                    ui.close();
                }
            });
        }
        let edit = ui.add(TextEdit::singleline(&mut app.new_category).hint_text("+ catégorie").desired_width(110.0));
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !app.new_category.trim().is_empty() {
            action = Some(Ok(app.new_category.trim().to_owned()));
        }
    });
    ui.add_space(8.0);
    match action {
        Some(Ok(name)) => {
            app.new_category.clear();
            app.engine_action(move |e| e.create_category(&name));
        }
        Some(Err(id)) => {
            app.category = None;
            app.engine_action(move |e| e.delete_category(id));
        }
        None => {}
    }
}

pub fn downloads(app: &mut App, ui: &mut Ui) {
    let running = app.downloader_running;
    let mut action = None;
    header(ui, "Téléchargements", |ui| {
        if ui.button("Vider la file").clicked() {
            action = Some("clearDownloader");
        }
        if ui.button(if running { "Pause" } else { "Démarrer" }).clicked() {
            action = Some(if running { "stopDownloader" } else { "startDownloader" });
        }
    });
    if !need_engine(app, ui) {
        return;
    }
    app.poll_downloads();
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if app.downloads.is_empty() {
            ui.label(RichText::new("Aucun téléchargement en cours.").color(MUTED));
        }
        for d in &app.downloads {
            ui.label(RichText::new(format!("{} — {}", d.manga, d.chapter)).strong());
            let state = match d.state.as_str() {
                "QUEUED" => "En attente",
                "DOWNLOADING" => "En cours",
                "FINISHED" => "Terminé",
                _ => "Erreur",
            };
            ui.add(egui::ProgressBar::new(d.progress).text(state));
        }
    });
    if let Some(a) = action {
        app.engine_action(move |e| e.downloader(a));
    }
}
