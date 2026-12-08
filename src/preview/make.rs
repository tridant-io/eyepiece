//! making a clip's poster and hover previews: which frames, how small, in what order, and a maker's work of making
//! them one clip at a time, behind everything else, from a list of wants the makers share. the frames themselves come from a `Reader`, which the
//! platform's renderer provides, so the pictures go through the same decoders and shaders as the window's.

use super::{Cache, Previews};
use crate::browse::{self, Volume};
use crate::sound;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

/// how many pictures a clip gets, and the box they fit in
const COUNT: usize = 24;
const BOX: (u32, u32) = (320, 180);
/// a frame is drawn at up to this many times the picture's size each way and averaged down
const OVER: u32 = 4;
/// how many frames are tried for a poster before the card stays plain
const POSTER_TRIES: usize = 3;

/// a clip opened for its pictures
pub trait Reader {
    /// how many frames it has, its size in pixels, and frames a second
    fn frames(&self) -> usize;
    fn size(&self) -> (u32, u32);
    fn rate(&self) -> f64;
    /// its file has sound beside its picture
    fn sound(&self) -> bool;
    /// the frames decoding can start at, in order, as far as they are known. None when every frame can be read
    /// without decoding the ones before it
    fn keys(&self) -> Option<Vec<usize>>;
    /// the frame drawn `w` x `h`: four 16-bit numbers a pixel (red, green, blue, alpha), row by row. None when it
    /// cannot be had
    fn read(&mut self, frame: usize, w: u32, h: u32) -> Option<Vec<u16>>;
}

/// pictures wanted of one file: its poster, or all of its previews. the size and time are the folder listing's
#[derive(Clone, PartialEq)]
pub struct Want {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    pub all: bool,
    /// the user asked for the previews of the file's folder: on a network volume it may be read only then (adr 0004)
    pub asked: bool,
}

/// pictures of a file, as they are found in the cache or made
pub struct Got {
    /// what was asked
    pub want: Want,
    pub clip_frames: usize,
    pub width: u32,
    pub height: u32,
    /// the frame each is of, and its pixels: red, green and blue, a byte each
    pub pictures: Vec<(usize, Vec<u8>)>,
    /// the file has sound beside its picture. false is also what is said of a file not opened and of a sound file,
    /// whose card is its sound
    pub sound: bool,
    /// nothing more is coming for what was asked: it is here, or cannot be made
    pub done: bool,
}

/// what is wanted now, and how far the makers are with it
#[derive(Default)]
struct Wanted {
    /// the newest list, most wanted first: the only one that counts
    list: Vec<Want>,
    /// what has been answered in full and is still on the list: the browser may not have seen the answer yet
    answered: Vec<Want>,
    /// the files in a maker's hands. a file is one maker's at a time, its poster and its previews
    held: Vec<PathBuf>,
    /// the browser's end is gone
    gone: bool,
    /// every list wanted so far, for the tests
    #[cfg(test)]
    sent: Vec<Vec<Want>>,
}

/// a maker's end of what the browser wants. the makers share it: each has a copy.
#[derive(Clone)]
pub struct Wants(Arc<(Mutex<Wanted>, Condvar)>);

impl Wants {
    fn lock(&self) -> MutexGuard<'_, Wanted> {
        self.0 .0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// the lists wanted since this was last asked.
    #[cfg(test)]
    pub fn sent(&self) -> Vec<Vec<Want>> {
        std::mem::take(&mut self.lock().sent)
    }
}

/// the browser's end of the makers: what it wants pictures of now, and the pictures as they come
pub struct Pictures {
    wants: Wants,
    got: Receiver<Got>,
}

impl Pictures {
    /// the browser's end, and a maker's two for `serve`.
    pub fn new() -> (Pictures, Wants, Sender<Got>) {
        let wants = Wants(Arc::default());
        let (got, ours) = mpsc::channel();
        (Pictures { wants: wants.clone(), got: ours }, wants, got)
    }

    /// everything wanted now, most wanted first. it takes the place of whatever was wanted before.
    pub fn want(&self, list: Vec<Want>) {
        let mut wanted = self.wants.lock();
        #[cfg(test)]
        wanted.sent.push(list.clone());
        wanted.answered.retain(|w| list.contains(w));
        wanted.list = list;
        drop(wanted);
        self.wants.0 .1.notify_all();
    }

    pub fn take(&self) -> Option<Got> {
        self.got.try_recv().ok()
    }
}

impl Drop for Pictures {
    /// the makers end with it
    fn drop(&mut self) {
        self.wants.lock().gone = true;
        self.wants.0 .1.notify_all();
    }
}

