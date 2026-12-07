//! what the menus are made of, drawn to the design: a heading with its keys, a row of choices, a slider, a field, a
//! switch. the accent color lives here and nowhere else: on sliders, switches, the field being typed into and the
//! action a prompt asks you to confirm.

use super::{font, text_top, ACCENT, AMBER, DIM, FG, HOVER, LINE, MONO, MONO_MEDIUM, SANS, SOLID, TRACK};
use crate::media::meta::{Row, Tone};
use egui::text::{LayoutJob, TextFormat};
use egui::text_selection::LabelSelectionState;
use egui::{Align, Align2, Color32, Pos2, Rect, Sense, Vec2};

pub const CHOSEN: Color32 = Color32::from_rgb(0xec, 0xec, 0xec);
pub const ON_CHOSEN: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
/// a row that holds a field
pub const ROW: f32 = 26.0;

/// a menu `width` wide, with the corner `pivot` names on `corner`. returns where it was drawn.
pub fn menu(ui: &egui::Ui, name: &str, corner: Pos2, pivot: Align2, width: f32, alpha: f32, add: impl FnOnce(&mut egui::Ui)) -> Rect {
    framed(ui, name, corner, pivot, width, alpha, false, add).0
}

/// a menu that is moved by its header (the owner's ask, 2026-12-06): its top, the line, the padding and the heading's
/// row, is a grip, under whatever the heading holds (the metadata panel's copy all). returns where it was drawn, and
/// the grip.
pub fn panel(ui: &egui::Ui, name: &str, corner: Pos2, pivot: Align2, width: f32, alpha: f32, add: impl FnOnce(&mut egui::Ui)) -> (Rect, Option<egui::Response>) {
    framed(ui, name, corner, pivot, width, alpha, true, add)
}

#[allow(clippy::too_many_arguments)]
fn framed(ui: &egui::Ui, name: &str, corner: Pos2, pivot: Align2, width: f32, alpha: f32, grip: bool, add: impl FnOnce(&mut egui::Ui)) -> (Rect, Option<egui::Response>) {
    let frame = egui::Frame::new()
        .fill(SOLID)
        .stroke((1.0, LINE))
        .inner_margin(12.0)
        .shadow(egui::Shadow { offset: [0, 10], blur: 28, spread: 0, color: Color32::from_black_alpha(128) });
    let area = egui::Area::new(egui::Id::unique(name)).order(egui::Order::Foreground).fixed_pos(corner).pivot(pivot);
    let shown = area.show(ui.ctx(), |ui| {
        ui.set_opacity(alpha);
        frame
            .show(ui, |ui| {
                // the design's width counts the border and the padding
                ui.set_width(width - 26.0);
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 11.0);
                // first, so what the heading holds is over it: the heading's row of 16, and 4 under it
                let grip = grip.then(|| {
                    let top = Rect::from_min_size(ui.max_rect().min - Vec2::splat(13.0), Vec2::new(width, 13.0 + 16.0 + 4.0));
                    ui.interact(top, ui.scope_id().with("grip"), Sense::click_and_drag())
                });
                add(ui);
                grip
            })
            .inner
    });
    (shown.response.rect, shown.inner)
}

/// the next row of a menu, this high.
pub fn row(ui: &mut egui::Ui, height: f32) -> Rect {
    ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover()).0
}

/// a row of a small menu, as the right-click menu draws one: its words, and its key at the right. true when clicked
pub fn menu_row(ui: &mut egui::Ui, name: &str, key: Option<&str>) -> bool {
    let rect = row(ui, 24.0);
    let response = ui.interact(rect, ui.scope_id().with(("menu-row", name)), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 3.0, HOVER);
    }
    let galley = ui.painter().layout_no_wrap(name.to_string(), font(SANS, 12.0), FG);
    ui.painter().galley(Pos2::new(rect.left() + 6.0, text_top(ui.painter(), font(SANS, 12.0), rect.center().y)), galley, FG);
    if let Some(key) = key {
        key_cap(ui, Pos2::new(rect.right() - 6.0, rect.center().y), key, false, DIM);
    }
    response.clicked()
}

