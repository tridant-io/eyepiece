//! the maker of the browser's pictures: a thread with a graphics device of its own and no window, and
//! one clip open at a time, read through the same lanes and shaders as the window's clips (`player::View`).

use crate::audio::Audio;
use crate::player::View;
use crate::sound;
use crate::sys::Gpu;
use crate::browse;
use crate::media::clip::{Clip, Lane, UNCOUNTED};
use crate::event::Event;
use crate::preview::make::{self, Pictures, Reader};
use crate::preview::mini::{self, Mini, Opened};
use crate::preview::spare::{self, Spare};
use crate::preview::Cache;
use std::cell::OnceCell;
use std::mem::ManuallyDrop;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// how long a frame is waited for before the picture is left out: a long group of 4K frames decodes within it
const WAIT: Duration = Duration::from_secs(5);
/// the largest file read through to count its frames for a card's picture. a target, set by one measurement: ffprobe's
/// packet count of a 537 MB mkv took 0.57 s on the dev machine's nvme disk, the file already in the system's cache
/// (2026-12-08). a slower disk reads a file this size in seconds; larger files keep their plain card
const COUNT_UP_TO: u64 = 1 << 30;

/// how many makers of the browser's pictures there are. two made a folder's posters 1.5 to 1.8 times as fast as one;
/// four were about 1.3 times as fast again on 4K clips, for twice the graphics memory (docs/development.md, 2026-12-08)
const MAKERS: usize = 2;
/// how long a maker has nothing to make before it lets its device go, with what the decoders left on it: after the
/// posters of a folder of 4K clips the player held 74 MB with it let go, against 513 to 524 MB (docs/development.md,
/// 2026-12-08). the next picture wanted then waits for a new device, about 0.15 s
const REST: Duration = Duration::from_secs(5);

/// starts the makers, each a thread with a device of its own. they make nothing while `playing` is set. the first
/// alone reads a share's files, so a share is read one file at a time. None when no thread will start.
pub fn start(playing: Arc<AtomicBool>) -> Option<Pictures> {
    let (pictures, wants, got) = Pictures::new();
    let maker = |asked_too: bool| {
        let (wants, got, playing) = (wants.clone(), got.clone(), playing.clone());
        let work = move || loop {
            // the device is made when the first picture is wanted of this maker, not at launch: a player that never
            // shows its browser never pays for it. with no device there are no pictures, and the cards stay plain.
            // a maker with nothing to make for a while lets its device go, and what the decoders left on it
            let gpu: OnceCell<Option<Gpu>> = OnceCell::new();
            let rested = make::serve(wants.clone(), got.clone(), Cache::open(), &playing, asked_too, Some(REST), |path, poster| {
                let open = Open::for_picture(gpu.get_or_init(|| Gpu::offscreen().ok()).as_ref()?, path, &playing)?;
                Some(if poster { open.keys_only() } else { open })
            });
            if !rested {
                break;
            }
        };
        std::thread::Builder::new().name("pictures".into()).spawn(work).is_ok()
    };
    // without the others the first makes them all
    let started = maker(true);
    (1..MAKERS).for_each(|_| {
        maker(false);
    });
    started.then_some(pictures)
}

/// starts the spare reader of the clip on screen, which wakes the window when it has an answer, and makes no timebar
/// strip while `playing` is set. its device too is made when first needed. None when its thread will not start.
pub fn start_spare(wake: Sender<Event>, playing: Arc<AtomicBool>) -> Option<Spare> {
    let (spare, asks, answers) = Spare::new();
    let work = move || {
        let gpu: OnceCell<Option<Gpu>> = OnceCell::new();
        let told = || {
            let _ = wake.send(Event::Wake);
        };
        spare::serve(asks, answers, &playing, told, |path| Open::new(gpu.get_or_init(|| Gpu::offscreen().ok()).as_ref()?, path).map(Open::keys_only));
    };
    std::thread::Builder::new().name("spare reader".into()).spawn(work).ok().map(|_| spare)
}

/// starts the mini player's reader, which wakes the window when it has an answer. its device too is made when first
/// needed: when a file is first asked to play. None when its thread will not start.
pub fn start_mini(wake: Sender<Event>) -> Option<Mini> {
    let (mini, asks, answers) = Mini::new();
    let work = move || {
        let gpu: OnceCell<Option<Gpu>> = OnceCell::new();
        let told = || {
            let _ = wake.send(Event::Wake);
        };
        mini::serve(asks, answers, told, |path| to_play(&gpu, path));
    };
    std::thread::Builder::new().name("mini player".into()).spawn(work).ok().map(|_| mini)
}

