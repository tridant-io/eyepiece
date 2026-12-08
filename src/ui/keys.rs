//! every command that has a key, in one table. help's keys page (`?`, fig. 39), the right-click menu and the tooltips
//! on the strip's and the bar's buttons are all read from it, so they say the same. it holds only keys that work.

use super::{font, text_top, widgets, ACCENT, DIM, FG, HOVER, LINE, SANS};
use crate::event::{Key, Mods};
use egui::{Align2, Pos2, Rect, Sense};

pub const NONE: Mods = Mods { shift: false, alt: false, ctrl: false };
pub const SHIFT: Mods = Mods { shift: true, alt: false, ctrl: false };
pub const CTRL: Mods = Mods { shift: false, alt: false, ctrl: true };
const ALT: Mods = Mods { shift: false, alt: true, ctrl: false };
pub const CTRL_SHIFT: Mods = Mods { shift: true, alt: false, ctrl: true };

/// one entry of the table.
struct Command {
    /// what it does, as the right-click menu and a tooltip say it. None keeps it out of the menu: another key for a
    /// command that is there, what the pointer does, and esc
    name: Option<&'static str>,
    /// its key, as shown
    key: &'static str,
    /// the key that does it, which the menu sends. None for what only the pointer does
    send: Option<(Key, Mods)>,
    /// what its line of the table of keys says. entries one after another that say the same share a line, their keys
    /// side by side. None leaves it to the menu
    line: Option<&'static str>,
    /// what a row of the menu with no key does
    does: Option<Unkeyed>,
}

/// what the right-click menu does that no key does
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unkeyed {
    /// a copy takes the clip's notes on its frames, or none: the other way from now
    CopyNotes,
    /// a speed, a volume or a zoom, from a slider of the mac's menu bar
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Speed(f64),
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Volume(f32),
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Zoom(f32),
    /// settings' about page, from "about eyepiece" in the mac's own menu
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    About,
}

/// settings' key, which on a mac is in eyepiece's own menu, under about, as a mac's programs have it (the owner's
/// ask, 2026-12-06), and so in no other menu of the bar
pub const SETTINGS: (Key, Mods) = (Key::Comma, CTRL);

