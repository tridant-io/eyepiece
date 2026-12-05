//! level meters, one a channel: each the sample peak of the newest sound, falling 20 dB a second, with a peak that
//! holds and a clip light that stays on until it is reset.

use super::{db, Level, CLIP};

/// dB a second a meter falls
const FALL: f32 = 20.0;
/// seconds a meter's peak holds before it falls
const HOLD: f32 = 1.5;

#[derive(Default)]
pub struct Meters {
    /// each channel's level and peak
    pub levels: Vec<Level>,
    /// a channel has had a sample at full scale since the last `reset`
    pub clipped: Vec<bool>,
}

impl Meters {
    /// takes in the newest sound, interleaved, `channels` of it: what played since the last update, or a short window
    /// of it, from the scope. `dt` is the seconds since the last update. a change in channels starts the meters again.
    pub fn update(&mut self, samples: &[f32], channels: usize, dt: f32) {
        let channels = channels.max(1);
        if self.levels.len() != channels {
            *self = Meters { levels: vec![Level::default(); channels], clipped: vec![false; channels] };
        }
        for (c, (level, clipped)) in self.levels.iter_mut().zip(&mut self.clipped).enumerate() {
            // what is not a number counts as silence: an infinite level would never fall
            let peak = samples.iter().skip(c).step_by(channels).filter(|s| s.is_finite()).fold(0.0f32, |m, s| m.max(s.abs()));
            *clipped |= peak >= CLIP;
            level.step(db(peak), dt, FALL, HOLD);
        }
    }

    /// puts the clip lights out.
    pub fn reset(&mut self) {
        self.clipped.iter_mut().for_each(|c| *c = false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::FLOOR;

    #[test]
    fn each_channel_reads_its_own_peak_and_falls_at_twenty_db_a_second() {
        let mut meters = Meters::default();
        // left at half scale, right silent
        let sound: Vec<f32> = (0..480).flat_map(|i| [0.5 * (i as f32 * 0.1).sin(), 0.0]).collect();
        meters.update(&sound, 2, 0.01);
        assert!((meters.levels[0].now + 6.02).abs() < 0.05 && meters.levels[1].now == FLOOR, "{:?}", meters.levels);
        meters.update(&[0.0; 960], 2, 0.5);
        assert!((meters.levels[0].now + 16.02).abs() < 0.05, "{:?}", meters.levels[0]);
        // the peak still holds
        assert!((meters.levels[0].peak + 6.02).abs() < 0.05);
        assert_eq!(meters.clipped, [false, false]);
    }

    #[test]
    fn a_full_scale_square_lights_the_clip_until_reset() {
        let mut meters = Meters::default();
        let square: Vec<f32> = (0..480).map(|i| if i / 24 % 2 == 0 { 1.0 } else { -1.0 }).collect();
        meters.update(&square, 1, 0.01);
        assert_eq!((meters.levels[0].now, meters.clipped.clone()), (0.0, vec![true]));
        // silence for a long while: the level falls away, the light stays
        meters.update(&[0.0; 480], 1, 10.0);
        assert_eq!((meters.levels[0].now, meters.clipped.clone()), (FLOOR, vec![true]));
        meters.reset();
        assert_eq!(meters.clipped, [false]);
        // 16-bit's top on the plus side counts too
        meters.update(&[CLIP], 1, 0.01);
        assert_eq!(meters.clipped, [true]);
    }

    #[test]
    fn what_is_not_a_number_reads_as_silence() {
        let mut meters = Meters::default();
        meters.update(&[f32::INFINITY, f32::NAN, f32::NEG_INFINITY], 1, 0.01);
        assert_eq!((meters.levels[0].now, meters.clipped.clone()), (FLOOR, vec![false]));
    }
}