/// a file the user asked to play in the mini player: a file whose frames are not listed up front is counted, as
/// opening it does, and a sound file (by its streams) has no frames to read, only its sound and its length
fn to_play<'a>(gpu: &'a OnceCell<Option<Gpu>>, path: &Path) -> Option<Opened<Open<'a>>> {
    let file = path.to_str()?;
    let clip = Clip::open_counting(file, &AtomicUsize::new(0), &AtomicBool::new(false)).ok()?;
    if clip.is_sound() {
        return Some(Opened { reader: None, sound: Some(Audio::open(file).ok()??), length: sound::length(file) });
    }
    let sound = if clip.has_sound { Audio::open(file).ok().flatten() } else { None };
    Some(Opened { reader: Some(Open::of(gpu.get_or_init(|| Gpu::offscreen().ok()).as_ref()?, clip)?), sound, length: None })
}

struct Open<'a> {
    gpu: &'a Gpu,
    view: ManuallyDrop<View>,
}

impl Drop for Open<'_> {
    /// the clip goes first, then the device is flushed: it has no window and never presents, and without a flush
    /// what the clip's decoder held on it stayed taken
    fn drop(&mut self) {
        // safe: the view is not touched again
        unsafe { ManuallyDrop::drop(&mut self.view) };
        self.gpu.flush();
    }
}