/// a key's name in its small outlined cap, with its right middle (or, `from_left`, its left middle) at `at`.
/// returns the cap.
pub fn key_cap(ui: &egui::Ui, at: Pos2, key: &str, from_left: bool, color: Color32) -> Rect {
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(key.to_string(), font(MONO_MEDIUM, 10.0), color);
    let size = Vec2::new(galley.size().x + 10.0, 16.0);
    let cap = Rect::from_min_size(Pos2::new(if from_left { at.x } else { at.x - size.x }, at.y - 8.0), size);
    painter.rect_stroke(cap, 3.0, (1.0, if color == DIM { LINE } else { color.gamma_multiply(0.4) }), egui::StrokeKind::Inside);
    painter.galley(Pos2::new(cap.center().x - galley.size().x / 2.0, text_top(painter, font(MONO_MEDIUM, 10.0), cap.center().y)), galley, color);
    cap
}

/// a section's name, small and spaced out, with the keys that do the same at the right.
pub fn heading(ui: &mut egui::Ui, text: &str, keys: &[&str]) {
    let rect = row(ui, 16.0);
    let mut job = LayoutJob::default();
    job.append(&text.to_uppercase(), 0.0, TextFormat { font_id: font(MONO_MEDIUM, 10.0), color: DIM, extra_letter_spacing: 1.6, ..Default::default() });
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(Pos2::new(rect.left(), text_top(ui.painter(), font(MONO_MEDIUM, 10.0), rect.center().y)), galley, DIM);
    let mut right = rect.right();
    for key in keys.iter().rev() {
        right = key_cap(ui, Pos2::new(right, rect.center().y), key, false, DIM).left() - 5.0;
    }
}

/// a section's name with a few dim words at its right, cut in their middle where they would run into the name.
pub fn heading_note(ui: &mut egui::Ui, text: &str, note: &str) {
    heading(ui, text, &[]);
    let rect = ui.min_rect();
    let last = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 16.0), rect.max);
    let mut job = LayoutJob::default();
    job.append(&text.to_uppercase(), 0.0, TextFormat { font_id: font(MONO_MEDIUM, 10.0), color: DIM, extra_letter_spacing: 1.6, ..Default::default() });
    let taken = ui.painter().layout_job(job).size().x + 12.0;
    let galley = super::cut_middle(ui.painter(), note, font(MONO_MEDIUM, 10.0), DIM, last.width() - taken);
    ui.painter().galley(Pos2::new(last.right() - galley.size().x, text_top(ui.painter(), font(MONO_MEDIUM, 10.0), last.center().y)), galley, DIM);
}

/// a section's name with a small outlined button at its right. true when the button is clicked.
pub fn heading_button(ui: &mut egui::Ui, text: &str, button: &str) -> bool {
    heading(ui, text, &[]);
    let rect = ui.min_rect();
    let last = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 16.0), rect.max);
    let galley = ui.painter().layout_no_wrap(button.to_string(), font(SANS, 11.5), FG);
    let frame = Rect::from_min_max(Pos2::new(last.right() - galley.size().x - 14.0, last.center().y - 9.0), Pos2::new(last.right(), last.center().y + 9.0));
    let response = ui.interact(frame, ui.scope_id().with((text, button)), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(frame, 0.0, HOVER);
    }
    ui.painter().rect_stroke(frame, 0.0, (1.0, LINE), egui::StrokeKind::Inside);
    ui.painter().galley(Pos2::new(frame.left() + 7.0, text_top(ui.painter(), font(SANS, 11.5), frame.center().y)), galley, FG);
    response.clicked()
}

/// a line of the metadata's rows, wrapped to `width`: words in archivo, or a name or a value in mono. its first
/// letter stands `lead` in, after a mark drawn apart from it
fn fact_line(text: &str, color: Color32, width: f32, words: bool, lead: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    // long paths have no spaces to break at
    job.wrap.break_anywhere = !text.contains(' ');
    let font_id = if words { font(SANS, 12.0) } else { font(MONO, 11.5) };
    job.append(text, lead, TextFormat { font_id, color, line_height: Some(11.5 * 1.35), ..Default::default() });
    job
}

