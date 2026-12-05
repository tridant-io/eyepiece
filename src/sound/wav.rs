//! wav files the tests write for themselves in the temp folder, each removed when its test is done.

use std::path::PathBuf;

pub struct Wav(PathBuf);

impl Wav {
    /// `samples`, interleaved `channels`, at `rate`: as 32-bit float, or as 16-bit, rounded and held to its range.
    pub fn new(name: &str, rate: u32, channels: u16, float: bool, samples: &[f32]) -> Wav {
        let data: Vec<u8> = if float {
            samples.iter().flat_map(|s| s.to_le_bytes()).collect()
        } else {
            samples.iter().flat_map(|s| ((s * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16).to_le_bytes()).collect()
        };
        let (format, bytes) = if float { (3u16, 4u16) } else { (1, 2) };
        let fields: [&[u8]; 13] = [
            b"RIFF",
            &(36 + data.len() as u32).to_le_bytes(),
            b"WAVEfmt ",
            &16u32.to_le_bytes(),
            &format.to_le_bytes(),
            &channels.to_le_bytes(),
            &rate.to_le_bytes(),
            &(rate * (channels * bytes) as u32).to_le_bytes(),
            &(channels * bytes).to_le_bytes(),
            &(bytes * 8).to_le_bytes(),
            b"data",
            &(data.len() as u32).to_le_bytes(),
            &data,
        ];
        let path = std::env::temp_dir().join(format!("eyepiece-sound-{name}-{}.wav", std::process::id()));
        std::fs::write(&path, fields.concat()).unwrap();
        Wav(path)
    }

    pub fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for Wav {
    fn drop(&mut self) {
        // said, not a panic: a panic while a failed test unwinds would abort the run
        if let Err(why) = std::fs::remove_file(&self.0) {
            eprintln!("could not remove {}: {why}", self.0.display());
        }
    }
}
