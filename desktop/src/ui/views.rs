use super::{extra, grid, paint_cover};
use crate::app::{App, EngineState, Tab};
use crate::model::*;
use crate::store::ReaderMode;
use crate::theme::{ACCENT, CARD, MUTED, RADIUS};
use eframe::egui::{self, Button, Color32, Rect, RichText, ScrollArea, Sense, TextEdit, Ui, vec2};

fn matches(haystack: &str, needle: &str) -> bool {
    needle.is_empty() || haystack.to_lowercase().contains(&needle.to_lowercase())
}

pub(super) fn header(ui: &mut Ui, title: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.heading(title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
    ui.add_space(10.0);
}

fn empty(ui: &mut Ui, text: &str) {
    ui.add_space(60.0);
    ui.vertical_centered(|ui| ui.label(RichText::new(text).color(MUTED)));
}

fn search_box(ui: &mut Ui, value: &mut String, hint: &str) -> egui::Response {
    ui.add(TextEdit::singleline(value).hint_text(hint).desired_width(240.0).margin(vec2(10.0, 7.0)))
}

pub(super) fn primary(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(ACCENT)
}

pub fn library(app: &mut App, ui: &mut Ui) {
    let (mut refresh, mut update) = (false, false);
    let online = app.engine().is_some();
    header(ui, "Bibliothèque", |ui| {
        update = online && ui.button("Chercher de nouveaux chapitres").clicked();
        refresh = ui.button("Actualiser").clicked();
        search_box(ui, &mut app.library_filter, "Filtrer…");
    });
    if refresh {
        app.scan_local();
        if app.engine().is_some() {
            app.refresh_remote();
        }
    }
    if update {
        app.engine_action(|e| e.update_library());
        app.toast("Recherche de nouveaux chapitres lancée.");
    }
    extra::categories(app, ui);
    let filter = app.library_filter.clone();
    let category = app.category;
    let shown: Vec<Manga> = app.remote.iter().chain(&app.local).filter(|m| matches(&m.title, &filter) && category.is_none_or(|c| m.categories.contains(&c))).cloned().collect();
    if shown.is_empty() {
        empty(ui, "Rien ici pour l'instant.\nAjoutez des séries depuis Explorer, ou indiquez votre dossier de mangas dans Réglages.");
        return;
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if let Some(manga) = grid(app, ui, &shown) {
            app.open_manga(manga);
        }
    });
}

pub fn details(app: &mut App, ui: &mut Ui) {
    let Some(d) = &app.details else { return };
    let (manga, loading) = (d.manga.clone(), d.loading);
    let chapters = d.chapters.clone();
    if ui.button("← Retour").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.details = None;
        return;
    }
    ui.add_space(10.0);
    // Chapters are listed first-to-last; resume at the first unfinished one.
    let next = chapters.iter().position(|c| !c.read);
    let mut open = None;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(180.0, 270.0), Sense::hover());
            paint_cover(app, ui, rect, &manga);
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.heading(&manga.title);
                if !manga.author.is_empty() {
                    ui.label(RichText::new(&manga.author).color(MUTED));
                }
                ui.horizontal_wrapped(|ui| {
                    for genre in &manga.genres {
                        egui::Frame::new().fill(CARD).corner_radius(20).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
                            ui.label(RichText::new(genre).size(12.0));
                        });
                    }
                });
                ui.horizontal(|ui| {
                    if let Some(i) = next.or((!chapters.is_empty()).then_some(0)) {
                        let started = chapters.iter().any(|c| c.read || c.last_page > 0);
                        if ui.add(primary(if started { "▶  Reprendre" } else { "▶  Commencer" })).clicked() {
                            open = Some(i);
                        }
                    }
                    if let MangaKey::Remote(id) = manga.key {
                        let label = if manga.in_library { "Retirer de la bibliothèque" } else { "+ Ajouter à la bibliothèque" };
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
                        let missing: Vec<i64> = chapters
                            .iter()
                            .filter(|c| !c.read && !c.downloaded)
                            .filter_map(|c| match c.key {
                                ChapterKey::Remote(id) => Some(id),
                                ChapterKey::Local(_) => None,
                            })
                            .collect();
                        if !missing.is_empty() && ui.button("Télécharger les non lus").clicked() {
                            app.toast(format!("{} chapitre(s) ajoutés à la file", missing.len()));
                            app.engine_action(move |e| e.download_chapters(&missing));
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(&manga.description);
            });
        });
        ui.add_space(16.0);
        ui.label(RichText::new(format!("{} chapitres", chapters.len())).strong());
        if loading {
            ui.spinner();
        }
        // Newest first, like Mihon.
        for (i, chapter) in chapters.iter().enumerate().rev() {
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let fill = if response.hovered() { crate::theme::HOVER } else { CARD };
            ui.painter().rect_filled(rect, RADIUS, fill);
            if next == Some(i) {
                let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 10.0), vec2(3.0, 20.0));
                ui.painter().rect_filled(bar, 2.0, ACCENT);
            }
            let colour = if chapter.read { MUTED } else { crate::theme::TEXT };
            let font = egui::FontId::proportional(14.0);
            ui.painter().text(rect.left_center() + vec2(14.0, 0.0), egui::Align2::LEFT_CENTER, &chapter.name, font.clone(), colour);
            if let ChapterKey::Remote(id) = chapter.key {
                response.context_menu(|ui| {
                    let label = if chapter.downloaded { "Supprimer le téléchargement" } else { "Télécharger" };
                    if ui.button(label).clicked() {
                        if chapter.downloaded {
                            app.engine_action(move |e| e.delete_download(id));
                        } else {
                            app.engine_action(move |e| e.download_chapters(&[id]));
                        }
                        ui.close();
                    }
                });
            }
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
            ui.painter().text(rect.right_center() - vec2(14.0, 0.0), egui::Align2::RIGHT_CENTER, status, font, MUTED);
            if response.clicked() {
                open = Some(i);
            }
        }
    });
    if let Some(i) = open {
        app.open_chapter(i);
    }
}

