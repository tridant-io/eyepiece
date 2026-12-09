//! the file browser: what an empty tab shows, and what O lays over a clip (the design's figs. 27 to 29). at the left
//! the places and volumes, then the path as finder-style columns, the folder shown in the main area with its videos
//! and sequences as cards, and at the right the selected card's metadata. folders are read from their listing alone,
//! off the drawing thread; on a network volume nothing more is read until asked (adr 0004).

mod jobs;
mod nav;

use super::icons::{self, Icon};
use super::{chip, cut_middle, font, icon_button, text_top, widgets, Lit, AMBER, DIM, FG, HOVER, ICON_BUTTON, LINE, MONO, MONO_MEDIUM, SANS, TIP_IN};
use crate::browse::{self, Entry, Group, Kind, Place, Sort, View, Volume, Widths};
use crate::event::{Key, Mods};
use crate::folder::{self, Clips};
use crate::media::meta::{Meta, Row, Tone};
use crate::preview::make::{self, Pictures, Want};
use crate::preview::mini::Shown;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Sense, StrokeKind, Vec2};
use jobs::Jobs;
use nav::{is_card, Listing, Nav};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---- the design's colors for the browser, beside the ones every control uses
const BACK: Color32 = Color32::from_rgb(0x0e, 0x0e, 0x0e);
/// the sidebar and the metadata column
const PANEL: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
/// a card with no picture, and the file type written on it
const PLAIN: Color32 = Color32::from_rgb(0x16, 0x16, 0x16);
const PLAIN_TEXT: Color32 = Color32::from_rgb(0x5f, 0x5f, 0x5f);
/// the row the keys act on, rgba(255,255,255,.2); a row selected on the way to it, .08, as a selected place is
const ROW_ON: Color32 = Color32::from_rgba_premultiplied(51, 51, 51, 51);
const PLACE_ON: Color32 = Color32::from_rgba_premultiplied(20, 20, 20, 20);
/// a card selected on the way to the one the keys act on
const CARD_PATH: Color32 = Color32::from_rgb(0x6d, 0x6d, 0x6d);
const ROW_TEXT: Color32 = Color32::from_rgb(0xc9, 0xc9, 0xc9);
/// a file that is not a video
const ROW_DIM: Color32 = Color32::from_rgb(0x6d, 0x6d, 0x6d);
/// the sidebar's section names and a folder's arrow
const GRAY: Color32 = Color32::from_rgb(0x77, 0x77, 0x77);
const FOLDER_EDGE: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x8a);
const FILE_EDGE: Color32 = Color32::from_rgb(0x66, 0x66, 0x66);
/// the "net" tag on a network volume
const TAG_EDGE: Color32 = Color32::from_rgb(0x55, 0x55, 0x55);
const TAG: Color32 = Color32::from_rgb(0x88, 0x88, 0x88);
/// the marks on a card, on rgba(0,0,0,.75)
const BADGE: Color32 = Color32::from_rgb(0xdd, 0xdd, 0xdd);
const BADGE_BACK: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 191);
/// the one filled button, open
const STRONG: Color32 = Color32::from_rgb(0xec, 0xec, 0xec);
const ON_STRONG: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);

// ---- the design's measurements (fig. 28)
/// how wide a card is, and stays whatever is selected: as many go across as fit, and they are narrower only where
/// the main area is narrower than one (the owner, 2026-12-06: "zero resize at all on any selection")
const CARD: f32 = 160.0;
/// a row of the sidebar and the columns: 12.5 type at 1.3, and 5 above and below
const ROW: f32 = 26.25;
const PATH_LINE: f32 = 36.0;
/// a card's name and its line under it: 11.5 and 10.5 type at 1.25
const NAME: f32 = 14.375;
const SPEC: f32 = 13.125;
/// a line of the metadata column: 11.5 type at 1.35
const META_LINE: f32 = 15.525;
/// the least across the words of a network folder's note are written
const NOTE_LEAST: f32 = 160.0;
/// what a notch of the wheel scrolls
const NOTCH: f32 = 3.0 * ROW;
/// how long the columns take to slide to where a step along the path puts them, in seconds (the owner's ask,
/// 2026-11-25: quick, eased, no jumps)
const SLIDE: f64 = 0.18;
/// how long the selection rests on a card before its file is read, in seconds
const REST: f64 = 0.15;
/// a read for the metadata column says it is under way only once it has taken this long: a quicker one shows nothing
/// on its way, so no word comes and goes as the selection moves
const SLOW: f64 = 0.5;
/// seconds the pointer rests on a sound file's card before it is heard: longer than a picture's, so a pointer crossing
/// the cards plays nothing
const HEAR_REST: f64 = 0.4;
/// while an answer is awaited, the browser looks again this often: nothing else wakes the window for it
const POLL: Duration = Duration::from_millis(40);
/// how many recent folders the sidebar keeps
const RECENT: usize = 5;
/// the right-click menu: one column of rows as the player's own right-click menu has them, wide enough for the
/// longest words beside the longest key
const MENU_WIDTH: f32 = 300.0;
const MENU_ROW: f32 = 24.0;
/// what is shown of a folder, as the view's list and the right-click menu name them, and its button draws it
const VIEWS: [(View, &str, Icon); 3] = [(View::Both, "list + gallery", Icon::ListAndCards), (View::Gallery, "gallery", Icon::Cards), (View::List, "list", Icon::List)];
/// a row of the lists that open under the address's buttons, and the rule between the sort's keys and its ways
const DROP_ROW: f32 = 26.0;
const DROP_RULE: f32 = 9.0;

/// what was chosen in the browser
pub enum Chosen {
    /// open this file, in the tab the browser is in. a sequence is opened by its first file
    Open(PathBuf),
    /// open this file in a new tab (true) or in the tab the browser is in, whatever the settings say
    OpenIn(PathBuf, bool),
    /// show this file in the system's own file browser
    Reveal(PathBuf),
    /// play this folder
    PlayFolder(PathBuf),
    /// play this folder with its subfolders: the clips their walk found, or why it found none
    PlayTree(PathBuf, Result<Clips, String>),
    /// play these files of one folder, one after another
    PlayFiles(Vec<PathBuf>),
    /// the export panel, on these videos
    Export(Vec<PathBuf>),
    /// back to the clip under the browser
    Back,
}

pub struct Browser {
    /// where it starts, the folders it last opened files from, and the maker of its cards' pictures: held until it
    /// is first shown, so a launch with a file reads no folder
    start: Option<PathBuf>,
    recent: Vec<PathBuf>,
    pictures: Option<Pictures>,
    view: View,
    sort: Sort,
    widths: Widths,
    state: Option<State>,
}

impl Browser {
    /// starts in `folder`; with none, in the first of the system's places (downloads). without `pictures` the
    /// cards stay plain.
    pub fn new(folder: Option<PathBuf>, pictures: Option<Pictures>) -> Browser {
        Browser { start: folder, recent: Vec::new(), pictures, view: View::Both, sort: Sort::default(), widths: Widths::default(), state: None }
    }

    /// the folders it last opened files from, the newest first: kept between runs.
    pub fn recent(&self) -> &[PathBuf] {
        self.state.as_ref().map_or(&self.recent, |state| &state.recent)
    }

    pub fn set_recent(&mut self, recent: Vec<PathBuf>) {
        match &mut self.state {
            Some(state) => state.recent = recent,
            None => self.recent = recent,
        }
    }

    /// the browser is not on screen: no pictures are wanted, nothing is heard, its menu goes, and a walk on its way
    /// is dropped.
    pub fn away(&mut self) {
        if let Some(state) = &mut self.state {
            state.want(Vec::new());
            (state.heard, state.hear_rest) = (None, None);
            (state.mini_on, state.mini_click) = (None, false);
            state.menu = None;
            state.walks.keep_only(|_| false);
        }
    }

    /// the sound file whose card the pointer rests on, to be heard from how far across the card it is (0 to 1)
    pub fn heard(&self) -> Option<(&Path, f32)> {
        self.state.as_ref()?.heard.as_ref().map(|(path, at)| (path.as_path(), *at))
    }

    /// how long the file being heard is, in seconds, once the player knows
    pub fn set_heard_length(&mut self, length: Option<(PathBuf, f64)>) {
        if let Some(state) = &mut self.state {
            state.heard_length = length;
        }
    }

    /// the file whose picture the metadata column shows and could play, as last drawn
    pub fn mini_on(&self) -> Option<&Path> {
        self.state.as_ref()?.mini_on.as_deref()
    }

    /// a click on that picture since the last look
    pub fn take_mini_click(&mut self) -> bool {
        self.state.as_mut().is_some_and(|state| std::mem::take(&mut state.mini_click))
    }

    /// what the mini player plays now, and its newest picture. another file, or none, lets the last one's picture go
    pub fn set_mini(&mut self, shown: Option<Shown>, picture: Option<((u32, u32), Vec<u8>)>) {
        let Some(state) = &mut self.state else { return };
        if shown.as_ref().map(|s| &s.path) != state.mini.as_ref().map(|s| &s.path) {
            (state.mini_picture, state.mini_pixels) = (None, None);
        }
        if picture.is_some() {
            state.mini_pixels = picture;
        }
        state.mini = shown;
    }

    /// a folder is being walked for its subfolders' clips, to play them.
    pub fn walking(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.walks.busy())
    }

    /// what these files are, as the listing has them; before there is one, by their names
    pub fn kinds_of(&self, files: &[PathBuf]) -> Kinds {
        match &self.state {
            Some(state) => state.kinds_of(files),
            None => Kinds(files.iter().filter_map(|file| named_kind(file)).fold([0; 4], |mut counts, kind| {
                counts[kind] += 1;
                counts
            })),
        }
    }

    /// what control + E exports here: of the files picked together, in name order, else of the one selected, what
    /// export takes
    pub fn export_files(&self) -> Vec<PathBuf> {
        self.state.as_ref().map_or_else(Vec::new, State::export_files)
    }

    /// what the listing says these files take together, when it says it for every one of them. nothing is read
    pub fn listed_sizes(&self, files: &[PathBuf]) -> Option<u64> {
        let state = self.state.as_ref()?;
        let size = |file: &PathBuf| state.nav.entries(file.parent()?).iter().find(|e| &e.path == file)?.size;
        files.iter().map(size).sum::<Option<u64>>().filter(|_| !files.is_empty())
    }

    /// whether each of these files may be read now for the export panel's plan (`State::may_read`)
    pub fn may_read(&self, files: &[PathBuf]) -> bool {
        self.state.as_ref().is_some_and(|state| state.may_read(files))
    }

    /// the folder the main area shows: kept between runs.
    pub fn folder(&self) -> &Path {
        match &self.state {
            Some(state) => &state.nav.main().folder,
            None => self.start.as_deref().unwrap_or(Path::new("")),
        }
    }

    fn state(&mut self) -> &mut State {
        let (start, recent, pictures, view, sort, widths) = (&mut self.start, &mut self.recent, &mut self.pictures, self.view, self.sort, self.widths);
        self.state.get_or_insert_with(|| {
            let mut state = State::new(start.take(), std::mem::take(recent), pictures.take());
            (state.nav.view, state.sort, state.widths) = (view, sort, widths);
            state
        })
    }

    pub fn key(&mut self, key: Key, mods: Mods) {
        let state = self.state();
        state.take_answers();
        // the keys act in the columns where the path ends: scrolled back up it, they come back there
        state.bring = Some(Bring::End);
        // a key puts the right-click menu and the address's lists away, and esc does nothing more
        if (state.menu.take().is_some() | state.dropdown.take().is_some()) && key == Key::Escape {
            return;
        }
        // control + shift + enter plays the folder shown with its subfolders
        if key == Key::Enter && mods.shift && mods.ctrl {
            let shown = state.nav.main().folder.clone();
            return state.click(Click::PlayTree(shown));
        }
        // enter opens the videos picked together; any other key lets them go
        if key == Key::Enter && !mods.shift && state.picked.len() > 1 {
            return state.click(Click::OpenPicked);
        }
        state.picked.clear();
        if let Some(chosen) = state.nav.key(key, mods, state.per_row) {
            state.choose(chosen);
        }
    }

    /// shift, and control (the mac's command), as they were held with the last pointer press.
    pub fn set_held(&mut self, shift: bool, more: bool) {
        if let Some(state) = &mut self.state {
            state.held = (shift, more);
        }
    }

    /// the folder shown is listed and holds no video or still: a screenshot may be written there, never beside media.
    /// its own entries say so, whatever folders are picked in it.
    pub fn clear_of_media(&self) -> bool {
        self.state.as_ref().is_some_and(|state| matches!(state.nav.listings.get(&state.nav.main().folder), Some(Ok(entries)) if !entries.iter().any(is_card)))
    }

    /// how wide its parts are: kept between runs.
    pub fn widths(&self) -> Widths {
        self.state.as_ref().map_or(self.widths, |state| state.widths)
    }

    pub fn set_widths(&mut self, widths: Widths) {
        self.widths = widths.kept();
        if let Some(state) = &mut self.state {
            state.widths = widths.kept();
        }
    }

    /// the pointer is on an edge that resizes a part, or is dragging one: the window shows the pointer for that.
    pub fn over_edge(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.over_edge)
    }

    /// what is shown of a folder: kept between runs.
    pub fn view(&self) -> View {
        self.state.as_ref().map_or(self.view, |state| state.nav.view)
    }

    pub fn set_view(&mut self, view: View) {
        self.view = view;
        if let Some(state) = &mut self.state {
            state.nav.view = view;
        }
    }

    /// how a folder's entries are ordered: kept between runs.
    pub fn sort(&self) -> Sort {
        self.state.as_ref().map_or(self.sort, |state| state.sort)
    }

    pub fn set_sort(&mut self, sort: Sort) {
        self.sort = sort;
        if let Some(state) = &mut self.state {
            state.sort = sort;
            state.resort();
        }
    }

    /// back (-1) or forward (1) along the folders the browser has shown.
    pub fn retrace(&mut self, by: isize) {
        self.state().click(Click::Retrace(by));
    }

    /// goes to `folder`, as a place in the sidebar is gone to: never opened, whatever the folder is called (one named
    /// `plates.exr` too).
    pub fn go(&mut self, folder: &Path) {
        self.state().click(Click::Place(folder.to_path_buf()));
    }

    /// goes to `file`'s folder with the file selected in it, as a press on its row selects it: a tab's "show in browser".
    pub fn show(&mut self, file: &Path) {
        let Some(folder) = file.parent() else { return };
        let state = self.state();
        // as a place in the sidebar is gone to: never opened, whatever the folder is called
        state.click(Click::Place(folder.to_path_buf()));
        let at = state.nav.path.len() - 1;
        state.click(Click::Row(at, file.to_path_buf(), false));
    }

    /// reads the folders on screen again.
    pub fn refresh(&mut self) {
        self.state().click(Click::Refresh);
    }

    /// makes the address a field to type into (control + L, as in the system's file browser and a web browser).
    pub fn edit_address(&mut self) {
        self.state().click(Click::Address);
    }

    /// a typed character: letters select by name.
    pub fn char(&mut self, c: char) {
        let state = self.state();
        state.take_answers();
        state.bring = Some(Bring::End);
        state.nav.char(c, Instant::now());
    }

    /// the wheel, in notches (away from the user is positive). it scrolls what is under the pointer.
    pub fn wheel(&mut self, notches: i32) {
        self.state().wheel += notches;
    }

    /// draws the browser over `area`. returns what was chosen, by key or by pointer. `new_tab`: the settings open a
    /// file from here in a tab of its own, so the right-click menu offers this tab as the other place. `stills`: they
    /// play a folder's lone stills with its clips.
    pub fn draw(&mut self, ui: &mut egui::Ui, area: Rect, new_tab: bool, stills: bool) -> Option<Chosen> {
        let state = self.state();
        (state.new_tab, state.stills) = (new_tab, stills);
        state.draw(ui, area)
    }
}

struct State {
    nav: Nav,
    /// the sidebar: the places, the folders pinned in explorer and the volumes, each with the kind of volume it is on;
    /// their paths, where the columns start; and the recent folders, which are no place to start at
    places: Vec<(Place, Volume)>,
    roots: Vec<PathBuf>,
    recent: Vec<PathBuf>,
    /// the folders pinned in explorer, read off the drawing thread
    pins: Jobs<Vec<Place>>,
    lists: Jobs<Listing>,
    metas: Jobs<Result<Meta, String>>,
    /// listings read before the browser was last away: shown while they are read again
    stale: HashSet<PathBuf>,
    /// the metadata read: the selected card's, and that of the files asked about
    read: HashMap<PathBuf, Result<Meta, String>>,
    /// the files whose metadata was asked for, or that were opened from here: on a network volume, read
    asked: HashSet<PathBuf>,
    /// the folders whose previews were asked for: on a network volume, their cards get pictures
    previews: HashSet<PathBuf>,
    /// the unread file the selection is on, and since when
    resting: Option<(PathBuf, f64)>,
    /// the file being read for the metadata column, and since when
    reading: Option<(PathBuf, f64)>,
    /// a file whose facts are shown and are to be read again (f5): they stay up until the new ones are in
    again: Option<PathBuf>,
    /// the maker of the cards' pictures, and what it was last asked for
    pictures: Option<Pictures>,
    wanted: Vec<Want>,
    /// the pictures of the cards in the folder shown, as far as they have come
    cards: HashMap<PathBuf, Card>,
    /// the card the pointer is on, and since when: resting there asks for all of its previews
    hover: Option<(PathBuf, f64)>,
    /// the sound file's card the pointer is on, and since when: resting there, it is heard
    hear_rest: Option<(PathBuf, f64)>,
    /// the sound file to hear, from how far across its card the pointer is (0 to 1)
    heard: Option<(PathBuf, f32)>,
    /// the length in seconds of the sound file being heard, for its card to say where the pointer is in it
    heard_length: Option<(PathBuf, f64)>,
    /// the file in the metadata column whose picture could play, as last drawn, and a click on that picture since the
    /// player last looked; what the mini player plays, and its picture, with the newest pixels not yet in it
    mini_on: Option<PathBuf>,
    mini_click: bool,
    mini: Option<Shown>,
    mini_picture: Option<egui::TextureHandle>,
    mini_pixels: Option<((u32, u32), Vec<u8>)>,
    /// wheel notches not yet applied; how far the sidebar, the grid and the metadata column are scrolled, and how
    /// tall the sidebar's and the metadata column's contents were when last drawn
    wheel: i32,
    /// how far along the path the columns are scrolled, in px (the owner's ask, 2026-11-25), and what the last thing
    /// done asks of that; what the last pass laid out, and the slide to it: how far from it the columns' scroll,
    /// what is seen of them and the metadata column's width were when it began, and when that was; and where on the
    /// bar's thumb a drag of it took hold
    columns_at: f32,
    bring: Option<Bring>,
    /// when the columns are due to slide along and fill the room a press back up the path left
    fill: Option<f64>,
    laid: Option<Laid>,
    slide: ([f32; 3], f64),
    /// how wide the main area is once a slide is done (`Layout::rest`)
    main_wide: f32,
    bar_grab: Option<f32>,
    side_scroll: f32,
    side_height: f32,
    grid_scroll: f32,
    meta_scroll: f32,
    meta_height: f32,
    /// the folders the grid was last drawn for, and the card last brought into view in it
    grid_of: Vec<PathBuf>,
    revealed: Option<PathBuf>,
    /// cards across the grid when it was last drawn: up and down move by it
    per_row: usize,
    /// what a double click asks for, should the next press make one: the last press's, as that press may have moved
    /// what is under the pointer (a selected card brings in the metadata column)
    twice: Option<Click>,
    chosen: Option<Chosen>,
    /// the address while it is a field being typed into, and that it has just become one
    address: Option<String>,
    address_fresh: bool,
    address_at: f64,
    /// the list open under one of the address's buttons; how the folders' entries are ordered; and the button the
    /// pointer rests on for its tooltip, and since when
    dropdown: Option<Dropdown>,
    sort: Sort,
    tip: Option<(egui::Id, f64)>,
    /// the folder last listed in the main area holds videos to play one after another: open folder is a button
    plays: bool,
    /// the videos picked together with shift or control, when there are more than the one selected (the folders
    /// picked together are the path's own, `Nav::together`); and the video or folder last pressed, which a run
    /// picked with shift starts from
    picked: Vec<PathBuf>,
    anchor: Option<PathBuf>,
    /// shift and control, as held with the last pointer press
    held: (bool, bool),
    /// how wide the parts are, and whether the pointer is on an edge that resizes one
    widths: Widths,
    over_edge: bool,
    /// the pass it was last drawn in
    drawn: u64,
    /// a folder being walked for its subfolders' clips, to play them: one at a time. a network folder's walk is kept
    /// while the player's ask about it stands: asked for again then, it plays what was counted, with no second walk
    walks: Jobs<Result<Clips, String>>,
    walked: Option<(PathBuf, Clips, Instant)>,
    /// the right-click menu: what it is on and where it was asked for; and where it was last drawn
    menu: Option<(On, Pos2)>,
    menu_rect: Rect,
    /// a path the menu copied, for the clipboard
    copied: Option<String>,
    /// the settings open a file from here in a tab of its own; and play a folder's lone stills with its clips
    new_tab: bool,
    stills: bool,
}

/// what the right-click menu is on
#[derive(Clone, Debug, PartialEq)]
enum On {
    /// a file: a video's card, or a file's row in a column
    File(PathBuf),
    /// a folder's row in a column
    Folder(PathBuf),
    /// the main area away from its cards: the folder it shows
    Shown(PathBuf),
}

/// the lists that open under the address's buttons at its right
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dropdown {
    View,
    Sort,
}

/// a row of the right-click menu: its words, its key where it has one, what it does, and for a view whether it is the
/// one shown
type MenuRow = (&'static str, &'static str, Click, Option<bool>);

/// a press in the browser: what it asks for, done once everything is drawn, and what a double click on the same thing
/// asks for
type Press = (Click, Option<Click>);

#[derive(Clone)]
enum Click {
    Place(PathBuf),
    /// an entry of the drawn column at this place on the path; true for a folder
    Row(usize, PathBuf, bool),
    Enter,
    Card(PathBuf),
    Open(PathBuf),
    /// in a new tab (true) or in this one, whatever the settings say
    OpenIn(PathBuf, bool),
    Reveal(PathBuf),
    PlayFolder(PathBuf),
    /// this folder with its subfolders: they are walked first
    PlayTree(PathBuf),
    Read(PathBuf),
    /// this path to the clipboard
    Copy(PathBuf),
    /// the right-click menu opens on this, at this place
    Menu(On, Pos2),
    /// the previews of this folder
    Previews(PathBuf),
    /// the address becomes a field to type into; and what was typed there, entered
    Address,
    Go(PathBuf),
    /// back (-1) or forward (1) along the folders shown; and the folders on screen read again
    Retrace(isize),
    Refresh,
    /// a list under the address's buttons opens or closes; and a view or a sort is chosen in it
    Dropdown(Dropdown),
    View(View),
    Sort(Sort),
    /// a video pressed with control held (one more picked, or one less) or with shift (true: a run of them), in a row
    /// or a card, which the keys then act in; and the videos picked, opened together
    Pick(PathBuf, bool, nav::Focus),
    OpenPicked,
    /// the export panel on these videos
    Export(Vec<PathBuf>),
    /// a folder of the drawn column at this place pressed with control held, or with shift (true)
    PickFolder(usize, PathBuf, bool),
}

/// what the last thing done asks of the columns' scroll. with nothing asked, columns at the path's end stay at it
#[derive(Clone, Copy)]
enum Bring {
    /// a key, the address, a place: to the path's end, with the column the keys act in in view
    End,
    /// a press on a row or a card: on as far as shows the path's end and not back, so what was pressed stays under
    /// the pointer. room it leaves at the right is filled a moment later, once it cannot be a double click's first
    On,
    /// a press with shift or control, which picks, or a right click on a file: as `On`, and the columns stay there,
    /// for the presses to come and under the menu
    Picked,
    /// a right click on a folder: nowhere, whatever becomes of the path (the owner's word, 2026-11-25)
    Stay,
}

/// what a pass laid out, for the next to tell what has changed since and how
struct Laid {
    area: Rect,
    widths: Widths,
    /// how wide the path's columns are together, and the scroll that shows the path's end
    all: f32,
    end: f32,
    /// where the columns' scroll, what is seen of them and the metadata column's width were headed
    to: [f32; 3],
}

/// where the parts go: the sidebar, the address across the top of the rest, and under it the columns, scrolled
/// along the path, the main area, the metadata column
struct Layout {
    side: Rect,
    address: Rect,
    /// what is seen of the columns, and every column on the path where it stands, in view or not
    seen: Rect,
    columns: Vec<Rect>,
    main: Rect,
    meta: Option<Rect>,
    /// how wide the main area and the metadata column are once a slide is done: what is in them is laid out at that,
    /// and only their edges slide, so nothing in them changes size on the way
    rest: (f32, f32),
}

impl Layout {
    /// `shown` columns on the path, scrolled `at[0]` along it with `at[1]` across of them in view, beside a metadata
    /// column `at[2]` wide, 0 for none. in whole px: a slide passes through all the places between.
    fn new(area: Rect, shown: usize, widths: Widths, at: [f32; 3]) -> Layout {
        let [scroll, seen, meta] = at.map(f32::round);
        let (left, top) = (area.left() + widths.side, area.top() + PATH_LINE);
        let span = |from: f32, to: f32| Rect::from_min_max(Pos2::new(from, top), Pos2::new(to.max(from), area.bottom()));
        let mut x = left - scroll;
        let columns = (0..shown)
            .map(|depth| {
                x += widths.column(depth);
                span(x - widths.column(depth), x)
            })
            .collect();
        Layout {
            side: Rect::from_min_max(area.min, Pos2::new(left, area.bottom())),
            address: Rect::from_min_max(Pos2::new(left, area.top()), Pos2::new(area.right(), top)),
            seen: span(left, left + seen),
            columns,
            main: span(left + seen, area.right() - meta),
            meta: (meta > 0.0).then(|| span(area.right() - meta, area.right())),
            rest: ((area.right() - meta - left - seen).max(0.0), meta),
        }
    }

    /// the first column any of which is in view
    fn first(&self) -> usize {
        self.columns.iter().position(|column| column.right() > self.seen.left()).unwrap_or(0)
    }
}

/// how the columns, the main area and the metadata column share `wide`, what the sidebar leaves of the window: the
/// most the columns have, and the metadata column's width, 0 with no card selected (`card`) or no room for it.
/// the metadata column has its own width where that leaves the path's last two columns and the least of a main
/// area, less where it does not, and is not shown under its own least. the main area keeps its own width and gives
/// of it for those two columns: a path deeper than fits never shows one column alone (the owner's word, 2026-11-25).
fn shares(wide: f32, columns: &[f32], card: bool, view: View, widths: Widths) -> (f32, f32) {
    // with the column alone showing there is no main area
    let (least, kept) = if view == View::List { (0.0, 0.0) } else { (browse::MAIN_LEAST, widths.main) };
    let last = columns.last().copied().unwrap_or(0.0);
    let two: f32 = columns.iter().rev().take(2).sum();
    let meta = if card && wide - least - last >= browse::META_LEAST { widths.meta.min(wide - least - two).max(browse::META_LEAST) } else { 0.0 };
    ((wide - meta - kept).max(two).min(wide - meta - least).max(0.0), meta)
}

/// the bar under the columns while some of the path is out of view, drawn as the design's settings page draws its
/// scrollbar (docs/design/settings.html): its track along what is seen of the columns, 3 in from its edges and foot,
/// 4 high, and its thumb, as much of the track as is seen of the path, where that is on it
fn column_bar(layout: &Layout) -> Option<(Rect, Rect)> {
    let (first, last, seen) = (layout.columns.first()?, layout.columns.last()?, layout.seen);
    let all = last.right() - first.left();
    if seen.width() + 0.5 >= all {
        return None;
    }
    let track = Rect::from_min_max(Pos2::new(seen.left() + 3.0, seen.bottom() - 3.0 - 4.0), Pos2::new(seen.right() - 3.0, seen.bottom() - 3.0));
    let at = |x: f32| track.left() + track.width() * (x - first.left()) / all;
    Some((track, Rect::from_min_max(Pos2::new(at(seen.left()), track.top()), Pos2::new(at(seen.right()), track.bottom()))))
}

/// a card's pictures: the frame each is of, in order
struct Card {
    /// the file's size and time when they were asked for: a changed file starts over
    stamp: (u64, SystemTime),
    clip_frames: usize,
    pictures: Vec<(usize, egui::TextureHandle)>,
    /// the poster has been answered for, and all of the previews: they are here, or not to be had
    poster: bool,
    all: bool,
    /// the file has sound beside its picture, which the card marks: known once a picture of it has come
    sound: bool,
}

impl Card {
    /// the picture to show: the one nearest the place in the clip the pointer scrubs to (0 to 1), else the poster.
    fn shown(&self, scrub: Option<f32>) -> Option<&(usize, egui::TextureHandle)> {
        let wanted = match scrub {
            Some(at) => (at * self.clip_frames.saturating_sub(1) as f32).round() as usize,
            None => make::poster(self.clip_frames),
        };
        self.pictures.iter().min_by_key(|(frame, _)| frame.abs_diff(wanted))
    }
}

/// what the folder listing says of a file, which names its pictures
fn stamp(entry: &Entry) -> (u64, SystemTime) {
    (entry.size.unwrap_or(0), entry.modified.unwrap_or(UNIX_EPOCH))
}

impl State {
    fn new(start: Option<PathBuf>, recent: Vec<PathBuf>, pictures: Option<Pictures>) -> State {
        let places = browse::places();
        let folder = start.or_else(|| places.first().map(|p| p.path.clone())).unwrap_or_default();
        let roots: Vec<PathBuf> = places.iter().map(|p| p.path.clone()).collect();
        let mut pins = Jobs::new();
        pins.ask(PathBuf::new(), |_| browse::pinned());
        State {
            nav: Nav::new(&folder, &roots),
            places: places
                .into_iter()
                .map(|place| {
                    let volume = browse::volume_of(&place.path);
                    (place, volume)
                })
                .collect(),
            roots,
            recent,
            pins,
            lists: Jobs::new(),
            metas: Jobs::new(),
            stale: HashSet::new(),
            read: HashMap::new(),
            asked: HashSet::new(),
            previews: HashSet::new(),
            resting: None,
            reading: None,
            again: None,
            pictures,
            wanted: Vec::new(),
            cards: HashMap::new(),
            hover: None,
            hear_rest: None,
            heard: None,
            heard_length: None,
            mini_on: None,
            mini_click: false,
            mini: None,
            mini_picture: None,
            mini_pixels: None,
            wheel: 0,
            columns_at: 0.0,
            bring: Some(Bring::End),
            fill: None,
            laid: None,
            main_wide: 0.0,
            slide: ([0.0; 3], f64::NEG_INFINITY),
            bar_grab: None,
            side_scroll: 0.0,
            side_height: 0.0,
            grid_scroll: 0.0,
            meta_scroll: 0.0,
            meta_height: 0.0,
            grid_of: Vec::new(),
            revealed: None,
            per_row: 1,
            twice: None,
            chosen: None,
            address: None,
            address_fresh: false,
            address_at: 0.0,
            dropdown: None,
            sort: Sort::default(),
            tip: None,
            plays: false,
            picked: Vec::new(),
            anchor: None,
            held: (false, false),
            widths: Widths::default(),
            over_edge: false,
            drawn: 0,
            walks: Jobs::new(),
            walked: None,
            menu: None,
            menu_rect: Rect::NOTHING,
            copied: None,
            new_tab: false,
            stills: false,
        }
    }

