//! what the device is handed, kept for the meters and the spectrum: its newest frames, taken before the volume, so a
//! muted player still shows its sound. one writer, the device's callback, which never waits; readers never block it.
//! the device runs while nothing plays and is handed silence then, so the scope goes quiet by itself.

use std::sync::atomic::{fence, AtomicU32, AtomicU64, Ordering};

/// the most frames a reader may ask for
pub const FRAMES: usize = 8192;
/// the ring holds twice that: the writer has a whole `FRAMES` of room before it reaches what a reader is copying
const KEPT: usize = 2 * FRAMES;

pub struct Scope {
    /// the device's rate and channels: what the scope holds is in them
    pub rate: u32,
    pub channels: u16,
    /// each sample's bits, interleaved
    slots: Box<[AtomicU32]>,
    /// frames written since the start, and the most the writer may be writing now, ahead of that (a seqlock's count:
    /// a reader that sees it past what it copied knows the copy was written over)
    written: AtomicU64,
    claimed: AtomicU64,
}

impl Scope {
    pub fn new(rate: u32, channels: u16) -> Scope {
        let slots = (0..KEPT * channels.max(1) as usize).map(|_| AtomicU32::new(0)).collect();
        Scope { rate, channels: channels.max(1), slots, written: AtomicU64::new(0), claimed: AtomicU64::new(0) }
    }

    /// the writer's side: adds what the device was handed, interleaved.
    pub(super) fn write(&self, samples: &[f32]) {
        let ch = self.channels as usize;
        let frames = samples.len() / ch;
        let w = self.written.load(Ordering::Relaxed);
        self.claimed.store(w + frames as u64, Ordering::Relaxed);
        fence(Ordering::Release);
        let at = (w % KEPT as u64) as usize * ch;
        for (i, s) in samples[..frames * ch].iter().enumerate() {
            self.slots[(at + i) % self.slots.len()].store(s.to_bits(), Ordering::Relaxed);
        }
        self.written.store(w + frames as u64, Ordering::Release);
    }

    /// the newest `frames` (at most `FRAMES`) the device was handed, interleaved, oldest first, in place of what `out`
    /// held. silence before the device has had that many.
    pub fn latest(&self, frames: usize, out: &mut Vec<f32>) {
        let (ch, frames) = (self.channels as usize, frames.min(FRAMES));
        out.clear();
        out.resize(frames * ch, 0.0);
        loop {
            let w = self.written.load(Ordering::Acquire);
            let have = w.min(frames as u64);
            let from = w - have;
            let to = &mut out[(frames - have as usize) * ch..];
            let at = (from % KEPT as u64) as usize * ch;
            for (i, s) in to.iter_mut().enumerate() {
                *s = f32::from_bits(self.slots[(at + i) % self.slots.len()].load(Ordering::Relaxed));
            }
            fence(Ordering::Acquire);
            // whole unless the writer has since reached a full ring past the first frame copied
            if self.claimed.load(Ordering::Relaxed) <= from + KEPT as u64 {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_frames_come_back_oldest_first_and_silence_before_any() {
        let scope = Scope::new(48_000, 2);
        let mut out = Vec::new();
        scope.latest(3, &mut out);
        assert_eq!(out, [0.0; 6]);
        scope.write(&[1.0, -1.0, 2.0, -2.0]);
        scope.latest(3, &mut out);
        assert_eq!(out, [0.0, 0.0, 1.0, -1.0, 2.0, -2.0]);
        // round the ring and past it: the newest are still there, in order
        let many: Vec<f32> = (0..(KEPT as u32 + 100) * 2).map(|i| (i / 2) as f32).collect();
        for chunk in many.chunks(2 * 480) {
            scope.write(chunk);
        }
        scope.latest(FRAMES + 50, &mut out);
        let last = (KEPT + 100 - 1) as f32;
        assert_eq!(out.len(), FRAMES * 2);
        assert_eq!((out[0], out[out.len() - 1]), (last - (FRAMES - 1) as f32, last));
        assert!(out.chunks(2).zip(out.chunks(2).skip(1)).all(|(a, b)| b[0] == a[0] + 1.0 && a[0] == a[1]));
    }

    #[test]
    fn a_reader_beside_the_writer_never_sees_a_torn_copy() {
        let scope = std::sync::Arc::new(Scope::new(48_000, 1));
        let theirs = scope.clone();
        let writer = std::thread::spawn(move || {
            let mut n = 0.0f32;
            let mut chunk = [0.0f32; 333];
            // counts below 2^24 are exact in a float
            while n < 4_000_000.0 {
                for s in chunk.iter_mut() {
                    *s = n;
                    n += 1.0;
                }
                theirs.write(&chunk);
            }
        });
        let mut out = Vec::new();
        while !writer.is_finished() {
            scope.latest(FRAMES, &mut out);
            let start = out.iter().position(|&s| s != 0.0).unwrap_or(out.len());
            assert!(out[start..].windows(2).all(|w| w[1] == w[0] + 1.0), "a copy written over while it was read");
        }
        writer.join().unwrap();
    }
}
