//! the exports (decision 6): a list run in the order asked, at most one on the graphics card and one on the cpu at a
//! time and every copy alongside, each on a thread of its own. an encode is ffmpeg's program, a process of its own
//! behind the player; a copy and sound alone run in the player. each writes under a passing name
//! (`<name>.partial.<ext>`) and takes its own only once it is whole; a cancel or a failure removes what it wrote. its
//! name is held from the moment it joins the list, so two never take one, and nothing is ever written over. the
//! source is only read: media is read-only.

use super::command::{self, Input};
use super::{codec_of, out_of, partial, plan, probe, recipe, startable, stem, wav, Encoders, Engine, Group, Out, Preset, Row, Source, Spec, State};
use crate::event::Event;
use crate::markup::Group as Marked;
use crate::media::color::Matrix;
use crate::media::{clip, copy};
use crate::notes;
use crate::sys::files;
use std::io::{BufRead, BufReader, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// where an export's log and notes go, as the settings say (adr 0010): beside its clip, or not; and eyepiece's own
/// folder, where they go when not, and when they cannot
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Noting {
    pub beside: bool,
    pub own: Option<PathBuf>,
}

/// what the window shows of the clip up that its file does not say: its notes as they stand, and a sequence's rate
/// chosen on the bar, at which it plays. a clip that is not up has neither: its notes are read from its folder, and it
/// goes at its own rate
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub groups: Option<Vec<Marked>>,
    pub rate: Option<(i64, i64)>,
}

/// the list of exports, and what runs them.
pub struct Exports {
    jobs: Vec<Job>,
    next: u64,
    tell: Sender<News>,
    news: Receiver<News>,
    wake: Sender<Event>,
    known: Known,
    /// what the exports that ended said, until `tick` hands it out
    said: Vec<(String, Option<PathBuf>)>,
}

/// the encoders, as far as this run knows them
enum Known {
    Not,
    Finding,
    Ready(Encoders),
    Failed(String),
}

struct Job {
    row: Row,
    spec: Spec,
    shown: Shown,
    noting: Noting,
    control: Arc<Control>,
    worker: Option<JoinHandle<()>>,
    started: Option<Instant>,
}

/// what the list and a job's thread share: how far it has got, and the way to stop it
#[derive(Default)]
struct Control {
    stop: AtomicBool,
    /// millionths of the way
    done: AtomicU64,
    /// the frames it makes, once its source is read
    of: AtomicU64,
    /// ffmpeg's process while one runs, which a cancel ends
    child: Mutex<Option<std::process::Child>>,
}

enum News {
    Found(Result<Encoders, String>),
    Ended { id: u64, state: State, said: String, file: Option<PathBuf> },
}

/// a job's thread: what it makes, and of what
struct Work {
    spec: Spec,
    path: PathBuf,
    to: PathBuf,
    groups: Option<Vec<Marked>>,
    rate: Option<(i64, i64)>,
    noting: Noting,
    encoders: Encoders,
}

impl Exports {
    /// `wake` wakes the window when an export ends
    pub fn new(wake: Sender<Event>) -> Exports {
        let (tell, news) = mpsc::channel();
        Exports { jobs: Vec::new(), next: 1, tell, news, wake, known: Known::Not, said: Vec::new() }
    }

    /// puts an export of the clip at `path` at the end of the list and holds its name. `shown` is what the window shows
    /// of it, when it is the clip up. returns its id.
    pub fn add(&mut self, spec: &Spec, path: PathBuf, shown: Shown, noting: Noting) -> u64 {
        let id = self.next;
        self.next += 1;
        let source = guess(&path);
        let to = self.hold(spec, &source);
        let encoders = match &self.known {
            Known::Ready(found) => found.clone(),
            _ => probe::encoders(),
        };
        let engine = plan(spec, &source, &encoders).engine;
        let row = Row { id, source: path, preset: spec.preset, to, engine, state: State::Waiting };
        self.jobs.push(Job { row, spec: spec.clone(), shown, noting, control: Arc::default(), worker: None, started: None });
        id
    }

    /// the first of an export's names that no export waiting or running holds and nothing in its folder has, as the
    /// folder's listing says: no file is opened to ask (adr 0004). a network folder is not listed: this is the drawing
    /// thread, which a slow share would hold, and `take_name` numbers the file anyway if its name came meanwhile
    fn hold(&self, spec: &Spec, source: &Source) -> PathBuf {
        let first = super::name(spec, source, 1);
        let local = |folder: &&Path| crate::browse::volume_of(folder) != crate::browse::Volume::Network;
        let listed: Vec<String> = first.parent().filter(local).and_then(|folder| std::fs::read_dir(folder).ok()).map_or_else(Vec::new, |entries| entries.flatten().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect());
        let folder = out_of(spec, source, codec_of(spec, source)) == Out::Png;
        let taken = |to: &Path| {
            let named = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).is_some_and(|n| listed.contains(&n));
            named(to) || named(&partial(to, folder)) || self.jobs.iter().any(|job| live(&job.row.state) && same(&job.row.to, to))
        };
        (1..10_000).map(|n| super::name(spec, source, n)).find(|to| !taken(to)).unwrap_or(first)
    }

    /// takes in what the jobs said, finds the encoders when an encode first waits for them, and starts what can start
    /// now. returns what ended since the last look, said, with the file an export made: one that failed names none
    pub fn tick(&mut self) -> Vec<(String, Option<PathBuf>)> {
        while let Ok(news) = self.news.try_recv() {
            self.take(news);
        }
        let mut said = std::mem::take(&mut self.said);
        let encoding = |job: &Job| job.row.state == State::Waiting && job.row.engine != Engine::Copy;
        if matches!(self.known, Known::Not) && self.jobs.iter().any(encoding) {
            self.known = Known::Finding;
            let (tell, wake) = (self.tell.clone(), self.wake.clone());
            let found = std::thread::Builder::new().name("export probe".into()).spawn(move || {
                let _ = tell.send(News::Found(probe::find()));
                let _ = wake.send(Event::Wake);
            });
            if let Err(e) = found {
                self.known = Known::Failed(format!("the encoders could not be looked for: {e}"));
            }
        }
        if let Known::Failed(why) = &self.known {
            for job in self.jobs.iter_mut().filter(|job| encoding(job)) {
                job.row.state = State::Failed { why: why.clone() };
                said.push((format!("not exported · {why}"), None));
            }
        }
        let ready = matches!(self.known, Known::Ready(_));
        let rows: Vec<(Engine, &State)> = self.jobs.iter().map(|job| (job.row.engine, &job.row.state)).collect();
        for i in startable(&rows, ready) {
            self.start(i);
        }
        said
    }

    fn take(&mut self, news: News) {
        match news {
            News::Found(Ok(found)) => {
                // what runs each encode waiting, now that the encoders are known
                for job in self.jobs.iter_mut().filter(|job| job.row.state == State::Waiting) {
                    job.row.engine = plan(&job.spec, &guess(&job.row.source), &found).engine;
                }
                self.known = Known::Ready(found);
            }
            News::Found(Err(why)) => self.known = Known::Failed(why),
            News::Ended { id, state, said: words, file } => {
                if let Some(job) = self.jobs.iter_mut().find(|job| job.row.id == id) {
                    if let Some(worker) = job.worker.take() {
                        let _ = worker.join();
                    }
                    // a cancel says something only where it took frames away, or left something
                    if !words.is_empty() {
                        self.said.push((words, file));
                    }
                    job.row.state = state;
                }
            }
        }
    }

    fn start(&mut self, i: usize) {
        let encoders = match &self.known {
            Known::Ready(found) => found.clone(),
            _ => Encoders::default(),
        };
        let job = &mut self.jobs[i];
        let work = Work { spec: job.spec.clone(), path: job.row.source.clone(), to: job.row.to.clone(), groups: job.shown.groups.take(), rate: job.shown.rate, noting: job.noting.clone(), encoders };
        let (id, control, tell, wake) = (job.row.id, job.control.clone(), self.tell.clone(), self.wake.clone());
        job.row.state = State::Running { frame: 0, of: 0, per_second: 0.0 };
        job.started = Some(Instant::now());
        let spawned = std::thread::Builder::new().name("export".into()).spawn(move || {
            let (state, said, file) = work.run(&control);
            let _ = tell.send(News::Ended { id, state, said, file });
            let _ = wake.send(Event::Wake);
        });
        match spawned {
            Ok(worker) => job.worker = Some(worker),
            Err(e) => job.row.state = State::Failed { why: format!("its thread did not start: {e}") },
        }
    }

    /// the list as it stands, the frames of those running read now
    pub fn rows(&self) -> Vec<Row> {
        self.jobs
            .iter()
            .map(|job| {
                let mut row = job.row.clone();
                if let State::Running { .. } = row.state {
                    let of = job.control.of.load(Ordering::Relaxed);
                    let frame = (job.control.done.load(Ordering::Relaxed) as u128 * of as u128 / 1_000_000) as u64;
                    let per_second = job.started.map_or(0.0, |at| frame as f64 / at.elapsed().as_secs_f64().max(1e-3));
                    row.state = State::Running { frame, of, per_second };
                }
                row
            })
            .collect()
    }

    /// an export waits or runs: the window does not close at once, nor does an update restart
    pub fn busy(&self) -> bool {
        self.jobs.iter().any(|job| live(&job.row.state))
    }

    /// an export runs, and says how far it has got
    pub fn running(&self) -> bool {
        self.jobs.iter().any(|job| matches!(job.row.state, State::Running { .. }))
    }

    /// stops the export with this id: one waiting never starts; one running is ended and waited for, and what it
    /// wrote is taken away
    pub fn cancel(&mut self, id: u64) {
        let Some(job) = self.jobs.iter_mut().find(|job| job.row.id == id) else { return };
        match job.row.state {
            State::Waiting => job.row.state = State::Canceled { at: 0, of: 0 },
            State::Running { .. } => {
                job.control.stop.store(true, Ordering::Relaxed);
                if let Some(child) = job.control.child.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                    let _ = child.kill();
                    // on a mac its watch ends the program as its input closes (`probe::spawn`)
                    drop(child.stdin.take());
                }
                if let Some(worker) = job.worker.take() {
                    let _ = worker.join();
                }
                // its word is waiting now, for the next tick to say
                while let Ok(news) = self.news.try_recv() {
                    self.take(news);
                }
            }
            _ => {}
        }
    }

    /// takes the export with this id off the list, stopping it first
    pub fn remove(&mut self, id: u64) {
        self.cancel(id);
        self.jobs.retain(|job| job.row.id != id);
    }

    pub fn cancel_all(&mut self) {
        for id in self.jobs.iter().filter(|job| live(&job.row.state)).map(|job| job.row.id).collect::<Vec<_>>() {
            self.cancel(id);
        }
    }

    /// takes off the list every export that has ended
    pub fn clear(&mut self) {
        self.jobs.retain(|job| live(&job.row.state));
    }
}