    /// what the host is asked for. a file opened from here counts as asked about, and the folder a file is opened or
    /// played from becomes the newest recent one.
    fn choose(&mut self, chosen: Chosen) {
        // with folders picked together in it, the folder shown plays what the main area shows of them
        let chosen = match chosen {
            Chosen::PlayFolder(folder) if self.nav.shown_in_main().len() > 1 && folder == self.nav.main().folder => {
                let clips = self.picked_clips(&folder);
                Chosen::PlayTree(folder, Ok(clips))
            }
            // played from a sound file, the folder shown plays its sound files, in name order as a played folder
            // plays. from a video, or from the folder itself, it plays its videos (`folder::listed`), or its sound
            // files where it has no video
            Chosen::PlayFolder(folder) if folder == self.nav.main().folder && self.nav.card().is_some_and(|card| browse::is_sound(&card.name)) => {
                let (mut items, left_out) = folder::sounds(self.nav.entries(&folder));
                items.sort_by(|a, b| browse::natural_cmp(&browse::name_of(a), &browse::name_of(b)));
                Chosen::PlayTree(folder, Ok(Clips { items, left_out, deep: false, cut: false, stills: false }))
            }
            chosen => chosen,
        };
        match &chosen {
            Chosen::Open(file) | Chosen::OpenIn(file, _) => {
                self.asked.insert(file.clone());
                if let Some(folder) = file.parent() {
                    self.remember(folder.to_path_buf());
                }
            }
            Chosen::PlayFolder(folder) | Chosen::PlayTree(folder, _) => self.remember(folder.clone()),
            Chosen::PlayFiles(files) => {
                self.asked.extend(files.iter().cloned());
                if let Some(folder) = files.first().and_then(|file| file.parent()) {
                    self.remember(folder.to_path_buf());
                }
            }
            // the panel reads nothing: an export is asked for with its own button
            Chosen::Reveal(_) | Chosen::Export(_) | Chosen::Back => {}
        }
        // a walk on its way is dropped for anything else asked for: it would play after the user had moved on
        if !matches!(chosen, Chosen::PlayTree(..) | Chosen::Reveal(_)) {
            self.walks.keep_only(|_| false);
        }
        self.chosen = Some(chosen);
    }

    /// what the folders picked together play, as one played folder of the folder they are in: folder after folder
    /// and each folder's videos in name order, as a played folder plays, whatever the browser sorts by. from their
    /// listings alone. on a network volume the player asks before it plays: what it counted is kept while that ask
    /// stands, as a walk's is, and plays when asked for again, whatever is picked by then.
    fn picked_clips(&mut self, of: &Path) -> Clips {
        if let Some((_, counted, _)) = self.walked.take().filter(|(kept, clips, at)| kept == of && !clips.deep && at.elapsed() < folder::ASKED_FOR) {
            return counted;
        }
        let mut folders = self.nav.shown_in_main().to_vec();
        let by_name = |a: &PathBuf, b: &PathBuf| browse::natural_cmp(&browse::name_of(a), &browse::name_of(b));
        folders.sort_by(by_name);
        // their videos, or their sound files where none of them has a video
        let gather = |sounds: bool| {
            // not `deep`: the player's ask then names play folder, which is what is there to press again, and a walk
            // of the folder kept from before is told from these
            let mut clips = Clips { items: Vec::new(), left_out: 0, deep: false, cut: false, stills: self.stills };
            for folder in &folders {
                let (mut items, away) = if sounds { folder::sounds(self.nav.entries(folder)) } else { folder::items(self.nav.entries(folder), self.stills) };
                items.sort_by(by_name);
                clips.items.extend(items);
                clips.left_out += away;
            }
            clips
        };
        let mut clips = gather(false);
        if clips.items.is_empty() {
            let heard = gather(true);
            if !heard.items.is_empty() {
                clips = heard;
            }
        }
        if self.nav.volume == Volume::Network {
            self.walked = Some((of.to_path_buf(), clips.clone(), Instant::now()));
        }
        clips
    }

    /// the videos picked together in name order, as a played folder plays, whatever order they were picked in or the
    /// browser sorts them in
    fn picked_in_order(&self) -> Vec<PathBuf> {
        let mut picked: Vec<&Entry> = self.nav.cards().filter(|e| self.picked.contains(&e.path)).collect();
        picked.sort_by(|a, b| browse::natural_cmp(&a.name, &b.name));
        picked.into_iter().map(|e| e.path.clone()).collect()
    }

    /// whether each of these files may be read now for the export panel's plan: as its metadata may, on a local volume
    /// with its data on the disk, or where it was asked for (adr 0004). one not listed is not read
    fn may_read(&self, files: &[PathBuf]) -> bool {
        let reads = |file: &PathBuf| self.nav.entries(file.parent()?).iter().find(|e| &e.path == file).map(|entry| nav::reads_metadata(self.nav.volume, entry, self.asked.contains(file)));
        files.iter().all(|file| reads(file) == Some(true))
    }

    /// what these files are, as the listing has them; one it does not list, by its name
    fn kinds_of(&self, files: &[PathBuf]) -> Kinds {
        let mut kinds = Kinds::default();
        for kind in files.iter().filter_map(|file| self.kind_of_file(file)) {
            kinds.0[kind] += 1;
        }
        kinds
    }

    /// which of `KINDS` a file is, as the listing has it; one it does not list, by its name (`named_kind`)
    fn kind_of_file(&self, file: &Path) -> Option<usize> {
        let listed = file.parent().and_then(|folder| self.nav.entries(folder).iter().find(|e| e.path == file));
        listed.map_or_else(|| named_kind(file), kind_of)
    }

    /// what a row of the right-click menu says: play names what is picked by what it is, and export, of several, what
    /// it exports and how many, never "picked" (the owner, 2026-11-27): "export 4 videos", "export 1 video and 2 images"
    fn said(&self, row: &MenuRow) -> String {
        match &row.2 {
            Click::OpenPicked => format!("play the picked {}", self.kinds_of(&self.picked).named()),
            Click::Export(files) if files.len() > 1 => format!("export {}", self.kinds_of(files).counted()),
            _ => row.0.to_string(),
        }
    }

    /// what export takes of these files: videos, sequences and images. a sound file has no picture, and an svg is a
    /// drawing, which export does not take yet (`clip::for_export`)
    fn exportable(&self, files: Vec<PathBuf>) -> Vec<PathBuf> {
        files.into_iter().filter(|file| matches!(self.kind_of_file(file), Some(0..=2)) && !crate::media::svg::is_svg(&file.to_string_lossy())).collect()
    }

    /// what control + E, the export button under the metadata and the menu's export export: of the files picked
    /// together, else of the one selected, what export takes
    fn export_files(&self) -> Vec<PathBuf> {
        self.exportable(if self.picked.len() > 1 { self.picked_in_order() } else { self.nav.card().map(|card| vec![card.path.clone()]).unwrap_or_default() })
    }

    /// a folder files were opened from, first among the recent ones. a place of the sidebar is there already
    fn remember(&mut self, folder: PathBuf) {
        if self.roots.contains(&folder) {
            return;
        }
        self.recent.retain(|f| *f != folder);
        self.recent.insert(0, folder);
        self.recent.truncate(RECENT);
    }

    /// tells the maker what is wanted now, when that has changed.
    fn want(&mut self, wants: Vec<Want>) {
        if let Some(pictures) = self.pictures.as_ref().filter(|_| wants != self.wanted) {
            pictures.want(wants.clone());
            self.wanted = wants;
        }
    }

    /// takes in the pictures that have come.
    fn take_pictures(&mut self, ctx: &egui::Context) {
        while let Some(got) = self.pictures.as_ref().and_then(Pictures::take) {
            let stamp = (got.want.size, got.want.modified);
            let card = self.cards.entry(got.want.path.clone()).or_insert_with(|| Card { stamp, clip_frames: 0, pictures: Vec::new(), poster: false, all: false, sound: false });
            if card.stamp != stamp {
                *card = Card { stamp, clip_frames: 0, pictures: Vec::new(), poster: false, all: false, sound: false };
            }
            for (frame, pixels) in got.pictures {
                card.clip_frames = got.clip_frames;
                let image = egui::ColorImage::from_rgb([got.width as usize, got.height as usize], &pixels);
                let texture = ctx.load_texture(format!("card {} {frame}", got.want.path.display()), image, egui::TextureOptions::LINEAR);
                match card.pictures.binary_search_by_key(&frame, |(of, _)| *of) {
                    Ok(at) => card.pictures[at].1 = texture,
                    Err(at) => card.pictures.insert(at, (frame, texture)),
                }
            }
            card.sound |= got.sound;
            card.poster |= got.done;
            card.all |= got.done && got.want.all;
        }
    }

    /// the folders pinned in explorer join the sidebar after the places, but for the places themselves, which explorer
    /// pins on its own, and the drives.
    fn pin(&mut self, pinned: Vec<Place>) {
        let pinned: Vec<Place> = pinned.into_iter().filter(|p| !self.roots.contains(&p.path)).collect();
        self.roots.extend(pinned.iter().map(|p| p.path.clone()));
        self.places.extend(pinned.into_iter().map(|place| {
            let volume = browse::volume_of(&place.path);
            (place, volume)
        }));
        self.places.sort_by_key(|(place, _)| place.group);
    }

    fn take_answers(&mut self) {
        for (_, pinned) in self.pins.answers() {
            self.pin(pinned);
        }
        for (folder, mut listing) in self.lists.answers() {
            self.stale.remove(&folder);
            if let Ok(entries) = &mut listing {
                browse::sort(entries, self.sort);
            }
            self.nav.listings.insert(folder, listing);
        }
        self.read.extend(self.metas.answers());
        for (folder, clips) in self.walks.answers() {
            if let Some(found) = clips.as_ref().ok().filter(|_| browse::volume_of(&folder) == Volume::Network) {
                self.walked = Some((folder.clone(), found.clone(), Instant::now()));
            }
            self.choose(Chosen::PlayTree(folder, clips));
        }
        self.nav.settle();
    }

