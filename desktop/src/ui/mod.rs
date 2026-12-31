mod extra;
pub mod reader;
mod views;

use crate::app::{App, EngineState, Tab};
use crate::model::Manga;
use crate::theme::{self, ACCENT, CARD, MUTED, PANEL, TEXT};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, vec2};

pub fn shell(app: &mut App, ui: &mut Ui) {
    let nav = egui::Frame::new().fill(PANEL).inner_margin(14.0);
    egui::Panel::left("nav").exact_size(196.0).resizable(false).frame(nav).show(ui, |ui| {
        ui.add_space(6.0);
        ui.label(RichText::new("Suwayomi").size(22.0).strong().color(ACCENT));
        ui.add_space(18.0);
        for (tab, label) in [
            (Tab::Library, "Bibliothèque"),
            (Tab::Browse, "Explorer"),
            (Tab::Extensions, "Extensions"),
            (Tab::Downloads, "Téléchargements"),
            (Tab::Settings, "Réglages"),
        ] {
            let selected = app.tab == tab;
            let button = egui::Button::new(RichText::new(label).size(15.0))
                .fill(if selected { CARD } else { Color32::TRANSPARENT })
                .min_size(vec2(ui.available_width(), 38.0))
                .right_text("");
            let response = ui.add(button);
            if selected {
                let bar = Rect::from_min_size(response.rect.left_top() + vec2(0.0, 9.0), vec2(3.0, 20.0));
                ui.painter().rect_filled(bar, 2.0, ACCENT);
            }
            if response.clicked() {
                (app.tab, app.details, app.preferences) = (tab, None, None);
                if tab == Tab::Extensions && app.extensions.is_empty() && app.engine().is_some() {
                    app.load_extensions(None);
                }
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let (colour, text) = match &app.engine {
                EngineState::Ready(_) => (Color32::from_rgb(80, 200, 130), "Moteur prêt"),
                EngineState::Starting => (Color32::from_rgb(235, 180, 70), "Démarrage du moteur…"),
                EngineState::Off(_) => (MUTED, "Mode local"),
            };
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, colour);
                ui.label(RichText::new(text).color(MUTED).size(12.5));
            });
        });
    });
    let body = egui::Frame::new().fill(theme::BG).inner_margin(22.0);
    egui::CentralPanel::default().frame(body).show(ui, |ui| {
        if app.preferences.is_some() {
            extra::preferences(app, ui);
        } else if app.details.is_some() {
            views::details(app, ui);
        } else {
            match app.tab {
                Tab::Library => views::library(app, ui),
                Tab::Browse => views::browse(app, ui),
                Tab::Extensions => views::extensions(app, ui),
                Tab::Downloads => extra::downloads(app, ui),
                Tab::Settings => views::settings(app, ui),
            }
        }
    });
}

/// Draws a cover image cropped to fill `rect`, or a placeholder while it loads.
fn paint_cover(app: &mut App, ui: &Ui, rect: Rect, manga: &Manga) {
    let texture = manga.cover.as_ref().and_then(|c| app.cover(c));
    match texture {
        Some(t) => {
            let [w, h] = t.resolution().map(|v| v as f32);
            let (image, frame) = (w / h, rect.width() / rect.height());
            let size = if image > frame { vec2(frame / image, 1.0) } else { vec2(1.0, image / frame) };
            let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), size);
            egui::Image::new(&t).uv(uv).corner_radius(theme::RADIUS).paint_at(ui, rect);
        }
        None => {
            ui.painter().rect_filled(rect, theme::RADIUS, CARD);
            let initial = manga.title.chars().next().unwrap_or('?').to_uppercase().to_string();
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, initial, FontId::proportional(46.0), MUTED);
        }
    }
}

/// Responsive grid of covers. Returns the clicked series.
fn grid(app: &mut App, ui: &mut Ui, mangas: &[Manga]) -> Option<Manga> {
    let mut clicked = None;
    let gap = 16.0;
    let columns = (((ui.available_width() + gap) / (158.0 + gap)) as usize).max(1);
    let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
    let width = width.min(210.0).floor();
    let cell = vec2(width, width * 1.5 + 46.0);
    for row in mangas.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for manga in row {
                let (rect, response) = ui.allocate_exact_size(cell, Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let lift = ui.ctx().animate_bool(response.id, response.hovered());
                let cover = Rect::from_min_size(rect.min - vec2(0.0, 4.0 * lift), vec2(width, width * 1.5));
                paint_cover(app, ui, cover, manga);
                if lift > 0.0 {
                    let stroke = Stroke::new(2.0 * lift, ACCENT);
                    ui.painter().rect_stroke(cover, CornerRadius::same(theme::RADIUS), stroke, StrokeKind::Inside);
                }
                let mut job = egui::text::LayoutJob::simple(manga.title.clone(), FontId::proportional(13.5), TEXT, width);
                job.wrap.max_rows = 2;
                let galley = ui.painter().layout_job(job);
                ui.painter().galley(rect.left_top() + vec2(2.0, width * 1.5 + 6.0), galley, TEXT);
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    clicked = Some(manga.clone());
                }
            }
        });
        ui.add_space(6.0);
    }
    clicked
}
