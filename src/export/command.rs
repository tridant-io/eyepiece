//! ffmpeg's command for an encode: the program's arguments for a recipe (`super::Recipe`), from its source to the file
//! it writes. the program runs as a process of its own (`engine.rs`), never over a file (`-n`), and says how far it
//! has got on its standard output (`-progress pipe:1`).

use super::{Codec, Out, Picture, Quality, Recipe, PRORES};
use crate::media::dnx::{levels::Levels, Rgb};
use std::path::Path;

/// where an encode reads: a file, or a numbered run of stills by ffmpeg's pattern and its first number
pub(crate) struct Input<'a> {
    pub(crate) path: &'a str,
    pub(crate) run: Option<u64>,
    /// the first frame's timecode, where the source carries one of its own and the export starts after its first frame
    pub(crate) timecode: Option<String>,
    /// the matrix the player assumes for a source that states none, by ffmpeg's name for it
    pub(crate) matrix: Option<&'static str>,
    /// the dnx picture's rgb planes or rgb levels
    pub(crate) rgb: Option<Rgb>,
}

fn ratio((n, d): (i64, i64)) -> String {
    format!("{n}/{d}")
}

/// seconds as ffmpeg reads them, to the microsecond
fn seconds(s: f64) -> String {
    format!("{:.6}", s.max(0.0))
}

/// the number the first file of an image sequence takes: the frame's own, as the source counts its frames
pub(crate) fn first_number(r: &Recipe, run: Option<u64>) -> u64 {
    run.unwrap_or(0) + r.frames.0
}

/// the files of an image sequence, as ffmpeg's writer of numbered files names them: `wall.%04d.png`, with as many
/// digits as the last number needs, four at least
pub(crate) fn numbered(stem: &str, last: u64) -> String {
    format!("{}.%0{}d.png", stem.replace('%', "%%"), digits(last))
}

/// the file of frame `n` of an image sequence whose last is `last`, as `numbered` has ffmpeg name it: `wall.0012.png`
pub(crate) fn frame_name(stem: &str, last: u64, n: u64) -> String {
    format!("{stem}.{n:0width$}.png", width = digits(last))
}

fn digits(last: u64) -> usize {
    last.to_string().len().max(4)
}