    fn draw(&mut self, ui: &mut egui::Ui, area: Rect) -> Option<Chosen> {
        // away since the last pass (a clip was up): what is on screen may have changed, so it is listed again
        let pass = ui.ctx().cumulative_pass_nr();
        let back = pass > self.drawn + 1;
        if back {
            self.reread();
        }
        self.drawn = pass;
        self.take_answers();
        // the metadata column says again which file could play, if it is drawn
        self.mini_on = None;
        ui.painter().with_clip_rect(area).rect_filled(area, 0.0, BACK);
        // a press here is not a press on a picture under the browser
        ui.interact(area, ui.scope_id().with("browser"), Sense::click_and_drag());

        // videos picked together belong to what the main area shows: gone from it, they are let go
        if self.picked.first().is_some_and(|picked| !self.nav.cards().any(|card| &card.path == picked)) {
            self.picked.clear();
        }
        let layout = self.lay_out(ui, area, back);
        self.scroll(ui, &layout);
        let mut clicks = Vec::new();
        self.side(ui, layout.side, &mut clicks);
        let hint = self.address_line(ui, layout.address, &mut clicks);
        for (at, rect) in layout.columns.iter().enumerate() {
            if rect.right() > layout.seen.left() && rect.left() < layout.seen.right() {
                self.column(ui, at, *rect, layout.seen, &mut clicks);
            }
        }
        self.columns_bar(ui, &layout);
        if self.nav.view == View::List {
            self.list_pictures(ui.ctx());
        } else {
            self.main_wide = layout.rest.0;
            self.main_area(ui, layout.main, &mut clicks);
        }
        if let Some(rect) = layout.meta {
            // as wide as it will be, or was, with what is not yet in view past the window's edge
            let wide = rect.width().max(layout.rest.1);
            self.metadata(ui, Rect::from_min_size(rect.min, Vec2::new(wide, rect.height())), &mut clicks);
        }
        // after the parts, so an edge takes the pointer before the rows and cards under it
        self.edges(ui, &layout, area);
        self.menu(ui, area.shrink(8.0), &mut clicks);
        // over all the parts it may stand on
        self.tooltip(ui, hint, layout.address.bottom());
        // a double click acts on what its first press was on, not on what its second one lands on. a press on nothing
        // leaves nothing for one
        let (single, double) = ui.input(|i| {
            let inside = i.pointer.interact_pos().is_some_and(|p| area.contains(p));
            (inside && i.pointer.primary_clicked(), inside && i.pointer.button_double_clicked(egui::PointerButton::Primary))
        });
        let clicks: Vec<Click> = if double {
            self.twice.take().into_iter().collect()
        } else {
            if single {
                self.twice = clicks.last_mut().and_then(|(_, twice)| twice.take());
            }
            clicks.into_iter().map(|(click, _)| click).collect()
        };
        // what a press changed is drawn at once, not with the next thing the window says
        if !clicks.is_empty() {
            ui.ctx().request_repaint();
        }
        for click in clicks {
            self.click(click);
        }
        // as text copied from a field goes: the window puts it on the system's clipboard
        if let Some(path) = self.copied.take() {
            ui.ctx().copy_text(path);
        }
        if let Some(wait) = self.ask(layout.first(), ui.input(|i| i.time)) {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(wait));
        }
        if self.lists.busy() || self.metas.busy() || self.pins.busy() || self.walks.busy() {
            ui.ctx().request_repaint_after(POLL);
        }
        self.chosen.take()
    }

    /// where the parts go in this pass. a step along the path, by key or by press, slides the columns, what is seen
    /// of them and the metadata column to where it puts them, eased, on the controls' own clock, and asks to be
    /// drawn again only while they move. the window resized, an edge dragged and the bar's thumb are followed at once.
    fn lay_out(&mut self, ui: &egui::Ui, area: Rect, back: bool) -> Layout {
        let shown = self.nav.drawn();
        let columns: Vec<f32> = (0..shown).map(|depth| self.widths.column(depth)).collect();
        let before = |depth: usize| columns[..depth.min(shown)].iter().sum::<f32>();
        let (room, meta) = shares(area.width() - self.widths.side, &columns, self.nav.card().is_some(), self.nav.view, self.widths);
        let (all, last) = (before(shown), before(shown.saturating_sub(1)));
        let end = (all - room).max(0.0);
        let laid = self.laid.take();
        let now = ui.input(|i| i.time);
        // a press puts off the slide a press before it left owing: it may be a double click's second
        if ui.input(|i| i.pointer.any_pressed()) {
            self.fill = None;
        }
        self.columns_at = match self.bring.take() {
            Some(Bring::End) => self.nav.current_column().map_or(end, |current| end.min(before(current))),
            // what was pressed stays where it is, though it be a column cut by the sidebar that is the path's last now
            Some(Bring::On) => {
                let at = self.columns_at.max(end).min(all);
                // a press back up the path leaves room at the right, with columns out of view at the left: they
                // slide along to fill it once no second press can make a double click of this one
                if at > end {
                    self.fill = Some(now + ui.ctx().options(|options| options.input_options.max_double_click_delay));
                }
                at
            }
            Some(Bring::Picked) => self.columns_at.max(end).min(all),
            Some(Bring::Stay) => self.columns_at.min(all),
            None if laid.as_ref().is_some_and(|laid| laid.end == self.columns_at) => end,
            // and stands so while the columns are as they were
            None if laid.as_ref().is_some_and(|laid| laid.all == all) => self.columns_at,
            // else never past the last column's left, where the path's end shows less than that
            None => self.columns_at.min(end.max(last)),
        }
        .max(0.0);
        match self.fill {
            Some(due) if now >= due => (self.fill, self.columns_at) = (None, self.columns_at.min(end)),
            Some(due) => ui.ctx().request_repaint_after(Duration::from_secs_f64(due - now)),
            None => {}
        }
        // with the column alone showing the columns have all the room; else the main area begins where they end
        let seen = |at: f32| if self.nav.view == View::List { room } else { room.min(all - at) };
        let to = [self.columns_at, seen(self.columns_at), meta];
        // where it all comes to rest: after the slide a press up the path has still to make, if it has one to come
        let rest = match self.fill {
            Some(_) => [self.columns_at.min(end), seen(self.columns_at.min(end)), meta],
            None => to,
        };
        // how much of a slide begun at `since` is still to go: all of it at first, then less and less
        let left = |since: f64| (1.0 - ((now - since) / SLIDE).clamp(0.0, 1.0)).powi(3) as f32;
        let direct = back || self.bar_grab.is_some();
        if let Some(laid) = laid.filter(|laid| !direct && (laid.area, laid.widths) == (area, self.widths) && laid.to != to) {
            // from where everything is now, at rest or on its way
            let still = left(self.slide.1);
            self.slide = (std::array::from_fn(|i| laid.to[i] + self.slide.0[i] * still - to[i]), now);
        }
        let still = left(self.slide.1);
        if still > 0.0 {
            ui.ctx().request_repaint();
        }
        self.laid = Some(Laid { area, widths: self.widths, all, end, to });
        let mut layout = Layout::new(area, shown, self.widths, std::array::from_fn(|i| to[i] + self.slide.0[i] * still));
        layout.rest = Layout::new(area, shown, self.widths, rest).rest;
        layout
    }

    fn click(&mut self, click: Click) {
        // a plain press on anything that selects or goes somewhere lets go of the videos picked together
        if matches!(click, Click::Place(_) | Click::Row(..) | Click::Enter | Click::Card(_) | Click::Go(_) | Click::Retrace(_)) {
            self.picked.clear();
        }
        match &click {
            Click::Place(_) | Click::Go(_) | Click::Retrace(_) => self.bring = Some(Bring::End),
            Click::Row(..) | Click::Enter | Click::Card(_) => self.bring = Some(Bring::On),
            Click::Pick(..) | Click::PickFolder(..) => self.bring = Some(Bring::Picked),
            // after the press that selected the folder: the columns stay where they are under its menu
            Click::Menu(On::Folder(_), _) => self.bring = Some(Bring::Stay),
            // and under a file's, once the press that selected it has brought the path's end in
            Click::Menu(On::File(_), _) if matches!(self.bring, Some(Bring::On)) => self.bring = Some(Bring::Picked),
            _ => {}
        }
        match click {
            Click::Place(place) => self.nav.go(&place, &self.roots),
            Click::Row(at, entry, folder) => {
                self.anchor = Some(entry.clone());
                self.nav.select(at, entry, folder);
                self.nav.focus = nav::Focus::Columns;
            }
            Click::Enter => self.nav.enter(),
            Click::Card(card) => {
                self.anchor = Some(card.clone());
                self.nav.choose_card(card);
            }
            Click::Pick(card, run, focus) => {
                self.pick(card, run);
                self.nav.focus = focus;
            }
            Click::PickFolder(at, folder, run) => self.pick_folder(at, folder, run),
            Click::OpenPicked => {
                let files = self.picked_in_order();
                self.choose(Chosen::PlayFiles(files));
            }
            Click::Export(files) => self.choose(Chosen::Export(files)),
            Click::Open(file) => self.choose(Chosen::Open(file)),
            Click::OpenIn(file, new_tab) => self.choose(Chosen::OpenIn(file, new_tab)),
            Click::Reveal(file) => self.choose(Chosen::Reveal(file)),
            Click::PlayFolder(to) => self.choose(Chosen::PlayFolder(to)),
            // with folders picked together in the folder shown, their own videos are all there is to play of it
            Click::PlayTree(to) if self.nav.shown_in_main().len() > 1 && to == self.nav.main().folder => {}
            // off the drawing thread, as a folder is listed: played when its answer comes in
            Click::PlayTree(to) => match self.walked.take().filter(|(of, clips, at)| *of == to && clips.deep && at.elapsed() < folder::ASKED_FOR) {
                Some((_, clips, _)) => self.choose(Chosen::PlayTree(to, Ok(clips))),
                None => {
                    self.walks.keep_only(|_| false);
                    let stills = self.stills;
                    self.walks.ask(to, move |at| folder::walk(at, stills));
                }
            },
            Click::Read(file) => {
                self.asked.insert(file);
            }
            Click::Copy(path) => self.copied = Some(path.to_string_lossy().into_owned()),
            Click::Menu(on, at) => (self.menu, self.dropdown) = (Some((on, at)), None),
            // of the folder shown, they are those of the folders its cards are from
            Click::Previews(folder) if folder == self.nav.main().folder => self.previews.extend(self.nav.shown_in_main().iter().cloned()),
            Click::Previews(folder) => {
                self.previews.insert(folder);
            }
            Click::Address => {
                self.address = Some(self.nav.main().folder.to_string_lossy().into_owned());
                self.address_fresh = true;
            }
            // from the folder shown, so a folder's name alone goes into it. a file named by its type opens: the user
            // asked for that file. anything else is taken for a folder, and listed
            Click::Go(to) => {
                let to = self.nav.main().folder.join(to);
                if to.file_name().and_then(|name| name.to_str()).is_some_and(browse::is_media) {
                    self.choose(Chosen::Open(to));
                } else {
                    self.nav.go(&to, &self.roots);
                }
            }
            Click::Retrace(by) => self.nav.retrace(by, &self.roots),
            Click::Dropdown(list) => self.dropdown = (self.dropdown != Some(list)).then_some(list),
            Click::View(view) => (self.nav.view, self.dropdown) = (view, None),
            Click::Sort(sort) => {
                (self.sort, self.dropdown) = (sort, None);
                self.resort();
            }
            // what was read of the files is read again as well: a render may have written over one. the facts on
            // screen stay until the new ones are in
            Click::Refresh => {
                self.reread();
                self.again = self.nav.metadata(&self.asked).filter(|file| self.read.contains_key(file));
                self.read.retain(|file, _| self.again.as_ref() == Some(file));
            }
        }
        self.nav.visit(false);
    }

    /// a video pressed with control held is one more picked, or one less; with shift, all from the one last pressed
    /// to this one are, in the order the folder lists them. the one the metadata column shows is the last one picked.
    fn pick(&mut self, card: PathBuf, run: bool) {
        let cards: Vec<PathBuf> = self.nav.cards().map(|e| e.path.clone()).collect();
        if !pick_among(&cards, &mut self.picked, &mut self.anchor, self.nav.main().selected.clone(), &card, run) {
            return;
        }
        self.nav.choose_card(self.picked.last().cloned().filter(|_| !self.picked.contains(&card)).unwrap_or(card));
    }

    /// a folder of column `at` pressed with shift or control is picked with others of its column as videos are picked
    /// (the owner's ask, 2026-11-26), the one selected there being the first. more than one, and the main area shows
    /// the videos of them all; one left is that folder selected, and none the column with nothing selected.
    fn pick_folder(&mut self, at: usize, folder: PathBuf, run: bool) {
        let folders: Vec<PathBuf> = self.nav.entries(&self.nav.path[at].folder).iter().filter(|e| e.kind == Kind::Folder).map(|e| e.path.clone()).collect();
        // the ones picked are of the path's last column: in another column the picking starts over
        let mut picked = if at + 1 == self.nav.path.len() { self.nav.together.clone() } else { Vec::new() };
        if !pick_among(&folders, &mut picked, &mut self.anchor, self.nav.path[at].selected.clone(), &folder, run) {
            return;
        }
        picked.sort_by_key(|folder| folders.iter().position(|f| f == folder));
        match picked.len() {
            1 => self.nav.select(at, picked.remove(0), true),
            _ => self.nav.pick_together(at, picked),
        }
    }

    /// the edges the parts are resized by, each 7 wide over its rule: the sidebar's right, the right of every folder
    /// column in view (each column its own, by its place on the path, so a drag keeps the edge it took), the metadata
    /// column's left. an edge follows the pointer from the press on; the columns keep what is seen of them, and the
    /// main area gives what the edge takes and takes what it gives. a double click puts an edge back where the design
    /// has it.
    fn edges(&mut self, ui: &egui::Ui, layout: &Layout, area: Rect) {
        let at = ui.ctx().pointer_latest_pos();
        // with none of a drag's wait to tell it from a click, and only once the pointer has moved: a click moves
        // nothing. a drag come back to where it began is still one
        let moved = ui.input(|i| i.pointer.primary_down() && (i.pointer.press_origin() != i.pointer.latest_pos() || !i.pointer.could_any_button_be_click()));
        let grab = |name: usize, edge: Rect| {
            let response = ui.interact(edge, ui.scope_id().with(("brw-edge", name)), Sense::click_and_drag());
            let held = response.is_pointer_button_down_on();
            (response.hovered() || held, at.filter(|_| held && moved).map(|at| at.x), response.double_clicked())
        };
        let over_rule = |x: f32, rect: Rect| Rect::from_min_max(Pos2::new(x - 3.5, rect.top()), Pos2::new(x + 3.5, rect.bottom()));
        let (was, seen, list) = (self.widths, layout.seen, self.nav.view == View::List);
        let least = if list { 0.0 } else { browse::MAIN_LEAST };
        // the path's end is in view: an edge dragged moves it, and the main area's left with it, as far as leaves
        // the main area its least
        let ends = layout.columns.last().is_none_or(|last| last.right() <= seen.right() + 0.5);
        let spare = if list { f32::INFINITY } else { (layout.main.width() - least).max(0.0) };
        let (mut over, mut reset) = (false, false);
        let (on, to, back) = grab(0, over_rule(layout.side.right(), layout.side));
        (over, reset) = (over | on, reset | back);
        if let Some(x) = to {
            self.widths.side = x - area.left();
        }
        if back {
            self.widths.side = Widths::default().side;
        }
        for (depth, rect) in layout.columns.iter().enumerate() {
            // an edge out of view is nowhere to be pressed, and still its drag's own while that lasts
            let in_view = rect.right() > seen.left() && rect.right() <= seen.right() + 0.5;
            let (on, to, back) = grab(1 + depth, if in_view { over_rule(rect.right(), *rect) } else { Rect::NOTHING });
            (over, reset) = (over | on, reset | back);
            if let Some(x) = to {
                // a column deeper than those that keep a width of their own shares its width with the ones before
                // it: each of them moves this edge as it widens, and each on the path moves the path's end
                let shared = |upto: usize| Widths::sharing(depth, upto) as f32;
                let by = ((x - rect.right()) / shared(depth + 1)).min(if ends { spare / shared(layout.columns.len()) } else { f32::INFINITY });
                self.widths.set_column(depth, rect.width() + by);
            }
            if back {
                self.widths.set_column(depth, browse::COLUMN);
            }
        }
        // within what each part can be before the rest is worked out from them: an edge dragged past that stops there
        self.widths = self.widths.kept();
        let wide = area.width() - self.widths.side;
        let two: f32 = (0..layout.columns.len()).rev().take(2).map(|depth| self.widths.column(depth)).sum();
        if let Some(rect) = layout.meta {
            let (on, to, back) = grab(usize::MAX, over_rule(rect.left(), rect));
            (over, reset) = (over | on, reset | back);
            if let Some(x) = to {
                // no wider than leaves the last two columns and the least of a main area
                self.widths.meta = (rect.right() - x).min(wide - least - two);
            }
            if back {
                self.widths.meta = Widths::default().meta;
            }
        }
        let columns: Vec<f32> = (0..layout.columns.len()).map(|depth| self.widths.column(depth)).collect();
        let all: f32 = columns.iter().sum();
        let share = |widths: Widths| shares(wide, &columns, self.nav.card().is_some(), self.nav.view, widths);
        // while columns are out of view at the left the main area has an edge of its own, just inside it, where
        // nothing is pressed (the line itself is the last column's): it sets what the main area keeps, and the
        // columns keep their place from the path's end, so the ones before come into view or go. it is its drag's
        // own until the button comes up, and stops where every column is in view
        let mut own = false;
        if !list {
            let inside = layout.main.left() + 7.0;
            let (on, to, back) = grab(usize::MAX - 1, if self.columns_at > 0.0 { over_rule(inside, layout.main) } else { Rect::NOTHING });
            (over, reset, own) = (over | on, reset | back, to.is_some());
            if let Some(x) = to {
                let room = layout.main.right() - layout.side.right();
                self.widths.main = (layout.main.right() - (x - 7.0)).clamp(least.max(room - all), (room - two).max(least));
                let end = |widths: Widths| (all - share(widths).0).max(0.0);
                if self.columns_at != end(was) {
                    self.columns_at = (self.columns_at + end(self.widths) - end(was)).max(0.0);
                }
            }
            if back {
                self.widths.main = Widths::default().main;
            }
        }
        (self.widths, self.over_edge) = (self.widths.kept(), over);
        if self.widths != was && !reset && !list && !own {
            let has = (wide - share(self.widths).1 - if ends { all - self.columns_at } else { seen.width() }).max(least);
            // while some of the path is out of view the main area keeps what it has now; with all of it in view,
            // no more than that
            self.widths.main = if self.columns_at > 0.0 || !ends { has } else { self.widths.main.min(has) };
        }
    }

    /// what is listed is listed again: it stays on screen until the new listing comes.
    fn reread(&mut self) {
        self.stale = self.nav.listings.keys().cloned().collect();
    }

    /// every folder listed is ordered by the sort chosen, and what is selected in each is brought into view where it
    /// has moved to.
    fn resort(&mut self) {
        for entries in self.nav.listings.values_mut().filter_map(|listing| listing.as_mut().ok()) {
            browse::sort(entries, self.sort);
        }
        self.nav.path.iter_mut().for_each(|column| column.reveal = true);
        self.revealed = None;
        // the folders picked together stay in their column's order
        let column: Vec<PathBuf> = self.nav.entries(&self.nav.main().folder).iter().map(|e| e.path.clone()).collect();
        self.nav.together.sort_by_key(|folder| column.iter().position(|of| of == folder));
    }

    /// the address (the owner's ask, 2026-11-24): a line across the top, over the columns and the main area, with
    /// every folder from the drive or share down to the one shown, or the field a path is typed into. returns the
    /// tooltip of the button at its right the pointer is on: which, where, and what it says.
    fn address_line(&mut self, ui: &egui::Ui, rect: Rect, clicks: &mut Vec<Press>) -> Option<(egui::Id, Rect, String)> {
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 1.0), rect.max), 0.0, LINE);
        let middle = rect.top() + (PATH_LINE - 1.0) / 2.0;
        // at its left, as a file browser has them: back and forward along the folders shown, dim where there is
        // nowhere to go, and read again (the owner's ask, 2026-11-24). pressed twice fast, each acts twice
        let mut left = rect.left() + 6.0;
        for (name, icon, click) in [("brw-back", Icon::Back, Click::Retrace(-1)), ("brw-forward", Icon::Forward, Click::Retrace(1)), ("brw-refresh", Icon::Refresh, Click::Refresh)] {
            let button = Rect::from_min_size(Pos2::new(left, middle - ICON_BUTTON.y / 2.0), ICON_BUTTON);
            left = button.right() + 2.0;
            if matches!(click, Click::Retrace(by) if !self.nav.can_retrace(by)) {
                icons::draw(&painter, button, icon, ROW_DIM);
            } else if icon_button(ui, button, name, icon, Lit::No).clicked() {
                clicks.push((click.clone(), Some(click)));
            }
        }
        // at its right, where nothing comes and goes: what is shown of a folder and how it is sorted, as icons with
        // their lists under them (the owner's ask, 2026-11-25: as words they would take the address's room), and open
        // folder. (as "play folder" it stood at the main area's right, and jumped away when the metadata column came
        // in: the owner saw it flash, 2026-11-24.)
        let (view, sort) = right_buttons(rect);
        let shown = VIEWS.into_iter().find(|(to, ..)| *to == self.nav.view).unwrap_or(VIEWS[0]);
        let mut hint = None;
        for (list, at, name, icon, says) in [(Dropdown::View, view, "brw-view", shown.2, format!("view: {}", shown.1)), (Dropdown::Sort, sort, "brw-sort", Icon::Sort, sort_words(self.sort))] {
            let response = icon_button(ui, at, name, icon, if self.dropdown == Some(list) { Lit::Open } else { Lit::No });
            if response.clicked() {
                clicks.push((Click::Dropdown(list), None));
            }
            if response.hovered() {
                hint = Some((response.id, at, says));
            }
        }
        if let Some(list) = self.dropdown {
            self.dropdown_list(ui, list, if list == Dropdown::View { view } else { sort }, clicks);
        }
        // open folder is always there, in its one place: coming and going with what each folder holds, it flashed as
        // folders were gone through (the owner's word, 2026-11-26). it is dim, and no button, where the folder shown
        // has fewer than two videos to play one after another, or two sound files where it plays those; while a
        // folder's listing is on its way it stays as it was for the one before
        if self.nav.shown_in_main().iter().all(|folder| self.nav.listings.contains_key(folder)) {
            let sounds = self.nav.card().map_or_else(|| self.nav.cards().all(|card| browse::is_sound(&card.name)), |card| browse::is_sound(&card.name));
            self.plays = self.nav.cards().filter(|card| browse::is_sound(&card.name) == sounds).nth(1).is_some();
        }
        let label = painter.layout_no_wrap("open folder".to_string(), font(SANS, 12.0), if self.plays { FG } else { ROW_DIM });
        let keys = painter.layout_no_wrap("shift + enter".to_string(), font(MONO_MEDIUM, 9.5), DIM);
        let size = Vec2::new(1.0 + 9.0 + label.size().x + 6.0 + keys.size().x + 8.0 + 9.0 + 1.0, 27.5);
        let play = Rect::from_min_size(Pos2::new(sort.left() - 6.0 - size.x, middle - size.y / 2.0), size);
        if !self.plays {
            painter.rect_stroke(play, 0.0, (1.0, LINE), StrokeKind::Inside);
            painter.galley(Pos2::new(play.left() + 1.0 + 9.0, top_of(&painter, &label, middle)), label, ROW_DIM);
        } else if button(ui, &painter, play, "brw-play", label, false) {
            clicks.push((Click::PlayFolder(self.nav.main().folder.clone()), None));
        }
        let cap = Rect::from_min_size(Pos2::new(play.right() - 10.0 - keys.size().x - 8.0, middle - 6.75), Vec2::new(keys.size().x + 8.0, 13.5));
        painter.rect_stroke(cap, 3.0, (1.0, LINE), StrokeKind::Inside);
        painter.galley(Pos2::new(cap.center().x - keys.size().x / 2.0, top_of(&painter, &keys, cap.center().y)), keys, DIM);
        let (left, room) = (left + 6.0, play.left() - 6.0 - 8.0 - left - 6.0);
        if self.address.is_some() {
            self.address_field(ui, Rect::from_min_size(Pos2::new(left - 8.0, middle - 13.75), Vec2::new(room + 16.0, 27.5)), clicks);
        } else {
            let folder = self.nav.main().folder.clone();
            self.address_crumbs(ui, &painter, &folder, left, middle, room, clicks);
        }
        hint
    }

    /// the list open under `button`: the views, or the keys the sort can go by on this system and, after a rule, its
    /// two ways. what is chosen is in bright semibold, the rest dim. a row pressed sets what it says; a press anywhere
    /// else puts the list away.
    fn dropdown_list(&mut self, ui: &egui::Ui, list: Dropdown, button: Rect, clicks: &mut Vec<Press>) {
        let sorted = self.sort;
        // words, chosen, what a press does, and a rule over it
        let rows: Vec<(&str, bool, Click, bool)> = match list {
            Dropdown::View => VIEWS.iter().map(|&(to, words, _)| (words, to == self.nav.view, Click::View(to), false)).collect(),
            Dropdown::Sort => {
                let keys = browse::SORTS.iter().filter(|(_, by)| by.kept()).map(|&(words, by)| (words, by == sorted.by, Click::Sort(Sort { by, ..sorted }), false));
                let ways = browse::WAYS.iter().enumerate().map(|(i, &(words, descending))| (words, descending == sorted.descending, Click::Sort(Sort { descending, ..sorted }), i == 0));
                keys.chain(ways).collect()
            }
        };
        let rules = rows.iter().filter(|row| row.3).count();
        let size = Vec2::new(132.0, 4.0 + rows.len() as f32 * DROP_ROW + rules as f32 * DROP_RULE + 4.0);
        let mut inside = false;
        let id = egui::Id::unique(if list == Dropdown::View { "brw-view-menu" } else { "brw-sort-menu" });
        egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(Pos2::new(button.right() - size.x, button.bottom() + 4.0)).show(ui.ctx(), |ui| {
            let (frame, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().rect_filled(frame, 0.0, PANEL);
            ui.painter().rect_stroke(frame, 0.0, (1.0, LINE), StrokeKind::Inside);
            let mut top = frame.top() + 4.0;
            for (i, (words, on, click, ruled)) in rows.into_iter().enumerate() {
                if ruled {
                    ui.painter().rect_filled(Rect::from_min_size(Pos2::new(frame.left() + 10.0, top + (DROP_RULE / 2.0).floor()), Vec2::new(frame.width() - 20.0, 1.0)), 0.0, LINE);
                    top += DROP_RULE;
                }
                let row = Rect::from_min_size(Pos2::new(frame.left() + 1.0, top), Vec2::new(frame.width() - 2.0, DROP_ROW));
                top = row.bottom();
                let response = ui.interact(row, ui.scope_id().with(("brw-drop-row", i)), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(row, 0.0, HOVER);
                }
                text(ui.painter(), row.left() + 10.0, row.center().y, words, font(if on { "sans-semibold" } else { SANS }, 12.0), if on { FG } else { DIM }, row.width() - 20.0);
                if response.clicked() {
                    clicks.push((click, None));
                }
            }
            inside = ui.rect_contains_pointer(frame);
        });
        if ui.input(|i| i.pointer.any_pressed()) && !inside && !ui.rect_contains_pointer(button) {
            self.dropdown = None;
        }
    }

    /// the tooltip of the address's button the pointer rests on: under the address line from the button's right edge,
    /// a moment after the pointer comes, as the player's own tooltips come; never while a list or the right-click menu
    /// is open, or a button is held.
    fn tooltip(&mut self, ui: &egui::Ui, hint: Option<(egui::Id, Rect, String)>, under: f32) {
        let quiet = self.dropdown.is_some() || self.menu.is_some() || ui.input(|i| i.pointer.any_down());
        let Some((id, button, says)) = hint.filter(|_| !quiet) else {
            self.tip = None;
            return;
        };
        let now = ui.input(|i| i.time);
        let since = self.tip.filter(|(on, _)| *on == id).map_or(now, |(_, since)| since);
        self.tip = Some((id, since));
        if now - since < TIP_IN {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(TIP_IN - (now - since)));
            return;
        }
        chip(ui, Pos2::new(button.right(), under + 7.0), Align2::RIGHT_TOP, &[(says, FG)], 1.0, SANS);
    }

    /// the address, while it is not being typed into: the folders from the drive or share down to the one shown,
    /// each a press away, the first ones left out behind an ellipsis when the line is too short. a press on the rest
    /// of the line, or on the folder shown, makes the line a field.
    fn address_crumbs(&self, ui: &egui::Ui, painter: &Painter, folder: &Path, left: f32, middle: f32, room: f32, clicks: &mut Vec<Press>) {
        let line = Rect::from_min_max(Pos2::new(left, middle - 13.75), Pos2::new(left + room, middle + 13.75));
        if ui.interact(line, ui.scope_id().with("brw-address"), Sense::click()).clicked() {
            clicks.push((Click::Address, None));
        }
        // nothing of the address is drawn past its room: the buttons are there (the owner's word, 2026-11-25)
        let painter = &painter.with_clip_rect(line.intersect(painter.clip_rect()));
        let crumbs = crumbs(folder);
        let last = crumbs.len().saturating_sub(1);
        let mut laid: Vec<Arc<Galley>> = crumbs.iter().enumerate().map(|(i, (name, _))| painter.layout_no_wrap(name.clone(), font(if i == last { MONO_MEDIUM } else { MONO }, 11.5), FG)).collect();
        let between = painter.layout_no_wrap(" / ".to_string(), font(MONO, 11.5), ROW_DIM);
        let more = painter.layout_no_wrap("…".to_string(), font(MONO, 11.5), ROW_DIM);
        let lead = |first: usize| if first > 0 { more.size().x + between.size().x } else { 0.0 };
        let wide = |first: usize| laid[first..].iter().map(|g| g.size().x).sum::<f32>() + between.size().x * (laid.len() - first - 1) as f32 + lead(first);
        let first = (0..=last).find(|&first| wide(first) <= room).unwrap_or(last);
        // the folder shown alone is longer than the room: its name is cut in its middle, as a tab's is
        if wide(first) > room {
            laid[last] = super::cut_middle(painter, &crumbs[last].0, font(MONO_MEDIUM, 11.5), FG, room - lead(first));
        }
        let mut x = left;
        if first > 0 {
            painter.galley(Pos2::new(x, top_of(painter, &more, middle)), more.clone(), ROW_DIM);
            x += more.size().x;
            painter.galley(Pos2::new(x, top_of(painter, &between, middle)), between.clone(), ROW_DIM);
            x += between.size().x;
        }
        for (i, galley) in laid.into_iter().enumerate().skip(first) {
            let at = Rect::from_min_size(Pos2::new(x, line.top()), Vec2::new(galley.size().x, line.height())).intersect(line);
            let response = ui.interact(at, ui.scope_id().with(("brw-crumb", i)), Sense::click());
            if response.clicked() {
                clicks.push((if i == last { Click::Address } else { Click::Place(crumbs[i].1.clone()) }, None));
            }
            let color = if i == last || response.hovered() { FG } else { DIM };
            x += galley.size().x;
            painter.galley_with_override_text_color(Pos2::new(at.left(), top_of(painter, &galley, middle)), galley, color);
            if i < last {
                painter.galley(Pos2::new(x, top_of(painter, &between, middle)), between.clone(), ROW_DIM);
                x += between.size().x;
            }
        }
    }

    /// the address as a field: the path as the system writes it, all of it selected, to type over or paste into.
    /// enter goes there; escape, or a press elsewhere, leaves the browser where it was. outlined as markup's field
    /// is: the accent is for the menus' fields alone.
    fn address_field(&mut self, ui: &egui::Ui, rect: Rect, clicks: &mut Vec<Press>) {
        let fresh = std::mem::take(&mut self.address_fresh);
        let now = ui.input(|i| i.time);
        if fresh {
            self.address_at = now;
        }
        // a double click that made the line a field would leave the word under its second press selected: the
        // whole path stays selected
        let whole = fresh || now - self.address_at < 0.5 && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary));
        let Some(text) = &mut self.address else { return };
        let id = egui::Id::unique("brw-address-edit");
        let mut entered = None;
        egui::Area::new(egui::Id::unique("brw-address-field")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ui.ctx(), |ui| {
            // an area keeps the width it first had (egui's 600 at most): the line's own, every pass
            ui.set_width(rect.width());
            // the line stands in the middle of the field's height, as much room over it as under: egui would give
            // the field its own least height and leave the line at the top
            ui.spacing_mut().interact_size.y = 0.0;
            let line = ui.painter().layout_no_wrap("0".to_string(), font(MONO, 11.5), FG).size().y;
            let over = ((rect.height() - 2.0 - line) / 2.0).floor();
            let margin = egui::Margin { left: 7, right: 7, top: over as i8, bottom: (rect.height() - 2.0 - line - over).ceil() as i8 };
            egui::Frame::new().fill(BACK).stroke((1.0, FG)).inner_margin(margin).show(ui, |ui| {
                let edit = ui.add(egui::TextEdit::singleline(text).id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(font(MONO, 11.5)).text_color(FG).desired_width(rect.width() - 16.0));
                if fresh {
                    edit.request_focus();
                }
                if whole {
                    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
                    state.store(ui.ctx(), id);
                }
                if edit.lost_focus() {
                    entered = Some(ui.input(|i| i.key_pressed(egui::Key::Enter)));
                }
            });
        });
        if let Some(go) = entered {
            let text = self.address.take().unwrap_or_default();
            if let Some(to) = typed(&text).filter(|_| go) {
                clicks.push((Click::Go(to), None));
            }
        }
    }

    /// with the column alone showing no card is drawn, and the selected file's poster is still wanted, for the
    /// metadata column: asked for as a card's is, and under the same rule on a network volume.
    fn list_pictures(&mut self, ctx: &egui::Context) {
        self.take_pictures(ctx);
        // on a network volume, whether the previews of the card's own folder were asked for
        let asked = self.nav.card().and_then(|card| card.path.parent()).is_some_and(|folder| self.previews.contains(folder));
        let card = self.nav.card().filter(|card| nav::makes_pictures(self.nav.volume, card, asked));
        let wants: Vec<Want> = card.filter(|card| !self.cards.get(&card.path).is_some_and(|c| c.stamp == stamp(card) && c.poster)).map(|card| Want { path: card.path.clone(), size: stamp(card).0, modified: stamp(card).1, all: false, asked }).into_iter().collect();
        let selected = card.map(|card| card.path.clone());
        self.cards.retain(|path, _| Some(path) == selected.as_ref());
        if !wants.is_empty() {
            ctx.request_repaint_after(POLL);
        }
        self.want(wants);
    }

    /// asks for what is on screen and not read yet, and lets go of what is not on screen any more. returns how long
    /// until it should be called again, when a file is waiting for the selection to rest on it.
    fn ask(&mut self, first: usize, now: f64) -> Option<f64> {
        let needed = self.nav.needed(first);
        self.lists.keep_only(|folder| needed.iter().any(|n| n == folder));
        for folder in needed {
            if (!self.nav.listings.contains_key(&folder) || self.stale.contains(&folder)) && !self.lists.waiting(&folder) {
                self.lists.ask(folder, list);
            }
        }
        // a folder off the path and not picked is listed again when it comes back
        let nav::Nav { listings, path, together, .. } = &mut self.nav;
        listings.retain(|folder, _| path.iter().any(|c| &c.folder == folder) || together.contains(folder));
        self.stale.retain(|folder| listings.contains_key(folder));

        // what was read is kept for the files asked about, so going back to one does not open it again
        let file = self.nav.metadata(&self.asked);
        self.read.retain(|f, _| self.asked.contains(f) || file.as_ref() == Some(f));
        self.metas.keep_only(|f| Some(f) == file.as_deref());
        // a selection only passing over a card (an arrow held down) reads nothing: the read starts where it rests.
        // a file asked for by name is read at once
        self.again = self.again.take().filter(|f| file.as_ref() == Some(f));
        let file = file.filter(|f| (!self.read.contains_key(f) || self.again.as_ref() == Some(f)) && !self.metas.waiting(f))?;
        let wait = if self.asked.contains(&file) || self.again.is_some() { 0.0 } else { rest(&mut self.resting, &file, now, REST) };
        if wait > 0.0 {
            return Some(wait);
        }
        (self.reading, self.again) = (Some((file.clone(), now)), None);
        self.metas.ask(file, read_meta);
        None
    }

    /// the bar under the columns while some of the path is out of view: its thumb dragged scrolls them with it, from
    /// the press on, and the track pressed beside it a view's worth that way, sliding
    fn columns_bar(&mut self, ui: &egui::Ui, layout: &Layout) {
        let Some((track, thumb)) = column_bar(layout) else {
            self.bar_grab = None;
            return;
        };
        let response = ui.interact(track.expand2(Vec2::new(0.0, 6.0)), ui.scope_id().with("brw-columns-bar"), Sense::click_and_drag());
        let held = response.is_pointer_button_down_on();
        if let Some(p) = response.interact_pointer_pos() {
            if held && ui.input(|i| i.pointer.primary_pressed()) && thumb.x_range().contains(p.x) {
                self.bar_grab = Some(p.x - thumb.left());
            }
            if let Some(grab) = self.bar_grab.filter(|_| held) {
                // the track is the whole path, as wide as what is seen of it
                let all = layout.columns.last().map_or(0.0, |last| last.right()) - layout.columns[0].left();
                self.columns_to(ui, (p.x - grab - track.left()) * all / track.width());
            } else if response.clicked() && !thumb.x_range().contains(p.x) {
                self.columns_to(ui, self.columns_at + layout.seen.width() * if p.x < thumb.left() { -1.0 } else { 1.0 });
            }
        }
        if !held {
            self.bar_grab = None;
        }
        // as the design's scrollbar: white at 22%, brighter while the pointer is on it or holds it
        let lit = response.hovered() || held;
        ui.painter().rect_filled(thumb, 2.0, Color32::from_white_alpha(if lit { 102 } else { 56 }));
    }

    /// the bar or the wheel scrolls the columns to `to` along the path: no further on than its end, unless they are
    /// there already
    fn columns_to(&mut self, ui: &egui::Ui, to: f32) {
        let end = self.laid.as_ref().map_or(0.0, |laid| laid.end);
        let to = to.clamp(0.0, end.max(self.columns_at));
        if to != self.columns_at {
            self.columns_at = to;
            ui.ctx().request_repaint();
        }
    }

    /// the wheel scrolls what is under the pointer: the columns along the path on their bar, the sidebar, a column,
    /// the grid or the metadata column. each keeps itself in range when it is drawn.
    fn scroll(&mut self, ui: &egui::Ui, layout: &Layout) {
        let notches = std::mem::take(&mut self.wheel);
        let Some(at) = ui.ctx().pointer_latest_pos().filter(|_| notches != 0) else { return };
        let by = -notches as f32 * NOTCH;
        if column_bar(layout).is_some_and(|(track, _)| track.expand2(Vec2::new(0.0, 6.0)).contains(at)) {
            self.columns_to(ui, self.columns_at + by);
        } else if layout.side.contains(at) {
            self.side_scroll += by;
        } else if let Some(i) = layout.columns.iter().position(|r| r.intersect(layout.seen).contains(at)) {
            self.nav.path[i].scroll += by;
        } else if layout.main.contains(at) {
            self.grid_scroll += by;
        } else if layout.meta.is_some_and(|r| r.contains(at)) {
            self.meta_scroll += by;
        }
    }

    /// the sidebar, as fig. 27 has it: the places, the folders pinned in explorer, the volumes and the recent folders,
    /// each group under its heading, and anything on a network volume tagged.
    fn side(&mut self, ui: &egui::Ui, rect: Rect, clicks: &mut Vec<Press>) {
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, PANEL);
        rule(&painter, rect.right() - 1.0, rect);
        self.side_scroll = self.side_scroll.clamp(0.0, (self.side_height - rect.height()).max(0.0));
        let width = rect.width() - 1.0;
        let mut y = rect.top() + 12.0 - self.side_scroll;
        let mut first = true;
        // a row's name has the row but for 14 each side, and a network one's tag with 8 before it
        let tag = spaced(&painter, "net", font(MONO_MEDIUM, 9.0), 0.9, TAG);
        let room = |volume: Volume| width - 28.0 - if volume == Volume::Network { tag.size().x + 8.0 + 8.0 } else { 0.0 };
        let fits = |name: &str, volume| painter.layout_no_wrap(name.to_string(), font(SANS, 12.5), DIM).size().x <= room(volume);
        let recent: Vec<(Place, Volume)> = self.recent.iter().map(|f| (browse::volume_of(f), f)).map(|(volume, f)| (Place { name: recent_name(f, |name| fits(name, volume)), path: f.clone(), group: Group::Recent }, volume)).collect();
        for (group, heading) in [(Group::Known, "PLACES"), (Group::Pinned, "PINNED IN EXPLORER"), (Group::Volumes, "VOLUMES"), (Group::Recent, "RECENT")] {
            let places: Vec<&(Place, Volume)> = self.places.iter().chain(&recent).filter(|(p, _)| p.group == group).collect();
            if places.is_empty() {
                continue;
            }
            if !std::mem::take(&mut first) {
                y += 1.0 + 12.0;
            }
            let heading = spaced(&painter, heading, font(MONO_MEDIUM, 9.5), 1.52, GRAY);
            painter.galley(Pos2::new(rect.left() + 14.0, top_of(&painter, &heading, y + 4.75)), heading, GRAY);
            y += 9.5 + 5.0;
            for (i, (place, volume)) in places.into_iter().enumerate() {
                let row = Rect::from_min_size(Pos2::new(rect.left(), y + 1.0), Vec2::new(width, ROW));
                y = row.bottom();
                let on = place.path == self.nav.path[0].folder;
                if on {
                    painter.rect_filled(row, 0.0, PLACE_ON);
                }
                if *volume == Volume::Network {
                    let size = Vec2::new(tag.size().x + 8.0, 15.0);
                    let mark = Rect::from_min_size(Pos2::new(row.right() - 14.0 - size.x, row.center().y - size.y / 2.0), size);
                    painter.rect_stroke(mark, 0.0, (1.0, TAG_EDGE), StrokeKind::Inside);
                    painter.galley(Pos2::new(mark.center().x - tag.size().x / 2.0, top_of(&painter, &tag, mark.center().y)), tag.clone(), TAG);
                }
                text(&painter, row.left() + 14.0, row.center().y, &place.name, font(SANS, 12.5), if on { FG } else { DIM }, room(*volume));
                if ui.interact(row.intersect(rect), ui.scope_id().with(("brw-place", group as usize, i)), Sense::click()).clicked() {
                    clicks.push((Click::Place(place.path.clone()), None));
                }
            }
        }
        self.side_height = y + self.side_scroll - rect.top() + 12.0;
    }

    /// one folder on the path as a column: its entries, the selected one lit, brightly where the keys act and dimly
    /// on the way there. what of it is in `seen` is drawn, and pressed.
    fn column(&mut self, ui: &egui::Ui, at: usize, rect: Rect, seen: Rect, clicks: &mut Vec<Press>) {
        let painter = ui.painter().with_clip_rect(rect.intersect(seen));
        rule(&painter, rect.right() - 1.0, rect);
        let inner = Rect::from_min_max(rect.min, Pos2::new(rect.right() - 1.0, rect.bottom()));
        let current = self.nav.current_column() == Some(at);
        let entries = match self.nav.listings.get(&self.nav.path[at].folder) {
            None => {
                text(&painter, inner.left() + 12.0, inner.top() + 8.0 + ROW / 2.0, "reading…", font(SANS, 12.5), DIM, inner.width() - 22.0);
                return;
            }
            Some(Err(why)) => {
                let galley = painter.layout(why.to_lowercase(), font(SANS, 12.5), DIM, inner.width() - 22.0);
                painter.galley(Pos2::new(inner.left() + 12.0, inner.top() + 13.0), galley, DIM);
                return;
            }
            Some(Ok(entries)) => entries,
        };
        // with the cards alone showing a folder's files, the columns list folders only
        let all = self.nav.view != View::Gallery;
        let entries: Vec<&Entry> = entries.iter().filter(|e| all || e.kind == Kind::Folder).collect();
        let column = &self.nav.path[at];
        let selected = column.selected.as_ref().and_then(|s| entries.iter().position(|e| &e.path == s));
        let mut scroll = column.scroll;
        if let Some(i) = selected.filter(|_| column.reveal) {
            scroll = reveal(scroll, 8.0 + i as f32 * ROW, ROW, rect.height(), 8.0);
        }
        scroll = scroll.clamp(0.0, (16.0 + entries.len() as f32 * ROW - rect.height()).max(0.0));
        (self.nav.path[at].scroll, self.nav.path[at].reveal) = (scroll, false);

        let first = ((scroll - 8.0) / ROW).floor().max(0.0) as usize;
        for (i, entry) in entries.iter().enumerate().skip(first).take((rect.height() / ROW) as usize + 2) {
            let row = Rect::from_min_size(Pos2::new(inner.left(), inner.top() + 8.0 + i as f32 * ROW - scroll), Vec2::new(inner.width(), ROW));
            let on = selected == Some(i) || self.picked.contains(&entry.path) || self.nav.together.contains(&entry.path);
            if on {
                painter.rect_filled(row, 0.0, if current { ROW_ON } else { PLACE_ON });
            }
            let folder = entry.kind == Kind::Folder;
            let color = match entry.kind {
                Kind::Other => ROW_DIM,
                _ if on && current => Color32::WHITE,
                _ => ROW_TEXT,
            };
            // a folder's mark is wide, a file's tall
            let middle = row.center().y;
            let (mark, edge) = if folder { (Rect::from_min_size(Pos2::new(row.left() + 12.0, middle - 4.5), Vec2::new(11.0, 9.0)), FOLDER_EDGE) } else { (Rect::from_min_size(Pos2::new(row.left() + 13.0, middle - 5.5), Vec2::new(9.0, 11.0)), FILE_EDGE) };
            painter.rect_stroke(mark, 0.0, (1.0, edge), StrokeKind::Inside);
            let mut room = row.width() - 31.0 - 10.0;
            if folder {
                let arrow = painter.layout_no_wrap("›".to_string(), font(SANS, 12.5), GRAY);
                room -= arrow.size().x + 8.0;
                painter.galley(Pos2::new(row.right() - 10.0 - arrow.size().x, top_of(&painter, &arrow, middle)), arrow, GRAY);
            }
            text(&painter, row.left() + 31.0, middle, &entry.name, font(SANS, 12.5), color, room);
            let response = ui.interact(row.intersect(inner).intersect(seen), ui.scope_id().with(("brw-row", at, i)), Sense::click());
            if response.secondary_clicked() {
                let on = if folder { On::Folder(entry.path.clone()) } else { On::File(entry.path.clone()) };
                right_click(ui, &self.picked, Some(Click::Row(at, entry.path.clone(), folder)), on, clicks);
            }
            if response.clicked() {
                // with shift or control held, a video in the folder shown is picked with the others
                let (shift, more) = self.held;
                if (shift || more) && is_card(entry) && at + 1 == self.nav.path.len() {
                    clicks.push((Click::Pick(entry.path.clone(), shift, nav::Focus::Columns), None));
                    continue;
                }
                // and a folder, in any column, with the others of its column
                if (shift || more) && folder {
                    clicks.push((Click::PickFolder(at, entry.path.clone(), shift), None));
                    continue;
                }
                let twice = if folder { Some(Click::Enter) } else { is_card(entry).then(|| Click::Open(entry.path.clone())) };
                clicks.push((Click::Row(at, entry.path.clone(), folder), twice));
            }
        }
    }

    /// the main area: the path line, the note on a network folder, and the grid of cards.
    fn main_area(&mut self, ui: &egui::Ui, rect: Rect, clicks: &mut Vec<Press>) {
        let painter = ui.painter().with_clip_rect(rect);
        let folder = self.nav.main().folder.clone();
        // under the cards and buttons drawn after it: a right click away from them is on the folder shown
        if ui.interact(rect, ui.scope_id().with("brw-main"), Sense::click()).secondary_clicked() {
            right_click(ui, &self.picked, None, On::Shown(folder.clone()), clicks);
        }
        // the path line: what the folder holds. its name is the address's last word, right over this line, and the
        // button that opens it stands at the address's right
        let line = Rect::from_min_size(rect.min, Vec2::new(rect.width(), PATH_LINE));
        painter.rect_filled(Rect::from_min_max(Pos2::new(line.left(), line.bottom() - 1.0), line.max), 0.0, LINE);
        let middle = line.top() + (PATH_LINE - 1.0) / 2.0;
        let shown = self.nav.shown_in_main();
        let holds = match (self.nav.listings.get(&folder), shown.len()) {
            (None, _) => "reading…".to_string(),
            (Some(Err(_)), _) => String::new(),
            (Some(Ok(entries)), 1) => holds(entries),
            // of folders picked together, the videos of them all
            (_, picked) if shown.iter().any(|folder| !self.nav.listings.contains_key(folder)) => format!("reading {picked} folders…"),
            (_, picked) => format!("{} in {picked} folders", if self.nav.cards().next().is_none() { "no video, sound file or image".to_string() } else { holds(self.nav.cards()) }),
        };
        text(&painter, line.left() + 14.0, middle, &holds, font(MONO, 11.5), DIM, line.width() - 28.0);

        // on a network volume, a note that nothing is opened without asking, and at its right the button that asks
        // for the folder's previews, saying how many files they read (fig. 29)
        let mut top = line.bottom();
        // the words want this much across to be read: in a main area too narrow for it there is no note, and the
        // cards keep its room (the previews are asked for in the right-click menu too)
        let words = rect.width() - 28.0 - 3.0 - 24.0;
        if self.nav.volume == Volume::Network && words >= NOTE_LEAST {
            let asked = shown.iter().all(|folder| self.previews.contains(folder));
            let reads: usize = self.nav.cards().filter(|e| nav::makes_pictures(Volume::Network, e, true)).map(nav::files_read).sum();
            let ask = (!asked && reads > 0).then(|| painter.layout_no_wrap(previews_label(reads), font(SANS, 12.0), FG));
            let (head, rest) = network_note(asked, self.asked.iter().any(|f| f.parent().is_some_and(|of| shown.iter().any(|folder| folder == of))));
            let button_size = ask.as_ref().map(|label| Vec2::new(label.size().x + 20.0, 11.5 * 1.5 + 14.0));
            // the button stands beside the words while that leaves them their least, and under them where it does not
            let beside = button_size.is_none_or(|s| words - s.x - 14.0 >= NOTE_LEAST);
            let mut job = LayoutJob::default();
            job.wrap.max_width = words - button_size.filter(|_| beside).map_or(0.0, |s| s.x + 14.0);
            let format = |family: &str, color| TextFormat { font_id: font(family, 12.0), color, line_height: Some(12.0 * 1.5), ..Default::default() };
            job.append(head, 0.0, format("sans-semibold", FG));
            job.append(&rest, 0.0, format(SANS, DIM));
            let galley = painter.layout_job(job);
            // beside each other, the text and the button are centered on each other
            let under = button_size.filter(|_| !beside).map_or(0.0, |s| s.y + 8.0);
            let inside = if beside { galley.size().y.max(button_size.map_or(0.0, |s| s.y)) } else { galley.size().y };
            let note = Rect::from_min_size(Pos2::new(rect.left() + 14.0, top + 14.0), Vec2::new(rect.width() - 28.0, inside + under + 22.0));
            let middle = note.top() + 11.0 + inside / 2.0;
            painter.rect_stroke(note, 0.0, (1.0, LINE), StrokeKind::Inside);
            // fig. 29 draws this edge in amber. amber is kept for a fault in a file, and this is none
            painter.rect_filled(Rect::from_min_size(note.min, Vec2::new(2.0, note.height())), 0.0, GRAY);
            painter.galley(Pos2::new(note.left() + 2.0 + 12.0, middle - galley.size().y / 2.0), galley, DIM);
            if let (Some(label), Some(size)) = (ask, button_size) {
                let at = if beside { Pos2::new(note.right() - 1.0 - 12.0 - size.x, middle - size.y / 2.0) } else { Pos2::new(note.left() + 2.0 + 12.0, note.bottom() - 11.0 - size.y) };
                let at = Rect::from_min_size(at, size);
                if button(ui, &painter, at, "brw-previews", label, false) {
                    clicks.push((Click::Previews(folder.clone()), None));
                }
                // outlined in white, as fig. 29 has it
                painter.rect_stroke(at, 0.0, (1.0, FG), StrokeKind::Inside);
            }
            top = note.bottom();
        }
        self.grid(ui, Rect::from_min_max(Pos2::new(rect.left(), top), rect.max), clicks);
    }

    /// the cards of the folder shown, or of the folders picked together, one folder's after another's, as many
    /// across as fit; the selected one outlined.
    fn grid(&mut self, ui: &egui::Ui, rect: Rect, clicks: &mut Vec<Press>) {
        let painter = ui.painter().with_clip_rect(rect);
        self.take_pictures(ui.ctx());
        if self.grid_of != self.nav.shown_in_main() {
            (self.grid_of, self.grid_scroll, self.revealed) = (self.nav.shown_in_main().to_vec(), 0.0, None);
        }
        let say = |words: &str| text(&painter, rect.left() + 14.0, rect.top() + 14.0 + NAME / 2.0, words, font(SANS, 12.5), DIM, rect.width() - 28.0);
        // a folder shown alone says that it is being read, or why it cannot be; of several, the ones listed show
        match self.grid_of.as_slice() {
            [folder] => match self.nav.listings.get(folder) {
                None => {
                    say("reading…");
                    return self.want(Vec::new());
                }
                Some(Err(why)) => {
                    let why = why.to_lowercase();
                    self.want(Vec::new());
                    return self.cannot_read(ui, rect, &why, clicks);
                }
                Some(Ok(_)) => {}
            },
            _ => {}
        }
        let cards: Vec<&Entry> = self.nav.cards().collect();
        if cards.is_empty() {
            say(if self.grid_of.iter().all(|folder| self.nav.listings.contains_key(folder)) { "no video, sound file or image here" } else { "reading…" });
            return self.want(Vec::new());
        }
        // as many as fit across the main area as it is at the end of a slide, so they do not change rows on the way
        let inner = self.main_wide - 28.0;
        let width = CARD.min(inner).floor().max(1.0);
        let per_row = (((inner + 12.0) / (width + 12.0)).floor() as usize).max(1);
        let thumb = (width * 9.0 / 16.0).round();
        let height = thumb + 6.0 + NAME + 6.0 + SPEC;
        let pitch = height + 14.0;
        let selected = self.nav.main().selected.as_ref();
        let at = selected.and_then(|s| cards.iter().position(|c| &c.path == s));
        // the selected card is outlined in white where the keys act, in gray on the way there
        let current = self.nav.in_grid();
        // a card newly selected is brought into view; otherwise the wheel moves freely
        let mut scroll = self.grid_scroll;
        if let Some(i) = at.filter(|_| self.revealed.as_ref() != selected) {
            scroll = reveal(scroll, 14.0 + (i / per_row) as f32 * pitch, height, rect.height(), 14.0);
        }
        self.revealed = selected.cloned();
        let rows = cards.len().div_ceil(per_row);
        self.grid_scroll = scroll.clamp(0.0, (rows as f32 * pitch + 14.0 - rect.height()).max(0.0));
        self.per_row = per_row;

        // the cards on screen ask for their posters, and the one the pointer rests on for all of its previews first
        let now = ui.input(|i| i.time);
        let (mut wants, mut hovered) = (Vec::new(), false);
        let (mut heard, mut on_sound) = (None, false);
        for (i, card) in cards.iter().enumerate() {
            // on a network volume, whether the previews of the card's own folder were asked for
            let asked = card.path.parent().is_some_and(|folder| self.previews.contains(folder));
            let top = rect.top() + 14.0 + (i / per_row) as f32 * pitch - self.grid_scroll;
            if top + height < rect.top() || top > rect.bottom() {
                continue;
            }
            let area = Rect::from_min_size(Pos2::new(rect.left() + 14.0 + (i % per_row) as f32 * (width + 12.0), top), Vec2::new(width, height));
            let response = ui.interact(area.intersect(rect), ui.scope_id().with(("brw-card", i)), Sense::click());
            let pictures = self.cards.get(&card.path).filter(|c| c.stamp == stamp(card));
            // the pointer's place across the picture scrubs it. an image alone has no frames to scrub, nor to count
            // (the owner's word, 2026-12-06)
            let still = card.kind == Kind::Clip && browse::is_still(&card.name);
            let scrub = response.hover_pos().filter(|_| !still).map(|p| ((p.x - area.left()) / width).clamp(0.0, 1.0));
            let outline = match (at == Some(i) || self.picked.contains(&card.path), current) {
                (false, _) => (1.0, LINE),
                (true, true) => (2.0, FG),
                (true, false) => (2.0, CARD_PATH),
            };
            let sound = browse::is_sound(&card.name);
            let length = sound.then(|| self.heard_length.as_ref().filter(|(path, _)| path == &card.path).map(|(_, length)| *length));
            draw_card(&painter, area, thumb, card, outline, pictures, scrub, length);
            if response.secondary_clicked() {
                right_click(ui, &self.picked, Some(Click::Card(card.path.clone())), On::File(card.path.clone()), clicks);
            }
            if response.clicked() {
                // with shift or control held the card is picked with the others; a plain press selects it alone
                let (shift, more) = self.held;
                clicks.push(if shift || more { (Click::Pick(card.path.clone(), shift, nav::Focus::Grid), None) } else { (Click::Card(card.path.clone()), Some(Click::Open(card.path.clone()))) });
            }
            if !nav::makes_pictures(self.nav.volume, card, asked) {
                continue;
            }
            // a sound file's card the pointer rests on is heard from where the pointer is across it: opened, as its
            // pictures are, on a local disk or once a network folder's previews are asked for
            if let (true, Some(at)) = (sound, scrub) {
                on_sound = true;
                let wait = rest(&mut self.hear_rest, &card.path, now, HEAR_REST);
                if wait > 0.0 {
                    ui.ctx().request_repaint_after(Duration::from_secs_f64(wait));
                } else {
                    heard = Some((card.path.clone(), at));
                }
            }
            let want = |all| Want { path: card.path.clone(), size: stamp(card).0, modified: stamp(card).1, all, asked };
            if scrub.is_some() && !pictures.is_some_and(|c| c.all) {
                hovered = true;
                // a pointer only crossing the card reads nothing more than its poster
                let wait = rest(&mut self.hover, &card.path, now, REST);
                if wait > 0.0 {
                    ui.ctx().request_repaint_after(Duration::from_secs_f64(wait));
                } else {
                    wants.insert(0, want(true));
                    continue;
                }
            }
            if !pictures.is_some_and(|c| c.poster) {
                wants.push(want(false));
            }
        }
        if !hovered {
            self.hover = None;
        }
        if !on_sound {
            self.hear_rest = None;
        }
        self.heard = heard;
        // the pictures of a folder no longer shown are let go
        self.cards.retain(|path, _| cards.iter().any(|c| &c.path == path));
        if !wants.is_empty() {
            ui.ctx().request_repaint_after(POLL);
        }
        self.want(wants);
    }

    /// the folder shown could not be listed: why, and the places to go to instead.
    fn cannot_read(&self, ui: &egui::Ui, rect: Rect, why: &str, clicks: &mut Vec<Press>) {
        let painter = ui.painter().with_clip_rect(rect);
        let (left, width) = (rect.left() + 14.0, rect.width() - 28.0);
        let mut y = rect.top() + 14.0;
        text(&painter, left, y + NAME / 2.0, "this folder cannot be read", font(MONO_MEDIUM, 11.5), FG, width);
        y += NAME + 6.0;
        let galley = painter.layout(why.to_string(), font(SANS, 12.5), DIM, width);
        let height = galley.size().y;
        painter.galley(Pos2::new(left, y), galley, DIM);
        y += height + 14.0;
        let mut x = left;
        for (i, (place, _)) in self.places.iter().filter(|(p, _)| p.group == Group::Known).enumerate() {
            let label = painter.layout_no_wrap(place.name.clone(), font(SANS, 12.0), FG);
            let size = Vec2::new(label.size().x + 18.0, 25.0);
            if x > left && x + size.x > left + width {
                (x, y) = (left, y + size.y + 6.0);
            }
            if button(ui, &painter, Rect::from_min_size(Pos2::new(x, y), size), ("brw-go", i), label, false) {
                clicks.push((Click::Place(place.path.clone()), None));
            }
            x += size.x + 6.0;
        }
    }

    /// the selected card's metadata: a place for its picture, then its facts, and at the foot what can be done with it.
    fn metadata(&mut self, ui: &egui::Ui, rect: Rect, clicks: &mut Vec<Press>) {
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, PANEL);
        rule(&painter, rect.left(), rect);
        let Some(card) = self.nav.card() else { return };
        let (left, width) = (rect.left() + 1.0 + 14.0, rect.width() - 1.0 - 28.0);
        let reads = nav::reads_metadata(self.nav.volume, card, self.asked.contains(&card.path));
        // at the foot: open, and then on a network volume read metadata until it is read
        // (fig. 29), or for a local file that is on the disk reveal (fig. 28). explorer would read a network folder
        // to show it, so a file there is not revealed
        let foot = rect.bottom() - 12.0 - 25.0;
        let mut x = left;
        let third = match (!reads, self.nav.volume != Volume::Network && !card.away) {
            (true, _) => Some(("read metadata", Click::Read(card.path.clone()))),
            (false, true) => Some(("reveal", Click::Reveal(card.path.clone()))),
            (false, false) => None,
        };
        // with several videos picked the one action opens them all, one after another. export, last, is on them all
        let many = self.picked.len() > 1;
        let first = if many { ("open selected", Click::OpenPicked) } else { ("open", Click::Open(card.path.clone())) };
        let exported = self.export_files();
        let acts = [first].into_iter().chain(third.filter(|_| !many)).chain((!exported.is_empty()).then_some(("export", Click::Export(exported))));
        for (i, (label, click)) in acts.enumerate() {
            let strong = i == 0;
            let galley = painter.layout_no_wrap(label.to_string(), font(SANS, 12.0), if strong { ON_STRONG } else { FG });
            let button_rect = Rect::from_min_size(Pos2::new(x, foot), Vec2::new(galley.size().x + 18.0, 25.0));
            if button(ui, &painter, button_rect, ("brw-act", i), galley, strong) {
                clicks.push((click, None));
            }
            x = button_rect.right() + 6.0;
        }

        let painter = painter.with_clip_rect(Rect::from_min_max(rect.min, Pos2::new(rect.right(), foot - 10.0)));
        self.meta_scroll = self.meta_scroll.clamp(0.0, (self.meta_height - (foot - 10.0 - rect.top())).max(0.0));
        let top = rect.top() + 12.0 - self.meta_scroll;
        let picture = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, (width * 9.0 / 16.0).round()));
        // a video or a sound file plays in its picture (the owner's ask, 2026-12-07): on a network volume the click on
        // it is the asking (adr 0004). images and sequences do not, nor a file that would have to be downloaded first
        let plays = nav::plays(card) && !card.away;
        self.mini_on = plays.then(|| card.path.clone());
        let mini = self.mini.as_ref().filter(|mini| mini.path == card.path);
        if let Some(((w, h), pixels)) = self.mini_pixels.take() {
            let image = egui::ColorImage::from_rgb([w as usize, h as usize], &pixels);
            match &mut self.mini_picture {
                Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                None => self.mini_picture = Some(ui.ctx().load_texture("mini player", image, egui::TextureOptions::LINEAR)),
            }
        }
        let poster = self.cards.get(&card.path).filter(|c| c.stamp == stamp(card)).and_then(|c| c.shown(None)).map(|(_, poster)| poster);
        match self.mini_picture.as_ref().filter(|_| mini.is_some()).or(poster) {
            Some(shown) => draw_picture(&painter, picture, shown),
            None => {
                painter.rect_filled(picture, 0.0, PLAIN);
            }
        }
        painter.rect_stroke(picture, 0.0, (1.0, LINE), StrokeKind::Outside);
        if plays {
            // a click plays or pauses; while it plays, the glyph is away but under the pointer, where it pauses
            let response = ui.interact(picture.intersect(painter.clip_rect()), ui.scope_id().with("brw-mini"), Sense::click());
            if response.clicked() {
                self.mini_click = true;
                ui.ctx().request_repaint();
            }
            // how far along it is: a thin line along the picture's foot, filled from the left, not the upright
            // line a card's scrub has (the owner, 2026-12-07)
            if let Some(place) = mini.and_then(|mini| mini.place) {
                painter.rect_filled(Rect::from_min_max(Pos2::new(picture.left(), picture.bottom() - PLAYED), Pos2::new(picture.left() + place * picture.width(), picture.bottom())), 0.0, Color32::WHITE);
            }
            let playing = mini.is_some_and(|mini| mini.playing);
            if !playing || response.hovered() {
                let mark = Rect::from_center_size(picture.center(), Vec2::splat(32.0));
                painter.rect_filled(mark, 0.0, BADGE_BACK);
                icons::draw_sized(&painter, mark.center(), 16.0, if playing { Icon::Pause } else { Icon::Play }, BADGE);
            }
        }
        let now = ui.input(|i| i.time);
        let waited = self.reading.as_ref().filter(|(on, _)| on == &card.path).map(|(_, since)| now - since);
        let groups = match self.read.get(&card.path).filter(|_| reads) {
            Some(Ok(meta)) => read_facts(card, meta),
            read => {
                let rest = match read {
                    _ if !reads && card.away => Some(fact("everything else", "not read: the file is not on this disk, and reading it downloads it.".to_string(), Tone::Assumed)),
                    _ if !reads => Some(fact("everything else", "not read. opening the file reads it.".to_string(), Tone::Assumed)),
                    // not amber: a file locked or out of reach is no fault of the file's
                    Some(Err(why)) => {
                        let why = why.strip_prefix(&format!("{}: ", card.path.to_string_lossy())).unwrap_or(why);
                        Some(fact("everything else", format!("could not be read: {}", why.to_lowercase()), Tone::Assumed))
                    }
                    _ if waited.is_some_and(|waited| waited >= SLOW) => Some(fact("everything else", "reading…".to_string(), Tone::Assumed)),
                    _ => {
                        if let Some(waited) = waited {
                            ui.ctx().request_repaint_after(Duration::from_secs_f64(SLOW - waited));
                        }
                        None
                    }
                };
                std::iter::once(listed_facts(card)).chain(rest.map(|row| vec![row])).collect()
            }
        };
        let bottom = rows(&painter, left, picture.bottom() + 10.0, width, &groups);
        self.meta_height = bottom - top + 12.0;
    }

    /// what the right-click menu offers for what it is on: what the browser does with that thing, and only what
    /// applies to it here (reveal is not offered on a network volume, where explorer would read the folder to show it).
    fn menu_rows(&self, on: &On) -> Vec<MenuRow> {
        let local = self.nav.volume != Volume::Network;
        let reveal = super::REVEAL;
        let mut rows: Vec<MenuRow> = Vec::new();
        match on {
            On::File(file) => {
                let Some(entry) = file.parent().and_then(|folder| self.nav.entries(folder).iter().find(|e| &e.path == file)) else { return rows };
                // one of several picked: enter plays them all, and open is this one alone
                let many = self.picked.len() > 1 && self.picked.contains(file);
                if is_card(entry) {
                    rows.push(("open", if many { "" } else { "enter" }, Click::Open(file.clone()), None));
                    rows.push((if self.new_tab { "open in this tab" } else { "open in a new tab" }, "", Click::OpenIn(file.clone(), !self.new_tab), None));
                }
                // its words name what is picked (`said`)
                if many {
                    rows.push(("play the picked", "enter", Click::OpenPicked, None));
                }
                if local && !entry.away {
                    rows.push((reveal, "", Click::Reveal(file.clone()), None));
                }
                rows.push(("copy path", "", Click::Copy(file.clone()), None));
                if is_card(entry) && !nav::reads_metadata(self.nav.volume, entry, self.asked.contains(file)) {
                    rows.push(("read metadata", "", Click::Read(file.clone()), None));
                }
                // after a rule: what export takes of what is picked, or of this one. its words say how many (`said`)
                let exported = self.exportable(if many { self.picked_in_order() } else { vec![file.clone()] });
                if is_card(entry) && !exported.is_empty() {
                    rows.push(("export", "ctrl E", Click::Export(exported), None));
                }
            }
            On::Folder(folder) | On::Shown(folder) => {
                let shown = matches!(on, On::Shown(_));
                if !shown {
                    rows.push(("open", "right", Click::Enter, None));
                }
                // the folder shown is listed: with no video of its own it has nothing to play but its subfolders'
                if !shown || self.nav.cards().next().is_some() {
                    rows.push(("play folder", "shift enter", Click::PlayFolder(folder.clone()), None));
                }
                // with folders picked together in it, the folder shown plays their own videos and nothing deeper
                if !shown || self.nav.shown_in_main().len() == 1 {
                    rows.push(("play with subfolders", "ctrl shift enter", Click::PlayTree(folder.clone()), None));
                }
                if shown {
                    rows.push(("read again", "f5", Click::Refresh, None));
                }
                if local {
                    rows.push((reveal, "", Click::Reveal(folder.clone()), None));
                }
                rows.push(("copy path", "", Click::Copy(folder.clone()), None));
                // of the folder shown, the previews are those of the folders its cards are from
                let of = if shown { self.nav.shown_in_main() } else { std::slice::from_ref(folder) };
                if !local && !of.iter().all(|folder| self.previews.contains(folder)) {
                    rows.push(("make previews", "", Click::Previews(folder.clone()), None));
                }
                if shown {
                    rows.extend(VIEWS.map(|(view, words, _)| (words, "", Click::View(view), Some(view == self.nav.view))));
                }
            }
        }
        rows
    }

    /// the right-click menu (the owner's ask, 2026-11-25), drawn as the player's own: at the pointer where it was
    /// asked for and kept inside `room` by its size when it was last drawn, a row each with its key at the right where
    /// it has one, and the views after a rule. a row chosen does what it says; that, a press outside it and esc put it
    /// away.
    fn menu(&mut self, ui: &egui::Ui, room: Rect, clicks: &mut Vec<Press>) {
        let Some((on, corner)) = self.menu.clone() else { return };
        if ui.input(|i| i.pointer.any_pressed()) && !ui.ctx().pointer_latest_pos().is_some_and(|p| self.menu_rect.contains(p)) {
            self.menu = None;
            return;
        }
        // what it was on is gone from its folder, read again
        let rows = self.menu_rows(&on);
        if rows.is_empty() {
            self.menu = None;
            return;
        }
        let last = self.menu_rect;
        let at = Pos2::new(corner.x.min(room.right() - last.width()).max(room.left()), corner.y.min(room.bottom() - last.height()).max(room.top()));
        let mut chosen = None;
        let rows: Vec<(String, MenuRow)> = rows.into_iter().map(|row| (self.said(&row), row)).collect();
        let width = rows.iter().map(|(words, (_, key, _, view))| menu_wide(ui.painter(), words, key, *view)).fold(MENU_WIDTH, f32::max);
        let drawn = widgets::menu(ui, "brw-menu", at, Align2::LEFT_TOP, width, 1.0, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut ruled = false;
            for (i, (words, row)) in rows.into_iter().enumerate() {
                let (_, key, click, view) = row;
                // the views, and export, each after a rule
                if (view.is_some() && !std::mem::replace(&mut ruled, true)) || matches!(click, Click::Export(_)) {
                    let rule = widgets::row(ui, 9.0);
                    ui.painter().rect_filled(Rect::from_min_size(Pos2::new(rule.left(), rule.center().y), Vec2::new(rule.width(), 1.0)), 0.0, LINE);
                }
                let row = widgets::row(ui, MENU_ROW);
                let response = ui.interact(row, ui.scope_id().with(("brw-menu-row", i)), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(row, 3.0, HOVER);
                }
                let family = if view == Some(true) { "sans-semibold" } else { SANS };
                let galley = ui.painter().layout_no_wrap(words, font(family, 12.0), FG);
                ui.painter().galley(Pos2::new(row.left() + 6.0, text_top(ui.painter(), font(family, 12.0), row.center().y)), galley, FG);
                if !key.is_empty() {
                    widgets::key_cap(ui, Pos2::new(row.right() - 6.0, row.center().y), key, false, DIM);
                }
                if response.clicked() {
                    chosen = Some(click);
                }
            }
        });
        // a menu of another size than the last is kept inside the room from the next pass
        if drawn.size() != last.size() {
            ui.ctx().request_repaint();
        }
        self.menu_rect = drawn;
        if let Some(click) = chosen {
            self.menu = None;
            clicks.push((click, None));
        }
    }
}