/// a row of the mac's menu bar: a command, or a slider in place of the two that step a number up and down
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BarRow {
    Row(&'static str, Chosen),
    Slider(Slider),
    /// open recent: the files opened last, filled in as the menu opens
    Recent,
}

/// what a slider of the menu bar sets
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slider {
    Speed,
    Volume,
    Zoom,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl Slider {
    /// the two rows a slider stands in for: slower and faster, volume down and up, zoom out and in
    fn for_keys(send: (Key, Mods)) -> Option<Slider> {
        match send {
            (Key::Minus | Key::Equals, SHIFT) => Some(Slider::Speed),
            (Key::Up | Key::Down, NONE) => Some(Slider::Volume),
            (Key::Minus | Key::Equals, NONE) => Some(Slider::Zoom),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Slider::Speed => "speed",
            Slider::Volume => "volume",
            Slider::Zoom => "zoom",
        }
    }

    /// the slider's two ends, and how many stops it snaps to (0: none). speed goes by the ladder's stops; zoom is
    /// even in powers of two, so 1:1 sits where 2x does from it
    pub fn ends(self) -> (f64, f64, usize) {
        match self {
            Slider::Speed => (0.0, (crate::play::SPEEDS.len() - 1) as f64, crate::play::SPEEDS.len()),
            Slider::Volume => (0.0, 1.0, 0),
            Slider::Zoom => (f64::from(crate::view::LADDER[0]).log2(), f64::from(crate::view::LADDER[crate::view::LADDER.len() - 1]).log2(), 0),
        }
    }

    /// what a place on the slider sets
    pub fn level(self, at: f64) -> f64 {
        match self {
            Slider::Speed => crate::play::SPEEDS[at.round().clamp(0.0, (crate::play::SPEEDS.len() - 1) as f64) as usize],
            Slider::Volume => at.clamp(0.0, 1.0),
            Slider::Zoom => at.exp2(),
        }
    }

    /// where a level sits on the slider
    pub fn place(self, level: f64) -> f64 {
        match self {
            Slider::Speed => crate::play::SPEEDS.iter().enumerate().min_by(|a, b| (a.1 - level).abs().total_cmp(&(b.1 - level).abs())).map_or(0.0, |(i, _)| i as f64),
            Slider::Volume => level,
            Slider::Zoom => level.max(1e-3).log2(),
        }
    }

    /// a level as the row says it: "1.5×", "80%"
    pub fn said(self, level: f64) -> String {
        match self {
            Slider::Speed => format!("{level}×"),
            Slider::Volume | Slider::Zoom => format!("{:.0}%", level * 100.0),
        }
    }

    /// what setting the level does
    pub fn chosen(self, level: f64) -> Unkeyed {
        match self {
            Slider::Speed => Unkeyed::Speed(level),
            Slider::Volume => Unkeyed::Volume(level as f32),
            Slider::Zoom => Unkeyed::Zoom(level as f32),
        }
    }
}

/// a row of the right-click menu, chosen
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chosen {
    Key(Key, Mods),
    Unkeyed(Unkeyed),
    /// one of the files opened last, by its place in the list, the newest first
    Recent(usize),
}

/// the commands the menus put under file, out of their own sections: open, the files opened last, and export (the
/// owner's ask, 2026-12-06). help's table of keys keeps them where they are
const FILE: [(Key, Mods); 2] = [(Key::O, NONE), (Key::E, CTRL)];

/// the menus' sections: file first, then the table's sections without what file took
fn menu_sections() -> Vec<(&'static str, Vec<&'static Command>)> {
    let filed = |c: &Command| c.send.is_some_and(|send| FILE.contains(&send));
    let file = FILE.iter().filter_map(|&send| commands().find(|c| c.send == Some(send) && c.name.is_some())).collect();
    std::iter::once(("file", file)).chain(SECTIONS.iter().map(|(section, commands)| (*section, commands.iter().filter(|c| !filed(c)).collect()))).collect()
}

/// how many of the files opened last the right-click menu lists
const RECENT_ROWS: usize = 5;

/// a row of the right-click menu: a command, or one of the files opened last
enum Row<'a> {
    Command(&'static Command),
    Recent(usize, &'a str),
}

/// a command on the table of keys and in the menu
const fn both(line: &'static str, name: &'static str, key: &'static str, k: Key, mods: Mods) -> Command {
    Command { name: Some(name), key, send: Some((k, mods)), line: Some(line), does: None }
}

/// a command in the menu that the table leaves out
const fn menu_only(name: &'static str, key: &'static str, k: Key, mods: Mods) -> Command {
    Command { name: Some(name), key, send: Some((k, mods)), line: None, does: None }
}

/// another key for a command, or esc: on the table only
const fn also(line: &'static str, key: &'static str, k: Key, mods: Mods) -> Command {
    Command { name: None, key, send: Some((k, mods)), line: Some(line), does: None }
}

/// what the table names and the menu cannot send: what the pointer does, and the arrows taken together
const fn table_only(line: &'static str, key: &'static str) -> Command {
    Command { name: None, key, send: None, line: Some(line), does: None }
}

/// a command in the menu that has no key (none is free that says it)
const fn unkeyed(name: &'static str, does: Unkeyed) -> Command {
    Command { name: Some(name), key: "", send: None, line: None, does: Some(does) }
}

/// the name a row of the menu shows: the clip's notes go with a copy (`notes`) until the row says to leave them out;
/// and control + C copies the marks selected in markup mode (`marks`) and not the frame (the owner's ask, 2026-11-27)
fn shown_name(c: &Command, notes: bool, marks: bool) -> Option<&'static str> {
    match c.does {
        Some(Unkeyed::CopyNotes) if notes => Some("exclude notes from a copy"),
        Some(Unkeyed::CopyNotes) => Some("include notes in a copy"),
        _ if marks && c.send == Some((Key::C, CTRL)) => Some("copy marks"),
        _ => c.name,
    }
}

/// the table: the menu's sections, in the order of the design's table of keys. the design's words, except where the
/// build differs: - and = zoom (the owner's keys) and speed takes shift, a double click is fullscreen (the owner's
/// change). the left and right arrows and ↔ are not in the type, so
/// those arrows are named in words and the readout switches "frames / timecode".
const SECTIONS: &[(&str, &[Command])] = &[
    (
        "play",
        &[
            both("play / pause", "play / pause", "space", Key::Space, NONE),
            both("previous / next frame", "previous frame", "F", Key::F, NONE),
            both("previous / next frame", "next frame", "G", Key::G, NONE),
            also("previous / next frame", "left", Key::Left, NONE),
            also("previous / next frame", "right", Key::Right, NONE),
            both("first / last frame", "first frame", "shift F", Key::F, SHIFT),
            both("first / last frame", "last frame", "shift G", Key::G, SHIFT),
            also("first / last frame", "home", Key::Home, NONE),
            also("first / last frame", "end", Key::End, NONE),
            menu_only("ten frames back", "shift left", Key::Left, SHIFT),
            menu_only("ten frames forward", "shift right", Key::Right, SHIFT),
            both("reverse · stop · forward", "reverse", "J", Key::J, NONE),
            both("reverse · stop · forward", "stop", "K", Key::K, NONE),
            both("reverse · stop · forward", "forward", "L", Key::L, NONE),
            table_only("scrub", "wheel"),
        ],
    ),
    (
        "zoom",
        &[
            table_only("zoom at the pointer", "shift wheel"),
            both("fit · 1:1 · 2×", "fit", "0", Key::Digit0, NONE),
            both("fit · 1:1 · 2×", "1:1", "1", Key::Digit1, NONE),
            both("fit · 1:1 · 2×", "2×", "2", Key::Digit2, NONE),
            both("zoom out / in", "zoom out", "-", Key::Minus, NONE),
            both("zoom out / in", "zoom in", "=", Key::Equals, NONE),
            table_only("fullscreen", "double-click"),
            table_only("pan", "alt arrows"),
            menu_only("pan left", "alt left", Key::Left, ALT),
            menu_only("pan right", "alt right", Key::Right, ALT),
            menu_only("pan up", "alt ↑", Key::Up, ALT),
            menu_only("pan down", "alt ↓", Key::Down, ALT),
        ],
    ),
    (
        "tabs",
        &[
            // the browser's address key shares open's line, as O is what brings the browser up: help's page has no
            // line to spare. on the table only, as the right-click menu is the clip's
            both("open · type or paste a path", "open", "O", Key::O, NONE),
            also("open · type or paste a path", "ctrl L", Key::L, CTRL),
            both("new tab", "new tab", "N", Key::N, NONE),
            both("switch tabs", "previous tab", "[", Key::BracketLeft, NONE),
            both("switch tabs", "next tab", "]", Key::BracketRight, NONE),
            both("previous / next clip", "previous clip of the folder", "ctrl left", Key::Left, CTRL),
            both("previous / next clip", "next clip of the folder", "ctrl right", Key::Right, CTRL),
            menu_only("close tab", "ctrl W", Key::W, CTRL),
            menu_only("reopen closed tab", "ctrl shift T", Key::T, CTRL_SHIFT),
        ],
    ),
    (
        "loop and speed",
        &[
            both("loop off · one · all", "loop off · one · all", "R", Key::R, NONE),
            both("loop analysis", "loop analysis", "A", Key::A, NONE),
            both("slower / faster", "slower", "shift -", Key::Minus, SHIFT),
            both("slower / faster", "faster", "shift =", Key::Equals, SHIFT),
            menu_only("1× speed", "backspace", Key::Backspace, NONE),
        ],
    ),
    (
        "trim",
        &[
            // in markup mode with a group selected the same keys set the group's in and out
            both("set in / out, a group's in markup", "set in", "shift [", Key::BracketLeft, SHIFT),
            both("set in / out, a group's in markup", "set out", "shift ]", Key::BracketRight, SHIFT),
            both("clear in and out", "clear in and out", "shift backspace", Key::Backspace, SHIFT),
            unkeyed("notes: include / exclude", Unkeyed::CopyNotes),
        ],
    ),
    (
        "view",
        &[
            both("frames / timecode", "frames / timecode", "T", Key::T, NONE),
            both("pin metadata", "pin metadata", "I", Key::I, NONE),
            both("grid · center lines", "grid", "D", Key::D, NONE),
            both("grid · center lines", "center lines", "C", Key::C, NONE),
            both("mirror · flip · rotate", "mirror", "H", Key::H, NONE),
            both("mirror · flip · rotate", "flip", "V", Key::V, NONE),
            both("mirror · flip · rotate", "rotate", "Q", Key::Q, NONE),
        ],
    ),
    (
        "screenshot",
        &[
            // which is which, in their names (the owner's word, 2026-11-27): the file's frame whole, or the window's view
            both("full frame · as shown", "screenshot, full frame", "S", Key::S, NONE),
            both("full frame · as shown", "screenshot, as shown", "shift S", Key::S, SHIFT),
            // copy and paste share markup's line: help's page has no line to spare. control + C is the marks selected
            // in markup mode or the text selected in the metadata panel, and with neither the frame
            both("markup · copy · paste", "markup mode", "E", Key::E, NONE),
            both("markup · copy · paste", "copy frame", "ctrl C", Key::C, CTRL),
            both("markup · copy · paste", "paste marks", "ctrl V", Key::V, CTRL),
            menu_only("undo a change to marks", "ctrl Z", Key::Z, CTRL),
            menu_only("redo a change to marks", "ctrl shift Z", Key::Z, CTRL_SHIFT),
        ],
    ),
    (
        "sound",
        &[
            both("mute · volume", "mute", "M", Key::M, NONE),
            both("mute · volume", "volume up", "↑", Key::Up, NONE),
            both("mute · volume", "volume down", "↓", Key::Down, NONE),
        ],
    ),
    (
        "window",
        &[
            both("fullscreen", "fullscreen", "P", Key::P, NONE),
            both("fullscreen", "fullscreen on the next display", "shift P", Key::P, SHIFT),
            table_only("every command", "right-click"),
            both("help, on this page", "help", "?", Key::Slash, SHIFT),
            // export shares settings' line, as both open a panel: help's page has no line to spare. plain E is markup
            both("settings · export", "settings", "ctrl ,", Key::Comma, CTRL),
            both("settings · export", "export", "ctrl E", Key::E, CTRL),
            also("leave fullscreen, close, browse", "esc", Key::Escape, NONE),
        ],
    ),
];

// the right-click menu: as wide as the bar's menus, a row 24 high
/// two columns of the design's 268 menu, with a gap between
const MENU_WIDTH: f32 = 520.0;
const MENU_GAP: f32 = 16.0;
const MENU_ROW: f32 = 24.0;

fn commands() -> impl Iterator<Item = &'static Command> {
    SECTIONS.iter().flat_map(|(_, commands)| commands.iter())
}

/// the table of keys, line by line: the entries on each line, and what it says.
fn grouped() -> Vec<(Vec<&'static Command>, &'static str)> {
    grouped_of(commands())
}

/// `commands` line by line, as `grouped` lays out the whole table.
fn grouped_of(commands: impl Iterator<Item = &'static Command>) -> Vec<(Vec<&'static Command>, &'static str)> {
    let mut lines: Vec<(Vec<&'static Command>, &'static str)> = Vec::new();
    for c in commands {
        let Some(said) = c.line else { continue };
        match lines.last_mut() {
            Some((on, words)) if *words == said => on.push(c),
            _ => lines.push((vec![c], said)),
        }
    }
    lines
}

/// a line's keys side by side, what is held said once: "shift F G", "shift - =".
fn joined(on: &[&Command]) -> String {
    let held = |key: &'static str| key.rsplit_once(' ').map(|(held, _)| held);
    let mut text = String::new();
    for (i, c) in on.iter().enumerate() {
        if i > 0 {
            text.push(' ');
        }
        match c.key.rsplit_once(' ') {
            Some((held_here, last)) if i > 0 && held(on[i - 1].key) == Some(held_here) => text.push_str(last),
            _ => text.push_str(c.key),
        }
    }
    text
}

/// the table of keys by section, for help's keys page: each section's name, and its lines' keys and words.
pub fn sections() -> Vec<(&'static str, Vec<(String, &'static str)>)> {
    SECTIONS.iter().map(|(name, commands)| (*name, grouped_of(commands.iter()).into_iter().map(|(on, words)| (joined(&on), words)).collect())).collect()
}

