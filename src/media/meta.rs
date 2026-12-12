//! the facts the metadata panel shows. each comes from the file, or says the file does not carry it and shows the
//! assumption in use (adr 0003). frames and rate are counted from the sample table the way the player counts them.

use super::clip::{self, hap_variant, Count};
use super::color::Matrix;
use super::ff::{self, Input, Sample};
use super::hap::{self, Tex};
use super::still::{self, Samples};
use super::svg::{Drawing, SizeFrom};
use super::timeline::Timeline;
use crate::browse;
use crate::view::Look;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::time::UNIX_EPOCH;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Plain,
    /// amber in the panel: a fault in this file
    Fault,
    /// gray in the panel: the file does not say; the value is the assumption in use
    Assumed,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub label: &'static str,
    pub value: String,
    pub tone: Tone,
}

/// groups are separated by a rule in the panel
pub struct Meta {
    pub groups: Vec<Vec<Row>>,
}

fn row(label: &'static str, value: impl Into<String>, tone: Tone) -> Row {
    Row { label, value: value.into(), tone }
}

impl Meta {
    /// the facts of a file that is open, or is being opened: a file that lists no frames is read through to count
    /// them, if this run has not counted it yet.
    pub fn read(path: &str) -> Result<Meta, String> {
        Meta::read_with(path, &Count::Read { counted: &AtomicUsize::new(0), stop: &AtomicBool::new(false) })
    }

    /// the facts of a file that is only looked at, in the browser: one that would have to be counted is refused.
    pub fn read_known(path: &str) -> Result<Meta, String> {
        Meta::read_with(path, &Count::Known)
    }

    fn read_with(path: &str, count: &Count) -> Result<Meta, String> {
        if still::is_still(path) {
            return still_facts(path);
        }
        let file = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
        let mut input = Input::open(path)?;
        // a sound file by its name, as its cover art comes as a picture; a movie with no picture by its streams
        let video = match input.first_video() {
            Some(video) if !browse::is_sound(path) => video,
            _ => return sound_facts(path, &file, &mut input),
        };
        let tag = ff::fourcc(video.tag);
        // mkv, a fragmented mp4 and frames that vary are counted by reading the whole file (`clip::stored`)
        let (stored, shown) = clip::stored(path, &input, &video, count)?;
        let (count, hidden, all_key) = (stored.len(), stored.iter().filter(|s| s.hidden).count(), stored.iter().all(|s| s.key));
        let (samples, timeline, _) = clip::frames(&video, stored, shown);
        let keys = key_row(&samples);
        let rotation = input.turn(video.index).and_then(|(degrees, mirror)| rotation_row(degrees, mirror));
        // before `probe`, which mixes in what the decoder finds or assumes
        let container = input.color(video.index);
        let audio = input.audio();

        let mut place = place_rows(path, &file);
        place.push(container_row(path, &input));

        let n = timeline.frames();
        let mut frames = match n {
            0 => "not listed up front in this kind of file".to_string(),
            _ => format!("{} · numbered 0 to {}", grouped(n as u64), grouped(n as u64 - 1)),
        };
        if hidden > 0 {
            frames += &format!(" · {} stored, {} hidden by an edit list", grouped(count as u64), grouped(hidden as u64));
        }
        if n > 0 && all_key {
            frames += " · all key frames";
        }
        // up to `max` bytes of the first frame
        let first = |max: usize| samples.first().ok_or_else(|| "no frames listed".to_string()).and_then(|s| bytes(path, &Sample { size: s.size.min(max), ..*s }));
        // the coded stream's profile and level, read by the probe: h.264's and hevc's. prores names its profile in its tag
        let mut profile = None;
        let (codec, depth, alpha, color) = if let Some(variant) = hap_variant(&tag) {
            let (codec, depth) = hap_rows(variant, &tag, first(usize::MAX));
            let alpha = match tag.as_str() {
                "Hap5" | "HapM" => row("alpha", "yes", Tone::Plain),
                "HapA" => row("alpha", "alpha only", Tone::Plain),
                "Hap7" => row("alpha", "hap r does not say. shown as opaque", Tone::Assumed),
                _ => row("alpha", "none", Tone::Plain),
            };
            (codec, depth, alpha, vec![row("color", "hap cannot say. shown as srgb, full range", Tone::Assumed)])
        } else if video.codec_name == "prores" {
            let header = first(PRORES_HEADER).and_then(|raw| prores_header(&raw));
            let profile = prores_profile(&tag);
            let codec = row("codec", format!("{} · {tag}", profile.map_or("prores".to_string(), |p| format!("prores {}", p.0))), Tone::Plain);
            let depth = match profile {
                Some((_, bits, chroma)) => row("bit depth", format!("{bits}-bit · {chroma} · nominal for this profile"), Tone::Plain),
                None => row("bit depth", "prores stores none, and this profile's nominal depth is not known", Tone::Assumed),
            };
            let alpha = match &header {
                Ok((_, 0)) => row("alpha", "none", Tone::Plain),
                Ok((_, 1)) => row("alpha", "yes · 8-bit in file", Tone::Plain),
                Ok((_, 2)) => row("alpha", "yes · 16-bit in file", Tone::Plain),
                Ok((_, other)) => row("alpha", format!("unknown alpha type {other} in the frame header"), Tone::Fault),
                Err(why) => row("alpha", why.clone(), Tone::Fault),
            };
            // the decoder takes a tag from the frame header when it names a color (0, 2 and 3 do not: rdd 36), and the
            // container's otherwise. the range it never reads: it is always video range
            let tags: [i32; 3] = std::array::from_fn(|i| match &header {
                Ok((h, _)) if !matches!(h[i], 0 | 2 | 3) => h[i] as i32,
                _ => container[i],
            });
            (codec, depth, alpha, vec![color_row(tags, video.height), row("range", "not stated in file. shown as video range", Tone::Assumed)])
        } else if video.codec_name == "dnxhd" {
            let header = first(KLV_MAX + DNX_HEADER).and_then(|raw| dnx_header(klv_value(&raw)));
            let name = header.as_ref().map_or_else(|_| "dnx".to_string(), |h| dnx_profile(h.cid));
            // mxf names a codec by a label of its own, not a four-letter tag
            let codec = row("codec", if video.tag == 0 { name } else { format!("{name} · {tag}") }, Tone::Plain);
            let (depth, alpha, matrix) = match &header {
                Ok(h) => (
                    row("bit depth", format!("{}-bit · {}", h.bits, if !h.full_chroma { "4:2:2" } else if h.rgb { "rgb" } else { "4:4:4" }), Tone::Plain),
                    if h.alpha { row("alpha", "in the file, not decoded yet. shown as opaque", Tone::Assumed) } else { row("alpha", "none", Tone::Plain) },
                    h.matrix,
                ),
                Err(why) => (row("bit depth", why.clone(), Tone::Fault), row("alpha", why.clone(), Tone::Fault), 2),
            };
            // the decoder takes the matrix from the frame header alone; primaries, transfer and range are the
            // container's (mov's aclr and colr, mxf's descriptor)
            let range = match container[3] {
                1 => row("range", "video", Tone::Plain),
                2 => row("range", "full", Tone::Plain),
                _ => row("range", "not stated in file. shown as video range", Tone::Assumed),
            };
            let rgb = header.as_ref().is_ok_and(|h| h.rgb);
            (codec, depth, alpha, vec![color_row_of([container[0], container[1], matrix], video.height, rgb), range])
        } else {
            let probed = match video.codec_name.as_str() {
                "h264" | "hevc" => input.probe(),
                _ => Err("not read for this codec yet".to_string()),
            };
            if probed.is_ok() {
                profile = Some(profile_row(&video.codec_name, input.profile(video.index)));
            }
            let codec = clip::codec_name(&video).map_or_else(|| video.codec_name.clone(), str::to_string);
            let depth = match probed.and_then(|()| input.depth(video.index).ok_or_else(|| "not read: the decoder named no pixel format".to_string())) {
                Ok((bits, shift)) => row("bit depth", format!("{bits}-bit · {}", chroma(shift)), Tone::Plain),
                Err(why) => row("bit depth", why, Tone::Assumed),
            };
            // after the probe: the container's tags, overridden by the stream's where it has them
            let stream = input.color(video.index);
            let range = match stream[3] {
                2 => row("range", "full", Tone::Plain),
                // hevc's decoder says video range for a stream that does not say, so only the container makes that a fact
                1 if container[3] == 1 || video.codec_name != "hevc" => row("range", "video", Tone::Plain),
                _ => row("range", "not stated in file. shown as video range", Tone::Assumed),
            };
            let tags = [stream[0], stream[1], stream[2]];
            // mkv names a codec by an id of its own, not a four-letter tag
            let codec = if video.tag == 0 { codec } else { format!("{codec} · {tag}") };
            (row("codec", codec, Tone::Plain), depth, row("alpha", "not read for this codec yet. shown as opaque", Tone::Assumed), vec![color_row(tags, video.height), range])
        };
        let length = timeline.step().map(|step| {
            let frame = step as f64 * timeline.time_base.0 as f64 / timeline.time_base.1 as f64;
            (n as f64 * frame, frame)
        });
        // worked out, not read from the file's own summary: the bytes the file stores for the frames shown, and all
        // of the file's bytes, over the picture's length
        let rate = match length {
            Some((seconds, _)) if n > 0 => {
                let stored: u64 = samples.iter().filter(|s| !s.hidden).map(|s| s.size as u64).sum();
                row("bit rate", bit_rates(stored, file.len(), seconds), Tone::Plain)
            }
            _ => row("bit rate", "not worked out: the picture has no one length to take it over", Tone::Assumed),
        };
        let mut picture = vec![codec];
        picture.extend(profile);
        picture.extend([row("size", format!("{} × {}", video.width, video.height), Tone::Plain), aspect_row(input.pixel_aspect(video.index), video.width, video.height)]);
        picture.extend(rotation);
        picture.extend([rate_row(&timeline), row("frames", frames, Tone::Plain)]);
        picture.extend(keys);
        picture.extend([duration_row(&timeline), rate, depth, alpha]);
        picture.extend(color);

        let mut sound: Vec<Row> = audio
            .iter()
            .map(|a| {
                let base = format!("{} · {} kHz · {} ch", a.codec_name, decimal(a.sample_rate as f64 / 1000.0, 3), a.channels);
                match (a.seconds, length) {
                    // the margin keeps float error from hiding a difference of exactly one frame
                    (Some(s), Some((picture, frame))) if (s - picture).abs() >= frame - 1e-9 => {
                        let off = decimal((s - picture).abs() / frame, 1);
                        row("audio", format!("{base} · {s:.3} s, {off} frames {} than the picture", if s < picture { "shorter" } else { "longer" }), Tone::Fault)
                    }
                    _ => row("audio", base, Tone::Plain),
                }
            })
            .collect();
        if sound.is_empty() {
            sound.push(row("audio", "none", Tone::Plain));
        }
        // ffmpeg's own read of a quicktime timecode track, for now: the design wants ours, of the tmcd track in both forms
        let timecode = timecode_tag(&input, video.index);
        sound.push(match timecode {
            Some(tc) if tc.contains(';') => row("timecode", format!("{tc} · drop-frame"), Tone::Plain),
            Some(tc) => row("timecode", tc, Tone::Plain),
            None => row("timecode", "none in file: counted from 00:00:00:00", Tone::Assumed),
        });
        Ok(Meta { groups: vec![place, picture, sound] })
    }

