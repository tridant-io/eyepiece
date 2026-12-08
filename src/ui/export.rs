//! the export panel (the owner's design, 2026-11-27): a third panel, built as settings and help are and as big. its
//! sidebar lists the presets in three groups, the copies, the re-encodes for work and the platforms, with the exports
//! at its foot; its page is a preset's rows, simple or advanced, with how it will run and the export button at its
//! foot, or the list of exports. what it asks for goes out as actions (`Action::Export` and the list's own): making the
//! files is the engine's (`crate::export`). the strip's quiet button for the exports and the prompt at a close with
//! exports running are here too.

use super::browser::Kinds;
use super::panel::{self, spaced, wrapped, Got, Note, Panel, Part, Rows, FOOT, FOOT_INK, GROUP, HEAD, OFF, PAGE_ON, SIDE, SIDE_FILL};
use super::widgets::{self, CHOSEN, ON_CHOSEN};
use super::{font, icons, text_top, Action, Screen, Ui, AMBER, DIM, FG, FILL, HOVER, LINE, MONO, MONO_MEDIUM, PRESSED, SANS, SOLID, STRIP, TRACK};
use crate::export::{self, Advanced, Codec, Container, Engine, Frame, Group, Plan, Preset, Row, Source, Spec, State, Stop};
use crate::media::clip;
use crate::settings::Settings;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Pos2, Rect, Sense, Vec2};
use std::path::{Path, PathBuf};

/// the quality slider's stops, in order
const STOPS: [Stop; 5] = [Stop::Smallest, Stop::Small, Stop::Balanced, Stop::High, Stop::Highest];
/// the sidebar's rows: 12.5 type in 26, 1 apart (sheet 10 sets them 2 tighter than settings', for its fourteen)
const ITEM: f32 = 26.0;
/// the prompt at a close: 400 across, as high as its padding, its title (15 type) and its buttons 18 under it; and the
/// picture behind it darkened as behind a panel
const PROMPT: f32 = 400.0;
const PROMPT_HIGH: f32 = 20.0 + 19.0 + 6.0 + 12.0 + 30.0 + 20.0;
const SHADE: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 153);

/// what the panel is on and what its rows ask for, while it is up
pub struct Form {
    /// the videos picked in the browser it is on, or none for the clip up. the first pass takes what is on screen
    /// where it was not told (control + E over the browser is on what is picked there)
    files: Option<Vec<PathBuf>>,
    ready: bool,
    pub(super) page: Page,
    pub(super) advanced: bool,
    /// as it goes out: its trim is the tab's while only the trim is on
    pub(super) spec: Spec,
    /// the tab's trim, both frames kept, and what its row says of it
    trim: Option<((usize, usize), String)>,
    /// advanced's keep the shape: a width typed moves the height
    keep_shape: bool,
    /// control + E was pressed with the panel up: it exports in the next pass, as the button does
    pub(super) go: bool,
}

/// the page up: a preset's, or the list of exports
#[derive(Clone, Copy, Debug, PartialEq, Hash)]
pub enum Page {
    Preset(Preset),
    Exports,
}

impl Form {
    pub(super) fn new(page: Page, files: Option<Vec<PathBuf>>) -> Form {
        let preset = match page {
            Page::Preset(preset) => preset,
            Page::Exports => Preset::Review,
        };
        Form { files, ready: false, page, advanced: false, spec: fresh(preset, None, &Settings::default()), trim: None, keep_shape: true, go: false }
    }

    /// the preset before or after in the list, as far as the first and the last
    pub(super) fn turn(&mut self, by: isize) {
        let Page::Preset(now) = self.page else { return };
        let at = Preset::ALL.iter().position(|p| *p == now).unwrap_or(0) as isize;
        self.pick(Preset::ALL[(at + by).clamp(0, Preset::ALL.len() as isize - 1) as usize]);
    }

    /// a preset comes up as it comes, keeping whether only the trim is on
    fn pick(&mut self, preset: Preset) {
        if self.page != Page::Preset(preset) {
            self.spec = Spec { trim: self.spec.trim, notes: self.spec.notes, folder: self.spec.folder.clone(), ..fresh(preset, None, &Settings::default()) };
        }
        self.page = Page::Preset(preset);
    }
}

/// a preset as it comes: balanced, with its sound but where it takes it away, only the trim on where there is one, the
/// middle of a wide picture kept for 9:16, nothing changed in advanced, and notes and the folder as the settings say
pub(super) fn fresh(preset: Preset, trim: Option<(usize, usize)>, s: &Settings) -> Spec {
    Spec { preset, trim, quality: Stop::Balanced, sound: preset != Preset::RemoveAudio, notes: s.copy_notes, folder: s.export_folder.clone(), frame: Frame::Crop { at: 0.5 }, loudness: false, fit_under: preset.fit_under(), advanced: Advanced::default() }
}

/// an item of the sidebar's list
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Item {
    Preset(Preset),
    /// the rule between the copies and the re-encodes
    Rule,
    /// a small name over the group after it
    Label(&'static str),
}

/// the sidebar's list: the copies, a rule, the re-encodes for work, and under their small name the platforms
pub(super) fn sidebar() -> Vec<Item> {
    let mut items = Vec::new();
    let mut last = None;
    for preset in Preset::ALL {
        match (last, preset.group()) {
            (Some(Group::Copy), Group::Work) => items.push(Item::Rule),
            (Some(was), Group::Platform) if was != Group::Platform => items.push(Item::Label("for a platform")),
            _ => {}
        }
        last = Some(preset.group());
        items.push(Item::Preset(preset));
    }
    items
}

/// a row of a preset's page
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Line {
    Trim,
    Frame,
    Where,
    Quality,
    Sound,
    Notes,
    SaveTo,
    Container,
    Codec,
    BitRate,
    KeyFrames,
    Size,
    KeepShape,
    Rate,
    Loudness,
    FitUnder,
}

/// it makes every frame again
fn encodes(preset: Preset) -> bool {
    preset.group() != Group::Copy
}

/// it makes h.264 or hevc, to be watched: the one for review and the platforms'
fn streams(preset: Preset) -> bool {
    matches!(preset.group(), Group::Platform) || preset == Preset::Review
}

/// what it does with the sound is the clip's to choose: not where the preset is about the sound, nor for stills, nor
/// for a clip with none (`sound`: None while that is not known)
fn sound_row(preset: Preset, sound: Option<bool>) -> bool {
    !matches!(preset, Preset::RemoveAudio | Preset::SoundAlone | Preset::ImageSequence) && sound != Some(false)
}

/// the simple page's rows, top to bottom, for `spec` on a clip with a trim or none, and with sound or not
pub(super) fn simple_lines(spec: &Spec, trim: bool, sound: Option<bool>) -> Vec<Line> {
    let preset = spec.preset;
    let mut lines = Vec::new();
    lines.extend(trim.then_some(Line::Trim));
    if preset == Preset::Vertical {
        lines.push(Line::Frame);
        lines.extend(matches!(spec.frame, Frame::Crop { .. }).then_some(Line::Where));
    }
    lines.extend(encodes(preset).then_some(Line::Quality));
    lines.extend(sound_row(preset, sound).then_some(Line::Sound));
    lines.extend((preset != Preset::SoundAlone).then_some(Line::Notes));
    lines.push(Line::SaveTo);
    lines
}

/// advanced's groups and their rows (sheet 04): every row of the preset that applies, as far as a spec carries it. a
/// row that does not apply is left out, not grayed, and so is a group left with none. `sized`: the picture's size is
/// known, which half and quarter are of
pub(super) fn advanced_lines(spec: &Spec, trim: bool, sound: Option<bool>, sized: bool) -> Vec<(&'static str, Vec<Line>)> {
    let preset = spec.preset;
    let (encodes, streams) = (encodes(preset), streams(preset));
    let mut format = Vec::new();
    if streams {
        format.extend([Line::Container, Line::Codec]);
    }
    format.extend((encodes && spec.advanced.bit_rate.is_none()).then_some(Line::Quality));
    if streams {
        format.extend([Line::BitRate, Line::KeyFrames]);
    }
    let mut size = Vec::new();
    if preset == Preset::Vertical {
        size.push(Line::Frame);
        size.extend(matches!(spec.frame, Frame::Crop { .. }).then_some(Line::Where));
    }
    if encodes && sized {
        size.extend([Line::Size, Line::KeepShape]);
    }
    let mut time = Vec::new();
    time.extend(trim.then_some(Line::Trim));
    time.extend((encodes && preset != Preset::ImageSequence).then_some(Line::Rate));
    let mut sounds = Vec::new();
    sounds.extend(sound_row(preset, sound).then_some(Line::Sound));
    sounds.extend((preset.group() == Group::Platform && sound != Some(false)).then_some(Line::Loudness));
    let mut file = Vec::new();
    file.extend(streams.then_some(Line::FitUnder));
    file.extend((preset != Preset::SoundAlone).then_some(Line::Notes));
    file.push(Line::SaveTo);
    [("format", format), ("size", size), ("time", time), ("sound", sounds), ("file", file)].into_iter().filter(|(_, lines)| !lines.is_empty()).collect()
}

/// advanced has changed what the preset makes: "changed" in the head, and back to the preset. x's fit under 512 MB is
/// the preset's own
pub(super) fn changed(spec: &Spec) -> bool {
    spec.advanced != Advanced::default() || spec.loudness || spec.fit_under != spec.preset.fit_under()
}

/// what the quality's words say for this plan: the stop, or for prores the profile the plan names, then the bits a
/// second and the file's size, each where the plan works it out
pub(super) fn quality_words(spec: &Spec, plan: Option<&Plan>) -> String {
    let stop = match spec.quality {
        Stop::Smallest => "smallest",
        Stop::Small => "small",
        Stop::Balanced => "balanced",
        Stop::High => "high",
        Stop::Highest => "highest",
    };
    let mut words = match plan {
        Some(plan) if spec.preset == Preset::ProRes => plan.codec.clone(),
        _ => stop.to_string(),
    };
    if let Some(bits) = plan.and_then(|plan| plan.bit_rate) {
        words += &format!(" · about {} Mb/s", figure(bits as f64 / 1e6));
    }
    if let Some(bytes) = plan.and_then(|plan| plan.bytes) {
        words += &format!(" · about {}", if bytes >= 1_000_000_000 { format!("{} GB", figure(bytes as f64 / 1e9)) } else { format!("{} MB", figure(bytes as f64 / 1e6)) });
    }
    words
}

/// a figure as it is said: whole from 10 up, else to a tenth, with no ".0"
fn figure(v: f64) -> String {
    if v >= 10.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}").trim_end_matches(".0").to_string()
    }
}

/// how it will run, in plain words: the answer, bright, and what makes it after a dot; or why it cannot run here
pub(super) fn foot_words(plan: &Plan) -> (String, String) {
    if let Some(why) = &plan.refused {
        return (why.clone(), String::new());
    }
    let how = match plan.engine {
        Engine::Copy => "a copy",
        Engine::Gpu => "a re-encode, on the gpu",
        Engine::Cpu => "a re-encode, on the cpu",
    };
    (how.to_string(), if plan.encoder.is_empty() { String::new() } else { format!(" · {}", plan.encoder) })
}

/// the facts the "from" and "to" lines name, in the same order: the codec, the size, the rate, the sound, the frames
fn facts(codec: &str, (width, height): (u32, u32), rate: Option<(i64, i64)>, sound: &str, frames: u64) -> Vec<String> {
    let mut facts = vec![codec.to_string(), format!("{width} × {height}")];
    facts.extend(rate.map(|rate| format!("{} fps", clip::rate_name(rate))));
    facts.extend([sound.to_string(), format!("{frames} frames")]);
    facts
}

/// the "to" line's facts, each bright where it is not the clip's own: a copy's sound, "as the source", is
pub(super) fn to_facts(source: &Source, plan: &Plan) -> Vec<(String, bool)> {
    let from = facts(&source.codec, (source.width, source.height), source.rate, if source.sound { "sound" } else { "no audio" }, source.frames);
    let to = facts(&plan.codec, (plan.width, plan.height), plan.rate, &plan.sound, plan.frames);
    let same_rate = source.rate.is_some() == plan.rate.is_some();
    to.into_iter().enumerate().map(|(i, fact)| (fact.clone(), (!same_rate || from.get(i) != Some(&fact)) && fact != "as the source")).collect()
}