/// the right-click menu's rows by section, for the mac's menu bar: each row's name and what choosing it does. a
/// slider stands in for the two rows that step a number, and loop and speed are menus of their own (the owner,
/// 2026-12-06)
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn bar() -> Vec<(&'static str, Vec<BarRow>)> {
    let mut menus: Vec<(&'static str, Vec<BarRow>)> = Vec::new();
    for (section, commands) in menu_sections() {
        for c in commands {
            let Some(name) = c.name.filter(|_| c.send != Some(SETTINGS)) else { continue };
            let Some(does) = c.send.map(|(key, mods)| Chosen::Key(key, mods)).or(c.does.map(Chosen::Unkeyed)) else { continue };
            let menu = match section {
                "loop and speed" if matches!(c.send, Some((Key::R | Key::A, NONE))) => "loop",
                "loop and speed" => "speed",
                other => other,
            };
            let row = c.send.and_then(Slider::for_keys).map_or(BarRow::Row(name, does), BarRow::Slider);
            if menus.last().is_none_or(|(last, _)| *last != menu) {
                menus.push((menu, Vec::new()));
            }
            let rows = &mut menus.last_mut().unwrap().1;
            // the second of a pair is in the slider already
            if !rows.contains(&row) {
                rows.push(row);
            }
            if c.send == Some((Key::O, NONE)) {
                rows.push(BarRow::Recent);
            }
        }
    }
    menus
}

/// a command by its key, for a button's tooltip: what it does, and the key.
pub fn named(key: Key, mods: Mods) -> Option<(String, String)> {
    commands().filter(|c| c.send == Some((key, mods))).find_map(|c| Some((c.name?.to_string(), c.key.to_string())))
}

/// the line of the table a key is on, for the tooltip of a button that stands for more than one command (a menu):
/// what the line says, and its keys.
pub fn line(key: Key, mods: Mods) -> Option<(String, String)> {
    grouped().into_iter().find(|(on, _)| on.iter().any(|c| c.send == Some((key, mods)))).map(|(on, words)| (words.to_string(), joined(&on)))
}

/// the right-click menu: a field that finds a command, then every command with its key beside it, in sections, in two
/// columns. its corner is at `corner` and it is kept inside `room` by its size when it was `last` drawn; it scrolls
/// when the room is too short. `opened` starts it at its top with the field empty and taking the keys, so typing at
/// once finds; `find` is what has been typed. enter runs the first command found. over a `still` it leaves out
/// what has to do with time, as the bar does, but for play and the loop over one a played folder has `held` for a
/// time; `notes` says a copy takes the clip's notes, and `marks` that marks are selected in markup mode. returns where
/// it was drawn, and the row chosen.
#[allow(clippy::too_many_arguments)]
pub fn menu(ui: &egui::Ui, corner: Pos2, room: Rect, last: Rect, opened: bool, find: &mut String, still: bool, held: bool, (notes, marks): (bool, bool), recent: &[std::path::PathBuf]) -> (Rect, Option<Chosen>) {
    let at = Pos2::new(corner.x.min(room.right() - last.width()).max(room.left()), corner.y.min(room.bottom() - last.height()).max(room.top()));
    let mut chosen = None;
    let drawn = widgets::menu(ui, "commands", at, Align2::LEFT_TOP, MENU_WIDTH, 1.0, |ui| {
        // the menu's own border and padding take 26 of the room. both limits are given: a menu is as tall as it was
        // last drawn, and the first time is no taller than egui's default
        let most = room.height() - 26.0;
        let mut scroll = egui::ScrollArea::vertical().max_height(most).min_scrolled_height(most);
        if opened {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        // the field: outlined in the line's color, and in the accent while it has the keys, as a menu's field is
        let (field, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 26.0), Sense::hover());
        let id = egui::Id::unique("commands-find");
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(field.shrink2(egui::Vec2::new(8.0, 5.0))));
        let edit = inside.add(egui::TextEdit::singleline(find).id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(font(SANS, 12.0)).text_color(FG).hint_text("find a command").desired_width(field.width() - 16.0));
        if opened {
            edit.request_focus();
        }
        ui.painter().rect_stroke(field, 0.0, (1.0, if edit.has_focus() { ACCENT } else { LINE }), egui::StrokeKind::Inside);
        let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(10.0);
        // what is typed finds a command by what it does or by its key
        let wanted = find.trim().to_lowercase();
        let act = |c: &Command| c.send.map(|(key, mods)| Chosen::Key(key, mods)).or(c.does.map(Chosen::Unkeyed));
        let found = |c: &Command| act(c).is_some() && shown_name(c, notes, marks).is_some_and(|n| wanted.is_empty() || c.key.to_lowercase().contains(&wanted) || n.contains(&wanted));
        let kept = |c: &Command| held && (c.send == Some((Key::Space, NONE)) || c.send == Some((Key::R, NONE)));
        let timeless = |section: &str, c: &Command| still && (matches!(section, "play" | "loop and speed" | "trim" | "sound") || c.send == Some((Key::T, NONE))) && !kept(c);
        // the files opened last follow open, by name, and are found by it
        let names: Vec<String> = recent.iter().take(RECENT_ROWS).map(|path| path.file_name().map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy()).into_owned()).collect();
        let mut shown: Vec<(&str, Vec<Row>)> = Vec::new();
        for (section, commands) in menu_sections() {
            let mut rows = Vec::new();
            for c in commands {
                if found(c) && !timeless(section, c) {
                    rows.push(Row::Command(c));
                }
                if c.send == Some((Key::O, NONE)) {
                    rows.extend(names.iter().enumerate().filter(|(_, name)| wanted.is_empty() || name.to_lowercase().contains(&wanted)).map(|(i, name)| Row::Recent(i, name.as_str())));
                }
            }
            if !rows.is_empty() {
                shown.push((section, rows));
            }
        }
        let does = |row: &Row| match row {
            Row::Command(c) => act(c),
            Row::Recent(i, _) => Some(Chosen::Recent(*i)),
        };
        if entered {
            chosen = shown.first().and_then(|(_, rows)| rows.first()).and_then(does);
        }
        // the sections in two columns, split where the left holds about half the rows; a heading counts as one
        let weight: Vec<usize> = shown.iter().map(|(_, commands)| commands.len() + 2).collect();
        let half = weight.iter().sum::<usize>().div_ceil(2);
        let mut split = 0;
        let mut taken = 0;
        while split < shown.len() && taken + weight[split] / 2 < half {
            taken += weight[split];
            split += 1;
        }
        // what was found is one list, as wide as the menu
        let split = if wanted.is_empty() { split } else { shown.len() };
        scroll.show(ui, |ui| {
            if shown.is_empty() {
                ui.label(egui::RichText::new("no command says that").font(font(SANS, 12.0)).color(DIM));
                return;
            }
            let column = if split < shown.len() { (ui.available_width() - MENU_GAP) / 2.0 } else { ui.available_width() };
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = MENU_GAP;
                for part in [&shown[..split], &shown[split..]].into_iter().filter(|part| !part.is_empty()) {
                    ui.vertical(|ui| {
                        ui.set_width(column);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (i, (section, commands)) in part.iter().enumerate() {
                            if i > 0 {
                                ui.add_space(10.0);
                            }
                            widgets::heading(ui, section, &[]);
                            ui.add_space(4.0);
                            for shown_row in commands {
                                let (name, key) = match shown_row {
                                    Row::Command(c) => (shown_name(c, notes, marks), c.key),
                                    Row::Recent(_, name) => (Some(*name), ""),
                                };
                                let (Some(name), Some(does)) = (name, does(shown_row)) else { continue };
                                let row = widgets::row(ui, MENU_ROW);
                                let response = ui.interact(row, ui.scope_id().with(name).with(matches!(shown_row, Row::Recent(..)).then_some(row.top() as i32)), Sense::click());
                                if response.hovered() {
                                    ui.painter().rect_filled(row, 3.0, HOVER);
                                }
                                let galley = ui.painter().layout_no_wrap(name.to_string(), font(SANS, 12.0), FG);
                                ui.painter().galley(Pos2::new(row.left() + 6.0, text_top(ui.painter(), font(SANS, 12.0), row.center().y)), galley, FG);
                                if !key.is_empty() {
                                    widgets::key_cap(ui, Pos2::new(row.right() - 6.0, row.center().y), key, false, DIM);
                                }
                                if response.clicked() {
                                    chosen = Some(does);
                                }
                            }
                        }
                    });
                }
            });
        });
    });
    (drawn, chosen)
}

