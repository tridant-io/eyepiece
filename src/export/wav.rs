//! sound alone (decision 1): a clip's first sound, decoded by the player's own decoder (`audio::decode`) and written
//! as a wav of 24-bit pcm at the sound's own rate and channels. it runs in the player, as a copy does: the sound is
//! decoded, never encoded, so no ffmpeg program is needed.

use crate::audio::decode::Decoder;
use crate::media::ff::Input;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const BYTES: u16 = 3;

/// the sound of `path` from `from` seconds, up to `to` seconds where given, into `out` as wav. `done` follows how far it
/// has got, in millionths, and setting `stop` ends it with an error. returns the sound's length in seconds.
pub(crate) fn write(path: &str, (from, to): (f64, Option<f64>), out: File, done: &AtomicU64, stop: &AtomicBool) -> Result<f64, String> {
    let audio = Input::open(path)?.audio().into_iter().next().ok_or("the clip has no sound")?;
    let (rate, channels) = (audio.sample_rate as u32, (audio.channels.max(1)) as u16);
    let (mut decoder, _) = Decoder::open(path)?.ok_or("the clip has no sound")?;
    decoder.seek(from, rate, channels)?;
    let end = to.or(audio.seconds);
    let wanted = to.map(|to| ((to - from).max(0.0) * rate as f64).round() as u64);
    let mut file = BufWriter::new(out);
    file.write_all(&header(rate, channels, 0)).map_err(|e| e.to_string())?;
    let (mut frames, mut buf) = (0u64, Vec::new());
    while wanted.is_none_or(|wanted| frames < wanted) {
        if stop.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        buf.clear();
        if !decoder.next(&mut buf)? {
            break;
        }
        let mut take = buf.len() / channels as usize;
        if let Some(wanted) = wanted {
            take = take.min((wanted - frames) as usize);
        }
        let bytes: Vec<u8> = buf[..take * channels as usize].iter().flat_map(|s| (((s.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32).to_le_bytes())[..3].to_vec()).collect();
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        frames += take as u64;
        if let Some(end) = end.filter(|end| *end > from) {
            done.store(((frames as f64 / rate as f64) / (end - from) * 1e6).min(1e6) as u64, Ordering::Relaxed);
        }
    }
    let data = frames * channels as u64 * BYTES as u64;
    let data = u32::try_from(data).ok().filter(|d| *d < u32::MAX - 36).ok_or("the sound is too long for one wav: over 4 GB")?;
    let mut out = file.into_inner().map_err(|e| e.to_string())?;
    out.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    out.write_all(&header(rate, channels, data)).map_err(|e| e.to_string())?;
    out.sync_all().map_err(|e| e.to_string())?;
    done.store(1_000_000, Ordering::Relaxed);
    Ok(frames as f64 / rate as f64)
}

/// a wav's header for `data` bytes of 24-bit pcm
fn header(rate: u32, channels: u16, data: u32) -> Vec<u8> {
    let block = channels * BYTES;
    [&b"RIFF"[..], &(36 + data).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &channels.to_le_bytes(), &rate.to_le_bytes(), &(rate * block as u32).to_le_bytes(), &block.to_le_bytes(), &(BYTES * 8).to_le_bytes(), b"data", &data.to_le_bytes()].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::copy::tests::{media, scratch, tidy};

    /// the whole sound, and a part of it to the sample: tone48_stereo.mov is 48 kHz stereo. read back by ffmpeg's own
    /// wav reader: 24-bit pcm at the source's rate and channels, as long as asked
    #[test]
    fn sound_alone_is_a_wav_of_the_clips_sound() {
        let dir = scratch("wav", &[]);
        let source = media("tone48_stereo.mov").to_string_lossy().into_owned();
        for (part, to, length) in [((0.0, None), "whole.wav", None), ((0.25, Some(0.75)), "part.wav", Some(0.5))] {
            let out = std::fs::File::create_new(dir.join(to)).unwrap();
            let (done, stop) = (AtomicU64::new(0), AtomicBool::new(false));
            let seconds = write(&source, part, out, &done, &stop).unwrap();
            let input = Input::open(&dir.join(to).to_string_lossy()).unwrap();
            let read = input.audio().into_iter().next().unwrap();
            assert_eq!((read.codec_name.as_str(), read.sample_rate, read.channels), ("pcm_s24le", 48_000, 2), "{to}");
            if let Some(length) = length {
                assert!((seconds - length).abs() < 1.0 / 48_000.0 && (read.seconds.unwrap() - length).abs() < 1e-3, "{to}: {seconds} s");
            }
            assert_eq!(done.load(Ordering::Relaxed), 1_000_000, "{to}");
        }
        // a stop ends it
        let out = std::fs::File::create_new(dir.join("stopped.wav")).unwrap();
        assert_eq!(write(&source, (0.0, None), out, &AtomicU64::new(0), &AtomicBool::new(true)), Err("stopped".to_string()));
        tidy(&dir);
    }
}
