//! the player's side of what a sound shows (adr 0012): a sound file's waveform, read once in the background on a local
//! disk and kept in the cache, and what plays now, the spectrum and the master meters, taken from the speaker's scope
//! once a refresh. `ui::sound` draws them.

use crate::audio::Scope;
use crate::browse::{self, Volume};
use crate::event::Event;
use crate::preview::Cache;
use crate::sound::{self, Bars, Meters, Peaks, Spectrum, CLIP, FLOOR};
use crate::ui::{NoWave, Now, Wave};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

/// columns the waveform is read into, at least one a pixel of a window across a 4k display: drawn, they are gathered
/// into the window's pixels
const COLUMNS: usize = 4096;
/// lanes past two are numbered: a file says which channel is which only in its layout, which the waveform does not read
const NUMBERS: [&str; 16] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16"];

/// a sound file's waveform: being read, with how far it has got, 0 to 1 as f32 bits; read, as the columns drawn of
/// it, the length it counted and its rate; or why there is none
pub enum Waveform {
    Reading(Receiver<Result<Option<Peaks>, String>>, Arc<AtomicU32>, Arc<AtomicBool>),
    Ready { lanes: Vec<Vec<(f32, f32)>>, clipped: Vec<bool>, length: u64, rate: u32, peak: Vec<f32> },
    Not(String),
}