impl Drop for Exports {
    /// the window closing ends every export, and leaves no passing file nor ffmpeg behind it
    fn drop(&mut self) {
        self.cancel_all();
    }
}

fn live(state: &State) -> bool {
    matches!(state, State::Waiting | State::Running { .. })
}

/// one name, as a folder's names compare: windows and macos do not tell case apart
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// the name the user sees of a path
fn shown(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// the clip at `path` as an export reads it, for a plan: it opens the file, and counts the frames of one that lists
/// none up front (matroska), so it is called off the drawing thread. `rate` is a sequence's chosen on the bar.
/// setting `stop` ends a count
pub fn read(path: &Path, rate: Option<(i64, i64)>, stop: &AtomicBool) -> Result<Source, String> {
    read_clip(path, rate, stop).map(|read| source_of(path, &read)).map_err(Unmade::said)
}

/// the clip at `path` as an export reads it, at `rate` where it is a sequence whose rate was chosen on the bar. one
/// that is not there, or cannot be opened, is not read; one that opens and does not read as a clip is damaged, the
/// fault in the file, but for one that holds no picture
fn read_clip(path: &Path, rate: Option<(i64, i64)>, stop: &AtomicBool) -> Result<clip::ForExport, Unmade> {
    if let Err(e) = std::fs::File::open(path) {
        return Err(Unmade::Failed(if e.kind() == ErrorKind::NotFound { "the clip is no longer where it was".into() } else { format!("the clip could not be opened: {e}") }));
    }
    let named = path.to_string_lossy();
    let mut read = clip::for_export(&named, stop).map_err(|why| {
        // ffmpeg's words, less the path the list names already, begun in lowercase
        let mut why = why.strip_prefix(&format!("{named}: ")).unwrap_or(&why).to_string();
        if let Some(first) = why.get_mut(0..1) {
            first.make_ascii_lowercase();
        }
        if why == clip::NO_PICTURE || why == clip::DRAWING_NOT_EXPORTED { Unmade::Failed(why) } else { Unmade::Damaged(format!("the file cannot be read: {why}")) }
    })?;
    // a sequence goes at the rate chosen for it on the bar, at which it plays
    if read.run.is_some() {
        read.rate = rate.or(read.rate);
    }
    Ok(read)
}

fn source_of(path: &Path, read: &clip::ForExport) -> Source {
    Source { path: path.to_path_buf(), width: read.width as u32, height: read.height as u32, rate: read.rate.map(super::lowest), frames: read.frames as u64, codec: read.codec.clone(), bit_depth: read.bits, sound: read.sound, sequence: read.run.is_some(), hdr: read.hdr }
}

/// what a clip is taken to be before it is read, for its name and what runs it: a numbered still is a sequence's frame
fn guess(path: &Path) -> Source {
    let numbered = path.file_name().and_then(|n| n.to_str()).and_then(crate::browse::frame_number).is_some();
    let sequence = numbered && crate::media::still::is_still(&path.to_string_lossy());
    Source { path: path.to_path_buf(), width: 1920, height: 1080, rate: Some((25, 1)), frames: 0, codec: String::new(), bit_depth: 8, sound: true, sequence, hdr: false }
}

/// takes away what an export that did not finish wrote. its file goes; the system may hold it a moment after ffmpeg
/// has ended. an image sequence's folder (`frames`: the files the export could have written in it) loses those
/// frames, one at a time by their own names, never by a look at what else it holds, and goes itself, not recursively,
/// only when that leaves it empty. how many frames went, and what is left, is said
fn discard(passing: &Path, frames: Option<&[PathBuf]>) -> String {
    // a second, all told, for what the system still holds: a cancel waits for this on the drawing thread
    let until = Instant::now() + Duration::from_secs(1);
    let Some(frames) = frames else { return remove(passing, until).map_or_else(|left| format!(" · {left}"), |_| String::new()) };
    let (mut gone, mut kept) = (0, 0);
    for frame in frames {
        match remove(frame, until) {
            Ok(true) => gone += 1,
            Ok(false) => {}
            Err(_) => kept += 1,
        }
    }
    let mut said = if gone > 0 { format!(" · {gone} frames it wrote taken away") } else { String::new() };
    if kept > 0 {
        said += &format!(" · {kept} frames it wrote could not be taken away");
    }
    match std::fs::remove_dir(passing) {
        Err(e) if e.kind() != ErrorKind::NotFound => said + &format!(" · {} is kept: something else is in it", shown(passing)),
        _ => said,
    }
}

/// removes one file an export wrote: true when it was there. the system may hold it a moment after ffmpeg has ended,
/// which is waited for `until`
fn remove(file: &Path, until: Instant) -> Result<bool, String> {
    loop {
        match std::fs::remove_file(file) {
            Ok(()) => return Ok(true),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) if e.kind() == ErrorKind::PermissionDenied && Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err(format!("{} was left: it is still held", shown(file))),
            Err(e) => return Err(format!("{} was left: {e}", shown(file))),
        }
    }
}

/// gives what was written under its passing name the export's own, or, if a file took that meanwhile, the next number
fn take_name(passing: &Path, to: &Path, nth: impl Fn(usize) -> PathBuf) -> Result<PathBuf, String> {
    for to in std::iter::once(to.to_path_buf()).chain((2..10_000).map(nth)) {
        match files::rename_new(passing, &to) {
            Ok(()) => return Ok(to),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("it was written as {}, and could not take its name: {e}", shown(passing))),
        }
    }
    Err(format!("it was written as {}, and every name for it is taken", shown(passing)))
}