/// a clip picked in the browser, as its listing has it: where its facts are not read until it is exported (a network
/// folder is look-only, and opening the panel is not asking), or could not be read
fn listed(file: &Path) -> Source {
    Source { path: file.to_path_buf(), width: 0, height: 0, rate: None, frames: 0, codec: String::new(), bit_depth: 0, sound: true, sequence: false, hdr: false }
}

/// what several exports asked at once will make, as the words that sum them say it: the first's plan, with the bytes
/// of them all where each is worked out and the bit rate where they share one, refused as the first of them that
/// cannot be made, by its name. one is its own plan
fn together(on: &[PathBuf], plans: &[Plan]) -> Option<Plan> {
    let first = plans.first()?;
    if plans.len() == 1 {
        return Some(first.clone());
    }
    let named = |path: &PathBuf| path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let refused = plans.iter().zip(on).find_map(|(plan, path)| plan.refused.as_ref().map(|why| format!("{}: {why}", named(path))));
    let bit_rate = first.bit_rate.filter(|bits| plans.iter().all(|plan| plan.bit_rate == Some(*bits)));
    Some(Plan { refused, bit_rate, bytes: plans.iter().map(|plan| plan.bytes).sum(), ..first.clone() })
}

/// whether the clips it is on have sound to keep or remove: one of them has, once every one is read; None until then
fn sound_of(read: &[&Result<Source, String>]) -> Option<bool> {
    (!read.is_empty() && read.iter().all(|read| read.is_ok())).then(|| read.iter().any(|read| matches!(read, Ok(source) if source.sound)))
}

/// how many exports wait or run: what holds a close
pub(super) fn live(rows: &[Row]) -> usize {
    rows.iter().filter(|row| matches!(row.state, State::Waiting | State::Running { .. })).count()
}

/// what the strip's button says of the exports, and how far they have come while some wait or run (0 to 1). None
/// when it has nothing to say: none waits or runs and every one that finished has been seen
pub(super) fn strip_words(rows: &[Row], seen: &[u64]) -> Option<(String, Option<f32>)> {
    let finished = |row: &&Row| !matches!(row.state, State::Waiting | State::Running { .. });
    let ended = rows.iter().filter(finished).count();
    if ended < rows.len() {
        let running: f32 = rows.iter().map(|row| if let State::Running { frame, of, .. } = row.state { frame as f32 / of.max(1) as f32 } else { 0.0 }).sum();
        let far = ((ended as f32 + running) / rows.len() as f32).clamp(0.0, 1.0);
        return Some((format!("exporting {} of {}", ended + 1, rows.len()), Some(far)));
    }
    if rows.iter().all(|row| seen.contains(&row.id)) {
        return None;
    }
    let done = rows.iter().filter(|row| matches!(row.state, State::Done { .. })).count();
    Some((
        match (done, rows.len() - done) {
            (done, 0) => format!("{done} exported"),
            (0, not) => format!("{not} did not finish"),
            (done, not) => format!("{done} exported · {not} did not finish"),
        },
        None,
    ))
}

/// a span of time as the list says it: minutes and seconds, "0:04"
fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// a row of the list: its state, said at its right, bright where it is the answer; the line under its name; and what
/// its button does
pub(super) fn list_row(row: &Row) -> ((String, bool), (String, Color32), (&'static str, Action)) {
    let preset = row.preset.name();
    let remove = ("remove", Action::RemoveExport(row.id));
    match &row.state {
        State::Waiting => (("waiting".into(), false), (preset.into(), DIM), remove),
        State::Running { frame, of, per_second } => {
            let left = if *per_second > 0.0 { format!(" · about {} left", clock(of.saturating_sub(*frame) as f64 / per_second)) } else { String::new() };
            ((format!("frame {frame} of {of}"), true), (format!("{preset} · {} frames a second{left}", figure(*per_second)), DIM), ("cancel", Action::CancelExport(row.id)))
        }
        State::Done { bytes, took } => (("done".into(), true), (format!("{preset} · {} · took {}", super::browser::short_size(*bytes), clock(took.as_secs_f64())), DIM), ("reveal", Action::Reveal(row.to.clone()))),
        State::Canceled { at, of } => (("canceled".into(), false), (format!("you stopped it at frame {at} of {of}"), DIM), remove),
        State::Failed { why } => (("did not finish".into(), true), (why.clone(), DIM), remove),
        // a fault in the file: the one amber on the page
        State::Damaged { why } => (("did not finish".into(), true), (format!("! {why}"), AMBER), remove),
    }
}

/// the words of the panel's button: "export", or with several files what they are and how many, `kinds` as the
/// browser names them: "export 4 videos", "export 1 video and 2 images"
pub(super) fn button_words(files: &[PathBuf], kinds: Kinds) -> String {
    match files.len() {
        0 | 1 => "export".to_string(),
        _ => format!("export {}", kinds.counted()),
    }
}

/// what the foot says while the files are read: the clip, or what the files are
fn reading_words(files: &[PathBuf], kinds: Kinds) -> String {
    if files.len() == 1 { "reading the clip…".to_string() } else { format!("reading the {}…", kinds.named()) }
}

/// control + E, or command + E on a mac, where command does what control does
fn export_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd E"
    } else {
        "ctrl E"
    }
}

/// a line of facts set as the metadata panel sets them: mono, bright where asked, with words in archivo among them
fn facts_job(parts: &[(String, Ink)], width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    for (text, ink) in parts {
        let (font_id, color) = match ink {
            Ink::Name => (font(MONO_MEDIUM, 11.5), FG),
            Ink::Dim => (font(MONO, 11.5), DIM),
            Ink::Bright => (font(MONO_MEDIUM, 11.5), FG),
            Ink::Words => (font(SANS, 12.0), DIM),
        };
        job.append(text, 0.0, TextFormat { font_id, color, line_height: Some(11.5 * 1.35), ..Default::default() });
    }
    job
}

/// how a piece of the "from" and "to" lines is set
#[derive(Clone, Copy)]
enum Ink {
    Name,
    Dim,
    Bright,
    Words,
}

/// a fact, then the next after a dim dot
fn dotted(facts: impl IntoIterator<Item = (String, Ink)>) -> Vec<(String, Ink)> {
    let mut parts = Vec::new();
    for (i, fact) in facts.into_iter().enumerate() {
        if i > 0 {
            parts.push((" · ".to_string(), Ink::Dim));
        }
        parts.push(fact);
    }
    parts
}

/// the close prompt's action, as many as it stops
fn stop_words(running: usize) -> &'static str {
    if running == 1 { "stop it and close" } else { "stop them and close" }
}

impl Ui {
    /// the export panel comes up (control + E, the right-click menu's export, the trim menu's export…): on the videos
    /// picked in the browser while it is up, else on the clip up, with only the trim on where it has one; on the preset
    /// last shown. control + E with it up exports (`panel_key`).
    pub fn open_export(&mut self) {
        self.export_on(Page::Preset(self.export_preset), None);
    }

    /// the files the panel is on (`Output::export_reads`) as the player has read them so far, each as an export reads
    /// it or why it could not be: the panel's "from" and "to" lines, its quality words and its foot are planned on them
    pub fn set_export_read(&mut self, read: Vec<(PathBuf, Result<Source, String>)>) {
        self.export_read = read;
    }

    /// what this machine encodes with, as the last export found it (`export::encoders`): what the foot names
    pub fn set_encoders(&mut self, encoders: export::Encoders) {
        self.encoders = encoders;
    }

    /// the export panel on `page`, on these videos picked in the browser, or with None on what is on screen
    pub(super) fn export_on(&mut self, page: Page, files: Option<Vec<PathBuf>>) {
        self.open_panel(panel::Which::Export, 0);
        if let Some(panel) = &mut self.panel {
            panel.export = Some(Form::new(page, files));
        }
    }

    /// a close with exports running asks first (the owner, 2026-11-27): true when the window may close now, as none
    /// waits or runs; else the prompt comes up, saying how many. the window held the close (`Screen::close_asked`).
    /// "stop them and close" cancels them before it closes, so its close is not held again
    pub(super) fn may_close(&mut self, running: usize) -> bool {
        self.closing = (running > 0).then_some(running);
        running == 0
    }

