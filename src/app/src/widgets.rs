//! Reusable UI primitives (cards, buttons, badges, copy helpers) built on egui.

use crate::theme::{self, Palette};
use eframe::egui::{self, Align, Button, Color32, CornerRadius, Frame, Layout, Margin, RichText, Stroke, Ui};

pub fn card(pal: &Palette) -> Frame {
    Frame::new()
        .fill(pal.card)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
}

pub fn soft_card(pal: &Palette) -> Frame {
    Frame::new()
        .fill(pal.card_alt)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
}

pub fn accent_soft_card(pal: &Palette) -> Frame {
    Frame::new()
        .fill(pal.accent_soft)
        .stroke(Stroke::new(1.0_f32, pal.accent.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
}

pub fn primary_button(ui: &mut Ui, pal: &Palette, text: &str, enabled: bool) -> egui::Response {
    let btn = Button::new(RichText::new(text).color(pal.on_accent).font(theme::font_medium(14.0)))
        .fill(pal.accent)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .min_size(egui::vec2(0.0, 34.0))
        .wrap_mode(egui::TextWrapMode::Extend);
    let r = ui.add_enabled(enabled, btn);
    if enabled && r.hovered() {
        // Subtle hover ring; egui's explicit fill stays accent.
        ui.painter().rect_stroke(r.rect.expand(1.5), CornerRadius::same(9), Stroke::new(1.5_f32, pal.accent_hover), egui::StrokeKind::Outside);
    }
    r
}

pub fn secondary_button(ui: &mut Ui, pal: &Palette, text: &str, enabled: bool) -> egui::Response {
    let btn = Button::new(RichText::new(text).color(pal.text).font(theme::font_medium(14.0)))
        .fill(pal.card_alt)
        .stroke(Stroke::new(1.0_f32, pal.border_strong))
        .corner_radius(CornerRadius::same(8))
        .min_size(egui::vec2(0.0, 34.0));
    ui.add_enabled(enabled, btn)
}

pub fn danger_button(ui: &mut Ui, pal: &Palette, text: &str, enabled: bool) -> egui::Response {
    let btn = Button::new(RichText::new(text).color(pal.danger).font(theme::font_medium(14.0)))
        .fill(pal.danger_soft)
        .stroke(Stroke::new(1.0_f32, pal.danger.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(8))
        .min_size(egui::vec2(0.0, 34.0));
    ui.add_enabled(enabled, btn)
}

/// Lightweight custom-drawn "quiet" button used for ghost, copy, small and
/// inactive tab buttons.  The background is painted before the label and the
/// button allocates its exact size up front, so hover highlighting can never
/// cover the text and layout wrapping (e.g. in `horizontal_wrapped`) stays
/// predictable.
fn quiet_button(
    ui: &mut Ui,
    pal: &Palette,
    text: &str,
    font: egui::FontId,
    pad: egui::Vec2,
    min_height: f32,
    corner: u8,
    bordered: bool,
    hover_fill: Color32,
) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), pal.muted);
    let size = egui::vec2(galley.size().x + pad.x * 2.0, (galley.size().y + pad.y * 2.0).max(min_height));
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let hot = resp.hovered() || resp.is_pointer_button_down_on();
        let bg = if hot { hover_fill } else { Color32::TRANSPARENT };
        let stroke = if bordered {
            Stroke::new(1.0_f32, if hot { pal.border_strong } else { pal.border })
        } else {
            Stroke::NONE
        };
        if bg != Color32::TRANSPARENT || stroke != Stroke::NONE {
            ui.painter().rect(rect, CornerRadius::same(corner), bg, stroke, egui::StrokeKind::Inside);
        }
        let fg = if hot { pal.text } else { pal.muted };
        let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, fg);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn ghost_button(ui: &mut Ui, pal: &Palette, text: &str) -> egui::Response {
    quiet_button(ui, pal, text, theme::font_medium(13.0), egui::vec2(10.0, 7.0), 30.0, 6, false, pal.accent_soft)
}