    /// for "copy all": one "label: value" line per row, a blank line between groups
    pub fn text(&self) -> String {
        self.groups.iter().map(|g| g.iter().map(|r| format!("{}: {}\n", r.label, r.value)).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    /// a sound file's peak, once its waveform has been read (each channel's highest sample, in dBFS), or why it was not:
    /// a row of its own after the sound's others, in place of the one before. a channel that clips is a fault in the
    /// file.
    pub fn set_peak(&mut self, peak: Result<&[f32], &str>) {
        let said = match peak {
            Ok(peak) => {
                let clips = peak.iter().any(|&db| db >= crate::sound::db(crate::sound::CLIP));
                let each: Vec<String> = peak.iter().map(|db| format!("{db:.1}")).collect();
                row("peak", format!("{} dBFS{}", each.join(" · "), if clips { " · clips" } else { "" }), if clips { Tone::Fault } else { Tone::Plain })
            }
            Err(why) => row("peak", why, Tone::Assumed),
        };
        let Some(group) = self.groups.last_mut() else { return };
        group.retain(|row| row.label != "peak");
        group.push(said);
    }

    /// a sound file whose header does not state its length, or states one its sound does not have, once its waveform
    /// has counted its samples: the duration is the count, said as counted.
    pub fn set_counted(&mut self, samples: u64, rate: u32) {
        let said = format!("{} · {} samples, counted", clock((samples as f64 * 1000.0 / rate.max(1) as f64).round() as i128), grouped(samples));
        if let Some(row) = self.groups.iter_mut().flatten().find(|row| row.label == "duration") {
            (row.value, row.tone) = (said, Tone::Plain);
        }
    }

    pub fn faults(&self) -> usize {
        self.groups.iter().flatten().filter(|r| r.tone == Tone::Fault).count()
    }
}

/// the stored bytes of one sample.
/// a still, or the numbered run it is a frame of: what its own file says, and what the folder's listing says of the run.
fn still_facts(path: &str) -> Result<Meta, String> {
    let file = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
    let image = still::facts(path)?;
    let place = place_rows(path, &file);
    if let Some(drawing) = image.drawing {
        return Ok(Meta { groups: vec![place, drawing_rows(&image, drawing)] });
    }
    let mut picture = vec![row("codec", image.codec, Tone::Plain), row("size", format!("{} × {}", image.width, image.height), Tone::Plain)];
    if let Some(run) = clip::run_of(Path::new(path)) {
        picture.push(row("sequence", format!("{} · {} frames · this file is frame {}", run.name, grouped(run.frames as u64), run.at), Tone::Plain));
        if !run.missing.is_empty() {
            let first: Vec<String> = run.missing.iter().take(8).map(|f| f.to_string()).collect();
            let more = if run.missing.len() > 8 { " and more" } else { "" };
            let have = if run.missing.len() == 1 { "frame has" } else { "frames have" };
            picture.push(row("missing", format!("{} {have} no file: {}{more}", run.missing.len(), first.join(", ")), Tone::Fault));
        }
        picture.push(match image.rate {
            Some(rate) => row("frame rate", crate::media::clip::rate_said(rate), Tone::Plain),
            // the rate it plays at is the player's to say (the metadata panel's "plays at"): the setting's, or one set
            None => row("frame rate", "none in file", Tone::Assumed),
        });
    }
    picture.push(row(
        "bit depth",
        match image.samples {
            Samples::U8 => "8-bit".to_string(),
            Samples::U16 => format!("{}-bit", image.bits),
            Samples::F32 => format!("{}-bit float", image.bits),
        },
        Tone::Plain,
    ));
    picture.push(row("alpha", if image.has_alpha { "yes" } else { "none" }, Tone::Plain));
    picture.push(match (image.color, image.samples) {
        (still::Color::Stated(said), _) => row("color", format!("{said} · stated in file. shown as stored"), Tone::Plain),
        (still::Color::Unstated, _) => row("color", "none stated in file. shown as stored", Tone::Assumed),
        (_, Samples::F32) => row("color", "linear light. shown through the srgb curve", Tone::Assumed),
        _ => row("color", "could not be read from this file. shown as stored", Tone::Assumed),
    });
    Ok(Meta { groups: vec![place, picture] })
}

/// a drawing's facts: what it states of its size, and the size the picture was drawn at, which is eyepiece's choice.
/// it has no bit depth of its own, and its colors are srgb by svg's own definition
fn drawing_rows(image: &still::Image, drawing: Drawing) -> Vec<Row> {
    let (w, h) = (decimal(drawing.size.0 as f64, 2), decimal(drawing.size.1 as f64, 2));
    let stated = match drawing.from {
        SizeFrom::Stated => format!("it states {w} × {h}, by its width and height"),
        SizeFrom::ViewBox => format!("it states no size; its viewbox is {w} × {h}"),
        SizeFrom::Drawn => format!("it states no size or viewbox; what it draws spans {w} × {h}"),
    };
    let reduced = if drawing.reduced { ". drawn smaller than usual: it asks for more drawing than one picture may take" } else { "" };
    vec![
        row("codec", "svg · a vector drawing", Tone::Plain),
        row("size", format!("{} × {} · drawn at this size: a drawing has no pixels. {stated}{reduced}", image.width, image.height), Tone::Assumed),
        row("bit depth", "none: a drawing. drawn in 8 bits", Tone::Assumed),
        row("alpha", "yes · clear where nothing is drawn", Tone::Plain),
        row("color", "srgb, as svg defines it", Tone::Plain),
    ]
}

/// where a file is and what the system says of it: its name and size, when it was written, its path
fn place_rows(path: &str, file: &std::fs::Metadata) -> Vec<Row> {
    let name = Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
    let modified = file.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    vec![
        row("file", format!("{name} · {}", size(file.len())), Tone::Plain),
        row("modified", modified.map_or_else(|| "not known".to_string(), |d| utc(d.as_secs() as i64)), Tone::Plain),
        row("path", std::path::absolute(path).map_or_else(|_| path.to_string(), |p| p.display().to_string()), Tone::Plain),
    ]
}

fn container_row(path: &str, input: &Input) -> Row {
    let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    row("container", container_name(&input.format_name(), &ext), Tone::Plain)
}

/// a sound file's first sound stream, as its file describes it: what the container states before the probe (its
/// length), and what the stream's own headers say after it (an mp3's rate and channels are in its frames)
struct Heard {
    sound: ff::Sound,
    /// the length the file states, in the stream's units. without it, ffmpeg's own estimate of the file's length in
    /// seconds, and whether that came from the bit rate
    stated: Option<i64>,
    about: Option<(f64, bool)>,
    profile: Option<String>,
}

fn hear(path: &str, input: &mut Input) -> Result<Heard, String> {
    let stream = input.first_audio().ok_or_else(|| format!("{path}: no picture or sound in this file"))?;
    let stated = input.sound(stream).duration;
    input.probe()?;
    Ok(Heard { sound: input.sound(stream), stated, about: input.file_length(), profile: input.profile(stream).0 })
}

impl Heard {
    /// its exact length, in seconds and, where the container counts in samples, in samples
    fn exact(&self) -> Option<(f64, Option<i64>)> {
        let (num, den) = self.sound.time_base;
        let units = self.stated.filter(|_| num > 0 && den > 0)?;
        let samples = (num == 1 && den == self.sound.sample_rate as i64).then_some(units);
        Some((units as f64 * num as f64 / den as f64, samples))
    }

    /// the duration as the panel says it: to the millisecond with its samples where the file states it, else ffmpeg's
    /// estimate to the second, labeled
    fn duration(&self) -> (String, Tone) {
        match (self.exact(), self.about) {
            (Some((seconds, Some(n))), _) => (format!("{} · {} samples", clock((seconds * 1000.0).round() as i128), grouped(n as u64)), Tone::Plain),
            (Some((seconds, None)), _) => (clock((seconds * 1000.0).round() as i128), Tone::Plain),
            (None, Some((seconds, from_rate))) => {
                let about = clock((seconds.round() * 1000.0) as i128);
                (format!("about {}{}", about.trim_end_matches(".000"), if from_rate { ", from the bit rate" } else { ": the file does not state its length" }), Tone::Assumed)
            }
            (None, None) => ("not stated in file".to_string(), Tone::Assumed),
        }
    }

    /// the codec, with the bits a sample where the stream states them: pcm by its codec, a lossless codec by its header
    fn codec(&self) -> String {
        let name = &self.sound.codec_name;
        if let Some(rest) = name.strip_prefix("pcm_") {
            let bits: String = rest.chars().skip(1).take_while(char::is_ascii_digit).collect();
            let kind = match rest.chars().next() {
                Some('s') => "signed",
                Some('u') => "unsigned",
                Some('f') => "float",
                _ => "",
            };
            return if bits.is_empty() || kind.is_empty() { format!("pcm · {rest}") } else { format!("pcm · {bits}-bit {kind}") };
        }
        match (self.profile.as_deref(), self.sound.bits) {
            (_, bits) if bits > 0 && matches!(name.as_str(), "flac" | "alac" | "wavpack" | "tta") => format!("{name} · {bits}-bit"),
            (Some(profile), _) => format!("{name} · {profile}"),
            _ => name.clone(),
        }
    }

    /// how many channels and how they are laid out, where the file names a layout
    fn channels(&self) -> (String, Tone) {
        let n = self.sound.channels;
        match (&self.sound.layout, n) {
            (_, 0) => ("not stated in file".to_string(), Tone::Assumed),
            (Some(layout), _) => (format!("{n} · {layout}"), Tone::Plain),
            (None, 1) => ("1 · mono".to_string(), Tone::Plain),
            (None, 2) => ("2 · no layout named in file. taken as stereo".to_string(), Tone::Assumed),
            (None, _) => (format!("{n} · no layout named in file. taken as discrete channels"), Tone::Assumed),
        }
    }
}

/// a sound file's facts, or a movie's with no picture: no picture rows, and its length labeled where the file does not
/// state it. read from its header and first packets, as a video's codec is.
fn sound_facts(path: &str, file: &std::fs::Metadata, input: &mut Input) -> Result<Meta, String> {
    let heard = hear(path, input)?;
    let mut place = place_rows(path, file);
    place.push(container_row(path, input));
    let rate = match heard.exact() {
        Some((seconds, _)) if seconds > 0.0 => row("bit rate", format!("file {}", bit_rate(file.len(), seconds)), Tone::Plain),
        _ => row("bit rate", "not worked out: the file does not state its length", Tone::Assumed),
    };
    let (duration, tone) = heard.duration();
    let (channels, layout) = heard.channels();
    let sound = vec![
        row("codec", heard.codec(), Tone::Plain),
        match heard.sound.sample_rate {
            0 => row("sample rate", "not stated in file", Tone::Assumed),
            rate => row("sample rate", format!("{} Hz", grouped(rate as u64)), Tone::Plain),
        },
        row("channels", channels, layout),
        row("duration", duration, tone),
        rate,
    ];
    Ok(Meta { groups: vec![place, sound] })
}

/// a sample rate as a played folder's list says it in place of a clip's frame rate: "48 kHz", "44.1 kHz".
pub fn khz(rate: u32) -> String {
    format!("{} kHz", decimal(rate as f64 / 1000.0, 3))
}

fn bytes(path: &str, s: &Sample) -> Result<Vec<u8>, String> {
    let mut raw = vec![0u8; s.size];
    ff::read_at(&ff::open_shared(path)?, &mut raw, s.pos).map_err(|e| format!("{path}: {e}"))?;
    Ok(raw)
}

/// the codec and bit depth rows of a hap clip, from its first frame's sections.
fn hap_rows(variant: &str, tag: &str, first: Result<Vec<u8>, String>) -> (Row, Row) {
    let layers = first.and_then(|raw| hap::parse(&raw).map(|layers| layers.iter().map(|l| (l.tex, l.chunks.len())).collect::<Vec<_>>()));
    let layers = match layers {
        Ok(layers) => layers,
        Err(why) => return (row("codec", format!("{variant} · {tag} · first frame unreadable: {why}"), Tone::Fault), row("bit depth", "not read: first frame unreadable", Tone::Plain)),
    };
    let chunks = layers.iter().map(|l| l.1.to_string()).collect::<Vec<_>>().join(" + ");
    let chunks = if layers.iter().all(|l| l.1 == 1) { format!("{chunks} chunk: decodes on one core") } else { format!("{chunks} chunks") };
    let bits = if layers.iter().any(|l| matches!(l.0, Tex::Bc6u | Tex::Bc6s)) { "16-bit half float" } else { "8-bit" };
    let textures = layers.iter().map(|l| texture(l.0)).collect::<Vec<_>>().join(" + ");
    (row("codec", format!("{variant} · {tag} · {chunks}"), Tone::Plain), row("bit depth", format!("{bits} · {textures}"), Tone::Plain))
}

fn texture(tex: Tex) -> &'static str {
    match tex {
        Tex::Bc1 => "bc1",
        Tex::Bc3 => "bc3",
        Tex::YCoCgBc3 => "bc3 scaled ycocg",
        Tex::Bc7 => "bc7",
        Tex::Bc4 => "bc4",
        Tex::Bc6u => "bc6h unsigned",
        Tex::Bc6s => "bc6h signed",
    }
}

/// prores profiles by tag: the name, and the depth and chroma each is made for. prores stores no depth of its own.
fn prores_profile(tag: &str) -> Option<(&'static str, u32, &'static str)> {
    Some(match tag {
        "apco" => ("422 proxy", 10, "4:2:2"),
        "apcs" => ("422 lt", 10, "4:2:2"),
        "apcn" => ("422", 10, "4:2:2"),
        "apch" => ("422 hq", 10, "4:2:2"),
        "ap4h" => ("4444", 12, "4:4:4"),
        "ap4x" => ("4444 xq", 12, "4:4:4"),
        _ => return None,
    })
}

/// the bytes of a prores frame that hold what `prores_header` reads.
const PRORES_HEADER: usize = 28;

/// the bytes of a dnx frame that hold what `dnx_header` reads.
const DNX_HEADER: usize = 0x2d;

/// the most bytes of key and length an mxf element (klv) puts before its value: a 16-byte key and a 9-byte length.
const KLV_MAX: usize = 25;

/// the value of an mxf element, where a frame's place in an mxf file is its element's, else the bytes as they are.
fn klv_value(raw: &[u8]) -> &[u8] {
    if !raw.starts_with(&[0x06, 0x0e, 0x2b, 0x34]) || raw.len() < 17 {
        return raw;
    }
    // a length under 128 is its own byte; else the byte says how many bytes hold it
    let start = 17 + if raw[16] < 0x80 { 0 } else { (raw[16] & 0x7f) as usize };
    raw.get(start..).unwrap_or(raw)
}

/// what a dnx frame header states, laid out as ffmpeg's dnxhddec.c reads it.
struct DnxHeader {
    /// the compression id, which names the profile
    cid: u32,
    bits: u32,
    /// 4:4:4, else 4:2:2
    full_chroma: bool,
    /// a 4:4:4 picture stored as rgb (no color transform)
    rgb: bool,
    alpha: bool,
    /// the matrix as an iso/iec 23091-2 code, as the decoder takes it: 0 for rgb, 2 where the header does not say
    matrix: i32,
}

fn dnx_header(raw: &[u8]) -> Result<DnxHeader, String> {
    let offset = raw.get(2..4).map(|b| u16::from_be_bytes([b[0], b[1]]));
    // dnxhd's two header kinds, or dnxhr's, which names where its data starts
    let known = |o: u16, kind: u8| o == 0x280 && matches!(kind, 1 | 2) || kind == 3 && (0x280..=0x2170).contains(&o) && o % 4 == 0;
    match offset {
        Some(o) if raw.len() >= DNX_HEADER && raw[..2] == [0, 0] && known(o, raw[4]) => {}
        _ => return Err("no dnx frame header in the first frame".into()),
    }
    let bits = match raw[0x21] >> 5 {
        1 => 8,
        2 => 10,
        3 => 12,
        other => return Err(format!("unknown depth {other} in the frame header")),
    };
    let (full_chroma, transformed) = ((raw[0x2c] >> 6) & 1 == 1, raw[0x2c] & 1 == 1);
    let rgb = full_chroma && !transformed;
    let matrix = if rgb { 0 } else { [1, 9, 10, 2][((raw[0x2c] >> 1) & 3) as usize] };
    Ok(DnxHeader { cid: u32::from_be_bytes([raw[0x28], raw[0x29], raw[0x2a], raw[0x2b]]), bits, full_chroma, rgb, alpha: raw[7] & 1 == 1, matrix })
}

/// a dnx profile by its compression id, as dnxhddec.c names them. dnxhd's many ids are its bit rates at each size.
fn dnx_profile(cid: u32) -> String {
    match cid {
        1270 => "dnxhr 444".into(),
        1271 => "dnxhr hqx".into(),
        1272 => "dnxhr hq".into(),
        1273 => "dnxhr sq".into(),
        1274 => "dnxhr lb".into(),
        _ => format!("dnxhd · cid {cid}"),
    }
}

/// a prores frame header's color tags (primaries, transfer, matrix) and its alpha type (0 none, 1 8-bit, 2 16-bit).
/// the frame starts with its size and "icpf"; the header follows, laid out as ffmpeg's proresdec.c reads it.
fn prores_header(raw: &[u8]) -> Result<([u8; 3], u8), String> {
    if raw.len() < PRORES_HEADER || &raw[4..8] != b"icpf" {
        return Err("no prores frame header in the first frame".into());
    }
    Ok(([raw[22], raw[23], raw[24]], raw[25] & 0x0f))
}

fn chroma(shift: (u32, u32)) -> &'static str {
    match shift {
        (1, 1) => "4:2:0",
        (1, 0) => "4:2:2",
        (0, 0) => "4:4:4",
        _ => "other chroma",
    }
}

