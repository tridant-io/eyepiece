//! a sound file's waveform: each channel's lowest and highest sample in each block of its frames, read once through
//! the whole file at its own rate and channels, and where it clips. small enough to keep in the cache.

use super::{db, CLIP};
use crate::audio::Decoder;
use crate::media::source::guarded;
use std::sync::atomic::{AtomicBool, Ordering};

/// blocks kept before each pair of them is merged into one: a file of any length has between half this and this many
const MOST: usize = 16_384;
/// clipped runs listed: a loud master clips thousands of times, and the blocks show the rest
const RUNS: usize = 1000;
const MAGIC: [u8; 8] = *b"EYEPPEAK";
const VERSION: u32 = 1;
/// magic, version, rate, channels, length, block, blocks, runs, more
const HEAD: usize = 48;
// far more than any sound file has, so a blob that says more is damaged or not ours
const MAX_CHANNELS: usize = 64;

#[derive(Debug, PartialEq)]
pub struct Peaks {
    /// the file's own rate: the waveform is of its samples, not the device's
    pub rate: u32,
    /// frames: samples of each channel
    pub length: u64,
    /// frames in each block; the last block may hold fewer
    block: u64,
    /// each channel's lowest and highest sample in each block
    blocks: Vec<Vec<(f32, f32)>>,
    /// where a sample of any channel clips (`CLIP`), as runs of frames: the first, and the one after the last.
    /// at most `RUNS` of them, the first in the file
    pub clips: Vec<(u64, u64)>,
    /// it clips in more runs than are listed
    pub more_clips: bool,
}

/// the peaks of `path`'s first sound, read whole. `progress` hears how far through the file it is, 0 to 1, after
/// each piece decoded. None when the file has no sound, or when `stop` is set, which is looked at after each piece.
pub fn read(path: &str, stop: &AtomicBool, mut progress: impl FnMut(f32)) -> Result<Option<Peaks>, String> {
    let Some((mut decoder, info)) = guarded(|| Decoder::open(path))? else { return Ok(None) };
    if info.channels == 0 || info.sample_rate == 0 {
        return Err(format!("{path}: its sound does not say its rate or channels"));
    }
    guarded(|| decoder.seek(0.0, info.sample_rate, info.channels))?;
    let mut peaks = Peaks { rate: info.sample_rate, length: 0, block: 1, blocks: vec![Vec::new(); info.channels as usize], clips: Vec::new(), more_clips: false };
    let mut piece = Vec::new();
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        piece.clear();
        let more = guarded(|| decoder.next(&mut piece))?;
        peaks.add(&piece);
        progress(decoder.progress());
        if !more {
            return Ok(Some(peaks));
        }
    }
}

impl Peaks {
    pub fn channels(&self) -> usize {
        self.blocks.len()
    }

    /// each channel's highest sample, in dBFS
    pub fn peak(&self) -> Vec<f32> {
        self.blocks.iter().map(|blocks| db(blocks.iter().fold(0.0f32, |m, &(lo, hi)| m.max(lo.abs()).max(hi.abs())))).collect()
    }