    /// the export panel at `panel.rect`: its sidebar, its page's head, body and foot. true when it is to close: its
    /// close mark was pressed, or export was.
    pub(super) fn export_drawn(&mut self, ui: &mut egui::Ui, panel: &mut Panel, s: &mut Settings, screen: &Screen, actions: &mut Vec<Action>) -> bool {
        let rect = panel.rect;
        let Some(form) = panel.export.as_mut() else { return true };
        // the first pass takes what is on screen: the videos picked in the browser over it, or the clip's trim
        if !form.ready {
            let files = form.files.take().unwrap_or_else(|| if screen.browsing { self.browser.export_files() } else { Vec::new() });
            let model = screen.clip.as_ref().filter(|_| files.is_empty() && !screen.browsing);
            form.trim = model.and_then(|model| super::trimmed(model).map(|(first, kept)| ((first, first + kept - 1), trim_said(model, first, kept, self.timecode))));
            let preset = match form.page {
                Page::Preset(preset) => preset,
                Page::Exports => self.export_preset,
            };
            form.spec = fresh(preset, form.trim.as_ref().map(|(frames, _)| *frames), s);
            (form.files, form.ready) = (Some(files), true);
        }
        (form.spec.notes, form.spec.folder) = (s.copy_notes, s.export_folder.clone());
        let files = form.files.clone().unwrap_or_default();
        // what it is on, the videos picked or the clip up, each read as its export will read it, off this thread: but a
        // video picked on a network volume or not on the disk, which is read only as it is exported (adr 0004)
        let on: Vec<PathBuf> = if files.is_empty() { screen.clip.as_ref().and(screen.files.get(screen.current).copied().flatten()).map(Path::to_path_buf).into_iter().collect() } else { files.clone() };
        let readable = files.is_empty() || self.browser.may_read(&files);
        if readable {
            self.export_wants = on.clone();
        }
        let read: Vec<&Result<Source, String>> = on.iter().filter_map(|path| self.export_read.iter().find(|(of, _)| of == path).map(|(_, read)| read)).collect();
        let reading = readable && read.len() < on.len();
        let plan = match (on.first(), readable) {
            (None, _) => None,
            (Some(first), false) => Some(export::plan(&form.spec, &listed(first), &self.encoders)),
            (Some(_), true) if reading => None,
            (Some(_), true) => {
                let plans: Vec<Plan> = on.iter().zip(&read).map(|(path, read)| match read {
                    Ok(source) => export::plan(&form.spec, source, &self.encoders),
                    Err(why) => Plan { refused: Some(why.clone()), ..export::plan(&form.spec, &listed(path), &self.encoders) },
                }).collect();
                together(&on, &plans)
            }
        };
        // one clip read: its facts are known, and the rows that follow them show
        let source = match read[..] {
            [Ok(source)] if on.len() == 1 => Some(source.clone()),
            _ => None,
        };
        let known = source.is_some();
        let sound = if reading || !readable { None } else { sound_of(&read) };

        let painter = ui.painter().clone();
        painter.add(egui::Shadow { offset: [0, 10], blur: 28, spread: 0, color: Color32::from_black_alpha(128) }.as_shape(rect, 0.0));
        painter.rect_filled(rect, 0.0, SOLID);
        let side = Rect::from_min_max(rect.min, Pos2::new(rect.left() + SIDE, rect.bottom()));
        self.export_sidebar(ui, side, form, screen.exports);
        if let Page::Preset(preset) = form.page {
            self.export_preset = preset;
        }

        // the head: the preset's name, "changed" after it, simple or advanced, esc and the close mark
        let page = Rect::from_min_max(Pos2::new(side.right(), rect.top()), rect.max);
        let head = Rect::from_min_size(page.min, Vec2::new(page.width(), HEAD));
        let mark = Rect::from_center_size(Pos2::new(head.right() - 8.0 - 14.0, head.center().y), Vec2::splat(28.0));
        let close = ui.interact(mark, ui.scope_id().with("export-close"), Sense::click());
        let lit = if close.is_pointer_button_down_on() { Some(PRESSED) } else { close.hovered().then_some(HOVER) };
        if let Some(fill) = lit {
            painter.rect_filled(mark, 3.0, fill);
        }
        icons::draw(&painter, mark, icons::Icon::Close, if lit.is_some() { Color32::WHITE } else { DIM });
        let mut right = widgets::key_cap(ui, Pos2::new(mark.left() - 8.0, head.center().y), "esc", false, DIM).left() - 14.0;
        if let Page::Preset(_) = form.page {
            let modes = Part::Choices(&["simple", "advanced"], Some(form.advanced as usize));
            let wide = modes.width(&painter);
            if let Some(Got::Chose(i)) = modes.draw(ui, "export-mode", Rect::from_min_size(Pos2::new(right - wide, head.center().y - 13.0), Vec2::new(wide, 26.0))) {
                form.advanced = i == 1;
            }
            right -= wide;
        }
        let title = match form.page {
            Page::Preset(preset) => preset.name(),
            Page::Exports => "exports",
        };
        let mut job = LayoutJob::default();
        job.append(title, 0.0, TextFormat { font_id: font("sans-semibold", 14.0), color: FG, ..Default::default() });
        if matches!(form.page, Page::Preset(_)) && changed(&form.spec) {
            job.append(" · changed", 0.0, TextFormat { font_id: font(SANS, 14.0), color: DIM, ..Default::default() });
        }
        let at = Pos2::new(head.left() + 20.0, text_top(&painter, font("sans-semibold", 14.0), head.center().y));
        painter.with_clip_rect(Rect::from_min_max(head.min, Pos2::new(right - 8.0, head.bottom()))).galley(at, painter.layout_job(job), FG);
        painter.rect_filled(Rect::from_min_size(Pos2::new(head.left(), head.bottom() - 1.0), Vec2::new(head.width(), 1.0)), 0.0, LINE);

        let foot = Rect::from_min_max(Pos2::new(page.left(), page.bottom() - FOOT), page.max);
        let body = Rect::from_min_max(Pos2::new(page.left() + 20.0, head.bottom() + 2.0), Pos2::new(page.right() - 20.0, foot.top() - 8.0));
        painter.rect_filled(Rect::from_min_size(foot.min, Vec2::new(foot.width(), 1.0)), 0.0, LINE);
        if form.page == Page::Exports {
            let rows = screen.exports;
            for row in rows.iter().filter(|row| !matches!(row.state, State::Waiting | State::Running { .. })) {
                if !self.exports_seen.contains(&row.id) {
                    self.exports_seen.push(row.id);
                }
            }
            panel::scrolled(ui, body, "export-list", |ui| exports_page(ui, rows, actions));
            exports_foot(ui, foot, rows, actions);
            return close.clicked();
        }

        let sized = known && plan.as_ref().is_some_and(|plan| plan.width > 0);
        let id = ("export-page", form.page, form.advanced);
        let mut chose_folder = false;
        panel::scrolled(ui, body, id, |ui| {
            // advanced is its groups of rows alone (sheet 04)
            let (lines, mut rows) = if form.advanced {
                (advanced_lines(&form.spec, form.trim.is_some(), sound, sized), Rows::default())
            } else {
                from_and_to(ui, &on, self.browser.kinds_of(&on), source.as_ref(), plan.as_ref(), self.browser.listed_sizes(&files), readable);
                (vec![("", simple_lines(&form.spec, form.trim.is_some(), sound))], Rows::ruled())
            };
            for (group, lines) in lines {
                if !group.is_empty() {
                    rows.group(ui, group);
                }
                for line in lines {
                    chose_folder |= draw_line(ui, &mut rows, line, form, s, (source.as_ref(), plan.as_ref()), &self.encoders);
                }
            }
            ui.add_space(8.0);
        });
        if chose_folder {
            actions.push(Action::ChooseExportFolder);
        }

        // the foot: how it will run, back to the preset where advanced changed it, and the button
        let words = button_words(&files, self.browser.kinds_of(&files));
        let ready = plan.as_ref().is_some_and(|plan| plan.refused.is_none());
        let button = export_button(ui, foot, &words, ready);
        let mut left_of = button.0.left() - 14.0;
        if changed(&form.spec) {
            let link = painter.layout_no_wrap("back to the preset".to_string(), font(SANS, 12.0), DIM);
            let at = Pos2::new(left_of - link.size().x, text_top(&painter, font(SANS, 12.0), foot.center().y));
            let hit = Rect::from_min_size(Pos2::new(at.x, foot.center().y - 9.0), Vec2::new(link.size().x, 18.0));
            painter.rect_filled(Rect::from_min_size(Pos2::new(at.x, (foot.center().y + 6.0).round()), Vec2::new(link.size().x, 1.0)), 0.0, Color32::from_white_alpha(71));
            left_of = at.x - 14.0;
            painter.galley(at, link, DIM);
            if ui.interact(hit, ui.scope_id().with("export-back"), Sense::click()).clicked() {
                (form.spec.advanced, form.spec.loudness, form.spec.fit_under) = (Advanced::default(), false, form.spec.preset.fit_under());
            }
        }
        let (bright, rest) = match &plan {
            Some(plan) => foot_words(plan),
            None if reading => (reading_words(&on, self.browser.kinds_of(&on)), String::new()),
            None => ("nothing to export: open a clip, or pick videos, sequences or images in the browser".to_string(), String::new()),
        };
        let mut job = LayoutJob::default();
        job.append(&bright, 0.0, TextFormat { font_id: font(if plan.as_ref().is_some_and(|p| p.refused.is_none()) { "sans-semibold" } else { SANS }, 11.5), color: FG, ..Default::default() });
        job.append(&rest, 0.0, TextFormat { font_id: font(SANS, 11.5), color: FOOT_INK, ..Default::default() });
        let at = Pos2::new(foot.left() + 20.0, text_top(&painter, font(SANS, 11.5), foot.center().y));
        painter.with_clip_rect(Rect::from_min_max(foot.min, Pos2::new(left_of, foot.bottom()))).galley(at, painter.layout_job(job), FG);
        let go = button.1 || std::mem::take(&mut form.go);
        if go && ready {
            actions.push(Action::Export(form.spec.clone(), files));
            return true;
        }
        close.clicked()
    }

    /// the sidebar: the presets in their groups, the one up lit, and at its foot the exports with how many there are
    fn export_sidebar(&mut self, ui: &egui::Ui, side: Rect, form: &mut Form, rows: &[Row]) {
        let painter = ui.painter().clone();
        painter.rect_filled(side, 0.0, SIDE_FILL);
        painter.rect_filled(Rect::from_min_max(Pos2::new(side.right() - 1.0, side.top()), side.max), 0.0, LINE);
        spaced(&painter, Pos2::new(side.left() + 14.0, side.top() + 14.0), "export", GROUP);
        let mut y = side.top() + 31.0;
        let item = |ui: &egui::Ui, top: f32, name: &str, on: bool, count: Option<&str>| {
            let rect = Rect::from_min_size(Pos2::new(side.left(), top), Vec2::new(SIDE - 1.0, ITEM));
            let response = ui.interact(rect, ui.scope_id().with(("export-item", name)), Sense::click());
            let fill = if response.is_pointer_button_down_on() { Some(PRESSED) } else if response.hovered() { Some(HOVER) } else { on.then_some(PAGE_ON) };
            if let Some(fill) = fill {
                painter.rect_filled(rect, 0.0, fill);
            }
            let color = if on || response.hovered() { FG } else { DIM };
            painter.galley(Pos2::new(rect.left() + 14.0, text_top(&painter, font(SANS, 12.5), rect.center().y)), painter.layout_no_wrap(name.to_string(), font(SANS, 12.5), color), color);
            if let Some(count) = count {
                let count = painter.layout_no_wrap(count.to_string(), font(SANS, 11.0), DIM);
                painter.galley(Pos2::new(rect.right() - 12.0 - count.size().x, text_top(&painter, font(SANS, 11.0), rect.center().y)), count, DIM);
            }
            response.clicked()
        };
        for entry in sidebar() {
            match entry {
                Item::Preset(preset) => {
                    if item(ui, y, preset.name(), form.page == Page::Preset(preset), None) {
                        form.pick(preset);
                    }
                    y += ITEM + 1.0;
                }
                Item::Rule => {
                    painter.rect_filled(Rect::from_min_size(Pos2::new(side.left() + 14.0, y + 8.0), Vec2::new(SIDE - 1.0 - 28.0, 1.0)), 0.0, panel::RULE);
                    y += 16.0 + 1.0;
                }
                // set on its foot, 3 above the row after it
                Item::Label(name) => {
                    spaced(&painter, Pos2::new(side.left() + 14.0, y + 20.0 - 3.0 - 9.5), name, GROUP);
                    y += 20.0 + 1.0;
                }
            }
        }
        let ended = rows.iter().filter(|row| !matches!(row.state, State::Waiting | State::Running { .. })).count();
        let count = match rows.len() {
            0 => "none yet".to_string(),
            n if ended < n => format!("{} of {n}", ended + 1),
            n => n.to_string(),
        };
        if item(ui, side.bottom() - 8.0 - ITEM, "exports", form.page == Page::Exports, Some(&count)) {
            form.page = Page::Exports;
        }
    }

    /// the strip's quiet button while exports wait or run, and until those finished are seen (sheet 08): where the
    /// update button stands and drawn as it is, its right edge at `right`, a gray meter in it while they run. a press
    /// opens the list. no accent. returns its width, which the tabs give up.
    pub(super) fn exports_button(&mut self, ui: &egui::Ui, strip: Rect, right: f32, rows: &[Row]) -> f32 {
        let Some((words, far)) = strip_words(rows, &self.exports_seen) else { return 0.0 };
        let painter = ui.painter();
        let galley = painter.layout_no_wrap(words, font(SANS, 12.0), FG);
        let wide = 9.0 + galley.size().x + far.map_or(0.0, |_| 8.0 + 44.0) + 9.0;
        let rect = Rect::from_min_size(Pos2::new(right - 4.0 - wide, strip.top() + (STRIP - 1.0 - 22.0) / 2.0), Vec2::new(wide, 22.0));
        let response = ui.interact(rect, ui.scope_id().with("exports"), Sense::click());
        if response.hovered() || self.panel.as_ref().and_then(|panel| panel.export.as_ref()).is_some_and(|form| form.page == Page::Exports) {
            painter.rect_filled(rect, 0.0, HOVER);
        }
        painter.rect_stroke(rect, 0.0, (1.0, LINE), egui::StrokeKind::Inside);
        let text_right = rect.left() + 9.0 + galley.size().x;
        painter.galley(Pos2::new(rect.left() + 9.0, text_top(painter, font(SANS, 12.0), rect.center().y)), galley, FG);
        if let Some(far) = far {
            let meter = Rect::from_min_size(Pos2::new(text_right + 8.0, rect.center().y - 1.5), Vec2::new(44.0, 3.0));
            painter.rect_filled(meter, 0.0, TRACK);
            painter.rect_filled(Rect::from_min_size(meter.min, Vec2::new(meter.width() * far, 3.0)), 0.0, FILL);
        }
        if response.clicked() {
            self.export_on(Page::Exports, None);
        }
        4.0 + wide + 4.0
    }