/// ffmpeg's arguments for `r`, read from `input`, written to `to`
pub(crate) fn args(r: &Recipe, input: &Input, to: &Path) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut put = |more: &[&str]| a.extend(more.iter().map(|s| s.to_string()));
    put(&["-hide_banner", "-nostdin", "-n", "-loglevel", "error", "-nostats", "-progress", "pipe:1"]);
    let first = r.frames.0;
    match (input.run, r.rate_in) {
        (Some(number), rate) => put(&["-framerate", &ratio(rate.unwrap_or((24, 1))), "-start_number", &(number + first).to_string()]),
        // a millisecond before the frame asked for, which is then the first at or after it however a container rounds
        // its time, and starts the new file's clock with its sound beside it. half a frame early started the picture
        // half a frame late, which mov's even clock rounded to a whole one and `-t` then cut a frame off the end
        (None, Some((n, d))) if first > 0 => put(&["-ss", &seconds(first as f64 * d as f64 / n as f64 - 0.001)]),
        _ => {}
    }
    // keep the rgb blocks at their stored levels, just as the player's decoder does
    if input.rgb.is_some() {
        put(&["-color_range:v:0", "pc"]);
    }
    put(&["-i", input.path, "-map", "0:v:0"]);
    if r.sound.is_some() {
        put(&["-map", "0:a:0"]);
    }
    if r.count > 0 {
        put(&["-frames:v", &r.count.to_string()]);
    }
    // the sound ends with the picture
    if let (Some(_), Some((n, d))) = (r.sound, r.rate.filter(|_| r.count > 0)) {
        put(&["-t", &seconds(r.count as f64 * d as f64 / n as f64)]);
    }

    let (w, h) = r.size;
    let mut filters = Vec::new();
    // dnx's red, green and blue planes, as ffmpeg's own rgb: green, blue, red. its conversion to y'cbcr, if any, by
    // bt.709, which the file it writes then states
    if let Some(Rgb { bits, planes, levels }) = input.rgb {
        if planes {
            filters.push(format!("mergeplanes=map0p=1:map1p=2:map2p=0:format=gbrp{bits}le,setparams=colorspace=bt709"));
        }
        if levels == Levels::Video {
            if planes {
                let step = 1 << (bits - 8);
                let channel = format!("(val-{})*{}/{}+0.5", 16 * step, (1 << bits) - 1, 219 * step);
                filters.push(format!("lutrgb=r={channel}:g={channel}:b={channel}"));
            } else {
                // as in Layout::conversion, chroma here spans 219 steps. bring it to the 224 of video y'cbcr.
                let mid = 1 << (bits - 1);
                let chroma = format!("(val-{mid})*224/219+{mid}+0.5");
                filters.push(format!("lutyuv=u={chroma}:v={chroma},setparams=range=tv"));
            }
        }
    }
    if let Some(rate) = r.rate.filter(|rate| Some(*rate) != r.rate_in) {
        filters.push(format!("fps={}", ratio(rate)));
    }
    // a picture scaled keeps square pixels, which rounding a side to even would otherwise skew by a hair
    match r.picture {
        Picture::Kept => {}
        Picture::Scaled => filters.push(format!("scale={w}:{h}:flags=lanczos,setsar=1")),
        Picture::Cropped(x, y, cw, ch) => filters.push(format!("crop={cw}:{ch}:{x}:{y},scale={w}:{h}:flags=lanczos,setsar=1")),
        Picture::Bars => filters.push(format!("scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos,setsar=1,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2")),
        Picture::Padded => filters.push(format!("pad={w}:{h}:0:0")),
    }
    // a picture that states no matrix goes to rgb as the player shows it: ffmpeg's own guess is bt.601 at any size
    if let Some(matrix) = input.matrix.filter(|_| matches!(r.codec, Some(Codec::Png | Codec::Hap))) {
        let rgb = match r.codec {
            Some(Codec::Hap) => "rgba",
            _ if r.deep => "rgb48be",
            _ => "rgb24",
        };
        filters.push(format!("scale=in_color_matrix={matrix},format={rgb}"));
    }
    if !filters.is_empty() {
        put(&["-vf", &filters.join(",")]);
    }

    let encoder = r.encoder.unwrap_or_default();
    put(&["-c:v", encoder]);
    match r.quality {
        Quality::None => {}
        Quality::Cq(q) => put(&["-rc", "vbr", "-cq", &q.to_string(), "-b:v", "0"]),
        Quality::Q(q) => put(&["-q:v", &q.to_string()]),
        Quality::Bits(bits) if encoder.ends_with("_nvenc") => put(&["-rc", "vbr", "-b:v", &bits.to_string(), "-maxrate", &(bits * 3 / 2).to_string(), "-bufsize", &(bits * 2).to_string()]),
        Quality::Bits(bits) => put(&["-b:v", &bits.to_string()]),
        // ffmpeg's own encoder numbers the profiles from proxy, 0
        Quality::Profile(p) if encoder == "prores_ks" => put(&["-profile:v", &(1 + PRORES.iter().position(|q| *q == p).unwrap_or(2)).to_string()]),
        Quality::Profile(p) => put(&["-profile:v", p]),
        Quality::Hap(format) => put(&["-format", format]),
    }
    match r.codec {
        // windows' own h.264 makes baseline whatever it is asked
        Some(Codec::H264) if encoder.ends_with("_mf") => put(&["-pix_fmt", "yuv420p"]),
        Some(Codec::H264) => put(&["-pix_fmt", "yuv420p", "-profile:v", "high"]),
        Some(Codec::Hevc) if r.deep => put(&["-pix_fmt", "p010le", "-profile:v", "main10"]),
        Some(Codec::Hevc) => put(&["-pix_fmt", "yuv420p", "-profile:v", "main"]),
        Some(Codec::ProRes) if encoder == "prores_ks" => put(&["-pix_fmt", if matches!(r.quality, Quality::Profile("4444" | "xq")) { "yuv444p10le" } else { "yuv422p10le" }]),
        Some(Codec::Png) => put(&["-pix_fmt", if r.deep { "rgb48be" } else { "rgb24" }]),
        _ => {}
    }
    // every frame a key frame: nvidia takes that as a group of none (a group of one it refuses, as no longer than its
    // b-frames and one), the others as groups of one
    match (r.all_key, r.codec) {
        (true, Some(Codec::H264 | Codec::Hevc)) if encoder.ends_with("_nvenc") => put(&["-g", "0"]),
        (true, Some(Codec::H264 | Codec::Hevc)) => put(&["-g", "1", "-bf", "0"]),
        _ => {}
    }

    match r.sound {
        None => put(&["-an"]),
        Some(sound) => {
            put(&["-c:a", sound.encoder.unwrap_or("pcm_s24le")]);
            if let Some((kbps, _)) = sound.kbps {
                put(&["-b:a", &format!("{kbps}k"), "-ar", "48000", "-ac", "2"]);
            }
            if r.loudness {
                // loudnorm works at 192 kHz: the sound is brought back to 48
                put(&["-af", "loudnorm=I=-14:TP=-1:LRA=11"]);
                if sound.kbps.is_none() {
                    put(&["-ar", "48000"]);
                }
            }
        }
    }
    match (&r.out, &input.timecode) {
        (Out::Mp4 | Out::Mov, Some(timecode)) => put(&["-timecode", timecode]),
        _ => {}
    }
    match r.out {
        Out::Mp4 => put(&["-movflags", "+faststart", "-f", "mp4"]),
        Out::Mov => put(&["-f", "mov"]),
        Out::Png => put(&["-start_number", &first_number(r, input.run).to_string(), "-f", "image2"]),
        _ => {}
    }
    a.push(to.to_string_lossy().into_owned());
    a
}