/// the frames a clip's previews are of: `COUNT` of them from its first frame to its last (the prototype's
/// `round(i / 23 * (n - 1))`), fewer for a clip with fewer frames.
pub fn frames(clip_frames: usize) -> Vec<usize> {
    let last = clip_frames.saturating_sub(1);
    let mut frames: Vec<usize> = (0..COUNT).map(|i| (i * last + (COUNT - 1) / 2) / (COUNT - 1)).collect();
    frames.dedup();
    frames
}

/// the order `count` previews are made in, as places in `frames`: the poster first, which is the middle one, then
/// the first, the halves, the quarters and so on (the design's 0, 12, 6, 18 …), so a card scrubs coarsely at once.
pub(super) fn order(count: usize) -> Vec<usize> {
    let mut order = vec![count / 2];
    let mut step = count.max(1);
    loop {
        order.extend((0..count).step_by(step).filter(|i| !order.contains(i)).collect::<Vec<_>>());
        if step == 1 {
            return order;
        }
        step /= 2;
    }
}

/// the frame a clip's poster is of.
pub fn poster(clip_frames: usize) -> usize {
    let of = frames(clip_frames);
    of[of.len() / 2]
}

/// the one of `frames` (in order) nearest `frame`; the earlier of two as near.
pub(super) fn nearest(frames: &[usize], frame: usize) -> Option<usize> {
    let after = frames.partition_point(|&f| f < frame);
    match (after.checked_sub(1).map(|i| frames[i]), frames.get(after).copied()) {
        (Some(before), Some(after)) => Some(if frame - before <= after - frame { before } else { after }),
        (before, after) => before.or(after),
    }
}

/// the key frame a clip's poster is read at while its poster is all that is wanted: the one nearest the poster's
/// frame, when it lies in the middle half of the clip. the poster's own frame, deep in a long group, costs every
/// frame of the group before it: 67% of the time a folder of screen recordings' posters took (docs/development.md).
/// None when the clip has no such key frame, or its frames stand alone: the poster's own frame is read. the middle
/// half is our choice: a short clip's only key frame is its first, often black.
pub(crate) fn key_poster(keys: Option<&[usize]>, clip_frames: usize) -> Option<usize> {
    let key = nearest(keys?, poster(clip_frames))?;
    (clip_frames / 4..=clip_frames * 3 / 4).contains(&key).then_some(key)
}

/// a frame as a small picture, with the frame it turned out to be: a key frame taken as it is at its place in the
/// file is shown a few frames later in an open group, which the reader learns as it reads it.
pub(super) fn placed<R: Reader>(clip: &mut R, frame: usize) -> Option<(usize, (u32, u32), Vec<u8>)> {
    let place = clip.keys().and_then(|keys| keys.iter().position(|&k| k == frame));
    let (size, pixels) = small(clip, frame)?;
    let at = place.and_then(|i| clip.keys()?.get(i).copied()).unwrap_or(frame);
    Some((at, size, pixels))
}