/// a fault's mark, which stands before its value
fn fault_mark() -> LayoutJob {
    fact_line("! ", AMBER, f32::INFINITY, true, 0.0)
}

/// the metadata's rows: a dim name and its value, which wraps, with a rule between groups. amber with a mark is a
/// fault in the file; dim is what the file does not say, with the assumption in use. a value's text is selected with
/// the pointer, for control + C (the owner's ask, 2026-11-27); a fault's mark stands apart from its value, where it
/// stood, and is not copied with it.
pub fn rows(ui: &mut egui::Ui, groups: &[Vec<Row>]) {
    const NAME: f32 = 86.0;
    ui.spacing_mut().item_spacing.y = 5.0;
    for (i, group) in groups.iter().enumerate() {
        if i > 0 {
            let rule = row(ui, 5.0);
            ui.painter().rect_filled(Rect::from_min_size(Pos2::new(rule.left(), rule.top() + 2.0), Vec2::new(rule.width(), 1.0)), 0.0, LINE);
        }
        for fact in group {
            let color = match fact.tone {
                Tone::Plain => FG,
                Tone::Fault => AMBER,
                Tone::Assumed => DIM,
            };
            let name = ui.painter().layout_job(fact_line(fact.label, DIM, NAME, false, 0.0));
            let mark = (fact.tone == Tone::Fault).then(|| ui.painter().layout_job(fault_mark()));
            let lead = mark.as_ref().map_or(0.0, |mark| mark.size().x);
            let value = ui.painter().layout_job(fact_line(&fact.value, color, ui.available_width() - NAME - 10.0, fact.tone != Tone::Plain, lead));
            let (rect, line) = ui.allocate_exact_size(Vec2::new(ui.available_width(), name.size().y.max(value.size().y)), Sense::hover());
            ui.painter().galley(rect.min, name, DIM);
            let at = Pos2::new(rect.left() + NAME + 10.0, rect.top());
            if let Some(mark) = mark {
                ui.painter().galley(at, mark, AMBER);
            }
            // the value's whole column takes the pointer, so a drag past its last letter selects to there; and never
            // the keyboard: the keys stay the player's
            let taken = ui.interact(Rect::from_min_max(at, rect.max), line.id.with("value"), Sense::click_and_drag() - Sense::FOCUSABLE);
            LabelSelectionState::label_text_selection(ui, &taken, at, value, color, egui::Stroke::NONE);
            // a click alone selects nothing. egui keeps an empty selection where it fell, and a copy of an empty
            // selection is the whole value: control + C would copy text that nothing shows as selected
            if taken.clicked() && !taken.double_clicked() && !taken.triple_clicked() {
                ui.ctx().plugin::<LabelSelectionState>().lock().clear_selection();
            }
        }
    }
}

