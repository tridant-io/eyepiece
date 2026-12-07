//! the mini player: the picture at the top of the browser's metadata column plays the selected card's file, a video
//! with its sound and a sound file its sound over its picture, and does nothing else. its frames are read on a thread
//! of its own, as the cards' pictures are, and its sound goes through the player's one speaker. nothing of a file is
//! opened until a click on its picture asks for it to play: on a network volume that click is the asking (adr 0004).

use super::make::{self, Reader};
use crate::audio::{Audio, Speaker};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

/// how often a sound file's place moves on, having no frames to pace it
const SOUND_TICK: Duration = Duration::from_millis(33);

pub enum Ask {
    /// the file to play: what was open is let go, and this file is opened, its sound with it
    Open(PathBuf),
    /// a small picture of this frame of the file open
    Frame(usize),
    /// the file is let go
    Close,
}

pub enum Answer {
    /// the file is open: how many frames it has and how many a second (none for a sound file), its length in seconds
    /// when that is known, and its sound when it has any
    Opened { path: PathBuf, frames: usize, rate: f64, length: Option<f64>, sound: Option<Audio> },
    /// the file would not open
    Failed(PathBuf),
    /// a picture of the frame asked for last: red, green and blue, a byte each
    Frame { path: PathBuf, width: u32, height: u32, pixels: Vec<u8> },
}

/// a file opened to play: its frames' reader (none for a sound file), its sound, and its length in seconds where the
/// reader does not give it
pub struct Opened<R> {
    pub reader: Option<R>,
    pub sound: Option<Audio>,
    pub length: Option<f64>,
}

/// the reader's work, for a thread of its own: one file open at a time, from the ask to open it until it is let go
/// or another is asked for. of the frames asked for while it was busy only the newest is read, so a picture that
/// comes late is left out rather than shown late. `told` is called after each answer. returns when the window's end
/// is gone.
pub fn serve<R: Reader>(asks: Receiver<Ask>, answers: Sender<Answer>, told: impl Fn(), mut open: impl FnMut(&Path) -> Option<Opened<R>>) {
    let mut held: Option<(PathBuf, R)> = None;
    let send = |answer: Answer| {
        let sent = answers.send(answer).is_ok();
        if sent {
            told();
        }
        sent
    };
    while let Ok(first) = asks.recv() {
        let mut frame = None;
        for ask in std::iter::once(first).chain(asks.try_iter().collect::<Vec<_>>()) {
            match ask {
                Ask::Open(path) => {
                    // the file held before goes first: two decoders are not held at once
                    (held, frame) = (None, None);
                    let answer = match open(&path) {
                        Some(Opened { reader, sound, length }) => {
                            let (frames, rate) = reader.as_ref().map_or((0, 0.0), |r| (r.frames(), r.rate()));
                            let length = if frames > 0 && rate > 0.0 { Some(frames as f64 / rate) } else { length };
                            held = reader.map(|reader| (path.clone(), reader));
                            Answer::Opened { path, frames, rate, length, sound }
                        }
                        None => Answer::Failed(path),
                    };
                    if !send(answer) {
                        return;
                    }
                }
                Ask::Frame(at) => frame = Some(at),
                Ask::Close => (held, frame) = (None, None),
            }
        }
        let (Some(frame), Some((path, reader))) = (frame, held.as_mut()) else { continue };
        if let Some(((width, height), pixels)) = make::small(reader, frame) {
            if !send(Answer::Frame { path: path.clone(), width, height, pixels }) {
                return;
            }
        }
    }
}

/// what the browser shows of the mini player: the file it plays or holds paused, and the place in it (0 to 1) once
/// its length is known
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub path: PathBuf,
    pub playing: bool,
    pub place: Option<f32>,
}

/// the window's end of the mini player: the reader, and the file asked to play
pub struct Mini {
    asks: Sender<Ask>,
    answers: Receiver<Answer>,
    now: Option<Playing>,
    /// the newest picture, not yet handed to the browser
    picture: Option<((u32, u32), Vec<u8>)>,
}

/// the file asked to play, and where it is
struct Playing {
    path: PathBuf,
    playing: bool,
    /// None until the reader has opened it
    open: Option<Open>,
    /// the place in seconds where the clock was last set, and since when it has run on from there while playing
    at: f64,
    since: Option<Instant>,
    /// the frame last asked of the reader
    asked: Option<usize>,
}