/// the size of a clip's small pictures: its own shape, inside `BOX`, and no larger than the clip.
fn size(w: u32, h: u32) -> (u32, u32) {
    let scale = (BOX.0 as f64 / w.max(1) as f64).min(BOX.1 as f64 / h.max(1) as f64).min(1.0);
    (((w as f64 * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1))
}

/// a sound file's one picture, as `small` makes a frame's: its cover, else its waveform, whose peaks are read once
/// and kept for the player too. a waveform reads the whole file, so it is read on a local disk only, previews asked
/// for or not (adr 0012). None when it has neither.
fn sound_card(path: &Path, cache: Option<&Cache>, stop: &AtomicBool, mut check: impl FnMut()) -> Option<((u32, u32), Vec<u8>)> {
    let file = path.to_str()?;
    if let Some((w, h, big)) = sound::cover(file, BOX.0, BOX.1) {
        return Some(((w, h), shrink(&big, w, h, 1)));
    }
    if browse::volume_of(path) == Volume::Network {
        return None;
    }
    let key = std::fs::metadata(path).ok().and_then(|m| Some(Cache::key(path, m.len(), m.modified().ok()?)));
    let kept = cache.zip(key.as_ref()).and_then(|(cache, key)| cache.get_peaks(key));
    let peaks = match kept {
        Some(peaks) => peaks,
        None => {
            let peaks = sound::read(file, stop, |_| check()).ok()??;
            if let (Some(cache), Some(key)) = (cache, &key) {
                let _ = cache.put_peaks(key, &peaks);
            }
            peaks
        }
    };
    Some((BOX, shrink(&sound::poster(&peaks, BOX.0, BOX.1), BOX.0, BOX.1, 1)))
}

/// a frame of a clip as a small picture: its size, and its pixels, red, green and blue, a byte each. the frame is
/// drawn at up to `OVER` times that size each way and averaged down. None when the frame cannot be read.
pub(crate) fn small<R: Reader>(clip: &mut R, frame: usize) -> Option<((u32, u32), Vec<u8>)> {
    let full = clip.size();
    let small = size(full.0, full.1);
    let by = (full.0 / small.0).min(full.1 / small.1).clamp(1, OVER);
    Some((small, shrink(&clip.read(frame, small.0 * by, small.1 * by)?, small.0, small.1, by)))
}

/// a picture drawn `by` times `w` x `h` each way, averaged down to it: each pixel the mean of a `by` x `by` block,
/// 8 bits from 16, without the alpha.
fn shrink(big: &[u16], w: u32, h: u32, by: u32) -> Vec<u8> {
    let (w, h, by) = (w as usize, h as usize, by as usize);
    let mut small = Vec::with_capacity(w * h * 3);
    for (y, x, c) in (0..h).flat_map(|y| (0..w).flat_map(move |x| (0..3).map(move |c| (y, x, c)))) {
        let sum: usize = (0..by).flat_map(|j| (0..by).map(move |i| (j, i))).map(|(j, i)| big[((y * by + j) * w * by + x * by + i) * 4 + c] as usize).sum();
        small.push((sum / (by * by) / 257) as u8);
    }
    small
}

/// a maker's work, for a thread of its own: the pictures of the most wanted file that is not answered and not in
/// another maker's hands, from the cache when they are there and from the file when not, then of the next. the newest
/// list is the only one that counts, and a file no longer in it is left at the next frame. nothing is made while a
/// clip plays, and nothing on a network volume is read unless the want says its folder's previews were asked for
/// (adr 0004); a maker without `asked_too` leaves those to another, so a share is read one file at a time. `open`
/// is told when the poster alone is wanted: its reader then takes a key frame as it is. with nothing to make it
/// waits, asleep, for a new list or for a file to be let go. returns false when the browser's end is gone, and
/// true when it has had nothing to make for `rest`: its caller then lets go of what `open` holds to make with (a
/// graphics device and what the decoders left on it) and serves again.
pub fn serve<R: Reader>(wants: Wants, got: Sender<Got>, cache: Option<Cache>, playing: &AtomicBool, asked_too: bool, rest: Option<Duration>, mut open: impl FnMut(&Path, bool) -> Option<R>) -> bool {
    // nothing has been made since it last rested: there is nothing to let go of
    let mut made = false;
    loop {
        let want = {
            let mut wanted = wants.lock();
            loop {
                if wanted.gone {
                    return false;
                }
                let next = wanted.list.iter().find(|w| (asked_too || !w.asked) && !wanted.answered.contains(w) && !wanted.held.contains(&w.path)).cloned();
                if let Some(want) = next {
                    wanted.held.push(want.path.clone());
                    break want;
                }
                wanted = match rest.filter(|_| made) {
                    Some(rest) => {
                        let (wanted, waited) = wants.0 .1.wait_timeout(wanted, rest).unwrap_or_else(|e| e.into_inner());
                        if waited.timed_out() {
                            return true;
                        }
                        wanted
                    }
                    None => wants.0 .1.wait(wanted).unwrap_or_else(|e| e.into_inner()),
                };
            }
        };
        made = true;
        // still wanted, by the newest list. no lock is held while the file is read
        let mut still = || wants.lock().list.contains(&want);
        let done = make(&want, cache.as_ref(), &got, playing, &mut open, &mut still);
        let mut wanted = wants.lock();
        wanted.held.retain(|path| *path != want.path);
        if done && wanted.list.contains(&want) {
            wanted.answered.push(want);
        }
        drop(wanted);
        wants.0 .1.notify_all();
    }
}

/// one file's pictures. true when what was wanted was answered in full, false when it was left part way.
fn make<R: Reader>(want: &Want, cache: Option<&Cache>, got: &Sender<Got>, playing: &AtomicBool, open: &mut impl FnMut(&Path, bool) -> Option<R>, wanted: &mut impl FnMut() -> bool) -> bool {
    let answer = |clip_frames: usize, (width, height): (u32, u32), sound: bool, pictures: Vec<(usize, Vec<u8>)>, done: bool| {
        let _ = got.send(Got { want: want.clone(), clip_frames, width, height, pictures, sound, done });
    };
    if !want.asked && browse::volume_of(&want.path) == Volume::Network {
        answer(0, (0, 0), false, Vec::new(), true);
        return true;
    }
    // behind everything else: it waits while a clip plays, for as long as the pictures are still wanted
    let mut go_on = || {
        while playing.load(Ordering::Relaxed) && wanted() {
            std::thread::sleep(Duration::from_millis(100));
        }
        wanted()
    };
    let key = Cache::key(&want.path, want.size, want.modified);
    let mut have: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    let mut kept = None;
    if let Some(previews) = cache.and_then(|c| c.get(&key)) {
        let each = previews.width as usize * previews.height as usize * 3;
        have = previews.frames.iter().copied().zip(previews.pixels.chunks_exact(each).map(<[u8]>::to_vec)).collect();
        let shape = (previews.clip_frames, (previews.width, previews.height));
        let full = if want.all { frames(shape.0).iter().all(|f| have.contains_key(f)) } else { !have.is_empty() };
        answer(shape.0, shape.1, previews.sound, have.iter().map(|(frame, picture)| (*frame, picture.clone())).collect(), full);
        if full {
            return true;
        }
        kept = Some(shape);
    }
    if !go_on() {
        return false;
    }
    // a sound file's card has one picture: the cover it carries, else its waveform (adr 0012)
    if browse::is_sound(&want.path.to_string_lossy()) {
        // a long file's waveform is a long read: it stops as a picture would, at a clip played or the card gone, and is
        // read again when next wanted
        let stop = AtomicBool::new(false);
        let card = sound_card(&want.path, cache, &stop, || {
            if playing.load(Ordering::Relaxed) || !wanted() {
                stop.store(true, Ordering::Relaxed);
            }
        });
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        if let Some((small, picture)) = card {
            if let Some(cache) = cache {
                let previews = Previews { width: small.0, height: small.1, clip_frames: 1, frames: vec![0], pixels: picture.clone(), sound: false };
                if let Err(why) = cache.put(&key, &previews) {
                    eprintln!("eyepiece: the pictures' cache: {why}");
                }
            }
            answer(1, small, false, vec![(0, picture)], false);
        }
        answer(1, BOX, false, Vec::new(), true);
        return true;
    }
    let Some(mut reader) = open(&want.path, !want.all) else {
        // a clip that began to play while the file was opened ended the count of its frames (a file that lists
        // none): that is not a file with no picture to give. it is left, and made when the clip stops. answered
        // for, its card stayed plain for good
        if playing.load(Ordering::Relaxed) {
            return false;
        }
        answer(0, (0, 0), false, Vec::new(), true);
        return true;
    };
    let (clip_frames, clip, sound) = (reader.frames(), reader.size(), reader.sound());
    let small = size(clip.0, clip.1);
    // what the cache held is of another shape than the clip has now: it is made again
    if kept.is_some_and(|shape| shape != (clip_frames, small)) {
        have.clear();
    }
    let of = frames(clip_frames);
    let (mut made, mut left) = (false, false);
    let key_frame = if want.all { None } else { key_poster(reader.keys().as_deref(), clip_frames) };
    // the poster is the first of these that can be read: a sequence may have a gap at its middle. it gives up
    // after a few, so a file that cannot be read is not read through
    for frame in key_frame.into_iter().chain(order(of.len()).into_iter().map(|i| of[i])).take(if want.all { COUNT } else { POSTER_TRIES + key_frame.iter().len() }) {
        if !want.all && made {
            break;
        }
        if have.contains_key(&frame) {
            continue;
        }
        if !go_on() {
            left = true;
            break;
        }
        let Some((at, _, picture)) = placed(&mut reader, frame) else { continue };
        answer(clip_frames, small, sound, vec![(at, picture.clone())], false);
        have.insert(at, picture);
        made = true;
    }
    drop(reader);
    if let Some(cache) = cache.filter(|_| made) {
        let previews = Previews { width: small.0, height: small.1, clip_frames, frames: have.keys().copied().collect(), pixels: have.values().flatten().copied().collect(), sound };
        // an error here can also mean the pictures are stored and no room was made: either way the card has them
        if let Err(why) = cache.put(&key, &previews) {
            eprintln!("eyepiece: the pictures' cache: {why}");
        }
    }
    if !left {
        answer(clip_frames, small, sound, Vec::new(), true);
    }
    !left
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    #[test]
    fn previews_run_from_the_first_frame_to_the_last() {
        assert_eq!(frames(1800)[..3], [0, 78, 156]);
        assert_eq!((frames(1800).len(), frames(1800)[23], poster(1800)), (24, 1799, 939));
        // a clip with fewer frames has fewer pictures; a still has one
        assert_eq!(frames(3), [0, 1, 2]);
        assert_eq!((frames(1), poster(1), frames(0)), (vec![0], 0, vec![0]));
    }

    #[test]
    fn the_poster_is_made_first_then_the_card_scrubs_coarsely() {
        assert_eq!(order(24)[..9], [12, 0, 6, 18, 3, 9, 15, 21, 1]);
        let mut all = order(24);
        all.sort_unstable();
        assert_eq!(all, (0..24).collect::<Vec<_>>());
        assert_eq!((order(1), order(3)), (vec![0], vec![1, 0, 2]));
    }

    #[test]
    fn pictures_keep_the_clips_shape_inside_the_box() {
        assert_eq!((size(3840, 2160), size(1920, 1080), size(4096, 1716)), ((320, 180), (320, 180), (320, 134)));
        // tall, and already small
        assert_eq!((size(1080, 1920), size(64, 64), size(1, 9000)), ((101, 180), (64, 64), (1, 180)));
    }

    #[test]
    fn a_big_picture_is_averaged_down() {
        // 2 x 1 from 4 x 2: the left block is all white, the right half black and half white
        let (white, black) = ([65535u16; 4], [0u16, 0, 0, 65535]);
        let big = [white, white, black, white, white, white, black, white].concat();
        assert_eq!(shrink(&big, 2, 1, 2), [255, 255, 255, 127, 127, 127]);
    }

    /// a clip of ten gray frames, each as bright as its number; it counts how often it is read. its frames 5 and 0
    /// cannot be read when `.1` is set.
    struct Gray(Arc<AtomicUsize>, bool);

    impl Reader for Gray {
        fn frames(&self) -> usize {
            10
        }
        fn size(&self) -> (u32, u32) {
            (8, 4)
        }
        fn rate(&self) -> f64 {
            60.0
        }
        fn sound(&self) -> bool {
            true
        }
        fn keys(&self) -> Option<Vec<usize>> {
            None
        }
        fn read(&mut self, frame: usize, w: u32, h: u32) -> Option<Vec<u16>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            (!self.1 || !matches!(frame, 5 | 0)).then(|| vec![frame as u16 * 257; (w * h * 4) as usize])
        }
    }

    /// asks for one file's pictures and gathers what comes back until the answer is done.
    fn ask(pictures: &Pictures, path: &Path, all: bool) -> Vec<(usize, u8)> {
        pictures.want(vec![Want { path: path.to_path_buf(), size: 1, modified: SystemTime::UNIX_EPOCH, all, asked: false }]);
        let mut seen = Vec::new();
        loop {
            let got = pictures.got.recv_timeout(Duration::from_secs(20)).expect("an answer");
            assert!(got.want.path == path && got.want.all == all);
            seen.extend(got.pictures.iter().map(|(frame, picture)| (*frame, picture[0])));
            if got.done {
                // with sound, as the clip says: from the clip opened, and from the cache when it is not
                assert_eq!((got.clip_frames, got.width, got.height, got.sound), (10, 8, 4, true));
                return seen;
            }
        }
    }

    #[test]
    fn the_poster_is_one_frame_read_and_the_rest_come_when_asked() {
        let reads = Arc::new(AtomicUsize::new(0));
        let (pictures, wants, got) = Pictures::new();
        let theirs = reads.clone();
        let worker = std::thread::spawn(move || serve(wants, got, None, &AtomicBool::new(false), true, None, |_, _| Some(Gray(theirs.clone(), false))));
        let path = std::env::temp_dir().join("eyepiece-no-such-clip.mov");
        // the poster: the middle frame, and nothing else read
        assert_eq!(ask(&pictures, &path, false), [(5, 5)]);
        assert_eq!(reads.load(Ordering::Relaxed), 1);
        // all of them: every frame of the ten once, the poster first
        let all = ask(&pictures, &path, true);
        assert_eq!(all[..3], [(5, 5), (0, 0), (2, 2)]);
        assert_eq!(all.len(), 10);
        drop(pictures);
        worker.join().unwrap();
    }

    #[test]
    fn a_poster_whose_frame_cannot_be_read_is_the_next_one_that_can() {
        let reads = Arc::new(AtomicUsize::new(0));
        let (pictures, wants, got) = Pictures::new();
        let theirs = reads.clone();
        let worker = std::thread::spawn(move || serve(wants, got, None, &AtomicBool::new(false), true, None, |_, _| Some(Gray(theirs.clone(), true))));
        // the middle frame and the first cannot be read: the third in the order is the poster, and no more is read
        assert_eq!(ask(&pictures, &std::env::temp_dir().join("eyepiece-no-such-clip.mov"), false), [(2, 2)]);
        assert_eq!(reads.load(Ordering::Relaxed), 3);
        drop(pictures);
        worker.join().unwrap();
    }

    /// a clip with a key frame every 250, which says of each read the frame and whether key frames were to be taken
    /// as they are. taken so, the key frame at place 500 turns out to be frame 502, as in an open group; `.3` is a
    /// frame that cannot be read.
    struct Grouped(usize, bool, Arc<std::sync::Mutex<Vec<(usize, bool)>>>, Option<usize>, Vec<usize>);

    impl Reader for Grouped {
        fn frames(&self) -> usize {
            self.0
        }
        fn size(&self) -> (u32, u32) {
            (8, 4)
        }
        fn rate(&self) -> f64 {
            60.0
        }
        fn sound(&self) -> bool {
            false
        }
        fn keys(&self) -> Option<Vec<usize>> {
            Some(self.4.clone())
        }
        fn read(&mut self, frame: usize, w: u32, h: u32) -> Option<Vec<u16>> {
            self.2.lock().unwrap().push((frame, self.1));
            if self.3 == Some(frame) {
                return None;
            }
            if let Some(at) = self.4.iter().position(|&k| self.1 && k == frame && k == 500) {
                self.4[at] = 502;
            }
            Some(vec![0; (w * h * 4) as usize])
        }
    }

    /// the frames a clip of `frames` gave for what was wanted of it, and each read: the frame, and whether key frames
    /// were taken as they are.
    fn asked_of_grouped(frames: usize, unread: Option<usize>, all: bool) -> (Vec<usize>, Vec<(usize, bool)>) {
        let reads = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (pictures, wants, got) = Pictures::new();
        let theirs = reads.clone();
        let worker = std::thread::spawn(move || serve(wants, got, None, &AtomicBool::new(false), true, None, |_, poster| Some(Grouped(frames, poster, theirs.clone(), unread, (0..frames).step_by(250).collect()))));
        pictures.want(vec![Want { path: std::env::temp_dir().join("eyepiece-no-such-clip.mov"), size: 1, modified: SystemTime::UNIX_EPOCH, all, asked: false }]);
        let mut given = Vec::new();
        loop {
            let got = pictures.got.recv_timeout(Duration::from_secs(20)).expect("an answer");
            given.extend(got.pictures.iter().map(|(frame, _)| *frame));
            if got.done {
                break;
            }
        }
        drop(pictures);
        worker.join().unwrap();
        let reads = reads.lock().unwrap().clone();
        (given, reads)
    }

    #[test]
    fn a_poster_is_the_key_frame_nearest_the_middle_and_not_the_group_before_it() {
        // 1000 frames, the poster's own frame 521: the key frame at 500 is read, as it is, and nothing else; it is
        // kept as the frame it turned out to be
        assert_eq!(poster(1000), 521);
        assert_eq!(asked_of_grouped(1000, None, false), (vec![502], vec![(500, true)]));
        // 1200 frames, the poster's own frame 626: the key frame at 750 is as near as the one at 500 is not
        assert_eq!(asked_of_grouped(1200, None, false), (vec![750], vec![(750, true)]));
    }

    #[test]
    fn a_poster_with_no_key_frame_in_the_clips_middle_half_is_its_own_frame() {
        // 300 frames with key frames at 0 and 250: the nearest, 250, is past three quarters, so frame 156 is read
        assert_eq!(key_poster(Some(&[0, 250]), 300), None);
        assert_eq!(asked_of_grouped(300, None, false), (vec![156], vec![(156, true)]));
        // one key frame, the first: never the poster of a clip of more than a frame or two
        assert_eq!((key_poster(Some(&[0]), 200), key_poster(Some(&[]), 200), key_poster(None, 200)), (None, None, None));
        // the edges of the middle half count as in it
        assert_eq!((key_poster(Some(&[250, 750]), 1000), key_poster(Some(&[249, 751]), 1000)), (Some(750), None));
    }

    #[test]
    fn a_poster_whose_key_frame_cannot_be_read_is_its_own_frame() {
        assert_eq!(asked_of_grouped(1000, Some(500), false), (vec![521], vec![(500, true), (521, true)]));
    }

    #[test]
    fn the_previews_are_the_very_frames_and_never_a_key_frame_in_their_place() {
        let (given, reads) = asked_of_grouped(1000, None, true);
        assert_eq!(given.len(), 24);
        assert_eq!(given[..3], [521, 0, 261]);
        assert!(reads.iter().all(|(_, keys)| !keys), "the previews were read with key frames taken as they are");
    }

    /// what the makers' readers were seen to do: the files being read now, the most at once, whether one file was
    /// ever read by two at once, and a file whose reads wait while it is named here
    #[derive(Default)]
    struct Seen {
        reading: Vec<PathBuf>,
        most: usize,
        twice: bool,
        held: Option<PathBuf>,
    }

    /// a clip of ten frames that says when it is read. a read waits until `.2` files are read at once, for two
    /// seconds at most, and while its file is the one held.
    struct Watched(PathBuf, Arc<Mutex<Seen>>, usize);

    impl Reader for Watched {
        fn frames(&self) -> usize {
            10
        }
        fn size(&self) -> (u32, u32) {
            (8, 4)
        }
        fn rate(&self) -> f64 {
            60.0
        }
        fn sound(&self) -> bool {
            false
        }
        fn keys(&self) -> Option<Vec<usize>> {
            None
        }
        fn read(&mut self, _frame: usize, w: u32, h: u32) -> Option<Vec<u16>> {
            let mut seen = self.1.lock().unwrap();
            seen.twice |= seen.reading.contains(&self.0);
            seen.reading.push(self.0.clone());
            seen.most = seen.most.max(seen.reading.len());
            drop(seen);
            let until = std::time::Instant::now() + Duration::from_secs(2);
            while {
                let seen = self.1.lock().unwrap();
                seen.held.as_ref() == Some(&self.0) || (seen.most < self.2 && std::time::Instant::now() < until)
            } {
                std::thread::sleep(Duration::from_millis(2));
            }
            let mut seen = self.1.lock().unwrap();
            let at = seen.reading.iter().position(|path| *path == self.0).unwrap();
            seen.reading.remove(at);
            Some(vec![0; (w * h * 4) as usize])
        }
    }

    /// makers of `Watched` clips, one for each of `asked_too`, whose reads wait for `at_once` files read at once.
    fn makers(asked_too: &[bool], at_once: usize) -> (Pictures, Arc<Mutex<Seen>>, Vec<std::thread::JoinHandle<()>>) {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (pictures, wants, got) = Pictures::new();
        let threads = asked_too
            .iter()
            .map(|&asked_too| {
                let (wants, got, seen) = (wants.clone(), got.clone(), seen.clone());
                std::thread::spawn(move || {
                    serve(wants, got, None, &AtomicBool::new(false), asked_too, None, |path, _| Some(Watched(path.to_path_buf(), seen.clone(), at_once)));
                })
            })
            .collect();
        (pictures, seen, threads)
    }

    fn clip(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("eyepiece-makers-{name}.mov"))
    }

    fn of(name: &str, all: bool, asked: bool) -> Want {
        Want { path: clip(name), size: 1, modified: SystemTime::UNIX_EPOCH, all, asked }
    }

    /// the answers that come until each of `wants` is done: how many pictures each got.
    fn gathered(pictures: &Pictures, wants: &[Want]) -> Vec<usize> {
        let (mut made, mut done) = (vec![0; wants.len()], vec![false; wants.len()]);
        while done.contains(&false) {
            let got = pictures.got.recv_timeout(Duration::from_secs(20)).expect("an answer");
            if let Some(i) = wants.iter().position(|w| *w == got.want) {
                made[i] += got.pictures.len();
                done[i] |= got.done;
            }
        }
        made
    }

    #[test]
    fn two_makers_make_two_files_at_once_and_each_file_once() {
        let (pictures, seen, threads) = makers(&[true, false], 2);
        let wants: Vec<Want> = ["a", "b", "c", "d"].iter().map(|name| of(name, false, false)).collect();
        pictures.want(wants.clone());
        assert_eq!(gathered(&pictures, &wants), [1, 1, 1, 1]);
        let seen = seen.lock().unwrap();
        assert_eq!((seen.most, seen.twice), (2, false));
        drop(seen);
        // both end with the browser's end
        drop(pictures);
        threads.into_iter().for_each(|thread| thread.join().unwrap());
    }

    #[test]
    fn a_file_in_one_makers_hands_is_left_to_it_and_does_not_hold_the_next() {
        let (pictures, seen, threads) = makers(&[true, true], 1);
        seen.lock().unwrap().held = Some(clip("a"));
        pictures.want(vec![of("a", false, false)]);
        while seen.lock().unwrap().reading.is_empty() {
            std::thread::sleep(Duration::from_millis(2));
        }
        // its poster is being read when its previews are wanted, and another file's poster after them: the other
        // maker makes that, and leaves the first file alone
        let wants = [of("a", true, false), of("b", false, false)];
        pictures.want(wants.to_vec());
        assert_eq!(gathered(&pictures, &wants[1..]), [1]);
        assert_eq!(seen.lock().unwrap().reading, [clip("a")]);
        // let go, the first file's previews are made: every frame, by one maker at a time
        seen.lock().unwrap().held = None;
        assert_eq!(gathered(&pictures, &wants[..1]), [10]);
        assert!(!seen.lock().unwrap().twice, "a file was read by two makers at once");
        drop(pictures);
        threads.into_iter().for_each(|thread| thread.join().unwrap());
    }

    #[test]
    fn a_maker_that_leaves_shares_alone_takes_no_file_whose_previews_were_asked_for() {
        let (pictures, _seen, threads) = makers(&[false], 1);
        let wants = [of("asked", false, true), of("plain", false, false)];
        pictures.want(wants.to_vec());
        assert_eq!(gathered(&pictures, &wants[1..]), [1]);
        assert!(pictures.got.recv_timeout(Duration::from_millis(300)).is_err(), "it made a picture of a file whose previews were asked for");
        drop(pictures);
        threads.into_iter().for_each(|thread| thread.join().unwrap());
        // a maker that takes them makes it
        let (pictures, _seen, threads) = makers(&[true], 1);
        pictures.want(wants.to_vec());
        assert_eq!(gathered(&pictures, &wants), [1, 1]);
        drop(pictures);
        threads.into_iter().for_each(|thread| thread.join().unwrap());
    }

    /// a file that lists no frames is counted for its card's picture, and a clip that begins to play ends the count:
    /// the file then gives no reader, though nothing is wrong with it.
    #[test]
    fn a_file_whose_opening_a_playing_clip_cut_short_gets_its_poster_when_the_clip_stops() {
        let playing = Arc::new(AtomicBool::new(false));
        let (pictures, wants, got) = Pictures::new();
        let theirs = playing.clone();
        let worker = std::thread::spawn(move || {
            let mut opened = 0;
            let playing = theirs.clone();
            serve(wants, got, None, &theirs, true, None, move |_, _| {
                opened += 1;
                // the first opening is cut short by a clip that begins to play
                if opened == 1 {
                    playing.store(true, Ordering::Relaxed);
                    return None;
                }
                Some(Gray(Arc::new(AtomicUsize::new(0)), false))
            })
        });
        let path = std::env::temp_dir().join("eyepiece-no-such-clip.mov");
        pictures.want(vec![Want { path: path.clone(), size: 1, modified: SystemTime::UNIX_EPOCH, all: false, asked: false }]);
        // while the clip plays the card is not answered for: a card answered with no picture stays plain
        assert!(pictures.got.recv_timeout(Duration::from_millis(400)).is_err(), "the card was answered for while its file's opening was cut short");
        playing.store(false, Ordering::Relaxed);
        assert_eq!(ask(&pictures, &path, false), [(5, 5)]);
        drop(pictures);
        worker.join().unwrap();
    }

    #[test]
    fn a_maker_with_nothing_to_make_for_a_while_says_so_once_it_has_made_something() {
        let (pictures, wants, got) = Pictures::new();
        let rest = Some(Duration::from_millis(150));
        let serve_once = |wants: Wants, got: Sender<Got>| std::thread::spawn(move || serve(wants, got, None, &AtomicBool::new(false), true, rest, |_, _| Some(Gray(Arc::new(AtomicUsize::new(0)), false))));
        // it has made nothing: there is nothing to let go of, and it waits on, however long
        let worker = serve_once(wants.clone(), got.clone());
        std::thread::sleep(Duration::from_millis(500));
        assert!(!worker.is_finished(), "a maker that had made nothing rested");
        // a poster made, and nothing more wanted: it rests, and says so
        let path = std::env::temp_dir().join("eyepiece-no-such-clip.mov");
        assert_eq!(ask(&pictures, &path, false), [(5, 5)]);
        assert!(worker.join().unwrap(), "it did not say it rested");
        // served again, it makes what is wanted next, and ends with the browser's end
        let worker = serve_once(wants, got);
        assert_eq!(ask(&pictures, &path, true).len(), 10);
        drop(pictures);
        assert!(!worker.join().unwrap(), "it rested when the browser's end was gone");
    }

    #[test]
    fn a_file_on_a_share_is_opened_only_when_its_folders_previews_were_asked_for() {
        let opened = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (pictures, wants, got) = Pictures::new();
        let theirs = opened.clone();
        let worker = std::thread::spawn(move || {
            serve(wants, got, None, &AtomicBool::new(false), true, None, |path, _| {
                theirs.lock().unwrap().push(path.to_path_buf());
                Some(Gray(Arc::new(AtomicUsize::new(0)), false))
            })
        });
        // this pc's own share stands for a network volume; the reader here never touches the file
        let temp = std::env::temp_dir().to_string_lossy().into_owned();
        let path = PathBuf::from(format!(r"\\localhost\{}${}\eyepiece-no-such-clip.mov", &temp[..1], &temp[2..]));
        let want = |asked| Want { path: path.clone(), size: 1, modified: SystemTime::UNIX_EPOCH, all: true, asked };
        pictures.want(vec![want(false)]);
        let got = pictures.got.recv_timeout(Duration::from_secs(20)).expect("an answer");
        assert!(got.done && got.pictures.is_empty() && opened.lock().unwrap().is_empty(), "a file on a share was opened unasked");
        pictures.want(vec![want(true)]);
        let mut made = 0;
        while let Ok(got) = pictures.got.recv_timeout(Duration::from_secs(20)) {
            made += got.pictures.len();
            if got.done {
                break;
            }
        }
        assert_eq!((made, opened.lock().unwrap().clone()), (10, vec![path.clone()]));
        drop(pictures);
        worker.join().unwrap();
    }
}