#[cfg(test)]
mod tests {
    use super::super::MONO_MEDIUM;
    use super::*;

    /// a key's name, from the key itself: what the table shows must be what the menu sends.
    fn shown((key, mods): (Key, Mods)) -> String {
        let name = match key {
            Key::Space => "space".to_string(),
            Key::Escape => "esc".to_string(),
            Key::Backspace => "backspace".to_string(),
            Key::Home => "home".to_string(),
            Key::End => "end".to_string(),
            Key::PageUp => "page up".to_string(),
            Key::PageDown => "page down".to_string(),
            Key::Left => "left".to_string(),
            Key::Right => "right".to_string(),
            Key::Up => "↑".to_string(),
            Key::Down => "↓".to_string(),
            Key::Digit0 => "0".to_string(),
            Key::Digit1 => "1".to_string(),
            Key::Digit2 => "2".to_string(),
            Key::Minus => "-".to_string(),
            Key::Equals => "=".to_string(),
            Key::BracketLeft => "[".to_string(),
            Key::BracketRight => "]".to_string(),
            Key::Comma => ",".to_string(),
            // shift + slash is the question mark
            Key::Slash if mods == SHIFT => return "?".to_string(),
            letter => format!("{letter:?}"),
        };
        let held = [(mods.ctrl, "ctrl "), (mods.shift, "shift "), (mods.alt, "alt ")];
        held.iter().filter(|(on, _)| *on).map(|(_, word)| *word).collect::<String>() + &name
    }