/// how wide the right-click menu has to be for a row: its border and padding 26, the row's insets 6 each side, its
/// words, and 12 at least before its key. the menu is MENU_WIDTH, and wider for a row that names many kinds of file
fn menu_wide(painter: &Painter, words: &str, key: &str, view: Option<bool>) -> f32 {
    let family = if view == Some(true) { "sans-semibold" } else { SANS };
    let wide = painter.layout_no_wrap(words.to_string(), font(family, 12.0), FG).size().x;
    let cap = if key.is_empty() { 0.0 } else { painter.layout_no_wrap(key.to_string(), font(MONO_MEDIUM, 10.0), DIM).size().x + 10.0 };
    26.0 + 6.0 + wide + 12.0 + cap + 6.0
}

/// `one` of `all`, the videos or the folders that can be picked together, pressed with control held: one more picked,
/// or one less, the one `selected` being the first. with shift (`run`): all from the one last pressed (`anchor`), else
/// the one selected, to this one, in the order `all` has them. false when it is none of them.
fn pick_among(all: &[PathBuf], picked: &mut Vec<PathBuf>, anchor: &mut Option<PathBuf>, selected: Option<PathBuf>, one: &PathBuf, run: bool) -> bool {
    let Some(to) = all.iter().position(|a| a == one) else { return false };
    let selected = selected.filter(|s| all.contains(s));
    if run {
        let from = anchor.clone().filter(|a| all.contains(a)).or(selected).and_then(|a| all.iter().position(|of| *of == a)).unwrap_or(0);
        *anchor = Some(all[from].clone());
        *picked = all[from.min(to)..=from.max(to)].to_vec();
    } else {
        if picked.is_empty() {
            picked.extend(selected);
        }
        match picked.iter().position(|p| p == one) {
            Some(at) => drop(picked.remove(at)),
            None => picked.push(one.clone()),
        }
        *anchor = Some(one.clone());
    }
    true
}

/// a right click on something the menu can be on: a row or a card is selected first, as a press selects it, unless it
/// is one of several videos picked together, which stay picked; then the menu opens at the pointer.
fn right_click(ui: &egui::Ui, picked: &[PathBuf], select: Option<Click>, on: On, clicks: &mut Vec<Press>) {
    let kept = matches!(&on, On::File(file) if picked.len() > 1 && picked.contains(file));
    clicks.extend(select.filter(|_| !kept).map(|click| (click, None)));
    if let Some(at) = ui.ctx().pointer_latest_pos() {
        clicks.push((Click::Menu(on, at), None));
    }
}

/// how long the selection has still to rest on `file` before it is read: `REST` from when it got there.
/// the folders from the top of a drive or share down to `folder`, each with the name the address shows for it.
fn crumbs(folder: &Path) -> Vec<(String, PathBuf)> {
    let mut down: Vec<&Path> = folder.ancestors().filter(|above| !above.as_os_str().is_empty()).collect();
    down.reverse();
    down.into_iter().map(|at| (browse::name_of(at), at.to_path_buf())).collect()
}

/// the buttons at the address's right end: the view's 6 in from it, as back is from its left, and the sort's beside it
fn right_buttons(address: Rect) -> (Rect, Rect) {
    let middle = address.top() + (PATH_LINE - 1.0) / 2.0;
    let view = Rect::from_min_size(Pos2::new(address.right() - 6.0 - ICON_BUTTON.x, middle - ICON_BUTTON.y / 2.0), ICON_BUTTON);
    (view, view.translate(Vec2::new(-ICON_BUTTON.x - 2.0, 0.0)))
}

/// the sort as its button's tooltip says it: "sort: date modified, descending"
fn sort_words(sort: Sort) -> String {
    let by = browse::SORTS.iter().find(|(_, by)| *by == sort.by).map_or("", |(words, _)| words);
    let way = browse::WAYS.iter().find(|(_, descending)| *descending == sort.descending).map_or("", |(words, _)| words);
    format!("sort: {by}, {way}")
}

/// what was typed into the address: a path, as typed or as the system's file browser copies one, in quotes. none
/// when nothing was.
fn typed(text: &str) -> Option<PathBuf> {
    let path = text.trim().trim_matches('"').trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn rest(resting: &mut Option<(PathBuf, f64)>, file: &Path, now: f64, wanted: f64) -> f64 {
    match resting {
        Some((on, since)) if on.as_path() == file => (wanted - (now - *since)).max(0.0),
        _ => {
            *resting = Some((file.to_path_buf(), now));
            wanted
        }
    }
}

fn list(folder: &Path) -> Listing {
    let mut entries = browse::list(folder).map_err(|e| e.to_string())?;
    browse::read_added(folder, &mut entries);
    Ok(entries)
}

fn read_meta(file: &Path) -> Result<Meta, String> {
    Meta::read_known(&file.to_string_lossy())
}

/// a scroll that keeps the span from `top`, `height` high, inside a view `view` high with `pad` to spare, moving as
/// little as it can.
fn reveal(scroll: f32, top: f32, height: f32, view: f32, pad: f32) -> f32 {
    scroll.max(top + height + pad - view).min(top - pad)
}

/// one line of text, its left at `left` and centered on `middle`, cut at the end to `width`. returns its width.
fn text(painter: &Painter, left: f32, middle: f32, words: &str, font_id: FontId, color: Color32, width: f32) -> f32 {
    let mut job = LayoutJob::simple_singleline(words.to_string(), font_id, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    let galley = painter.layout_job(job);
    let width = galley.size().x;
    painter.galley(Pos2::new(left, top_of(painter, &galley, middle)), galley, color);
    width
}

/// where the top of a line already laid out goes for it to look centered on `middle`: by its figures (`text_top`),
/// not by its box
fn top_of(painter: &Painter, galley: &Galley, middle: f32) -> f32 {
    galley.job.sections.first().map_or(middle - galley.size().y / 2.0, |s| text_top(painter, s.format.font_id.clone(), middle))
}

/// small text with its letters spaced out, as the design's labels have it
fn spaced(painter: &Painter, words: &str, font_id: FontId, spacing: f32, color: Color32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(words, 0.0, TextFormat { font_id, color, extra_letter_spacing: spacing, ..Default::default() });
    painter.layout_job(job)
}

/// a rule one unit wide down `rect` at `x`
fn rule(painter: &Painter, x: f32, rect: Rect) {
    painter.rect_filled(Rect::from_min_max(Pos2::new(x, rect.top()), Pos2::new(x + 1.0, rect.bottom())), 0.0, LINE);
}

/// an outlined button with its label 9 in from the left (8 for a small one), filled when `strong`. true when clicked.
fn button(ui: &egui::Ui, painter: &Painter, rect: Rect, name: impl std::hash::Hash + std::fmt::Debug, label: Arc<Galley>, strong: bool) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(name), Sense::click());
    if strong {
        painter.rect_filled(rect, 0.0, STRONG);
    } else if response.hovered() {
        painter.rect_filled(rect, 0.0, HOVER);
    }
    painter.rect_stroke(rect, 0.0, (1.0, if strong { STRONG } else { LINE }), StrokeKind::Inside);
    let pad = if rect.height() < 27.0 { 8.0 } else { 9.0 };
    painter.galley(Pos2::new(rect.left() + 1.0 + pad, top_of(painter, &label, rect.center().y)), label, FG);
    response.clicked()
}