/// Small "Copy" button: copies `value`, sets a context pulse so the app shows a toast.
pub fn copy_button(ui: &mut Ui, pal: &Palette, value: &str, label: &str) -> egui::Response {
    let r = quiet_button(ui, pal, label, theme::font_medium(12.0), egui::vec2(6.0, 4.0), 24.0, 6, true, pal.accent_soft);
    if r.clicked() {
        copy_internal(ui.ctx(), value);
    }
    r
}

/// Compact button that does not touch the clipboard.
pub fn small_button(ui: &mut Ui, pal: &Palette, label: &str) -> egui::Response {
    quiet_button(ui, pal, label, theme::font_medium(12.0), egui::vec2(8.0, 4.0), 24.0, 6, true, pal.accent_soft)
}

pub fn copy_internal(ctx: &egui::Context, value: &str) {
    ctx.copy_text(value.to_string());
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("tt_copy_pulse"), true));
}

pub fn tab_button(ui: &mut Ui, pal: &Palette, text: &str, active: bool) -> egui::Response {
    if active {
        let btn = Button::new(RichText::new(text).color(pal.accent).font(theme::font_medium(13.5)))
            .fill(pal.accent_soft)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .min_size(egui::vec2(0.0, 32.0));
        ui.add(btn)
    } else {
        quiet_button(ui, pal, text, theme::font_medium(13.5), egui::vec2(12.0, 7.0), 32.0, 8, false, pal.card_alt)
    }
}

/// Fixed-size, left-aligned table cell.  Using the same cell helper for table
/// headers and rows keeps columns perfectly aligned (plain `add_sized` centers
/// labels inside their box).
pub fn cell_label(ui: &mut Ui, width: f32, height: f32, text: RichText) {
    ui.allocate_ui_with_layout(egui::vec2(width, height), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        ui.add(egui::Label::new(text).truncate());
    });
}

/// Rounded pill badge.  Drawn manually with a single-line galley and an exact
/// allocated size, so inside `horizontal_wrapped` a badge that does not fit
/// wraps to the next line as a whole instead of being squeezed into vertical
/// one-character-per-line text (which a plain Frame+Label did).
pub fn badge(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> egui::Response {
    let font = theme::font_medium(11.5);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let size = egui::vec2(galley.size().x + 18.0, galley.size().y + 6.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, CornerRadius::same(20), bg);
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, fg);
    }
    resp
}

pub fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.5, color);
}

pub fn section_title(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(RichText::new(text).color(pal.text).font(theme::font_semibold(15.5)));
}

pub fn muted(ui: &mut Ui, pal: &Palette, text: &str) -> egui::Response {
    ui.label(RichText::new(text).color(pal.muted).font(theme::font_regular(12.5)))
}

pub fn mono(ui: &mut Ui, pal: &Palette, text: &str) -> egui::Response {
    ui.label(RichText::new(text).color(pal.text).font(theme::font_mono(12.5)))
}

#[derive(Clone, Default)]
struct SavedSelection {
    start: usize,
    end: usize,
    text: String,
}

impl SavedSelection {
    fn current(text: &str) -> Option<Self> {
        let count = text.chars().count();
        Some(Self { start: 0, end: count, text: text.to_string() })
    }

    fn slice(&self, text: &str) -> Option<String> {
        let count = text.chars().count();
        if self.end > count || self.start >= self.end {
            return None;
        }
        let current: String = text.chars().skip(self.start).take(self.end - self.start).collect();
        if current == self.text { Some(current) } else { None }
    }
}