    #[test]
    fn every_key_is_in_the_table_once_and_shown_as_it_is_sent() {
        let mut sent = Vec::new();
        let mut keys = Vec::new();
        for c in commands().filter(|c| !c.key.is_empty()) {
            assert!(!keys.contains(&c.key), "{} is in the table twice", c.key);
            keys.push(c.key);
            if let Some(send) = c.send {
                assert!(!sent.contains(&send), "{send:?} is in the table twice");
                sent.push(send);
                assert_eq!(shown(send), c.key, "the row shows {} and sends {send:?}", c.key);
            }
        }
    }

    /// the mac's menu bar has the right-click menu's rows, in its sections, each doing what the row does there, but
    /// loop and speed apart, and a slider for each number stepped up and down.
    #[test]
    fn the_menu_bar_has_the_right_click_menus_rows() {
        let bar = bar();
        let names: Vec<_> = bar.iter().map(|(section, _)| *section).collect();
        assert_eq!(names, ["file", "play", "zoom", "tabs", "loop", "speed", "trim", "view", "screenshot", "sound", "window"]);
        assert_eq!(bar.iter().map(|(_, rows)| rows.len()).sum::<usize>(), 57 + 1 - 6 + 3 + 1 - 1, "every keyed row and the one with no key, three pairs as sliders, and open recent; settings is in eyepiece's own menu");
        let rows = |menu: &str| bar.iter().find(|(name, _)| *name == menu).unwrap().1.clone();
        let row = |name: &str| bar.iter().flat_map(|(_, rows)| rows).find_map(|row| match row {
            BarRow::Row(n, chosen) if *n == name => Some(*chosen),
            _ => None,
        });
        assert_eq!(row("close tab"), Some(Chosen::Key(Key::W, CTRL)));
        assert_eq!(row("notes: include / exclude"), Some(Chosen::Unkeyed(Unkeyed::CopyNotes)));
        assert_eq!(row("export"), Some(Chosen::Key(Key::E, CTRL)));
        assert_eq!(row("settings"), None, "settings is in eyepiece's own menu");
        assert_eq!(row("previous / next frame"), None, "a line of the table of keys is not a row");
        assert_eq!(rows("speed"), [BarRow::Slider(Slider::Speed), BarRow::Row("1× speed", Chosen::Key(Key::Backspace, NONE))]);
        assert_eq!(rows("loop").len(), 2);
        assert_eq!(rows("sound"), [BarRow::Row("mute", Chosen::Key(Key::M, NONE)), BarRow::Slider(Slider::Volume)]);
        assert!(rows("zoom").contains(&BarRow::Slider(Slider::Zoom)) && row("zoom in").is_none());
    }