/// the matrix the player converts with for a tagged matrix, mapped as `dec::Picture::layout` maps it.
/// None: the player uses the usual assumption instead.
fn converts_with(matrix: i32) -> Option<Matrix> {
    match matrix {
        1 => Some(Matrix::Bt709),
        5 | 6 => Some(Matrix::Bt601),
        9 => Some(Matrix::Bt2020),
        _ => None,
    }
}

fn matrix_name(m: Matrix) -> &'static str {
    match m {
        Matrix::Bt601 => "bt.601",
        Matrix::Bt709 => "bt.709",
        Matrix::Bt2020 => "bt.2020",
    }
}

/// the color row from h.273 codes: primaries, transfer, matrix.
fn color_row([primaries, transfer, matrix]: [i32; 3], height: usize) -> Row {
    color_row_of([primaries, transfer, matrix], height, false)
}

/// `rgb`: the picture is planes of rgb, drawn with no matrix
fn color_row_of([primaries, transfer, matrix]: [i32; 3], height: usize, rgb: bool) -> Row {
    let named = |code: i32, names: &[(i32, &str)]| match names.iter().find(|n| n.0 == code) {
        Some(n) => n.1.to_string(),
        None if matches!(code, 2 | 3) => "not stated".to_string(),
        None => format!("code {code}"),
    };
    let rest = format!(
        "primaries {} · transfer {}",
        named(primaries, &[(0, "not stated"), (1, "bt.709"), (5, "bt.470bg"), (6, "smpte 170m"), (9, "bt.2020"), (11, "dci-p3"), (12, "display p3")]),
        named(transfer, &[(0, "not stated"), (1, "bt.709"), (6, "smpte 170m"), (8, "linear"), (13, "srgb"), (14, "bt.2020 10-bit"), (15, "bt.2020 12-bit"), (16, "pq"), (18, "hlg")]),
    );
    let assumed = matrix_name(Matrix::assumed(height));
    if rgb {
        return row("color", format!("rgb · {rest}"), Tone::Plain);
    }
    match converts_with(matrix) {
        Some(_) => row("color", format!("matrix {} · {rest}", named(matrix, &[(1, "bt.709"), (5, "bt.470bg"), (6, "smpte 170m"), (9, "bt.2020 nc")])), Tone::Plain),
        None if matches!(matrix, 2 | 3) => row("color", format!("matrix not stated in file. shown as {assumed} · {rest}"), Tone::Assumed),
        None => row("color", format!("matrix {}, not converted yet: shown as {assumed} · {rest}", named(matrix, &[(0, "rgb"), (10, "bt.2020 c"), (14, "ictcp")])), Tone::Plain),
    }
}