/// ffmpeg's last words, in plain ones: what a person can act on, and never a code
fn plainly(lines: &[String]) -> String {
    let all = lines.join("\n").to_lowercase();
    let known = [
        ("no space left", "the disk is full"),
        ("permission denied", "eyepiece may not write there"),
        ("already exists", "a file of its name came meanwhile"),
        ("no capable devices", "the graphics card's encoder did not start"),
        ("openencodesessionex failed", "the graphics card's encoder did not start: it may be busy with other encodes"),
        ("incompatible client key", "the graphics card's encoder did not start"),
        ("no such file", "the clip is no longer where it was"),
    ];
    if let Some((_, said)) = known.iter().find(|(seen, _)| all.contains(seen)) {
        return said.to_string();
    }
    // the first line, which names the cause where the rest follow from it, less the encoder's address and any number
    // that is a code
    let first = lines.iter().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or_default();
    let mut said = first;
    while let Some((_, rest)) = said.strip_prefix('[').and_then(|s| s.split_once("] ")) {
        said = rest;
    }
    let code = |w: &str| w.trim_matches(['(', ')', ':', '.', ',']).parse::<i64>().is_ok_and(|n| n < 0 || w.starts_with('(')) || w.trim_start_matches('(').starts_with("0x");
    let words: Vec<&str> = said.split_whitespace().filter(|w| !code(w)).collect();
    if words.is_empty() { "ffmpeg stopped before the end".to_string() } else { format!("ffmpeg stopped: {}", words.join(" ")) }
}

/// groups counted at a new rate: a group of frames 10 to 19 at 25 is 20 to 39 at 50
fn rescaled(groups: Vec<Marked>, by: f64) -> Vec<Marked> {
    if by == 1.0 {
        return groups;
    }
    groups.into_iter().map(|g| Marked { frames: ((g.frames.0 as f64 * by) as usize, (((g.frames.1 + 1) as f64 * by).ceil() as usize).saturating_sub(1).max((g.frames.0 as f64 * by) as usize)), marks: g.marks }).collect()
}

/// why an export was not made: a fault in its source file, or anything else, in plain words
enum Unmade {
    Failed(String),
    Damaged(String),
}

impl From<String> for Unmade {
    fn from(why: String) -> Unmade {
        Unmade::Failed(why)
    }
}

impl Unmade {
    /// why, in words, whichever it was
    fn said(self) -> String {
        match self {
            Unmade::Failed(why) | Unmade::Damaged(why) => why,
        }
    }
}

impl Work {
    /// makes the export, and says what came of it
    fn run(self, control: &Control) -> (State, String, Option<PathBuf>) {
        let started = Instant::now();
        let made = match self.spec.preset {
            Preset::SoundAlone => self.sound(control),
            preset if preset.group() == Group::Copy => self.copy(control),
            _ => self.encode(control),
        };
        let of = control.of.load(Ordering::Relaxed);
        match made {
            // one that was whole before the cancel came is kept, and said
            Ok((file, said)) => {
                let bytes = size(&file);
                (State::Done { bytes, took: started.elapsed() }, said, Some(file))
            }
            // a cancel says only what it took away of what it wrote, or left, where it did: an image sequence's frames
            Err(why) if control.stop.load(Ordering::Relaxed) => {
                let left = why.said().strip_prefix("stopped").map(str::to_string).unwrap_or_default();
                let said = if left.is_empty() { String::new() } else { format!("stopped · {}{left}", shown(&self.to)) };
                (State::Canceled { at: (control.done.load(Ordering::Relaxed) as u128 * of as u128 / 1_000_000) as u64, of }, said, None)
            }
            Err(Unmade::Damaged(why)) => (State::Damaged { why: why.clone() }, format!("not exported · {} · {why}", shown(&self.to)), None),
            Err(Unmade::Failed(why)) => (State::Failed { why: why.clone() }, format!("not exported · {} · {why}", shown(&self.to)), None),
        }
    }

    /// the clip, read as an export reads it (`read_clip`)
    fn read(&self, control: &Control) -> Result<(Source, clip::ForExport), Unmade> {
        let read = read_clip(&self.path, self.rate, &control.stop)?;
        Ok((source_of(&self.path, &read), read))
    }