    /// the menus' file section (the owner's ask, 2026-12-06): open, the files opened last, export. help keeps them
    /// where they were, and the other sections no longer have them.
    #[test]
    fn file_has_open_the_files_opened_last_and_export() {
        let menus = menu_sections();
        let (name, file) = &menus[0];
        assert_eq!((*name, file.iter().map(|c| c.send).collect::<Vec<_>>()), ("file", vec![Some((Key::O, NONE)), Some((Key::E, CTRL))]));
        assert!(menus[1..].iter().flat_map(|(_, commands)| commands).all(|c| !FILE.iter().any(|&send| c.send == Some(send))));
        assert_eq!(bar()[0].1, [BarRow::Row("open", Chosen::Key(Key::O, NONE)), BarRow::Recent, BarRow::Row("export", Chosen::Key(Key::E, CTRL))]);
        assert!(sections().iter().any(|(name, _)| *name == "tabs") && line(Key::O, NONE).is_some(), "help's table is as it was");
    }

    /// a slider's place and its level go back and forth, and say what they set.
    #[test]
    fn a_slider_sets_what_it_says() {
        assert_eq!(Slider::Speed.level(Slider::Speed.place(1.5)), 1.5);
        assert_eq!(Slider::Speed.level(Slider::Speed.place(1.4)), 1.5, "speed snaps to the ladder");
        assert_eq!(Slider::Speed.said(0.25), "0.25×");
        assert_eq!(Slider::Speed.said(1.0), "1×");
        assert_eq!(Slider::Zoom.ends(), (-3.0, 6.0, 0));
        assert!((Slider::Zoom.level(Slider::Zoom.place(2.0)) - 2.0).abs() < 1e-9);
        assert_eq!(Slider::Zoom.said(1.0), "100%");
        assert_eq!(Slider::Volume.said(0.8), "80%");
        assert_eq!(Slider::Volume.chosen(0.5), Unkeyed::Volume(0.5));
    }

