//! what is playing now as 31 third-octave bands, 20 Hz to 20 kHz, and the bars they are drawn as.

use super::{Level, FLOOR};
use std::f64::consts::PI;

/// frames each reading takes: 85 ms at 48 kHz, and a bin of 11.7 Hz there
pub const SIZE: usize = 4096;
/// the bands' centers as they are named (iso 266): what the tests check each band against
#[cfg(test)]
pub const BANDS: [f32; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0,
    4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];
/// dB a second a bar falls, and the seconds its cap holds before it falls the same way
const FALL: f32 = 24.0;
const HOLD: f32 = 0.5;

/// a hann window and a radix-2 fft of `SIZE`, and room to work in, so a reading allocates nothing.
pub struct Spectrum {
    window: Vec<f32>,
    /// e^(-2πi k / SIZE) for the first half of k
    turns: Vec<(f32, f32)>,
    re: Vec<f32>,
    im: Vec<f32>,
    /// the power a full-scale sine's bins add up to, which reads 0 dBFS
    full: f32,
}

impl Default for Spectrum {
    fn default() -> Spectrum {
        let window: Vec<f32> = (0..SIZE).map(|n| (0.5 - 0.5 * (2.0 * PI * n as f64 / SIZE as f64).cos()) as f32).collect();
        let turns = (0..SIZE / 2).map(|k| 2.0 * PI * k as f64 / SIZE as f64).map(|a| (a.cos() as f32, -a.sin() as f32)).collect();
        // parseval: a sine of amplitude 1 puts n * sum(w^2) / 4 into the bins of its positive frequency
        let full = SIZE as f32 * window.iter().map(|w| w * w).sum::<f32>() / 4.0;
        Spectrum { window, turns, re: vec![0.0; SIZE], im: vec![0.0; SIZE], full }
    }
}

impl Spectrum {
    /// each band's level in dBFS, from the newest `SIZE` frames of `samples`, interleaved `channels`, at `rate`. the
    /// channels are averaged into one, so a sound on one side of a pair reads 6 dB lower than on both; fewer frames
    /// than `SIZE` count as silence before them.
    pub fn bands(&mut self, samples: &[f32], channels: usize, rate: u32) -> [f32; 31] {
        let channels = channels.max(1);
        let whole = samples.len() / channels * channels;
        let frames = (whole / channels).min(SIZE);
        let newest = &samples[whole - frames * channels..whole];
        self.re.fill(0.0);
        self.im.fill(0.0);
        for (i, frame) in newest.chunks_exact(channels).enumerate() {
            let at = SIZE - frames + i;
            let mixed = frame.iter().map(|s| if s.is_finite() { *s } else { 0.0 }).sum::<f32>() / channels as f32;
            self.re[at] = mixed * self.window[at];
        }
        self.fft();
        let bin = rate as f64 / SIZE as f64;
        let mut out = [FLOOR; 31];
        for (k, level) in out.iter_mut().enumerate() {
            // the exact center, 1000 * 10^(n / 10), whose edges a sixth of an octave either side meet the next band's
            let center = 1000.0 * 10f64.powf((k as f64 - 17.0) / 10.0);
            let (lo, hi) = (center / 2f64.powf(1.0 / 6.0), center * 2f64.powf(1.0 / 6.0));
            // a band past half the rate has nothing in it
            if lo >= rate as f64 / 2.0 {
                continue;
            }
            let (first, last) = (((lo / bin).ceil() as usize).max(1), ((hi / bin).floor() as usize).min(SIZE / 2 - 1));
            // a band narrower than a bin, low down, reads the bin nearest its center
            let nearest = ((center / bin).round() as usize).clamp(1, SIZE / 2 - 1);
            let bins = if first <= last { first..=last } else { nearest..=nearest };
            let power: f32 = bins.map(|i| self.re[i] * self.re[i] + self.im[i] * self.im[i]).sum();
            *level = (10.0 * (power / self.full).log10()).max(FLOOR);
        }
        out
    }

