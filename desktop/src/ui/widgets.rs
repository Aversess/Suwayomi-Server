//! Cards, covers, rows and text fields shared by the screens.

use crate::app::App;
use crate::model::Manga;
use crate::theme::{self, ACCENT, CARD, HOVER, MUTED, RADIUS, TEXT};
use eframe::egui::{self, Align2, Button, Color32, CornerRadius, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};

/// A text field with a right-click menu, since egui has none of its own.
/// The caller builds the `TextEdit` on a copy-free borrow, then passes the value again.
pub fn text_field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    let response = ui.add(TextEdit::singleline(value).hint_text(hint).desired_width(width).margin(vec2(10.0, 7.0)));
    response.context_menu(|ui| {
        if ui.button("Coller").clicked() {
            response.request_focus();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            ui.close();
        }
        if ui.button("Copier tout").clicked() {
            ui.ctx().copy_text(value.clone());
            ui.close();
        }
        if ui.button("Effacer").clicked() {
            value.clear();
            ui.close();
        }
    });
    response
}

pub fn matches(haystack: &str, needle: &str) -> bool {
    needle.is_empty() || haystack.to_lowercase().contains(&needle.to_lowercase())
}

pub fn header(ui: &mut Ui, title: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        section(ui, title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
    ui.add_space(10.0);
}

/// Title with the accent bar used by every section.
pub fn section(ui: &mut Ui, title: &str) {
    let (bar, _) = ui.allocate_exact_size(vec2(4.0, 24.0), Sense::hover());
    ui.painter().rect_filled(bar, 2.0, ACCENT);
    ui.label(RichText::new(title).size(21.0).strong());
}

pub fn empty(ui: &mut Ui, text: &str) {
    ui.add_space(60.0);
    ui.vertical_centered(|ui| ui.label(RichText::new(text).color(MUTED)));
}

pub fn primary(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(ACCENT)
}

/// "il y a 3 h", from a time in seconds.
pub fn ago(time: i64) -> String {
    let seconds = (crate::store::now() - time).max(0);
    match seconds {
        0..3600 => format!("il y a {} min", seconds / 60),
        3600..86_400 => format!("il y a {} h", seconds / 3600),
        _ => format!("il y a {} j", seconds / 86_400),
    }
}

/// Draws a cover cropped to fill `rect`, or a placeholder while it loads.
pub fn paint_cover(app: &mut App, ui: &Ui, rect: Rect, manga: &Manga, tint: Color32) {
    let texture = manga.cover.as_ref().and_then(|c| app.cover(c));
    match texture {
        Some(t) => {
            let [w, h] = t.resolution().map(|v| v as f32);
            let (image, frame) = (w / h, rect.width() / rect.height());
            let size = if image > frame { vec2(frame / image, 1.0) } else { vec2(1.0, image / frame) };
            let uv = Rect::from_center_size(pos2(0.5, 0.5), size);
            egui::Image::new(&t).uv(uv).tint(tint).corner_radius(RADIUS).paint_at(ui, rect);
        }
        None => {
            ui.painter().rect_filled(rect, RADIUS, CARD);
            let initial = manga.title.chars().next().unwrap_or('?').to_uppercase().to_string();
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, initial, FontId::proportional(46.0), MUTED);
        }
    }
}

fn text_line(ui: &Ui, at: egui::Pos2, text: &str, size: f32, colour: Color32, width: f32, rows: usize) {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), FontId::proportional(size), colour, width);
    job.wrap.max_rows = rows;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(at, galley, colour);
}

/// Cover card with title, optional second line and an unread badge.
pub fn card(app: &mut App, ui: &mut Ui, manga: &Manga, subtitle: &str, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, width * 1.45 + 58.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let lift = ui.ctx().animate_bool(response.id, response.hovered());
    let cover = Rect::from_min_size(rect.min - vec2(0.0, 4.0 * lift), vec2(width, width * 1.45));
    paint_cover(app, ui, cover, manga, Color32::WHITE);
    if lift > 0.0 {
        let stroke = Stroke::new(2.0 * lift, ACCENT);
        ui.painter().rect_stroke(cover, CornerRadius::same(RADIUS), stroke, StrokeKind::Inside);
    }
    if manga.unread > 0 {
        let label = manga.unread.to_string();
        let badge = Rect::from_min_size(cover.min + vec2(7.0, 7.0), vec2(14.0 + 8.0 * label.len() as f32, 20.0));
        ui.painter().rect_filled(badge, 6.0, ACCENT);
        ui.painter().text(badge.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.0), Color32::WHITE);
    }
    let title_at = rect.left_top() + vec2(2.0, width * 1.45 + 6.0);
    text_line(ui, title_at, &manga.title, 13.5, TEXT, width, if subtitle.is_empty() { 2 } else { 1 });
    text_line(ui, title_at + vec2(0.0, 20.0), subtitle, 12.0, MUTED, width, 1);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&manga.title).clicked()
}

/// Responsive grid. Returns the clicked series.
pub fn grid(app: &mut App, ui: &mut Ui, mangas: &[Manga]) -> Option<Manga> {
    let mut clicked = None;
    let gap = 16.0;
    let columns = (((ui.available_width() + gap) / (158.0 + gap)) as usize).max(1);
    let width = ((ui.available_width() - gap * (columns - 1) as f32) / columns as f32).min(210.0).floor();
    for row in mangas.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for manga in row {
                if card(app, ui, manga, "", width) {
                    clicked = Some(manga.clone());
                }
            }
        });
    }
    clicked
}

/// Wide line with a thumbnail, used by history and updates. Returns (row clicked, cover clicked).
pub fn feed_row(app: &mut App, ui: &mut Ui, manga: &Manga, detail: &str, when: &str, dim: bool) -> (bool, bool) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 82.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return (false, false);
    }
    ui.painter().rect_filled(rect, RADIUS, if response.hovered() { HOVER } else { theme::CARD });
    let cover = Rect::from_min_size(rect.min + vec2(8.0, 6.0), vec2(48.0, 70.0));
    paint_cover(app, ui, cover, manga, Color32::WHITE);
    let width = (rect.width() - 190.0).max(100.0);
    text_line(ui, rect.min + vec2(70.0, 18.0), &manga.title, 15.0, if dim { MUTED } else { TEXT }, width, 1);
    text_line(ui, rect.min + vec2(70.0, 45.0), detail, 13.0, MUTED, width, 1);
    ui.painter().text(rect.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, when, FontId::proportional(12.0), MUTED);
    let on_cover = response.interact_pointer_pos().is_some_and(|p| cover.contains(p));
    (response.clicked() && !on_cover, response.clicked() && on_cover)
}
