//! sound files the tests write for themselves in the temp folder, each removed when its test is done.

use std::path::PathBuf;

pub struct TestFile(PathBuf);

impl TestFile {
    /// a wav of `samples`, interleaved `channels`, at `rate`: as 32-bit float, or as 16-bit, rounded and held to its
    /// range.
    pub fn wav(name: &str, rate: u32, channels: u16, float: bool, samples: &[f32]) -> TestFile {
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
        TestFile::write(name, "wav", &fields.concat())
    }

    /// a flac of no sound, 44.1 khz and two channels, with a png file's bytes as its front cover when `cover` has any.
    pub fn flac(name: &str, cover: &[u8]) -> TestFile {
        let mut flac = b"fLaC".to_vec();
        // streaminfo, the last block when there is no cover: blocks of 4096 frames, frame sizes not known, 44.1 khz,
        // 2 channels, 16 bits, no frames, no md5
        flac.extend([if cover.is_empty() { 0x80 } else { 0x00 }, 0, 0, 34, 0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0]);
        flac.extend(((44_100u64 << 44) | (1 << 41) | (15 << 36)).to_be_bytes());
        flac.extend([0; 16]);
        if !cover.is_empty() {
            // a picture block: front cover, its type, no description, 40 x 20 at 24 bits, no palette, the file
            let mime = b"image/png";
            let fields: [&[u8]; 10] = [
                &3u32.to_be_bytes(),
                &(mime.len() as u32).to_be_bytes(),
                mime,
                &0u32.to_be_bytes(),
                &40u32.to_be_bytes(),
                &20u32.to_be_bytes(),
                &24u32.to_be_bytes(),
                &0u32.to_be_bytes(),
                &(cover.len() as u32).to_be_bytes(),
                cover,
            ];
            let picture = fields.concat();
            flac.push(0x86);
            flac.extend(&(picture.len() as u32).to_be_bytes()[1..]);
            flac.extend(picture);
        }
        TestFile::write(name, "flac", &flac)
    }

    fn write(name: &str, extension: &str, bytes: &[u8]) -> TestFile {
        let path = std::env::temp_dir().join(format!("eyepiece-sound-{name}-{}.{extension}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        TestFile(path)
    }

    pub fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for TestFile {
    fn drop(&mut self) {
        // said, not a panic: a panic while a failed test unwinds would abort the run
        if let Err(why) = std::fs::remove_file(&self.0) {
            eprintln!("could not remove {}: {why}", self.0.display());
        }
    }
}