    /// the fft of `re` and `im`, in place: bit-reversed order, then butterflies.
    fn fft(&mut self) {
        let bits = SIZE.trailing_zeros();
        for i in 0..SIZE {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                self.re.swap(i, j);
                self.im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= SIZE {
            let (half, step) = (len / 2, SIZE / len);
            for start in (0..SIZE).step_by(len) {
                for k in 0..half {
                    let (wr, wi) = self.turns[k * step];
                    let (a, b) = (start + k, start + k + half);
                    let (tr, ti) = (wr * self.re[b] - wi * self.im[b], wr * self.im[b] + wi * self.re[b]);
                    (self.re[b], self.im[b]) = (self.re[a] - tr, self.im[a] - ti);
                    (self.re[a], self.im[a]) = (self.re[a] + tr, self.im[a] + ti);
                }
            }
            len *= 2;
        }
    }
}

/// the bands as drawn: each up at once, down `FALL` dB a second, with a cap that holds `HOLD` seconds and then falls.
#[derive(Default)]
pub struct Bars {
    pub bands: [Level; 31],
}

impl Bars {
    /// takes in a reading from `Spectrum::bands`, `dt` seconds after the last.
    pub fn update(&mut self, db: &[f32; 31], dt: f32) {
        for (bar, db) in self.bands.iter_mut().zip(db) {
            bar.step(*db, dt, FALL, HOLD);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, rate: u32, amplitude: f32, channels: usize) -> Vec<f32> {
        (0..SIZE).flat_map(|n| std::iter::repeat_n(amplitude * (2.0 * PI * hz * n as f64 / rate as f64).sin() as f32, channels)).collect()
    }

    fn band(hz: f32) -> usize {
        BANDS.iter().position(|&b| b == hz).unwrap()
    }

    #[test]
    fn a_full_scale_sine_reads_nought_in_its_band_and_nothing_far_from_it() {
        let mut spectrum = Spectrum::default();
        for rate in [44_100, 48_000] {
            let bands = spectrum.bands(&sine(1000.0, rate, 1.0, 2), 2, rate);
            assert!(bands[band(1000.0)].abs() < 0.5, "at {rate}: {}", bands[band(1000.0)]);
            assert!(bands[band(100.0)] < -60.0 && bands[band(10000.0)] < -60.0, "at {rate}: {bands:?}");
        }
        // half scale is 6 dB down, and a low tone lands in its own band
        let bands = spectrum.bands(&sine(1000.0, 48_000, 0.5, 1), 1, 48_000);
        assert!((bands[band(1000.0)] + 6.02).abs() < 0.5, "{}", bands[band(1000.0)]);
        let bands = spectrum.bands(&sine(63.0, 48_000, 1.0, 1), 1, 48_000);
        let loudest = (0..31).max_by(|&a, &b| bands[a].total_cmp(&bands[b])).unwrap();
        assert_eq!(BANDS[loudest], 63.0, "{bands:?}");
    }

    #[test]
    fn silence_and_too_little_sound_read_low_and_never_fail() {
        let mut spectrum = Spectrum::default();
        assert_eq!(spectrum.bands(&[0.0; 2 * SIZE], 2, 48_000), [FLOOR; 31]);
        assert_eq!(spectrum.bands(&[], 2, 48_000), [FLOOR; 31]);
        assert!(spectrum.bands(&[f32::NAN, f32::INFINITY, 0.5], 1, 48_000).iter().all(|b| b.is_finite()));
        // at 32 kHz the top bands are past what the rate holds
        let bands = spectrum.bands(&sine(1000.0, 32_000, 1.0, 1), 1, 32_000);
        assert_eq!(bands[30], FLOOR);
    }

    #[test]
    fn bars_fall_at_their_rate_and_their_caps_hold_half_a_second() {
        let mut bars = Bars::default();
        let mut reading = [FLOOR; 31];
        reading[17] = -3.0;
        bars.update(&reading, 0.0);
        for _ in 0..10 {
            bars.update(&[FLOOR; 31], 0.1);
        }
        // a second on: 24 dB down, and the cap has fallen for the half second after its hold
        let bar = bars.bands[17];
        assert!((bar.now + 27.0).abs() < 1e-3 && (bar.peak + 15.0).abs() < 1e-3, "{bar:?}");
        assert_eq!(bars.bands[0].now, FLOOR);
    }
}