/// the command as a person would type it, for the export's log: each argument quoted where it needs to be
pub(crate) fn line(program: &str, args: &[String]) -> String {
    std::iter::once(program.to_string())
        .chain(args.iter().map(|arg| if arg.is_empty() || arg.contains([' ', '"', '\'']) { format!("\"{}\"", arg.replace('"', "\\\"")) } else { arg.clone() }))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::super::tests::{spec, uhd};
    use super::super::{recipe, Advanced, Encoders, Frame, Preset, Spec, Stop};
    use super::*;
    use std::path::PathBuf;

    fn pc() -> Encoders {
        Encoders { working: ["h264_nvenc", "hevc_nvenc", "aac_mf", "prores_ks", "hap", "png"].map(String::from).to_vec() }
    }

    fn of(spec: &Spec) -> Vec<String> {
        let (r, refused) = recipe(spec, &uhd(), &pc());
        assert_eq!(refused, None);
        args(&r, &Input { path: "D:/shots/wall.mov", run: None, timecode: None, matrix: None, rgb: None }, Path::new("D:/shots/wall_x.partial.mp4"))
    }

    fn joined(spec: &Spec) -> String {
        of(spec).join(" ")
    }

    const HEAD: &str = "-hide_banner -nostdin -n -loglevel error -nostats -progress pipe:1";

    /// review on nvidia at the middle stop: fitted to 1080p, nvidia's quality 23, high profile, the system's aac,
    /// faststart; the sound ends with the picture
    #[test]
    fn review_is_nvidias_quality_at_1080p() {
        assert_eq!(joined(&spec(Preset::Review)), format!("{HEAD} -i D:/shots/wall.mov -map 0:v:0 -map 0:a:0 -frames:v 600 -t 24.000000 -vf scale=1920:1080:flags=lanczos,setsar=1 -c:v h264_nvenc -rc vbr -cq 23 -b:v 0 -pix_fmt yuv420p -profile:v high -c:a aac_mf -b:a 256k -ar 48000 -ac 2 -movflags +faststart -f mp4 D:/shots/wall_x.partial.mp4"));
    }

    /// a platform takes its bit rate, with room above it; a trim seeks a millisecond before its in frame
    #[test]
    fn a_platform_takes_its_bit_rate_and_a_trim_seeks() {
        let trimmed = Spec { trim: Some((25, 74)), loudness: true, ..spec(Preset::YouTube) };
        assert_eq!(joined(&trimmed), format!("{HEAD} -ss 0.999000 -i D:/shots/wall.mov -map 0:v:0 -map 0:a:0 -frames:v 50 -t 2.000000 -c:v h264_nvenc -rc vbr -b:v 40000000 -maxrate 60000000 -bufsize 80000000 -pix_fmt yuv420p -profile:v high -c:a aac_mf -b:a 256k -ar 48000 -ac 2 -af loudnorm=I=-14:TP=-1:LRA=11 -movflags +faststart -f mp4 D:/shots/wall_x.partial.mp4"));
    }

    /// 9:16 crops at the part asked, or fits with bars
    #[test]
    fn vertical_crops_or_bars() {
        assert!(joined(&Spec { frame: Frame::Crop { at: 0.0 }, ..spec(Preset::Vertical) }).contains(" -vf crop=1214:2160:0:0,scale=1080:1920:flags=lanczos,setsar=1 "));
        assert!(joined(&Spec { frame: Frame::Bars, ..spec(Preset::Vertical) }).contains(" -vf scale=1080:1920:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos,setsar=1,pad=1080:1920:(ow-iw)/2:(oh-ih)/2 "));
    }

    /// prores' profiles by ffmpeg's numbers, with its depth; hap's format; png's depth and numbering
    #[test]
    fn the_work_presets_set_their_encoders() {
        assert!(joined(&spec(Preset::ProRes)).ends_with("-c:v prores_ks -profile:v 3 -pix_fmt yuv422p10le -c:a pcm_s24le -f mov D:/shots/wall_x.partial.mp4"));
        assert!(joined(&Spec { quality: Stop::Highest, ..spec(Preset::ProRes) }).contains("-c:v prores_ks -profile:v 5 -pix_fmt yuv444p10le"));
        assert!(joined(&spec(Preset::HapQ)).contains("-c:v hap -format hap_q -c:a pcm_s24le"));
        let (r, _) = recipe(&Spec { trim: Some((10, 19)), ..spec(Preset::ImageSequence) }, &uhd(), &pc());
        let png = args(&r, &Input { path: "D:/shots/wall.mov", run: None, timecode: None, matrix: None, rgb: None }, Path::new("D:/shots/wall_png.partial/wall.%04d.png")).join(" ");
        assert!(png.ends_with("-ss 0.399000 -i D:/shots/wall.mov -map 0:v:0 -frames:v 10 -c:v png -pix_fmt rgb48be -an -start_number 10 -f image2 D:/shots/wall_png.partial/wall.%04d.png"), "{png}");
        assert_eq!(numbered("wall", 9), "wall.%04d.png");
        assert_eq!(numbered("100%", 123_456), "100%%.%06d.png");
        assert_eq!((frame_name("wall", 9, 7), frame_name("100%", 123_456, 1001)), ("wall.0007.png".to_string(), "100%.001001.png".to_string()));
    }

    /// a sequence is read by its pattern at its rate, from its first number and the trim's
    #[test]
    fn a_sequence_is_read_by_its_pattern() {
        let seq = super::super::Source { path: PathBuf::from("D:/shots/plate.1001.exr"), sequence: true, sound: false, rate: Some((24, 1)), frames: 48, ..uhd() };
        let (r, _) = recipe(&Spec { trim: Some((2, 5)), ..spec(Preset::ProRes) }, &seq, &pc());
        let a = args(&r, &Input { path: "D:/shots/plate.%04d.exr", run: Some(1001), timecode: None, matrix: None, rgb: None }, Path::new("D:/o.mov")).join(" ");
        assert!(a.starts_with(&format!("{HEAD} -framerate 24/1 -start_number 1003 -i D:/shots/plate.%04d.exr -map 0:v:0 -frames:v 4 ")), "{a}");
    }

    /// what advanced mode asks: hevc at a bit rate, a rate of its own, every frame a key frame, a timecode
    #[test]
    fn advanced_mode_changes_the_preset() {
        let asked = Spec { advanced: Advanced { codec: Some(super::super::Codec::Hevc), rate: Some((50, 1)), bit_rate: Some(20_000_000), all_key_frames: Some(true), ..Advanced::default() }, ..spec(Preset::Review) };
        let (r, _) = recipe(&asked, &uhd(), &pc());
        let a = args(&r, &Input { path: "D:/shots/wall.mov", run: None, timecode: Some("01:00:00:00".into()), matrix: None, rgb: None }, Path::new("D:/o.mp4")).join(" ");
        assert!(a.contains("-frames:v 1200 -t 24.000000 -vf fps=50/1,scale=1920:1080:flags=lanczos,setsar=1 -c:v hevc_nvenc -rc vbr -b:v 20000000 -maxrate 30000000 -bufsize 40000000 -pix_fmt p010le -profile:v main10 -g 0 "), "{a}");
        assert!(a.contains(" -timecode 01:00:00:00 -movflags +faststart"), "{a}");
    }

    /// the log's line quotes what needs it
    #[test]
    fn the_logged_command_is_quoted() {
        assert_eq!(line("ffmpeg", &["-i".into(), "D:/my shots/a.mov".into(), "-c:v".into(), "png".into()]), "ffmpeg -i \"D:/my shots/a.mov\" -c:v png");
    }
}