/// Explains why online features are unavailable. Returns false if they are.
pub(super) fn need_engine(app: &mut App, ui: &mut Ui) -> bool {
    match &app.engine {
        EngineState::Ready(_) => return true,
        EngineState::Starting => {
            ui.spinner();
            ui.label("Démarrage du moteur d'extensions…");
        }
        EngineState::Off(why) => {
            let why = why.clone();
            empty(ui, &why);
            ui.vertical_centered(|ui| {
                if ui.add(primary("Configurer le moteur")).clicked() {
                    app.tab = Tab::Settings;
                }
            });
        }
    }
    false
}

pub fn browse(app: &mut App, ui: &mut Ui) {
    if app.browse.source.is_none() {
        header(ui, "Explorer", |ui| {
            search_box(ui, &mut app.browse.source_filter, "Chercher une source…");
        });
        if !need_engine(app, ui) {
            return;
        }
        if app.sources.is_empty() {
            empty(ui, "Aucune source. Installez une extension dans l'onglet Extensions.");
        }
        let (mut chosen, mut settings) = (None, None);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for s in app.sources.iter().filter(|s| matches(&s.name, &app.browse.source_filter)) {
                let button = Button::new(&s.name).right_text(RichText::new(s.lang.to_uppercase()).color(MUTED));
                ui.horizontal(|ui| {
                    if ui.add(button.min_size(vec2(ui.available_width() - 110.0, 42.0))).clicked() {
                        chosen = Some(s.clone());
                    }
                    if ui.add(Button::new("Réglages").min_size(vec2(100.0, 42.0))).clicked() {
                        settings = Some(s.clone());
                    }
                });
            }
        });
        if let Some(source) = chosen {
            app.open_source(source);
        }
        if let Some(source) = settings {
            app.open_preferences(source);
        }
        return;
    }

    let Some(source) = app.browse.source.clone() else { return };
    let mut back = false;
    let mut reload = false;
    header(ui, &source.name, |ui| {
        back = ui.button("← Sources").clicked();
    });
    ui.horizontal(|ui| {
        for (kind, label) in [("POPULAR", "Populaires"), ("LATEST", "Récents")] {
            if kind == "LATEST" && !source.supports_latest {
                continue;
            }
            if ui.selectable_label(app.browse.kind == kind, label).clicked() {
                app.browse.kind = kind;
                app.browse.query.clear();
                reload = true;
            }
        }
        let search = search_box(ui, &mut app.browse.query, "Rechercher puis Entrée…");
        if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            app.browse.kind = "SEARCH";
            reload = true;
        }
        ui.toggle_value(&mut app.browse.show_filters, "Filtres");
    });
    if back {
        app.browse.source = None;
        return;
    }
    if reload {
        app.browse(1);
    }
    if app.browse.show_filters && extra::filters(app, ui) {
        app.browse.kind = "SEARCH";
        app.browse(1);
    }
    ui.add_space(8.0);
    let results = app.browse.results.clone();
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if let Some(manga) = grid(app, ui, &results) {
            app.open_manga(manga);
        }
        ui.vertical_centered(|ui| {
            if app.browse.loading {
                ui.spinner();
            } else if app.browse.has_next && ui.button("Charger la suite").clicked() {
                app.browse(app.browse.page + 1);
            } else if results.is_empty() {
                ui.label(RichText::new("Aucun résultat").color(MUTED));
            }
        });
    });
}