/// Standard copy / cut / paste / select-all / clear context menu for our text
/// fields.  egui's `TextEdit` has no built-in right-click menu, and a right click
/// collapses the current selection, so the last non-empty selection is remembered
/// per widget and restored for the menu (like native Windows edit controls).
fn attach_edit_context_menu(
    ui: &mut Ui,
    output: &mut egui::text_edit::TextEditOutput,
    text: &mut String,
    multiline: bool,
    password: bool,
) {
    use eframe::egui::text::{CCursor, CCursorRange};
    let response = output.response.clone();
    let id = response.id;
    let sel_key = egui::Id::new(("tt_edit_selection", id));
    let secondary = response.secondary_clicked();
    // Keep the remembered selection while the right button is pressed *and*
    // released: egui collapses the TextEdit selection on the press frame, while
    // `secondary_clicked()` only becomes true on the release frame.
    let secondary_hold = secondary
        || ui.input(|i| i.pointer.button_down(egui::PointerButton::Secondary) || i.pointer.button_released(egui::PointerButton::Secondary));
    let mut state = output.state.clone();
    let mut changed = false;
    let char_count = text.chars().count();

    let range_now = |state: &egui::text_edit::TextEditState| -> Option<(usize, usize)> {
        state.cursor.char_range().map(|r| {
            (
                r.primary.index.min(r.secondary.index).min(char_count),
                r.primary.index.max(r.secondary.index).min(char_count),
            )
        })
    };

    // Track the current selection; keep it across a secondary (right) click.
    match range_now(&state) {
        Some((a, b)) if b > a => {
            let sel_text: String = text.chars().skip(a).take(b - a).collect();
            ui.ctx().data_mut(|d| {
                d.insert_temp(sel_key, SavedSelection { start: a, end: b, text: sel_text });
            });
        }
        _ => {
            if !secondary_hold {
                ui.ctx().data_mut(|d| d.remove_temp::<SavedSelection>(sel_key));
            }
        }
    }

    if secondary_hold {
        ui.ctx().memory_mut(|m| m.request_focus(id));
        let saved = ui.ctx().data(|d| d.get_temp::<SavedSelection>(sel_key));
        if let Some(sel) = saved {
            if sel.slice(text).is_some() && range_now(&state).map(|(a, b)| b <= a).unwrap_or(true) {
                state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(sel.start), CCursor::new(sel.end))));
                changed = true;
            }
        }
    }

    let lang = crate::i18n::current_lang();
    let tr = |ru: &'static str, en: &'static str| crate::i18n::pick(lang, ru, en);

    response.context_menu(|ui| {
        ui.set_min_width(176.0);
        let (start, end) = range_now(&state).unwrap_or((char_count, char_count));
        let has_selection = end > start && !password;
        let selected: String = if has_selection { text.chars().skip(start).take(end - start).collect() } else { String::new() };

        if ui.add_enabled(has_selection, Button::new(tr("Вырезать", "Cut"))).clicked() {
            copy_internal(ui.ctx(), &selected);
            *text = text
                .chars()
                .enumerate()
                .filter(|(i, _)| *i < start || *i >= end)
                .map(|(_, c)| c)
                .collect();
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(start))));
            ui.ctx().data_mut(|d| d.remove_temp::<SavedSelection>(sel_key));
            changed = true;
            ui.close_menu();
        }
        if ui.add_enabled(has_selection, Button::new(tr("Копировать", "Copy"))).clicked() {
            copy_internal(ui.ctx(), &selected);
            ui.close_menu();
        }
        if ui.button(tr("Вставить", "Paste")).clicked() {
            if let Ok(mut clipboard) = arboard::Clipboard::new() {
                if let Ok(raw) = clipboard.get_text() {
                    let insert = if multiline {
                        raw.replace("\r\n", "\n").replace('\r', "\n")
                    } else {
                        raw.replace(['\r', '\n'], " ")
                    };
                    if !insert.is_empty() {
                        let prefix: String = text.chars().take(start).collect();
                        let suffix: String = text.chars().skip(end).collect();
                        *text = format!("{prefix}{insert}{suffix}");
                        let pos = start + insert.chars().count();
                        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(pos))));
                        ui.ctx().data_mut(|d| d.remove_temp::<SavedSelection>(sel_key));
                        ui.ctx().memory_mut(|m| m.request_focus(id));
                        changed = true;
                    }
                }
            }
            ui.close_menu();
        }
        ui.separator();
        if ui.button(tr("Выделить всё", "Select all")).clicked() {
            let count = text.chars().count();
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(count))));
            if let Some(sel) = SavedSelection::current(text) {
                ui.ctx().data_mut(|d| d.insert_temp(sel_key, sel));
            }
            ui.ctx().memory_mut(|m| m.request_focus(id));
            changed = true;
            ui.close_menu();
        }
        if ui.add_enabled(!text.is_empty(), Button::new(tr("Очистить", "Clear"))).clicked() {
            text.clear();
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(0))));
            ui.ctx().data_mut(|d| d.remove_temp::<SavedSelection>(sel_key));
            changed = true;
            ui.close_menu();
        }
    });

    if changed {
        state.store(ui.ctx(), id);
        ui.ctx().request_repaint();
    }
}