/// a row of choices, one of them lit. returns the one clicked.
pub fn segments(ui: &mut egui::Ui, name: &str, labels: &[&str], on: Option<usize>) -> Option<usize> {
    let rect = row(ui, 28.0);
    let painter = ui.painter().clone();
    painter.rect_stroke(rect, 0.0, (1.0, LINE), egui::StrokeKind::Inside);
    let inner = rect.shrink(1.0);
    let width = inner.width() / labels.len() as f32;
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let cell = Rect::from_min_size(Pos2::new(inner.left() + width * i as f32, inner.top()), Vec2::new(width, inner.height()));
        let response = ui.interact(cell, ui.scope_id().with((name, i)), Sense::click());
        if on == Some(i) {
            painter.rect_filled(cell, 0.0, CHOSEN);
        } else if response.hovered() {
            painter.rect_filled(cell, 0.0, HOVER);
        }
        if i > 0 {
            painter.rect_filled(Rect::from_min_size(cell.min, Vec2::new(1.0, cell.height())), 0.0, LINE);
        }
        let color = if on == Some(i) { ON_CHOSEN } else { DIM };
        let galley = painter.layout_no_wrap(label.to_string(), font(MONO_MEDIUM, 11.0), color);
        painter.galley(Pos2::new(cell.center().x - galley.size().x / 2.0, text_top(&painter, font(MONO_MEDIUM, 11.0), cell.center().y)), galley, color);
        if response.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// outlined buttons side by side, each with its name and the key that does the same; lit while on. returns the one
/// clicked.
pub fn buttons(ui: &mut egui::Ui, name: &str, items: &[(&str, &str, bool)]) -> Option<usize> {
    let rect = row(ui, 30.0);
    let painter = ui.painter().clone();
    let (mut x, mut clicked) = (rect.left(), None);
    for (i, (label, key, on)) in items.iter().enumerate() {
        let color = if *on { ON_CHOSEN } else { FG };
        let galley = painter.layout_no_wrap(label.to_string(), font(SANS, 12.0), color);
        let key_width = if key.is_empty() { 0.0 } else { painter.layout_no_wrap(key.to_string(), font(MONO_MEDIUM, 10.0), color).size().x + 10.0 + 7.0 };
        let button = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(9.0 + galley.size().x + key_width + 9.0, rect.height()));
        let response = ui.interact(button, ui.scope_id().with((name, i)), Sense::click());
        if *on {
            painter.rect_filled(button, 0.0, CHOSEN);
        } else if response.hovered() {
            painter.rect_filled(button, 0.0, HOVER);
        }
        painter.rect_stroke(button, 0.0, (1.0, LINE), egui::StrokeKind::Inside);
        let text_at = Pos2::new(button.left() + 9.0, text_top(&painter, font(SANS, 12.0), button.center().y));
        let text_right = text_at.x + galley.size().x;
        painter.galley(text_at, galley, color);
        if !key.is_empty() {
            key_cap(ui, Pos2::new(text_right + 7.0, button.center().y), key, true, if *on { ON_CHOSEN } else { DIM });
        }
        if response.clicked() {
            clicked = Some(i);
        }
        x = button.right() + 6.0;
    }
    clicked
}

/// a prompt's two buttons at its right: one that lets it go, and the one it asks you to confirm, in the accent (a
/// popup's accent is its switch and the action it asks you to confirm: the owner's word, 2026-11-26). returns 0 for
/// the first clicked, 1 for the one confirmed.
pub fn confirm(ui: &mut egui::Ui, name: &str, cancel: &str, go: &str) -> Option<usize> {
    let rect = row(ui, 30.0);
    let painter = ui.painter().clone();
    let (mut right, mut clicked) = (rect.right(), None);
    for (i, label) in [(1, go), (0, cancel)] {
        let color = if i == 1 { ON_CHOSEN } else { FG };
        let galley = painter.layout_no_wrap(label.to_string(), font(SANS, 12.0), color);
        let button = Rect::from_min_max(Pos2::new(right - 9.0 - galley.size().x - 9.0, rect.top()), Pos2::new(right, rect.bottom()));
        let response = ui.interact(button, ui.scope_id().with((name, i)), Sense::click());
        if i == 1 {
            painter.rect_filled(button, 0.0, ACCENT);
        } else {
            if response.hovered() {
                painter.rect_filled(button, 0.0, HOVER);
            }
            painter.rect_stroke(button, 0.0, (1.0, LINE), egui::StrokeKind::Inside);
        }
        painter.galley(Pos2::new(button.left() + 9.0, text_top(&painter, font(SANS, 12.0), button.center().y)), galley, color);
        if response.clicked() {
            clicked = Some(i);
        }
        right = button.left() - 6.0;
    }
    clicked
}

/// a line of words in a menu, wrapped to its width.
pub fn line(ui: &mut egui::Ui, text: &str, color: Color32) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    job.append(text, 0.0, TextFormat { font_id: font(SANS, 12.0), color, line_height: Some(12.0 * 1.35), ..Default::default() });
    let galley = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