    /// the waveform drawn `n` columns wide: for each channel, each column's lowest and highest sample. a column
    /// covers its share of the frames; a silent file, or one with none, is all (0, 0).
    pub fn columns(&self, n: usize) -> Vec<Vec<(f32, f32)>> {
        let count = self.blocks.first().map_or(0, Vec::len) as u64;
        // in 128 bits: a length read back from the cache may be near 64 bits' worth, and times the columns pass it
        let (n, length) = (n as u128, self.length as u128);
        self.blocks
            .iter()
            .map(|blocks| {
                (0..n)
                    .map(|i| {
                        if count == 0 {
                            return (0.0, 0.0);
                        }
                        // the column's frames, then the blocks they lie in, at least one
                        let (from, to) = ((i * length / n) as u64, ((i + 1) * length / n) as u64);
                        let first = (from / self.block).min(count - 1);
                        let last = to.div_ceil(self.block).clamp(first + 1, count);
                        blocks[first as usize..last as usize].iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &(a, b)| (lo.min(a), hi.max(b)))
                    })
                    .collect()
            })
            .collect()
    }

    /// takes in the next frames, interleaved.
    fn add(&mut self, samples: &[f32]) {
        let channels = self.blocks.len();
        for frame in samples.chunks_exact(channels) {
            if self.length.is_multiple_of(self.block) {
                // all full: each pair becomes one block twice as long, and the next block starts after them
                if self.blocks[0].len() == MOST {
                    for blocks in &mut self.blocks {
                        *blocks = blocks.chunks(2).map(|p| p.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &(a, b)| (lo.min(a), hi.max(b)))).collect();
                    }
                    self.block *= 2;
                }
                self.blocks.iter_mut().for_each(|b| b.push((f32::INFINITY, f32::NEG_INFINITY)));
            }
            let mut clipped = false;
            for (blocks, &s) in self.blocks.iter_mut().zip(frame) {
                // a float file can hold what is not a number, which no block could be drawn from
                let s = if s.is_finite() { s } else { 0.0 };
                let last = blocks.last_mut().unwrap();
                *last = (last.0.min(s), last.1.max(s));
                clipped |= s.abs() >= CLIP;
            }
            if clipped {
                if let Some(run) = self.clips.last_mut().filter(|run| run.1 == self.length) {
                    run.1 += 1;
                } else if self.clips.len() < RUNS {
                    self.clips.push((self.length, self.length + 1));
                } else {
                    self.more_clips = true;
                }
            }
            self.length += 1;
        }
    }

    /// the peaks as bytes for the cache: a head, the clipped runs, then each channel's blocks. little endian.
    pub fn to_bytes(&self) -> Vec<u8> {
        let count = self.blocks.first().map_or(0, Vec::len) as u32;
        let head: [&[u8]; 9] = [
            &MAGIC,
            &VERSION.to_le_bytes(),
            &self.rate.to_le_bytes(),
            &(self.channels() as u32).to_le_bytes(),
            &self.length.to_le_bytes(),
            &self.block.to_le_bytes(),
            &count.to_le_bytes(),
            &(self.clips.len() as u32).to_le_bytes(),
            &(self.more_clips as u32).to_le_bytes(),
        ];
        let mut out = head.concat();
        for &(from, to) in &self.clips {
            out.extend_from_slice(&from.to_le_bytes());
            out.extend_from_slice(&to.to_le_bytes());
        }
        for &(lo, hi) in self.blocks.iter().flatten() {
            out.extend_from_slice(&lo.to_le_bytes());
            out.extend_from_slice(&hi.to_le_bytes());
        }
        out
    }

    /// peaks from `to_bytes`. every count is checked against the limits and the length before anything is
    /// allocated from it: anything off is none.
    pub fn from_bytes(bytes: &[u8]) -> Option<Peaks> {
        let head = bytes.get(..HEAD)?;
        let u32_at = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().unwrap());
        let u64_at = |at: usize| u64::from_le_bytes(head[at..at + 8].try_into().unwrap());
        let (rate, channels, length, block, count, runs, more) = (u32_at(12), u32_at(16) as usize, u64_at(20), u64_at(28), u32_at(36) as usize, u32_at(40) as usize, u32_at(44));
        let fits = head[..8] == MAGIC && u32_at(8) == VERSION && rate > 0 && (1..=MAX_CHANNELS).contains(&channels) && block.is_power_of_two() && count <= MOST && runs <= RUNS && more <= 1;
        // as many blocks as the frames fill, and the bytes exactly as long as the counts say
        if !fits || length.div_ceil(block) != count as u64 || bytes.len() != HEAD + 16 * runs + 8 * channels * count {
            return None;
        }
        let (clips, blocks) = bytes[HEAD..].as_chunks::<8>().0.split_at(2 * runs);
        let clips = clips.as_chunks::<2>().0.iter().map(|[a, b]| (u64::from_le_bytes(*a), u64::from_le_bytes(*b))).collect();
        let pair = |w: &[u8; 8]| (f32::from_le_bytes(w[..4].try_into().unwrap()), f32::from_le_bytes(w[4..].try_into().unwrap()));
        let blocks = (0..channels).map(|c| blocks[c * count..(c + 1) * count].iter().map(pair).collect()).collect();
        Some(Peaks { rate, length, block, blocks, clips, more_clips: more == 1 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::testfile::TestFile;
    use crate::sound::FLOOR;

    fn sine(frames: usize, rate: u32, hz: f32, amplitude: f32) -> impl Iterator<Item = f32> {
        (0..frames).map(move |n| amplitude * (std::f32::consts::TAU * hz * n as f32 / rate as f32).sin())
    }

    fn peaks_of(wav: &TestFile) -> Peaks {
        read(wav.path(), &AtomicBool::new(false), |_| {}).unwrap().expect("sound")
    }

    #[test]
    fn a_files_peaks_have_its_exact_length_rate_and_channels() {
        // stereo 16-bit: left at half scale, right at a quarter
        let left: Vec<f32> = sine(100_003, 44_100, 440.0, 0.5).collect();
        let right: Vec<f32> = sine(100_003, 44_100, 660.0, 0.25).collect();
        let samples: Vec<f32> = left.iter().zip(&right).flat_map(|(l, r)| [*l, *r]).collect();
        let wav = TestFile::wav("exact", 44_100, 2, false, &samples);
        let (mut last, stop) = (0.0, AtomicBool::new(false));
        let peaks = read(wav.path(), &stop, |p| last = p).unwrap().unwrap();
        assert_eq!((peaks.length, peaks.rate, peaks.channels()), (100_003, 44_100, 2));
        assert!(last > 0.99, "{last}");
        let peak = peaks.peak();
        assert!((peak[0] + 6.02).abs() < 0.01 && (peak[1] + 12.04).abs() < 0.01, "{peak:?}");
        assert!(peaks.clips.is_empty() && !peaks.more_clips);
        // the blocks were merged as the file went on, and stayed within their bounds
        let count = peaks.blocks[0].len();
        assert!((MOST / 2..=MOST).contains(&count) && peaks.length.div_ceil(peaks.block) == count as u64, "{count} of {}", peaks.block);
        let columns = peaks.columns(100);
        assert!(columns[0].iter().all(|&(lo, hi)| lo >= -0.5 && hi <= 0.5 && hi > 0.45 && lo < -0.45));
    }

    #[test]
    fn a_full_scale_square_lists_where_it_clips() {
        // silence, a burst of full-scale square, silence, a few frames at full scale, silence
        let mut samples = vec![0.0; 1000];
        samples.extend((0..500).map(|i| if i / 10 % 2 == 0 { 1.0 } else { -1.0 }));
        samples.extend([0.0; 1500]);
        samples.extend([1.0; 10]);
        samples.extend([0.5; 990]);
        let wav = TestFile::wav("square", 48_000, 1, true, &samples);
        let peaks = peaks_of(&wav);
        assert_eq!((peaks.length, peaks.clips.clone(), peaks.peak()), (4000, vec![(1000, 1500), (3000, 3010)], vec![0.0]));
        // the columns that hold them reach full scale, up or down; the rest do not
        let columns = &peaks.columns(400)[0];
        let full: Vec<usize> = (0..400).filter(|&i| columns[i].1 >= CLIP || columns[i].0 <= -CLIP).collect();
        assert_eq!(full, (100..150).chain([300]).collect::<Vec<_>>());
    }

    /// a 16-bit file cannot store 1.0 on the plus side: its top, 32767, clips too
    #[test]
    fn sixteen_bit_clips_at_its_top() {
        let wav = TestFile::wav("top16", 48_000, 1, false, &[0.0, 1.0, 1.0, 0.0, -1.0]);
        let peaks = peaks_of(&wav);
        assert_eq!(peaks.clips, [(1, 3), (4, 5)]);
    }

    #[test]
    fn a_square_that_clips_all_through_lists_only_so_many_runs() {
        let samples: Vec<f32> = (0..4 * RUNS).map(|i| if i % 2 == 0 { 1.0 } else { 0.0 }).collect();
        let peaks = peaks_of(&TestFile::wav("runs", 48_000, 1, true, &samples));
        assert_eq!((peaks.clips.len(), peaks.clips[RUNS - 1], peaks.more_clips), (RUNS, (2 * RUNS as u64 - 2, 2 * RUNS as u64 - 1), true));
    }

    #[test]
    fn a_stop_ends_the_pass() {
        let samples: Vec<f32> = sine(480_000, 48_000, 100.0, 0.5).collect();
        let wav = TestFile::wav("stop", 48_000, 1, false, &samples);
        let (stop, mut heard) = (AtomicBool::new(false), 0);
        let got = read(wav.path(), &stop, |_| {
            heard += 1;
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!((got, heard), (Ok(None), 1));
    }

    #[test]
    fn compressed_sound_reads_at_its_own_length() {
        let path = format!("{}/tests/media/tone48_stereo.mov", env!("CARGO_MANIFEST_DIR"));
        let peaks = read(&path, &AtomicBool::new(false), |_| {}).unwrap().unwrap();
        assert_eq!((peaks.length, peaks.rate, peaks.channels()), (48_000, 48_000, 2));
        assert!(peaks.peak().iter().all(|&p| p > -12.0 && p < 0.0), "{:?}", peaks.peak());
        // a file with no sound has no peaks
        let silent = format!("{}/tests/media/h264_64.mp4", env!("CARGO_MANIFEST_DIR"));
        assert_eq!(read(&silent, &AtomicBool::new(false), |_| {}), Ok(None));
    }

    /// flac says its rate and channels only in a header its decoder reads, not on the stream
    #[test]
    fn flac_reads_at_the_rate_and_channels_its_header_gives() {
        let flac = TestFile::flac("flac", &[]);
        let (_, info) = Decoder::open(flac.path()).unwrap().unwrap();
        assert_eq!((info.codec.as_str(), info.sample_rate, info.channels), ("flac", 44_100, 2));
    }

    /// mp3 says its rate and channels only in its frames
    #[test]
    fn mp3_reads_at_the_rate_and_channels_its_frames_give() {
        let peaks = peaks_of(&TestFile::mp3("mp3", 40, &[]));
        assert_eq!((peaks.rate, peaks.channels(), peaks.length, peaks.peak()), (44_100, 2, 40 * 1152, vec![FLOOR, FLOOR]));
    }

    #[test]
    fn columns_spread_a_short_file_and_an_empty_one_is_flat() {
        let wav = TestFile::wav("short", 48_000, 1, true, &[0.5, -0.25, 0.0]);
        let peaks = peaks_of(&wav);
        assert_eq!(peaks.columns(6), [vec![(0.5, 0.5), (0.5, 0.5), (-0.25, -0.25), (-0.25, -0.25), (0.0, 0.0), (0.0, 0.0)]]);
        let empty = peaks_of(&TestFile::wav("empty", 48_000, 2, false, &[]));
        assert_eq!((empty.length, empty.columns(3), empty.peak()), (0, vec![vec![(0.0, 0.0); 3]; 2], vec![FLOOR, FLOOR]));
        // what is not a number reads as silence
        let odd = peaks_of(&TestFile::wav("odd", 48_000, 1, true, &[f32::INFINITY, f32::NAN, -0.5]));
        assert_eq!((odd.columns(3), odd.peak()), (vec![vec![(0.0, 0.0), (0.0, 0.0), (-0.5, -0.5)]], vec![db(0.5)]));
    }

    #[test]
    fn bytes_round_trip_and_damaged_bytes_read_as_none() {
        let mut samples: Vec<f32> = sine(40_000, 48_000, 300.0, 0.9).flat_map(|s| [s, -s]).collect();
        samples[1001] = 1.0;
        let peaks = peaks_of(&TestFile::wav("bytes", 48_000, 2, true, &samples));
        let good = peaks.to_bytes();
        assert_eq!(Peaks::from_bytes(&good), Some(peaks));
        let set = |at: usize, value: &[u8]| {
            let mut bad = good.clone();
            bad[at..at + value.len()].copy_from_slice(value);
            bad
        };
        let damaged = [
            ("empty", Vec::new()),
            ("the head alone", good[..HEAD].to_vec()),
            ("one byte short", good[..good.len() - 1].to_vec()),
            ("one byte over", [good.as_slice(), &[0]].concat()),
            ("magic", set(0, b"EYEPPREV")),
            ("version", set(8, &2u32.to_le_bytes())),
            ("no rate", set(12, &0u32.to_le_bytes())),
            ("no channels", set(16, &0u32.to_le_bytes())),
            ("too many channels", set(16, &65u32.to_le_bytes())),
            ("a length the blocks do not fill", set(20, &1u64.to_le_bytes())),
            ("a block that is no power of two", set(28, &3u64.to_le_bytes())),
            ("a huge count", set(36, &u32::MAX.to_le_bytes())),
            ("a run count that lies", set(40, &2u32.to_le_bytes())),
            ("more that is not yes or no", set(44, &2u32.to_le_bytes())),
        ];
        for (what, bytes) in damaged {
            assert!(Peaks::from_bytes(&bytes).is_none(), "{what}");
        }
    }
}