    /// the menu offers every command that has a key and nothing else, and a row sends the key it shows.
    #[test]
    fn the_menus_rows_send_the_key_they_show() {
        let rows: Vec<_> = commands().filter_map(|c| Some((c.name?, c.key, c.send?))).collect();
        assert_eq!(rows.len(), 57);
        // control + E opens export (plain E is markup mode)
        assert_eq!(named(Key::E, CTRL), Some(("export".to_string(), "ctrl E".to_string())));
        assert_eq!(named(Key::BracketLeft, SHIFT), Some(("set in".to_string(), "shift [".to_string())));
        // control + C is the frame's, or with marks selected in markup mode theirs; control + V pastes them
        let copy = commands().find(|c| c.send == Some((Key::C, CTRL))).expect("a row for control + C");
        assert_eq!([false, true].map(|marks| shown_name(copy, true, marks)), [Some("copy frame"), Some("copy marks")]);
        assert_eq!(named(Key::V, CTRL), Some(("paste marks".to_string(), "ctrl V".to_string())));
        assert_eq!(named(Key::Backspace, SHIFT), Some(("clear in and out".to_string(), "shift backspace".to_string())));
        assert_eq!(named(Key::Z, CTRL_SHIFT), Some(("redo a change to marks".to_string(), "ctrl shift Z".to_string())));
        for (name, key, send) in rows {
            assert_eq!(shown(send), key, "{name}");
            assert_eq!(named(send.0, send.1), Some((name.to_string(), key.to_string())));
        }
        assert!(commands().filter(|c| c.name.is_some()).all(|c| c.send.is_some() != c.does.is_some()), "a row that sends nothing, or two things");
        // one row has no key: no key free says it. it says what a copy is to do with the clip's notes, the other way
        // from now. save without sound is gone: export's sound row and its remove audio do that (the owner, 2026-11-27)
        let unkeyed: Vec<_> = commands().filter(|c| c.does.is_some()).map(|c| ([true, false].map(|notes| shown_name(c, notes, false)), c.key)).collect();
        assert_eq!(unkeyed, [([Some("exclude notes from a copy"), Some("include notes in a copy")], "")]);
        assert!(commands().filter_map(|c| c.name).all(|name| !name.contains("without sound")), "save without sound is still a row");
    }

