//! a clip's sound: decoded on its own thread, played on the system's default output, and the clock while a clip with
//! sound plays (the design: "clips with sound: audio is the clock"). the player loops by playing again from the
//! start; nothing here loops.

pub(crate) mod decode;
mod out;
mod ring;
mod scope;
mod speed;

use crate::media::source::guarded;
pub(crate) use decode::Decoder;
pub use scope::Scope;
use out::{Feed, Line, Output, Shared};
use speed::Speed;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// how long the decode thread rests when the device has all the sound it can hold
const REST: Duration = Duration::from_millis(5);
/// how long the picture waits for a play's first sound to reach the speaker
const START_WITHIN: Duration = Duration::from_millis(250);

pub struct Info {
    /// ffmpeg's name for the codec
    pub codec: String,
    /// what the stream says of itself: the channels and rate it is stored at
    pub channels: u16,
    pub sample_rate: u32,
}

/// the player's one way out to the system's default output: every clip's sound goes through it, one clip at a time.
/// it is made and kept on the thread that draws, since the device's stream does not move between threads.
pub struct Speaker {
    shared: Arc<Shared>,
    /// None until sound is first wanted, when there is no device, or when it would not open
    output: Option<Output>,
    volume: f32,
    muted: bool,
}

impl Speaker {
    pub fn new() -> Speaker {
        Speaker { shared: Arc::new(Shared::new()), output: None, volume: 1.0, muted: false }
    }

    /// the line to the device, which is opened when first asked for (that took about 40 ms) and again when it was
    /// lost. None when there is no device or it will not open: that is no fault, and a clip then plays without
    /// sound, on the display's clock.
    pub fn line(&mut self) -> Option<Line> {
        if self.output.as_ref().is_none_or(|o| o.lost()) {
            self.output = Output::open(self.shared.clone());
        }
        self.output.as_ref().map(|o| o.line(&self.shared))
    }

    /// what the device is being handed now, for the meters and the spectrum. None until the device is opened, and
    /// once it is lost, when what the scope holds is stale.
    pub fn scope(&self) -> Option<&Scope> {
        self.output.as_ref().filter(|o| !o.lost()).map(|o| &*o.scope)
    }

    /// 0 to 1
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.shared.set_gain(if self.muted { 0.0 } else { self.volume });
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.shared.set_gain(if self.muted { 0.0 } else { self.volume });
    }
}

/// one clip's sound: its decoder, on a thread of its own. it touches no device until it plays, so it is opened
/// wherever its clip is.
pub struct Audio {
    /// to the decode thread: the next play, or None to stop
    commands: Option<Sender<Option<Play>>>,
    worker: Option<std::thread::JoinHandle<()>>,
    /// None while paused or silent
    playing: Option<Playing>,
}

/// what is playing: its feed, the line it goes out on, the second it started from, its speed, and when it was asked
/// for
struct Playing {
    feed: Arc<Feed>,
    line: Line,
    start: f64,
    speed: f64,
    round: Option<(f64, f64)>,
    asked: Instant,
}

/// one play, for the decode thread.
struct Play {
    feed: Arc<Feed>,
    seconds: f64,
    speed: f64,
    rate: u32,
    channels: u16,
    /// for a clip that loops: where what it goes round starts (the clip, or its trim) and how long that is, in
    /// seconds. its sound then goes round with it: cut at that length, or made up to it with silence, and begun
    /// again from that start, for as long as the play lasts
    round: Option<(f64, f64)>,
}

impl Audio {
    /// None when the file has no audio stream.
    pub fn open(path: &str) -> Result<Option<Audio>, String> {
        let Some((decoder, _)) = Decoder::open(path)? else { return Ok(None) };
        let (commands, theirs) = mpsc::channel();
        let worker = std::thread::Builder::new().name("sound".into()).spawn(move || work(decoder, theirs)).map_err(|e| e.to_string())?;
        Ok(Some(Audio { commands: Some(commands), worker: Some(worker), playing: None }))
    }