struct Open {
    frames: usize,
    rate: f64,
    length: Option<f64>,
    sound: Option<Audio>,
}

impl Playing {
    /// where it is now, in seconds: by its sound's clock while that runs, else by the wall clock from where it was
    /// last set. a missing device leaves the sound with no clock; a muted one still has one
    fn place(&self, now: Instant) -> f64 {
        let sounded = self.open.as_ref().and_then(|open| open.sound.as_ref()?.position()).filter(|_| self.playing);
        sounded.unwrap_or_else(|| self.at + self.since.map_or(0.0, |since| now.saturating_duration_since(since).as_secs_f64()))
    }

    /// runs on from where it is, its sound with it
    fn run(&mut self, speaker: &mut Speaker, now: Instant) {
        self.since = Some(now);
        if let Some(sound) = self.open.as_mut().and_then(|open| open.sound.as_mut()) {
            sound.play(speaker, self.at, 1.0, None);
        }
    }
}

impl Mini {
    /// the window's end, and the reader's two for `serve`.
    pub fn new() -> (Mini, Receiver<Ask>, Sender<Answer>) {
        let ((asks, theirs), (answers, ours)) = (mpsc::channel(), mpsc::channel());
        (Mini { asks, answers: ours, now: None, picture: None }, theirs, answers)
    }

    fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
    }

    /// once a pass, before the browser is drawn. `on` is the file whose picture the metadata column shows and could
    /// play, while the browser is on screen; `click` is a click on that picture since the last pass. a click plays
    /// it from the start, pauses it, or plays on from where it was paused. another file in the column, or none, stops
    /// it and lets the file go; so does its end, after which the column shows the poster again.
    pub fn update(&mut self, on: Option<&Path>, click: bool, speaker: &mut Speaker, now: Instant) {
        while let Ok(answer) = self.answers.try_recv() {
            let Some(p) = self.now.as_mut() else { continue };
            match answer {
                Answer::Opened { path, frames, rate, length, sound } if path == p.path && p.open.is_none() => {
                    p.open = Some(Open { frames, rate, length, sound });
                    if p.playing {
                        p.run(speaker, now);
                    }
                }
                Answer::Failed(path) if path == p.path => self.stop(),
                Answer::Frame { path, width, height, pixels } if path == p.path => self.picture = Some(((width, height), pixels)),
                _ => {}
            }
        }
        if self.now.as_ref().is_some_and(|p| Some(p.path.as_path()) != on) {
            self.stop();
        }
        if click {
            match (self.now.as_mut(), on) {
                (Some(p), _) if p.playing => {
                    p.at = p.place(now);
                    (p.playing, p.since) = (false, None);
                    if let Some(sound) = p.open.as_mut().and_then(|open| open.sound.as_mut()) {
                        sound.pause();
                    }
                }
                (Some(p), _) => {
                    p.playing = true;
                    if p.open.is_some() {
                        p.run(speaker, now);
                    }
                }
                (None, Some(path)) => {
                    self.ask(Ask::Open(path.to_path_buf()));
                    self.now = Some(Playing { path: path.to_path_buf(), playing: true, open: None, at: 0.0, since: None, asked: None });
                }
                (None, None) => {}
            }
        }
        let Some(p) = self.now.as_mut() else { return };
        let Some(open) = p.open.as_ref().filter(|_| p.playing) else { return };
        let place = p.place(now);
        if open.length.is_some_and(|length| place >= length) {
            return self.stop();
        }
        if open.frames > 0 {
            let frame = ((place * open.rate) as usize).min(open.frames - 1);
            if p.asked != Some(frame) {
                p.asked = Some(frame);
                self.ask(Ask::Frame(frame));
            }
        }
    }

    /// the file stops and is let go: the reader closes it, and its sound goes on a thread of its own, since letting
    /// it go waits for its decoder to finish what it is on
    fn stop(&mut self) {
        if let Some(p) = self.now.take() {
            self.ask(Ask::Close);
            std::thread::spawn(move || drop(p));
        }
        self.picture = None;
    }

    /// what the browser shows of it: from the click on, while the file is still opening too
    pub fn shown(&self, now: Instant) -> Option<Shown> {
        let p = self.now.as_ref()?;
        let length = p.open.as_ref().and_then(|open| open.length).filter(|length| *length > 0.0);
        Some(Shown { path: p.path.clone(), playing: p.playing, place: length.map(|length| (p.place(now) / length).clamp(0.0, 1.0) as f32) })
    }

    /// the newest picture since the last look
    pub fn take_picture(&mut self) -> Option<((u32, u32), Vec<u8>)> {
        self.picture.take()
    }

    /// it plays: the browser's cards are not heard meanwhile, so one thing sounds at a time
    pub fn playing(&self) -> bool {
        self.now.as_ref().is_some_and(|p| p.playing)
    }

    /// how long until it should be looked at again while it plays: its next frame, or for a sound file a moment
    pub fn due(&self, now: Instant) -> Option<Duration> {
        let p = self.now.as_ref().filter(|p| p.playing)?;
        let open = p.open.as_ref()?;
        if open.frames == 0 || open.rate <= 0.0 {
            return Some(SOUND_TICK);
        }
        let place = p.place(now);
        let next = ((place * open.rate).floor() + 1.0) / open.rate;
        Some(Duration::from_secs_f64((next - place).max(0.001)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// a clip of ten gray frames at ten a second, each as bright as its number
    struct Gray;

    impl Reader for Gray {
        fn frames(&self) -> usize {
            10
        }
        fn size(&self) -> (u32, u32) {
            (8, 4)
        }
        fn rate(&self) -> f64 {
            10.0
        }
        fn sound(&self) -> bool {
            false
        }
        fn keys(&self) -> Option<Vec<usize>> {
            None
        }
        fn read(&mut self, frame: usize, w: u32, h: u32) -> Option<Vec<u16>> {
            Some(vec![frame as u16 * 257; (w * h * 4) as usize])
        }
    }

    /// a mini player on its own reader, which logs every file it opens. a file named `*.wav` opens as a sound file
    /// of 2 s with no device to sound on, and one named `bad.*` does not open
    fn mini() -> (Mini, Arc<Mutex<Vec<PathBuf>>>) {
        let (mini, asks, answers) = Mini::new();
        let opened = Arc::new(Mutex::new(Vec::new()));
        let theirs = opened.clone();
        std::thread::spawn(move || {
            serve(asks, answers, || {}, |path| {
                theirs.lock().unwrap().push(path.to_path_buf());
                let name = path.file_name()?.to_string_lossy().into_owned();
                match () {
                    _ if name.starts_with("bad.") => None,
                    _ if name.ends_with(".wav") => Some(Opened { reader: None, sound: None, length: Some(2.0) }),
                    _ => Some(Opened { reader: Some(Gray), sound: None, length: None }),
                }
            })
        });
        (mini, opened)
    }

    /// passes until the reader has answered what was asked, at `now`, with no click
    fn settle(mini: &mut Mini, on: Option<&Path>, speaker: &mut Speaker, now: Instant) {
        for _ in 0..200 {
            mini.update(on, false, speaker, now);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_click_plays_from_the_start_and_another_pauses_and_holds_the_frame() {
        let (mut mini, _) = mini();
        let mut speaker = Speaker::new();
        let clip = PathBuf::from("clip.mov");
        let t = Instant::now();
        mini.update(Some(&clip), true, &mut speaker, t);
        // it plays from the click, before the file is open: the glyph goes, and a second click pauses
        assert_eq!(mini.shown(t), Some(Shown { path: clip.clone(), playing: true, place: None }));
        settle(&mut mini, Some(&clip), &mut speaker, t);
        // the clock starts when the file is open: its first frame, and the place at the start
        let (size, first) = mini.take_picture().expect("the first frame");
        assert_eq!((size, first[0]), ((8, 4), 0));
        assert_eq!(mini.shown(t), Some(Shown { path: clip.clone(), playing: true, place: Some(0.0) }));
        // half a second on: frame 5 of the ten a second, halfway through the file's one second
        let half = t + Duration::from_millis(500);
        settle(&mut mini, Some(&clip), &mut speaker, half);
        assert_eq!(mini.take_picture().expect("a later frame").1[0], 5);
        assert_eq!(mini.shown(half).unwrap().place, Some(0.5));
        // paused, the place holds whatever the clock does, and no frame is asked for
        mini.update(Some(&clip), true, &mut speaker, half);
        let later = half + Duration::from_secs(5);
        settle(&mut mini, Some(&clip), &mut speaker, later);
        assert_eq!(mini.shown(later), Some(Shown { path: clip.clone(), playing: false, place: Some(0.5) }));
        assert!(mini.take_picture().is_none() && mini.due(later).is_none());
        // a click plays on from there
        mini.update(Some(&clip), true, &mut speaker, later);
        let on = later + Duration::from_millis(200);
        settle(&mut mini, Some(&clip), &mut speaker, on);
        assert_eq!(mini.take_picture().expect("played on").1[0], 7);
    }

    #[test]
    fn it_stops_at_the_end_and_when_the_column_shows_another_file_or_none() {
        let (mut mini, _) = mini();
        let mut speaker = Speaker::new();
        let (clip, other) = (PathBuf::from("clip.mov"), PathBuf::from("other.mov"));
        let t = Instant::now();
        mini.update(Some(&clip), true, &mut speaker, t);
        settle(&mut mini, Some(&clip), &mut speaker, t);
        // at its end the poster comes back: nothing is shown and the next click starts it over
        settle(&mut mini, Some(&clip), &mut speaker, t + Duration::from_secs(1));
        assert_eq!(mini.shown(t), None);
        assert!(!mini.playing());
        // another card selected, or the browser left: stopped
        for on in [Some(other.as_path()), None] {
            mini.update(Some(&clip), true, &mut speaker, t);
            settle(&mut mini, Some(&clip), &mut speaker, t);
            assert!(mini.shown(t).is_some());
            mini.update(on, false, &mut speaker, t);
            assert_eq!(mini.shown(t), None);
            assert!(mini.take_picture().is_none());
        }
        // a click with no file in the column does nothing; a file that will not open goes back to its poster
        mini.update(None, true, &mut speaker, t);
        assert!(!mini.playing());
        let bad = PathBuf::from("bad.mov");
        mini.update(Some(&bad), true, &mut speaker, t);
        settle(&mut mini, Some(&bad), &mut speaker, t);
        assert!(!mini.playing() && mini.shown(t).is_none());
    }

    #[test]
    fn a_sound_file_plays_its_place_over_its_picture() {
        let (mut mini, _) = mini();
        let mut speaker = Speaker::new();
        let wav = PathBuf::from("mix.wav");
        let t = Instant::now();
        mini.update(Some(&wav), true, &mut speaker, t);
        settle(&mut mini, Some(&wav), &mut speaker, t);
        settle(&mut mini, Some(&wav), &mut speaker, t + Duration::from_millis(500));
        // no frames: no picture of its own, the place moves on the wall clock with no device to sound on
        assert!(mini.take_picture().is_none());
        assert_eq!(mini.shown(t + Duration::from_millis(500)).unwrap().place, Some(0.25));
        assert_eq!(mini.due(t), Some(SOUND_TICK));
        settle(&mut mini, Some(&wav), &mut speaker, t + Duration::from_secs(2));
        assert_eq!(mini.shown(t), None, "stopped at its end");
    }

    /// nothing is opened until a click asks for it: on a network volume that click is the asking (adr 0004), and it
    /// opens that one file
    #[test]
    fn nothing_is_opened_before_the_click() {
        let (mut mini, opened) = mini();
        let mut speaker = Speaker::new();
        let t = Instant::now();
        let (a, b) = (PathBuf::from(r"\\nas\share\a.mov"), PathBuf::from(r"\\nas\share\b.mov"));
        settle(&mut mini, Some(&a), &mut speaker, t);
        settle(&mut mini, Some(&b), &mut speaker, t);
        assert!(opened.lock().unwrap().is_empty(), "a file was opened before a click");
        mini.update(Some(&b), true, &mut speaker, t);
        settle(&mut mini, Some(&b), &mut speaker, t);
        assert_eq!(*opened.lock().unwrap(), vec![b]);
    }

    /// the place is the clock's over the length, held to the picture's ends; and a frame is asked for when it is due
    #[test]
    fn the_place_follows_the_clock_and_the_next_look_is_the_next_frame() {
        let t = Instant::now();
        let p = Playing { path: PathBuf::from("clip.mov"), playing: true, open: Some(Open { frames: 10, rate: 10.0, length: Some(1.0), sound: None }), at: 0.25, since: Some(t), asked: None };
        let (mini, ..) = Mini::new();
        let mini = Mini { now: Some(p), ..mini };
        assert_eq!(mini.shown(t + Duration::from_millis(250)).unwrap().place, Some(0.5));
        let due = mini.due(t + Duration::from_millis(10)).unwrap().as_secs_f64();
        assert!((due - 0.04).abs() < 1e-6, "{due}");
    }
}