    /// the prompt at a close with exports running (`may_close`), over everything in the window's middle: how many
    /// wait or run, keep exporting, and stop them and close, the action it asks you to confirm, in the accent. esc
    /// keeps them. the count follows the list, and once none is left the close that was asked goes on
    pub(super) fn close_prompt(&mut self, ui: &egui::Ui, full: Rect, rows: &[Row], actions: &mut Vec<Action>) {
        if self.closing.is_none() {
            return;
        }
        let running = live(rows);
        if self.may_close(running) {
            return actions.push(Action::Close);
        }
        let mut answer = None;
        let shown = egui::Area::new(egui::Id::unique("close-prompt")).order(egui::Order::Foreground).fixed_pos(full.min).show(ui.ctx(), |ui| {
            ui.allocate_exact_size(full.size(), Sense::click());
            ui.painter().rect_filled(Rect::from_min_max(Pos2::new(full.left(), full.top() + STRIP), full.max), 0.0, SHADE);
            let said = if running == 1 { "1 export is running".to_string() } else { format!("{running} exports are running") };
            // its padding, the title, and the buttons 18 under it
            let rect = Rect::from_center_size(full.center(), Vec2::new(PROMPT, PROMPT_HIGH)).round();
            let painter = ui.painter().clone();
            painter.add(egui::Shadow { offset: [0, 10], blur: 28, spread: 0, color: Color32::from_black_alpha(128) }.as_shape(rect, 0.0));
            painter.rect_filled(rect, 0.0, SOLID);
            painter.rect_stroke(rect, 0.0, (1.0, LINE), egui::StrokeKind::Inside);
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(20.0)).layout(egui::Layout::top_down(egui::Align::Min)));
            inside.spacing_mut().item_spacing = Vec2::new(0.0, 6.0);
            let title = painter.layout_no_wrap(said, font("sans-semibold", 15.0), FG);
            let (at, _) = inside.allocate_exact_size(title.size(), Sense::hover());
            painter.galley(at.min, title, FG);
            inside.add_space(12.0);
            answer = widgets::confirm(&mut inside, "close-prompt", "keep exporting", stop_words(running));
        });
        ui.ctx().move_to_top(shown.response.layer_id);
        match answer {
            Some(1) => {
                self.closing = None;
                actions.extend([Action::CancelAllExports, Action::Close]);
            }
            Some(_) => self.closing = None,
            None => {}
        }
    }
}

/// what the trim's row says of it: its points as the readout counts, how many frames it keeps and how long they last
fn trim_said(model: &super::Model, first: usize, kept: usize, timecode: bool) -> String {
    let at = |frame| super::stamp(frame, model.first, model.clock, timecode).1;
    let mut said = format!("{} to {} · {kept} frames", at(first), at(first + kept - 1));
    if let Some(length) = super::length_of(kept, model.rate) {
        said += &format!(" · {length}");
    }
    said
}

/// the "from" and "to" lines (sheet 10), as the metadata panel sets a file's facts: the name, and under it what it is.
/// in "to", what changes is bright. `files` are what it is on, the clip up or the videos picked: one read is said in
/// full; several are named as their listing has them, with what they become once read, and so is one on its way or on
/// a network volume (`readable` false), whose facts are read as it is exported
fn from_and_to(ui: &mut egui::Ui, files: &[PathBuf], kinds: Kinds, source: Option<&Source>, plan: Option<&Plan>, sizes: Option<u64>, readable: bool) {
    let width = ui.available_width();
    let named = |path: &Path| path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let (from, to): (Vec<(String, Ink)>, Vec<(String, Ink)>) = match (files, source, plan) {
        (_, Some(source), Some(plan)) => {
            let from = facts(&source.codec, (source.width, source.height), source.rate, if source.sound { "sound" } else { "no audio" }, source.frames);
            let mut from_line = vec![(named(&source.path), Ink::Name), ("\n".to_string(), Ink::Dim)];
            from_line.extend(dotted(from.into_iter().map(|fact| (fact, Ink::Dim))));
            let mut to_line = vec![(named(&plan.to), Ink::Name), ("\n".to_string(), Ink::Dim)];
            to_line.extend(dotted(to_facts(source, plan).into_iter().map(|(fact, bright)| (fact, if bright { Ink::Bright } else { Ink::Dim }))));
            (from_line, to_line)
        }
        ([], ..) => return,
        (files, _, plan) => {
            let size = sizes.map(super::browser::short_size);
            let mut from_line = match files {
                [one] => vec![(named(one), Ink::Name)],
                many => {
                    let folder = many[0].parent().map_or_else(String::new, named);
                    vec![(kinds.counted(), Ink::Name), (" in ".to_string(), Ink::Words), (folder, Ink::Name)]
                }
            };
            if let Some(size) = size {
                from_line.extend([("\n".to_string(), Ink::Dim), (size, Ink::Dim)]);
            }
            let name = plan.map(|plan| named(&plan.to)).unwrap_or_default();
            let mut to_line = match files {
                [_] => vec![(name, Ink::Name)],
                many => {
                    let stem = many[0].file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                    vec![("each clip's name, then ".to_string(), Ink::Words), (name.strip_prefix(&stem).unwrap_or(&name).to_string(), Ink::Name)]
                }
            };
            to_line.push(("\n".to_string(), Ink::Dim));
            match plan {
                _ if !readable => to_line.push(((if files.len() == 1 { "read from the clip as it is exported" } else { "read from each clip as it is exported" }).to_string(), Ink::Words)),
                Some(plan) if files.len() > 1 => to_line.extend(dotted([(plan.codec.clone(), Ink::Dim), (plan.sound.clone(), Ink::Dim)])),
                Some(_) => to_line.push(("the clip could not be read".to_string(), Ink::Words)),
                None => to_line.push(("reading…".to_string(), Ink::Words)),
            }
            (from_line, to_line)
        }
    };
    ui.add_space(16.0);
    for (i, (label, line)) in [("from", from), ("to", to)].into_iter().enumerate() {
        if i > 0 {
            ui.add_space(10.0);
        }
        let galley = ui.painter().layout_job(facts_job(&line, width - 64.0));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, galley.size().y), Sense::hover());
        ui.painter().galley(rect.min, ui.painter().layout_job(facts_job(&[(label.to_string(), Ink::Dim)], 64.0)), DIM);
        ui.painter().galley(Pos2::new(rect.left() + 64.0, rect.top()), galley, FG);
    }
    ui.add_space(10.0);
}

/// one row of a preset's page, as it applies. true when choose was pressed for the folder
fn draw_line(ui: &mut egui::Ui, rows: &mut Rows, line: Line, form: &mut Form, s: &mut Settings, (source, plan): (Option<&Source>, Option<&Plan>), encoders: &export::Encoders) -> bool {
    let spec = &mut form.spec;
    let preset = spec.preset;
    let mb = |bits: u64| figure(bits as f64 / 1e6);
    match line {
        Line::Trim => {
            let said = form.trim.as_ref().map_or_else(String::new, |(_, said)| said.clone());
            if rows.row(ui, "trim", "only the trim", Some(Note::Path(&said)), &[Part::Switch(spec.trim.is_some())]).is_some() {
                spec.trim = if spec.trim.is_some() { None } else { form.trim.as_ref().map(|(frames, _)| *frames) };
            }
        }
        Line::Frame => {
            let (kept, at, note) = match spec.frame {
                Frame::Crop { at } => (Some(at), 0, format!("cropped upright from the wide picture · {}", if (at - 0.5).abs() < 0.01 { "centered" } else if at < 0.5 { "toward the left" } else { "toward the right" })),
                Frame::Bars => (None, 1, "the whole picture, with black above and below".to_string()),
            };
            if let Some((1, Got::Chose(i))) = rows.row(ui, "frame", "frame", Some(Note::Words(&note)), &[Part::Kept(kept), Part::Choices(&["crop to fill", "fit with bars"], Some(at))]) {
                spec.frame = if i == 0 { Frame::Crop { at: 0.5 } } else { Frame::Bars };
            }
        }
        Line::Where => {
            let at = if let Frame::Crop { at } = spec.frame { at } else { 0.5 };
            if let Some((_, Got::Slid(to))) = rows.row(ui, "where", "where", panel::words("left to right, the part that is kept"), &[Part::Slider(at)]) {
                spec.frame = Frame::Crop { at: (to * 100.0).round() / 100.0 };
            }
        }
        Line::Quality => {
            let at = STOPS.iter().position(|stop| *stop == spec.quality).unwrap_or(2) as f32 / 4.0;
            let words = quality_words(spec, plan);
            if let Some((1, Got::Slid(to))) = rows.row(ui, "quality", "quality", Some(Note::Words(&words)), &[Part::Plain("smaller"), Part::Stops(at, STOPS.len()), Part::Plain("higher")]) {
                spec.quality = STOPS[(to * 4.0).round() as usize];
            }
        }
        Line::Sound => {
            let note = match (spec.sound, preset.group()) {
                (false, _) => "left out".to_string(),
                (true, Group::Platform) => format!("aac, as {} asks", platform(preset)),
                (true, _) => "kept as it is in the file".to_string(),
            };
            if let Some((_, Got::Chose(i))) = rows.row(ui, "sound", "sound", Some(Note::Words(&note)), &[Part::Choices(&["keep", "remove"], Some(!spec.sound as usize))]) {
                spec.sound = i == 0;
            }
        }
        Line::Notes => panel::toggle(rows.row(ui, "notes", "include notes", panel::words("the clip's marks go with the new file as its notes"), &[Part::Switch(s.copy_notes)]), &mut s.copy_notes),
        Line::SaveTo => {
            let shown = s.export_folder.as_ref().map(|folder| folder.display().to_string());
            let note = match &shown {
                Some(path) => Note::Path(path),
                None => Note::Words("beside the clip"),
            };
            let mut parts = Vec::new();
            if shown.is_some() {
                parts.push(Part::Button("beside the clip", true));
            }
            parts.push(Part::Button("choose", true));
            match rows.row(ui, "save-to", "save to", Some(note), &parts) {
                Some((i, _)) if i + 1 == parts.len() => return true,
                Some(_) => s.export_folder = None,
                None => {}
            }
        }
        Line::Container => {
            let containers = [Container::Mp4, Container::Mov];
            let on = containers.iter().position(|c| *c == spec.advanced.container.unwrap_or(Container::Mp4));
            if let Some((_, Got::Chose(i))) = rows.row(ui, "container", "container", None, &[Part::Choices(&["mp4", "mov"], on)]) {
                spec.advanced.container = (containers[i] != Container::Mp4).then_some(containers[i]);
            }
        }
        Line::Codec => {
            let codecs = [Codec::H264, Codec::Hevc];
            let on = codecs.iter().position(|c| *c == spec.advanced.codec.unwrap_or(Codec::H264));
            let note = plan.map(|plan| plan.encoder.clone()).filter(|encoder| !encoder.is_empty()).map(|encoder| format!("made by {encoder}"));
            if let Some((_, Got::Chose(i))) = rows.row(ui, "codec", "codec", note.as_deref().map(Note::Words), &[Part::Choices(&["h.264", "hevc"], on)]) {
                spec.advanced.codec = (codecs[i] != Codec::H264).then_some(codecs[i]);
            }
        }
        Line::BitRate => {
            let shown = spec.advanced.bit_rate.or(plan.and_then(|plan| plan.bit_rate)).map_or_else(String::new, mb);
            let note = if spec.advanced.bit_rate.is_some() { "in place of the quality" } else { "off: the quality decides it" };
            // the field left as it was asks for nothing: clicking into it and out would change the preset
            match rows.row(ui, "bit-rate", "or a bit rate", panel::words(note), &[Part::Field(shown.clone(), "Mb/s", 40.0, panel::number), Part::Switch(spec.advanced.bit_rate.is_some())]) {
                Some((0, Got::Typed(to))) if to != shown => spec.advanced.bit_rate = to.parse::<f64>().ok().filter(|m| *m > 0.0).map(|m| (m * 1e6) as u64).or(spec.advanced.bit_rate),
                Some((1, _)) if spec.advanced.bit_rate.is_some() => spec.advanced.bit_rate = None,
                Some((1, _)) => spec.advanced.bit_rate = figured(ui, &shown, "bit-rate-0"),
                _ => {}
            }
        }
        Line::KeyFrames => {
            let all = spec.advanced.all_key_frames == Some(true);
            if let Some((_, Got::Chose(i))) = rows.row(ui, "key-frames", "key frames", panel::words("all key frames scrubs anywhere and makes a larger file"), &[Part::Choices(&["as the encoder likes", "all"], Some(all as usize))]) {
                spec.advanced.all_key_frames = (i == 1).then_some(true);
            }
        }
        Line::Size => {
            // the preset's own size, which half and quarter are of
            let own = source.map(|source| {
                let plain = Spec { advanced: Advanced { size: None, ..spec.advanced.clone() }, ..spec.clone() };
                let plan = export::plan(&plain, source, encoders);
                (plan.width, plan.height)
            });
            let Some((w, h)) = own else { return false };
            let (now_w, now_h) = spec.advanced.size.unwrap_or((w, h));
            let even = |v: u32| (v / 2 * 2).max(2);
            let sizes = [(w, h), (even(w / 2), even(h / 2)), (even(w / 4), even(h / 4))];
            let lit = sizes.iter().position(|size| *size == (now_w, now_h));
            let note = format!("{} × {} in the file", source.map_or(0, |s| s.width), source.map_or(0, |s| s.height));
            let parts = [Part::Choices(&["same", "half", "quarter"], lit), Part::Field(now_w.to_string(), "", 40.0, panel::number), Part::Words("×".to_string()), Part::Field(now_h.to_string(), "px", 40.0, panel::number)];
            let to = match rows.row(ui, "size", "size", Some(Note::Words(&note)), &parts) {
                Some((0, Got::Chose(i))) => Some(sizes[i]),
                Some((1, Got::Typed(typed))) if typed != now_w.to_string() => typed.parse::<f32>().ok().map(|to| {
                    let to = even(to.round() as u32);
                    (to, if form.keep_shape { even((to as f32 * h as f32 / w.max(1) as f32).round() as u32) } else { now_h })
                }),
                Some((3, Got::Typed(typed))) if typed != now_h.to_string() => typed.parse::<f32>().ok().map(|to| {
                    let to = even(to.round() as u32);
                    (if form.keep_shape { even((to as f32 * w as f32 / h.max(1) as f32).round() as u32) } else { now_w }, to)
                }),
                _ => None,
            };
            if let Some(size) = to {
                spec.advanced.size = (size != (w, h)).then_some(size);
            }
        }
        Line::KeepShape => panel::toggle(rows.row(ui, "keep-shape", "keep the shape", panel::words("the height follows the width"), &[Part::Switch(form.keep_shape)]), &mut form.keep_shape),
        Line::Rate => {
            let own = source.and_then(|source| source.rate);
            let shown = spec.advanced.rate.or(own).map_or_else(String::new, clip::rate_name);
            let note = match (source, own) {
                (None, _) => "each clip's own, as it is read".to_string(),
                (Some(_), None) => "the file has no one rate".to_string(),
                (Some(_), Some(rate)) => format!("{} in the file", clip::rate_said(rate)),
            };
            match rows.row(ui, "rate", "frame rate", Some(Note::Words(&note)), &[Part::Choices(&["same"], spec.advanced.rate.is_none().then_some(0)), Part::Field(shown.clone(), "fps", 52.0, panel::ratio)]) {
                Some((0, _)) => spec.advanced.rate = None,
                Some((1, Got::Typed(typed))) if typed != shown => {
                    if let Ok(rate) = clip::typed_rate(&typed) {
                        spec.advanced.rate = (Some(rate) != own).then_some(rate);
                    }
                }
                _ => {}
            }
        }
        Line::Loudness => panel::toggle(rows.row(ui, "loudness", "loudness -14 lufs", panel::words("measured over the whole clip, then set, as the platforms ask"), &[Part::Switch(spec.loudness)]), &mut spec.loudness),
        Line::FitUnder => {
            let shown = spec.fit_under.or(plan.and_then(|plan| plan.bytes)).map_or_else(String::new, |bytes| figure(bytes as f64 / 1e6));
            let note = if spec.fit_under.is_some() { "the bit rate is worked out from the length" } else { "off: the file is as large as the quality makes it" };
            match rows.row(ui, "fit-under", "fit under a size", panel::words(note), &[Part::Field(shown.clone(), "MB", 46.0, panel::number), Part::Switch(spec.fit_under.is_some())]) {
                Some((0, Got::Typed(to))) if to != shown => spec.fit_under = to.parse::<f64>().ok().filter(|m| *m > 0.0).map(|m| (m * 1e6) as u64).or(spec.fit_under),
                Some((1, _)) if spec.fit_under.is_some() => spec.fit_under = None,
                Some((1, _)) => spec.fit_under = figured(ui, &shown, "fit-under-0"),
                _ => {}
            }
        }
    }
    false
}