    /// starts, or restarts, playing from `seconds` into the clip at `speed` (1.0 is normal), out of `speaker`, where
    /// it takes the place of whatever was sounding. `round` is where the clip, or its trim, starts and how long it is
    /// when the clip loops: the sound then goes round with it, without a new start at the seam. pitch is kept from
    /// 0.5 to 2; outside that the sound is silent, as the design says.
    pub fn play(&mut self, speaker: &mut Speaker, seconds: f64, speed: f64, round: Option<(f64, f64)>) {
        let Some(line) = speaker.line().filter(|_| speed::WITH_SOUND.contains(&speed)) else { return self.pause() };
        let feed = Arc::new(Feed::new(line.rate, line.channels));
        self.send(Some(Play { feed: feed.clone(), seconds, speed, rate: line.rate, channels: line.channels, round }));
        line.shared.set_feed(Some(feed.clone()));
        self.playing = Some(Playing { feed, line, start: seconds, speed, round, asked: Instant::now() });
    }

    pub fn pause(&mut self) {
        self.send(None);
        // only its own sound is taken off the speaker: another clip's may be on it by now
        if let Some(was) = self.playing.take() {
            was.line.shared.clear_feed(&was.feed);
        }
    }

    /// where the sound is now, in seconds of the clip, from the device's own count of samples played.
    /// this is the clock when a clip has sound. None while paused or silent.
    pub fn position(&self) -> Option<f64> {
        let now = self.playing.as_ref().filter(|p| !p.line.lost())?;
        Some(place(now.start, now.feed.heard(Instant::now(), now.line.rate), now.line.rate, now.speed, now.round))
    }

    /// a play was asked for and none of it has reached the speaker yet. the picture waits for it, so the two start
    /// together; a device that never starts holds it no longer than `START_WITHIN`.
    pub fn starting(&self) -> bool {
        self.playing.as_ref().is_some_and(|p| p.asked.elapsed() < START_WITHIN && !p.line.lost() && p.feed.heard(Instant::now(), p.line.rate) == 0)
    }

    fn send(&self, play: Option<Play>) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(play);
        }
    }
}