pub fn text_input(ui: &mut Ui, value: &mut String, hint: &str, password: bool, width: f32) -> egui::Response {
    let edit = egui::TextEdit::singleline(value)
        .hint_text(RichText::new(hint).color(Color32::from_rgb(130, 145, 165)))
        .password(password)
        .desired_width(width)
        .font(theme::font_regular(14.0))
        .margin(Margin::symmetric(10, 8));
    let mut output = edit.show(ui);
    attach_edit_context_menu(ui, &mut output, value, false, password);
    output.response
}

pub fn code_editor(ui: &mut Ui, _pal: &Palette, value: &mut String, rows: usize, width: f32) -> egui::Response {
    let edit = egui::TextEdit::multiline(value)
        .desired_rows(rows)
        .desired_width(width)
        .font(theme::font_mono(12.5))
        .margin(Margin::symmetric(10, 8));
    let mut output = edit.show(ui);
    attach_edit_context_menu(ui, &mut output, value, true, false);
    output.response
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub created: std::time::Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

pub fn error_box(ui: &mut Ui, pal: &Palette, title: &str, message: &str, hint: Option<&str>) {
    Frame::new()
        .fill(pal.danger_soft)
        .stroke(Stroke::new(1.0_f32, pal.danger.gamma_multiply(0.4)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).color(pal.danger).font(theme::font_semibold(14.0)));
            if !message.is_empty() && message != title {
                ui.add(egui::Label::new(RichText::new(message).color(pal.text).font(theme::font_regular(13.0))).wrap());
            }
            if let Some(h) = hint {
                if !h.is_empty() {
                    ui.add(egui::Label::new(RichText::new(h).color(pal.muted).font(theme::font_regular(12.5))).wrap());
                }
            }
        });
}

pub fn info_box(ui: &mut Ui, pal: &Palette, text: &str) {
    accent_soft_card(pal).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(text).color(pal.text).font(theme::font_regular(13.0))).wrap());
    });
}

pub fn warning_box(ui: &mut Ui, pal: &Palette, text: &str) {
    Frame::new()
        .fill(pal.warning_soft)
        .stroke(Stroke::new(1.0_f32, pal.warning.gamma_multiply(0.35)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).color(pal.text).font(theme::font_regular(13.0))).wrap());
        });
}

/// Horizontal label/value row with optional copy button.
pub fn kv_row(ui: &mut Ui, pal: &Palette, label: &str, value: &str, mono_font: bool, copy_value: Option<&str>, copy_label: &str) {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 0.0), Layout::left_to_right(Align::Center), |ui| {
        cell_label(ui, 172.0, 20.0, RichText::new(label).color(pal.muted).font(theme::font_regular(13.0)));
        let shown = if value.trim().is_empty() { "—" } else { value };
        let text = if mono_font { RichText::new(shown).color(pal.text).font(theme::font_mono(12.5)) } else { RichText::new(shown).color(pal.text).font(theme::font_regular(13.0)) };
        // Reserve room for the copy button *before* placing the value: a plain
        // truncating Label would otherwise take the remaining row width and
        // overlap the button (and the row could widen its container).
        let reserve = if copy_value.is_some() { 88.0 } else { 0.0 };
        let val_w = (ui.available_width() - reserve).max(40.0);
        cell_label(ui, val_w, 20.0, text);
        if let Some(cv) = copy_value {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                copy_button(ui, pal, cv, copy_label);
            });
        }
    });
}

/// Small spinner + text shown while a background request is running.
pub fn busy_line(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(16.0).color(pal.accent));
        // Truncate to the remaining row width.  A long device name in the sync
        // progress line used to widen the fixed-width side panel, which shifted
        // the central panel and left a dark gap between the panels.
        let w = (ui.available_width() - 2.0).max(40.0);
        cell_label(ui, w, 20.0, RichText::new(text).color(pal.muted).font(theme::font_regular(13.0)));
    });
}
