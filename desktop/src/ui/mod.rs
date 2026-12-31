mod details;
mod extra;
mod feeds;
mod home;
mod library;
pub mod reader;
mod views;
mod widgets;

use crate::app::{App, EngineState, Tab};
use crate::theme::{self, ACCENT, MUTED, PANEL, TEXT};
use eframe::egui::{self, Color32, RichText, Sense, Ui, vec2};

pub use widgets::text_field;

const TABS: [(Tab, &str); 7] = [
    (Tab::Home, "Accueil"),
    (Tab::Library, "Bibliothèque"),
    (Tab::Updates, "Nouveautés"),
    (Tab::History, "Historique"),
    (Tab::Browse, "Explorer"),
    (Tab::Extensions, "Extensions"),
    (Tab::Downloads, "Téléchargements"),
];

fn go(app: &mut App, tab: Tab) {
    (app.tab, app.details, app.preferences) = (tab, None, None);
    match tab {
        Tab::Home | Tab::Updates | Tab::History => app.refresh_feeds(),
        Tab::Extensions if app.extensions.is_empty() && app.engine().is_some() => app.load_extensions(None),
        Tab::Settings if app.engine().is_some() => app.load_server_settings(),
        _ => {}
    }
}

fn link(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text = RichText::new(label).size(14.5).color(if selected { TEXT } else { MUTED });
    let response = ui.add(egui::Button::new(text).fill(Color32::TRANSPARENT));
    if selected {
        let line = egui::Rect::from_min_max(response.rect.left_bottom() + vec2(10.0, 3.0), response.rect.right_bottom() + vec2(-10.0, 6.0));
        ui.painter().rect_filled(line, 2.0, ACCENT);
    }
    response.clicked()
}

fn navigation(app: &mut App, ui: &mut Ui) {
    let bar = egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::symmetric(20, 12));
    egui::Panel::top("nav").frame(bar).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 8.0;
            let logo = ui.add(egui::Label::new(RichText::new("◆ Suwayomi").size(21.0).strong().color(ACCENT)).sense(Sense::click()));
            if logo.clicked() {
                go(app, Tab::Home);
            }
            ui.add_space(14.0);
            for (tab, label) in TABS {
                if link(ui, label, app.tab == tab) {
                    go(app, tab);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if link(ui, "Réglages", app.tab == Tab::Settings) {
                    go(app, Tab::Settings);
                }
                let (dot, response) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                let (colour, state) = match &app.engine {
                    EngineState::Ready(_) => (Color32::from_rgb(80, 200, 130), "Moteur prêt"),
                    EngineState::Starting => (Color32::from_rgb(235, 180, 70), "Démarrage du moteur…"),
                    EngineState::Off(_) => (MUTED, "Mode local"),
                };
                ui.painter().circle_filled(dot.center(), 4.5, colour);
                response.on_hover_text(state);
                let search = text_field(ui, &mut app.search_query, "Rechercher un manga…", 210.0);
                if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    go(app, Tab::Search);
                    app.global_search();
                }
            });
        });
    });
}

pub fn shell(app: &mut App, ui: &mut Ui) {
    navigation(app, ui);
    let body = egui::Frame::new().fill(theme::BG).inner_margin(22.0);
    egui::CentralPanel::default().frame(body).show(ui, |ui| {
        if app.preferences.is_some() {
            extra::preferences(app, ui);
        } else if app.details.is_some() {
            details::show(app, ui);
        } else {
            match app.tab {
                Tab::Home => home::show(app, ui),
                Tab::Library => library::show(app, ui),
                Tab::Updates => feeds::updates(app, ui),
                Tab::History => feeds::history(app, ui),
                Tab::Search => feeds::search(app, ui),
                Tab::Browse => views::browse(app, ui),
                Tab::Extensions => views::extensions(app, ui),
                Tab::Downloads => extra::downloads(app, ui),
                Tab::Settings => views::settings(app, ui),
            }
        }
    });
}
