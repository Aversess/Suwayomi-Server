use super::extra;
use super::widgets::*;
use crate::app::{App, EngineState, Tab};
use crate::model::*;
use crate::store::ReaderMode;
use crate::theme::{CARD, MUTED, RADIUS};
use eframe::egui::{self, Button, RichText, ScrollArea, Ui, vec2};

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
            text_field(ui, &mut app.browse.source_filter, "Chercher une source…", 240.0);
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
        let search = text_field(ui, &mut app.browse.query, "Rechercher puis Entrée…", 240.0);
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
        text_field(ui, &mut app.extension_filter, "Chercher…", 240.0);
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
        text_field(ui, &mut app.settings.repo_url, "", width);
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
    let outdated: Vec<String> = app.extensions.iter().filter(|e| e.has_update).map(|e| e.pkg.clone()).collect();
    if !outdated.is_empty() && ui.add(primary(&format!("Tout mettre à jour ({})", outdated.len()))).clicked() {
        for pkg in outdated {
            app.change_extension(pkg, "update");
        }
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
    let (mut backup, mut restore, mut save_server) = (false, false, false);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let s = &mut app.settings;
        let mut field = |ui: &mut Ui, label: &str, value: &mut String, hint: &str| {
            ui.label(label);
            changed |= text_field(ui, value, hint, 520.0).changed();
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
        if let Some(server) = &mut app.server {
            ui.add_space(14.0);
            ui.label(RichText::new("Bibliothèque et téléchargements").strong());
            ui.label("Dossier des téléchargements (vide : par défaut)");
            text_field(ui, &mut server.downloads_path, "", 520.0);
            ui.checkbox(&mut server.auto_download, "Télécharger automatiquement les nouveaux chapitres");
            ui.add(egui::Slider::new(&mut server.update_hours, 0.0..=168.0).text("vérifier les nouveaux chapitres toutes les N heures (0 = jamais)"));
            ui.checkbox(&mut server.flaresolverr, "Utiliser FlareSolverr (protections Cloudflare, programme à installer à part)");
            text_field(ui, &mut server.flaresolverr_url, "http://localhost:8191", 520.0);
            save_server = ui.button("Enregistrer ces réglages").clicked();
        }
        ui.add_space(14.0);
        ui.label(RichText::new("Sauvegardes (compatibles Mihon)").strong());
        backup = ui.button("Créer une sauvegarde").clicked();
        ui.horizontal(|ui| {
            text_field(ui, &mut app.backup_path, "chemin d'un fichier .tachibk", 400.0);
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
    if save_server {
        app.save_server_settings();
    }
}
