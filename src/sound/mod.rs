//! a sound file's pictures and numbers: the whole file's waveform (`Peaks`), and what is playing now as a 31-band
//! spectrum (`Spectrum`, `Bars`) and level meters (`Meters`), read from the device's scope (`audio::Scope`). levels are
//! in dB against full scale, where a sample of 1.0 is 0 dBFS. nothing here draws in the window.

mod meters;
mod peaks;
mod picture;
mod spectrum;
#[cfg(test)]
mod testfile;

pub use meters::Meters;
pub use peaks::{read, Peaks};
pub use picture::{cover, poster};
pub use spectrum::{Bars, Spectrum, SIZE};

/// the level silence reads as, in place of minus infinity, so a level always falls to somewhere
pub const FLOOR: f32 = -120.0;
/// a sample this far from zero counts as clipped: 16-bit's top, 32767 / 32768, since a 16-bit file cannot store 1.0
/// on the plus side and its clipping there would otherwise go unseen
pub const CLIP: f32 = 32_767.0 / 32_768.0;

/// a sound file's length in seconds, when it says it. mp3 and raw aac state theirs only to a probe
pub fn length(path: &str) -> Option<f64> {
    let mut input = crate::media::ff::Input::open(path).ok()?;
    let _ = input.probe();
    input.file_length().map(|(seconds, _)| seconds)
}

/// a level in dBFS, from a peak or an amplitude: never below `FLOOR`, and `FLOOR` for nothing or not a number.
pub fn db(amplitude: f32) -> f32 {
    let db = 20.0 * amplitude.abs().log10();
    if db.is_nan() { FLOOR } else { db.max(FLOOR) }
}

/// a level as it is drawn: up at once, down at a fixed rate, and a peak that holds a while, then falls the same way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub now: f32,
    pub peak: f32,
    /// seconds the peak has held
    held: f32,
}

impl Default for Level {
    fn default() -> Level {
        Level { now: FLOOR, peak: FLOOR, held: 0.0 }
    }
}

impl Level {
    /// takes in a new reading `db`, `dt` seconds after the last, falling at `fall` dB a second, the peak held `hold`
    /// seconds.
    fn step(&mut self, db: f32, dt: f32, fall: f32, hold: f32) {
        let db = if db.is_nan() { FLOOR } else { db.max(FLOOR) };
        let dt = dt.max(0.0);
        self.now = db.max(self.now - fall * dt).max(FLOOR);
        if self.now >= self.peak {
            (self.peak, self.held) = (self.now, 0.0);
        } else {
            // only the time past the hold counts toward the fall
            let falling = (self.held + dt - hold).clamp(0.0, dt);
            self.held += dt;
            self.peak = (self.peak - fall * falling).max(self.now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_rise_at_once_fall_at_their_rate_and_the_peak_holds_first() {
        let mut level = Level::default();
        level.step(-6.0, 0.01, 20.0, 0.5);
        assert_eq!((level.now, level.peak), (-6.0, -6.0));
        // a second of silence: down 20 dB; the peak held half a second, then fell for the other half
        for _ in 0..100 {
            level.step(FLOOR, 0.01, 20.0, 0.5);
        }
        assert!((level.now + 26.0).abs() < 1e-3 && (level.peak + 16.0).abs() < 1e-3, "{level:?}");
        // and it never falls past the floor
        for _ in 0..1000 {
            level.step(f32::NAN, 0.1, 20.0, 0.5);
        }
        assert_eq!((level.now, level.peak), (FLOOR, FLOOR));
    }

    #[test]
    fn full_scale_is_nought_and_nothing_is_the_floor() {
        assert_eq!((db(1.0), db(-1.0), db(0.0), db(f32::NAN)), (0.0, 0.0, FLOOR, FLOOR));
        assert!((db(0.5) + 6.0206).abs() < 1e-3);
    }
}