    /// the design's table (fig. 21, set as help's keys page in fig. 39 with control + , new), its words put right
    /// where the build differs, and other keys for the same commands beside theirs.
    #[test]
    fn the_table_of_keys_is_the_designs_as_built() {
        let keys: Vec<String> = sections().into_iter().flat_map(|(_, lines)| lines.into_iter().map(|(keys, _)| keys)).collect();
        let wanted = [
            "space", "F G left right", "shift F G home end", "J K L", "wheel", "shift wheel", "0 1 2", "- =", "double-click", "alt arrows", "O ctrl L", "N", "[ ]", "ctrl left right", "R", "A", "shift - =", "shift [ ]", "shift backspace", "T", "I", "D C", "H V Q", "S shift S", "E ctrl C V", "M ↑ ↓", "P shift P", "right-click", "?", "ctrl , E", "esc",
        ];
        assert_eq!(keys, wanted);
        assert_eq!(named(Key::Comma, CTRL), Some(("settings".to_string(), "ctrl ,".to_string())));
        assert_eq!(line(Key::E, CTRL), Some(("settings · export".to_string(), "ctrl , E".to_string())));
        assert_eq!(line(Key::Equals, SHIFT), Some(("slower / faster".to_string(), "shift - =".to_string())));
        assert_eq!(line(Key::L, CTRL), Some(("open · type or paste a path".to_string(), "O ctrl L".to_string())));
        assert_eq!(line(Key::M, NONE), Some(("mute · volume".to_string(), "M ↑ ↓".to_string())));
        // the trim's section stands after loop and speed, the other commands about time
        let names: Vec<&str> = sections().into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["play", "zoom", "tabs", "loop and speed", "trim", "view", "screenshot", "sound", "window"]);
    }

    /// the fonts carry every letter the table, the menu and the tooltips use, and every row fits the menu.
    #[test]
    fn every_name_and_key_can_be_drawn_and_every_row_fits_the_menu() {
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for c in commands() {
                for (text, font_id) in [(c.key, font(MONO_MEDIUM, 10.0)), (c.key, font(MONO_MEDIUM, 11.0)), (c.name.unwrap_or(""), font(SANS, 12.0)), (c.name.unwrap_or(""), font(MONO_MEDIUM, 11.0)), (c.line.unwrap_or(""), font(SANS, 12.0))] {
                    assert!(ui.ctx().fonts_mut(|f| f.has_glyphs(&font_id, text)), "{font_id:?} cannot draw {text}");
                }
                for name in [(false, false), (true, true)].map(|(notes, marks)| shown_name(c, notes, marks)).into_iter().flatten() {
                    let name_wide = ui.painter().layout_no_wrap(name.to_string(), font(SANS, 12.0), FG).size().x;
                    let cap_wide = ui.painter().layout_no_wrap(c.key.to_string(), font(MONO_MEDIUM, 10.0), DIM).size().x + 10.0;
                    // a row is one of the menu's two columns: the menu's border and padding are 26 and the columns are
                    // MENU_GAP apart; the row's insets are 6 each side, and 12 at least between the name and its key
                    let column = (MENU_WIDTH - 26.0 - MENU_GAP) / 2.0;
                    assert!(6.0 + name_wide + 12.0 + cap_wide + 6.0 <= column, "{name} with {} does not fit: {}", c.key, 6.0 + name_wide + 12.0 + cap_wide + 6.0);
                }
            }
        });
        out.textures_delta.clear();
    }
}