/// a slider in `rect`, standing at `at` (0 to 1), in `color`: the accent in a menu, plain on the bar. returns where
/// it was moved to.
pub fn slider(ui: &mut egui::Ui, name: &str, rect: Rect, at: f32, color: Color32) -> Option<f32> {
    // square, as the timebar's head and the trim's markers are (the owner's word, 2026-11-27): a track with square
    // ends and an upright knob 4 across, 14 high
    const KNOB: Vec2 = Vec2::new(4.0, 14.0);
    let response = ui.interact(rect, ui.scope_id().with(name), Sense::click_and_drag());
    let (low, high) = (rect.left() + KNOB.x / 2.0, rect.right() - KNOB.x / 2.0);
    let slid = response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on() || response.clicked()).map(|p| ((p.x - low) / (high - low)).clamp(0.0, 1.0));
    let knob = Pos2::new(low + (high - low) * slid.unwrap_or(at).clamp(0.0, 1.0), rect.center().y);
    let track = Rect::from_min_max(Pos2::new(rect.left(), knob.y - 2.0), Pos2::new(rect.right(), knob.y + 2.0));
    let painter = ui.painter();
    painter.rect_filled(track, 0.0, TRACK);
    painter.rect_filled(Rect::from_min_max(track.min, Pos2::new(knob.x, track.bottom())), 0.0, color);
    painter.rect_filled(Rect::from_center_size(knob, KNOB), 0.0, color);
    slid
}

/// a boxed number with its unit after it, its right middle at `right`. it shows `shown` until it is typed into.
/// returns the box, and what was typed once enter is pressed or the field is left (escape leaves it unchanged).
pub fn field(ui: &mut egui::Ui, name: &str, right: Pos2, shown: &str, unit: &str, small: bool) -> (Rect, Option<String>) {
    field_with(ui, name, right, shown, unit, if small { (5.0, 32.0) } else { (7.0, 46.0) }, |c| c.is_ascii_digit() || c == '.')
}

/// how wide a field is with this unit, and the room each side of its text and the text's own: `field_with`'s `size`.
pub fn field_width(painter: &egui::Painter, unit: &str, (pad, width): (f32, f32)) -> f32 {
    let unit = painter.layout_no_wrap(unit.to_string(), font(MONO_MEDIUM, 11.5), DIM).size().x;
    1.0 + pad + width + if unit > 0.0 { 4.0 + unit } else { 0.0 } + pad + 1.0
}

/// `field`, with the room each side of the text and the text's own width in `size`, taking only the characters
/// `keep` keeps.
pub fn field_with(ui: &mut egui::Ui, name: &str, right: Pos2, shown: &str, unit: &str, (pad, width): (f32, f32), keep: fn(char) -> bool) -> (Rect, Option<String>) {
    let painter = ui.painter().clone();
    let size = Vec2::new(field_width(&painter, unit, (pad, width)), ROW);
    let unit = painter.layout_no_wrap(unit.to_string(), font(MONO_MEDIUM, 11.5), DIM);
    let gap = if unit.size().x > 0.0 { 4.0 } else { 0.0 };
    let rect = Rect::from_min_size(Pos2::new(right.x - size.x, right.y - size.y / 2.0), size);
    // the number is laid out by egui, which centers a line by its box: it is lifted by the difference
    let lift = text_top(&painter, font(MONO_MEDIUM, 11.5), 0.0) + painter.layout_no_wrap("0".to_string(), font(MONO_MEDIUM, 11.5), FG).size().y / 2.0;
    let number = Rect::from_min_size(rect.min + Vec2::new(1.0 + pad, 1.0 + lift), Vec2::new(width, ROW - 2.0));

    // what is being typed is kept between passes only while the field has the keyboard
    let id = ui.scope_id().with(name);
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| shown.to_string());
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(number).layout(egui::Layout::right_to_left(Align::Center)));
    let edit = inside.add(egui::TextEdit::singleline(&mut text).id(id.with("edit")).frame(egui::Frame::NONE).font(font(MONO_MEDIUM, 11.5)).text_color(FG).align(Align2::RIGHT_CENTER).margin(egui::Margin::ZERO).desired_width(width).clip_text(true));
    text.retain(keep);
    let entered = (edit.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape))).then(|| text.clone());
    // asked before the store below is opened: egui's own state is behind one lock
    let focused = edit.has_focus();
    ui.data_mut(|d| {
        if focused {
            d.insert_temp(id, text);
        } else {
            d.remove::<String>(id);
        }
    });
    painter.rect_stroke(rect, 0.0, (1.0, if focused { ACCENT } else { LINE }), egui::StrokeKind::Inside);
    painter.galley(Pos2::new(number.right() + gap, text_top(&painter, font(MONO_MEDIUM, 11.5), rect.center().y)), unit, DIM);
    (rect, entered)
}