impl Drop for Audio {
    /// takes its sound off the speaker, stops the decode thread and waits for it, so the file is closed when this
    /// returns.
    fn drop(&mut self) {
        self.pause();
        self.commands.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// where the sound is in the clip after `heard` frames, in seconds: within its round, for a play that goes round.
fn place(start: f64, heard: u64, rate: u32, speed: f64, round: Option<(f64, f64)>) -> f64 {
    let at = clip_seconds(start, heard, rate, speed);
    round.filter(|(_, round)| *round > 0.0).map_or(at, |(from, round)| from + (at - from).rem_euclid(round))
}

/// seconds into the clip after `heard` frames at the device's `rate`, played from `start` at `speed`.
fn clip_seconds(start: f64, heard: u64, rate: u32, speed: f64) -> f64 {
    start + heard as f64 / rate as f64 * speed
}

/// the decode thread: one play at a time, decoded ahead of the device as far as its ring allows.
fn work(mut decoder: Decoder, commands: Receiver<Option<Play>>) {
    let mut job: Option<Job> = None;
    loop {
        // with nothing to do, wait for a command; with the ring full, rest a little; otherwise only look
        let command = match &job {
            None => commands.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(j) => commands.recv_timeout(if j.waiting() { REST } else { Duration::ZERO }),
        };
        match command {
            Ok(play) => job = play.and_then(|p| Job::start(&mut decoder, p)),
            Err(RecvTimeoutError::Timeout) => {
                if job.as_mut().is_some_and(|j| !j.step(&mut decoder)) {
                    job = None;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

impl Play {
    /// the frame of the play's sound at which it comes to the end of what it goes round, from `start` for `round`
    /// seconds, for the `n`th time (the first is none). each is counted from the play's start: counted round by
    /// round, the part of a frame each round's length is rounded by would add up, and the sound leave its clock.
    fn seam(&self, (start, round): (f64, f64), n: u64) -> u64 {
        (((start + round - self.seconds).max(0.0) + n as f64 * round) / self.speed * self.rate as f64).round() as u64
    }
}

/// one play, on the decode thread.
struct Job {
    feed: Arc<Feed>,
    speed: Speed,
    /// decoded, and not yet all in the ring
    chunk: Vec<f32>,
    sent: usize,
    /// the play, for starting its sound again; and, for one that goes round, how many times it has come round and
    /// how many frames of the round it is in are still to be made
    play: Play,
    rounds: u64,
    left: u64,
}

impl Job {
    /// None when the sound cannot start: the feed is then over, and the clock runs on in silence.
    fn start(decoder: &mut Decoder, play: Play) -> Option<Job> {
        match guarded(|| Speed::start(decoder, play.seconds, play.speed, play.rate, play.channels)) {
            Ok(speed) => {
                let left = play.round.map_or(0, |round| play.seam(round, 0));
                Some(Job { feed: play.feed.clone(), speed, chunk: Vec::new(), sent: 0, play, rounds: 0, left })
            }
            Err(_) => {
                play.feed.end();
                None
            }
        }
    }

    /// the ring had no room for all of the last chunk.
    fn waiting(&self) -> bool {
        self.sent < self.chunk.len()
    }

    /// decodes the next chunk once the last is all in the ring, and puts in what fits. false when the sound is over.
    fn step(&mut self, decoder: &mut Decoder) -> bool {
        if !self.waiting() {
            self.chunk.clear();
            self.sent = 0;
            // the end of the sound and a fault in it end it the same way: the clock runs on in silence
            let more = guarded(|| self.speed.next(decoder, &mut self.chunk)).unwrap_or(false);
            let Some(round) = self.play.round else {
                if !more {
                    self.feed.end();
                    return false;
                }
                self.sent += self.feed.ring.push(&self.chunk[self.sent..]);
                return true;
            };
            // a play that goes round: each round is exactly as long as the clip, or its trim, so the sound's clock
            // and the picture's stay together round after round. sound that ends before the round does is made up
            // with silence, and sound past the round's end is left out
            let channels = self.play.channels as usize;
            if !more && self.chunk.is_empty() {
                self.chunk.resize((self.left.min(4_096) as usize) * channels, 0.0);
            }
            let made = (self.chunk.len() / channels) as u64;
            self.chunk.truncate((made.min(self.left) as usize) * channels);
            self.left -= made.min(self.left);
            if self.left == 0 {
                match guarded(|| Speed::start(decoder, round.0, self.play.speed, self.play.rate, self.play.channels)) {
                    Ok(speed) => {
                        self.rounds += 1;
                        (self.speed, self.left) = (speed, self.play.seam(round, self.rounds) - self.play.seam(round, self.rounds - 1));
                    }
                    // the sound will not start again: it ends here, and the clock runs on in silence
                    Err(_) => self.play.round = None,
                }
            }
        }
        self.sent += self.feed.ring.push(&self.chunk[self.sent..]);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(name: &str) -> String {
        format!("{}/tests/media/{name}", env!("CARGO_MANIFEST_DIR"))
    }

    /// all of a clip's sound from `seconds` at `speed`, as interleaved float at `rate` and `channels`.
    fn sound(name: &str, seconds: f64, speed: f64, rate: u32, channels: u16) -> (Vec<f32>, Info) {
        let (mut decoder, info) = Decoder::open(&media(name)).unwrap().expect("a sound stream");
        let mut speed = Speed::start(&mut decoder, seconds, speed, rate, channels).unwrap();
        let mut out = Vec::new();
        while speed.next(&mut decoder, &mut out).unwrap() {}
        (out, info)
    }

    /// one channel of the middle half of the sound, away from any fade at either end.
    fn middle(samples: &[f32], channel: usize, channels: usize) -> Vec<f32> {
        let one: Vec<f32> = samples.iter().skip(channel).step_by(channels).copied().collect();
        one[one.len() / 4..one.len() * 3 / 4].to_vec()
    }

    /// a tone's frequency, from how often it crosses zero. a crossing counts only from beyond a quarter of the peak on
    /// one side to beyond it on the other, so noise around zero adds none.
    fn frequency(one: &[f32], rate: u32) -> f64 {
        let edge = one.iter().fold(0.0f32, |m, s| m.max(s.abs())) / 4.0;
        let (mut side, mut crossings) = (0.0f32, 0);
        for s in one.iter().filter(|s| s.abs() > edge) {
            if s.signum() != side {
                crossings += (side != 0.0) as usize;
                side = s.signum();
            }
        }
        crossings as f64 / 2.0 / (one.len() as f64 / rate as f64)
    }

    fn loudness(one: &[f32]) -> f32 {
        (one.iter().map(|s| s * s).sum::<f32>() / one.len() as f32).sqrt()
    }

    fn near(value: f64, want: f64, within: f64) -> bool {
        (value - want).abs() <= within
    }

    #[test]
    fn stereo_aac_decodes_to_its_length_with_each_side_its_own_tone() {
        let (out, info) = sound("tone48_stereo.mov", 0.0, 1.0, 48_000, 2);
        assert_eq!((info.codec.as_str(), info.channels, info.sample_rate), ("aac", 2, 48_000));
        // 1 s. the file's edit list trims aac's priming and padding, so the count is exact
        assert_eq!(out.len() / 2, 48_000);
        let (left, right) = (middle(&out, 0, 2), middle(&out, 1, 2));
        assert!(loudness(&left) > 0.3, "{}", loudness(&left));
        assert!(near(frequency(&left, 48_000), 440.0, 4.0), "{}", frequency(&left, 48_000));
        assert!(near(frequency(&right, 48_000), 660.0, 6.0), "{}", frequency(&right, 48_000));
    }

    #[test]
    fn mono_pcm_is_resampled_to_the_device_rate_on_both_sides() {
        let (out, info) = sound("tone44_mono.mov", 0.0, 1.0, 48_000, 2);
        assert_eq!((info.codec.as_str(), info.channels, info.sample_rate), ("pcm_u8", 1, 44_100));
        // 44 100 frames in, 1 s at 48 kHz out, give or take the resampler's filter
        assert!((out.len() as i64 / 2 - 48_000).abs() <= 32, "{}", out.len() / 2);
        let (left, right) = (middle(&out, 0, 2), middle(&out, 1, 2));
        assert_eq!(left, right);
        assert!(loudness(&left) > 0.03, "{}", loudness(&left));
        assert!(near(frequency(&left, 48_000), 440.0, 4.0), "{}", frequency(&left, 48_000));
    }

    #[test]
    fn a_seek_lands_on_the_sample() {
        let (all, _) = sound("tone48_stereo.mov", 0.0, 1.0, 48_000, 2);
        let (half, _) = sound("tone48_stereo.mov", 0.5, 1.0, 48_000, 2);
        assert_eq!(half.len(), all.len() - 24_000 * 2);
        // against the sound decoded from the start: on the sample it is far closer than a frame either way. not
        // equal, since aac does not decode bit for bit the same after a seek
        let off = |from: usize| half.iter().zip(&all[from * 2..]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(off(24_000) < 0.01 && off(23_999) > 0.02 && off(24_001) > 0.02, "{} {} {}", off(23_999), off(24_000), off(24_001));
    }

    /// mkv's index lists none of its sound. its start is found from its first packet, so the priming stored before 0
    /// is decoded and dropped as in the mov, and the sound is the mov's own; without that, the first 1024 samples were
    /// lost. a seek lands within the half a millisecond that mkv's clock rounds to.
    #[test]
    fn sound_in_mkv_is_the_same_as_in_mov() {
        let (mov, _) = sound("tone48_stereo.mov", 0.0, 1.0, 48_000, 2);
        let (mkv, info) = sound("tone48_stereo.mkv", 0.0, 1.0, 48_000, 2);
        assert_eq!((info.codec.as_str(), mkv.len()), ("aac", mov.len()));
        assert!(mkv.iter().zip(&mov).all(|(a, b)| (a - b).abs() < 0.01));
        let (half, _) = sound("tone48_stereo.mkv", 0.5, 1.0, 48_000, 2);
        let off = |from: usize| half.iter().zip(&mov[from * 2..]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        let landed = (24_000 - 24..=24_000 + 24).min_by(|&a, &b| off(a).total_cmp(&off(b))).unwrap();
        assert!(off(landed) < 0.01, "{}", off(landed));
    }

    #[test]
    fn pitch_is_kept_from_half_to_double_speed() {
        for speed in [0.5, 2.0] {
            let (out, _) = sound("tone48_stereo.mov", 0.0, speed, 48_000, 2);
            // the length follows the speed exactly
            assert_eq!(out.len() / 2, (48_000.0 / speed) as usize, "at {speed}");
            // and the tones stay where they were: played faster or slower without the stretcher, they would move
            // by the same factor
            let (left, right) = (middle(&out, 0, 2), middle(&out, 1, 2));
            assert!(loudness(&left) > 0.2, "at {speed}: {}", loudness(&left));
            assert!(near(frequency(&left, 48_000), 440.0, 9.0), "at {speed}: {}", frequency(&left, 48_000));
            assert!(near(frequency(&right, 48_000), 660.0, 13.0), "at {speed}: {}", frequency(&right, 48_000));
        }
    }

    #[test]
    fn the_decode_thread_fills_the_newest_play_and_marks_the_end_of_its_sound() {
        let (decoder, _) = Decoder::open(&media("tone48_stereo.mov")).unwrap().expect("a sound stream");
        let (commands, theirs) = mpsc::channel();
        let worker = std::thread::spawn(move || work(decoder, theirs));
        let play = |seconds| {
            let feed = Arc::new(Feed::new(48_000, 2));
            commands.send(Some(Play { feed: feed.clone(), seconds, speed: 1.0, rate: 48_000, channels: 2, round: None })).unwrap();
            feed
        };
        // what a feed gives until its end is marked, in frames, read as the device reads it
        let drain = |feed: &Feed| {
            let (mut frames, mut out, deadline) = (0, [0.0; 960], Instant::now() + Duration::from_secs(10));
            loop {
                let ended = feed.ended.load(std::sync::atomic::Ordering::Acquire);
                let n = feed.ring.pop(&mut out);
                frames += n / 2;
                if ended && n < out.len() {
                    return frames;
                }
                assert!(Instant::now() < deadline, "the sound never ended");
                if n == 0 {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        };
        assert_eq!(drain(&play(0.0)), 48_000);

        // a second play takes over from a first that is part way through
        let first = play(0.0);
        let (mut from_first, mut rest) = (0, vec![0.0; 96_000]);
        while from_first < 4_800 {
            from_first += first.ring.pop(&mut rest[..960]) / 2;
        }
        assert_eq!(drain(&play(0.5)), 24_000);
        std::thread::sleep(Duration::from_millis(20));
        from_first += first.ring.pop(&mut rest) / 2;
        assert!(from_first < 48_000, "{from_first}");
        assert_eq!(first.ring.pop(&mut rest), 0);
        assert!(!first.ended.load(std::sync::atomic::Ordering::Acquire));

        commands.send(None).unwrap();
        drop(commands);
        worker.join().unwrap();
    }

    /// a second and a half of round for a clip with one second of tone: a second of tone, half a second of silence,
    /// and the tone again, for as long as it is read. the sound never ends.
    #[test]
    fn the_sound_of_a_clip_that_loops_goes_round_at_the_clips_length() {
        let (decoder, _) = Decoder::open(&media("tone48_stereo.mov")).unwrap().expect("a sound stream");
        let (commands, theirs) = mpsc::channel();
        let worker = std::thread::spawn(move || work(decoder, theirs));
        let feed = Arc::new(Feed::new(48_000, 2));
        commands.send(Some(Play { feed: feed.clone(), seconds: 0.0, speed: 1.0, rate: 48_000, channels: 2, round: Some((0.0, 1.5)) })).unwrap();
        // two rounds and a half, left channel
        let (mut left, mut out, deadline) = (Vec::new(), [0.0f32; 960], Instant::now() + Duration::from_secs(10));
        while left.len() < 180_000 {
            assert!(!feed.ended.load(std::sync::atomic::Ordering::Acquire) && Instant::now() < deadline, "the sound ended after {} frames", left.len());
            let n = feed.ring.pop(&mut out);
            left.extend(out[..n].iter().step_by(2));
            if n == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let loud = |frames: std::ops::Range<usize>| loudness(&left[frames]);
        // the tone, the silence that makes the round up, the tone again from the round's start, and silence again
        assert!(loud(4_800..43_200) > 0.2, "the first round's tone: {}", loud(4_800..43_200));
        assert!(loud(52_800..67_200) < 0.001, "the silence to the round's end: {}", loud(52_800..67_200));
        assert!(loud(76_800..115_200) > 0.2, "the second round's tone: {}", loud(76_800..115_200));
        assert!(loud(124_800..139_200) < 0.001, "the second round's silence: {}", loud(124_800..139_200));
        commands.send(None).unwrap();
        drop(commands);
        worker.join().unwrap();
    }

    /// a trim's sound goes round from the trim's start, not the clip's: a round from three quarters of a second into
    /// a clip with one second of tone, half a second long, is a quarter of a second of tone and a quarter of
    /// silence, over and over. begun again from the clip's start, its second round would be all tone.
    #[test]
    fn the_sound_of_a_trim_goes_round_from_the_trims_start() {
        let (decoder, _) = Decoder::open(&media("tone48_stereo.mov")).unwrap().expect("a sound stream");
        let (commands, theirs) = mpsc::channel();
        let worker = std::thread::spawn(move || work(decoder, theirs));
        let feed = Arc::new(Feed::new(48_000, 2));
        commands.send(Some(Play { feed: feed.clone(), seconds: 0.75, speed: 1.0, rate: 48_000, channels: 2, round: Some((0.75, 0.5)) })).unwrap();
        let (mut left, mut out, deadline) = (Vec::new(), [0.0f32; 960], Instant::now() + Duration::from_secs(10));
        while left.len() < 48_000 {
            assert!(!feed.ended.load(std::sync::atomic::Ordering::Acquire) && Instant::now() < deadline, "the sound ended after {} frames", left.len());
            let n = feed.ring.pop(&mut out);
            left.extend(out[..n].iter().step_by(2));
            if n == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let loud = |frames: std::ops::Range<usize>| loudness(&left[frames]);
        assert!(loud(2_400..9_600) > 0.2, "the first round's tone: {}", loud(2_400..9_600));
        assert!(loud(14_400..21_600) < 0.001, "the silence to the round's end: {}", loud(14_400..21_600));
        assert!(loud(26_400..33_600) > 0.2, "the second round's tone: {}", loud(26_400..33_600));
        assert!(loud(38_400..45_600) < 0.001, "the second round's silence: {}", loud(38_400..45_600));
        commands.send(None).unwrap();
        drop(commands);
        worker.join().unwrap();
    }

    /// a round of 48,000.48 frames: counted one at a time each would be 48,000, and a hundred of them 48 frames
    /// short of where the clock, which counts in seconds, comes round.
    #[test]
    fn the_seams_of_a_sound_that_goes_round_stay_with_its_clock() {
        let round = (0.0, 1.00001);
        let play = Play { feed: Arc::new(Feed::new(48_000, 2)), seconds: 0.25, speed: 1.0, rate: 48_000, channels: 2, round: Some(round) };
        assert_eq!((play.seam(round, 0), play.seam(round, 1), play.seam(round, 100)), (36_000, 84_001, 4_836_048));
        // at the hundredth seam the clock is within a frame of the clip's start, or of its end
        let at = place(0.25, play.seam(round, 100), 48_000, 1.0, Some(round));
        assert!(at.min(round.1 - at) < 1.0 / 48_000.0, "{at}");
        // at half speed a round takes twice the frames
        let slow = Play { speed: 0.5, seconds: 0.0, ..play };
        assert_eq!(slow.seam(round, 0), 96_001);
        // a trim from a quarter of a second in to three quarters, played from half a second in: its end comes a
        // quarter of a second on, and every half second after
        let trim = (0.25, 0.5);
        let play = Play { seconds: 0.5, speed: 1.0, round: Some(trim), ..slow };
        assert_eq!((play.seam(trim, 0), play.seam(trim, 1)), (12_000, 36_000));
    }

    #[test]
    fn the_clock_goes_round_with_the_clip() {
        // three quarters of a second in, a second later, in a clip of a second and a half: a quarter in again
        assert_eq!(place(0.75, 48_000, 48_000, 1.0, Some((0.0, 1.5))), 0.25);
        assert_eq!(place(0.75, 48_000, 48_000, 1.0, None), 1.75);
        // and round a trim from a quarter of a second in to three quarters: from its end to its start
        assert_eq!(place(0.5, 12_000, 48_000, 1.0, Some((0.25, 0.5))), 0.25);
        assert_eq!(place(0.5, 24_000, 48_000, 1.0, Some((0.25, 0.5))), 0.5);
    }

    #[test]
    fn the_clock_runs_at_the_speed() {
        assert_eq!(clip_seconds(1.0, 48_000, 48_000, 1.0), 2.0);
        assert_eq!(clip_seconds(1.0, 48_000, 48_000, 0.5), 1.5);
        assert_eq!(clip_seconds(1.0, 48_000, 48_000, 2.0), 3.0);
        assert_eq!(clip_seconds(0.0, 22_050, 44_100, 2.0), 1.0);
    }

    #[test]
    fn a_clip_without_sound_has_none() {
        assert!(Audio::open(&media("h264_64.mp4")).unwrap().is_none());
    }
}