impl Waveform {
    /// starts reading the waveform of the file at `path`: from the cache when it is there, else from the file, whole,
    /// and kept in the cache. never on a network volume, which is read only as it plays (adr 0004).
    pub fn start(path: &str, wake: &Sender<Event>) -> Waveform {
        if browse::volume_of(Path::new(path)) == Volume::Network {
            return Waveform::Not("no waveform on a network volume · its sound is read only as it plays".into());
        }
        let (send, arriving) = mpsc::channel();
        let (done, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        let (file, wake, told, stopped) = (path.to_string(), wake.clone(), done.clone(), stop.clone());
        std::thread::spawn(move || {
            let cache = Cache::open();
            let key = std::fs::metadata(&file).ok().and_then(|m| Some(Cache::key(Path::new(&file), m.len(), m.modified().ok()?)));
            let kept = cache.as_ref().zip(key.as_ref()).and_then(|(cache, key)| cache.get_peaks(key));
            let read = match kept {
                Some(peaks) => Ok(Some(peaks)),
                None => {
                    // the window is woken to show how far it has got a few times a second, not at every piece
                    let mut last = Instant::now();
                    let read = sound::read(&file, &stopped, |part| {
                        told.store(part.to_bits(), Ordering::Relaxed);
                        if last.elapsed().as_millis() >= 150 {
                            last = Instant::now();
                            let _ = wake.send(Event::Wake);
                        }
                    });
                    if let (Ok(Some(peaks)), Some(cache), Some(key)) = (&read, &cache, &key) {
                        let _ = cache.put_peaks(key, peaks);
                    }
                    read
                }
            };
            let _ = send.send(read);
            let _ = wake.send(Event::Wake);
        });
        Waveform::Reading(arriving, done, stop)
    }

    /// takes the waveform if it has arrived. true when what is drawn of it changed: it arrived, or it read further.
    pub fn poll(&mut self, seen: &mut u32) -> bool {
        let Waveform::Reading(arriving, done, _) = self else { return false };
        match arriving.try_recv() {
            Ok(Ok(Some(peaks))) => *self = Waveform::ready(&peaks),
            Ok(Ok(None)) => *self = Waveform::Not("no sound to draw".into()),
            Ok(Err(why)) => *self = Waveform::Not(format!("no waveform: {why}")),
            Err(TryRecvError::Disconnected) => *self = Waveform::Not("no waveform: the reader stopped".into()),
            Err(TryRecvError::Empty) => return std::mem::replace(seen, done.load(Ordering::Relaxed)) != *seen,
        }
        true
    }

    fn ready(peaks: &Peaks) -> Waveform {
        let lanes = peaks.columns(COLUMNS);
        let clipped = (0..COLUMNS).map(|i| lanes.iter().any(|lane| lane.get(i).is_some_and(|&(low, high)| low <= -CLIP || high >= CLIP))).collect();
        Waveform::Ready { lanes, clipped, length: peaks.length, rate: peaks.rate, peak: peaks.peak() }
    }

    /// what the metadata panel says of the file's peak: read with the waveform, or why it is not there. None while it
    /// is read.
    pub fn peak(&self) -> Option<Result<&[f32], &str>> {
        match self {
            Waveform::Reading(..) => None,
            Waveform::Ready { peak, .. } => Some(Ok(peak)),
            Waveform::Not(_) => Some(Err("read with the waveform, on a local disk only")),
        }
    }

    /// what is drawn: the waveform, or what stands in its place.
    pub fn drawn(&self) -> Result<Wave<'_>, NoWave<'_>> {
        match self {
            Waveform::Reading(_, done, _) => Err(NoWave::Reading(f32::from_bits(done.load(Ordering::Relaxed)))),
            Waveform::Ready { lanes, clipped, .. } => Ok(Wave { lanes, clipped, names: if lanes.len() == 2 { &["L", "R"] } else if lanes.len() == 1 { &[] } else { &NUMBERS[..lanes.len().min(16)] } }),
            Waveform::Not(why) => Err(NoWave::Said(why)),
        }
    }
}

impl Drop for Waveform {
    // a tab closed or another file in it: its read stops at the next piece
    fn drop(&mut self) {
        if let Waveform::Reading(_, _, stop) = self {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

/// what plays now, as the spectrum and the meters draw it: one for the player, since it is what goes to the output
pub struct Listen {
    spectrum: Spectrum,
    bars: Bars,
    meters: Meters,
    samples: Vec<f32>,
    last: Instant,
    /// the file the clip lights were last put out for: another file starts them dark
    file: Option<String>,
}

impl Listen {
    pub fn new() -> Listen {
        Listen { spectrum: Spectrum::default(), bars: Bars::default(), meters: Meters::default(), samples: Vec::new(), last: Instant::now(), file: None }
    }

    /// takes in what the device is handed now, for the file at `file`. with no device, what was shown falls away.
    /// the spectrum is worked out only while it is `shown`: a video's small meters on the bar need none of it.
    pub fn update(&mut self, scope: Option<&Scope>, file: &str, shown: bool) {
        if self.file.as_deref() != Some(file) {
            self.meters.reset();
            self.file = Some(file.to_string());
        }
        // a long gap (the window asleep) is not a fall of seconds in one step
        let dt = std::mem::replace(&mut self.last, Instant::now()).elapsed().as_secs_f32().min(0.25);
        match scope.filter(|scope| scope.channels > 0 && scope.rate > 0) {
            Some(scope) => {
                let channels = scope.channels as usize;
                scope.latest(sound::SIZE, &mut self.samples);
                // the meters read what was handed over since the last look, and never less than a hundredth of a second
                let frames = ((dt * scope.rate as f32) as usize).clamp(scope.rate as usize / 100, sound::SIZE);
                self.meters.update(&self.samples[self.samples.len() - frames * channels..], channels, dt);
                if shown {
                    let bands = self.spectrum.bands(&self.samples, channels, scope.rate);
                    self.bars.update(&bands, dt);
                } else {
                    self.bars.update(&[FLOOR; 31], dt);
                }
            }
            None => {
                let channels = self.meters.levels.len().max(2);
                self.meters.update(&[], channels, dt);
                self.bars.update(&[FLOOR; 31], dt);
            }
        }
    }

    pub fn now(&self) -> Now<'_> {
        Now { bands: &self.bars.bands, meters: &self.meters.levels, clipped: &self.meters.clipped }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a video's small meters on the bar need no spectrum: it is worked out only while it is on screen
    #[test]
    fn the_spectrum_is_worked_out_only_while_it_is_shown() {
        let scope = Scope::new(48_000, 1);
        let tone: Vec<f32> = (0..sound::SIZE).map(|i| (i as f32 * 1000.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5).collect();
        scope.write(&tone);
        let mut listen = Listen::new();
        listen.update(Some(&scope), "a.mov", false);
        assert!(listen.now().meters[0].now > -12.0, "the meters read it either way: {:?}", listen.now().meters[0].now);
        assert!(listen.now().bands.iter().all(|band| band.now == FLOOR), "a spectrum nobody sees was worked out");
        listen.update(Some(&scope), "a.mov", true);
        assert!(listen.now().bands.iter().any(|band| band.now > FLOOR));
    }

    #[test]
    fn with_no_device_what_is_shown_falls_away() {
        let mut listen = Listen::new();
        listen.update(None, "a.wav", true);
        assert_eq!(listen.now().meters.len(), 2);
        assert!(!crate::ui::settling(&listen.now()));
    }

    #[test]
    fn a_waveform_is_never_read_on_a_network_volume() {
        let (wake, _) = mpsc::channel();
        let network = if cfg!(windows) { r"\\nas\share\mix.wav" } else { "relative/mix.wav" };
        assert!(matches!(&Waveform::start(network, &wake), Waveform::Not(why) if why.contains("network")));
    }

    #[test]
    fn a_clip_in_any_lane_marks_its_column() {
        let stop = AtomicBool::new(false);
        let dir = std::env::temp_dir().join(format!("eyepiece-listen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clip.wav");
        // a second of silence on the left, with a full-scale run in its middle on the right
        let rate = 8000u32;
        let mut data = Vec::new();
        for n in 0..rate {
            let right: i16 = if (3900..4100).contains(&n) { i16::MAX } else { 0 };
            data.extend_from_slice(&0i16.to_le_bytes());
            data.extend_from_slice(&right.to_le_bytes());
        }
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        std::fs::write(&file, &wav).unwrap();
        let peaks = sound::read(file.to_str().unwrap(), &stop, |_| {}).unwrap().unwrap();
        std::fs::remove_file(&file).unwrap();
        let _ = std::fs::remove_dir(&dir);
        let wave = Waveform::ready(&peaks);
        let Waveform::Ready { lanes, clipped, length, rate: read_at, .. } = &wave else { panic!() };
        assert_eq!((lanes.len(), *length, *read_at), (2, 8000, 8000));
        let marked: Vec<usize> = clipped.iter().enumerate().filter(|(_, &c)| c).map(|(i, _)| i).collect();
        assert!(!marked.is_empty() && marked.iter().all(|&i| (1960..=2100).contains(&i)), "{marked:?}");
    }
}