/// a switch turned on beside a field of millions (Mb/s, MB): the figure the field shows, the plan's, or with none the
/// field takes the keys for one to be typed, as no figure is made up for it. `field` is the field's name in its row
fn figured(ui: &egui::Ui, shown: &str, field: &str) -> Option<u64> {
    let figure = shown.parse::<f64>().ok().filter(|m| *m > 0.0).map(|m| (m * 1e6) as u64);
    if figure.is_none() {
        ui.memory_mut(|memory| memory.request_focus(ui.scope_id().with(field).with("edit")));
    }
    figure
}

/// a platform's name, as its sound row says it asks
fn platform(preset: Preset) -> &'static str {
    match preset {
        Preset::Vertical => "each of them",
        other => other.name(),
    }
}

/// the export button at the foot's right: filled, with its key, or off. returns where it is and whether it was pressed
fn export_button(ui: &egui::Ui, foot: Rect, words: &str, on: bool) -> (Rect, bool) {
    let painter = ui.painter();
    let ink = if on { ON_CHOSEN } else { OFF };
    let label = painter.layout_no_wrap(words.to_string(), font(SANS, 12.0), ink);
    let cap = painter.layout_no_wrap(export_key().to_string(), font(MONO_MEDIUM, 10.0), ink).size().x + 10.0;
    let wide = 10.0 + label.size().x + 7.0 + cap + 10.0;
    let rect = Rect::from_min_size(Pos2::new(foot.right() - 20.0 - wide, foot.center().y - 13.0), Vec2::new(wide, 26.0));
    let response = ui.interact(rect, ui.scope_id().with("export-go"), if on { Sense::click() } else { Sense::hover() });
    if on {
        painter.rect_filled(rect, 0.0, CHOSEN);
    } else {
        painter.rect_stroke(rect, 0.0, (1.0, LINE), egui::StrokeKind::Inside);
    }
    let right = rect.left() + 10.0 + label.size().x;
    painter.galley(Pos2::new(rect.left() + 10.0, text_top(painter, font(SANS, 12.0), rect.center().y)), label, ink);
    widgets::key_cap(ui, Pos2::new(right + 7.0, rect.center().y), export_key(), true, if on { CAP_ON } else { OFF });
    (rect, on && response.clicked())
}

/// the key cap on the filled button: its letters, and an outline at .28 of black
const CAP_ON: Color32 = Color32::from_rgb(0x55, 0x55, 0x55);

/// the list of exports (sheet 08): a row each, its name and preset, where it stands, and its button; a gray meter
/// under one that runs. a failure is plain words; amber is a fault in the source file alone
fn exports_page(ui: &mut egui::Ui, rows: &[Row], actions: &mut Vec<Action>) {
    let width = ui.available_width();
    if rows.is_empty() {
        ui.add_space(16.0);
        let galley = ui.painter().layout_job(wrapped("no exports yet. what is exported waits here, runs, and stays once done until the list is cleared.", font(SANS, 12.0), DIM, width, 1.45));
        let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
        ui.painter().galley(rect.min, galley, DIM);
        return;
    }
    ui.add_space(6.0);
    for (i, row) in rows.iter().enumerate() {
        let ((state, strong), (line, ink), (label, asked)) = list_row(row);
        let running = matches!(row.state, State::Running { .. });
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 9.0 + 15.0 + 5.0 + 26.0 + if running { 5.0 + 4.0 } else { 0.0 } + 10.0), Sense::hover());
        let painter = ui.painter().clone();
        if i > 0 {
            painter.rect_filled(Rect::from_min_size(rect.min, Vec2::new(width, 1.0)), 0.0, panel::RULE);
        }
        let first = rect.top() + 9.0 + 7.5;
        let state = painter.layout_no_wrap(state, font(if strong { "sans-semibold" } else { SANS }, 12.0), if strong { FG } else { DIM });
        painter.galley(Pos2::new(rect.right() - state.size().x, text_top(&painter, font(SANS, 12.0), first)), state.clone(), FG);
        let name = row.source.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let name = super::cut_middle(&painter, &name, font(MONO_MEDIUM, 11.5), if matches!(row.state, State::Waiting) { DIM } else { FG }, width - state.size().x - 14.0);
        painter.galley(Pos2::new(rect.left(), text_top(&painter, font(MONO_MEDIUM, 11.5), first)), name, FG);
        let second = rect.top() + 9.0 + 15.0 + 5.0 + 13.0;
        let button = Part::Button(label, true);
        let wide = button.width(&painter);
        let at = Rect::from_min_size(Pos2::new(rect.right() - wide, second - 13.0), Vec2::new(wide, 26.0));
        if button.draw(ui, &format!("export-row-{}", row.id), at).is_some() {
            actions.push(asked);
        }
        let line = painter.layout_job(wrapped(&line, font(SANS, 11.5), ink, at.left() - 14.0 - rect.left(), 1.3));
        painter.galley(Pos2::new(rect.left(), second - line.size().y / 2.0), line, ink);
        if let State::Running { frame, of, .. } = row.state {
            let meter = Rect::from_min_size(Pos2::new(rect.left(), second + 13.0 + 5.0), Vec2::new(width, 4.0));
            painter.rect_filled(meter, 0.0, TRACK);
            painter.rect_filled(Rect::from_min_size(meter.min, Vec2::new(width * (frame as f32 / of.max(1) as f32).min(1.0), 4.0)), 0.0, FILL);
        }
    }
}