fn rate_row(t: &Timeline) -> Row {
    match (t.rate(), t.derived()) {
        (Some(rate), _) => row("frame rate", crate::media::clip::rate_said(rate), Tone::Plain),
        (None, Some(fps)) => row("frame rate", format!("{} · derived: the file rounds its frames' times to its clock", decimal(fps, 3)), Tone::Assumed),
        (None, None) if t.frames() == 0 => row("frame rate", "not listed up front in this kind of file", Tone::Plain),
        (None, None) if t.frames() == 1 => row("frame rate", "still: one frame", Tone::Plain),
        (None, None) => row("frame rate", "variable: its frames do not all last the same. each is shown for its own time", Tone::Fault),
    }
}

/// shown frames × the frame duration, or the rate derived. the count of frames is the row above's to give.
pub(super) fn duration_row(t: &Timeline) -> Row {
    let n = t.frames();
    let (value, tone) = match (t.step(), t.derived()) {
        (Some(step), _) => {
            let units = n as i128 * step as i128 * t.time_base.0 as i128;
            let den = t.time_base.1 as i128;
            (clock((units * 2000 + den) / (2 * den)), Tone::Plain)
        }
        (None, Some(fps)) => (format!("{} · at the rate derived", clock((n as f64 * 1000.0 / fps).round() as i128)), Tone::Assumed),
        (None, None) if n == 0 => ("not listed up front in this kind of file".to_string(), Tone::Plain),
        (None, None) if n == 1 => ("none: a still".to_string(), Tone::Plain),
        (None, None) => ("not one length: the frames' lengths vary".to_string(), Tone::Plain),
    };
    row("duration", value, tone)
}