    /// the next names, for a file that took this export's meanwhile
    fn nth(&self, source: &Source) -> impl Fn(usize) -> PathBuf + '_ {
        let source = source.clone();
        move |n| super::name(&self.spec, &source, n)
    }

    /// an encode, by ffmpeg's program
    fn encode(&self, control: &Control) -> Result<(PathBuf, String), Unmade> {
        let (source, read) = self.read(control)?;
        let (r, refused) = recipe(&self.spec, &source, &self.encoders);
        if let Some(why) = refused {
            return Err(why.into());
        }
        if r.encoder.is_none() {
            return Err(Unmade::Failed("no encoder was found for it".into()));
        }
        if let Some((_, _, missing)) = &read.run {
            if let Some(gap) = missing.iter().find(|&&m| (r.frames.0..=r.frames.1).contains(&(m as u64))) {
                return Err(Unmade::Damaged(format!("frame {gap} of the sequence has no file")));
            }
        }
        control.of.store(r.count, Ordering::Relaxed);
        let program = probe::program().ok_or_else(|| "ffmpeg's program is not beside eyepiece".to_string())?;
        let folder = r.out == Out::Png;
        let passing = partial(&self.to, folder);
        let run = read.run.as_ref().map(|(_, first, _)| *first);
        let (first, last) = (command::first_number(&r, run), command::first_number(&r, run) + r.count.saturating_sub(1));
        let out = if folder {
            std::fs::create_dir(&passing).map_err(|e| format!("{}: {e}", passing.display()))?;
            passing.join(command::numbered(&stem(&source), last))
        } else {
            passing.clone()
        };
        // the frames it can write, by their own names: what a cancel or a failure takes away of its folder
        let frames: Option<Vec<PathBuf>> = folder.then(|| (first..=last).map(|n| passing.join(command::frame_name(&stem(&source), last, n))).collect());
        // a part of a clip that carries its own timecode starts at its first frame's; the whole of it keeps its own
        let timecode = read.clock.filter(|_| r.frames.0 > 0).map(|clock| clock.at(r.frames.0 as usize));
        let path = read.run.as_ref().map_or_else(|| self.path.to_string_lossy().into_owned(), |(pattern, _, _)| pattern.clone());
        let matrix = read.assumed.map(|matrix| match matrix {
            Matrix::Bt601 => "bt601",
            Matrix::Bt709 => "bt709",
            Matrix::Bt2020 => "bt2020",
        });
        let rgb = read.rgb.then_some(read.bits);
        let args = command::args(&r, &Input { path: &path, run, timecode, matrix, rgb }, &out);
        let mut child = probe::spawn(probe::spawnable(&program).args(&args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())).map_err(|e| format!("ffmpeg's program did not start: {e}") + &discard(&passing, frames.as_deref()))?;
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        *control.child.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
        // a cancel that came before the process could be ended
        if control.stop.load(Ordering::Relaxed) {
            if let Some(child) = control.child.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                let _ = child.kill();
                drop(child.stdin.take());
            }
        }
        // ffmpeg's words are read on a thread of their own: a pipe left full would hold it up
        let words = std::thread::spawn(move || stderr.map_or_else(Vec::new, |e| BufReader::new(e).lines().map_while(Result::ok).collect::<Vec<_>>()));
        if let Some(stdout) = stdout {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(frame) = line.strip_prefix("frame=").and_then(|f| f.trim().parse::<u64>().ok()) {
                    control.done.store((frame.min(r.count) as u128 * 1_000_000 / r.count.max(1) as u128) as u64, Ordering::Relaxed);
                }
            }
        }
        let status = control.child.lock().unwrap_or_else(|e| e.into_inner()).take().map(|mut child| child.wait());
        let words = words.join().unwrap_or_default();
        if control.stop.load(Ordering::Relaxed) || !matches!(status, Some(Ok(s)) if s.success()) {
            let left = discard(&passing, frames.as_deref());
            return Err((if control.stop.load(Ordering::Relaxed) { "stopped".to_string() } else { plainly(&words) } + &left).into());
        }
        let to = take_name(&passing, &self.to, self.nth(&source))?;
        // read back: as many frames as asked
        let got = if folder { std::fs::read_dir(&to).map(|files| files.count() as u64).ok() } else { clip::facts(&to.to_string_lossy()).ok().and_then(|facts| facts.frames).map(|n| n as u64) };
        let differs = match got {
            Some(got) if got != r.count => format!(" · not as asked: {got} frames, {} asked", r.count),
            _ => String::new(),
        };
        let by = match (r.rate_in, r.rate) {
            (Some((n0, d0)), Some((n1, d1))) => (n1 as f64 / d1 as f64) / (n0 as f64 / d0 as f64),
            _ => 1.0,
        };
        // the log's command writes the file by its own name, not the passing one ffmpeg was given
        let mut logged = args.clone();
        if let (Some(last), Some(file)) = (logged.last_mut(), out.file_name()) {
            *last = (if folder { to.join(file) } else { to.clone() }).to_string_lossy().into_owned();
        }
        let noted = self.noted(&read, &to, r.frames, Some(command::line("ffmpeg", &logged)), (!folder).then_some(by));
        Ok((to.clone(), format!("exported · {} · {} frames{differs}{noted}", shown(&to), r.count)))
    }

    /// a copy of the clip's own packets, in the player (`media::copy`), checked as today's trim copy is
    fn copy(&self, control: &Control) -> Result<(PathBuf, String), Unmade> {
        let (source, read) = self.read(control)?;
        let (r, refused) = recipe(&self.spec, &source, &self.encoders);
        if let Some(why) = refused {
            return Err(why.into());
        }
        control.of.store(r.count, Ordering::Relaxed);
        let (path, sound, asked) = (self.path.to_string_lossy(), r.sound.is_some(), (r.frames.0 as usize, r.frames.1 as usize));
        let passing = partial(&self.to, false);
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&passing).map_err(|e| format!("{}: {e}", passing.display()))?;
        let made = copy::copy(&path, asked, sound, file, &self.to.to_string_lossy(), &control.done, &control.stop).and_then(|cut| copy::check(&passing.to_string_lossy(), &path, &cut, sound, &control.stop).map(|differs| (cut, differs)));
        let (cut, differs) = match made {
            Ok(made) => made,
            Err(why) => return Err((why + &discard(&passing, None)).into()),
        };
        let to = take_name(&passing, &self.to, self.nth(&source))?;
        let mut said = format!("exported · {} · {} frames", shown(&to), cut.frames());
        if self.spec.trim.is_some() {
            let (early, late) = (asked.0.saturating_sub(cut.first), cut.last.saturating_sub(asked.1));
            if early > 0 {
                said += &format!(", from the key frame {early} before the in point");
            }
            if late > 0 {
                said += &format!(", to {late} past the out point");
            }
        }
        if let Some(left) = &cut.left {
            said += &format!(" · {left}");
        }
        if let Some(differs) = differs {
            said += &format!(" · not as asked: {differs}");
        }
        said += &self.noted(&read, &to, (cut.first as u64, cut.last as u64), None, Some(1.0));
        Ok((to, said))
    }

    /// sound alone, decoded to wav in the player (`wav.rs`)
    fn sound(&self, control: &Control) -> Result<(PathBuf, String), Unmade> {
        let (source, read) = self.read(control)?;
        let (r, refused) = recipe(&self.spec, &source, &self.encoders);
        if let Some(why) = refused {
            return Err(why.into());
        }
        control.of.store(r.count, Ordering::Relaxed);
        let at = |frame: u64| r.rate_in.map_or(0.0, |(n, d)| frame as f64 * d as f64 / n as f64);
        let span = if self.spec.trim.is_some() { (at(r.frames.0), Some(at(r.frames.1 + 1))) } else { (0.0, None) };
        let passing = partial(&self.to, false);
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&passing).map_err(|e| format!("{}: {e}", passing.display()))?;
        let seconds = match wav::write(&self.path.to_string_lossy(), span, file, &control.done, &control.stop) {
            Ok(seconds) => seconds,
            Err(why) => return Err((why + &discard(&passing, None)).into()),
        };
        let to = take_name(&passing, &self.to, self.nth(&source))?;
        let noted = self.noted(&read, &to, r.frames, None, None);
        Ok((to.clone(), format!("exported · {} · {seconds:.2} s of sound{noted}", shown(&to))))
    }

    /// logs the export on its clip's notes, then gives the new file the clip's groups on its frames as its own notes,
    /// as today's copy of a trim does (`save.rs`), counted at its rate (`by`, None for a file that takes no notes: a
    /// wav, a folder of frames). what to add to what is said when either could not be kept
    fn noted(&self, read: &clip::ForExport, to: &Path, (first, last): (u64, u64), command: Option<String>, by: Option<f64>) -> String {
        let Noting { beside, own } = &self.noting;
        let clip = notes::Clip::of(&self.path.to_string_lossy(), &read.name);
        let file = if to.parent() == self.path.parent() { shown(to) } else { to.display().to_string() };
        let how = match self.spec.preset {
            Preset::SameAsSource if self.spec.sound => "copy".to_string(),
            Preset::SameAsSource | Preset::RemoveAudio => "copy, no sound".to_string(),
            Preset::SoundAlone => "sound alone, wav".to_string(),
            preset => preset.name().to_string(),
        };
        let export = notes::Export { when: SystemTime::now(), file, frames: (first as usize, last as usize), how, command };
        let logged = notes::log_export(&clip, &export, *beside, own.as_deref()).map_err(|why| format!("not logged · {why}"));
        let carried = by.filter(|_| self.spec.notes).map(|by| {
            let groups = self.groups.clone().unwrap_or_else(|| notes::read(&clip, own.as_deref()).groups);
            rescaled(crate::save::carried(&groups, (first as usize, last as usize)), by)
        });
        let kept = logged.and_then(|_| match carried {
            Some(groups) if !groups.is_empty() => notes::save(&notes::Clip::of(&to.to_string_lossy(), &shown(to)), &groups, *beside, own.as_deref()).map(|_| ()).map_err(|why| format!("its notes were not saved · {why}")),
            _ => Ok(()),
        });
        kept.err().map_or_else(String::new, |why| format!(" · {why}"))
    }
}