/// the list's foot: how many are done, and cancel all and clear the list where they apply
fn exports_foot(ui: &mut egui::Ui, foot: Rect, rows: &[Row], actions: &mut Vec<Action>) {
    let painter = ui.painter().clone();
    if rows.is_empty() {
        return;
    }
    let done = rows.iter().filter(|row| matches!(row.state, State::Done { .. })).count();
    let said = painter.layout_no_wrap(format!("{done} of {} done", rows.len()), font("sans-semibold", 11.5), FG);
    painter.galley(Pos2::new(foot.left() + 20.0, text_top(&painter, font(SANS, 11.5), foot.center().y)), said, FG);
    let busy = rows.iter().any(|row| matches!(row.state, State::Waiting | State::Running { .. }));
    let ended = rows.iter().any(|row| !matches!(row.state, State::Waiting | State::Running { .. }));
    let mut right = foot.right() - 20.0;
    for (on, label, asked) in [(busy, "cancel all", Action::CancelAllExports), (ended, "clear the list", Action::ClearExports)] {
        if !on {
            continue;
        }
        let button = Part::Button(label, true);
        let wide = button.width(&painter);
        if button.draw(ui, &format!("exports-{label}"), Rect::from_min_size(Pos2::new(right - wide, foot.center().y - 13.0), Vec2::new(wide, 26.0))).is_some() {
            actions.push(asked);
        }
        right -= wide + 6.0;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{drive_on, model, DEFAULTS};
    use super::super::{keys, Model, Screen};
    use super::*;
    use crate::event::{Button, Key};

    /// a click at one place, and the pass after it
    fn click(x: f32, y: f32) -> [(f32, f32, Option<(Button, bool)>); 4] {
        [(x, y, None), (x, y, Some((Button::Left, true))), (x, y, Some((Button::Left, false))), (x, y, None)]
    }

    /// a 4k-ish clip of 24 frames at 60 with sound, trimmed to 11 to 13, and what it is made from
    fn trimmed() -> Model<'static> {
        Model { frames: 24, trim: (Some(11), Some(13)), sound: true, ..model() }
    }

    /// the tab's file
    fn clip_file() -> &'static Path {
        static FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        FILE.get_or_init(|| std::env::temp_dir().join("wall_v012.mov"))
    }

    fn source() -> Source {
        Source { path: clip_file().into(), width: 1920, height: 1080, rate: Some((60, 1)), frames: 24, codec: "h.264".into(), bit_depth: 8, sound: true, sequence: false, hdr: false }
    }

    fn screen(clip: Model<'static>, exports: &'static [Row]) -> Screen<'static> {
        Screen { tabs: vec!["wall_v012.mov"], current: 0, places: Vec::new(), files: vec![Some(clip_file())], clip: Some(clip), error: None, opening: None, list: None, viewing: Vec::new(), browsing: false, fullscreen: false, toast: None, exports, close_asked: false, settings: &DEFAULTS }
    }

    /// the export panel up over `clip` in a window it fits whole (1088 x 612, so 760 x 500), its file read, laid out
    /// once
    fn up(clip: Model<'static>) -> Ui {
        let mut ui = Ui::new((1088, 612), 1.0, false, None, None);
        ui.set_export_read(vec![(source().path, Ok(source()))]);
        ui.open_export();
        drive_on(&mut ui, &screen(clip, &[]), &[(5.0, 5.0, None), (6.0, 5.0, None)]);
        ui
    }

    fn form(ui: &Ui) -> &Form {
        ui.panel.as_ref().and_then(|panel| panel.export.as_ref()).expect("the export panel is up")
    }

    /// the panel's page: its body's right edge, and the middle of its row `i`, under the from and to lines (98.1: 16
    /// and two lines of 15.525 each, 10 apart and 10 after) and rows of a label and a note (48.65 each)
    fn row(ui: &Ui, i: usize) -> (f32, f32) {
        let panel = ui.panel.as_ref().unwrap().rect;
        (panel.right() - 20.0, panel.top() + HEAD + 2.0 + 98.1 + 48.65 * i as f32 + 24.3)
    }

    /// the page wheeled down as far as it goes, the pointer on it at `at`: egui eases a scroll, so it is given time
    fn wheel_down(ui: &mut Ui, on: &Screen, at: (f32, f32)) {
        drive_on(ui, on, &[(at.0, at.1, None)]);
        ui.wheel(-40);
        for i in 0..12 {
            drive_on(ui, on, &[(at.0, at.1 + (i % 2) as f32, None)]);
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    }

    /// the export button, at the foot's right
    fn button(ui: &Ui) -> (f32, f32) {
        let panel = ui.panel.as_ref().unwrap().rect;
        (panel.right() - 20.0 - 12.0, panel.bottom() - FOOT / 2.0)
    }

    /// the list at the sidebar: the copies, a rule, the re-encodes for work, then under "for a platform" the
    /// platforms, in the owner's order (2026-11-27)
    #[test]
    fn the_list_is_the_copies_the_work_and_the_platforms_in_order() {
        let said: Vec<&str> = sidebar().into_iter().map(|item| match item {
            Item::Preset(preset) => preset.name(),
            Item::Rule => "—",
            Item::Label(name) => name,
        }).collect();
        assert_eq!(
            said,
            ["same as source", "remove audio", "sound alone · wav", "—", "h.264 for review", "prores 422 hq", "hap q for media servers", "image sequence", "for a platform", "youtube", "9:16 · shorts, reels, tiktok", "framerate.tv", "x", "facebook", "linkedin", "vimeo"]
        );
    }

    /// the simple page's rows for each preset: the trim only with one, 9:16 has frame and where (where only while it
    /// crops), every re-encode has quality and no copy has it, the sound where the clip's sound is the user's to keep,
    /// notes but on the sound alone, and save to always. advanced leaves out what does not apply
    #[test]
    fn each_preset_shows_the_rows_that_apply() {
        use Line::*;
        let simple = |preset, trim, sound| simple_lines(&fresh(preset, None, &DEFAULTS), trim, sound);
        assert_eq!(simple(Preset::Review, true, Some(true)), [Trim, Quality, Sound, Notes, SaveTo]);
        assert_eq!(simple(Preset::Review, false, Some(false)), [Quality, Notes, SaveTo], "no trim, and no sound to keep");
        assert_eq!(simple(Preset::Vertical, false, Some(true)), [Frame, Where, Quality, Sound, Notes, SaveTo]);
        let bars = Spec { frame: crate::export::Frame::Bars, ..fresh(Preset::Vertical, None, &DEFAULTS) };
        assert_eq!(simple_lines(&bars, false, None), [Frame, Quality, Sound, Notes, SaveTo], "fit with bars has nothing to place");
        for copy in [Preset::SameAsSource, Preset::RemoveAudio, Preset::SoundAlone] {
            assert!(!simple(copy, true, Some(true)).contains(&Quality), "{copy:?} is a copy");
        }
        for encode in Preset::ALL.into_iter().filter(|p| p.group() != Group::Copy) {
            assert!(simple(encode, false, Some(true)).contains(&Quality), "{encode:?} re-encodes");
        }
        assert_eq!(simple(Preset::SoundAlone, true, Some(true)), [Trim, SaveTo]);
        assert_eq!(simple(Preset::RemoveAudio, false, Some(true)), [Notes, SaveTo]);
        let advanced = |preset| advanced_lines(&fresh(preset, None, &DEFAULTS), false, Some(true), true);
        assert_eq!(
            advanced(Preset::YouTube),
            [("format", vec![Container, Codec, Quality, BitRate, KeyFrames]), ("size", vec![Size, KeepShape]), ("time", vec![Rate]), ("sound", vec![Sound, Loudness]), ("file", vec![FitUnder, Notes, SaveTo])]
        );
        assert_eq!(advanced(Preset::ProRes), [("format", vec![Quality]), ("size", vec![Size, KeepShape]), ("time", vec![Rate]), ("sound", vec![Sound]), ("file", vec![Notes, SaveTo])], "no loudness off a platform");
        assert_eq!(advanced(Preset::SameAsSource), [("sound", vec![Sound]), ("file", vec![Notes, SaveTo])], "a copy makes nothing again");
        let bit_rate = Spec { advanced: Advanced { bit_rate: Some(8_000_000), ..Advanced::default() }, ..fresh(Preset::Review, None, &DEFAULTS) };
        assert!(!advanced_lines(&bit_rate, false, None, false)[0].1.contains(&Quality), "a bit rate in place of the quality");
    }

    /// pressing export asks for the export as the rows set it, on the clip up, and the panel closes; the controls
    /// change what is asked for: only the trim, the quality, the sound; and include notes and choose are the
    /// settings' and the folder picker's
    #[test]
    fn the_controls_set_what_export_asks_for() {
        let asked = |ui: &mut Ui, at: (f32, f32)| drive_on(ui, &screen(trimmed(), &[]), &click(at.0, at.1));
        let mut ui = up(trimmed());
        assert_eq!(form(&ui).page, Page::Preset(Preset::Review), "it opens on h.264 for review");
        let go = button(&ui);
        assert_eq!(asked(&mut ui, go), vec![Action::Export(fresh(Preset::Review, Some((11, 13)), &DEFAULTS), Vec::new())]);
        assert!(!ui.panel_up(), "export closes the panel");

        let mut ui = up(trimmed());
        let (right, trim) = row(&ui, 0);
        asked(&mut ui, (right - 13.0, trim));
        assert_eq!(form(&ui).spec.trim, None, "only the trim, off");
        // the quality slider's right end, over its marks: higher
        let (_, quality) = row(&ui, 1);
        asked(&mut ui, (right - 45.0, quality - 3.5));
        assert_eq!(form(&ui).spec.quality, Stop::Highest);
        let (_, sound) = row(&ui, 2);
        asked(&mut ui, (right - 20.0, sound));
        assert!(!form(&ui).spec.sound, "sound removed");
        let (_, notes) = row(&ui, 3);
        assert_eq!(asked(&mut ui, (right - 13.0, notes)), vec![Action::Settings(Box::new(Settings { copy_notes: false, ..Settings::default() }))]);
        let (_, save) = row(&ui, 4);
        assert_eq!(asked(&mut ui, (right - 20.0, save)), vec![Action::ChooseExportFolder]);
        let wanted = Spec { trim: None, quality: Stop::Highest, sound: false, ..fresh(Preset::Review, None, &DEFAULTS) };
        let go = button(&ui);
        assert_eq!(asked(&mut ui, go), vec![Action::Export(wanted, Vec::new())]);
    }

    /// 9:16 crops to fill, and where places the part kept; fit with bars keeps the whole picture. its place in the
    /// list: under youtube, the second platform (31 down, a row 27, the rule 17 and the label 21)
    #[test]
    fn nine_sixteen_frames_the_picture() {
        let still = || Model { sound: true, ..model() };
        let mut ui = up(still());
        let panel = ui.panel.as_ref().unwrap().rect;
        let asked = |ui: &mut Ui, at: (f32, f32)| drive_on(ui, &screen(Model { sound: true, ..model() }, &[]), &click(at.0, at.1));
        asked(&mut ui, (panel.left() + 60.0, panel.top() + 31.0 + 3.0 * 27.0 + 17.0 + 4.0 * 27.0 + 21.0 + 27.0 + 13.0));
        assert_eq!(form(&ui).page, Page::Preset(Preset::Vertical));
        let (right, frame) = row(&ui, 0);
        let (_, place) = row(&ui, 1);
        // where's slider, at its left end
        asked(&mut ui, (right - 131.0, place));
        assert_eq!(form(&ui).spec.frame, Frame::Crop { at: 0.0 });
        asked(&mut ui, (right - 20.0, frame));
        assert_eq!(form(&ui).spec.frame, Frame::Bars);
        let go = button(&ui);
        let asked = asked(&mut ui, go);
        assert!(matches!(&asked[..], [Action::Export(Spec { preset: Preset::Vertical, frame: Frame::Bars, trim: None, .. }, files)] if files.is_empty()), "{asked:?}");
    }

    /// advanced: a row changed there changes what is asked for, the head says "changed", and back to the preset, in
    /// the foot, puts the preset's own back. its page is its groups alone: the codec is format's second row, after its
    /// name (25.5) and container (40), both with no note
    #[test]
    fn advanced_changes_the_preset_and_goes_back_to_it() {
        let mut ui = up(trimmed());
        let asked = |ui: &mut Ui, at: (f32, f32)| drive_on(ui, &screen(trimmed(), &[]), &click(at.0, at.1));
        let panel = ui.panel.as_ref().unwrap().rect;
        // simple and advanced, left of esc and the close mark
        asked(&mut ui, (panel.right() - 8.0 - 28.0 - 14.0 - 30.0 - 14.0 - 30.0, panel.top() + HEAD / 2.0));
        assert!(form(&ui).advanced, "advanced is up");
        let (right, _) = row(&ui, 0);
        let codec = panel.top() + HEAD + 2.0 + 25.5 + 40.0 + 20.0;
        asked(&mut ui, (right - 23.0, codec));
        assert_eq!(form(&ui).spec.advanced.codec, Some(Codec::Hevc));
        assert!(changed(&form(&ui).spec));
        // back to the preset is left of the button
        let back = (0..60).map(|i| panel.right() - 140.0 - 4.0 * i as f32).find(|&x| {
            asked(&mut ui, (x, panel.bottom() - FOOT / 2.0));
            !changed(&form(&ui).spec)
        });
        assert!(back.is_some(), "back to the preset");
        assert_eq!(form(&ui).spec.advanced, Advanced::default());
    }

    /// from the browser (its right-click menu's export, its button under the metadata, control + E over it): the
    /// panel on the videos picked there exports them, with no trim, and its button says how many
    #[test]
    fn the_browser_exports_the_videos_picked_there() {
        let files = vec![std::env::temp_dir().join("a.mov"), std::env::temp_dir().join("b.mov")];
        let browsing = Screen { tabs: vec!["browser"], clip: None, browsing: true, ..screen(model(), &[]) };
        let mut ui = Ui::new((1088, 612), 1.0, false, None, None);
        ui.export_on(Page::Preset(ui.export_preset), Some(files.clone()));
        drive_on(&mut ui, &browsing, &[(5.0, 5.0, None), (6.0, 5.0, None)]);
        assert_eq!(form(&ui).files.as_deref(), Some(&files[..]));
        let go = button(&ui);
        assert_eq!(drive_on(&mut ui, &browsing, &click(go.0, go.1)), vec![Action::Export(fresh(Preset::Review, None, &DEFAULTS), files)]);
    }

    /// advanced's rows each change what export asks for: container, key frames, size (half, quarter, a width typed
    /// with the shape kept), and in a fresh panel a bit rate (its switch on with no figure gives its field the keys),
    /// the frame rate and fit under, the last two scrolled to; and on a platform, loudness. the clicks stand 11 in
    /// from the page's right, where the rows' parts end (its long page's bar stands past it). format's rows are 25.5
    /// under its name: container and key frames' choices at their right ends, 40 high with no note, the others 48.65
    #[test]
    fn advanced_rows_set_what_export_asks_for() {
        let on = screen(trimmed(), &[]);
        let asked = |ui: &mut Ui, at: (f32, f32)| drive_on(ui, &on, &click(at.0, at.1));
        // a field clicked, what it shows selected, and the text typed over it
        let typed = |ui: &mut Ui, at: (f32, f32), text: &str| {
            asked(ui, at);
            ui.key(Key::A, keys::CTRL);
            for c in text.chars() {
                ui.char(c);
            }
            drive_on(ui, &on, &[(at.0, at.1, None)]);
            ui.key(Key::Enter, keys::NONE);
            drive_on(ui, &on, &[(at.0, at.1, None), (at.0, at.1, None)])
        };
        let advanced = |ui: &mut Ui| {
            let panel = ui.panel.as_ref().unwrap().rect;
            asked(ui, (panel.right() - 8.0 - 28.0 - 14.0 - 30.0 - 14.0 - 30.0, panel.top() + HEAD / 2.0));
            assert!(form(ui).advanced);
            (panel.right() - 20.0 - 11.0, panel.top() + HEAD + 2.0)
        };
        let mut ui = up(trimmed());
        let (right, top) = advanced(&mut ui);
        let (container, key_frames, size, keep) = (top + 25.5 + 20.0, top + 25.5 + 80.0 + 48.65 * 2.0 + 24.3, top + 25.5 + 80.0 + 48.65 * 3.0 + 25.5 + 24.3, top + 25.5 + 80.0 + 48.65 * 4.0 + 25.5 + 24.3);
        asked(&mut ui, (right - 18.0, container));
        assert_eq!(form(&ui).spec.advanced.container, Some(Container::Mov));
        asked(&mut ui, (right - 14.0, key_frames));
        assert_eq!(form(&ui).spec.advanced.all_key_frames, Some(true));
        // along the size's choices, left of its fields (73, 6, the ×, 6, 56, 6): half and quarter of 1920 x 1080
        let mut sizes = Vec::new();
        for x in (0..30).map(|i| right - 170.0 - 6.0 * i as f32) {
            asked(&mut ui, (x, size));
            sizes.push(form(&ui).spec.advanced.size);
        }
        assert!(sizes.contains(&Some((960, 540))) && sizes.contains(&Some((480, 270))) && sizes.contains(&None), "{sizes:?}");
        // a width typed, the shape kept: 1000 x 562.5, kept even
        typed(&mut ui, (right - 73.0 - 6.0 - 8.0 - 6.0 - 28.0, size), "1000");
        assert_eq!(form(&ui).spec.advanced.size, Some((1000, 562)));
        asked(&mut ui, (right - 13.0, keep));
        assert!(!form(&ui).keep_shape);
        let go = button(&ui);
        let export = asked(&mut ui, go);
        let wanted = Advanced { container: Some(Container::Mov), size: Some((1000, 562)), all_key_frames: Some(true), ..Advanced::default() };
        assert!(matches!(&export[..], [Action::Export(spec, _)] if spec.advanced == wanted), "{export:?}");

        // a bit rate: on, with no figure the plan gives, its field takes the keys; typed, it is in place of the quality
        let mut ui = up(trimmed());
        let (right, top) = advanced(&mut ui);
        let bit_rate = top + 25.5 + 80.0 + 48.65 + 24.3;
        asked(&mut ui, (right - 13.0, bit_rate));
        assert!(ui.typing(), "the field has the keys");
        for c in "12".chars() {
            ui.char(c);
        }
        drive_on(&mut ui, &on, &[(5.0, 5.0, None)]);
        ui.key(Key::Enter, keys::NONE);
        drive_on(&mut ui, &on, &[(5.0, 5.0, None), (6.0, 5.0, None)]);
        assert_eq!(form(&ui).spec.advanced.bit_rate, Some(12_000_000));
        // the page's end: wheeled down as far as it goes, the frame rate and fit under. format is one row shorter
        // now, with no quality: 25.5, 80, 48.65 twice; size 25.5 and 48.65 twice; time 25.5, the trim and the rate;
        // sound 25.5 and its row; file 25.5 and fit under, notes and save to; and 8. the page shows 406 of it
        let rows = |n: f32| 48.65 * n;
        let length = 25.5 + 80.0 + rows(2.0) + 25.5 + rows(2.0) + 25.5 + rows(2.0) + 25.5 + rows(1.0) + 25.5 + rows(3.0) + 8.0;
        wheel_down(&mut ui, &on, (right - 200.0, top + 200.0));
        let scrolled = length - 406.0;
        let rate = top + 25.5 + 80.0 + rows(2.0) + 25.5 + rows(2.0) + 25.5 + rows(1.0) + 24.3 - scrolled;
        typed(&mut ui, (right - 40.0, rate), "30");
        assert_eq!(form(&ui).spec.advanced.rate, Some((30, 1)));
        // fit under's switch takes the figure its field shows, the plan's: 12.256 Mb/s with the sound for the 2 frames
        // at 30 the trim's 3 at 60 come to, about 0.1 MB
        let fit = top + length - 8.0 - rows(3.0) + 24.3 - scrolled;
        asked(&mut ui, (right - 13.0, fit));
        assert!(!ui.typing(), "a figure was there to take");
        assert_eq!(form(&ui).spec.fit_under, Some(100_000));
        assert!(changed(&form(&ui).spec));

        // loudness, on a platform: youtube, under the copies, the rule, the four for work and the platforms' name
        let mut ui = up(trimmed());
        let panel = ui.panel.as_ref().unwrap().rect;
        asked(&mut ui, (panel.left() + 60.0, panel.top() + 31.0 + 3.0 * 27.0 + 17.0 + 4.0 * 27.0 + 21.0 + 13.0));
        assert_eq!(form(&ui).page, Page::Preset(Preset::YouTube));
        let (right, top) = advanced(&mut ui);
        let length = 25.5 + 80.0 + rows(3.0) + 25.5 + rows(2.0) + 25.5 + rows(2.0) + 25.5 + rows(2.0) + 25.5 + rows(3.0) + 8.0;
        wheel_down(&mut ui, &on, (right - 200.0, top + 200.0));
        let loudness = top + length - 8.0 - rows(3.0) - 25.5 - rows(1.0) + 24.3 - (length - 406.0);
        asked(&mut ui, (right - 13.0, loudness));
        assert!(form(&ui).spec.loudness, "loudness -14 lufs, on");
    }

    /// control + E opens the panel (the player sends it to `open_export`), on the clip up with only the trim on;
    /// over settings it closes settings and goes on to open export; with export up it exports, as the button does.
    /// the player's right-click menu has the row, found by its name
    #[test]
    fn control_e_opens_the_panel_and_exports_from_it() {
        let mut ui = Ui::new((1088, 612), 1.0, false, None, None);
        ui.toggle_settings();
        assert!(!ui.panel_key(Key::E, keys::CTRL) && !ui.panel_up(), "settings goes, and the key goes on to the player");
        let mut ui = up(trimmed());
        assert_eq!(form(&ui).spec.trim, Some((11, 13)));
        assert!(ui.panel_key(Key::E, keys::CTRL));
        let asked = drive_on(&mut ui, &screen(trimmed(), &[]), &[(5.0, 5.0, None)]);
        assert_eq!(asked, vec![Action::Export(fresh(Preset::Review, Some((11, 13)), &DEFAULTS), Vec::new())]);
        // up and down go through the presets; esc closes
        let mut ui = up(trimmed());
        assert!(ui.panel_key(Key::Down, keys::NONE) && ui.panel_key(Key::Down, keys::NONE));
        assert_eq!(form(&ui).page, Page::Preset(Preset::HapQ));
        assert!(ui.panel_key(Key::Escape, keys::NONE) && !ui.panel_up());
        // the right-click menu: "export" found and entered sends control + E
        let mut ui = Ui::new((900, 700), 1.0, false, None, None);
        let right_click = [(100.0, 60.0, None), (100.0, 60.0, Some((Button::Right, true))), (100.0, 60.0, Some((Button::Right, false))), (100.0, 60.0, None)];
        drive_on(&mut ui, &screen(trimmed(), &[]), &right_click);
        for c in "export".chars() {
            ui.char(c);
        }
        drive_on(&mut ui, &screen(trimmed(), &[]), &[(5.0, 5.0, None)]);
        ui.key(Key::Enter, keys::NONE);
        assert_eq!(drive_on(&mut ui, &screen(trimmed(), &[]), &[(5.0, 5.0, None)]), vec![Action::Key(Key::E, keys::CTRL)]);
    }

    fn rows() -> &'static [Row] {
        let row = |id, state| Row { id, source: PathBuf::from(format!("clip_{id}.mov")), preset: Preset::Review, to: PathBuf::from(format!("clip_{id}_review.mp4")), engine: Engine::Gpu, state };
        Box::leak(Box::new([
            row(1, State::Done { bytes: 12_400_000, took: std::time::Duration::from_secs(4) }),
            row(2, State::Running { frame: 93, of: 150, per_second: 48.0 }),
            row(3, State::Waiting),
            row(4, State::Waiting),
        ]))
    }

    /// the strip's button while exports wait or run says which is under way, of how many, with how far they have come;
    /// once all have finished it says how many were exported, until they are seen
    #[test]
    fn the_strips_button_says_how_far_the_exports_are() {
        let rows = rows();
        let (words, far) = strip_words(rows, &[]).unwrap();
        assert_eq!(words, "exporting 2 of 4");
        assert!((far.unwrap() - (1.0 + 93.0 / 150.0) / 4.0).abs() < 1e-4);
        let done: Vec<Row> = rows.iter().map(|row| Row { state: State::Done { bytes: 1, took: Default::default() }, ..row.clone() }).collect();
        assert_eq!(strip_words(&done, &[]), Some(("4 exported".to_string(), None)));
        assert_eq!(strip_words(&done, &[1, 2, 3, 4]), None, "seen, it goes");
        let mixed: Vec<Row> = done.iter().enumerate().map(|(i, row)| if i == 0 { row.clone() } else { Row { state: State::Failed { why: "the disk filled up".into() }, ..row.clone() } }).collect();
        assert_eq!(strip_words(&mixed, &[]).unwrap().0, "1 exported · 3 did not finish");
        assert_eq!(strip_words(&[], &[]), None);
    }

    /// the strip's button opens the list, which marks what finished as seen; the list's rows offer reveal, cancel and
    /// remove as they stand, and its foot cancels all; nothing on the strip is in the accent
    #[test]
    fn the_list_of_exports_does_what_its_buttons_say() {
        let rows = rows();
        let on = screen(model(), rows);
        let mut ui = Ui::new((1088, 612), 1.0, false, None, None);
        ui.ctx.tessellation_options_mut(|options| options.feathering = false);
        // the strip's button stands left of help (872 to 904), settings and the mark: find it by its press
        let mut found = None;
        for x in (500..866).rev().step_by(6) {
            drive_on(&mut ui, &on, &click(x as f32, 16.0));
            if ui.panel_up() {
                found = Some(x);
                break;
            }
        }
        assert!(found.is_some(), "a press on the strip's button opens the list");
        assert_eq!(form(&ui).page, Page::Exports);
        assert_eq!(ui.exports_seen, [1], "the one done is seen");
        let panel = ui.panel.as_ref().unwrap().rect;
        // the rows, 6 under the head and 65 apart (74 the one running), their buttons at the right
        let button = |i: usize| (panel.right() - 20.0 - 10.0, panel.top() + HEAD + 2.0 + 6.0 + 9.0 + 15.0 + 5.0 + 13.0 + 65.0 * i as f32 + if i > 1 { 9.0 } else { 0.0 });
        let asked = |ui: &mut Ui, at: (f32, f32)| drive_on(ui, &on, &click(at.0, at.1));
        assert_eq!(asked(&mut ui, button(0)), vec![Action::Reveal(PathBuf::from("clip_1_review.mp4"))]);
        assert_eq!(asked(&mut ui, button(1)), vec![Action::CancelExport(2)]);
        assert_eq!(asked(&mut ui, button(2)), vec![Action::RemoveExport(3)]);
        assert_eq!(asked(&mut ui, (panel.right() - 20.0 - 10.0, panel.bottom() - FOOT / 2.0)), vec![Action::CancelAllExports]);
        // the strip up with the pointer on it, once it has faded in: its button's gray meter, and no accent
        ui.panel = None;
        let colors = |ui: &mut Ui| {
            ui.pointer_move(400.0, 16.0);
            let mut out = ui.run(&on);
            out.textures.clear();
            std::mem::take(&mut out.primitives).into_iter().filter_map(|p| if let egui::epaint::Primitive::Mesh(mesh) = p.primitive { Some(mesh) } else { None }).flat_map(|mesh| mesh.vertices).map(|v| v.color).collect::<Vec<Color32>>()
        };
        colors(&mut ui);
        std::thread::sleep(std::time::Duration::from_millis(250));
        let drawn = colors(&mut ui);
        assert!(drawn.contains(&FILL), "the meter's gray");
        assert!(!drawn.contains(&super::super::ACCENT), "the accent on the strip");
    }

    /// a row of the list says where it stands in plain words; amber is a fault in the source file alone
    #[test]
    fn a_failure_is_plain_words_and_amber_is_a_fault_in_the_file() {
        let row = |state| Row { id: 9, source: "a.mov".into(), preset: Preset::Review, to: "a_review.mp4".into(), engine: Engine::Gpu, state };
        let failed = list_row(&row(State::Failed { why: "the disk filled up at frame 118 of 150".into() }));
        assert_eq!((failed.0, failed.1), (("did not finish".to_string(), true), ("the disk filled up at frame 118 of 150".to_string(), DIM)));
        let damaged = list_row(&row(State::Damaged { why: "the file cannot be read from frame 131 on".into() }));
        assert_eq!(damaged.1, ("! the file cannot be read from frame 131 on".to_string(), AMBER));
        let running = list_row(&row(State::Running { frame: 93, of: 150, per_second: 48.0 }));
        assert_eq!(running.1 .0, "h.264 for review · 48 frames a second · about 0:01 left");
        assert_eq!(list_row(&row(State::Canceled { at: 93, of: 150 })).1 .0, "you stopped it at frame 93 of 150");
    }

    /// what the "to" line, the quality's words and the foot say, from a plan: what changes is bright, what the plan
    /// does not work out is left out, prores names its profile, and a refusal is the foot's words
    #[test]
    fn the_words_follow_the_plan() {
        let spec = fresh(Preset::Review, Some((11, 13)), &DEFAULTS);
        let plan = Plan { to: "wall_v012_review.mp4".into(), width: 1280, height: 720, rate: Some((60, 1)), frames: 3, codec: "h.264".into(), sound: "aac 256 kb/s".into(), engine: Engine::Gpu, encoder: "nvidia h.264".into(), bit_rate: Some(8_000_000), bytes: Some(3_000_000), refused: None };
        assert_eq!(to_facts(&source(), &plan), [("h.264".into(), false), ("1280 × 720".into(), true), ("60 fps".into(), false), ("aac 256 kb/s".into(), true), ("3 frames".into(), true)]);
        // a copy keeps the sound as it is: nothing changes there
        let copy = Plan { width: 1920, height: 1080, frames: 24, sound: "as the source".into(), ..plan.clone() };
        assert!(to_facts(&source(), &copy).iter().all(|(_, bright)| !bright), "{:?}", to_facts(&source(), &copy));
        assert_eq!(quality_words(&spec, Some(&plan)), "balanced · about 8 Mb/s · about 3 MB");
        assert_eq!(quality_words(&spec, Some(&Plan { bit_rate: Some(40_000_000), bytes: Some(1_310_000_000), ..plan.clone() })), "balanced · about 40 Mb/s · about 1.3 GB");
        assert_eq!(quality_words(&spec, Some(&Plan { bit_rate: None, bytes: None, ..plan.clone() })), "balanced");
        assert_eq!(quality_words(&fresh(Preset::ProRes, None, &DEFAULTS), Some(&Plan { codec: "prores 422 hq".into(), bit_rate: None, bytes: None, ..plan.clone() })), "prores 422 hq");
        assert_eq!(foot_words(&plan), ("a re-encode, on the gpu".to_string(), " · nvidia h.264".to_string()));
        assert_eq!(foot_words(&Plan { engine: Engine::Copy, encoder: String::new(), ..plan.clone() }), ("a copy".to_string(), String::new()));
        assert_eq!(foot_words(&Plan { refused: Some("this pc has no encoder for hevc".into()), ..plan.clone() }).0, "this pc has no encoder for hevc");
        // the button, and the foot while they are read, name what is exported by what it is (the owner, 2026-12-08)
        let four: Vec<PathBuf> = ["a", "b", "c", "d"].map(PathBuf::from).into();
        assert_eq!(button_words(&[], Kinds::default()), "export");
        assert_eq!(button_words(&four, Kinds([4, 0, 0, 0])), "export 4 videos");
        assert_eq!(button_words(&four[..3], Kinds([0, 0, 3, 0])), "export 3 images");
        assert_eq!(button_words(&four, Kinds([1, 1, 2, 0])), "export 1 video, 1 sequence and 2 images");
        assert_eq!(reading_words(&four[..1], Kinds([0, 0, 1, 0])), "reading the clip…");
        assert_eq!(reading_words(&four[..3], Kinds([0, 0, 3, 0])), "reading the images…");
        assert_eq!(reading_words(&four[..2], Kinds([1, 0, 1, 0])), "reading the video and image…");
    }

    /// the panel plans on its clip as the player read it: it asks for the clip up (`export_reads`), export is off until
    /// it is read, then on. with this pc's encoders the words are the real plan's: youtube's 12 Mb/s at 1080p 60 and
    /// 256 kb/s of sound for 0.4 s, nvidia's h.264 on the gpu. x opens on its own 512 MB, which is not "changed"
    #[test]
    fn the_panel_plans_on_its_clip_as_read() {
        let mut ui = Ui::new((1088, 612), 1.0, false, None, None);
        ui.open_export();
        let on = screen(model(), &[]);
        let mut out = ui.run(&on);
        out.textures.clear();
        assert_eq!(out.export_reads, [clip_file().to_path_buf()], "the clip up is wanted");
        let go = button(&ui);
        assert_eq!(drive_on(&mut ui, &on, &click(go.0, go.1)), vec![], "export is off while it is read");
        let pc = export::Encoders { working: ["h264_nvenc", "hevc_nvenc", "aac_mf", "prores_ks", "png"].map(String::from).to_vec() };
        ui.set_encoders(pc.clone());
        ui.set_export_read(vec![(source().path, Ok(source()))]);
        assert_eq!(drive_on(&mut ui, &on, &click(go.0, go.1)), vec![Action::Export(fresh(Preset::Review, None, &DEFAULTS), Vec::new())], "read, it exports");
        let youtube = fresh(Preset::YouTube, None, &DEFAULTS);
        let plan = export::plan(&youtube, &source(), &pc);
        assert_eq!(quality_words(&youtube, Some(&plan)), "balanced · about 12 Mb/s · about 0.6 MB");
        assert_eq!(foot_words(&plan), ("a re-encode, on the gpu".to_string(), " · nvidia h.264".to_string()));
        let x = fresh(Preset::X, None, &DEFAULTS);
        assert_eq!((x.fit_under, changed(&x)), (Some(512_000_000), false));
        assert!(changed(&Spec { fit_under: None, ..x }));
    }

    /// several videos picked: their words sum them, the bytes of all where each is worked out and a bit rate where they
    /// share one; the first that cannot be made refuses them, by its name
    #[test]
    fn several_videos_are_planned_together() {
        let pc = export::Encoders { working: ["h264_nvenc", "aac_mf"].map(String::from).to_vec() };
        let (a, b) = (Source { path: "D:/a.mov".into(), ..source() }, Source { path: "D:/b.mov".into(), frames: 48, ..source() });
        let youtube = fresh(Preset::YouTube, None, &DEFAULTS);
        let on = [a.path.clone(), b.path.clone()];
        let plans = [export::plan(&youtube, &a, &pc), export::plan(&youtube, &b, &pc)];
        let both = together(&on, &plans).unwrap();
        assert_eq!((both.bytes, both.bit_rate, both.refused.as_deref()), (Some(plans[0].bytes.unwrap() + plans[1].bytes.unwrap()), plans[0].bit_rate, None));
        let silent = Source { sound: false, ..b };
        let sound = fresh(Preset::SoundAlone, None, &DEFAULTS);
        let refused = together(&on, &[export::plan(&sound, &a, &pc), export::plan(&sound, &silent, &pc)]).unwrap();
        assert_eq!(refused.refused.as_deref(), Some("b.mov: the clip has no sound"));
        // the sound row is theirs to choose where one of them has sound, once all are read
        let quiet = Source { sound: false, ..a.clone() };
        assert_eq!(sound_of(&[&Ok(quiet.clone()), &Ok(silent.clone())]), Some(false));
        assert_eq!(sound_of(&[&Ok(quiet), &Ok(a)]), Some(true));
        assert_eq!(sound_of(&[&Ok(silent), &Err("unread".into())]), None);
        assert_eq!(sound_of(&[]), None);
    }

    /// a close the window held (`close_asked`) asks first while exports wait or run: stop them and close cancels them
    /// and closes, esc keeps them. no close is lost: one asked once none is left closes at once, and one asked while
    /// they run closes once the last has ended under the prompt, whose count follows the list
    #[test]
    fn a_close_with_exports_running_asks_first() {
        let mut ui = Ui::new((1088, 612), 1.0, false, None, None);
        let at = |exports: &'static [Row], close_asked| Screen { close_asked, ..screen(model(), exports) };
        let pass = [(5.0, 5.0, None)];
        assert_eq!(drive_on(&mut ui, &at(&[], true), &pass), vec![Action::Close], "none is left: it closes");
        assert!(ui.closing.is_none());
        // one done, one running and two waiting
        let rows = rows();
        assert_eq!(drive_on(&mut ui, &at(rows, true), &pass), vec![]);
        assert_eq!(ui.closing, Some(3));
        // the buttons at the prompt's foot, right of its middle: stop them and close at the right
        let middle = Pos2::new(544.0, 306.0);
        let foot = (middle.y + PROMPT_HIGH / 2.0).round() - 20.0 - 15.0;
        assert_eq!(drive_on(&mut ui, &at(rows, false), &click(middle.x + PROMPT / 2.0 - 20.0 - 20.0, foot)), vec![Action::CancelAllExports, Action::Close]);
        assert!(ui.closing.is_none());
        drive_on(&mut ui, &at(rows, true), &pass);
        assert!(ui.escape() && ui.closing.is_none(), "esc keeps them");
        drive_on(&mut ui, &at(rows, true), &pass);
        let running: &'static [Row] = Box::leak(rows[..2].to_vec().into_boxed_slice());
        drive_on(&mut ui, &at(running, false), &pass);
        assert_eq!(ui.closing, Some(1), "the count follows the list");
        let ended: &'static [Row] = Box::leak(rows.iter().map(|row| Row { state: State::Canceled { at: 0, of: 0 }, ..row.clone() }).collect::<Vec<_>>().into_boxed_slice());
        assert_eq!(drive_on(&mut ui, &at(ended, false), &pass), vec![Action::Close], "the last ended: the close goes on");
        assert!(ui.closing.is_none());
    }

    /// the prompt's words count what it asks of: one export is "it", several are "them"
    #[test]
    fn the_close_prompt_says_it_for_one_export() {
        assert_eq!([stop_words(1), stop_words(3)], ["stop it and close", "stop them and close"]);
    }
}