/// a picture at its own shape, as large as fits in `rect`, on black
fn draw_picture(painter: &Painter, rect: Rect, picture: &egui::TextureHandle) {
    painter.rect_filled(rect, 0.0, Color32::BLACK);
    let size = picture.size_vec2();
    let fitted = Rect::from_center_size(rect.center(), size * (rect.width() / size.x).min(rect.height() / size.y));
    painter.image(picture.id(), fitted, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
}

/// how thick the line along the foot of the mini player's picture is
const PLAYED: f32 = 2.0;

/// a place in a file (0 to 1) across its picture: a white line 1 px wide, as a card's scrub draws it
fn place_line(painter: &Painter, picture: Rect, at: f32) {
    let x = picture.left() + at * (picture.width() - 1.0);
    painter.rect_filled(Rect::from_min_max(Pos2::new(x, picture.top()), Pos2::new(x + 1.0, picture.bottom())), 0.0, Color32::WHITE);
}

/// a card: its picture, or until there is one the file's type in the middle of a plain one (the design's plain
/// card), with `outline` round it; a sequence's marks at the top right; then the name and what the listing says of
/// the file. while the pointer scrubs it (`scrub`, 0 to 1 across), a line marks the place and the frame shown is named.
/// `length`: for a sound file's card, its length in seconds while it is heard, for the place under the pointer to be
/// said as a time
fn draw_card(painter: &Painter, area: Rect, thumb: f32, entry: &Entry, outline: (f32, Color32), pictures: Option<&Card>, scrub: Option<f32>, length: Option<Option<f64>>) {
    let picture = Rect::from_min_size(area.min, Vec2::new(area.width(), thumb));
    match pictures.and_then(|c| c.shown(scrub)) {
        Some((frame, shown)) => {
            draw_picture(painter, picture, shown);
            if let Some(at) = scrub {
                place_line(painter, picture, at);
                // a sound file's one picture has no frames to count: the place is its time, once its length is known
                let said = match length {
                    None => Some(format!("{frame:06}")),
                    Some(length) => length.map(|length| super::clock_of(at as f64 * length)),
                };
                if let Some(said) = said {
                    let galley = painter.layout_no_wrap(said, font(MONO_MEDIUM, 10.0), FG);
                    let label = Rect::from_min_size(Pos2::new(picture.left() + 4.0, picture.bottom() - 4.0 - 16.0), Vec2::new(galley.size().x + 8.0, 16.0));
                    painter.rect_filled(label, 0.0, BADGE_BACK);
                    painter.galley(Pos2::new(label.left() + 4.0, top_of(painter, &galley, label.center().y)), galley, FG);
                }
            }
        }
        None => {
            painter.rect_filled(picture, 0.0, PLAIN);
            let kind = Path::new(&entry.name).extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
            let galley = spaced(painter, &kind, font(MONO_MEDIUM, 11.0), 1.54, PLAIN_TEXT);
            painter.galley(Pos2::new(picture.center().x - galley.size().x / 2.0, top_of(painter, &galley, picture.center().y)), galley, PLAIN_TEXT);
        }
    }
    // the outline's outer edge is where a plain card's 1 is, however thick: a card selected grows by not a pixel
    painter.rect_stroke(picture.expand(1.0 - outline.0 / 2.0), 0.0, outline, StrokeKind::Middle);
    if let Kind::Sequence { missing, .. } = &entry.kind {
        // from the right: the missing frames, a fault in amber, then the sequence's own mark
        let mut right = picture.right() - 4.0;
        let marks = [(!missing.is_empty()).then(|| (format!("{} missing", missing.len()), AMBER)), Some(("seq".to_string(), BADGE))];
        for (words, color) in marks.into_iter().flatten() {
            let galley = spaced(painter, &words, font(MONO_MEDIUM, 9.0), 0.54, color);
            let mark = Rect::from_min_size(Pos2::new(right - galley.size().x - 8.0, picture.top() + 4.0), Vec2::new(galley.size().x + 8.0, 15.0));
            painter.rect_filled(mark, 0.0, BADGE_BACK);
            painter.galley(Pos2::new(mark.center().x - galley.size().x / 2.0, top_of(painter, &galley, mark.center().y)), galley, color);
            right = mark.left() - 3.0;
        }
    }
    // a video with sound in it says so at the foot of its picture, across from where a scrub counts its frames (the
    // owner, 2026-12-07). no mark is no word either way: a file not yet opened for a picture is not known
    if pictures.is_some_and(|c| c.sound) {
        let mark = Rect::from_min_size(Pos2::new(picture.right() - 4.0 - 20.0, picture.bottom() - 4.0 - 16.0), Vec2::new(20.0, 16.0));
        painter.rect_filled(mark, 0.0, BADGE_BACK);
        icons::draw_sized(painter, mark.center(), 12.0, Icon::Sound, BADGE);
    }
    let name = cut_middle(painter, &entry.name, font(MONO_MEDIUM, 11.5), FG, area.width());
    painter.galley(Pos2::new(area.left(), top_of(painter, &name, picture.bottom() + 6.0 + NAME / 2.0)), name, FG);
    let (spec, fault) = spec(entry);
    text(painter, area.left(), picture.bottom() + 6.0 + NAME + 6.0 + SPEC / 2.0, &spec, font(MONO, 10.5), if fault { AMBER } else { DIM }, area.width());
}

/// what a card says under its name, from the listing: its size and when it was last written, and for a sequence how
/// many of its frames are there and its size, with no date, which would not fit beside them (it is in the metadata
/// column). true when frames are missing, which is a fault in the file.
fn spec(entry: &Entry) -> (String, bool) {
    let mut parts = Vec::new();
    let mut fault = false;
    if let Kind::Sequence { first, last, missing, .. } = &entry.kind {
        let total = last - first + 1;
        fault = !missing.is_empty();
        parts.push(if fault { format!("{} of {total}", total - missing.len() as u64) } else { format!("{total} frames") });
    }
    parts.extend(entry.size.map(short_size));
    parts.extend(entry.modified.filter(|_| !matches!(entry.kind, Kind::Sequence { .. })).map(|t| when(t, true)));
    (parts.join(" · "), fault)
}

/// what a folder holds, as the path line says it: "4 folders · 3 videos · 1 sequence · 2 images · 2 sound files"
fn holds<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> String {
    let entries: Vec<&Entry> = entries.into_iter().collect();
    if entries.is_empty() {
        return "empty".to_string();
    }
    let folders = entries.iter().filter(|e| e.kind == Kind::Folder).count();
    let folders = (folders > 0).then(|| format!("{folders} folder{}", if folders == 1 { "" } else { "s" }));
    folders.into_iter().chain(Kinds::of(entries.iter().copied()).each()).collect::<Vec<_>>().join(" · ")
}

/// the kinds of file the path line counts, in its order: each as one, and as several
const KINDS: [(&str, &str); 4] = [("video", "videos"), ("sequence", "sequences"), ("image", "images"), ("sound file", "sound files")];

/// which of `KINDS` an entry is: none for a folder, or a file that is not media
fn kind_of(entry: &Entry) -> Option<usize> {
    match entry.kind {
        Kind::Sequence { .. } => Some(1),
        Kind::Clip if browse::is_sound(&entry.name) => Some(3),
        Kind::Clip if browse::is_still(&entry.name) => Some(2),
        Kind::Clip => Some(0),
        _ => None,
    }
}

/// how many of each of `KINDS` some files are, for the words that name them exactly (the owner, 2026-12-08: "accuracy
/// is critical here")
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Kinds(pub(crate) [usize; 4]);

impl Kinds {
    fn of<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Kinds {
        let mut kinds = Kinds::default();
        for kind in entries.into_iter().filter_map(kind_of) {
            kinds.0[kind] += 1;
        }
        kinds
    }

    /// each kind there is with its count, in the path line's order: "1 video", "3 images"
    fn each(self) -> impl Iterator<Item = String> {
        self.0.into_iter().zip(KINDS).filter(|(n, _)| *n > 0).map(|(n, (one, several))| format!("{n} {}", if n == 1 { one } else { several }))
    }

    /// what they are, counted: "3 images", "1 video and 2 images", "2 videos, 1 sequence and 3 images"
    pub fn counted(self) -> String {
        listed(self.each().collect())
    }

    /// what they are, each kind as one or several as it has them: "images", "video and images", "videos, image and
    /// sound files"
    pub fn named(self) -> String {
        listed(self.0.into_iter().zip(KINDS).filter(|(n, _)| *n > 0).map(|(n, (one, several))| (if n == 1 { one } else { several }).to_string()).collect())
    }
}

/// which of `KINDS` a file is by its name alone, for one no listing has: never a sequence, which only a listing finds
fn named_kind(file: &Path) -> Option<usize> {
    let name = file.to_string_lossy();
    if browse::is_sound(&name) {
        Some(3)
    } else if browse::is_still(&name) {
        Some(2)
    } else {
        browse::is_media(&name).then_some(0)
    }
}

/// "a", "a and b", "a, b and c"
fn listed(mut parts: Vec<String>) -> String {
    match parts.pop() {
        None => String::new(),
        Some(last) if parts.is_empty() => last,
        Some(last) => format!("{} and {last}", parts.join(", ")),
    }
}

/// what the note on a network folder says, in bold and then plain: whether its previews were asked for, and whether
/// a file of it was opened or read
fn network_note(previews: bool, opened: bool) -> (&'static str, String) {
    let (head, rest) = match (previews, opened) {
        (true, _) => ("network folder: previews asked for.", "posters are read from the files here, and a card's previews when the pointer rests on it"),
        (false, true) => ("network folder: look-only.", "only the files you asked for have been opened"),
        (false, false) => ("network folder: look-only.", "nothing here has been opened"),
    };
    (head, format!(" {rest}. names, sizes and dates come from the folder listing."))
}

/// the button that asks for a network folder's previews, with how many files they read
fn previews_label(reads: usize) -> String {
    format!("make previews · reads {reads} file{}", if reads == 1 { "" } else { "s" })
}

/// a recent folder as the sidebar names it: the folder above it, then its own name ("delivery_2026-11-20 / wall").
/// where that does not `fit`, the folder above is cut short first, so the folder's own name stays.
fn recent_name(folder: &Path, fits: impl Fn(&str) -> bool) -> String {
    let own = browse::name_of(folder);
    let Some(up) = folder.parent().map(browse::name_of) else { return own };
    let up: Vec<char> = up.chars().collect();
    let cut = |keep: usize| if keep == up.len() { format!("{} / {own}", String::from_iter(&up)) } else { format!("{}… / {own}", String::from_iter(&up[..keep])) };
    (0..=up.len()).rev().map(cut).find(|name| fits(name)).unwrap_or_else(|| cut(0))
}

fn fact(label: &'static str, value: String, tone: Tone) -> Row {
    Row { label, value, tone }
}

/// what the folder listing says of a file: its name, a sequence's frames, its size and when it was last written. the
/// frames a sequence has no file for are named by their files' numbers, the first eight of them
fn listed_facts(entry: &Entry) -> Vec<Row> {
    let mut rows = vec![fact("file", entry.name.clone(), Tone::Plain)];
    if let Kind::Sequence { first, last, missing, pad } = &entry.kind {
        let total = last - first + 1;
        let named: Vec<String> = missing.iter().take(8).map(|n| format!("{n:0pad$}", pad = *pad)).collect();
        let more = if missing.len() > 8 { " and more" } else { "" };
        rows.push(match missing.len() as u64 {
            0 => fact("frames", total.to_string(), Tone::Plain),
            n => fact("frames", format!("{} of {total} · {n} missing: {}{more}", total - n, named.join(", ")), Tone::Fault),
        });
    }
    rows.extend(entry.size.map(|s| fact("size", short_size(s), Tone::Plain)));
    rows.extend(entry.modified.map(|t| fact("modified", when(t, false), Tone::Plain)));
    rows
}

/// the metadata column's facts once the file is read. the listing's own come first and stand exactly as they did
/// before the read (the owner, 2026-12-08: nothing in the column shifts or flashes as a file loads): of the file's
/// place the read adds only what the listing does not say, its container, and its own groups go under them. a
/// sequence's card stands for the whole sequence, so its picture's facts say which file they were read from, and the
/// reader's own rows on the sequence and its missing frames, which are about that one file, are left out
fn read_facts(entry: &Entry, read: &Meta) -> Vec<Vec<Row>> {
    let sequence = matches!(entry.kind, Kind::Sequence { .. });
    let mut groups = read.groups.iter();
    let place = groups.next().into_iter().flatten().filter(|row| !["file", "modified", "path"].contains(&row.label)).cloned();
    let listed = listed_facts(entry).into_iter().chain(place).collect();
    let mut rest: Vec<Vec<Row>> = groups.map(|group| group.iter().filter(|row| !sequence || !["sequence", "missing"].contains(&row.label)).cloned().collect()).collect();
    if let Some(picture) = rest.first_mut().filter(|_| sequence) {
        picture.insert(0, fact("read from", browse::name_of(&entry.path), Tone::Plain));
    }
    std::iter::once(listed).chain(rest).collect()
}

/// the metadata column's facts, each label beside its value, with a rule between groups. a value's first part is
/// bright and what follows its first " · " dim; a fault is amber, an assumption dim. returns where they end.
fn rows(painter: &Painter, left: f32, mut y: f32, width: f32, groups: &[Vec<Row>]) -> f32 {
    // names and values mono; what the file does not say, and a fault, are sentences, in archivo
    let format = |color| TextFormat { font_id: font(MONO, 11.5), color, line_height: Some(META_LINE), ..Default::default() };
    let words = |color| TextFormat { font_id: font(SANS, 12.0), color, line_height: Some(META_LINE), ..Default::default() };
    for (g, group) in groups.iter().enumerate() {
        if g > 0 {
            painter.rect_filled(Rect::from_min_size(Pos2::new(left, y + 2.0), Vec2::new(width, 1.0)), 0.0, LINE);
            y += 2.0 + 1.0 + 2.0 + 5.0;
        }
        // not the file's path: the address says where it is, and the row over this one its name
        for row in group.iter().filter(|row| row.label != "path") {
            let mut label = LayoutJob::default();
            label.wrap.max_width = 86.0;
            label.append(row.label, 0.0, format(DIM));
            let mut value = LayoutJob::default();
            value.wrap.max_width = width - 96.0;
            match row.tone {
                Tone::Fault => value.append(&format!("! {}", row.value), 0.0, words(AMBER)),
                Tone::Assumed => value.append(&row.value, 0.0, words(DIM)),
                Tone::Plain => match row.value.split_once(" · ") {
                    Some((first, rest)) => {
                        value.append(first, 0.0, format(FG));
                        value.append(&format!(" · {rest}"), 0.0, format(DIM));
                    }
                    None => value.append(&row.value, 0.0, format(FG)),
                },
            }
            let (label, value) = (painter.layout_job(label), painter.layout_job(value));
            let height = label.size().y.max(value.size().y);
            painter.galley(Pos2::new(left, y), label, DIM);
            painter.galley(Pos2::new(left + 96.0, y), value, FG);
            y += height + 5.0;
        }
    }
    y - 5.0
}

/// a size to three figures in decimal units, as a card gives it: "4.82 GB"
pub(super) use crate::media::meta::size as short_size;

/// a time from the listing to the minute, in utc: the time zone is not read (as in media/meta.rs, whose own date
/// formatter is private to it). `short`, as a card has it, is the year's last two figures and no "utc", so the hour
/// shows in a card's width beside the size (the owner, 2026-12-08): "26-12-09 01:55".
fn when(t: SystemTime, short: bool) -> String {
    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // days to a civil date (howard hinnant's algorithm), with years starting in march so leap days fall last
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    if short {
        return format!("{:02}-{month:02}-{day:02} {:02}:{:02}", year.rem_euclid(100), rest / 3600, rest / 60 % 60);
    }
    format!("{year}-{month:02}-{day:02} {:02}:{:02} utc", rest / 3600, rest / 60 % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_once_the_selection_rests_on_it() {
        let mut resting = None;
        let (a, b) = (Path::new("a.mov"), Path::new("b.mov"));
        assert_eq!(rest(&mut resting, a, 10.0, REST), REST);
        // passing on to the next card starts over, so an arrow held down reads none of the cards it passes
        assert_eq!(rest(&mut resting, b, 10.1, REST), REST);
        assert!(rest(&mut resting, b, 10.1 + REST / 2.0, REST) > 0.0);
        assert_eq!(rest(&mut resting, b, 11.0, REST), 0.0);
    }

    /// the address names every folder from the top of the drive or share down to the one shown, and each goes to
    /// its own folder. what is typed into it is a path as typed, or as the system's file browser copies one, in
    /// quotes; nothing typed is nowhere to go.
    #[test]
    fn the_address_is_every_folder_from_the_top_down() {
        let top = if cfg!(windows) { r"C:\" } else { "/" };
        let folder = Path::new(top).join("delivery").join("wall");
        let named: Vec<(String, PathBuf)> = crumbs(&folder);
        assert_eq!(named.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), [if cfg!(windows) { "C:" } else { "/" }, "delivery", "wall"]);
        assert_eq!(named.iter().map(|(_, to)| to.clone()).collect::<Vec<_>>(), [PathBuf::from(top), Path::new(top).join("delivery"), folder.clone()]);
        assert_eq!(typed("  \"D:\\renders out\\wall\"  "), Some(PathBuf::from(r"D:\renders out\wall")));
        assert_eq!(typed("shots"), Some(PathBuf::from("shots")));
        assert_eq!((typed(""), typed("  \"\" ")), (None, None));
        #[cfg(windows)]
        assert_eq!(crumbs(Path::new(r"\\nas\renders\wall")).iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), [r"\\nas\renders", "wall"]);
    }

    #[test]
    fn a_card_says_what_the_listing_says() {
        let at = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        assert_eq!((when(at, false), when(at, true)), ("2023-11-14 22:13 utc".to_string(), "23-11-14 22:13".to_string()));
        assert_eq!(when(UNIX_EPOCH + Duration::from_secs(951_782_400), false), "2000-02-29 00:00 utc");
        assert_eq!((short_size(4_820_000_000), short_size(86_000_000), short_size(512)), ("4.82 GB".into(), "86.0 MB".into(), "512 B".into()));
        let clip = Entry { name: "a.mov".into(), path: "a.mov".into(), kind: Kind::Clip, size: Some(4_820_000_000), modified: Some(at), created: None, added: None, away: false, link: false };
        assert_eq!(spec(&clip), ("4.82 GB · 23-11-14 22:13".to_string(), false));
        // the longest a file's own line gets, a size of three figures and a point or of three bytes, fits a card
        // whole, so its hour and minute are read
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        for bytes in [999, 86_000_000, 999_000_000_000_000] {
            let line = spec(&Entry { name: "a.mov".into(), path: "a.mov".into(), kind: Kind::Clip, size: Some(bytes), modified: Some(at), created: None, added: None, away: false, link: false }).0;
            let mut wide = 0.0;
            ctx.run_ui(egui::RawInput::default(), |ui| wide = ui.painter().layout_no_wrap(line.clone(), font(MONO, 10.5), DIM).size().x).textures_delta.clear();
            assert!(wide <= CARD, "{line} is {wide} wide");
        }
        let seq = Entry { name: "s.[0001-0240].exr".into(), path: "s.0001.exr".into(), kind: Kind::Sequence { first: 1, last: 240, missing: vec![7, 9], pad: 4 }, size: None, modified: None, created: None, added: None, away: false, link: false };
        assert_eq!(spec(&seq), ("238 of 240".to_string(), true));
        // a sequence that has a size and a date says its frames and its size, and fits
        let run = Entry { name: "s.[0001-0240].exr".into(), path: "s.0001.exr".into(), kind: Kind::Sequence { first: 1, last: 240, missing: vec![], pad: 4 }, size: Some(622_000_000), modified: Some(at), created: None, added: None, away: false, link: false };
        assert_eq!(spec(&run), ("240 frames · 622 MB".to_string(), false));
        assert_eq!(listed_facts(&seq)[1].value, "238 of 240 · 2 missing: 0007, 0009");
        assert_eq!(holds(&[clip, seq]), "1 video · 1 sequence");
        // a sound file is a card of its own kind, counted apart from the videos
        let made = |name: &str, kind: Kind| Entry { name: name.into(), path: name.into(), kind, size: None, modified: None, created: None, added: None, away: false, link: false };
        let named = |names: &[&str]| names.iter().map(|name| made(name, if name.contains('.') { Kind::Clip } else { Kind::Folder })).collect::<Vec<_>>();
        assert_eq!(holds(&named(&["a.mov", "b.mp4", "c.wav", "d.MP3"])), "2 videos · 2 sound files");
        assert_eq!(holds(&named(&["a.wav", "b.flac", "c.m4a"])), "3 sound files");
        // an image alone is an image, not a video
        assert_eq!(holds(&named(&["a.png", "b.jpg", "c.exr", "d.mov"])), "1 video · 3 images");
        assert_eq!(holds(&named(&["dome", "a.mov", "c.aiff"])), "1 folder · 1 video · 1 sound file");
        assert_eq!(holds(&[]), "empty");
    }

    /// how the columns, the main area and the metadata column share a window: the most the columns have, then the
    /// main area, then the metadata column, for a path of `shown` columns at the path's end
    fn shared_at(window: f32, shown: usize, card: bool, view: View, widths: Widths) -> (f32, f32, f32) {
        let columns: Vec<f32> = (0..shown).map(|depth| widths.column(depth)).collect();
        let (room, meta) = shares(window - widths.side, &columns, card, view, widths);
        let seen = if view == View::List { room } else { room.min(columns.iter().sum()) };
        (room, window - widths.side - seen - meta, meta)
    }

    #[test]
    fn the_columns_the_main_area_and_the_metadata_column_share_the_window() {
        let design = Widths::default();
        // fig. 28's width with a card selected: the main area keeps its 360 beside the metadata column's 316, and
        // the columns have the rest, which a path of five overflows
        assert_eq!(shared_at(1240.0, 5, true, View::Both, design), (414.0, 360.0, 316.0));
        // with nothing selected there is no metadata column, and the columns have its room
        assert_eq!(shared_at(1240.0, 5, false, View::Both, design), (730.0, 360.0, 0.0));
        // a path that fits leaves the main area the rest (fig. 27)
        assert_eq!(shared_at(1240.0, 2, false, View::Both, design).1, 1240.0 - 150.0 - 2.0 * browse::COLUMN);
        // with the column alone showing there is no main area: the columns have it all
        assert_eq!(shared_at(1240.0, 9, false, View::List, design), (1090.0, 0.0, 0.0));
        // narrower, the main area gives of its own for the path's last two columns to stay in view, down to its least;
        // then the metadata column does, down to its own
        assert_eq!(shared_at(1000.0, 5, true, View::Both, design), (2.0 * browse::COLUMN, 198.0, 316.0));
        assert_eq!(shared_at(840.0, 5, true, View::Both, design), (2.0 * browse::COLUMN, browse::MAIN_LEAST, 282.0));
        assert_eq!(shared_at(700.0, 5, true, View::Both, design), (238.0, browse::MAIN_LEAST, browse::META_LEAST));
        // and with no room for it at its least beside the last column, there is no metadata column
        assert_eq!(shared_at(600.0, 5, true, View::Both, design), (2.0 * browse::COLUMN, 114.0, 0.0));
        // the owner's widths of 2026-11-25, which left one column: two 315 wide stay beside the widest metadata column
        let owners = Widths { columns: [315.0; browse::COLUMNS], meta: 640.0, ..design };
        assert_eq!(shared_at(1734.0, 6, true, View::Both, owners), (630.0, 314.0, 640.0));
        // a main area dragged narrow leaves the columns its room
        assert_eq!(shared_at(1240.0, 5, false, View::Both, Widths { main: 100.0, ..design }), (990.0, 250.0, 0.0));

        // the columns stand one after another from the sidebar, each at its own width, scrolled along the path
        let mut widths = Widths { side: 200.0, ..design };
        widths.set_column(1, 300.0);
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(1240.0, 668.0));
        let layout = Layout::new(area, 3, widths, [200.0, 436.0, 316.0]);
        assert_eq!(layout.columns.iter().map(|c| (c.left(), c.right())).collect::<Vec<_>>(), [(0.0, 168.0), (168.0, 468.0), (468.0, 636.0)]);
        assert_eq!((layout.seen.x_range(), layout.main.x_range(), layout.meta.map(|m| m.x_range())), ((200.0..=636.0).into(), (636.0..=924.0).into(), Some((924.0..=1240.0).into())));
        assert_eq!(layout.first(), 1, "the first column is out of view under the sidebar");
        assert!(column_bar(&layout).is_some() && column_bar(&Layout::new(area, 3, widths, [0.0, 636.0, 0.0])).is_none(), "a bar only while some of the path is out of view");
    }

    /// a sign the fonts do not have is drawn as an empty box
    #[test]
    fn the_sidebar_the_note_and_the_actions_are_all_in_their_fonts() {
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let has = |family: &str, words: &str| ui.ctx().fonts_mut(|f| f.has_glyphs(&font(family, 11.5), words));
            assert!(["PLACES", "PINNED IN EXPLORER", "VOLUMES", "RECENT", "net"].iter().all(|w| has(MONO_MEDIUM, w)));
            assert!(["open", "reveal", "read metadata", "open selected", "open folder", "list + gallery"].iter().all(|w| has(SANS, w)));
            // the lists under the address's buttons, chosen or not, and their tooltips
            let rows = browse::SORTS.map(|(words, _)| words).into_iter().chain(browse::WAYS.map(|(words, _)| words)).chain(VIEWS.map(|(_, words, _)| words));
            assert!(rows.into_iter().all(|w| has(SANS, w) && has("sans-semibold", w)));
            assert!(has(SANS, "view: list + gallery") && has(SANS, &sort_words(Sort { by: browse::By::Modified, descending: true })));
            assert!(has(SANS, &recent_name(Path::new(r"D:\delivery_2026-11-20\wall"), |n| n.len() < 12)) && has(SANS, "system (C:)"));
            for (previews, opened) in [(false, false), (false, true), (true, false)] {
                let (head, rest) = network_note(previews, opened);
                assert!(has("sans-semibold", head) && has(SANS, &rest), "{head}{rest}");
            }
            assert!(has(SANS, &previews_label(300)) && has(SANS, &previews_label(1)));
        });
        out.textures_delta.clear();
    }

    #[cfg(windows)]
    #[test]
    fn pinned_folders_join_after_the_places_and_recent_ones_come_newest_first() {
        let mut state = State::new(Some(PathBuf::from(r"C:\no\such")), Vec::new(), None);
        // fig. 27's sidebar, in place of this pc's own
        let place = |name: &str, path: &str, group| (Place { name: name.into(), path: path.into(), group }, browse::volume_of(Path::new(path)));
        state.places = vec![place("downloads", r"C:\u\Downloads", Group::Known), place("desktop", r"C:\u\Desktop", Group::Known), place("system (C:)", r"C:\", Group::Volumes)];
        state.roots = state.places.iter().map(|(p, _)| p.path.clone()).collect();
        // explorer pins downloads itself, which is a place already
        let pin = |path: &str| Place { name: browse::name_of(Path::new(path)), path: path.into(), group: Group::Pinned };
        state.pin(vec![pin(r"C:\u\Downloads"), pin(r"C:\show_content"), pin(r"\\nas\projects\renders_out")]);
        let names: Vec<&str> = state.places.iter().map(|(p, _)| p.name.as_str()).collect();
        assert_eq!(names, ["downloads", "desktop", "show_content", "renders_out", "system (C:)"]);
        assert_eq!((state.places[2].1, state.places[3].1), (Volume::Local, Volume::Network));
        assert!(state.roots.contains(&PathBuf::from(r"C:\show_content")));

        // the folder a file is opened or played from comes first; a place is none, and one already there moves up
        let wall = PathBuf::from(r"C:\delivery_2026-11-20\wall");
        for file in [wall.join("a.mov"), PathBuf::from(r"C:\u\Downloads\b.mov"), PathBuf::from(r"C:\show_content\totems\c.mov")] {
            state.choose(Chosen::Open(file));
        }
        state.choose(Chosen::Open(wall.join("d.mov")));
        assert_eq!(state.recent, [wall.clone(), PathBuf::from(r"C:\show_content\totems")]);
        // named by the folder above and its own; where that does not fit, the folder above is cut short first
        assert_eq!(recent_name(&state.recent[0], |_| true), "delivery_2026-11-20 / wall");
        let fits = |most: usize| move |name: &str| name.chars().count() <= most;
        assert_eq!((recent_name(&wall, fits(16)), recent_name(&wall, fits(4)), recent_name(Path::new(r"C:\x"), fits(9))), ("delivery… / wall".to_string(), "… / wall".to_string(), "C: / x".to_string()));
        for n in 0..RECENT {
            state.choose(Chosen::PlayFolder(PathBuf::from(format!(r"C:\played\{n}"))));
        }
        assert_eq!((state.recent.len(), state.recent[0].clone()), (RECENT, PathBuf::from(format!(r"C:\played\{}", RECENT - 1))));
    }

    /// a folder tree under the temp folder that removes what it made one item at a time, the files first, never
    /// recursively
    struct Scratch(Vec<(PathBuf, bool)>);

    impl Scratch {
        fn folder(&mut self, path: PathBuf) -> PathBuf {
            std::fs::create_dir(&path).unwrap();
            self.0.push((path.clone(), true));
            path
        }

        fn file(&mut self, path: PathBuf) {
            std::fs::write(&path, b"no clip: nothing may read it").unwrap();
            self.0.push((path, false));
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            for (path, folder) in self.0.iter().rev() {
                let removed = if *folder { std::fs::remove_dir(path) } else { std::fs::remove_file(path) };
                if let Err(why) = removed {
                    eprintln!("left behind {}: {why}", path.display());
                }
            }
        }
    }

    /// the same folder through this pc's own share, which stands for a network volume
    #[cfg(windows)]
    fn shared(local: &Path) -> PathBuf {
        let local = local.to_string_lossy();
        PathBuf::from(format!(r"\\localhost\{}${}", &local[..1], &local[2..]))
    }

    /// one pass of the browser over fig. 28's window, at `time`, with the pointer at `at` or out of the window
    #[cfg(windows)]
    fn pass(ctx: &egui::Context, state: &mut State, time: f64, at: Option<Pos2>) {
        let mut raw = egui::RawInput { time: Some(time), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1240.0, 700.0))), ..Default::default() };
        raw.events.push(at.map_or(egui::Event::PointerGone, egui::Event::PointerMoved));
        let mut out = ctx.run_ui(raw, |ui| {
            state.draw(ui, ui.max_rect());
        });
        out.textures_delta.clear();
    }

    /// draws until the folder is listed
    #[cfg(windows)]
    fn listed(ctx: &egui::Context, state: &mut State, folder: &Path, time: &mut f64) {
        for _ in 0..200 {
            if state.nav.listings.contains_key(folder) {
                return;
            }
            pass(ctx, state, *time, None);
            *time += 0.05;
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("the folder was not listed");
    }

    /// a tab's "show in browser" (the owner's ask, 2026-12-02): the browser goes to the clip's folder, wherever it was,
    /// with the clip selected there as a press on its row selects it, and opens nothing.
    #[cfg(windows)]
    #[test]
    fn a_clip_shown_in_the_browser_is_selected_in_its_folder() {
        let mut made = Scratch(Vec::new());
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-show-{}", std::process::id())));
        let shots = made.folder(top.join("shots"));
        made.file(shots.join("a_v001.mov"));
        made.file(shots.join("b_v002.mov"));
        let mut browser = Browser::new(Some(top.clone()), None);
        browser.show(&shots.join("b_v002.mov"));
        let state = browser.state.as_ref().expect("shown");
        assert_eq!(state.nav.main().folder, shots);
        assert_eq!(state.nav.main().selected.as_deref(), Some(shots.join("b_v002.mov").as_path()));
        assert!(state.chosen.is_none(), "it opened nothing");
    }

    /// what is typed into the address is gone to: a folder's name alone goes into that folder, a path to a video is
    /// asked to be opened and the browser stays where it is, and a folder that is not there says so in the main
    /// area, where the places are.
    #[cfg(windows)]
    #[test]
    fn what_is_typed_into_the_address_is_gone_to_and_a_folder_not_there_says_so() {
        let mut made = Scratch(Vec::new());
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-address-{}", std::process::id())));
        let shots = made.folder(top.join("shots"));
        let mut state = State::new(Some(top.clone()), Vec::new(), None);
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let mut time = 0.0;
        listed(&ctx, &mut state, &top, &mut time);
        state.click(Click::Go(PathBuf::from("shots")));
        assert_eq!(state.nav.main().folder, shots);
        state.click(Click::Go(top.join("wall_v012.mov")));
        assert!(matches!(&state.chosen, Some(Chosen::Open(file)) if *file == top.join("wall_v012.mov")));
        assert_eq!(state.nav.main().folder, shots);
        let gone = top.join("nothere");
        state.click(Click::Go(gone.clone()));
        listed(&ctx, &mut state, &gone, &mut time);
        let raw = egui::RawInput { time: Some(time), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1240.0, 700.0))), ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            state.draw(ui, ui.max_rect());
        });
        out.textures_delta.clear();
        let said = |words: &str| out.shapes.iter().any(|drawn| matches!(&drawn.shape, egui::Shape::Text(text) if text.galley.text() == words));
        assert!(said("this folder cannot be read") && said("nothere"), "the main area says so, under an address that ends in what was typed");
        // and as a field the address holds that path, to put right
        state.click(Click::Address);
        assert_eq!(state.address, Some(gone.to_string_lossy().into_owned()));
    }

    /// "open folder" stands in one place and does not flash as folders are gone through (the owner's word,
    /// 2026-11-26): it is drawn in every pass of a switch from one folder to another, where it was and as bright,
    /// while the new folder's listing is on its way too. in a folder with fewer than two videos it is still there,
    /// dim, and a press on it plays nothing.
    #[cfg(windows)]
    #[test]
    fn open_folder_stays_put_and_steady_as_folders_are_gone_through() {
        let mut made = Scratch(Vec::new());
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-steady-{}", std::process::id())));
        let (one, two, none) = (made.folder(top.join("one")), made.folder(top.join("two")), made.folder(top.join("none")));
        for file in [one.join("a.mov"), one.join("b.mov"), two.join("c.mov"), two.join("d.mov")] {
            made.file(file);
        }
        let mut state = State::new(Some(one.clone()), Vec::new(), None);
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let mut time = 0.0;
        // a pass: where "open folder" is written, and in what color
        let mut pass = |state: &mut State, events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let raw = egui::RawInput { time: Some(time), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1240.0, 700.0))), events, ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                state.draw(ui, ui.max_rect());
            });
            out.textures_delta.clear();
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "open folder" => Some((t.pos, t.galley.job.sections[0].format.color)),
                _ => None,
            })
        };
        // goes to a folder, and says what every pass drew until its listing was in and a few more
        let mut go = |state: &mut State, to: &Path| {
            state.click(Click::Go(to.to_path_buf()));
            let mut drew = Vec::new();
            for _ in 0..400 {
                drew.push(pass(state, Vec::new()));
                if state.nav.listings.contains_key(to) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(state.nav.listings.contains_key(to), "the folder was not listed");
            drew.extend((0..5).map(|_| pass(state, Vec::new())));
            drew
        };
        let first = go(&mut state, &one).last().copied().flatten().expect("open folder, in a folder of two videos");
        assert_eq!(first.1, FG);
        let switch = go(&mut state, &two);
        assert!(switch.len() > 6 && switch.iter().all(|drew| *drew == Some(first)), "from a folder of two videos to another, open folder was drawn as {switch:?}, not as {first:?} throughout");
        // a folder with no video: there all the same, dim once the folder is listed and not before
        let switch = go(&mut state, &none);
        assert!(switch.iter().all(|drew| drew.is_some_and(|(at, _)| at == first.0)), "open folder moved or went: {switch:?}");
        assert_eq!((switch[0], switch.last().copied().flatten()), (Some(first), Some((first.0, ROW_DIM))), "bright while the listing is on its way, dim once it shows no video");
        let at = first.0 + Vec2::new(10.0, 5.0);
        for events in [vec![egui::Event::PointerMoved(at)], vec![held(at, egui::PointerButton::Primary, true)], vec![held(at, egui::PointerButton::Primary, false)]] {
            pass(&mut state, events);
        }
        assert!(state.chosen.is_none(), "a press on it while dim played something");
    }

    /// an edge dragged resizes its part, each folder column alone, so the edge stays under the pointer; a double click
    /// on an edge puts it back. the widths keep within what keeps every part usable.
    #[test]
    fn the_parts_are_resized_by_their_edges() {
        let mut deep = Deep::new(3, 1240.0);
        let at = |x: f32| Pos2::new(x, 300.0);
        let drag = |deep: &mut Deep, from: f32, to: f32| {
            deep.drag(at(from), at(to), "s0");
            deep.release(at(to));
        };
        drag(&mut deep, 150.0, 210.0);
        assert_eq!(deep.browser.state().widths.side, 210.0);
        // the second column's right edge, at 210 + 2 x 168, dragged 40 right: that column alone is 40 wider
        drag(&mut deep, 210.0 + 2.0 * 168.0, 210.0 + 2.0 * 168.0 + 40.0);
        let changed: Vec<f32> = deep.browser.state().widths.columns.iter().copied().filter(|&w| w != browse::COLUMN).collect();
        assert_eq!(changed, vec![208.0], "the second column alone is wider; the first keeps its width");
        drag(&mut deep, 210.0, 20.0);
        assert_eq!(deep.browser.state().widths.side, 110.0, "no narrower than a row's name needs");
        // a press that does not move leaves the edge where it is, though the pointer is not quite on it
        deep.press(at(112.0), egui::PointerButton::Primary);
        assert_eq!(deep.browser.state().widths.side, 110.0, "a click moved the edge");
        deep.press(at(112.0), egui::PointerButton::Primary);
        assert_eq!(deep.browser.state().widths.side, 150.0, "a double click puts it back");
    }

    /// text never runs under the address's buttons (the owner's word, 2026-11-25): a folder whose name is longer than
    /// the line has room for is cut in its middle, as a tab's name is, and nothing of it is drawn past its room.
    #[test]
    fn the_address_never_runs_under_its_buttons() {
        let folder = std::env::temp_dir().join("a-render-folder-whose-name-runs-on-past-the-room-the-address-has-off-terrane");
        let mut state = State::new(Some(folder.clone()), Vec::new(), None);
        state.nav.listings.insert(folder.clone(), Ok(Vec::new()));
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 400.0));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| {
            state.draw(ui, ui.max_rect());
        });
        out.textures_delta.clear();
        let (view, sort) = right_buttons(Layout::new(area, state.nav.drawn(), state.widths, [0.0; 3]).address);
        let texts: Vec<(String, Rect)> = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some((t.galley.text().to_string(), Rect::from_min_size(t.pos, t.galley.size()).intersect(s.clip_rect))) } else { None }).collect();
        let under: Vec<&String> = texts.iter().filter(|(_, r)| r.intersect(view).is_positive() || r.intersect(sort).is_positive()).map(|(t, _)| t).collect();
        assert!(under.is_empty(), "drawn under the buttons: {under:?}");
        // in the room open folder leaves it, which is always there
        let (name, cut) = texts.iter().find(|(t, _)| t.contains('…') && t.starts_with("a-re") && t.ends_with("rrane")).unwrap_or_else(|| panic!("the folder's name, cut in its middle: {texts:?}"));
        let play = texts.iter().find(|(t, _)| t == "open folder").expect("open folder is drawn").1;
        assert!(cut.right() < play.left(), "{name} runs under open folder");
    }

    /// at the address's right end, the view and the sort are icons side by side, each narrower than the words the
    /// view's button held. each opens its list under it, and a row pressed there sets what it says: the folder's
    /// columns and cards follow the sort, folders first. date added is offered where the system keeps it. resting on a
    /// button, the pointer gets its tooltip, which names what is chosen.
    #[test]
    fn the_view_and_the_sort_are_icons_whose_lists_set_them() {
        let folder = std::env::temp_dir().join("eyepiece-no-such-sort");
        let mut state = State::new(Some(folder.clone()), Vec::new(), None);
        let sized = |name: &str, kind, size| Entry { size, ..listed_entry(&folder, name, kind) };
        let listing = vec![sized("dome", Kind::Folder, None), sized("a.mov", Kind::Clip, Some(300)), sized("b.mov", Kind::Clip, Some(100)), sized("c.mov", Kind::Clip, Some(200))];
        state.nav.listings.insert(folder.clone(), Ok(listing));
        let names = |state: &State| state.nav.entries(&folder).iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        let cards = |state: &State| state.nav.cards().map(|e| e.name.clone()).collect::<Vec<_>>();
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(1240.0, 700.0));
        let mut time = 0.0;
        // a pass with these events: what it drew
        let mut pass = |state: &mut State, events: Vec<egui::Event>, wait: f64| {
            time += wait;
            let mut raw = egui::RawInput { time: Some(time), screen_rect: Some(area), ..Default::default() };
            raw.events = events;
            let mut out = ctx.run_ui(raw, |ui| {
                state.draw(ui, ui.max_rect());
            });
            out.textures_delta.clear();
            out.shapes.into_iter().filter_map(|s| if let egui::Shape::Text(t) = s.shape { Some((t.galley.text().to_string(), t.pos + t.galley.size() / 2.0)) } else { None }).collect::<Vec<_>>()
        };
        let press = |state: &mut State, pass: &mut dyn FnMut(&mut State, Vec<egui::Event>, f64) -> Vec<(String, Pos2)>, at: Pos2| {
            let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
            pass(state, vec![egui::Event::PointerMoved(at)], 0.05);
            pass(state, vec![button(true)], 0.05);
            pass(state, vec![button(false)], 0.05);
            // a list is laid out unseen the first time it is drawn
            pass(state, Vec::new(), 0.05);
            pass(state, Vec::new(), 0.05)
        };
        let at = |drawn: &[(String, Pos2)], words: &str| drawn.iter().find(|(said, _)| said == words).map(|(_, at)| *at).unwrap_or_else(|| panic!("no {words} drawn"));

        let address = Layout::new(area, state.nav.drawn(), state.widths, [0.0; 3]).address;
        let (view, sort) = right_buttons(address);
        let mut words = 0.0;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| words = ui.painter().layout_no_wrap("list + gallery".to_string(), font(SANS, 12.0), FG).size().x);
        out.textures_delta.clear();
        // the view's button as it was: its words, 9 each side and the arrow's 15, inside its edges
        let was = 1.0 + 9.0 + words + 8.0 + 7.0 + 9.0 + 1.0;
        assert!(view.width() < was && sort.width() < was, "{} and {} wide, against {was}", view.width(), sort.width());
        assert!(sort.right() < view.left() && view.right() <= address.right(), "the sort's icon stands left of the view's");

        let drawn = press(&mut state, &mut pass, sort.center());
        assert_eq!(state.dropdown, Some(Dropdown::Sort));
        assert_eq!(drawn.iter().any(|(said, _)| said == "date added"), cfg!(target_os = "macos"), "date added where the system keeps it");
        press(&mut state, &mut pass, at(&drawn, "size"));
        assert_eq!((state.sort, state.dropdown), (Sort { by: browse::By::Size, descending: false }, None));
        assert_eq!(names(&state), ["dome", "b.mov", "c.mov", "a.mov"]);
        let drawn = press(&mut state, &mut pass, sort.center());
        press(&mut state, &mut pass, at(&drawn, "descending"));
        assert_eq!(state.sort, Sort { by: browse::By::Size, descending: true });
        assert_eq!(names(&state), ["dome", "a.mov", "c.mov", "b.mov"]);
        assert_eq!(cards(&state), ["a.mov", "c.mov", "b.mov"]);
        // the sort is only how the browser lists them: videos picked together play in name order, as a played folder
        state.click(Click::Card(folder.join("c.mov")));
        state.click(Click::Pick(folder.join("b.mov"), false, nav::Focus::Grid));
        state.click(Click::OpenPicked);
        let played = match state.chosen.take() {
            Some(Chosen::PlayFiles(files)) => files,
            _ => Vec::new(),
        };
        assert_eq!(played, [folder.join("b.mov"), folder.join("c.mov")]);

        // resting on the sort's icon, its tooltip names the sort a moment later
        pass(&mut state, vec![egui::Event::PointerMoved(sort.center())], 0.05);
        assert!(!pass(&mut state, Vec::new(), 0.1).iter().any(|(said, _)| said.starts_with("sort:")), "the tooltip came at once");
        assert!(pass(&mut state, Vec::new(), TIP_IN).iter().any(|(said, _)| said == "sort: size, descending"));

        let drawn = press(&mut state, &mut pass, view.center());
        assert_eq!(state.dropdown, Some(Dropdown::View));
        press(&mut state, &mut pass, at(&drawn, "list"));
        assert_eq!((state.nav.view, state.dropdown), (View::List, None));
        pass(&mut state, vec![egui::Event::PointerMoved(view.center())], 0.05);
        assert!(pass(&mut state, Vec::new(), TIP_IN + 0.1).iter().any(|(said, _)| said == "view: list"));
    }

    /// what is selected where the keys act is drawn brightly, and what is selected on the way there dimly, in the
    /// columns and in the grid, with no border round either. a press on a row
    /// gives the keys to its column, and a press on a card to the grid.
    #[test]
    fn the_current_item_and_the_way_to_it_are_drawn_apart() {
        let place = std::env::temp_dir().join("eyepiece-no-such-marks");
        let (r, shots) = (place.join("r"), place.join("r").join("shots"));
        let mut state = State::new(Some(r.clone()), Vec::new(), None);
        state.nav = Nav::new(&r, std::slice::from_ref(&place));
        let entry = |dir: &Path, name: &str, kind| Entry { name: name.into(), path: dir.join(name), kind, size: Some(10), modified: None, created: None, added: None, away: false, link: false };
        let listings = || [(place.clone(), vec![entry(&place, "r", Kind::Folder)]), (r.clone(), vec![entry(&r, "shots", Kind::Folder), entry(&r, "a.mov", Kind::Clip)]), (shots.clone(), vec![entry(&shots, "c.mov", Kind::Clip), entry(&shots, "d.mov", Kind::Clip)])];
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        // a window this wide (fig. 28's is 1240), the folders listed as above, once what a key moved is at rest: the
        // fill of the row each name is on where it is in view, the outlines of the selected cards, and whether a
        // column or the grid is outlined (never: the owner's word, 2026-11-25)
        let time = std::cell::Cell::new(0.0);
        let seen_at = |state: &mut State, wide: f32| {
            let mut out = egui::FullOutput::default();
            for _ in 0..10 {
                for (folder, entries) in listings() {
                    state.nav.listings.insert(folder, Ok(entries));
                }
                time.set(time.get() + 0.05);
                let raw = egui::RawInput { time: Some(time.get()), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(wide, 700.0))), ..Default::default() };
                out = ctx.run_ui(raw, |ui| {
                    state.draw(ui, ui.max_rect());
                });
                out.textures_delta.clear();
            }
            let rects: Vec<&egui::epaint::RectShape> = out.shapes.iter().filter_map(|s| if let egui::Shape::Rect(r) = &s.shape { Some(r) } else { None }).collect();
            let fill = |name: &str| {
                let texts = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some((t, s.clip_rect)) } else { None });
                let in_view = texts.filter(|(t, clip)| t.galley.text() == name && Rect::from_min_size(t.pos, t.galley.size()).intersect(*clip).is_positive());
                in_view.map(|(t, _)| t).find_map(|t| rects.iter().find(|r| r.rect.height() == ROW && r.rect.contains(t.pos + Vec2::new(1.0, t.galley.size().y / 2.0))).map(|r| r.fill))
            };
            let fills = ["r", "shots", "a.mov", "c.mov", "d.mov"].map(fill);
            let cards: Vec<Color32> = rects.iter().filter(|r| r.stroke.width == 2.0).map(|r| r.stroke.color).collect();
            (fills, cards, rects.iter().any(|r| r.stroke.width > 0.0 && r.rect.height() > 300.0))
        };
        let seen = |state: &mut State| seen_at(state, 1240.0);
        let press = |state: &mut State, key| {
            state.nav.key(key, Mods::default(), 2);
            state.nav.settle();
        };
        let (on, path) = (Some(ROW_ON), Some(PLACE_ON));
        // at the start the keys are in the folder's column, where nothing is selected, and it has no border
        assert_eq!(seen(&mut state), ([path, None, None, None, None], vec![], false));
        press(&mut state, Key::Down);
        assert_eq!(seen(&mut state), ([path, on, None, None, None], vec![], false));
        // where one column fits, it is the one the keys act in, not the one it shows the folder in
        assert_eq!(seen_at(&mut state, 800.0), ([None, on, None, None, None], vec![], false));
        press(&mut state, Key::Right);
        assert_eq!(seen(&mut state), ([None, path, None, on, None], vec![CARD_PATH], false), "the place's column has given way");
        press(&mut state, Key::Right);
        assert_eq!(seen(&mut state), ([None, path, None, path, None], vec![FG], false));
        state.click(Click::Row(2, shots.join("d.mov"), false));
        assert_eq!(seen(&mut state), ([None, path, None, None, on], vec![CARD_PATH], false));
        state.click(Click::Card(shots.join("c.mov")));
        assert_eq!(seen(&mut state), ([None, path, None, path, None], vec![FG], false));
        state.click(Click::Pick(shots.join("d.mov"), false, nav::Focus::Columns));
        assert_eq!(seen(&mut state), ([None, path, None, on, on], vec![CARD_PATH, CARD_PATH], false));
    }

    /// shift picks a run of videos from the one last pressed, control one more or one less, and the videos picked
    /// open together in the order the folder lists them. a plain press lets them go.
    #[test]
    fn shift_and_control_presses_pick_several_videos_to_open_together() {
        let folder = std::env::temp_dir().join("eyepiece-no-such-wall");
        let mut state = State::new(Some(folder.clone()), Vec::new(), None);
        let clip = |name: &str| Entry { name: name.into(), path: folder.join(name), kind: Kind::Clip, size: Some(10), modified: None, created: None, added: None, away: false, link: false };
        state.nav.listings.insert(folder.clone(), Ok(["a.mov", "b.mov", "c.mov", "d.mov"].map(clip).into()));
        let at = |name: &str| folder.join(name);
        let grid = nav::Focus::Grid;
        state.click(Click::Card(at("b.mov")));
        state.click(Click::Pick(at("d.mov"), true, grid));
        assert_eq!(state.picked, [at("b.mov"), at("c.mov"), at("d.mov")]);
        assert_eq!(state.nav.card().map(|card| card.path.clone()), Some(at("d.mov")));
        state.click(Click::Pick(at("c.mov"), false, grid));
        assert_eq!(state.picked, [at("b.mov"), at("d.mov")]);
        state.click(Click::Pick(at("a.mov"), false, grid));
        // control + E and the export button under the metadata export them in the same order
        assert_eq!(state.export_files(), [at("a.mov"), at("b.mov"), at("d.mov")]);
        state.click(Click::OpenPicked);
        assert!(matches!(&state.chosen, Some(Chosen::PlayFiles(files)) if *files == [at("a.mov"), at("b.mov"), at("d.mov")]));
        state.click(Click::Card(at("c.mov")));
        assert!(state.picked.is_empty());
        // with none picked, the one selected; and export opens the panel on them, reading nothing
        assert_eq!(state.export_files(), [at("c.mov")]);
        state.click(Click::Export(state.export_files()));
        assert!(matches!(&state.chosen, Some(Chosen::Export(files)) if *files == [at("c.mov")]));
        assert!(!state.asked.contains(&at("c.mov")), "nothing read for it");
    }

    fn listed_entry(folder: &Path, name: &str, kind: Kind) -> Entry {
        Entry { name: name.into(), path: folder.join(name), kind, size: Some(10), modified: None, created: None, added: None, away: false, link: false }
    }

    /// play folder plays the kind it was started from: from a sound file, the folder's sound files in name order, a
    /// played folder of them; from a video, or from the folder itself, its videos, which the player lists. the menu
    /// names what is picked together.
    #[test]
    fn play_folder_plays_the_kind_it_was_started_from() {
        let folder = std::env::temp_dir().join("eyepiece-no-such-mix");
        let at = |name: &str| folder.join(name);
        let mut state = State::new(Some(folder.clone()), Vec::new(), None);
        // listed as the browser's sort may have them, not in name order
        let names = ["z 10.wav", "a.mov", "z 9.WAV", "b.mov", "notes.txt"];
        state.nav.listings.insert(folder.clone(), Ok(names.map(|name| listed_entry(&folder, name, if name.ends_with("txt") { Kind::Other } else { Kind::Clip })).into()));
        let played = |state: &mut State, from: Option<&str>| {
            if let Some(from) = from {
                state.click(Click::Card(at(from)));
            }
            state.choose(Chosen::PlayFolder(folder.clone()));
            state.chosen.take()
        };
        let Some(Chosen::PlayTree(of, Ok(clips))) = played(&mut state, Some("z 10.wav")) else { panic!("a sound file's folder is played as its sound files") };
        assert_eq!((of, clips.items, clips.deep), (folder.clone(), vec![at("z 9.WAV"), at("z 10.wav")], false));
        assert!(matches!(played(&mut state, Some("b.mov")), Some(Chosen::PlayFolder(of)) if of == folder), "a video's folder plays as it did");
        let play = |state: &mut State, picked: &[&str]| {
            state.picked = picked.iter().map(|name| at(name)).collect();
            state.said(&("", "", Click::OpenPicked, None))
        };
        assert_eq!(play(&mut state, &["a.mov", "b.mov"]), "play the picked videos");
        assert_eq!(play(&mut state, &["z 9.WAV", "z 10.wav"]), "play the picked sound files");
        assert_eq!(play(&mut state, &["a.mov", "z 10.wav"]), "play the picked video and sound file");
    }

    /// files picked are named by what they are, in the path line's words and order, one or several as each kind has
    /// them (the owner, 2026-12-08, of three images the menu called videos: "accuracy is critical here")
    #[test]
    fn picked_files_are_named_by_what_they_are() {
        let table = [
            ([1, 0, 0, 0], "video", "1 video"),
            ([3, 0, 0, 0], "videos", "3 videos"),
            ([0, 1, 0, 0], "sequence", "1 sequence"),
            ([0, 2, 0, 0], "sequences", "2 sequences"),
            ([0, 0, 1, 0], "image", "1 image"),
            ([0, 0, 3, 0], "images", "3 images"),
            ([0, 0, 0, 1], "sound file", "1 sound file"),
            ([0, 0, 0, 2], "sound files", "2 sound files"),
            ([2, 2, 0, 0], "videos and sequences", "2 videos and 2 sequences"),
            ([2, 0, 2, 0], "videos and images", "2 videos and 2 images"),
            ([2, 0, 0, 2], "videos and sound files", "2 videos and 2 sound files"),
            ([0, 2, 2, 0], "sequences and images", "2 sequences and 2 images"),
            ([0, 2, 0, 2], "sequences and sound files", "2 sequences and 2 sound files"),
            ([0, 0, 2, 2], "images and sound files", "2 images and 2 sound files"),
            ([1, 0, 2, 0], "video and images", "1 video and 2 images"),
            ([1, 0, 1, 1], "video, image and sound file", "1 video, 1 image and 1 sound file"),
            ([2, 2, 2, 0], "videos, sequences and images", "2 videos, 2 sequences and 2 images"),
            ([2, 1, 3, 2], "videos, sequence, images and sound files", "2 videos, 1 sequence, 3 images and 2 sound files"),
        ];
        for (counts, named, counted) in table {
            assert_eq!((Kinds(counts).named(), Kinds(counts).counted()), (named.to_string(), counted.to_string()), "{counts:?}");
        }
    }

    /// the menu's play and export rows name what is picked by what it is. export takes videos, sequences and images:
    /// a sound file has no picture and an svg is a drawing, which it does not take yet, so they are left out of what it
    /// exports and of its count, and with nothing else there is no export to offer, in the menu, under the metadata or
    /// with control + E
    #[test]
    fn the_menu_names_what_is_picked_and_exports_only_what_export_takes() {
        let folder = std::env::temp_dir().join("eyepiece-no-such-kinds");
        let at = |name: &str| folder.join(name);
        let mut state = State::new(Some(folder.clone()), Vec::new(), None);
        let run = Kind::Sequence { first: 1, last: 5, missing: Vec::new(), pad: 4 };
        let mut entries: Vec<Entry> = ["a.png", "b.png", "c.png", "d.svg", "t.wav", "u.wav", "v.mov"].map(|name| listed_entry(&folder, name, Kind::Clip)).into();
        entries.push(listed_entry(&folder, "seq.[0001-0005].png", run));
        state.nav.listings.insert(folder.clone(), Ok(entries));
        let words = |state: &State, on: &str| state.menu_rows(&On::File(at(on))).iter().map(|row| state.said(row)).collect::<Vec<_>>();
        let exported = |state: &State, on: &str| state.menu_rows(&On::File(at(on))).into_iter().find_map(|row| match row.2 {
            Click::Export(files) => Some(files),
            _ => None,
        });
        // the owner's three images
        state.picked = vec![at("a.png"), at("b.png"), at("c.png")];
        assert!(words(&state, "a.png").contains(&"play the picked images".to_string()), "{:?}", words(&state, "a.png"));
        assert_eq!(words(&state, "a.png").last().map(String::as_str), Some("export 3 images"));
        // an image, a video and a sound file: the sound file is played, and not exported
        state.picked = vec![at("v.mov"), at("t.wav"), at("a.png")];
        assert!(words(&state, "a.png").contains(&"play the picked video, image and sound file".to_string()), "{:?}", words(&state, "a.png"));
        assert_eq!(words(&state, "a.png").last().map(String::as_str), Some("export 1 video and 1 image"));
        assert_eq!(exported(&state, "a.png"), Some(vec![at("a.png"), at("v.mov")]));
        assert_eq!(state.export_files(), [at("a.png"), at("v.mov")]);
        // a sequence is named as the path line names it
        state.picked = vec![at("seq.[0001-0005].png"), at("v.mov")];
        assert!(words(&state, "v.mov").contains(&"play the picked video and sequence".to_string()), "{:?}", words(&state, "v.mov"));
        assert_eq!(words(&state, "v.mov").last().map(String::as_str), Some("export 1 video and 1 sequence"));
        // an svg is an image the path line counts, and export leaves it out
        state.picked = vec![at("a.png"), at("d.svg")];
        assert!(words(&state, "a.png").contains(&"play the picked images".to_string()));
        assert_eq!(exported(&state, "a.png"), Some(vec![at("a.png")]));
        assert_eq!(words(&state, "a.png").last().map(String::as_str), Some("export"), "one is exported: export, as for one");
        // sound files alone: played, and nothing to export
        state.picked = vec![at("t.wav"), at("u.wav")];
        assert!(words(&state, "t.wav").contains(&"play the picked sound files".to_string()));
        assert_eq!(exported(&state, "t.wav"), None);
        assert!(state.export_files().is_empty());
        state.picked.clear();
        state.click(Click::Card(at("t.wav")));
        assert_eq!(exported(&state, "t.wav"), None, "a lone sound file");
        assert!(state.export_files().is_empty(), "control + E and the button under the metadata have nothing");
        assert_eq!(exported(&state, "d.svg"), None, "a lone svg");
        // and the files the browser does not list are named by their names
        assert_eq!(state.kinds_of(&[folder.join("x.wav"), folder.join("y.mov")]).named(), "video and sound file");
    }

    /// the export panel reads the videos picked for its plan only as their metadata is read: on a local volume with
    /// their data on the disk, or where it was asked for. on a network volume, or away, they are only named (adr 0004)
    #[test]
    fn the_export_panel_reads_only_what_may_be_read() {
        let folder = std::env::temp_dir().join("eyepiece-no-such-reads");
        let mut state = State::new(Some(folder.clone()), Vec::new(), None);
        let away = Entry { away: true, ..listed_entry(&folder, "b.mov", Kind::Clip) };
        state.nav.listings.insert(folder.clone(), Ok(vec![listed_entry(&folder, "a.mov", Kind::Clip), away]));
        assert!(state.may_read(&[folder.join("a.mov")]), "local");
        assert!(!state.may_read(&[folder.join("a.mov"), folder.join("b.mov")]), "one of them away");
        assert!(!state.may_read(&[folder.join("c.mov")]), "not listed");
        let share = PathBuf::from(r"\\server\share\shots");
        let mut state = State::new(Some(share.clone()), Vec::new(), None);
        state.nav.listings.insert(share.clone(), Ok(vec![listed_entry(&share, "a.mov", Kind::Clip)]));
        assert!(!state.may_read(&[share.join("a.mov")]), "look-only");
        state.asked.insert(share.join("a.mov"));
        assert!(state.may_read(&[share.join("a.mov")]), "asked for");
    }

    /// the right-click menu offers what the browser does with what it is on, and only what applies there: a video, a
    /// file that is none, a folder's row, the folder shown; several videos picked; the settings' other tab; a network
    /// volume, where nothing is revealed and metadata and previews are asked for. every row fits the menu in its fonts.
    #[test]
    fn the_right_click_menu_offers_what_applies_to_what_it_is_on() {
        let reveal = super::super::REVEAL;
        // each row as it says itself (`said`), its words kept for the length of the test
        let rows = |state: &State, on: On| state.menu_rows(&on).into_iter().map(|row| (&*Box::leak(state.said(&row).into_boxed_str()), row.1, row.3)).collect::<Vec<_>>();
        let folder = std::env::temp_dir().join("eyepiece-no-such-menu");
        let at = |name: &str| folder.join(name);
        let mut state = State::new(Some(folder.clone()), Vec::new(), None);
        let entries = vec![listed_entry(&folder, "dome", Kind::Folder), listed_entry(&folder, "a.mov", Kind::Clip), listed_entry(&folder, "b.mov", Kind::Clip), listed_entry(&folder, "notes.txt", Kind::Other)];
        state.nav.listings.insert(folder.clone(), Ok(entries));
        let export = ("export", "ctrl E", None);
        assert_eq!(rows(&state, On::File(at("a.mov"))), [("open", "enter", None), ("open in a new tab", "", None), (reveal, "", None), ("copy path", "", None), export]);
        state.new_tab = true;
        assert_eq!(rows(&state, On::File(at("a.mov")))[1].0, "open in this tab");
        state.picked = vec![at("b.mov"), at("a.mov")];
        assert_eq!(rows(&state, On::File(at("a.mov"))), [("open", "", None), ("open in this tab", "", None), ("play the picked videos", "enter", None), (reveal, "", None), ("copy path", "", None), ("export 2 videos", "ctrl E", None)]);
        // export says how many it exports, never "picked" (the owner, 2026-11-27), and exports them in name order; with
        // one, it says export
        let said_last = |state: &State, on: On| state.menu_rows(&on).last().map(|row| state.said(row));
        assert_eq!(said_last(&state, On::File(at("a.mov"))).as_deref(), Some("export 2 videos"));
        assert!(matches!(&state.menu_rows(&On::File(at("a.mov"))).last().unwrap().2, Click::Export(files) if *files == [at("a.mov"), at("b.mov")]));
        state.picked.clear();
        assert_eq!(said_last(&state, On::File(at("a.mov"))).as_deref(), Some("export"));
        assert!(matches!(&state.menu_rows(&On::File(at("a.mov"))).last().unwrap().2, Click::Export(files) if *files == [at("a.mov")]));
        assert_eq!(rows(&state, On::File(at("notes.txt"))), [(reveal, "", None), ("copy path", "", None)]);
        let dome = [("open", "right", None), ("play folder", "shift enter", None), ("play with subfolders", "ctrl shift enter", None), (reveal, "", None), ("copy path", "", None)];
        assert_eq!(rows(&state, On::Folder(at("dome"))), dome);
        assert!(matches!(&state.menu_rows(&On::Folder(at("dome")))[2].2, Click::PlayTree(to) if *to == at("dome")));
        let views = [("list + gallery", "", Some(true)), ("gallery", "", Some(false)), ("list", "", Some(false))];
        let shown = [("play folder", "shift enter", None), ("play with subfolders", "ctrl shift enter", None), ("read again", "f5", None), (reveal, "", None), ("copy path", "", None)];
        assert_eq!(rows(&state, On::Shown(folder.clone())), [&shown[..], &views[..]].concat());

        let share = PathBuf::from(r"\\server\share\shots");
        let mut state = State::new(Some(share.clone()), Vec::new(), None);
        assert_eq!(state.nav.volume, Volume::Network);
        state.nav.listings.insert(share.clone(), Ok(vec![listed_entry(&share, "sub", Kind::Folder), listed_entry(&share, "a.mov", Kind::Clip)]));
        assert_eq!(rows(&state, On::File(share.join("a.mov"))), [("open", "enter", None), ("open in a new tab", "", None), ("copy path", "", None), ("read metadata", "", None), export]);
        state.asked.insert(share.join("a.mov"));
        assert_eq!(rows(&state, On::File(share.join("a.mov"))).len(), 4, "read, it is not offered again");
        assert_eq!(rows(&state, On::Folder(share.join("sub"))).last(), Some(&("make previews", "", None)));
        let shown = [("play folder", "shift enter", None), ("play with subfolders", "ctrl shift enter", None), ("read again", "f5", None), ("copy path", "", None), ("make previews", "", None)];
        assert_eq!(rows(&state, On::Shown(share.clone())), [&shown[..], &views[..]].concat());
        state.previews.insert(share.clone());
        assert!(!rows(&state, On::Shown(share.clone())).iter().any(|(words, ..)| *words == "make previews"));
        // the folder shown with no video of its own has only its subfolders' to play
        state.nav.listings.insert(share.clone(), Ok(vec![listed_entry(&share, "sub", Kind::Folder)]));
        assert_eq!(rows(&state, On::Shown(share.clone()))[0].0, "play with subfolders");

        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let picked = [("play the picked videos", "enter", None), ("play the picked sound files", "enter", None), ("play the picked videos and images", "enter", None)];
            for (words, key, view) in [&dome[..], &shown[..], &views[..], &picked[..], &[("open in a new tab", "", None), ("open in this tab", "", None), ("read metadata", "", None), ("export 9999 videos", "ctrl E", None)]].concat() {
                let family = if view == Some(true) { "sans-semibold" } else { SANS };
                assert!(ui.ctx().fonts_mut(|f| f.has_glyphs(&font(family, 12.0), words) && f.has_glyphs(&font(MONO_MEDIUM, 10.0), key)), "{words} {key}");
                let wide = ui.painter().layout_no_wrap(words.to_string(), font(family, 12.0), FG).size().x;
                let cap = if key.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(key.to_string(), font(MONO_MEDIUM, 10.0), DIM).size().x + 10.0 };
                // the menu's border and padding are 26, the row's insets 6 each side, and 12 at least between
                assert!(6.0 + wide + 12.0 + cap + 6.0 <= MENU_WIDTH - 26.0, "{words} with {key} does not fit");
                assert_eq!(menu_wide(ui.painter(), words, key, view), 26.0 + 6.0 + wide + 12.0 + cap + 6.0);
            }
            // a row that names every kind of file is wider than the menu, which then widens to it
            assert!(menu_wide(ui.painter(), "play the picked videos, sequences, images and sound files", "enter", None) > MENU_WIDTH);
        });
        out.textures_delta.clear();
    }

    /// driven as a person does: a right click on a row selects it and opens the menu at the pointer, and a row of the
    /// menu does what it says (copy path puts the path on the clipboard, as a field's copy does). a right click on the
    /// main area away from the cards is on the folder shown and selects nothing; esc puts the menu away and does no
    /// more, as does a press outside it. control + shift + enter walks the folder shown.
    #[test]
    fn a_right_click_selects_what_it_is_on_and_opens_the_menu_there() {
        let folder = std::env::temp_dir().join("eyepiece-no-such-right");
        let mut browser = Browser::new(Some(folder.clone()), None);
        browser.state().nav.listings.insert(folder.clone(), Ok(vec![listed_entry(&folder, "dome", Kind::Folder), listed_entry(&folder, "a.mov", Kind::Clip)]));
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(1240.0, 700.0));
        let mut time = 0.0;
        let mut pass = |browser: &mut Browser, events: Vec<egui::Event>| {
            let mut raw = egui::RawInput { time: Some(time), screen_rect: Some(area), ..Default::default() };
            raw.events = events;
            let mut out = ctx.run_ui(raw, |ui| {
                browser.draw(ui, ui.max_rect(), false, false);
            });
            out.textures_delta.clear();
            time += 0.05;
            out.platform_output.commands
        };
        // the pointer goes there, and the button goes down and comes up, a pass each; then a pass for what it opened
        let press = |browser: &mut Browser, pass: &mut dyn FnMut(&mut Browser, Vec<egui::Event>) -> Vec<egui::OutputCommand>, at: Pos2, button: egui::PointerButton| {
            let event = |pressed| egui::Event::PointerButton { pos: at, button, pressed, modifiers: egui::Modifiers::NONE };
            pass(browser, vec![egui::Event::PointerMoved(at)]);
            pass(browser, vec![event(true)]);
            let said = pass(browser, vec![event(false)]);
            pass(browser, Vec::new());
            pass(browser, Vec::new());
            said
        };
        // where the parts are, once whatever the last press moved is at rest
        let layout = |browser: &mut Browser| {
            let state = browser.state();
            Layout::new(area, state.nav.drawn(), state.widths, state.laid.as_ref().expect("a pass has laid it out").to)
        };
        // the folder shown is the last column: its rows from 8 under the path line
        let row = |layout: &Layout, i: usize| Pos2::new(layout.columns.last().unwrap().center().x, PATH_LINE + 8.0 + ROW * (i as f32 + 0.5));
        let (dome, clip) = (folder.join("dome"), folder.join("a.mov"));
        pass(&mut browser, Vec::new());
        let at = row(&layout(&mut browser), 1);
        press(&mut browser, &mut pass, at, egui::PointerButton::Secondary);
        assert_eq!(browser.state().nav.card().map(|card| card.path.clone()), Some(clip.clone()), "the row is selected");
        assert_eq!(browser.state().menu, Some((On::File(clip.clone()), at)));
        // open, open in a new tab, reveal, copy path: the fourth row, 13 into the menu and 24 a row
        let said = press(&mut browser, &mut pass, at + Vec2::new(60.0, 13.0 + 24.0 * 3.5), egui::PointerButton::Primary);
        assert!(said.contains(&egui::OutputCommand::CopyText(clip.to_string_lossy().into_owned())), "copy path copied {said:?}");
        assert_eq!(browser.state().menu, None);

        let main = layout(&mut browser).main;
        let away = Pos2::new(main.center().x, main.bottom() - 30.0);
        press(&mut browser, &mut pass, away, egui::PointerButton::Secondary);
        assert_eq!(browser.state().menu, Some((On::Shown(folder.clone()), away)));
        assert_eq!(browser.state().nav.card().map(|card| card.path.clone()), Some(clip.clone()), "the selection stays");
        browser.key(Key::Escape, Mods::default());
        assert!(browser.state().menu.is_none() && browser.state().chosen.is_none(), "esc puts the menu away and goes nowhere");

        let at = row(&layout(&mut browser), 0);
        press(&mut browser, &mut pass, at, egui::PointerButton::Secondary);
        assert_eq!((browser.state().nav.main().folder.clone(), browser.state().menu.clone()), (dome.clone(), Some((On::Folder(dome.clone()), at))));
        // the main area shows the folder now, where the columns have moved to give it its own
        let main = layout(&mut browser).main;
        press(&mut browser, &mut pass, Pos2::new(main.center().x, main.bottom() - 30.0), egui::PointerButton::Primary);
        assert_eq!(browser.state().menu, None, "a press outside puts it away");
        browser.key(Key::Enter, Mods { shift: true, ctrl: true, alt: false });
        assert!(browser.state().walks.waiting(&dome), "control + shift + enter walks the folder shown");
    }

    /// the player asks before it plays a network folder. asked for again while that stands, the folder plays the walk
    /// that was counted, with no second walk, which on a slow share could outlast the ask and so ask for ever. later
    /// than that, it is walked again.
    #[cfg(windows)]
    #[test]
    fn a_network_folder_asked_for_again_plays_the_walk_it_was_asked_about() {
        let mut made = Scratch(Vec::new());
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-asked-{}", std::process::id())));
        made.file(top.join("a.mov"));
        let share = shared(&top);
        let mut state = State::new(Some(share.clone()), Vec::new(), None);
        let walked = |state: &mut State| {
            for _ in 0..200 {
                state.take_answers();
                if let Some(Chosen::PlayTree(_, Ok(clips))) = state.chosen.take() {
                    return clips;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            panic!("the walk did not come");
        };
        state.click(Click::PlayTree(share.clone()));
        let first = walked(&mut state);
        assert_eq!(first.items, [share.join("a.mov")]);
        state.click(Click::PlayTree(share.clone()));
        assert!(matches!(&state.chosen, Some(Chosen::PlayTree(_, Ok(again))) if *again == first) && !state.walks.busy(), "a second walk");
        state.walked = Some((share.clone(), first, Instant::now().checked_sub(folder::ASKED_FOR).unwrap()));
        state.chosen = None;
        state.click(Click::PlayTree(share.clone()));
        assert!(state.chosen.is_none() && state.walks.waiting(&share), "a walk kept too long played");
        walked(&mut state);
    }

    /// read again, a folder shows what was put in it since, and not before; what was read of its files goes, to be
    /// read again.
    #[cfg(windows)]
    #[test]
    fn a_folder_read_again_shows_what_is_new_in_it() {
        let mut made = Scratch(Vec::new());
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-again-{}", std::process::id())));
        let mut state = State::new(Some(top.clone()), Vec::new(), None);
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let mut time = 0.0;
        listed(&ctx, &mut state, &top, &mut time);
        let late = made.folder(top.join("late"));
        pass(&ctx, &mut state, time, None);
        assert!(state.nav.entries(&top).is_empty(), "nothing is read again unasked");
        state.read.insert(top.join("a.mov"), Err("read before".to_string()));
        state.click(Click::Refresh);
        assert!(state.read.is_empty());
        for _ in 0..200 {
            if !state.nav.entries(&top).is_empty() {
                break;
            }
            time += 0.05;
            pass(&ctx, &mut state, time, None);
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(state.nav.entries(&top).iter().map(|e| e.path.clone()).collect::<Vec<_>>(), [late]);
    }

    /// adr 0004 through the browser itself, on a folder of this pc's own share: with a card selected and the pointer
    /// resting all over the cards, no picture and no metadata is asked of a file. asked for, the folder's previews are
    /// wanted of its cards and of no other folder's.
    #[cfg(windows)]
    #[test]
    fn a_network_folder_asks_nothing_of_its_files_until_its_previews_are_asked_for() {
        let mut made = Scratch(Vec::new());
        // as deep as the columns that fit, so they list only what the test made
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-share-{}", std::process::id())));
        let a = made.folder(top.join("a"));
        let b = made.folder(a.join("b"));
        let shots = made.folder(b.join("shots"));
        let other = made.folder(b.join("other"));
        let deeper = made.folder(shots.join("deeper"));
        for file in [shots.join("a.mov"), shots.join("b.mov"), deeper.join("c.mov"), other.join("d.mov")] {
            made.file(file);
        }
        let (pictures, wants, _got) = Pictures::new();
        let mut state = State::new(Some(shared(&shots)), Vec::new(), Some(pictures));
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts());
        let mut time = 0.0;
        listed(&ctx, &mut state, &shared(&shots), &mut time);
        assert_eq!(state.nav.volume, Volume::Network);
        state.nav.choose_card(shared(&shots).join("a.mov"));
        // the pointer rests at every height of the main area's first cards, a second at each
        for y in (40..700).step_by(10) {
            for _ in 0..2 {
                pass(&ctx, &mut state, time, Some(Pos2::new(560.0, y as f32)));
                time += 1.0;
            }
        }
        // read again, the share's folders are listed again and nothing more is asked of them
        state.click(Click::Refresh);
        for _ in 0..200 {
            pass(&ctx, &mut state, time, Some(Pos2::new(560.0, 200.0)));
            time += 1.0;
            if !state.stale.contains(&shared(&shots)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(!state.stale.contains(&shared(&shots)), "the folder shown was not listed again");
        assert_eq!(wants.sent().into_iter().flatten().count(), 0, "a picture was wanted of a file on a share");
        assert!(!state.metas.busy() && state.read.is_empty(), "a file on a share was read for its metadata");

        state.click(Click::Previews(shared(&shots)));
        pass(&ctx, &mut state, time, None);
        let wanted = wants.sent().pop().expect("pictures are wanted");
        let mut of: Vec<PathBuf> = wanted.iter().map(|w| w.path.clone()).collect();
        of.sort();
        assert_eq!(of, [shared(&shots).join("a.mov"), shared(&shots).join("b.mov")]);
        assert!(wanted.iter().all(|w| w.asked && !w.all));
        // another folder of the share, not asked for, gets none
        state.click(Click::Place(shared(&other)));
        listed(&ctx, &mut state, &shared(&other), &mut time);
        pass(&ctx, &mut state, time, None);
        assert_eq!(wants.sent().pop().map(|w| w.len()), Some(0));
    }

    /// a browser on a path of folders none of which is on the disk: a place and the folders f1, f2, … one in another,
    /// each listed with the next and a folder beside it (s0, s1, …), the last with two videos as well. so s3 is a row
    /// of the fourth column and of nothing else. drawn 60 times a second in a window `wide` and 700 high.
    struct Deep {
        browser: Browser,
        ctx: egui::Context,
        folders: Vec<PathBuf>,
        wide: f32,
        time: f64,
        /// every folder holds a video of its own as well, v0.mov, v1.mov, …
        videos: bool,
    }

    impl Deep {
        fn new(depth: usize, wide: f32) -> Deep {
            Deep::under(std::env::temp_dir().join("eyepiece-no-such-deep"), depth, wide)
        }

        fn under(place: PathBuf, depth: usize, wide: f32) -> Deep {
            let mut folders = vec![place.clone()];
            for i in 1..depth {
                folders.push(folders[i - 1].join(format!("f{i}")));
            }
            let mut browser = Browser::new(Some(folders[depth - 1].clone()), None);
            browser.state().nav = Nav::new(&folders[depth - 1], std::slice::from_ref(&place));
            let ctx = egui::Context::default();
            ctx.set_fonts(super::super::fonts());
            let mut deep = Deep { browser, ctx, folders, wide, time: 0.0, videos: false };
            // the folders pinned in explorer are read off the drawing thread, and the browser looks again until they
            // are in: only then is it at rest
            for _ in 0..400 {
                deep.pass(Vec::new());
                if !deep.browser.state().pins.busy() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            deep
        }

        fn pass(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            for (i, folder) in self.folders.iter().enumerate() {
                let mut entries = vec![listed_entry(folder, &format!("s{i}"), Kind::Folder)];
                match self.folders.get(i + 1) {
                    Some(_) => entries.insert(0, listed_entry(folder, &format!("f{}", i + 1), Kind::Folder)),
                    None => entries.extend([listed_entry(folder, "a.mov", Kind::Clip), listed_entry(folder, "b.mov", Kind::Clip)]),
                }
                if self.videos {
                    entries.push(listed_entry(folder, &format!("v{i}.mov"), Kind::Clip));
                }
                let listings = &mut self.browser.state().nav.listings;
                listings.insert(folder.clone(), Ok(entries));
                listings.insert(folder.join(format!("s{i}")), Ok(Vec::new()));
            }
            self.time += 1.0 / 60.0;
            let raw = egui::RawInput { time: Some(self.time), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.wide, 700.0))), events, ..Default::default() };
            let browser = &mut self.browser;
            let mut out = self.ctx.run_ui(raw, |ui| {
                browser.draw(ui, ui.max_rect(), false, false);
            });
            out.textures_delta.clear();
            out
        }

        /// half a second of passes: whatever was moving has come to rest. the last one's picture
        fn rest(&mut self) -> egui::FullOutput {
            (0..30).map(|_| self.pass(Vec::new())).last().unwrap()
        }

        /// the pointer goes there, the button goes down and comes up: a pass each
        fn press(&mut self, at: Pos2, button: egui::PointerButton) -> egui::FullOutput {
            self.pass(vec![egui::Event::PointerMoved(at)]);
            self.pass(vec![held(at, button, true)]);
            self.pass(vec![held(at, button, false)])
        }

        /// the button goes down at `from` and the pointer to `to` in ten steps, a pass after each for what it moved
        /// to be drawn: where `follows` is drawn after every step. the button stays down
        fn drag(&mut self, from: Pos2, to: Pos2, follows: &str) -> Vec<(f32, Option<f32>)> {
            self.pass(vec![egui::Event::PointerMoved(from)]);
            self.pass(vec![held(from, egui::PointerButton::Primary, true)]);
            (1..=10)
                .map(|step| {
                    let at = from + (to - from) * (step as f32 / 10.0);
                    self.pass(vec![egui::Event::PointerMoved(at)]);
                    (at.x, left_of(&self.pass(Vec::new()), follows))
                })
                .collect()
        }

        fn release(&mut self, at: Pos2) -> egui::FullOutput {
            self.pass(vec![held(at, egui::PointerButton::Primary, false)]);
            self.rest()
        }
    }

    fn held(at: Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos: at, button, pressed, modifiers: egui::Modifiers::NONE }
    }

    /// the texts drawn under the address that say `words`, where any of each is in view: where each begins, and what
    /// is seen of it
    fn drawn(out: &egui::FullOutput, words: &str) -> Vec<(Pos2, Rect)> {
        let texts = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some((t, s.clip_rect)) } else { None });
        texts.filter(|(t, _)| t.galley.text() == words && t.pos.y > PATH_LINE).map(|(t, clip)| (t.pos, Rect::from_min_size(t.pos, t.galley.size()).intersect(clip))).filter(|(_, seen)| seen.is_positive()).collect()
    }

    /// where a row's name begins, if any of it is in view: 31 right of its column's left
    fn left_of(out: &egui::FullOutput, words: &str) -> Option<f32> {
        drawn(out, words).first().map(|(at, _)| at.x)
    }

    /// the main area's left edge: its path line says what the folder holds, 14 in
    fn main_left(out: &egui::FullOutput, holds: &str) -> f32 {
        left_of(out, holds).unwrap_or_else(|| panic!("no main area that holds {holds}")) - 14.0
    }

    /// the thumb of the bar under the columns
    fn thumb(out: &egui::FullOutput) -> Option<Rect> {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.height() == 4.0 && r.corner_radius == egui::CornerRadius::same(2) => Some(r.rect),
            _ => None,
        })
    }

    fn again(out: &egui::FullOutput) -> Duration {
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    /// what the last folder of a `Deep` holds, as its path line says it
    const HOLDS: &str = "1 folder · 2 videos";

    /// a right click on a folder never moves the columns (the owner's word, 2026-11-25): it selects the folder, so the
    /// video selected before and its metadata column go and the path may get shorter, and every column still there
    /// stays where it was, in every pass from the click on. here on the folder on the way two columns up, and on one
    /// beside the path.
    #[test]
    fn a_right_click_on_a_folder_leaves_the_columns_where_they_are() {
        for on in ["f4", "s4"] {
            let mut deep = Deep::new(6, 1500.0);
            let card = deep.folders[5].join("a.mov");
            deep.browser.state().click(Click::Card(card));
            let out = deep.rest();
            let before = [left_of(&out, "s3"), left_of(&out, "s4")];
            assert!(before.iter().all(|at| at.is_some()), "the fourth and fifth columns are in view: {before:?}");
            let (at, seen) = drawn(&out, on)[0];
            let mut out = deep.press(Pos2::new(at.x + 20.0, seen.center().y), egui::PointerButton::Secondary);
            assert!(matches!(&deep.browser.state().menu, Some((On::Folder(folder), _)) if folder.ends_with(on)), "the menu is on {on}");
            assert!(deep.browser.state().nav.card().is_none(), "the folder is selected, and no video");
            for pass in 0..40 {
                assert_eq!([left_of(&out, "s3"), left_of(&out, "s4")], before, "a right click on {on} moved the columns, {pass} passes after it");
                out = deep.pass(Vec::new());
            }
        }
        // a folder in the last column, whose own column then lies out of view: it stays there, where a plain press
        // would bring it in. and with the cards alone, where a folder shown has no column: the column pressed, cut
        // by the sidebar, is the last one then, and stays cut
        for (window, view, on, by) in [(1240.0, View::Both, "s5", ["s4", "s5"]), (1330.0, View::Gallery, "s1", ["f2", "s1"])] {
            let mut deep = Deep::new(6, window);
            deep.browser.state().nav.view = view;
            let out = deep.rest();
            let before = by.map(|row| left_of(&out, row));
            assert!(before.iter().all(|at| at.is_some()), "{by:?} are in view: {before:?}");
            let (at, seen) = drawn(&out, on)[0];
            let mut out = deep.press(Pos2::new(at.x + 5.0, seen.center().y), egui::PointerButton::Secondary);
            assert!(matches!(&deep.browser.state().menu, Some((On::Folder(folder), _)) if folder.ends_with(on)), "the menu is on {on}");
            for pass in 0..40 {
                assert_eq!(by.map(|row| left_of(&out, row)), before, "a right click on {on} moved the columns, {pass} passes after it");
                out = deep.pass(Vec::new());
            }
        }
    }

    /// nothing changes size when something is selected (the owner, 2026-12-06: "zero resize at all on any selection"):
    /// a card pressed brings in the metadata column, the folder above pressed lets it go, another card pressed moves
    /// the selection, and the columns and the main area slide each time. from before the first press to the end, on
    /// every pass, each card's picture and the outer edge of its outline are the same size, selected or not. at widths
    /// where the main area gives the metadata column its room and where the columns do
    #[test]
    fn nothing_changes_size_when_something_is_selected() {
        // the cards' pictures and the outer edges of their outlines: those more than 100 wide and 50 high (not a row),
        // and less than the metadata column's picture high
        let cards = |out: &egui::FullOutput| -> (Vec<Vec2>, Vec<Vec2>) {
            let rects = out.shapes.iter().filter_map(|s| if let egui::Shape::Rect(r) = &s.shape { Some(r) } else { None }).filter(|r| r.rect.width() > 100.0 && (50.0..150.0).contains(&r.rect.height()));
            let pictures = rects.clone().filter(|r| r.fill == PLAIN).map(|r| r.rect.size()).collect();
            let outlines = rects
                .filter(|r| r.stroke.width > 0.0 && r.fill == Color32::TRANSPARENT)
                .map(|r| match r.stroke_kind {
                    StrokeKind::Outside => r.rect.expand(r.stroke.width),
                    StrokeKind::Middle => r.rect.expand(r.stroke.width / 2.0),
                    StrokeKind::Inside => r.rect,
                })
                .map(|r| r.size())
                .collect();
            (pictures, outlines)
        };
        let thumb = (CARD * 9.0 / 16.0).round();
        for view in [View::Gallery, View::Both] {
            for wide in [1240.0, 1700.0, 2600.0] {
                let mut deep = Deep::new(3, wide);
                deep.browser.state().nav.view = view;
                let mut drew = Vec::new();
                for on in ["a.mov", "f2", "b.mov"] {
                    let out = deep.rest();
                    let (_, seen) = drawn(&out, on).into_iter().last().unwrap_or_else(|| panic!("no {on} in view"));
                    drew.push((on, out));
                    drew.push((on, deep.press(seen.center(), egui::PointerButton::Primary)));
                    drew.extend((0..40).map(|_| (on, deep.pass(Vec::new()))));
                }
                for (pass, (on, out)) in drew.iter().enumerate() {
                    let (pictures, outlines) = cards(out);
                    assert!(pictures.len() == 2 && outlines.len() == 2, "{view:?} at {wide}, {on}: two cards drawn, {pass} passes in: {pictures:?} {outlines:?}");
                    assert!(pictures.iter().all(|&size| size == Vec2::new(CARD, thumb)), "{view:?} at {wide}, {on}: the pictures {pass} passes in are {pictures:?}");
                    assert!(outlines.iter().all(|&size| size == Vec2::new(CARD + 2.0, thumb + 2.0)), "{view:?} at {wide}, {on}: the outlines {pass} passes in are {outlines:?}");
                }
            }
        }
    }

    /// the main area can be made narrower than a card (the owner's word, 2026-11-25: "very very small"): the line
    /// between the last column and it, dragged right, takes the room from it, and its cards get as narrow as it needs.
    #[test]
    fn the_main_area_shrinks_below_a_card_and_its_cards_fit() {
        let mut deep = Deep::new(6, 1240.0);
        let line = main_left(&deep.rest(), HOLDS);
        deep.drag(Pos2::new(line, 300.0), Pos2::new(line + 300.0, 300.0), HOLDS);
        let out = deep.release(Pos2::new(line + 300.0, 300.0));
        let left = main_left(&out, HOLDS);
        assert!(1240.0 - left < CARD, "the main area is still {} wide", 1240.0 - left);
        let cards: Vec<Rect> = out.shapes.iter().filter_map(|s| if let egui::Shape::Rect(r) = &s.shape { Some(r) } else { None }).filter(|r| r.fill == PLAIN).map(|r| r.rect).collect();
        assert_eq!(cards.len(), 2, "both cards are drawn");
        assert!(cards.iter().all(|card| card.left() >= left && card.right() <= 1240.0 && card.width() >= 16.0), "the cards fit the main area from {left}: {cards:?}");
    }

    /// a path deeper than fits keeps more than one folder column in view. the owner's screen of 2026-11-25: columns
    /// 315 wide, the metadata column at its widest, a video selected, where one column was left. and at the design's
    /// widths in a window 1000 wide.
    #[test]
    fn a_deep_path_keeps_more_than_one_folder_column_in_view() {
        let wide = Widths { columns: [315.0; browse::COLUMNS], meta: 640.0, ..Widths::default() };
        for (window, widths) in [(1734.0, wide), (1000.0, Widths::default())] {
            let mut deep = Deep::new(6, window);
            deep.browser.state().widths = widths;
            let card = deep.folders[5].join("a.mov");
            deep.browser.state().click(Click::Card(card));
            let out = deep.rest();
            assert!(left_of(&out, "s5").is_some(), "the last column is in view in a window {window} wide");
            assert!(left_of(&out, "s4").is_some_and(|at| at >= widths.side + 31.0), "the column before it is in view, whole, in a window {window} wide: {:?}", left_of(&out, "s4"));
        }
    }

    /// the bar under the columns scrolls them by pixels, not by columns (the owner's word, 2026-11-25: "smooth, not
    /// jumping like steps"): its thumb dragged a little moves them a little, at once, and a notch of the wheel on it
    /// moves them a notch's worth over a few passes.
    #[test]
    fn the_bar_scrolls_the_columns_by_pixels() {
        let mut deep = Deep::new(6, 1240.0);
        let out = deep.rest();
        let grip = thumb(&out).expect("a bar while columns are out of view").center();
        let start = left_of(&out, "s5").unwrap();
        let moved = deep.drag(grip, grip - Vec2::new(40.0, 0.0), "s5");
        let steps: Vec<f32> = std::iter::once(start).chain(moved.iter().map(|(_, at)| at.unwrap())).collect::<Vec<_>>().windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(steps.iter().all(|step| (2.0..12.0).contains(step)), "4 of the thumb's travel at a time moved the columns by {steps:?}");
        let out = deep.release(grip - Vec2::new(40.0, 0.0));

        let from = left_of(&out, "s5").unwrap();
        deep.browser.wheel(1);
        deep.pass(vec![egui::Event::PointerMoved(Pos2::new(thumb(&out).unwrap().center().x, grip.y))]);
        let seen: Vec<f32> = (0..30).map(|_| left_of(&deep.pass(Vec::new()), "s5").unwrap() - from).collect();
        assert!((seen[29] - NOTCH).abs() <= 1.0, "a notch away from the user moved the columns {} back up the path", seen[29]);
        assert!(seen[0] < seen[29] / 2.0 && seen.windows(2).all(|pair| pair[0] <= pair[1]), "and not in one jump: {seen:?}");
    }

    /// a step along the path slides the columns to where it puts them, quickly and eased (the owner's word,
    /// 2026-11-25 and again 2026-11-26: "no jumps", "smooth interpolation"): up a folder, into one, and a press on a
    /// folder whose column is out of view. the browser asks to be drawn again at once while they move and no longer:
    /// at rest, in a folder with no card waiting for its picture, it asks for nothing.
    #[test]
    fn a_step_along_the_path_slides_the_columns_and_then_the_browser_rests() {
        // half a second after a step: how far the fifth column has come from `from`, and when the browser asks to
        // be drawn again, pass by pass
        let watch = |deep: &mut Deep, from: f32| (0..30).map(|_| deep.pass(Vec::new())).map(|out| (left_of(&out, "s4").unwrap() - from, again(&out))).collect::<Vec<_>>();
        let slides = |passes: &[(f32, Duration)], by: f32, step: &str| {
            let along: Vec<f32> = passes.iter().map(|(moved, _)| moved / by).collect();
            assert_eq!(along[29], 1.0, "{step}: the columns end {by} along: {passes:?}");
            assert!(along[0] < 1.0 / 3.0, "{step}: the first pass jumped: {along:?}");
            assert!(along.windows(2).all(|pair| pair[0] <= pair[1]) && along[17] == 1.0, "{step}: they slide one way and are there within 0.3 s: {along:?}");
            assert!(passes.iter().all(|(moved, again)| *moved == by || again.is_zero()), "{step}: drawn again at once while they move: {passes:?}");
        };
        let mut deep = Deep::new(6, 1240.0);
        let from = left_of(&deep.rest(), "s4").unwrap();
        // backspace takes the last column off, and the others come a column along
        deep.browser.key(Key::Backspace, Mods::default());
        let up = watch(&mut deep, from);
        slides(&up, browse::COLUMN, "up a folder");
        // the slide's 0.18 s are 11 passes
        assert!(up[12..].iter().all(|(_, again)| *again > Duration::from_secs(3600)), "at rest the browser asks to be drawn again: {up:?}");
        // right goes back into the folder, onto the folder in it, which is shown in a column of its own: two columns
        deep.browser.key(Key::Right, Mods::default());
        slides(&watch(&mut deep, from + browse::COLUMN), -2.0 * browse::COLUMN, "into a folder");

        // a press on a folder in the last column brings the column it is shown in into view
        let mut deep = Deep::new(6, 1240.0);
        let out = deep.rest();
        let (from, (at, row)) = (left_of(&out, "s4").unwrap(), drawn(&out, "s5")[0]);
        deep.press(Pos2::new(at.x + 5.0, row.center().y), egui::PointerButton::Primary);
        slides(&watch(&mut deep, from), -browse::COLUMN, "a press on a folder");
    }

    /// a press on a folder back up a path that did not fit leaves the columns where they are under the pointer; then,
    /// once no second press can make a double click of it (egui's time for one), they slide along to fill the room
    /// it left, and the columns before come back into view (the owner's word, 2026-11-26). eased, and at rest after.
    #[test]
    fn a_press_up_the_path_slides_the_columns_back_once_no_double_click_can_follow() {
        let mut deep = Deep::new(6, 1240.0);
        let out = deep.rest();
        let (before, (at, row)) = (left_of(&out, "s2").unwrap(), drawn(&out, "f3")[0]);
        assert_eq!(left_of(&out, "s0"), None, "the first column is out of view at first");
        deep.press(Pos2::new(at.x + 5.0, row.center().y), egui::PointerButton::Primary);
        assert_eq!(deep.browser.state().nav.main().folder, deep.folders[3], "the folder pressed is shown at once");
        let passes: Vec<(f32, Duration)> = (0..60).map(|_| deep.pass(Vec::new())).map(|out| (left_of(&out, "s2").unwrap() - before, again(&out))).collect();
        // the 0.3 s a double click has are 18 passes
        assert!(passes[..17].iter().all(|(moved, _)| *moved == 0.0), "the columns moved while a second press could still make a double click: {passes:?}");
        // the four columns left all fit: back all the 278 they were scrolled along
        assert_eq!(passes[59].0, 278.0, "the columns slide back to fill the room the press left: {passes:?}");
        let slide: Vec<f32> = passes.iter().map(|(moved, _)| *moved).skip_while(|moved| *moved == 0.0).collect();
        assert!(slide[0] < 278.0 / 3.0 && slide.windows(2).all(|pair| pair[0] <= pair[1]), "eased, one way: {slide:?}");
        assert!(passes.iter().all(|(moved, again)| *moved == 278.0 || *again < Duration::from_secs(1)), "woken for the slide and while it lasts: {passes:?}");
        assert!(passes[59].1 > Duration::from_secs(3600), "at rest the browser asks to be drawn again: {passes:?}");
        assert_eq!(left_of(&deep.pass(Vec::new()), "s0"), Some(150.0 + 31.0), "the first column is back in view");
    }

    /// a double click on a folder up the path opens that folder, with the columns where they were from its first
    /// press to its last. and a second press that comes while one could still follow puts the slide off: held past
    /// that time it still finds the columns where they were, and they slide once it has come up and its own time
    /// has passed.
    #[test]
    fn a_double_click_up_the_path_opens_the_folder_and_nothing_slides_between_its_presses() {
        let button = |on: Pos2, pressed: bool| vec![held(on, egui::PointerButton::Primary, pressed)];
        let mut deep = Deep::new(6, 1240.0);
        let out = deep.rest();
        let (before, (at, row)) = (left_of(&out, "s2").unwrap(), drawn(&out, "s2")[0]);
        let on = Pos2::new(at.x + 5.0, row.center().y);
        let still = |deep: &mut Deep, events: Vec<egui::Event>, when: &str| assert_eq!(left_of(&deep.pass(events), "s2"), Some(before), "the columns moved {when}");
        still(&mut deep, vec![egui::Event::PointerMoved(on)], "under the pointer");
        for (events, when) in [(button(on, true), "at the first press"), (button(on, false), "at its release"), (Vec::new(), "between the presses"), (Vec::new(), "between the presses"), (button(on, true), "at the second press"), (button(on, false), "at its release")] {
            still(&mut deep, events, when);
        }
        let state = deep.browser.state();
        assert_eq!((state.nav.main().folder.clone(), state.nav.previewing), (deep.folders[2].join("s2"), false), "the folder double clicked is opened");

        let mut deep = Deep::new(6, 1240.0);
        deep.rest();
        deep.press(on, egui::PointerButton::Primary);
        // a quarter of a second on, the button goes down again and stays down for half a second
        (0..15).for_each(|_| still(&mut deep, Vec::new(), "before a second press"));
        still(&mut deep, button(on, true), "at the second press");
        (0..30).for_each(|_| still(&mut deep, Vec::new(), "under a press that is held"));
        still(&mut deep, button(on, false), "as the press came up");
        let moved: Vec<f32> = (0..60).map(|_| left_of(&deep.pass(Vec::new()), "s2").unwrap() - before).collect();
        assert!(moved[..17].iter().all(|moved| *moved == 0.0) && moved[59] == 278.0, "they slide once that press's own time has passed: {moved:?}");

        // a right click on a file up the path opens its menu, and the columns stay under it: no slide follows. here
        // a video in the fourth column, in a path of folders that each hold one
        let mut deep = Deep::new(6, 1240.0);
        deep.videos = true;
        let (at, row) = drawn(&deep.rest(), "s3")[0];
        // the video's row is the one under the folder beside the path
        deep.press(Pos2::new(at.x + 5.0, row.center().y + ROW), egui::PointerButton::Secondary);
        assert!(matches!(&deep.browser.state().menu, Some((On::File(file), _)) if file.ends_with("v3.mov")), "the menu is on the video: {:?}", deep.browser.state().menu);
        (0..60).for_each(|_| still(&mut deep, Vec::new(), "under a file's menu"));
    }

    /// a column's edge stays under the pointer that drags it, and the columns before it stay where they are: here the
    /// fifth column's, in a path that does not fit, where widening it used to drop a column and hand the drag to
    /// another one's edge.
    #[test]
    fn a_dragged_edge_stays_under_the_pointer() {
        let mut deep = Deep::new(6, 1240.0);
        let out = deep.rest();
        let (before, edge) = (left_of(&out, "s4").unwrap(), left_of(&out, "s5").unwrap() - 31.0);
        for (pointer, next) in deep.drag(Pos2::new(edge, 300.0), Pos2::new(edge + 100.0, 300.0), "s5") {
            assert_eq!(next.map(|at| at - 31.0), Some(pointer), "the edge is not under the pointer");
        }
        let out = deep.release(Pos2::new(edge + 100.0, 300.0));
        assert_eq!((left_of(&out, "s4"), left_of(&out, "s5")), (Some(before), Some(edge + 100.0 + 31.0)), "the column before stayed, and the edge stays where it was let go");
        let changed: Vec<f32> = deep.browser.state().widths.columns.iter().copied().filter(|&w| w != browse::COLUMN).collect();
        assert_eq!(changed, vec![browse::COLUMN + 100.0], "that column alone is wider");

        // an edge dragged past what its part can be stops there, and the main area gives no more than it took: here
        // the sidebar's, 210 to its widest
        let mut deep = Deep::new(6, 1240.0);
        deep.rest();
        deep.drag(Pos2::new(150.0, 300.0), Pos2::new(600.0, 300.0), HOLDS);
        deep.release(Pos2::new(600.0, 300.0));
        let widths = deep.browser.state().widths;
        assert_eq!((widths.side, widths.main), (360.0, Widths::default().main - 210.0), "the sidebar dragged past its widest");

        // a column deeper than the sixteen that keep a width of their own shares its width with the ones before it:
        // its edge stays under the pointer all the same. here the last of eighteen, by the main area
        let mut deep = Deep::new(18, 1240.0);
        let line = main_left(&deep.rest(), HOLDS);
        for (pointer, next) in deep.drag(Pos2::new(line, 300.0), Pos2::new(line + 90.0, 300.0), HOLDS) {
            assert_eq!(next.map(|at| at - 14.0), Some(pointer), "the edge of a column that shares its width is not under the pointer");
        }
    }

    /// while some of the path is out of view the main area has an edge of its own, just inside it: dragged right it
    /// makes the main area narrower and the columns before come into view, with no column made wider (the owner's two
    /// asks of 2026-11-25 in one drag). a drag keeps to that: once every column is in view it stops, and dragged back
    /// everything is where it began. a press on a row just left of the line still selects the row.
    #[test]
    fn the_main_areas_own_edge_gives_its_room_to_the_columns() {
        let mut deep = Deep::new(6, 1240.0);
        let out = deep.rest();
        let (line, last) = (main_left(&out, HOLDS), left_of(&out, "s5").unwrap());
        assert_eq!(left_of(&out, "s1"), None, "the second column is out of view at first");
        let grip = Pos2::new(line + 7.0, 300.0);
        deep.drag(grip, grip + Vec2::new(200.0, 0.0), HOLDS);
        let out = deep.pass(Vec::new());
        assert_eq!(main_left(&out, HOLDS), line + 200.0, "the main area is 200 narrower");
        assert!(left_of(&out, "s1").is_some_and(|at| at >= 150.0 + 31.0), "and the second column is in view: {:?}", left_of(&out, "s1"));
        // 78 further and all six columns are in view: there it stops
        for step in 1..=10 {
            deep.pass(vec![egui::Event::PointerMoved(grip + Vec2::new(200.0 + 20.0 * step as f32, 0.0))]);
        }
        let out = deep.pass(Vec::new());
        assert_eq!((main_left(&out, HOLDS), left_of(&out, "s0")), (150.0 + 6.0 * browse::COLUMN, Some(150.0 + 31.0)), "every column in view, and no further");
        for step in (0..10).rev() {
            deep.pass(vec![egui::Event::PointerMoved(grip + Vec2::new(40.0 * step as f32, 0.0))]);
        }
        let out = deep.release(grip);
        assert_eq!((main_left(&out, HOLDS), left_of(&out, "s5")), (line, Some(last)), "dragged back, all is where it began");
        assert_eq!(deep.browser.state().widths, Widths::default(), "and no width has changed");

        let row = Pos2::new(line - 6.0, PATH_LINE + 8.0 + ROW / 2.0);
        deep.press(row, egui::PointerButton::Primary);
        assert_eq!(deep.browser.state().nav.main().folder, deep.folders[5].join("s5"), "a press on a row by the line selects it");
    }

    /// a main area made narrow, on a network folder, where it has the most to say: the note keeps inside it, its
    /// button beside the words while they fit so (fig. 29) and under them when they do not; narrower than the words
    /// can be read in, there is no note and the cards have its room.
    #[cfg(windows)]
    #[test]
    fn a_narrow_main_area_keeps_its_note_inside_it() {
        // a share that is never asked for anything: every folder on the path is listed by the test
        let narrow = |main: f32| {
            let mut deep = Deep::under(PathBuf::from(r"\\localhost\c$\eyepiece-no-such-share"), 7, 1500.0);
            assert_eq!(deep.browser.state().nav.volume, Volume::Network);
            deep.browser.state().widths.main = main;
            let card = deep.folders[6].join("a.mov");
            deep.browser.state().click(Click::Card(card));
            let out = deep.rest();
            let (left, right) = (main_left(&out, HOLDS), 1500.0 - Widths::default().meta);
            assert_eq!(right - left, main, "the main area is as wide as it is kept, beside the metadata column");
            let texts = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some((t, s.clip_rect)) } else { None });
            let said: Vec<Rect> = texts.filter(|(t, _)| t.galley.text().starts_with("network folder") || t.galley.text().starts_with("make previews")).map(|(t, clip)| Rect::from_min_size(t.pos, t.galley.size()).intersect(clip)).collect();
            assert!(said.iter().all(|seen| seen.is_positive() && seen.left() >= left && seen.right() <= right), "the note keeps inside a main area {main} wide, from {left} to {right}: {said:?}");
            (deep, said)
        };
        assert!(narrow(browse::MAIN_LEAST).1.is_empty(), "no room for the note's words: no note");
        let (_, said) = narrow(500.0);
        assert!(said.len() == 2 && said[1].left() >= said[0].right(), "the button stands beside the words: {said:?}");
        let (mut deep, said) = narrow(300.0);
        assert!(said.len() == 2 && said[1].top() >= said[0].bottom(), "the button stands under the words: {said:?}");
        deep.press(said[1].center(), egui::PointerButton::Primary);
        assert!(deep.browser.state().previews.contains(&deep.folders[6]), "the button asks for the previews");
    }

    /// a browser on folders that are on the disk, which it lists itself: drawn 60 times a second in fig. 28's window
    struct Real {
        browser: Browser,
        ctx: egui::Context,
        time: f64,
    }

    impl Real {
        const AREA: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1240.0, 700.0));

        fn new(folder: &Path, pictures: Option<Pictures>) -> Real {
            let ctx = egui::Context::default();
            ctx.set_fonts(super::super::fonts());
            let mut real = Real { browser: Browser::new(Some(folder.to_path_buf()), pictures), ctx, time: 0.0 };
            real.rest();
            real
        }

        fn pass(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            self.time += 1.0 / 60.0;
            let raw = egui::RawInput { time: Some(self.time), screen_rect: Some(Real::AREA), events, ..Default::default() };
            let browser = &mut self.browser;
            let mut out = self.ctx.run_ui(raw, |ui| {
                browser.draw(ui, ui.max_rect(), false, false);
            });
            out.textures_delta.clear();
            out
        }

        /// passes until every listing asked for is in, and half a second more for what they moved to come to rest
        fn rest(&mut self) -> egui::FullOutput {
            for _ in 0..2000 {
                self.pass(Vec::new());
                let state = self.browser.state();
                if !state.lists.busy() && !state.pins.busy() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            (0..30).map(|_| self.pass(Vec::new())).last().unwrap()
        }

        /// a press on the row or the card that says `words`, with shift or control held: what each of its passes
        /// drew, and then everything at rest
        fn press(&mut self, words: &str, shift: bool, more: bool) -> Vec<egui::FullOutput> {
            let out = self.rest();
            let (_, seen) = *drawn(&out, words).first().unwrap_or_else(|| panic!("no {words} in view"));
            let at = seen.center();
            self.browser.set_held(shift, more);
            let mut drew = vec![self.pass(vec![egui::Event::PointerMoved(at)]), self.pass(vec![held(at, egui::PointerButton::Primary, true)]), self.pass(vec![held(at, egui::PointerButton::Primary, false)])];
            drew.extend((0..20).map(|_| self.pass(Vec::new())));
            drew.push(self.rest());
            self.browser.set_held(false, false);
            drew
        }

        /// the names on the cards in the main area, in the order they stand, and what its path line says
        fn shows(&mut self) -> (Vec<String>, String) {
            let out = self.rest();
            let state = self.browser.state();
            let main = Layout::new(Real::AREA, state.nav.drawn(), state.widths, state.laid.as_ref().unwrap().to).main;
            let texts: Vec<(String, Pos2)> = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some((t.galley.text().to_string(), t.pos)) } else { None }).filter(|(_, at)| main.x_range().contains(at.x)).collect();
            let line = texts.iter().find(|(_, at)| at.y > main.top() && at.y < main.top() + PATH_LINE).map_or(String::new(), |(said, _)| said.clone());
            (texts.into_iter().filter(|(said, at)| at.y > main.top() + PATH_LINE && said.ends_with(".mov")).map(|(said, _)| said).collect(), line)
        }
    }

    /// a sound file's card is heard where the pointer rests on it, from how far across the card it is: not while the
    /// pointer only crosses it, not for a video's card, and no longer once the pointer leaves
    #[cfg(windows)]
    #[test]
    fn a_sound_files_card_is_heard_where_the_pointer_rests() {
        let mut made = Scratch(Vec::new());
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-hear-{}", std::process::id())));
        made.file(top.join("mix.wav"));
        made.file(top.join("shot.mov"));
        let mut real = Real::new(&top, None);
        let out = real.rest();
        // the card's name, the farthest right of the places the name is written
        let card = |name: &str| drawn(&out, name).into_iter().map(|(_, seen)| seen.center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        let (sound, video) = (card("mix.wav"), card("shot.mov"));
        real.pass(vec![egui::Event::PointerMoved(sound)]);
        assert_eq!(real.browser.heard(), None, "a pointer crossing the card hears nothing");
        (0..30).for_each(|_| drop(real.pass(Vec::new())));
        let (path, at) = real.browser.heard().expect("heard once the pointer rests");
        assert_eq!(path, top.join("mix.wav"));
        assert!((0.0..=1.0).contains(&at));
        real.pass(vec![egui::Event::PointerMoved(video)]);
        (0..30).for_each(|_| drop(real.pass(Vec::new())));
        assert_eq!(real.browser.heard(), None, "a video's card is not heard");
        real.pass(vec![egui::Event::PointerGone]);
        assert_eq!(real.browser.heard(), None);
    }

    /// the selected card's picture in the metadata column is a mini player for a video or a sound file: a click on it
    /// is the mini player's, with nothing opened here, and while it plays the place is a 1 px white line across the
    /// picture. a still's picture takes no click, and the browser away takes nothing
    #[cfg(windows)]
    #[test]
    fn the_metadata_columns_picture_plays_a_video_or_a_sound_file() {
        let mut made = Scratch(Vec::new());
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-mini-{}", std::process::id())));
        for name in ["mix.wav", "shot.mov", "plate.png"] {
            made.file(top.join(name));
        }
        let mut real = Real::new(&top, None);
        // the middle of the column's picture, as `metadata` lays it out
        let picture = |real: &mut Real| {
            let state = real.browser.state();
            let meta = Layout::new(Real::AREA, state.nav.drawn(), state.widths, state.laid.as_ref().unwrap().to).meta.expect("the metadata column");
            let width = meta.width() - 1.0 - 28.0;
            Rect::from_min_size(Pos2::new(meta.left() + 1.0 + 14.0, meta.top() + 12.0), Vec2::new(width, (width * 9.0 / 16.0).round()))
        };
        for (name, plays) in [("shot.mov", true), ("mix.wav", true), ("plate.png", false)] {
            real.press(name, false, false);
            let file = top.join(name);
            assert_eq!(real.browser.mini_on(), plays.then_some(file.as_path()), "{name}");
            let at = picture(&mut real).center();
            real.pass(vec![egui::Event::PointerMoved(at)]);
            real.pass(vec![held(at, egui::PointerButton::Primary, true)]);
            real.pass(vec![held(at, egui::PointerButton::Primary, false)]);
            assert_eq!(real.browser.take_mini_click(), plays, "{name}: the click");
            assert!(!real.browser.take_mini_click(), "{name}: a click is taken once");
        }
        // playing halfway through, the line along the picture's foot reaches halfway across it
        real.press("shot.mov", false, false);
        real.browser.set_mini(Some(Shown { path: top.join("shot.mov"), playing: true, place: Some(0.5) }), None);
        let out = real.pass(Vec::new());
        let rect = picture(&mut real);
        let lines: Vec<Rect> = out.shapes.iter().filter_map(|s| if let egui::Shape::Rect(r) = &s.shape { Some(r) } else { None }).filter(|r| r.fill == Color32::WHITE && r.rect.height() == PLAYED).map(|r| r.rect).collect();
        assert_eq!(lines, [Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - PLAYED), Pos2::new(rect.left() + 0.5 * rect.width(), rect.bottom()))]);
        real.browser.away();
        assert!(real.browser.mini_on().is_none() && !real.browser.take_mini_click());
    }

    /// the metadata column reads an image, a drawing and a sequence as it reads a video: what the file says of its
    /// picture under what the listing says of it. a sequence's card stands for the run, so the listing's facts are the
    /// run's, and its picture's facts say which file they were read from. none of them plays in the picture
    #[test]
    fn the_metadata_column_reads_an_image_a_drawing_and_a_sequence() {
        let mut made = Scratch(Vec::new());
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-still-meta-{}", std::process::id())));
        let media = |name: &str| format!("{}/tests/media/{name}", env!("CARGO_MANIFEST_DIR"));
        for (from, to) in [("still_8bit.png", "plate.png"), ("still_half.exr", "plate.exr"), ("seq.0001.png", "s.0001.png"), ("seq.0002.png", "s.0002.png"), ("seq.0004.png", "s.0004.png"), ("seq.0005.png", "s.0005.png")] {
            std::fs::copy(media(from), top.join(to)).unwrap();
            made.0.push((top.join(to), false));
        }
        std::fs::write(top.join("logo.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="8" height="4" fill="red"/></svg>"#).unwrap();
        made.0.push((top.join("logo.svg"), false));
        let mut real = Real::new(&top, None);
        let texts = |out: &egui::FullOutput| -> Vec<(String, Pos2)> { out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some((t.galley.text().to_string(), t.pos)) } else { None }).collect() };
        let mut read = |card: &str, file: &str| {
            let mut drew = real.press(card, false, false);
            let path = top.join(file);
            for _ in 0..2000 {
                if real.browser.state().read.contains_key(&path) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
                drew.push(real.pass(Vec::new()));
            }
            let out = real.pass(Vec::new());
            // from the pass the card is selected in to the one its facts are in, the listing's rows stand where they
            // are and as they are, and no word of the read comes and goes over them
            let listed = |out: &egui::FullOutput| -> Vec<(String, Pos2)> {
                let all = texts(out);
                let column = all.iter().find(|(said, _)| said == "modified").map(|(_, at)| *at);
                // placed from the row of the date: the column itself may still be sliding in
                let top = all.iter().find(|(said, _)| said == "file").map_or(f32::MAX, |(_, at)| at.y);
                column.map_or(Vec::new(), |modified| all.into_iter().filter(|(_, at)| at.x >= modified.x && at.y >= top && at.y <= modified.y).map(|(said, at)| (said, (at - modified).to_pos2())).collect())
            };
            let settled = listed(&out);
            assert!(settled.iter().any(|(said, _)| said == card), "{card}: the column names it");
            for (pass, earlier) in drew.iter().enumerate().filter(|(_, earlier)| listed(earlier).iter().any(|(said, _)| said == card)) {
                assert_eq!(listed(earlier), settled, "{card}: the listing's rows moved in pass {pass}");
                assert!(!texts(earlier).iter().any(|(said, _)| said == "everything else"), "{card}: a word of the read flashed in pass {pass}");
            }
            assert!(real.browser.mini_on().is_none(), "{card} plays in the picture");
            assert!(drawn(&out, "everything else").is_empty(), "{card} is not read");
            let said = |label: &str| drawn(&out, label).first().and_then(|(at, _)| out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t) } else { None }).find(|t| t.pos.y == at.y && t.pos.x > at.x).map(|t| t.galley.text().to_string()));
            ["file", "codec", "size", "bit depth", "frames", "read from", "missing", "sequence"].map(said)
        };
        let some = |words: &str| Some(words.to_string());
        let [file, codec, size, depth, frames, ..] = read("plate.png", "plate.png");
        assert_eq!((codec, depth, frames), (some("png"), some("8-bit"), None));
        assert_eq!(file, some("plate.png"));
        assert!(size.is_some_and(|size| !size.contains("·")), "the size has a row of its own, and no count of bytes");
        let [_, codec, _, depth, ..] = read("plate.exr", "plate.exr");
        assert_eq!((codec, depth), (some("exr"), some("16-bit float")));
        let [_, codec, ..] = read("logo.svg", "logo.svg");
        assert_eq!(codec, some("svg · a vector drawing"));
        // the sequence: its name and its frames from the listing, its missing frame a fault named as its file is, once,
        // and no word of "this file"
        let [file, codec, _, depth, frames, from, missing, sequence] = read("s.[0001-0005].png", "s.0001.png");
        assert_eq!((codec, depth, sequence), (some("png"), some("8-bit"), None));
        assert_eq!(file, some("s.[0001-0005].png"));
        assert_eq!((frames, from), (some("! 4 of 5 · 1 missing: 0003"), some("s.0001.png")));
        assert_eq!(missing, None);
    }

    /// an image's card has no frames to scrub: the pointer on it reads nothing more of it, as it does on a video's
    #[cfg(windows)]
    #[test]
    fn an_images_card_does_not_scrub() {
        let mut made = Scratch(Vec::new());
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-noscrub-{}", std::process::id())));
        made.file(top.join("plate.png"));
        made.file(top.join("shot.mov"));
        let mut real = Real::new(&top, None);
        let out = real.rest();
        let card = |name: &str| drawn(&out, name).into_iter().map(|(_, seen)| seen.center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        let (image, video) = (card("plate.png"), card("shot.mov"));
        real.pass(vec![egui::Event::PointerMoved(video)]);
        assert!(real.browser.state().hover.as_ref().is_some_and(|(on, _)| on == &top.join("shot.mov")), "a video's card scrubs");
        real.pass(vec![egui::Event::PointerMoved(image)]);
        assert_eq!(real.browser.state().hover, None, "an image's card does not");
    }

    /// folders reel_a to reel_e in a folder with a video of its own: two videos in the first, one each in the
    /// second and third, none in the last two
    #[cfg(windows)]
    fn reels(made: &mut Scratch, name: &str) -> PathBuf {
        let top = made.folder(std::env::temp_dir().join(format!("eyepiece-{name}-{}", std::process::id())));
        for (reel, clips) in [("reel_a", &["a1.mov", "a2.mov"][..]), ("reel_b", &["b1.mov"]), ("reel_c", &["c1.mov"]), ("reel_d", &[]), ("reel_e", &[])] {
            let folder = made.folder(top.join(reel));
            for clip in clips {
                made.file(folder.join(clip));
            }
        }
        made.file(top.join("c_own.mov"));
        top
    }

    /// shift picks a run of folders in a column and control one more or one less, as they do videos (the owner's ask,
    /// 2026-11-26), and the main area shows the videos of them all: the folders in the column's order, each folder's
    /// videos in its own, with no column for any one of them. the columns stay where they are under the presses.
    /// one folder left is that folder selected as a plain press selects it, and a plain press goes back to one. a
    /// card of them can be selected, and the keys and letters in the grid go through the cards shown.
    #[cfg(windows)]
    #[test]
    fn folders_picked_together_show_the_videos_of_them_all() {
        let mut made = Scratch(Vec::new());
        let top = reels(&mut made, "reels");
        let reel = |name: &str| top.join(name);
        let mut real = Real::new(&top, None);
        real.press("reel_a", false, false);
        assert_eq!((real.shows().0, real.browser.state().nav.main().folder.clone()), (vec!["a1.mov".to_string(), "a2.mov".to_string()], reel("reel_a")), "a plain press shows the one folder");
        let before = left_of(&real.rest(), "reel_a");
        // shift takes all from the folder selected to this one
        let drew = real.press("reel_c", true, false);
        assert!(drew.iter().all(|out| left_of(out, "reel_a") == before), "the columns moved under a press that picked folders");
        assert_eq!(real.browser.state().nav.together, [reel("reel_a"), reel("reel_b"), reel("reel_c")]);
        assert_eq!(real.shows(), (["a1.mov", "a2.mov", "b1.mov", "c1.mov"].map(String::from).to_vec(), "4 videos in 3 folders".to_string()));
        assert_eq!(real.browser.state().nav.main().folder, top, "no folder of them has a column of its own");
        // control takes one out, and puts one in
        real.press("reel_b", false, true);
        assert_eq!(real.shows(), (["a1.mov", "a2.mov", "c1.mov"].map(String::from).to_vec(), "3 videos in 2 folders".to_string()));
        // a card of them is selected by a press, and the folders stay picked; right goes on to the next card, in
        // another folder, and a letter to the first card shown that starts with it, not the folder's own video
        real.press("a2.mov", false, false);
        assert_eq!((real.browser.state().nav.card().map(|card| card.path.clone()), real.browser.state().nav.together.len()), (Some(reel("reel_a").join("a2.mov")), 2));
        real.browser.key(Key::Right, Mods::default());
        assert_eq!(real.browser.state().nav.card().map(|card| card.path.clone()), Some(reel("reel_c").join("c1.mov")));
        real.browser.key(Key::Home, Mods::default());
        real.browser.char('c');
        assert_eq!(real.browser.state().nav.card().map(|card| card.path.clone()), Some(reel("reel_c").join("c1.mov")), "a letter selects among the cards shown");
        // shift + enter, and open folder, play what is shown as one played folder: each folder's videos in name order
        real.browser.key(Key::Enter, Mods { shift: true, ctrl: false, alt: false });
        let played = match real.browser.state().chosen.take() {
            Some(Chosen::PlayTree(folder, Ok(clips))) => (folder, clips.items),
            _ => (PathBuf::new(), Vec::new()),
        };
        assert_eq!(played, (top.clone(), vec![reel("reel_a").join("a1.mov"), reel("reel_a").join("a2.mov"), reel("reel_c").join("c1.mov")]));
        // with subfolders is not offered of them: its key walks nothing, and the main area's menu has no row for it
        real.browser.key(Key::Enter, Mods { shift: true, ctrl: true, alt: false });
        assert!(!real.browser.state().walks.busy() && real.browser.state().chosen.is_none(), "control + shift + enter played or walked something");
        let rows: Vec<&str> = real.browser.state().menu_rows(&On::Shown(top.clone())).into_iter().map(|(words, ..)| words).collect();
        assert!(rows.contains(&"play folder") && !rows.contains(&"play with subfolders"), "the menu of the folder shown offers {rows:?}");
        // sorted the other way, the cards follow the column, and play is in name order all the same
        real.browser.set_sort(Sort { by: browse::By::Name, descending: true });
        assert_eq!(real.shows().0, ["c1.mov", "a2.mov", "a1.mov"]);
        real.browser.key(Key::Enter, Mods { shift: true, ctrl: false, alt: false });
        assert!(matches!(real.browser.state().chosen.take(), Some(Chosen::PlayTree(_, Ok(clips))) if clips.items == played.1), "played in the browser's sort");
        real.browser.set_sort(Sort::default());
        // in the list view, which has no main area, they are lit and nothing more: the folder shown is still the one
        // they are in, and plays as itself
        real.browser.state().click(Click::View(View::List));
        real.rest();
        assert_eq!(real.browser.state().nav.shown_in_main(), [top.clone()]);
        real.browser.key(Key::Enter, Mods { shift: true, ctrl: false, alt: false });
        assert!(matches!(real.browser.state().chosen.take(), Some(Chosen::PlayFolder(folder)) if folder == top), "in the list view the folder shown plays as itself");
        assert_eq!(real.browser.state().nav.together.len(), 2, "and the folders stay picked");
        real.press("c_own.mov", false, false);
        assert!(real.browser.state().nav.together.is_empty(), "a plain press on a video's row lets them go in the list view too");
        real.browser.state().click(Click::View(View::Both));
        real.press("reel_a", false, false);
        real.press("reel_c", false, true);
        // two folders with nothing in them, in a folder that holds a video: no place for a screenshot
        real.press("reel_d", false, false);
        real.press("reel_e", false, true);
        assert_eq!(real.shows(), (Vec::new(), "no video, sound file or image in 2 folders".to_string()));
        assert!(!real.browser.clear_of_media(), "a folder with a video in it is not clear of media, whatever is picked in it");
        // control on the one of two leaves the other, selected as a plain press selects it
        real.press("reel_e", false, true);
        assert!(real.browser.state().nav.together.is_empty());
        assert_eq!(real.browser.state().nav.main().folder, reel("reel_d"));
        real.press("reel_a", false, true);
        assert_eq!(real.browser.state().nav.together, [reel("reel_a"), reel("reel_d")], "in the column's order, whichever was picked first");
        // a plain press goes back to one folder; so does a key that moves in the column
        real.press("reel_b", false, false);
        assert!(real.browser.state().nav.together.is_empty());
        assert_eq!((real.shows().0, real.browser.state().nav.main().folder.clone()), (vec!["b1.mov".to_string()], reel("reel_b")));
        for (key, what) in [(Key::Down, "a step in the column"), (Key::Left, "left, to the column before"), (Key::Backspace, "backspace, up a folder")] {
            real.press("reel_b", false, false);
            real.press("reel_c", false, true);
            assert_eq!(real.browser.state().nav.together.len(), 2);
            // enter with no card selected goes nowhere, and they stay picked
            real.browser.key(Key::Enter, Mods::default());
            assert!(real.browser.state().nav.together.len() == 2 && real.browser.state().chosen.is_none());
            real.browser.key(key, Mods::default());
            assert!(real.browser.state().nav.together.is_empty(), "{what} lets the picked folders go");
            real.browser.go(&top);
        }
    }

    /// adr 0004 with several folders picked on a share: each is listed and nothing more is asked of any file, no
    /// picture and no metadata, a card selected and the pointer on the cards. asked for, the previews are wanted of
    /// the picked folders' cards and of no other's. played, they are asked about once, with the count, and asked
    /// for again they play what was counted.
    #[cfg(windows)]
    #[test]
    fn folders_picked_together_on_a_share_are_listed_and_nothing_more() {
        let mut made = Scratch(Vec::new());
        let top = shared(&reels(&mut made, "shared-reels"));
        let reel = |name: &str| top.join(name);
        let (pictures, wants, _got) = Pictures::new();
        let mut real = Real::new(&top, Some(pictures));
        assert_eq!(real.browser.state().nav.volume, Volume::Network);
        real.press("reel_a", false, false);
        real.press("reel_c", false, true);
        assert_eq!(real.shows().0, ["a1.mov", "a2.mov", "c1.mov"]);
        real.press("a2.mov", false, false);
        // two seconds with the pointer on the first card's picture
        let over = drawn(&real.rest(), "a1.mov")[0].1.center() - Vec2::new(0.0, 40.0);
        for _ in 0..120 {
            real.pass(vec![egui::Event::PointerMoved(over)]);
        }
        assert_eq!(wants.sent().into_iter().flatten().count(), 0, "a picture was wanted of a file on a share");
        assert!(!real.browser.state().metas.busy() && real.browser.state().read.is_empty(), "a file on a share was read for its metadata");
        // previews asked of the folder they are in, before they were picked, are not theirs: not in the grid, and not
        // in the list view, which wants the selected file's picture for the metadata column
        real.browser.state().previews.insert(top.clone());
        real.rest();
        real.browser.state().click(Click::View(View::List));
        real.rest();
        assert_eq!(wants.sent().into_iter().flatten().count(), 0, "a picture was wanted of a file in a folder whose previews were not asked for");
        real.browser.state().click(Click::View(View::Both));
        let main = real.browser.state().nav.main().folder.clone();
        real.browser.state().click(Click::Previews(main));
        real.rest();
        let mut of: Vec<PathBuf> = wants.sent().pop().expect("pictures are wanted").iter().map(|w| w.path.clone()).collect();
        of.sort();
        assert_eq!(of, [reel("reel_a").join("a1.mov"), reel("reel_a").join("a2.mov"), reel("reel_c").join("c1.mov")]);
        // played: what is counted is kept while the player's ask stands, and plays when asked for again, though
        // other folders are picked by then
        let play = |real: &mut Real| {
            real.browser.key(Key::Enter, Mods { shift: true, ctrl: false, alt: false });
            match real.browser.state().chosen.take() {
                Some(Chosen::PlayTree(_, Ok(clips))) => (clips.items, clips.deep),
                _ => (Vec::new(), true),
            }
        };
        let counted = play(&mut real);
        // as a folder alone, so the player's ask names play folder, which is what is there to press again
        assert_eq!((counted.0.len(), counted.1), (3, false));
        real.press("reel_b", false, true);
        assert_eq!(play(&mut real), counted, "asked for again, another list played than the one counted");
        // a walk of the folder they are in, counted and kept, is not theirs to play
        let walk = Clips { items: vec![top.join("c_own.mov")], left_out: 0, deep: true, cut: false, stills: false };
        real.browser.state().walked = Some((top.clone(), walk, Instant::now()));
        assert_eq!(play(&mut real).0.len(), 4, "the picked folders played a walk's clips");
    }
}