pub fn extensions(app: &mut App, ui: &mut Ui) {
    let mut reload = false;
    header(ui, "Extensions", |ui| {
        reload = ui.button("Actualiser").clicked();
        search_box(ui, &mut app.extension_filter, "Chercher…");
        let mut langs: Vec<String> = app.extensions.iter().map(|e| e.lang.clone()).collect();
        langs.sort();
        langs.dedup();
        let current = if app.extension_lang.is_empty() { "Toutes les langues" } else { &app.extension_lang };
        egui::ComboBox::from_id_salt("lang").selected_text(current.to_owned()).show_ui(ui, |ui| {
            ui.selectable_value(&mut app.extension_lang, String::new(), "Toutes les langues");
            for lang in langs {
                ui.selectable_value(&mut app.extension_lang, lang.clone(), lang);
            }
        });
    });
    if !need_engine(app, ui) {
        return;
    }
    if reload {
        app.load_extensions(None);
    }
    let mut add = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Dépôt").color(MUTED));
        let width = (ui.available_width() - 110.0).max(100.0);
        ui.add(TextEdit::singleline(&mut app.settings.repo_url).desired_width(width).margin(vec2(10.0, 7.0)));
        add = ui.add(primary("Ajouter")).clicked();
    });
    if add {
        app.mark_dirty();
        let url = app.settings.repo_url.trim().to_owned();
        app.load_extensions(Some(url));
    }
    if app.extensions_loading {
        ui.spinner();
    }
    let mut action = None;
    let shown: Vec<&Extension> = app
        .extensions
        .iter()
        .filter(|e| matches(&e.name, &app.extension_filter))
        // Installed extensions stay visible whatever the language filter.
        .filter(|e| e.installed || app.extension_lang.is_empty() || e.lang == app.extension_lang || e.lang == "all")
        .collect();
    ScrollArea::vertical().auto_shrink(false).show_rows(ui, 48.0, shown.len(), |ui, range| {
        for e in &shown[range] {
            egui::Frame::new().fill(CARD).corner_radius(RADIUS).inner_margin(egui::Margin::symmetric(14, 7)).show(ui, |ui| {
                ui.set_height(34.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&e.name).strong());
                    ui.label(RichText::new(format!("{}  ·  {}", e.lang.to_uppercase(), e.version)).color(MUTED).size(12.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if app.busy_extensions.contains(&e.pkg) {
                            ui.spinner();
                        } else if e.installed {
                            if ui.button("Désinstaller").clicked() {
                                action = Some((e.pkg.clone(), "uninstall"));
                            }
                            if e.has_update && ui.add(primary("Mettre à jour")).clicked() {
                                action = Some((e.pkg.clone(), "update"));
                            }
                        } else if ui.button("Installer").clicked() {
                            action = Some((e.pkg.clone(), "install"));
                        }
                    });
                });
            });
        }
    });
    if let Some((pkg, what)) = action {
        app.change_extension(pkg, what);
    }
}

pub fn settings(app: &mut App, ui: &mut Ui) {
    header(ui, "Réglages", |_| {});
    let (mut restart, mut rescan, mut changed) = (false, false, false);
    let (mut backup, mut restore) = (false, false);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let s = &mut app.settings;
        let mut field = |ui: &mut Ui, label: &str, value: &mut String, hint: &str| {
            ui.label(label);
            let edit = TextEdit::singleline(value).hint_text(hint).desired_width(520.0).margin(vec2(10.0, 7.0));
            changed |= ui.add(edit).changed();
        };
        ui.label(RichText::new("Fichiers locaux").strong());
        field(ui, "Dossier des mangas", &mut s.library_dir, "un sous-dossier par série");
        rescan = ui.button("Analyser le dossier").clicked();
        ui.add_space(14.0);
        ui.label(RichText::new("Moteur d'extensions Mihon").strong());
        field(ui, "Fichier Suwayomi-Server.jar", &mut s.engine_jar, "/chemin/vers/Suwayomi-Server.jar");
        field(ui, "Commande Java (21 ou plus)", &mut s.java, "java");
        field(ui, "Ou serveur déjà lancé (optionnel)", &mut s.server_url, "http://127.0.0.1:4567");
        restart = ui.add(primary("(Re)démarrer le moteur")).clicked();
        if let EngineState::Off(why) = &app.engine {
            ui.label(RichText::new(why).color(MUTED));
        }
        ui.add_space(14.0);
        ui.label(RichText::new("Sauvegardes (compatibles Mihon)").strong());
        backup = ui.button("Créer une sauvegarde").clicked();
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut app.backup_path).hint_text("chemin d'un fichier .tachibk").desired_width(400.0));
            restore = ui.button("Restaurer").clicked();
        });
        ui.add_space(14.0);
        ui.label(RichText::new("Lecteur et découpage").strong());
        ui.horizontal(|ui| {
            changed |= ui.selectable_value(&mut s.mode, ReaderMode::Strip, "Bande continue").changed();
            changed |= ui.selectable_value(&mut s.mode, ReaderMode::Paged, "Page par page").changed();
        });
        changed |= ui.add(egui::Slider::new(&mut s.slice_ratio, 1.0..=2.5).text("hauteur d'une tranche (× largeur)")).changed();
        changed |= ui.checkbox(&mut s.skip_blank, "Sauter les tranches vides en mode page par page").changed();
    });
    if changed || restart || rescan {
        app.mark_dirty();
    }
    if rescan {
        app.scan_local();
    }
    if restart {
        app.start_engine();
    }
    if backup {
        app.save_backup();
    }
    if restore {
        app.restore_backup();
    }
}