/// milliseconds as a length: "1:00:03.600"
fn clock(ms: i128) -> String {
    format!("{}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// a person's name for the container: ffmpeg's name, with the extension to tell quicktime from mp4.
fn container_name(format: &str, ext: &str) -> String {
    let kind = match format {
        f if f.starts_with("mov,") => {
            if matches!(ext, "mov" | "qt") {
                "quicktime"
            } else {
                "mpeg-4"
            }
        }
        "matroska,webm" if ext == "webm" => "webm",
        "matroska,webm" => "matroska",
        other => other,
    };
    format!("{kind} · .{ext}")
}

/// `x` to at most `places` decimals, without trailing zeros.
pub(super) fn decimal(x: f64, places: usize) -> String {
    let s = format!("{x:.places$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// 1234567 as "1,234,567".
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// a picture's shape as people name it: "16:9" when its terms are small, else its width over its height, "2.39:1".
fn shape(width: u64, height: u64) -> String {
    let gcd = |mut a: u64, mut b: u64| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    let g = gcd(width, height).max(1);
    let (w, h) = (width / g, height / g);
    if w <= 32 && h <= 32 {
        format!("{w}:{h}")
    } else {
        format!("{:.2}:1", width as f64 / height as f64)
    }
}

/// the pixel aspect and the shape it gives the picture. the container's word is taken over the stream's, as players
/// take it; where both speak and differ, that is a fault. where neither does, square is assumed. the player draws
/// every pixel square, as stored, and says so when the file asks for another shape. the picture's shape comes first,
/// which is what is looked for; the panel sets what follows the dot in gray (the owner, 2026-12-07).
fn aspect_row((container, stream): (Option<(i32, i32)>, Option<(i32, i32)>), width: usize, height: usize) -> Row {
    let square = |(w, h): (i32, i32)| w == h;
    match (container, stream) {
        (Some(c), Some(s)) if c.0 as i64 * s.1 as i64 != s.0 as i64 * c.1 as i64 => row("aspect", format!("pixels {}:{} in the container, {}:{} in the stream", c.0, c.1, s.0, s.1), Tone::Fault),
        (None, None) => row("aspect", format!("{} as square pixels · pixel shape not stated in file", shape(width as u64, height as u64)), Tone::Assumed),
        (Some(p), _) | (None, Some(p)) if square(p) => row("aspect", format!("{} · square pixels", shape(width as u64, height as u64)), Tone::Plain),
        (Some(p), _) | (None, Some(p)) => {
            let shown = shape(width as u64 * p.0 as u64, height as u64 * p.1 as u64);
            row("aspect", format!("{shown} picture, pixels {}:{} · drawn here with square pixels, as stored", p.0, p.1), Tone::Plain)
        }
    }
}

/// how the file asks the picture to be turned (its display matrix: `ff::rotation`), in the quarter turns clockwise
/// the player makes, as the chip counts them. none when it asks for no change. a turn that is not a quarter is not
/// made, and the row says so.
fn rotation_row(degrees: f64, mirror: bool) -> Option<Row> {
    let value = match Look::upright(degrees, mirror) {
        Some(look) if look == Look::default() => return None,
        Some(look) if mirror && look.turns == 0 => "0° · mirrored as the file asks".to_string(),
        Some(look) if mirror => format!("{}° · mirrored, then turned, as the file asks", look.turns as u32 * 90),
        Some(look) => format!("{}° · turned as the file asks", look.turns as u32 * 90),
        None if degrees.is_finite() => format!("{}° · not a quarter turn: shown as stored", decimal(degrees, 2)),
        None => return Some(row("rotation", "a display matrix that is not a turn: shown as stored", Tone::Fault)),
    };
    Some(row("rotation", value, Tone::Plain))
}

/// the coded stream's profile and level, in the forms the codecs' own documents give: h.264's level 51 is 5.1,
/// hevc's 153 (thirty times the level) is 5.1 too.
fn profile_row(codec: &str, (name, level): (Option<String>, Option<i32>)) -> Row {
    let level = level.map(|l| match codec {
        "hevc" => format!("level {}.{}", l / 30, l % 30 / 3),
        _ => format!("level {}.{}", l / 10, l % 10),
    });
    match (name, level) {
        (Some(name), Some(level)) => row("profile", format!("{name} · {level}"), Tone::Plain),
        (Some(name), None) => row("profile", format!("{name} · the stream states no level"), Tone::Plain),
        (None, Some(level)) => row("profile", format!("not stated in the stream · {level}"), Tone::Plain),
        (None, None) => row("profile", "not stated in the stream", Tone::Assumed),
    }
}

/// how far apart the key frames are, counted in the frames the file stores: none when every frame is one, which
/// the frames row says.
fn key_row(samples: &[Sample]) -> Option<Row> {
    let at: Vec<usize> = samples.iter().enumerate().filter(|(_, s)| s.key).map(|(i, _)| i).collect();
    if at.len() == samples.len() {
        return None;
    }
    let gaps: Vec<usize> = at.windows(2).map(|w| w[1] - w[0]).collect();
    let count = match at.len() {
        1 => "one, the first".to_string(),
        n => format!("{n} in all"),
    };
    Some(match (gaps.iter().min(), gaps.iter().max()) {
        (Some(low), Some(high)) if low == high => row("key frames", format!("every {low} frames · {count}"), Tone::Plain),
        (Some(low), Some(high)) => row("key frames", format!("every {low} to {high} frames · {count}"), Tone::Plain),
        _ => row("key frames", count, Tone::Plain),
    })
}

/// so many bytes over so many seconds, in bits a second to three figures, in decimal units.
fn bit_rate(bytes: u64, seconds: f64) -> String {
    let mut v = bytes as f64 * 8.0 / seconds;
    let mut unit = 0;
    while v >= 999.5 && unit < 3 {
        v /= 1000.0;
        unit += 1;
    }
    let places = if v < 9.995 { 2 } else if v < 99.95 { 1 } else { 0 };
    format!("{v:.places$} {}", ["b/s", "kb/s", "Mb/s", "Gb/s"][unit])
}

/// the picture's bit rate, and the whole file's where that says more (the owner's word, 2026-11-27: in few words).
fn bit_rates(picture: u64, file: u64, seconds: f64) -> String {
    let (picture, file) = (bit_rate(picture, seconds), bit_rate(file, seconds));
    if picture == file { picture } else { format!("picture {picture} · file {file}") }
}

/// a file size in decimal units to three figures: "4.82 GB", "512 B". no count of bytes beside it (the owner,
/// 2026-12-08).
pub fn size(bytes: u64) -> String {
    let mut v = bytes as f64;
    let mut unit = 0;
    while v >= 1000.0 && unit < 4 {
        v /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        return format!("{bytes} B");
    }
    let places = if v < 10.0 { 2 } else if v < 100.0 { 1 } else { 0 };
    format!("{v:.places$} {}", ["", "KB", "MB", "GB", "TB"][unit])
}

/// seconds since 1970 as a utc date and time. the os's time zone is not read: that needs a system call per os.
fn utc(secs: i64) -> String {
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // days to a civil date (howard hinnant's algorithm), with years starting in march so leap days fall last
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    format!("{year}-{month:02}-{day:02} {:02}:{:02}:{:02} utc", rest / 3600, rest / 60 % 60, rest % 60)
}

/// the file's own timecode as written, in ffmpeg's read of it: the picture's stream's, else any stream's, else the
/// container's.
pub fn timecode_tag(input: &Input, video: usize) -> Option<String> {
    std::iter::once(Some(video)).chain((0..input.streams()).map(Some)).chain([None]).find_map(|s| input.tag(s, "timecode"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(name: &str) -> Meta {
        Meta::read(&format!("{}/tests/media/{name}", env!("CARGO_MANIFEST_DIR"))).expect(name)
    }

    /// the value and tone of the first row with this label.
    fn get<'a>(m: &'a Meta, label: &str) -> (&'a str, Tone) {
        let r = m.groups.iter().flatten().find(|r| r.label == label).unwrap_or_else(|| panic!("no {label} row"));
        (r.value.as_str(), r.tone)
    }

    /// the bit rate is worked out from what the file stores, to three figures. a clip whose frames have no one
    /// length has none to take it over, and says so.
    /// the peak joins the sound's rows once the waveform is read, takes the place of what stood before, and a channel
    /// that clips is a fault in the file
    #[test]
    fn a_sound_files_peak_is_one_row_and_a_clip_is_a_fault() {
        let mut meta = Meta { groups: vec![Vec::new(), vec![row("codec", "pcm · 16-bit signed", Tone::Plain)]] };
        meta.set_peak(Err("read with the waveform, on a local disk only"));
        meta.set_peak(Ok(&[-0.34, -1.25]));
        let peak: Vec<_> = meta.groups[1].iter().filter(|row| row.label == "peak").map(|row| (row.value.as_str(), row.tone)).collect();
        assert_eq!(peak, [("-0.3 · -1.2 dBFS", Tone::Plain)]);
        assert_eq!(meta.faults(), 0);
        meta.set_peak(Ok(&[0.0, -6.0]));
        assert_eq!(meta.faults(), 1);
        // a length the header did not state is said as counted
        meta.groups[1].push(row("duration", "about 0:00:01, from the bit rate", Tone::Assumed));
        meta.set_counted(50_159, 48_000);
        assert!(meta.groups[1].iter().any(|row| (row.value.as_str(), row.tone) == ("0:00:01.045 · 50,159 samples, counted", Tone::Plain)));
        assert!(meta.groups[1].iter().any(|row| row.value == "0.0 · -6.0 dBFS · clips"));
    }

    #[test]
    fn the_bit_rate_is_the_stored_bytes_over_the_length() {
        assert_eq!([bit_rate(125_000, 1.0), bit_rate(1_250_000, 0.5), bit_rate(999, 8.0), bit_rate(23_000_000_000, 10.0)], ["1.00 Mb/s", "20.0 Mb/s", "999 b/s", "18.4 Gb/s"]);
        let m = read("hap_64.mov");
        let (said, tone) = get(&m, "bit rate");
        assert!(tone == Tone::Plain && said.starts_with("picture ") && said.contains("b/s · file "), "{said}");
        // in few words (the owner's word, 2026-11-27): the file's rate only where it says more than the picture's
        assert_eq!([bit_rates(125_000, 125_100, 1.0), bit_rates(125_000, 250_000, 1.0)], ["1.00 Mb/s", "picture 1.00 Mb/s · file 2.00 Mb/s"]);
        assert_eq!(get(&read("h264_vfr_64.mp4"), "bit rate").1, Tone::Assumed);
    }

    /// the shape a pixel aspect gives, the profile and level in the codecs' own forms, and how far apart key frames
    /// are, each as the file states it; what it does not state is labeled, and a container and a stream that
    /// disagree are a fault.
    #[test]
    fn aspect_profile_and_key_frames_say_what_the_file_says() {
        assert_eq!([shape(1920, 1080), shape(64, 64), shape(4096, 2160), shape(1440 * 4, 1080 * 3)], ["16:9", "1:1", "1.90:1", "16:9"]);
        let aspect = |c, s, w, h| {
            let r = aspect_row((c, s), w, h);
            (r.value, r.tone)
        };
        assert_eq!(aspect(None, None, 1920, 1080), ("16:9 as square pixels · pixel shape not stated in file".to_string(), Tone::Assumed));
        assert_eq!(aspect(None, Some((1, 1)), 1920, 1080), ("16:9 · square pixels".to_string(), Tone::Plain));
        assert_eq!(aspect(Some((4, 3)), None, 1440, 1080).0, "16:9 picture, pixels 4:3 · drawn here with square pixels, as stored");
        assert_eq!(aspect(Some((4, 3)), Some((8, 6)), 1440, 1080).1, Tone::Plain);
        assert_eq!(aspect(Some((4, 3)), Some((1, 1)), 1440, 1080).1, Tone::Fault);
        assert_eq!(profile_row("h264", (Some("high".into()), Some(51))).value, "high · level 5.1");
        assert_eq!(profile_row("hevc", (Some("main 10".into()), Some(153))).value, "main 10 · level 5.1");
        assert_eq!(profile_row("h264", (None, None)).tone, Tone::Assumed);
        let samples = |keys: &[bool]| keys.iter().map(|&key| Sample { pos: 0, size: 1, time: 0, key, hidden: false }).collect::<Vec<_>>();
        assert!(key_row(&samples(&[true; 5])).is_none(), "every frame a key frame is the frames row's to say");
        assert_eq!(key_row(&samples(&[true, false, false, true, false, false, true, false])).unwrap().value, "every 3 frames · 3 in all");
        assert_eq!(key_row(&samples(&[true, false, true, false, false, true])).unwrap().value, "every 2 to 3 frames · 3 in all");
        assert_eq!(key_row(&samples(&[true, false, false])).unwrap().value, "one, the first");
        let m = read("h264_320.mp4");
        assert_eq!((get(&m, "profile").0, get(&m, "key frames").0), ("high · level 1.3", "every 8 frames · 3 in all"));
    }

    /// a file that asks to be turned (a phone held upright stores its picture on its side) says by how much, in the
    /// quarter turns clockwise the player makes, as the chip counts them. its size is still the file's, as stored. a
    /// file that asks nothing has no row.
    #[test]
    fn rotation_is_what_the_file_asks_and_the_player_does() {
        for (name, said) in [("h264_320_turn90.mp4", "90° · turned as the file asks"), ("h264_320_turn180.mp4", "180° · turned as the file asks"), ("h264_320_turn270.mp4", "270° · turned as the file asks")] {
            let m = read(name);
            assert_eq!((get(&m, "rotation"), get(&m, "size").0), ((said, Tone::Plain), "320 × 180"), "{name}");
        }
        assert!(read("h264_320.mp4").groups.iter().flatten().all(|r| r.label != "rotation"));
        let said = |degrees: f64, mirror: bool| rotation_row(degrees, mirror).map(|r| (r.value, r.tone));
        assert_eq!(said(0.0, false), None, "a matrix that changes nothing");
        assert_eq!(said(90.0, true), Some(("90° · mirrored, then turned, as the file asks".to_string(), Tone::Plain)));
        assert_eq!(said(0.0, true), Some(("0° · mirrored as the file asks".to_string(), Tone::Plain)), "a mirror alone");
        assert_eq!(said(45.0, false), Some(("45° · not a quarter turn: shown as stored".to_string(), Tone::Plain)));
        assert_eq!(said(f64::NAN, false).map(|s| s.1), Some(Tone::Fault));
    }

    #[test]
    fn hap_says_its_variant_chunks_and_texture() {
        let m = read("hap_64.mov");
        assert_eq!(get(&m, "codec"), ("hap · Hap1 · 2 chunks", Tone::Plain));
        assert_eq!(get(&m, "size"), ("64 × 64", Tone::Plain));
        assert_eq!(get(&m, "frames"), ("3 · numbered 0 to 2 · all key frames", Tone::Plain));
        assert_eq!(get(&m, "bit depth"), ("8-bit · bc1", Tone::Plain));
        assert_eq!(get(&m, "alpha"), ("none", Tone::Plain));
        assert_eq!(get(&m, "color").1, Tone::Assumed);
        assert!(m.groups.iter().flatten().all(|r| r.label != "range"));
        assert_eq!(get(&m, "container"), ("quicktime · .mov", Tone::Plain));

        let m = read("hapq_64.mov");
        // the file's own ratio, unreduced, then its decimal
        assert_eq!(get(&m, "frame rate"), ("59.94", Tone::Plain));
        assert_eq!(get(&m, "duration"), ("0:00:00.050", Tone::Plain));
        assert_eq!(get(&m, "codec"), ("hap q · HapY · 4 chunks", Tone::Plain));
        assert_eq!(get(&m, "bit depth"), ("8-bit · bc3 scaled ycocg", Tone::Plain));

        let m = read("hapalpha_64.mov");
        assert_eq!(get(&m, "codec"), ("hap alpha · Hap5 · 1 chunk: decodes on one core", Tone::Plain));
        assert_eq!(get(&m, "alpha"), ("yes", Tone::Plain));
        assert_eq!(m.faults(), 0);
    }

    #[test]
    fn frames_an_edit_list_hides_are_counted_apart() {
        let m = read("h264_cut_320.mp4");
        assert_eq!(get(&m, "frames"), ("18 · numbered 0 to 17 · 24 stored, 6 hidden by an edit list", Tone::Plain));
        assert_eq!(get(&m, "frame rate"), ("30", Tone::Plain));
        assert_eq!(get(&m, "duration"), ("0:00:00.600", Tone::Plain));
        assert_eq!(get(&m, "codec"), ("h.264 · avc1", Tone::Plain));
        assert_eq!(get(&m, "bit depth"), ("8-bit · 4:2:0", Tone::Plain));
        assert_eq!(get(&m, "container"), ("mpeg-4 · .mp4", Tone::Plain));
        // nothing reads alpha from h.264 yet, and it says so
        assert_eq!(get(&m, "alpha").1, Tone::Assumed);
    }

    /// dnx states its profile (by compression id), depth, chroma, alpha and matrix in each frame's header, as
    /// dnxhddec.c reads them. the range is the container's (mov's aclr, mxf's descriptor)
    #[test]
    fn dnx_says_what_its_frame_header_says() {
        assert_eq!([1235, 1237, 1256, 1270, 1271, 1272, 1273, 1274].map(dnx_profile), ["dnxhd · cid 1235", "dnxhd · cid 1237", "dnxhd · cid 1256", "dnxhr 444", "dnxhr hqx", "dnxhr hq", "dnxhr sq", "dnxhr lb"]);
        assert!(dnx_header(&[0u8; 20]).is_err());

        let m = read("dnxhr_hqx_256.mov");
        assert_eq!(get(&m, "codec"), ("dnxhr hqx · AVdh", Tone::Plain));
        assert_eq!(get(&m, "bit depth"), ("10-bit · 4:2:2", Tone::Plain));
        assert_eq!(get(&m, "alpha"), ("none", Tone::Plain));
        assert_eq!(get(&m, "range"), ("video", Tone::Plain));
        assert!(get(&m, "color").0.starts_with("matrix bt.709 · "), "{}", get(&m, "color").0);

        let m = read("dnxhr444_256.mov");
        assert_eq!((get(&m, "codec").0, get(&m, "bit depth").0), ("dnxhr 444 · AVdh", "10-bit · 4:4:4"));
        let m = read("dnxhr444_rgb_256.mov");
        assert_eq!(get(&m, "bit depth").0, "10-bit · rgb");
        assert_eq!(get(&m, "color"), ("rgb · primaries not stated · transfer not stated", Tone::Plain));

        // mxf names no four-letter tag
        let m = read("dnxhr_lb_256.mxf");
        assert_eq!((get(&m, "codec").0, get(&m, "bit depth").0, get(&m, "range").0), ("dnxhr lb", "8-bit · 4:2:2", "video"));
        assert!(get(&m, "frames").0.starts_with("3 · numbered 0 to 2"), "{}", get(&m, "frames").0);
        assert!(get(&m, "timecode").0.starts_with("01:00:00:00"), "{}", get(&m, "timecode").0);
        // 120 lines, stored in the mxf as 128
        assert_eq!(get(&read("dnxhr_lb_atom_256.mxf"), "size").0, "256 × 120");
        // mxf is probed on opening: what is read after that is still the file's
        let m = read("dnxhr_lb_256.mxf");
        assert_eq!((get(&m, "aspect").0, get(&m, "audio").0), ("16:9 · square pixels", "pcm_s24le · 48 kHz · 1 ch"));
        // op-atom: the frame header read past each frame's klv key, and no sound in the picture's file
        let m = read("dnxhr_lb_atom_256.mxf");
        assert_eq!((get(&m, "codec").0, get(&m, "bit depth").0, get(&m, "audio").0), ("dnxhr lb", "8-bit · 4:2:2", "none"));
    }

    #[test]
    fn prores_depth_is_nominal_and_alpha_comes_from_the_frame_header() {
        let raw = {
            let path = format!("{}/tests/media/prores_64.mov", env!("CARGO_MANIFEST_DIR"));
            let input = Input::open(&path).unwrap();
            let first = input.samples(input.first_video().unwrap().index)[0];
            bytes(&path, &first).unwrap()
        };
        // the header is where proresdec.c says: it holds the picture's size at these offsets
        assert_eq!((u16::from_be_bytes([raw[16], raw[17]]), u16::from_be_bytes([raw[18], raw[19]])), (64, 64));
        assert_eq!(prores_header(&raw).unwrap().1, 0);
        assert!(prores_header(&raw[..20]).is_err());

        let m = read("prores_64.mov");
        assert_eq!(get(&m, "codec"), ("prores 422 hq · apch", Tone::Plain));
        assert_eq!(get(&m, "bit depth"), ("10-bit · 4:2:2 · nominal for this profile", Tone::Plain));
        assert_eq!(get(&m, "alpha"), ("none", Tone::Plain));
        // prores has no range field: what ffmpeg reports is a constant in its decoder
        assert_eq!(get(&m, "range"), ("not stated in file. shown as video range", Tone::Assumed));
        assert_eq!(get(&m, "color"), ("matrix not stated in file. shown as bt.601 · primaries not stated · transfer not stated", Tone::Assumed));

        let m = read("prores4444_64.mov");
        assert_eq!(get(&m, "codec"), ("prores 4444 · ap4h", Tone::Plain));
        assert_eq!(get(&m, "bit depth"), ("12-bit · 4:4:4 · nominal for this profile", Tone::Plain));
        assert_eq!(get(&m, "alpha"), ("yes · 16-bit in file", Tone::Plain));
        assert_eq!(get(&m, "color"), ("matrix bt.709 · primaries bt.709 · transfer bt.709", Tone::Plain));
    }

    #[test]
    fn color_is_what_the_file_tags_or_the_assumption_in_use() {
        // tagged in the stream alone, which only the probe reads
        let path = format!("{}/tests/media/h264_vui709_64.mp4", env!("CARGO_MANIFEST_DIR"));
        let input = Input::open(&path).unwrap();
        assert_eq!(input.color(input.first_video().unwrap().index), [2, 2, 2, 0], "the container should carry no tags");
        let m = read("h264_vui709_64.mp4");
        assert_eq!(get(&m, "color"), ("matrix bt.709 · primaries bt.709 · transfer bt.709", Tone::Plain));
        assert_eq!(get(&m, "range"), ("video", Tone::Plain));

        let m = read("h264_709_64.mp4");
        assert_eq!(get(&m, "color"), ("matrix bt.709 · primaries bt.709 · transfer bt.709", Tone::Plain));
        assert_eq!(get(&m, "range"), ("video", Tone::Plain));
        // untagged: bt.601 below 720 lines, bt.709 from 720 up
        let m = read("h264_64.mp4");
        assert_eq!(get(&m, "color"), ("matrix not stated in file. shown as bt.601 · primaries not stated · transfer not stated", Tone::Assumed));
        assert_eq!(get(&m, "range").1, Tone::Assumed);
        let m = read("h264_720.mp4");
        assert_eq!(get(&m, "color"), ("matrix not stated in file. shown as bt.709 · primaries not stated · transfer not stated", Tone::Assumed));
        // hevc's decoder reports video range for a stream that does not say: not a fact from the file
        let m = read("hevc10_64.mp4");
        assert_eq!(get(&m, "range"), ("not stated in file. shown as video range", Tone::Assumed));
        assert_eq!(get(&m, "bit depth"), ("10-bit · 4:2:0", Tone::Plain));
        assert_eq!(get(&m, "codec"), ("hevc · hvc1", Tone::Plain));
    }

    #[test]
    fn audio_off_by_a_frame_or_more_is_a_fault_and_timecode_is_read() {
        let m = read("av_tc_64.mov");
        assert_eq!(get(&m, "frame rate"), ("29.97", Tone::Plain));
        assert_eq!(get(&m, "timecode"), ("01:00:00;00 · drop-frame", Tone::Plain));
        let audio: Vec<_> = m.groups.iter().flatten().filter(|r| r.label == "audio").map(|r| (r.value.as_str(), r.tone)).collect();
        // the first track is 0.4 ms shorter than the picture; the second 0.1 s, three frames
        assert_eq!(audio, [("pcm_s16le · 8 kHz · 2 ch", Tone::Plain), ("pcm_s16le · 8 kHz · 1 ch · 0.300 s, 3 frames shorter than the picture", Tone::Fault)]);
        assert_eq!(m.faults(), 1);

        let m = read("hap_64.mov");
        assert_eq!(get(&m, "audio"), ("none", Tone::Plain));
        assert_eq!(get(&m, "timecode"), ("none in file: counted from 00:00:00:00", Tone::Assumed));
    }

    #[test]
    fn a_file_without_a_frame_table_is_counted() {
        let m = read("h264_64.mkv");
        assert_eq!(get(&m, "container"), ("matroska · .mkv", Tone::Plain));
        assert_eq!(get(&m, "frames"), ("12 · numbered 0 to 11", Tone::Plain));
        // milliseconds cannot hold a 30th of a second: the rate is derived from the times, and says so
        assert_eq!(get(&m, "frame rate"), ("30 · derived: the file rounds its frames' times to its clock", Tone::Assumed));
        assert_eq!(get(&m, "duration"), ("0:00:00.400 · at the rate derived", Tone::Assumed));
        assert_eq!(get(&m, "codec"), ("h.264", Tone::Plain));
        let m = read("vp9_64.webm");
        assert_eq!(get(&m, "container"), ("webm · .webm", Tone::Plain));
        assert_eq!((get(&m, "codec").0, get(&m, "frames").0), ("vp9", "12 · numbered 0 to 11"));
        let m = read("h264_frag_64.mp4");
        assert_eq!((get(&m, "frames").0, get(&m, "frame rate").0), ("12 · numbered 0 to 11", "30"));
    }

    #[test]
    fn frames_that_do_not_all_last_the_same_are_a_fault() {
        let m = read("h264_vfr_64.mp4");
        assert_eq!(get(&m, "frames"), ("12 · numbered 0 to 11", Tone::Plain));
        assert_eq!(get(&m, "frame rate"), ("variable: its frames do not all last the same. each is shown for its own time", Tone::Fault));
        let t = Timeline { time_base: (1, 1000), times: vec![0, 40, 90, 120] };
        assert_eq!(rate_row(&t).tone, Tone::Fault);
        assert_eq!(duration_row(&t).value, "not one length: the frames' lengths vary");
        let t = Timeline { time_base: (1, 2997), times: (0..3).map(|i| i * 100).collect() };
        // exactly 29.97, which is not the 29.97 that means 30000/1001: its ratio says so
        assert_eq!(rate_row(&t).value, "29.97 · 2997/100");
        // 216,000 frames at 60000/1001 last 3603.6 s; 215,784 last 3599.99640 s, which rounds to the nearest millisecond
        let t = Timeline::even((1, 60000), 216_000, 1001);
        assert_eq!(duration_row(&t).value, "1:00:03.600");
        let t = Timeline::even((1, 60000), 215_784, 1001);
        assert_eq!(duration_row(&t).value, "0:59:59.996");
    }

    #[test]
    fn copy_all_is_one_line_a_row_and_a_blank_line_between_groups() {
        let m = Meta { groups: vec![vec![row("a", "1", Tone::Plain), row("b", "2", Tone::Fault)], vec![row("c", "3", Tone::Assumed)]] };
        assert_eq!(m.text(), "a: 1\nb: 2\n\nc: 3\n");
        assert_eq!(m.faults(), 1);
    }

    /// a wav of silence written by hand: `frames` samples a channel. with a channel mask it is the extensible kind,
    /// which names its layout; without, the plain kind, which gives only a count
    fn wav(rate: u32, channels: u16, bits: u16, frames: u32, mask: Option<u32>) -> Vec<u8> {
        let align = channels * bits / 8;
        let data = frames * align as u32;
        let mut fmt = Vec::new();
        fmt.extend(if mask.is_some() { 0xFFFEu16 } else { 1 }.to_le_bytes());
        fmt.extend(channels.to_le_bytes());
        fmt.extend(rate.to_le_bytes());
        fmt.extend((rate * align as u32).to_le_bytes());
        fmt.extend(align.to_le_bytes());
        fmt.extend(bits.to_le_bytes());
        if let Some(mask) = mask {
            fmt.extend(22u16.to_le_bytes());
            fmt.extend(bits.to_le_bytes());
            fmt.extend(mask.to_le_bytes());
            // the pcm subformat's guid
            fmt.extend([1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]);
        }
        let mut out = b"RIFF".to_vec();
        out.extend((4 + 8 + fmt.len() as u32 + 8 + data).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend((fmt.len() as u32).to_le_bytes());
        out.extend(fmt);
        out.extend(b"data");
        out.extend(data.to_le_bytes());
        out.resize(out.len() + data as usize, 0);
        out
    }

    /// an mp3 of silence written by hand: 48 frames of mpeg-1 layer iii, 128 kb/s, 48 kHz, stereo, 1.152 s. with
    /// `info`, a first frame with no sound that states the count, as encoders write one; without, nothing states it
    fn mp3(info: bool) -> Vec<u8> {
        let frame = || {
            let mut f = vec![0u8; 384];
            f[..4].copy_from_slice(&[0xFF, 0xFB, 0x94, 0x00]);
            f
        };
        let mut out = Vec::new();
        if info {
            let mut tag = frame();
            // after the header and the 32 bytes of side information: the tag, its flags (a count of frames), the count
            tag[36..48].copy_from_slice(&[b'I', b'n', b'f', b'o', 0, 0, 0, 1, 0, 0, 0, 48]);
            out.extend(tag);
        }
        (0..48).for_each(|_| out.extend(frame()));
        out
    }

    /// ffmpeg's own program, which the build's ffmpeg comes with, to make what is not written by hand. None, and the
    /// test says it is skipped, where it is not there.
    fn ffmpeg() -> Option<PathBuf> {
        let bin = option_env!("FFMPEG_DIR").map(|dir| Path::new(dir).join("bin").join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" })).filter(|bin| bin.is_file());
        if bin.is_none() {
            eprintln!("skipped: no ffmpeg program beside the build's ffmpeg");
        }
        bin
    }

    use crate::browse::tests::Scratch;
    use std::path::PathBuf;

    impl Scratch {
        fn write(&mut self, name: &str, bytes: &[u8]) -> String {
            let path = self.dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            self.made.push((path.clone(), false));
            path.to_string_lossy().into_owned()
        }

        /// `name` made by ffmpeg's program with `args` after its input, which is `from` in this folder
        fn made_by(&mut self, ffmpeg: &Path, from: &str, args: &[&str], name: &str) -> String {
            let path = self.dir.join(name);
            let out = std::process::Command::new(ffmpeg).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(self.dir.join(from)).args(args).arg(&path).output().unwrap();
            if path.exists() {
                self.made.push((path.clone(), false));
            }
            assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
            path.to_string_lossy().into_owned()
        }
    }

    /// a sound file's facts: no picture rows, every value from the file, its exact length with its samples where the
    /// container counts them, and an estimate labeled where nothing states it
    #[test]
    fn a_sound_file_says_what_its_file_says() {
        let mut s = Scratch::new("sound-meta");
        let plain = s.write("mix.wav", &wav(48_000, 2, 16, 48_000, None));
        let m = Meta::read_known(&plain).unwrap();
        assert_eq!(get(&m, "file"), ("mix.wav · 192 KB", Tone::Plain));
        assert_eq!(get(&m, "container"), ("wav · .wav", Tone::Plain));
        assert_eq!(get(&m, "codec"), ("pcm · 16-bit signed", Tone::Plain));
        assert_eq!(get(&m, "sample rate"), ("48,000 Hz", Tone::Plain));
        // a plain wav gives a count of channels and no layout
        assert_eq!(get(&m, "channels"), ("2 · no layout named in file. taken as stereo", Tone::Assumed));
        assert_eq!(get(&m, "duration"), ("0:00:01.000 · 48,000 samples", Tone::Plain));
        assert_eq!(get(&m, "bit rate"), ("file 1.54 Mb/s", Tone::Plain));
        for picture in ["size", "aspect", "frame rate", "frames", "bit depth", "alpha", "color", "range", "audio", "timecode"] {
            assert!(m.groups.iter().flatten().all(|r| r.label != picture), "a sound file has a {picture} row");
        }
        assert_eq!((m.groups.len(), m.faults()), (2, 0));

        let m = Meta::read(&s.write("surround.WAV", &wav(44_100, 6, 24, 22_050, Some(0x3F)))).unwrap();
        assert_eq!(get(&m, "codec").0, "pcm · 24-bit signed");
        assert_eq!(get(&m, "sample rate").0, "44,100 Hz");
        assert_eq!(get(&m, "channels"), ("6 · 5.1", Tone::Plain));
        assert_eq!(get(&m, "duration"), ("0:00:00.500 · 22,050 samples", Tone::Plain));

        // an mp3 states its length in a first frame that counts the others: exact, though not in samples
        let m = Meta::read_known(&s.write("stated.mp3", &mp3(true))).unwrap();
        assert_eq!((get(&m, "codec").0, get(&m, "sample rate").0, get(&m, "channels")), ("mp3", "48,000 Hz", ("2 · stereo", Tone::Plain)));
        assert_eq!(get(&m, "duration"), ("0:00:01.152", Tone::Plain));
        assert_eq!(get(&m, "bit rate"), ("file 131 kb/s", Tone::Plain));
        // without that frame nothing states it: an estimate, labeled, and no bit rate worked out of it
        let bare = s.write("bare.mp3", &mp3(false));
        let m = Meta::read_known(&bare).unwrap();
        assert_eq!(get(&m, "duration"), ("about 0:00:01, from the bit rate", Tone::Assumed));
        assert_eq!(get(&m, "bit rate").1, Tone::Assumed);
        assert_eq!(m.faults(), 0);

        // what a played folder's list says in place of size and rate
        assert_eq!([khz(48_000), khz(44_100), khz(22_050)], ["48 kHz", "44.1 kHz", "22.05 kHz"]);

        let Some(ffmpeg) = ffmpeg() else { return };
        let m = Meta::read_known(&s.made_by(&ffmpeg, "mix.wav", &["-c:a", "flac"], "mix.flac")).unwrap();
        assert_eq!((get(&m, "container").0, get(&m, "codec").0, get(&m, "channels").0), ("flac · .flac", "flac · 16-bit", "2 · stereo"));
        assert_eq!(get(&m, "duration"), ("0:00:01.000 · 48,000 samples", Tone::Plain));
        let m = Meta::read_known(&s.made_by(&ffmpeg, "mix.wav", &["-c:a", "aac"], "mix.m4a")).unwrap();
        assert_eq!((get(&m, "container").0, get(&m, "codec").0, get(&m, "channels").0), ("mpeg-4 · .m4a", "aac · lc", "2 · stereo"));
        // the edit list leaves out the encoder's priming: the length is the sound's own
        assert_eq!(get(&m, "duration"), ("0:00:01.000 · 48,000 samples", Tone::Plain));
        // cover art comes as a picture stream, which is not the file's picture: the file is a sound file all the same
        let art = s.made_by(&ffmpeg, "stated.mp3", &["-i", &format!("{}/tests/media/still.jpg", env!("CARGO_MANIFEST_DIR")), "-map", "0", "-map", "1", "-c", "copy", "-disposition:v", "attached_pic"], "art.mp3");
        let input = Input::open(&art).unwrap();
        assert!(input.streams() == 2 && input.first_video().is_none(), "the cover art should be there and not count as a picture");
        assert_eq!(get(&Meta::read_known(&art).unwrap(), "duration"), ("0:00:01.152", Tone::Plain));
        // a movie with sound and no picture is told by its streams
        let m = Meta::read_known(&s.made_by(&ffmpeg, "mix.wav", &["-c:a", "pcm_s24le"], "mix.mov")).unwrap();
        assert_eq!((get(&m, "container").0, get(&m, "codec").0, get(&m, "duration").0), ("quicktime · .mov", "pcm · 24-bit signed", "0:00:01.000 · 48,000 samples"));
    }

    /// every row of the formats table opens as a sound file, has its waveform read and its facts said: made here by the
    /// build's own ffmpeg from a second of stereo at 48 kHz, each counted to its second's frames give or take a codec's
    /// padding
    #[test]
    fn every_kind_of_sound_file_opens_reads_and_says_its_facts() {
        let Some(ffmpeg) = ffmpeg() else { return };
        let mut s = Scratch::new("sound-kinds");
        s.write("mix.wav", &wav(48_000, 2, 16, 48_000, None));
        let kinds: [(&str, &[&str]); 18] = [
            ("pcm24.wav", &["-c:a", "pcm_s24le"]),
            ("mix.w64", &["-c:a", "pcm_s16le", "-f", "w64"]),
            ("mix.aif", &["-c:a", "pcm_s16be", "-f", "aiff"]),
            ("mix.aiff", &["-c:a", "pcm_s24be", "-f", "aiff"]),
            ("mix.caf", &["-c:a", "pcm_s16le", "-f", "caf"]),
            ("mix.mp3", &["-c:a", "mp3_mf"]),
            ("mix.flac", &["-c:a", "flac"]),
            ("aac.m4a", &["-c:a", "aac"]),
            ("alac.m4a", &["-c:a", "alac"]),
            ("mix.aac", &["-c:a", "aac", "-f", "adts"]),
            ("mix.ogg", &["-c:a", "vorbis", "-strict", "-2"]),
            ("mix.opus", &["-c:a", "opus", "-strict", "-2"]),
            ("mix.wma", &["-c:a", "wmav2"]),
            ("mix.ac3", &["-c:a", "ac3"]),
            ("mix.eac3", &["-c:a", "eac3"]),
            ("mix.dts", &["-c:a", "dca", "-strict", "-2"]),
            ("sound.mkv", &["-c:a", "flac"]),
            ("sound.mp4", &["-c:a", "aac"]),
        ];
        let mut wrong = Vec::new();
        for (name, args) in kinds {
            // the mac's ffmpeg has no mp3 encoder (windows lends its own): mp3 is read there from the tests' own files
            if args.contains(&"mp3_mf") && !cfg!(windows) {
                continue;
            }
            let path = s.made_by(&ffmpeg, "mix.wav", args, name);
            let mut clip = match crate::media::clip::Clip::open(&path) {
                Ok(clip) => clip,
                Err(why) => {
                    wrong.push(format!("{name}: does not open: {why}"));
                    continue;
                }
            };
            let peaks = crate::sound::read(&path, &AtomicBool::new(false), |_| {});
            let said = Meta::read_known(&path).map(|m| (get(&m, "codec").0.to_string(), get(&m, "duration").0.to_string()));
            let exact = clip.sound().map(|sound| sound.exact);
            eprintln!("{name}: {} frames, exact {exact:?}, peaks {:?}, {said:?}", clip.timeline.frames(), peaks.as_ref().map(|p| p.as_ref().map(|p| (p.length, p.rate, p.channels()))));
            // a length not stated exactly is corrected by the waveform's count (the player's `set_exact_samples`): the
            // windows encoder's mp3 states 0.312 s of its 1.045
            let stated = clip.timeline.frames();
            if let (Some(false), Ok(Some(p))) = (exact, &peaks) {
                clip.set_exact_samples(p.length, p.rate);
            }
            if !clip.is_sound() || !(23..=27).contains(&clip.timeline.frames()) {
                wrong.push(format!("{name}: sound {} with {stated} frames, counted {}", clip.is_sound(), clip.timeline.frames()));
            }
            match peaks {
                Ok(Some(p)) if p.channels() == 2 && p.rate == 48_000 && (45_000..=52_000).contains(&p.length) => {}
                other => wrong.push(format!("{name}: peaks {:?}", other.map(|p| p.map(|p| (p.length, p.rate, p.channels()))))),
            }
            if let Err(why) = said {
                wrong.push(format!("{name}: facts: {why}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// a pcm codec's bits and kind are in its name; another codec gives its profile, a lossless one its depth
    #[test]
    fn a_sound_codec_says_its_bits_where_the_stream_states_them() {
        let said = |codec: &str, bits: u32, profile: Option<&str>| {
            let sound = ff::Sound { codec_name: codec.into(), sample_rate: 48_000, channels: 2, layout: None, bits, duration: None, time_base: (1, 48_000) };
            Heard { sound, stated: None, about: None, profile: profile.map(String::from) }.codec()
        };
        assert_eq!([said("pcm_s24le", 24, None), said("pcm_f32be", 0, None), said("pcm_u8", 0, None), said("pcm_alaw", 0, None)], ["pcm · 24-bit signed", "pcm · 32-bit float", "pcm · 8-bit unsigned", "pcm · alaw"]);
        assert_eq!([said("flac", 24, None), said("aac", 0, Some("he-aac")), said("mp3", 0, None), said("aac", 16, None)], ["flac · 24-bit", "aac · he-aac", "mp3", "aac"]);
        let none = Heard { sound: ff::Sound { codec_name: "mp3".into(), sample_rate: 48_000, channels: 6, layout: None, bits: 0, duration: None, time_base: (1, 14_112_000) }, stated: None, about: None, profile: None };
        assert_eq!((none.duration(), none.channels().1), (("not stated in file".to_string(), Tone::Assumed), Tone::Assumed));
        let silent = Heard { sound: ff::Sound { channels: 0, ..none.sound.clone() }, ..none };
        assert_eq!(silent.channels(), ("not stated in file".to_string(), Tone::Assumed));
    }

    /// an svg's facts say it is a drawing: the size is the one it was drawn at, labeled as such beside what the file
    /// states, and a bit depth it does not have is not made up
    #[test]
    fn an_svg_says_it_is_a_drawing() {
        let mut s = Scratch::new("meta-svg");
        let svg = |size: &str| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size}><rect width="8" height="4" fill="red" fill-opacity="0.5"/></svg>"#);
        let m = Meta::read(&s.write("icon.svg", svg(r#"width="16" height="16""#).as_bytes())).unwrap();
        assert_eq!(get(&m, "codec"), ("svg · a vector drawing", Tone::Plain));
        assert_eq!(get(&m, "size"), ("2048 × 2048 · drawn at this size: a drawing has no pixels. it states 16 × 16, by its width and height", Tone::Assumed));
        assert_eq!(get(&m, "bit depth"), ("none: a drawing. drawn in 8 bits", Tone::Assumed));
        assert_eq!(get(&m, "alpha"), ("yes · clear where nothing is drawn", Tone::Plain));
        assert_eq!(get(&m, "color"), ("srgb, as svg defines it", Tone::Plain));
        let m = Meta::read(&s.write("box.svg", svg(r#"viewBox="0 0 640 480.5""#).as_bytes())).unwrap();
        assert_eq!(get(&m, "size").0, "2048 × 1538 · drawn at this size: a drawing has no pixels. it states no size; its viewbox is 640 × 480.5");
        let m = Meta::read(&s.write("bare.svg", svg("").as_bytes())).unwrap();
        assert_eq!(get(&m, "size").0, "2048 × 1024 · drawn at this size: a drawing has no pixels. it states no size or viewbox; what it draws spans 8 × 4");
        // one that asks for more drawing than one picture may take says it was drawn smaller
        let heavy = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{}</svg>"#, r#"<rect width="10" height="10" fill="red"/>"#.repeat(40));
        let m = Meta::read(&s.write("heavy.svg", heavy.as_bytes())).unwrap();
        assert!(get(&m, "size").0.ends_with("it states 10 × 10, by its width and height. drawn smaller than usual: it asks for more drawing than one picture may take"), "{}", get(&m, "size").0);
    }

    /// a still's color is what its file states, or that it states none; a float exr's is the assumption in use
    #[test]
    fn a_stills_color_is_what_its_file_states() {
        assert_eq!(get(&read("still_10bit.dpx"), "color"), ("unspecified video transfer and colorimetry · stated in file. shown as stored", Tone::Plain));
        assert_eq!(get(&read("still.jpg"), "color"), ("none stated in file. shown as stored", Tone::Assumed));
        assert_eq!(get(&read("still_8bit.png"), "color"), ("none stated in file. shown as stored", Tone::Assumed));
        assert_eq!(get(&read("still_half.exr"), "color"), ("linear light. shown through the srgb curve", Tone::Assumed));
    }

    #[test]
    fn numbers_read_as_a_person_writes_them() {
        assert_eq!(utc(0), "1970-01-01 00:00:00 utc");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00:00 utc");
        assert_eq!(utc(1_700_000_000), "2023-11-14 22:13:20 utc");
        assert_eq!(grouped(2_412_345_678), "2,412,345,678");
        assert_eq!(grouped(999), "999");
        assert_eq!(size(2_412_345_678), "2.41 GB");
        assert_eq!(size(33_895), "33.9 KB");
        assert_eq!(size(512), "512 B");
        assert_eq!(decimal(44.1, 3), "44.1");
        assert_eq!(decimal(30.0, 3), "30");
    }
}