/// the bytes an export wrote: its file's, or the files' of its folder
fn size(path: &Path) -> u64 {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::read_dir(path).map_or(0, |files| files.flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()),
        Ok(meta) => meta.len(),
        Err(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::spec;
    use super::super::{probe, Frame, Stop};
    use super::*;
    use crate::media::copy::tests::{scratch, tidy};
    use crate::media::meta::Meta;

    /// the list's end: every export run until none waits or runs, and what was said of them
    fn finish(exports: &mut Exports) -> Vec<(String, Option<PathBuf>)> {
        let (mut said, until) = (Vec::new(), Instant::now() + Duration::from_secs(120));
        while exports.busy() {
            assert!(Instant::now() < until, "the exports did not finish: {:?}", exports.rows());
            said.extend(exports.tick());
            std::thread::sleep(Duration::from_millis(10));
        }
        said.extend(exports.tick());
        said
    }

    fn list() -> Exports {
        let (wake, events) = mpsc::channel();
        // the window is not here to be woken
        std::mem::forget(events);
        Exports::new(wake)
    }

    /// an export to a network volume takes its name at once: the folder is not listed on the drawing thread, where a
    /// share that is slow or gone would hold the window. its own name is still never over a file: `take_name` gives it
    /// the next number if one came meanwhile
    /// (a folder of this pc's, reached as a share through \\localhost: its first name is taken there, which a listing
    /// would have seen)
    #[cfg(windows)]
    #[test]
    fn an_export_to_a_share_takes_its_name_without_asking_the_share() {
        let dir = scratch("share-name", &[]);
        std::fs::write(dir.join("a_review.mp4"), b"taken").unwrap();
        let local = dir.to_string_lossy().into_owned();
        let share = PathBuf::from(format!(r"\\localhost\{}${}", &local[..1], &local[2..]));
        let mut exports = list();
        exports.add(&Spec { folder: Some(share.clone()), ..spec(Preset::Review) }, PathBuf::from(r"C:\clips\a.mov"), Shown::default(), beside());
        assert_eq!(exports.rows()[0].to, share.join("a_review.mp4"), "the share was listed");
        tidy(&dir);
    }

    fn beside() -> Noting {
        Noting { beside: true, own: None }
    }

    /// a fact of a file as eyepiece's own metadata reader reads it (adr 0003): the first row with this label
    fn fact(path: &Path, label: &str) -> String {
        let meta = Meta::read(&path.to_string_lossy()).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
        meta.groups.iter().flatten().find(|row| row.label == label).map_or_else(|| format!("no {label}"), |row| row.value.clone())
    }

    fn facts(path: &Path, labels: &[&str]) -> Vec<String> {
        labels.iter().map(|label| fact(path, label)).collect()
    }

    /// a clip made for a case by ffmpeg's own program, in the case's folder, from its filters' sources: the mac's
    /// program has no lavfi input, which is avdevice's
    fn made(dir: &Path, name: &str, args: &[&str]) -> PathBuf {
        let to = dir.join(name);
        let ran = std::process::Command::new(probe::program().unwrap()).args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(&to).status().unwrap();
        assert!(ran.success(), "{name}");
        to
    }

    /// removes a folder of frames a case made, one file at a time, then the folder
    fn tidy_frames(folder: &Path) {
        for file in std::fs::read_dir(folder).unwrap().flatten() {
            std::fs::remove_file(file.path()).unwrap();
        }
        std::fs::remove_dir(folder).unwrap();
    }

    /// what the browser's export offers it takes (the owner, 2026-12-08): an image, as a clip of one frame, made by
    /// the presets every machine can run; a sound file it does not, having no picture
    #[test]
    fn an_image_exports_as_one_frame_and_a_sound_file_has_no_picture() {
        let dir = scratch("export-image", &["still_8bit.png", "tone48_mono.wav"]);
        let stop = AtomicBool::new(false);
        let image = read(&dir.join("still_8bit.png"), None, &stop).unwrap();
        assert_eq!((image.frames, image.sequence, image.sound), (1, false, false));
        assert_eq!(read(&dir.join("tone48_mono.wav"), None, &stop), Err(clip::NO_PICTURE.to_string()));
        let mut exports = list();
        for preset in [Preset::ProRes, Preset::ImageSequence, Preset::HapQ] {
            exports.add(&spec(preset), dir.join("still_8bit.png"), Shown::default(), beside());
        }
        let said = finish(&mut exports);
        for row in exports.rows() {
            assert!(matches!(row.state, State::Done { .. }), "{row:?}: {said:?}");
        }
        tidy_frames(&dir.join("still_8bit_png"));
        tidy(&dir);
    }

    /// the work presets with the encoders every machine has (ffmpeg's prores, png and hap) and the
    /// copies, each read back by eyepiece's own reader: its frames, rate, size, color tags and sound are the source's,
    /// or what the preset asks. every export is logged beside its clip
    #[test]
    fn exports_read_back_as_asked() {
        let dir = scratch("export-kinds", &["h264_709_64.mp4", "prores_64.mov", "tone48_stereo.mov", "av_tc_64.mov", "dnxhr_hqx_256.mov", "dnxhr_lb_256.mxf"]);
        let at = |name: &str| dir.join(name);
        let mut exports = list();
        let jobs: Vec<(Spec, &str)> = vec![
            (spec(Preset::ProRes), "h264_709_64.mp4"),
            (spec(Preset::ImageSequence), "prores_64.mov"),
            (Spec { trim: Some((4, 7)), ..spec(Preset::SameAsSource) }, "av_tc_64.mov"),
            (spec(Preset::RemoveAudio), "av_tc_64.mov"),
            (spec(Preset::SoundAlone), "tone48_stereo.mov"),
            (spec(Preset::ProRes), "tone48_stereo.mov"),
            (Spec { trim: Some((5, 8)), ..spec(Preset::ProRes) }, "av_tc_64.mov"),
        ];
        for (spec, clip) in &jobs {
            exports.add(spec, at(clip), Shown::default(), beside());
        }
        exports.add(&spec(Preset::HapQ), at("prores_64.mov"), Shown::default(), beside());
        exports.add(&spec(Preset::ProRes), at("dnxhr_hqx_256.mov"), Shown::default(), beside());
        exports.add(&spec(Preset::ProRes), at("dnxhr_lb_256.mxf"), Shown::default(), beside());
        let said = finish(&mut exports);
        let rows = exports.rows();
        for row in &rows {
            assert!(matches!(row.state, State::Done { .. }), "{row:?}: {said:?}");
        }
        assert_eq!(rows.iter().map(|row| shown(&row.to)).collect::<Vec<_>>()[..7], ["h264_709_64_prores.mov", "prores_64_png", "av_tc_64_trim.mov", "av_tc_64_nosound.mov", "tone48_stereo_sound.wav", "tone48_stereo_prores.mov", "av_tc_64_prores.mov"]);
        assert!(said.iter().all(|(words, file)| words.starts_with("exported · ") && file.is_some()), "{said:?}");

        let picture = ["frames", "frame rate", "size"];
        // prores of tagged h.264: its frames, rate, size and color tags
        let prores = at("h264_709_64_prores.mov");
        assert_eq!(facts(&prores, &picture), ["2 · numbered 0 to 1 · all key frames", "30", "64 × 64"]);
        assert_eq!(fact(&prores, "color"), fact(&at("h264_709_64.mp4"), "color"));
        assert!(fact(&prores, "codec").starts_with("prores 422 hq"), "{}", fact(&prores, "codec"));
        assert_eq!(fact(&prores, "audio"), "none");
        // the frames of 10-bit prores, as 16-bit png, numbered as the clip numbers them
        let frames = at("prores_64_png");
        let mut names: Vec<String> = std::fs::read_dir(&frames).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["prores_64.0000.png", "prores_64.0001.png", "prores_64.0002.png", "prores_64.0003.png"]);
        assert_eq!(facts(&frames.join("prores_64.0000.png"), &["size", "bit depth"]), ["64 × 64", "16-bit"]);
        // the copy of a trim starts at the key frame before it, with both its sounds and its own timecode
        let trim = at("av_tc_64_trim.mov");
        assert_eq!(facts(&trim, &["frames", "frame rate", "timecode"]), ["4 · numbered 0 to 3", "29.97", "01:00:00;04 · drop-frame"]);
        assert_eq!(Meta::read(&trim.to_string_lossy()).unwrap().groups[2].iter().filter(|row| row.label == "audio").count(), 2);
        assert_eq!(fact(&at("av_tc_64_nosound.mov"), "audio"), "none");
        assert_eq!(facts(&at("av_tc_64_nosound.mov"), &["frames"]), ["12 · numbered 0 to 11"]);
        // sound alone: 24-bit pcm at the clip's rate and channels
        let wav = crate::media::ff::Input::open(&at("tone48_stereo_sound.wav").to_string_lossy()).unwrap().audio().remove(0);
        assert_eq!((wav.codec_name.as_str(), wav.sample_rate, wav.channels), ("pcm_s24le", 48_000, 2));
        // a re-encode with sound takes it as pcm
        let with_sound = at("tone48_stereo_prores.mov");
        assert_eq!(facts(&with_sound, &picture), ["24 · numbered 0 to 23 · all key frames", "24", "64 × 64"]);
        assert!(fact(&with_sound, "audio").starts_with("pcm_s24le · 48 kHz · 2 ch"), "{}", fact(&with_sound, "audio"));
        // a re-encode of a trim is the frames asked exactly, from its first frame's timecode
        let part = at("av_tc_64_prores.mov");
        assert_eq!(facts(&part, &["frames", "timecode"]), ["4 · numbered 0 to 3 · all key frames", "01:00:00;05 · drop-frame"]);
        assert_eq!(crate::media::copy::tests::pictures(&part.to_string_lossy()).len(), 4);
        assert_eq!(facts(&at("prores_64_hapq.mov"), &picture), ["4 · numbered 0 to 3 · all key frames", "24", "64 × 64"]);
        // dnx in mov and in mxf (with its sound) re-encoded
        assert_eq!(facts(&at("dnxhr_hqx_256_prores.mov"), &picture), ["3 · numbered 0 to 2 · all key frames", "24", "256 × 144"]);
        assert_eq!(facts(&at("dnxhr_lb_256_prores.mov"), &picture), ["3 · numbered 0 to 2 · all key frames", "24", "256 × 144"]);
        assert!(fact(&at("dnxhr_lb_256_prores.mov"), "audio").starts_with("pcm_s24le · 48 kHz · 1 ch"), "{}", fact(&at("dnxhr_lb_256_prores.mov"), "audio"));
        // the log beside the clips: each export, how, and an encode's command
        let log = std::fs::read_to_string(at(notes::FILE)).unwrap();
        assert!(log.contains("file: av_tc_64_trim.mov, frames: [4, 7], how: copy }") && log.contains("file: tone48_stereo_sound.wav, frames: [0, 23], how: \"sound alone, wav\" }"), "{log}");
        assert!(log.contains("file: h264_709_64_prores.mov, frames: [0, 1], how: \"prores 422 hq\", command: \"ffmpeg -hide_banner") && log.contains("h264_709_64_prores.mov\" }"), "{log}");
        tidy_frames(&frames);
        tidy(&dir);
    }

    /// review and every platform through the graphics card's or the system's own h.264 and hevc, and its aac, where
    /// the probe found them here (nvidia's on the dev pc, apple's on the mac): ffmpeg takes each preset's command, and
    /// each file reads back with the frames, rate, size, color tags and sound asked
    #[test]
    fn the_hardware_encoders_export_every_preset_where_found() {
        let here = probe::tests::here();
        let has = |name: &str| here.working.iter().any(|w| w == name);
        if !(has("h264_nvenc") || has("h264_videotoolbox")) || !(has("aac_mf") || has("aac_at")) {
            println!("no hardware h.264 and system aac here: {:?}", here.working);
            return;
        }
        let dir = scratch("export-hardware", &[]);
        let clip = made(&dir, "made.mov", &["-filter_complex", "testsrc2=s=640x360:r=30,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709[v];sine=r=48000[a]", "-map", "[v]", "-map", "[a]", "-frames:v", "60", "-t", "2", "-c:v", "prores_ks", "-c:a", "pcm_s16le", "-ac", "2"]);
        let hevc = Spec { advanced: super::super::Advanced { codec: Some(super::super::Codec::Hevc), container: Some(super::super::Container::Mov), all_key_frames: Some(true), ..Default::default() }, ..spec(Preset::Review) };
        let asked: Vec<(Spec, &str, &str, &str, &str)> = vec![
            (spec(Preset::Review), "made_review.mp4", "60 · numbered 0 to 59", "640 × 360", "h.264"),
            (Spec { trim: Some((15, 44)), ..spec(Preset::YouTube) }, "made_youtube.mp4", "30 · numbered 0 to 29", "640 × 360", "h.264"),
            (Spec { frame: Frame::Bars, quality: Stop::Small, ..spec(Preset::Vertical) }, "made_vertical.mp4", "60 · numbered 0 to 59", "1080 × 1920", "h.264"),
            (spec(Preset::FrameRate), "made_framerate.mp4", "60 · numbered 0 to 59", "640 × 360", "h.264"),
            (spec(Preset::X), "made_x.mp4", "60 · numbered 0 to 59", "640 × 360", "h.264"),
            (Spec { loudness: true, ..spec(Preset::Facebook) }, "made_facebook.mp4", "60 · numbered 0 to 59", "640 × 360", "h.264"),
            (spec(Preset::LinkedIn), "made_linkedin.mp4", "60 · numbered 0 to 59", "640 × 360", "h.264"),
            (Spec { quality: Stop::Highest, ..spec(Preset::Vimeo) }, "made_vimeo.mp4", "60 · numbered 0 to 59", "640 × 360", "h.264"),
            (hevc, "made_review.mov", "60 · numbered 0 to 59 · all key frames", "640 × 360", "hevc"),
        ];
        let mut exports = list();
        for (spec, ..) in &asked {
            exports.add(spec, clip.clone(), Shown::default(), beside());
        }
        let said = finish(&mut exports);
        assert!(exports.rows().iter().all(|row| matches!(row.state, State::Done { .. })), "{said:?}");
        for (_, name, frames, size, codec) in asked {
            let file = dir.join(name);
            assert_eq!(facts(&file, &["frames", "frame rate", "size"]), [frames, "30", size], "{name}");
            assert!(fact(&file, "codec").starts_with(codec), "{name}: {}", fact(&file, "codec"));
            assert_eq!(fact(&file, "color"), fact(&clip, "color"), "{name}");
            // mov takes the sound as pcm, mp4 as the system's aac
            let sound = if name.ends_with(".mov") { "pcm_s24le · 48 kHz · 2 ch" } else { "aac · 48 kHz · 2 ch" };
            assert!(fact(&file, "audio").starts_with(sound), "{name}: {}", fact(&file, "audio"));
        }
        tidy(&dir);
    }

    /// a cancel ends the encode at once and leaves no file, passing or final; one waiting never starts. the window
    /// closing (the list dropped) does the same
    #[test]
    fn a_cancel_leaves_no_partial_file() {
        let dir = scratch("export-cancel", &[]);
        let clip = made(&dir, "long.mp4", &["-filter_complex", "testsrc2=s=1920x1080:r=30[v]", "-map", "[v]", "-frames:v", "900", "-c:v", "mpeg4", "-q:v", "20"]);
        let mut exports = list();
        let running = exports.add(&Spec { quality: Stop::Highest, ..spec(Preset::ProRes) }, clip.clone(), Shown::default(), beside());
        let waiting = exports.add(&Spec { quality: Stop::Highest, ..spec(Preset::ProRes) }, clip.clone(), Shown::default(), beside());
        let until = Instant::now() + Duration::from_secs(60);
        while !matches!(exports.rows()[0].state, State::Running { frame, .. } if frame > 0) {
            assert!(Instant::now() < until, "{:?}", exports.rows());
            exports.tick();
            std::thread::sleep(Duration::from_millis(10));
        }
        let rows = exports.rows();
        assert_eq!((shown(&rows[0].to).as_str(), shown(&rows[1].to).as_str()), ("long_prores.mov", "long_prores 2.mov"), "two exports never hold one name");
        assert!(dir.join("long_prores.partial.mov").exists(), "it writes under its passing name");
        let asked = Instant::now();
        exports.cancel(running);
        exports.cancel(waiting);
        assert!(asked.elapsed() < Duration::from_secs(5), "{:?}", asked.elapsed());
        assert!(matches!(exports.rows()[0].state, State::Canceled { at, of: 900 } if at > 0), "{:?}", exports.rows());
        assert_eq!(exports.rows()[1].state, State::Canceled { at: 0, of: 0 });
        exports.tick();
        let left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, ["long.mp4"], "nothing is left of either, nor logged");
        // a list dropped while an export runs ends it the same way
        let mut closing = list();
        closing.add(&spec(Preset::ProRes), clip, Shown::default(), beside());
        while !closing.running() {
            closing.tick();
        }
        drop(closing);
        let left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, ["long.mp4"]);
        tidy(&dir);
    }

    /// a canceled image sequence takes away the frames it wrote, each by its own name, and then its folder, and says
    /// how many; a file in that folder it did not write stays, and so does the folder
    #[test]
    fn a_canceled_sequence_takes_away_the_frames_it_wrote() {
        let dir = scratch("export-cancel-frames", &[]);
        let clip = made(&dir, "long.mp4", &["-filter_complex", "testsrc2=s=1920x1080:r=30[v]", "-map", "[v]", "-frames:v", "900", "-c:v", "mpeg4", "-q:v", "20"]);
        let passing = dir.join("long_png.partial");
        for theirs in [false, true] {
            let mut exports = list();
            let id = exports.add(&spec(Preset::ImageSequence), clip.clone(), Shown::default(), beside());
            let until = Instant::now() + Duration::from_secs(60);
            while !matches!(exports.rows()[0].state, State::Running { frame, .. } if frame > 2) {
                assert!(Instant::now() < until, "{:?}", exports.rows());
                exports.tick();
                std::thread::sleep(Duration::from_millis(10));
            }
            if theirs {
                std::fs::write(passing.join("someone's.txt"), b"theirs").unwrap();
            }
            exports.cancel(id);
            let said = exports.tick();
            assert!(matches!(&said[..], [(words, None)] if words.starts_with("stopped · long_png · ") && words.contains(" frames it wrote taken away")), "{said:?}");
            let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            // (a mac's disk lists them in no set order)
            left.sort();
            if theirs {
                assert_eq!(left, ["long.mp4", "long_png.partial"]);
                let inside: Vec<String> = std::fs::read_dir(&passing).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
                assert_eq!(inside, ["someone's.txt"], "only its own frames go");
                assert!(said[0].0.ends_with("long_png.partial is kept: something else is in it"), "{said:?}");
            } else {
                assert_eq!(left, ["long.mp4"], "no folder of frames is left");
            }
        }
        std::fs::remove_file(passing.join("someone's.txt")).unwrap();
        std::fs::remove_dir(&passing).unwrap();
        tidy(&dir);
    }

    /// a name is held from the moment an export joins the list: a file there takes the first, an export waiting the
    /// next; one taken off the list lets its name go
    #[test]
    fn names_are_held_from_the_list() {
        let dir = scratch("export-names", &["prores_64.mov"]);
        std::fs::write(dir.join("prores_64_review.mp4"), b"someone's").unwrap();
        let mut exports = list();
        let clip = dir.join("prores_64.mov");
        let first = exports.add(&spec(Preset::Review), clip.clone(), Shown::default(), beside());
        exports.add(&spec(Preset::Review), clip.clone(), Shown::default(), beside());
        exports.add(&Spec { folder: Some(dir.clone()), ..spec(Preset::Review) }, clip.clone(), Shown::default(), beside());
        let names = |exports: &Exports| exports.rows().iter().map(|row| shown(&row.to)).collect::<Vec<_>>();
        assert_eq!(names(&exports), ["prores_64_review 2.mp4", "prores_64_review 3.mp4", "prores_64_review 4.mp4"]);
        exports.remove(first);
        exports.add(&spec(Preset::Review), clip, Shown::default(), beside());
        assert_eq!(names(&exports), ["prores_64_review 3.mp4", "prores_64_review 4.mp4", "prores_64_review 2.mp4"]);
        exports.cancel_all();
        assert!(!exports.busy());
        exports.clear();
        assert!(exports.rows().is_empty());
        tidy(&dir);
    }

    fn frame_names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    /// a re-encode of a trim is the very frames of the trim: each png of it is the whole clip's of the same number, byte
    /// for byte. from clips whose frames are stored out of order (h.264's b-frames), one cut by an edit list, open
    /// groups (x265's), 29.97 with sound and a timecode, and matroska, whose rate is derived from its clock
    #[test]
    fn a_trim_re_encoded_is_its_very_frames() {
        let clips = [("h264_320.mp4", (5, 13)), ("h264_cut_320.mp4", (3, 9)), ("hevc_open_320.mp4", (25, 30)), ("av_tc_64.mov", (5, 8)), ("h264_64.mkv", (5, 9))];
        let dir = scratch("export-trim", &clips.map(|(name, _)| name));
        let mut exports = list();
        for (name, trim) in clips {
            exports.add(&spec(Preset::ImageSequence), dir.join(name), Shown::default(), beside());
            exports.add(&Spec { trim: Some(trim), ..spec(Preset::ImageSequence) }, dir.join(name), Shown::default(), beside());
        }
        let said = finish(&mut exports);
        assert!(exports.rows().iter().all(|row| matches!(row.state, State::Done { .. })), "{said:?}");
        for (name, (from, to)) in clips {
            let stem = name.split('.').next().unwrap();
            let (whole, part) = (dir.join(format!("{stem}_png")), dir.join(format!("{stem}_png 2")));
            assert_eq!(frame_names(&part), (from..=to).map(|f| format!("{stem}.{f:04}.png")).collect::<Vec<_>>(), "{name}");
            for file in frame_names(&part) {
                assert!(std::fs::read(whole.join(&file)).unwrap() == std::fs::read(part.join(&file)).unwrap(), "{name}: {file} is not the whole clip's");
            }
            tidy_frames(&whole);
            tidy_frames(&part);
        }
        tidy(&dir);
    }

    /// an encode turns a clip as it asks to be shown, and a new rate keeps its length: 24 frames at 30 are 12 at 15
    /// and 48 at 60
    #[test]
    fn a_turned_clip_is_upright_and_a_new_rate_keeps_the_length() {
        let dir = scratch("export-turn-rate", &["h264_320_turn90.mp4", "h264_320.mp4"]);
        let rate = |rate| Spec { advanced: super::super::Advanced { rate: Some(rate), ..Default::default() }, ..spec(Preset::ProRes) };
        let mut exports = list();
        exports.add(&spec(Preset::ProRes), dir.join("h264_320_turn90.mp4"), Shown::default(), beside());
        exports.add(&rate((15, 1)), dir.join("h264_320.mp4"), Shown::default(), beside());
        exports.add(&rate((60, 1)), dir.join("h264_320.mp4"), Shown::default(), beside());
        let said = finish(&mut exports);
        assert!(exports.rows().iter().all(|row| matches!(row.state, State::Done { .. })), "{said:?}");
        assert_eq!(facts(&dir.join("h264_320_turn90_prores.mov"), &["size", "rotation"]), ["180 × 320", "no rotation"]);
        assert_eq!(facts(&dir.join("h264_320_prores.mov"), &["frames", "frame rate"]), ["12 · numbered 0 to 11 · all key frames", "15"]);
        assert_eq!(facts(&dir.join("h264_320_prores 2.mov"), &["frames", "frame rate"]), ["48 · numbered 0 to 47 · all key frames", "60"]);
        tidy(&dir);
    }

    /// dnx coded as rgb exports in its own colors, to prores and to stills: ffmpeg hands the planes of a frame coded as
    /// rgb throughout over in avid's order, red, green, blue, which the export puts in ffmpeg's, and our ffmpeg turns the
    /// rgb blocks of a frame that allows the color transform into y'cbcr (`media::dnx`). its bars of red, green, blue
    /// and gray read back so from each, and from both rows of a frame that mixes the two
    #[test]
    fn dnx_rgb_exports_in_its_own_colors() {
        let clips = ["dnxhr444_rgb_256.mov", "dnxhr444_act_rgb_256.mov", "dnxhr444_act_rgb_256.mxf", "dnxhr444_mixed_256.mov"];
        let dir = scratch("export-dnx-rgb", &clips);
        let mut exports = list();
        for clip in clips {
            exports.add(&spec(Preset::ProRes), dir.join(clip), Shown::default(), beside());
            exports.add(&spec(Preset::ImageSequence), dir.join(clip), Shown::default(), beside());
        }
        let said = finish(&mut exports);
        for row in exports.rows() {
            assert!(matches!(row.state, State::Done { .. }), "{row:?}: {said:?}");
        }
        // the bars' middles as ffmpeg reads them back, by the tags the export wrote, in the mixed clip's first row of
        // blocks (rgb), its second (y'cbcr) and its middle
        let bars = |path: &Path| {
            let out = std::process::Command::new(probe::program().unwrap()).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(path).args(["-frames:v", "1", "-vf", "scale=out_range=pc,format=rgb24", "-f", "rawvideo", "pipe:1"]).output().unwrap();
            [8, 24, 72].map(|y| [32, 96, 160, 224].map(|x| { let at = (y * 256 + x) * 3; [out.stdout[at], out.stdout[at + 1], out.stdout[at + 2]] }))
        };
        for row in exports.rows() {
            // a still sequence is a folder of one frame here
            let folder = row.to.is_dir();
            let made = if folder { std::fs::read_dir(&row.to).unwrap().flatten().next().unwrap().path() } else { row.to.clone() };
            // within 6: the mixed clip's y'cbcr rows are lossy twice (their encode, then the export's) and ffmpeg's read
            // back to 8-bit rounds coarsely (prores y 500, video range, reads as gray 125, not 127). a fault is far off
            let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 6);
            for got in bars(&made) {
                assert!(near(got[0], [255, 0, 0]) && near(got[1], [0, 255, 0]) && near(got[2], [0, 0, 255]) && near(got[3], [128, 128, 128]), "{}: {got:?}", made.display());
            }
            if folder {
                tidy_frames(&row.to);
            }
        }
        tidy(&dir);
    }

    /// a clip that states no matrix goes to rgb (png, hap) as the player shows it: bt.709 at 720 lines and more, bt.601
    /// below. its frames are the same as a copy of it that states that matrix
    #[test]
    fn a_clip_that_states_no_matrix_goes_to_rgb_as_the_player_shows_it() {
        let dir = scratch("export-matrix", &[]);
        for (size, matrix) in [("1280x720", "bt709"), ("640x480", "smpte170m")] {
            let source = |name: &str, tags: &str| made(&dir, name, &["-filter_complex", &format!("testsrc2=s={size}:r=30{tags}[v]"), "-map", "[v]", "-frames:v", "1", "-c:v", "prores_ks"]);
            let untagged = source(&format!("plain_{size}.mov"), "");
            let tagged = source(&format!("tagged_{size}.mov"), &format!(",setparams=colorspace={matrix}"));
            let mut exports = list();
            exports.add(&spec(Preset::ImageSequence), untagged, Shown::default(), beside());
            exports.add(&spec(Preset::ImageSequence), tagged, Shown::default(), beside());
            finish(&mut exports);
            let (plain, stated) = (dir.join(format!("plain_{size}_png")), dir.join(format!("tagged_{size}_png")));
            assert!(std::fs::read(plain.join(format!("plain_{size}.0000.png"))).unwrap() == std::fs::read(stated.join(format!("tagged_{size}.0000.png"))).unwrap(), "{size}: not as the player shows it");
            tidy_frames(&plain);
            tidy_frames(&stated);
        }
        tidy(&dir);
    }

    /// a numbered run of stills is re-encoded from its own numbers at its rate, or at the one chosen for it on the bar,
    /// and as frames numbered as its files are; a part of it with a frame missing is refused, as a fault in the clip.
    /// seq.0001 to seq.0005 lack 0003, frame 2
    #[test]
    fn a_sequence_is_re_encoded_by_its_numbers() {
        let dir = scratch("export-sequence", &["seq.0001.png", "seq.0002.png", "seq.0004.png", "seq.0005.png"]);
        let first = dir.join("seq.0001.png");
        let mut exports = list();
        exports.add(&Spec { trim: Some((0, 1)), ..spec(Preset::ProRes) }, first.clone(), Shown::default(), beside());
        exports.add(&Spec { trim: Some((3, 4)), ..spec(Preset::ImageSequence) }, first.clone(), Shown::default(), beside());
        exports.add(&spec(Preset::ProRes), first.clone(), Shown::default(), beside());
        exports.add(&spec(Preset::SameAsSource), first.clone(), Shown::default(), beside());
        exports.add(&Spec { trim: Some((0, 1)), ..spec(Preset::ProRes) }, first, Shown { rate: Some((30, 1)), ..Shown::default() }, beside());
        let said = finish(&mut exports);
        let states: Vec<State> = exports.rows().into_iter().map(|row| row.state).collect();
        assert!(matches!(states[..2], [State::Done { .. }, State::Done { .. }]), "{said:?}");
        assert_eq!(states[2], State::Damaged { why: "frame 2 of the sequence has no file".into() });
        assert_eq!(states[3], State::Failed { why: "an image sequence is not copied: choose a re-encode".into() });
        let prores = dir.join("seq_prores.mov");
        assert_eq!(facts(&prores, &["frames", "frame rate", "size"]), ["2 · numbered 0 to 1 · all key frames", "24", "16 × 16"]);
        // (the whole of it held the second name while it waited)
        assert_eq!(facts(&dir.join("seq_prores 3.mov"), &["frames", "frame rate"]), ["2 · numbered 0 to 1 · all key frames", "30"], "at the bar's rate");
        let mut names: Vec<String> = std::fs::read_dir(dir.join("seq_png")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["seq.0004.png", "seq.0005.png"]);
        tidy_frames(&dir.join("seq_png"));
        tidy(&dir);
    }

    /// with notes on, the clip's groups on the frames exported go with the new file as its own notes, counted from its
    /// first frame: the window's for the clip up, else those in its folder's file
    #[test]
    fn the_notes_on_its_frames_go_with_an_export() {
        use crate::markup::{Mark, Shape, INKS};
        let dir = scratch("export-notes", &["prores_64.mov"]);
        let clip = dir.join("prores_64.mov");
        let group = |frames: (usize, usize)| Marked { frames, marks: vec![Mark { shape: Shape::Rectangle((1.0, 2.0), (10.0, 20.0)), ink: INKS[0] }] };
        let groups = vec![group((0, 0)), group((1, 2)), group((3, 3))];
        notes::save(&notes::Clip::of(&clip.to_string_lossy(), "prores_64.mov"), &[group((2, 3))], true, None).unwrap();
        let mut exports = list();
        let noted = Spec { notes: true, trim: Some((1, 3)), ..spec(Preset::ProRes) };
        exports.add(&noted, clip.clone(), Shown { groups: Some(groups), ..Shown::default() }, beside());
        exports.add(&Spec { notes: true, ..spec(Preset::HapQ) }, clip.clone(), Shown::default(), beside());
        let said = finish(&mut exports);
        let notes_of = |name: &str| notes::read(&notes::Clip::of(&dir.join(name).to_string_lossy(), name), None).groups;
        assert_eq!(notes_of("prores_64_prores.mov"), [group((0, 1)), group((2, 2))], "{said:?}");
        assert_eq!(notes_of("prores_64_hapq.mov"), [group((2, 3))], "{said:?}");
        tidy(&dir);
    }

    /// a clip read for a plan, as the export itself reads it: its size upright, its frames and one rate (matroska's
    /// derived), its depth and sound, and a numbered run as a sequence, at the rate chosen on the bar where there is
    /// one, which a clip with a rate of its own does not take
    #[test]
    fn a_clip_is_read_for_its_plan() {
        let at_30 = |name: &str| read(&crate::media::copy::tests::media(name), Some((30, 1)), &AtomicBool::new(false)).unwrap().rate;
        assert_eq!((at_30("seq.0002.png"), at_30("prores_64.mov")), (Some((30, 1)), Some((24, 1))));
        let stop = AtomicBool::new(false);
        let read = |name: &str| read(&crate::media::copy::tests::media(name), None, &stop).unwrap();
        let prores = read("prores_64.mov");
        assert_eq!((prores.width, prores.height, prores.rate, prores.frames, prores.codec.as_str(), prores.bit_depth, prores.sound, prores.sequence, prores.hdr), (64, 64, Some((24, 1)), 4, "prores", 10, false, false, false));
        let dnx = read("dnxhr_lb_256.mxf");
        assert_eq!((dnx.width, dnx.height, dnx.rate, dnx.frames, dnx.codec.as_str(), dnx.bit_depth, dnx.sound), (256, 144, Some((24, 1)), 3, "dnx", 8, true));
        let turned = read("h264_320_turn90.mp4");
        assert_eq!((turned.width, turned.height, turned.frames), (180, 320, 24));
        assert_eq!(read("h264_64.mkv").rate, Some((30, 1)));
        assert!(read("tone48_stereo.mov").sound);
        let run = read("seq.0002.png");
        assert_eq!((run.sequence, run.frames, run.width, run.bit_depth), (true, 5, 16, 8));
    }

    /// a source that opens and does not read as a clip is damaged: the fault in the file, which the list marks in amber,
    /// said in plain words without its path. one that is not there failed, and says so; neither leaves a file
    #[test]
    fn a_damaged_source_is_said_as_its_fault() {
        let dir = scratch("export-damaged", &[]);
        std::fs::write(dir.join("garbage.mov"), (0..200_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect::<Vec<u8>>()).unwrap();
        let mut exports = list();
        for preset in [Preset::ProRes, Preset::SameAsSource, Preset::SoundAlone] {
            exports.add(&spec(preset), dir.join("garbage.mov"), Shown::default(), beside());
        }
        exports.add(&spec(Preset::ProRes), dir.join("gone.mov"), Shown::default(), beside());
        let said = finish(&mut exports);
        let states: Vec<State> = exports.rows().into_iter().map(|row| row.state).collect();
        let damaged = State::Damaged { why: "the file cannot be read: invalid data found when processing input".into() };
        assert_eq!(states[..3], [damaged.clone(), damaged.clone(), damaged], "{said:?}");
        assert_eq!(states[3], State::Failed { why: "the clip is no longer where it was".into() });
        assert!(said.iter().all(|(words, file)| words.starts_with("not exported · ") && file.is_none()), "{said:?}");
        let left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, ["garbage.mov"]);
        // the panel's read of them, for its plan, says the same words
        let stop = AtomicBool::new(false);
        assert_eq!(read(&dir.join("garbage.mov"), None, &stop), Err("the file cannot be read: invalid data found when processing input".to_string()));
        assert_eq!(read(&dir.join("gone.mov"), None, &stop), Err("the clip is no longer where it was".to_string()));
        tidy(&dir);
    }

    /// ffmpeg's last words are said plainly, without its codes
    #[test]
    fn a_failure_is_said_plainly() {
        let lines = |text: &str| text.lines().map(str::to_string).collect::<Vec<_>>();
        assert_eq!(plainly(&lines("[out#0/mov @ 000001] Error opening output file: No space left on device")), "the disk is full");
        assert_eq!(plainly(&lines("[h264_nvenc @ 0000020c] OpenEncodeSessionEx failed: incompatible client key (21): (no details)")), "the graphics card's encoder did not start: it may be busy with other encodes");
        let refused = "[hevc_nvenc @ 0000017207aa6d80] InitializeEncoder failed: invalid param (8): Gop Length should be greater than number of B frames + 1\n[vost#0:0/hevc_nvenc @ 0000017205bbe5c0] [enc:hevc_nvenc @ 0000017207aa4700] Error while opening encoder - maybe incorrect parameters (-22)";
        assert_eq!(plainly(&lines(refused)), "ffmpeg stopped: InitializeEncoder failed: invalid param Gop Length should be greater than number of B frames + 1");
        assert_eq!(plainly(&lines("[vost#0:0/prores_ks @ 0x7f] [enc:prores_ks @ 0x8] Error while opening encoder (-22)")), "ffmpeg stopped: Error while opening encoder");
        assert_eq!(plainly(&[]), "ffmpeg stopped before the end");
    }
}