/// a switch at the left of `rect` with its label, and the key that does the same: after the label, or `key_right`,
/// at the right end. all of `rect` takes the click. true when clicked.
pub fn switch(ui: &mut egui::Ui, name: &str, rect: Rect, on: bool, label: &str, key: &str, key_right: bool) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(name), Sense::click());
    let painter = ui.painter().clone();
    let color = if on { ACCENT } else { DIM };
    let frame = Rect::from_min_size(Pos2::new(rect.left(), rect.center().y - 7.0), Vec2::new(26.0, 14.0));
    painter.rect_stroke(frame, 0.0, (1.0, color), egui::StrokeKind::Inside);
    painter.rect_filled(Rect::from_min_size(frame.min + Vec2::new(if on { 15.0 } else { 3.0 }, 3.0), Vec2::splat(8.0)), 0.0, color);
    let galley = painter.layout_no_wrap(label.to_string(), font(SANS, 12.0), FG);
    let after = frame.right() + 9.0 + galley.size().x + 9.0;
    painter.galley(Pos2::new(frame.right() + 9.0, text_top(&painter, font(SANS, 12.0), rect.center().y)), galley, FG);
    if !key.is_empty() {
        key_cap(ui, Pos2::new(if key_right { rect.right() } else { after }, rect.center().y), key, !key_right, DIM);
    }
    response.clicked()
}

/// a few words of explanation under a control.
pub fn note(ui: &mut egui::Ui, text: &str) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    job.append(text, 0.0, TextFormat { font_id: font(SANS, 11.5), color: DIM, line_height: Some(11.5 * 1.4), ..Default::default() });
    let galley = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, DIM);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a fault's value, laid out after its mark, stands where it stood when the mark and it were one text: as many
    /// lines, each with the words it had, as high, and its first letter where it was. the panel's rows keep their
    /// look, and the value is copied without the mark.
    #[test]
    fn a_faults_value_stands_after_its_mark_where_it_stood_as_one_text_with_it() {
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            // the value's column in the panel: 372 less its line and padding, the name and the gap
            let width = 372.0 - 26.0 - 96.0;
            for value in ["2 frames are missing", "0.5 s, 12.5 frames longer than the picture: a player that trusts the sound's length runs past the last frame", "variable: frames last 1/24 s to 1/12 s"] {
                let lead = ui.painter().layout_job(fault_mark()).size().x;
                let (as_one, apart) = (ui.painter().layout_job(fact_line(&format!("! {value}"), AMBER, width, true, 0.0)), ui.painter().layout_job(fact_line(value, AMBER, width, true, lead)));
                assert_eq!(apart.text(), value);
                assert_eq!((apart.rows.len(), apart.size().y), (as_one.rows.len(), as_one.size().y), "{value}");
                for (n, (one, own)) in as_one.rows.iter().zip(&apart.rows).enumerate() {
                    // the first line had the mark and its space before the value
                    let was = &one.row.glyphs[if n == 0 { 2 } else { 0 }..];
                    assert_eq!(was.iter().map(|g| g.chr).collect::<String>(), own.row.glyphs.iter().map(|g| g.chr).collect::<String>(), "line {n} of {value}");
                    assert!((was[0].pos.x - own.row.glyphs[0].pos.x).abs() < 0.5 && one.pos.y == own.pos.y, "line {n} of {value} starts at {:?}, and started at {:?}", own.row.glyphs[0].pos, was[0].pos);
                }
            }
        });
        out.textures_delta.clear();
    }
}