impl<'a> Open<'a> {
    fn new(gpu: &'a Gpu, path: &Path) -> Option<Open<'a>> {
        // a file that would have to be read through to count its frames gets no picture for that
        Open::of(gpu, Clip::open_known(path.to_str()?).ok()?)
    }

    /// `new`, for a card's picture. a file that lists no frames up front (mkv, a fragmented mp4) had no picture, as
    /// counting them reads the whole file (the owner, 2026-12-08: "mkv plays, but thumbnails don't appear to be
    /// generated"): one on a disk of this machine, and no larger than `COUNT_UP_TO`, is counted for it, once, as its
    /// pictures are kept after. `stop` ends the count: nothing is made while a clip plays.
    fn for_picture(gpu: &'a Gpu, path: &Path, stop: &AtomicBool) -> Option<Open<'a>> {
        let file = path.to_str()?;
        let clip = Clip::open_known(file).or_else(|why| {
            let small = std::fs::metadata(path).is_ok_and(|m| m.len() <= COUNT_UP_TO);
            if why.ends_with(UNCOUNTED) && small && browse::volume_of(path) == browse::Volume::Local {
                Clip::open_counting(file, &AtomicUsize::new(0), stop)
            } else {
                Err(why)
            }
        });
        Open::of(gpu, clip.ok()?)
    }

    fn of(gpu: &'a Gpu, mut clip: Clip) -> Option<Open<'a>> {
        // a sound has no picture to give
        if clip.is_sound() {
            return None;
        }
        // one picture at a time and never a step back
        clip.keep_nothing();
        // the rate of the display is nothing to a clip that never plays
        let view = View::new(gpu, clip, 60.0).ok()?;
        // one frame at a time, and none kept: 24 frames of a 4K float sequence would be 3 GB
        match &view.clip.lane {
            Lane::Hap(hap) => hap.source.keep_only_wanted(),
            Lane::Video(video) => video.source.keep_only_wanted(),
            Lane::Stills(stills) => stills.source.keep_only_wanted(),
            Lane::Waiting(_) | Lane::Sound(_) => {}
        }
        Some(Open { gpu, view: ManuallyDrop::new(view) })
    }

    /// for the timebar's reader, which asks a clip with long groups for its key frames alone
    /// (`VideoLane::keys_only`), and for a card's poster.
    fn keys_only(self) -> Self {
        if let Lane::Video(video) = &self.view.clip.lane {
            video.keys_only();
        }
        self
    }
}

impl Reader for Open<'_> {
    fn frames(&self) -> usize {
        self.view.clip.timeline.frames()
    }

    fn size(&self) -> (u32, u32) {
        let (w, h) = self.view.clip.upright();
        (w as u32, h as u32)
    }

    fn rate(&self) -> f64 {
        self.view.clip.timeline.fps()
    }

    fn sound(&self) -> bool {
        self.view.clip.has_sound
    }

    fn keys(&self) -> Option<Vec<usize>> {
        match &self.view.clip.lane {
            Lane::Video(video) if !video.alone => Some(video.keys()),
            Lane::Video(_) | Lane::Hap(_) | Lane::Stills(_) | Lane::Sound(_) => None,
            Lane::Waiting(_) => Some(Vec::new()),
        }
    }

    fn read(&mut self, frame: usize, w: u32, h: u32) -> Option<Vec<u16>> {
        self.view.transport.go(frame as i64);
        // this frame and no other: nothing is read ahead for a picture
        let until = Instant::now() + WAIT;
        while self.view.waiting() && Instant::now() < until {
            self.view.load_wanting(self.gpu, Duration::from_millis(50), &[frame]);
        }
        if self.view.waiting() || self.view.fault.is_some() {
            return None;
        }
        self.view.read(self.gpu, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::spare::{Answer, Ask};
    use std::path::PathBuf;

    fn media(name: &str) -> PathBuf {
        PathBuf::from(format!("{}/tests/media/{name}", env!("CARGO_MANIFEST_DIR")))
    }

    /// the timebar's reader of a clip, on a thread of its own as the window's is, and standing still
    fn timebar_reader() -> Spare {
        let (spare, asks, answers) = Spare::new();
        std::thread::spawn(move || {
            let gpu = Gpu::offscreen().expect("a graphics device");
            spare::serve(asks, answers, &AtomicBool::new(false), || {}, |path| Open::new(&gpu, path).map(Open::keys_only));
        });
        spare
    }

    /// the next answer, to the millisecond or so, or None when there is none for so long: what the window has already
    /// is not read again
    fn answered(spare: &Spare, wait: Duration) -> Option<Answer> {
        let until = Instant::now() + wait;
        while Instant::now() < until {
            if let Some(answer) = spare.take() {
                return Some(answer);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    }

    /// the timebar's pictures of real clips, timed at the reader, standing still, as the window asks for them: ten
    /// frames under the pointer spread over the clip, each asked for alone and timed to its picture (the frame, or
    /// the key frame nearest it), before there is a strip; then the strip (how many pictures, the room they take,
    /// and how long to the first and to the whole); then the ten again, of which those the strip has are not read.
    /// the clips are the files in EYEPIECE_HOVER, separated by `;`:
    /// `cargo test --release timebar_pictures_are_timed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn the_timebar_pictures_are_timed() {
        let gpu = Gpu::offscreen().expect("a graphics device");
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        for path in std::env::var("EYEPIECE_HOVER").expect("EYEPIECE_HOVER names the clips").split(';').map(PathBuf::from) {
            let frames = Open::new(&gpu, &path).expect("it opens").frames();
            let spare = timebar_reader();
            let hovers = |when: &str| {
                let (mut times, mut had) = (Vec::new(), 0);
                for i in 0..10 {
                    let asked = Instant::now();
                    spare.ask(Ask::Frame { path: path.clone(), frame: (2 * i + 1) * frames / 20, playing: false, exact: false });
                    match answered(&spare, Duration::from_secs(2)) {
                        Some(Answer::Frame { frame, .. }) => times.push(format!("{:.0} ({frame})", ms(asked.elapsed()))),
                        _ => had += 1,
                    }
                }
                println!("  under the pointer, {when}: ms (frame) {}; {had} had already", times.join(" "));
            };
            println!("{}: {frames} frames", path.display());
            hovers("with no strip");
            let asked = Instant::now();
            spare.ask(Ask::Strip(path.clone()));
            let (mut made, mut bytes, mut first, mut whole) = (0, 0, None, Duration::ZERO);
            while let Some(Answer::Frame { pixels, .. }) = answered(&spare, Duration::from_secs(5)) {
                whole = asked.elapsed();
                first.get_or_insert(whole);
                (made, bytes) = (made + 1, bytes + pixels.len());
            }
            println!("  strip of {made} in {:.1} MB, the first in {:.0} ms, all in {:.0} ms", bytes as f64 / 1e6, ms(first.unwrap_or_default()), ms(whole));
            hovers("with the strip");
        }
    }

    /// what a marker of the trim costs at the reader, on the same clips: the very frame asked for, each timed to its
    /// picture. the last frame of the clip's longest group asked from the clip's start, which costs the most; thirty
    /// frames back from it a frame at a time, as a slow drag asks for them, and the thirty forward again; then a fast
    /// drag, 120 frames asked 4 ms apart, which is faster than they are read: how many were read, and how long after
    /// the last was asked for its picture came.
    /// `cargo test --release a_markers_frames_are_timed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn a_markers_frames_are_timed() {
        let gpu = Gpu::offscreen().expect("a graphics device");
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        for path in std::env::var("EYEPIECE_HOVER").expect("EYEPIECE_HOVER names the clips").split(';').map(PathBuf::from) {
            let (frames, keys) = {
                let open = Open::new(&gpu, &path).expect("it opens");
                (open.frames(), open.keys().unwrap_or_default())
            };
            let groups = keys.iter().zip(keys.iter().skip(1).chain([&frames])).map(|(key, next)| (next - key, next - 1));
            let (longest, deep) = groups.max().unwrap_or((1, frames / 2));
            let spare = timebar_reader();
            let ask = |frame: usize| spare.ask(Ask::Frame { path: path.clone(), frame, playing: false, exact: true });
            let read = |frame: usize| {
                let asked = Instant::now();
                ask(frame);
                match answered(&spare, Duration::from_secs(6)) {
                    Some(Answer::Frame { frame: at, .. }) if at == frame => ms(asked.elapsed()),
                    _ => panic!("no picture of frame {frame}"),
                }
            };
            let spread = |mut times: Vec<f64>| {
                times.sort_by(f64::total_cmp);
                format!("median {:.0} ms, most {:.0} ms", times[times.len() / 2], times[times.len() - 1])
            };
            println!("{}: {frames} frames, its longest group {longest}", path.display());
            println!("  frame 0, which opens the clip: {:.0} ms", read(0));
            println!("  frame {deep}, the last of that group: {:.0} ms", read(deep));
            let far = deep.saturating_sub(30);
            println!("  back a frame at a time to {far}: {}", spread((far..deep).rev().map(read).collect()));
            println!("  and forward again: {}", spread((far + 1..=deep).map(read).collect()));
            // (to the frame before it: the reader does not read again the picture it answered last)
            let (from, to) = (deep.saturating_sub(121), deep - 1);
            for frame in from..to {
                ask(frame);
                std::thread::sleep(Duration::from_millis(4));
            }
            let asked = Instant::now();
            ask(to);
            let mut pictures = 0;
            while let Some(Answer::Frame { frame, .. }) = answered(&spare, Duration::from_secs(6)) {
                pictures += 1;
                if frame == to {
                    break;
                }
            }
            println!("  a fast drag from {from} to {to}: {pictures} pictures read, the last {:.0} ms after it was asked for", ms(asked.elapsed()));
        }
    }

    /// the mini player's pace on real clips, played silent on the wall clock as the window plays them: of the frames
    /// due in three seconds from the first picture, how many came, and the longest gap between two. the clips are the
    /// files in EYEPIECE_HOVER, separated by `;`: `cargo test the_mini_players_pace_is_timed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn the_mini_players_pace_is_timed() {
        for path in std::env::var("EYEPIECE_HOVER").expect("EYEPIECE_HOVER names the clips").split(';').map(PathBuf::from) {
            let (mut mini, asks, answers) = Mini::new();
            std::thread::spawn(move || {
                let gpu = Gpu::offscreen().expect("a graphics device");
                mini::serve(asks, answers, || {}, |path| Some(Opened { reader: Some(Open::new(&gpu, path)?), sound: None, length: None }));
            });
            let mut speaker = crate::audio::Speaker::new();
            let asked = Instant::now();
            mini.update(Some(&path), true, &mut speaker, asked);
            let (mut first, mut last, mut shown, mut gap) = (None, None, 0, Duration::ZERO);
            while first.is_none_or(|first: Instant| first.elapsed() < Duration::from_secs(3)) && asked.elapsed() < Duration::from_secs(20) {
                mini.update(Some(&path), false, &mut speaker, Instant::now());
                if mini.take_picture().is_some() {
                    let now = Instant::now();
                    first.get_or_insert(now);
                    gap = gap.max(last.map_or(Duration::ZERO, |last| now - last));
                    (last, shown) = (Some(now), shown + 1);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            let first = first.expect("a picture");
            let rate = Open::new(&Gpu::offscreen().expect("a graphics device"), &path).expect("it opens").rate();
            println!("{}: {rate} fps, the first picture {:.0} ms after the click, then {shown} of {:.0} frames due in 3 s, the longest gap {:.0} ms", path.display(), (first - asked).as_secs_f64() * 1000.0, rate * 3.0, gap.as_secs_f64() * 1000.0);
        }
    }

    /// a card's picture for a file that lists no frames up front, on a disk of this machine and not a large one: it
    /// is counted for it (the owner, 2026-12-08: "mkv plays, but thumbnails don't appear to be generated"). a count
    /// stopped, as it is when a clip starts to play, gives no picture. each is a copy this run has not counted
    #[test]
    fn a_small_local_file_that_lists_no_frames_is_counted_for_its_picture() {
        let gpu = Gpu::offscreen().expect("a graphics device");
        let copy = |tag: &str| {
            let to = std::env::temp_dir().join(format!("eyepiece-picture-{tag}-{}.mkv", std::process::id()));
            std::fs::copy(media("h264_64.mkv"), &to).expect("a copy");
            to
        };
        let (counted, stopped) = (copy("counted"), copy("stopped"));
        let frames = Open::for_picture(&gpu, &counted, &AtomicBool::new(false)).map(|open| open.frames());
        let none = Open::for_picture(&gpu, &stopped, &AtomicBool::new(true)).is_none();
        for file in [counted, stopped] {
            std::fs::remove_file(file).expect("the copy goes");
        }
        assert_eq!((frames, none), (Some(12), true));
    }

    /// the mini player plays what a tab would open: a file whose frames are counted on opening, and one that is sound
    /// by its streams whatever its name, with its length; a video with sound has its sound, one without none. a file
    /// that is no clip does not open
    #[test]
    fn the_mini_player_opens_what_a_tab_would() {
        let gpu = OnceCell::new();
        let frames = |path: &Path| to_play(&gpu, path).map(|o| (o.reader.map(|r| r.frames()), o.sound.is_some(), o.length.map(f64::round)));
        assert_eq!(frames(&media("h264_64.mkv")), Some((Some(12), false, None)));
        assert_eq!(frames(&media("tone48_stereo.mov")), Some((Some(24), true, None)));
        assert_eq!(frames(&media("tone48_mono.wav")), Some((None, true, Some(1.0))));
        let named = std::env::temp_dir().join(format!("eyepiece-mini-sound-{}.mov", std::process::id()));
        std::fs::copy(media("tone48_mono.wav"), &named).expect("a copy");
        let opened = frames(&named);
        std::fs::remove_file(&named).expect("the copy goes");
        assert_eq!(opened, Some((None, true, Some(1.0))));
        assert!(frames(&PathBuf::from(format!("{}/Cargo.toml", env!("CARGO_MANIFEST_DIR")))).is_none());
    }

    /// clips with long groups: h.264 with a key frame every 8, shown where the file places them, and hevc from x265
    /// with one every 24, whose open groups store after each key frame but the first a picture that is shown before
    /// it and needs the group before (key frames at places 23 and 47 are frames 24 and 48). the strip (a frame every
    /// two seconds: the key frames nearest 0 and 60) and the pictures for frames under the pointer are each the very
    /// frame they say, and none costs a group: in h.264 the reader decodes on from frame 1 to 16 (fewer than 16 to go)
    /// and seeks back to 8; in hevc it seeks to the key frame at place 47, whose first picture is frame 48, and takes
    /// that rather than decode the group before for frame 47, and so on to 24. a picture had already is not read again
    #[test]
    fn the_timebar_gets_key_frames_alone_of_a_clip_with_long_groups() {
        let gpu = Gpu::offscreen().expect("a graphics device");
        let clips = [("h264_320.mp4", vec![15, 5, 7, 9], vec![(0, true), (16, false), (8, false)]), ("hevc_open_320.mp4", vec![20, 26, 60, 5], vec![(48, true), (0, true), (24, false)])];
        for (name, hovers, wanted) in clips {
            let spare = timebar_reader();
            spare.ask(Ask::Strip(media(name)));
            let mut got = Vec::new();
            let mut take = |wait| {
                while let Some(Answer::Frame { frame, pixels, strip, .. }) = answered(&spare, wait) {
                    let exact = make::small(&mut Open::new(&gpu, &media(name)).expect("it opens"), frame).expect("the frame").1;
                    assert!(pixels == exact, "{name}: the picture given as frame {frame} is another frame");
                    got.push((frame, strip));
                }
            };
            take(Duration::from_secs(3));
            for frame in hovers {
                spare.ask(Ask::Frame { path: media(name), frame, playing: false, exact: false });
                take(Duration::from_secs(1));
            }
            assert_eq!(got, wanted, "{name}");
        }
    }

    /// a marker of the trim shows the frame it names: asked for exactly, the reader of key frames gives the frame
    /// itself, decoded from the key frame before it, in the same clips. going on, going back, a key frame, the last
    /// frame. in the hevc, places 23 and 47 hold key frames that are shown as frames 24 and 48, and frames 23 and 47
    /// are the group before's. each is that frame when it is the first thing asked of its place (47), when the pointer
    /// was just near it and got the key frame for it (22, then 23), and once the reader knows (23 again)
    #[test]
    fn the_timebar_gets_the_very_frame_asked_for_exactly_of_a_clip_with_long_groups() {
        let gpu = Gpu::offscreen().expect("a graphics device");
        let exactly = |frames: &[usize]| frames.iter().map(|&frame| (frame, true, frame)).collect::<Vec<_>>();
        let hevc = [exactly(&[47]), vec![(22, false, 24)], exactly(&[23, 20, 26, 24, 23, 71, 48])].concat();
        for (name, asks) in [("h264_320.mp4", exactly(&[15, 5, 8, 7, 23, 0])), ("hevc_open_320.mp4", hevc)] {
            let spare = timebar_reader();
            // a reader of every frame, as a card's is, to tell each picture by
            let mut every = Open::new(&gpu, &media(name)).expect("it opens");
            for (frame, exact, wanted) in asks {
                spare.ask(Ask::Frame { path: media(name), frame, playing: false, exact });
                let Some(Answer::Frame { frame: at, pixels, strip, .. }) = answered(&spare, Duration::from_secs(10)) else { panic!("{name}: no picture of frame {frame}") };
                assert_eq!((at, strip), (wanted, false), "{name}: asked for frame {frame}");
                assert!(pixels == make::small(&mut every, at).expect("the frame").1, "{name}: the picture given as frame {at} is another frame");
            }
        }
    }

    /// a real clip's seam: its last frame against its first differs, and a frame against itself does not.
    #[test]
    fn a_clips_last_frame_is_compared_with_its_first() {
        let gpu = Gpu::offscreen().expect("a graphics device");
        let mut open = Open::new(&gpu, Path::new(&format!("{}/tests/media/hapq_64.mov", env!("CARGO_MANIFEST_DIR")))).expect("it opens");
        let (last, first) = (open.read(open.frames() - 1, 64, 64).expect("the last frame"), open.read(0, 64, 64).expect("the first"));
        let seam = spare::compare(&last, &first);
        assert!(!seam.identical && seam.change > 0.0, "{seam:?}");
        assert!(spare::compare(&first, &open.read(0, 64, 64).expect("the first again")).identical);
    }

    /// a clip whose file asks to be turned is read upright, for its card and the timebar: its size turned, and each
    /// pixel the one the same clip untagged has there once turned a quarter clockwise.
    #[test]
    fn a_clip_the_file_turns_is_read_upright() {
        let gpu = Gpu::offscreen().expect("a graphics device");
        let mut plain = Open::new(&gpu, &media("h264_320.mp4")).expect("it opens");
        let mut turned = Open::new(&gpu, &media("h264_320_turn90.mp4")).expect("it opens");
        assert_eq!((plain.size(), turned.size()), ((320, 180), (180, 320)));
        let (plain, turned) = (plain.read(5, 320, 180).expect("the frame"), turned.read(5, 180, 320).expect("the frame"));
        for (x, y) in (0..180).flat_map(|x| (0..320).map(move |y| (x, y))) {
            assert_eq!(turned[(y * 180 + x) * 4..][..4], plain[((179 - x) * 320 + y) * 4..][..4], "pixel {x},{y}");
        }
    }

    /// a folder's posters, timed at the maker's reader with no browser: each file opened as a card's picture opens it,
    /// its poster read and made small and stored, and the file let go, by EYEPIECE_WORKERS makers at once (1 when
    /// not set, 0 for the probe alone), each with a device of its own. EYEPIECE_POSTERS names the folders or files,
    /// separated by ';', gone through EYEPIECE_ROUNDS times; EYEPIECE_KEYS reads the poster as the maker does, at
    /// the key frame `make::key_poster` names, and without it the poster's own frame is read; EYEPIECE_PROBE names a clip another thread opens over and over meanwhile, for its first
    /// frame at its own size, as a file opened in the window is; EYEPIECE_PHASES prints each file's times;
    /// EYEPIECE_CACHE names the cache the pictures go to, and without it none is written.
    /// `cargo test --release a_folders_posters_are_timed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn a_folders_posters_are_timed() {
        use crate::preview::Previews;
        use std::sync::atomic::Ordering::Relaxed;
        use std::sync::Mutex;
        let var = |name: &str| std::env::var(name).ok();
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let number = |name: &str| var(name).map_or(1, |n| n.parse::<usize>().expect("a number"));
        let (workers, rounds, keys) = (number("EYEPIECE_WORKERS"), number("EYEPIECE_ROUNDS"), var("EYEPIECE_KEYS").is_some());
        let mut once: Vec<PathBuf> = Vec::new();
        for given in var("EYEPIECE_POSTERS").expect("EYEPIECE_POSTERS names the folders").split(';').map(PathBuf::from) {
            if given.is_dir() {
                let video = |p: &PathBuf| p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["mov", "mp4", "mkv", "mxf", "webm", "avi", "m4v"].contains(&e.to_ascii_lowercase().as_str()));
                let mut inside: Vec<PathBuf> = std::fs::read_dir(&given).expect("it lists").flatten().map(|e| e.path()).filter(video).collect();
                inside.sort();
                once.extend(inside);
            } else {
                once.push(given);
            }
        }
        let files: Vec<PathBuf> = (0..rounds).flat_map(|_| once.clone()).collect();
        let cache = var("EYEPIECE_CACHE").and_then(|_| Cache::open());
        let (next, done) = (AtomicUsize::new(0), AtomicBool::new(false));
        // of each file: its place, what it is, and its times: open, count, view, read, put, let go
        let rows: Mutex<Vec<(usize, String, String, [f64; 6], bool)>> = Mutex::new(Vec::new());
        let began = Instant::now();
        let (mut devices, mut wall, mut probed) = (Vec::new(), Duration::ZERO, Vec::new());
        std::thread::scope(|s| {
            let probe = var("EYEPIECE_PROBE").map(PathBuf::from).map(|clip| {
                let done = &done;
                s.spawn(move || {
                    let gpu = Gpu::offscreen().expect("a graphics device");
                    let mut times = Vec::new();
                    while if workers == 0 { times.len() < 10 } else { !done.load(Relaxed) } {
                        let asked = Instant::now();
                        let mut reader = Open::new(&gpu, &clip).expect("the probe opens");
                        let (w, h) = reader.size();
                        reader.read(0, w, h).expect("the probe's first frame");
                        drop(reader);
                        times.push(ms(asked.elapsed()));
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    times
                })
            });
            let makers: Vec<_> = (0..workers)
                .map(|_| {
                    s.spawn(|| {
                        let asked = Instant::now();
                        let gpu = Gpu::offscreen().expect("a graphics device");
                        let device = ms(asked.elapsed());
                        while let Some((i, path)) = Some(next.fetch_add(1, Relaxed)).and_then(|i| Some((i, files.get(i)?))) {
                            let file = path.to_str().expect("a path in utf-8");
                            let name = path.file_name().unwrap().to_string_lossy().into_owned();
                            let length = std::fs::metadata(path).map_or(0, |m| m.len());
                            let mut t = [0.0; 6];
                            let asked = Instant::now();
                            let known = Clip::open_known(file);
                            t[0] = ms(asked.elapsed());
                            let asked = Instant::now();
                            let clip = match known {
                                Ok(clip) => Some(clip),
                                Err(why) if why.ends_with(UNCOUNTED) && length <= COUNT_UP_TO && browse::volume_of(path) == browse::Volume::Local => {
                                    let clip = Clip::open_counting(file, &AtomicUsize::new(0), &AtomicBool::new(false)).ok();
                                    t[1] = ms(asked.elapsed());
                                    clip
                                }
                                Err(_) => None,
                            };
                            let asked = Instant::now();
                            let reader = clip.and_then(|clip| Open::of(&gpu, clip));
                            t[2] = ms(asked.elapsed());
                            let Some(mut reader) = reader else {
                                rows.lock().unwrap().push((i, name, format!("no picture, {:.0} MB", length as f64 / 1e6), t, false));
                                continue;
                            };
                            // a key frame is taken as it is, as the timebar's reader takes it
                            if keys {
                                reader = reader.keys_only();
                            }
                            let (frames, (w, h)) = (reader.frames(), reader.size());
                            let (mut frame, groups) = (make::poster(frames), reader.keys());
                            if let Some(key) = groups.as_deref().filter(|_| keys).and_then(|g| make::key_poster(Some(g), frames)) {
                                frame = key;
                            }
                            // how many frames are decoded for it: from the key frame before it
                            let deep = groups.as_ref().and_then(|g| g.iter().rev().find(|k| **k <= frame).map(|k| frame - k + 1)).unwrap_or(1);
                            let asked = Instant::now();
                            let small = make::small(&mut reader, frame);
                            t[3] = ms(asked.elapsed());
                            let asked = Instant::now();
                            if let (Some(cache), Some(((pw, ph), pixels))) = (&cache, &small) {
                                let modified = std::fs::metadata(path).and_then(|m| m.modified()).expect("its time");
                                let previews = Previews { width: *pw, height: *ph, clip_frames: frames, frames: vec![frame], pixels: pixels.clone(), sound: reader.sound() };
                                cache.put(&Cache::key(path, length, modified), &previews).expect("it is stored");
                                t[4] = ms(asked.elapsed());
                            }
                            let lane = match &reader.view.clip.lane {
                                Lane::Hap(_) => "hap",
                                Lane::Video(video) if video.layout.hardware => "hardware",
                                Lane::Video(_) => "software",
                                Lane::Stills(_) => "stills",
                                Lane::Waiting(_) | Lane::Sound(_) => "other",
                            };
                            let asked = Instant::now();
                            drop(reader);
                            t[5] = ms(asked.elapsed());
                            rows.lock().unwrap().push((i, name, format!("{lane} {w}x{h}, {frames} frames, {:.0} MB, frame {frame}, {deep} decoded", length as f64 / 1e6), t, small.is_some()));
                        }
                        device
                    })
                })
                .collect();
            devices = makers.into_iter().map(|m| m.join().expect("a maker")).collect();
            wall = began.elapsed();
            done.store(true, Relaxed);
            probed = probe.map(|p| p.join().expect("the probe")).unwrap_or_default();
        });
        let mut rows = rows.into_inner().unwrap();
        rows.sort_by_key(|row| row.0);
        if var("EYEPIECE_PHASES").is_some() {
            println!("ms: open count view read put let-go");
            for (_, name, what, t, ok) in &rows {
                println!("{:>6.0} {:>6.0} {:>6.0} {:>6.0} {:>6.0} {:>6.0}  {}{name}: {what}", t[0], t[1], t[2], t[3], t[4], t[5], if *ok { "" } else { "NO PICTURE " });
            }
        }
        let sum = |k: usize| rows.iter().map(|row| row.3[k]).sum::<f64>();
        let made = rows.iter().filter(|row| row.4).count();
        println!("workers {workers}, keys {keys}: {made} posters of {} files in {:.0} ms, {:.1} a second", rows.len(), ms(wall), made as f64 / wall.as_secs_f64().max(1e-9));
        println!("  summed ms: open {:.0}, count {:.0}, view {:.0}, read {:.0}, put {:.0}, let go {:.0}; devices {devices:.0?}", sum(0), sum(1), sum(2), sum(3), sum(4), sum(5));
        if !probed.is_empty() {
            probed.sort_by(f64::total_cmp);
            println!("  probe: {} opens, median {:.0} ms, slowest {:.0} ms", probed.len(), probed[probed.len() / 2], probed[probed.len() - 1]);
        }
    }

    /// a card's poster of real clips with long groups, through the maker: the key frame nearest the middle, as the
    /// frame it is shown as, and its picture is that frame's. h.264 with a key frame every 8 (24 frames, the
    /// poster's own 12: the key frame at 8, the earlier of two as near); hevc with open groups (72 frames, the
    /// poster's own 37: the key frame at place 47, which is frame 48). then all the previews: the very frames, the middle one with them.
    #[test]
    fn a_cards_poster_is_a_key_frame_of_a_clip_with_long_groups() {
        for (name, key, middle) in [("h264_320.mp4", 8, 12), ("hevc_open_320.mp4", 48, 37)] {
            let (pictures, wants, got) = Pictures::new();
            let worker = std::thread::spawn(move || {
                let gpu = Gpu::offscreen().expect("a graphics device");
                make::serve(wants, got, None, &AtomicBool::new(false), true, None, |path, poster| Open::new(&gpu, path).map(|open| if poster { open.keys_only() } else { open }));
            });
            let ask = |all| {
                pictures.want(vec![make::Want { path: media(name), size: 1, modified: std::time::SystemTime::UNIX_EPOCH, all, asked: false }]);
                let mut given = Vec::new();
                while let Some(got) = (0..2000).find_map(|_| pictures.take().or_else(|| { std::thread::sleep(Duration::from_millis(5)); None })) {
                    given.extend(got.pictures);
                    if got.done {
                        break;
                    }
                }
                given
            };
            let gpu = Gpu::offscreen().expect("a graphics device");
            let exact = |frame| make::small(&mut Open::new(&gpu, &media(name)).expect("it opens"), frame).expect("the frame").1;
            let poster = ask(false);
            assert_eq!(poster.iter().map(|(frame, _)| *frame).collect::<Vec<_>>(), [key], "{name}");
            assert!(poster[0].1 == exact(key), "{name}: the poster given as frame {key} is another frame");
            let all = ask(true);
            assert_eq!((all.len(), all[0].0), (24, middle), "{name}");
            assert!(all[0].1 == exact(middle), "{name}: the preview given as frame {middle} is another frame");
            drop(pictures);
            worker.join().unwrap();
        }
    }

    /// a picture of a real clip, through a device with no window: the frame asked for, at the size asked for.
    #[test]
    fn a_frame_is_read_with_no_window() {
        let gpu = Gpu::offscreen().expect("a graphics device");
        for name in ["hapq_64.mov", "h264_64.mp4", "prores_64.mov", "still_8bit.png"] {
            let mut open = Open::new(&gpu, Path::new(&format!("{}/tests/media/{name}", env!("CARGO_MANIFEST_DIR")))).unwrap_or_else(|| panic!("{name} opens"));
            let last = open.frames() - 1;
            let picture = open.read(last, 32, 32).unwrap_or_else(|| panic!("{name}: its last frame is read"));
            assert_eq!(picture.len(), 32 * 32 * 4, "{name}");
            // a picture, not a blank: some pixel differs from the first
            assert!(picture.chunks_exact(4).any(|p| p[..3] != picture[..3]), "{name} is one flat color");
        }
    }
}
