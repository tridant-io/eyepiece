//! export (adr 0009, adr 0011): a clip, or the videos picked in the browser, copied or re-encoded to a preset and
//! written beside the clip. these are the shapes the panel (`ui::export`) and the engine agree on: what an export is
//! asked to make (`Spec`), and how each one stands in the list (`Row`). the design is the review page "Eyepiece export
//! panel", decisions 1 to 15 (the owner, 2026-11-27).
//!
//! `plan` works out what a spec makes of a clip, as words for the panel; the same working out (`Recipe`) is what the
//! engine (`engine.rs`) gives ffmpeg's program (`command.rs`), on the encoders the first export found here
//! (`probe.rs`).

mod command;
pub mod engine;
mod probe;
mod wav;

pub use engine::{read, Exports};
pub use probe::encoders;

use std::path::{Path, PathBuf};
use std::time::Duration;

/// the presets, in the panel's list order: the copies, the re-encodes for work, and the platforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    SameAsSource,
    RemoveAudio,
    SoundAlone,
    Review,
    ProRes,
    HapQ,
    ImageSequence,
    YouTube,
    Vertical,
    FrameRate,
    X,
    Facebook,
    LinkedIn,
    Vimeo,
}

/// the list's three groups. a copy moves the file's own packets, in the player; the others make every frame again,
/// in ffmpeg's program (adr 0009).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Copy,
    Work,
    Platform,
}

impl Preset {
    pub const ALL: [Preset; 14] = [
        Preset::SameAsSource,
        Preset::RemoveAudio,
        Preset::SoundAlone,
        Preset::Review,
        Preset::ProRes,
        Preset::HapQ,
        Preset::ImageSequence,
        Preset::YouTube,
        Preset::Vertical,
        Preset::FrameRate,
        Preset::X,
        Preset::Facebook,
        Preset::LinkedIn,
        Preset::Vimeo,
    ];

    pub fn group(self) -> Group {
        match self {
            Preset::SameAsSource | Preset::RemoveAudio | Preset::SoundAlone => Group::Copy,
            Preset::Review | Preset::ProRes | Preset::HapQ | Preset::ImageSequence => Group::Work,
            _ => Group::Platform,
        }
    }

    /// the words in the panel's list
    pub fn name(self) -> &'static str {
        match self {
            Preset::SameAsSource => "same as source",
            Preset::RemoveAudio => "remove audio",
            Preset::SoundAlone => "sound alone · wav",
            Preset::Review => "h.264 for review",
            Preset::ProRes => "prores 422 hq",
            Preset::HapQ => "hap q for media servers",
            Preset::ImageSequence => "image sequence",
            Preset::YouTube => "youtube",
            Preset::Vertical => "9:16 · shorts, reels, tiktok",
            Preset::FrameRate => "framerate.tv",
            Preset::X => "x",
            Preset::Facebook => "facebook",
            Preset::LinkedIn => "linkedin",
            Preset::Vimeo => "vimeo",
        }
    }

    /// "fit under" as the preset sets it: x's 512 MB (decision 2), in the millions of bytes the panel counts. the
    /// panel's row starts there
    pub fn fit_under(self) -> Option<u64> {
        (self == Preset::X).then_some(512_000_000)
    }

    /// what the new file's name adds to the clip's: `wall_review.mp4`. a copy's says what it keeps, as today's copy
    /// of a trim does (`save.rs`)
    fn suffix(self, trim: bool, sound: bool) -> &'static str {
        match self {
            Preset::SameAsSource | Preset::RemoveAudio => match (trim, sound) {
                (true, true) => "_trim",
                (true, false) => "_trim_nosound",
                (false, false) => "_nosound",
                (false, true) => "_copy",
            },
            Preset::SoundAlone => "_sound",
            Preset::Review => "_review",
            Preset::ProRes => "_prores",
            Preset::HapQ => "_hapq",
            Preset::ImageSequence => "_png",
            Preset::YouTube => "_youtube",
            Preset::Vertical => "_vertical",
            Preset::FrameRate => "_framerate",
            Preset::X => "_x",
            Preset::Facebook => "_facebook",
            Preset::LinkedIn => "_linkedin",
            Preset::Vimeo => "_vimeo",
        }
    }
}

/// the quality slider's five stops, from smaller file to higher quality (decision 10). each encoder maps them to its
/// own scale; prores walks its profiles instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stop {
    Smallest,
    Small,
    Balanced,
    High,
    Highest,
}

/// a 9:16 export from a wider picture (decision 12): cropped to fill, the part kept at `at` (0 the left edge, 1 the
/// right), or the whole picture fitted with black bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Frame {
    Crop { at: f32 },
    Bars,
}

/// what one export is asked to make: the simple page's rows, and advanced mode's changes to the preset.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub preset: Preset,
    /// the trim's in and out frames, both kept, when "only the trim" is on
    pub trim: Option<(usize, usize)>,
    pub quality: Stop,
    pub sound: bool,
    /// the clip's marks go with the new file as its notes (adr 0010)
    pub notes: bool,
    /// None: beside each clip
    pub folder: Option<PathBuf>,
    pub frame: Frame,
    /// normalized to -14 lufs (decision 13)
    pub loudness: bool,
    /// "fit under" this many bytes: the bit rate is worked out from the length (decision 14)
    pub fit_under: Option<u64>,
    pub advanced: Advanced,
}

/// advanced mode's rows that differ from the preset. None keeps the preset's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Advanced {
    pub container: Option<Container>,
    pub codec: Option<Codec>,
    /// the picture's width and height, both kept even
    pub size: Option<(u32, u32)>,
    /// frames a second as a ratio, as the clip's own are kept (adr 0003)
    pub rate: Option<(i64, i64)>,
    /// bits a second, in place of the quality stop
    pub bit_rate: Option<u64>,
    pub all_key_frames: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Mov,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    ProRes,
    Hap,
    Png,
}

/// what runs a job, which bounds how many run at once: one on the graphics card, one on the cpu, any number of copies
/// (decision 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Copy,
    Gpu,
    Cpu,
}

/// the clip an export is made from, as eyepiece read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub path: PathBuf,
    /// the picture's size upright, as the file asks it shown: an encode turns it so
    pub width: u32,
    pub height: u32,
    /// the file's own rate, when it has one
    pub rate: Option<(i64, i64)>,
    pub frames: u64,
    /// as the export's reader names it, which the metadata panel takes further: "h.264", "prores"
    pub codec: String,
    pub bit_depth: u32,
    pub sound: bool,
    /// a numbered run of stills (re-encodes take one; copies don't)
    pub sequence: bool,
    /// hlg or pq: kept as it is, and said so (decision 15)
    pub hdr: bool,
}

/// what this machine can encode, as the first export found it (adr 0011). the engine fills it, and `encoders()` hands
/// out the last answer. empty before any export: a plan made then is not refused for want of an encoder, as png and
/// ffmpeg's prores open on any machine.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Encoders {
    /// ffmpeg's names of the encoders that opened and wrote a frame here: "h264_nvenc", "aac_mf", "prores_ks"
    pub working: Vec<String>,
}

/// what an export will make, worked out before it starts: the panel's "to" line, its quality words and its foot.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// the new file's name, beside the clip or in the folder chosen
    pub to: PathBuf,
    pub width: u32,
    pub height: u32,
    pub rate: Option<(i64, i64)>,
    pub frames: u64,
    /// the "to" line's words for the picture and the sound: "h.264", "aac 256 kb/s", "no audio"
    pub codec: String,
    pub sound: String,
    pub engine: Engine,
    /// the foot's words for what makes it: "nvidia h.264", "windows' own h.264", "ffmpeg prores"
    pub encoder: String,
    /// worked out, not promised: bits a second and the file's size, when they can be
    pub bit_rate: Option<u64>,
    pub bytes: Option<u64>,
    /// why this export cannot run here, in plain words: "this pc has no encoder for hevc"
    pub refused: Option<String>,
}

/// works out what `spec` makes of `source` on a machine with `encoders`. pure and quick, for the panel to call every
/// frame: it looks at no file, so `to` is the first name tried, which the engine holds or numbers when the export
/// joins the list (`engine::Exports::add`).
pub fn plan(spec: &Spec, source: &Source, encoders: &Encoders) -> Plan {
    let (r, refused) = recipe(spec, source, encoders);
    let seconds = r.rate.filter(|_| r.count > 0).map(|(n, d)| r.count as f64 * d as f64 / n as f64);
    let hdr = if source.hdr && r.codec.is_some() { " · hdr, as the source" } else { "" };
    let codec = match r.codec {
        None if spec.preset == Preset::SoundAlone => "no picture".to_string(),
        None => source.codec.clone(),
        Some(codec) => format!("{}{hdr}", codec_words(codec, &r)),
    };
    let sound = match &r.sound {
        None => "no audio".to_string(),
        Some(Sound { encoder: None, kbps: None }) => "as the source".to_string(),
        Some(Sound { kbps: Some((kbps, asked)), .. }) => {
            let asked = if asked > kbps { format!(" · {asked} asked") } else { String::new() };
            format!("aac {kbps} kb/s{asked}{}", if r.loudness { " · -14 lufs" } else { "" })
        }
        Some(Sound { .. }) => format!("pcm 24-bit{}", if r.loudness { " · -14 lufs" } else { "" }),
    };
    let encoder = match (spec.preset.group(), r.encoder) {
        (Group::Copy, _) if spec.preset == Preset::SoundAlone => "decoded by eyepiece".to_string(),
        (Group::Copy, _) => "copied, not re-encoded".to_string(),
        (_, Some(name)) => encoder_words(name).to_string(),
        (_, None) => "found as the first export starts".to_string(),
    };
    Plan {
        to: name(spec, source, 1),
        width: r.size.0,
        height: r.size.1,
        rate: r.rate,
        frames: r.count,
        codec,
        sound,
        engine: engine_of(spec.preset, r.codec, r.encoder),
        encoder,
        bit_rate: r.bit_rate,
        bytes: r.bit_rate.zip(seconds).map(|(bits, s)| (bits as f64 * s / 8.0) as u64),
        refused,
    }
}

/// what a new file is, worked out: the plan's words and ffmpeg's command are both read from it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Recipe {
    pub(crate) out: Out,
    /// the picture's codec; None for a copy, which keeps the source's, and for sound alone
    pub(crate) codec: Option<Codec>,
    /// ffmpeg's encoder for it, once the probe has found one
    pub(crate) encoder: Option<&'static str>,
    pub(crate) size: (u32, u32),
    pub(crate) picture: Picture,
    /// the source's rate, and the new file's
    pub(crate) rate_in: Option<(i64, i64)>,
    pub(crate) rate: Option<(i64, i64)>,
    /// the source's frames it holds, the first and the last, both kept
    pub(crate) frames: (u64, u64),
    /// how many frames it has: as many, unless the rate changes
    pub(crate) count: u64,
    pub(crate) quality: Quality,
    /// 10 bits a sample in place of 8: hevc of a deep or hdr source
    pub(crate) deep: bool,
    pub(crate) all_key: bool,
    pub(crate) sound: Option<Sound>,
    pub(crate) loudness: bool,
    /// bits a second, picture and sound, where they can be worked out
    pub(crate) bit_rate: Option<u64>,
}

/// the kind of file an export writes
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Out {
    /// a copy, of its source's own kind: the extension
    Same(String),
    Wav,
    Mp4,
    Mov,
    /// numbered png files, in a folder of their own
    Png,
}

impl Out {
    fn ext(&self) -> Option<&str> {
        match self {
            Out::Same(ext) if !ext.is_empty() => Some(ext),
            Out::Same(_) | Out::Png => None,
            Out::Wav => Some("wav"),
            Out::Mp4 => Some("mp4"),
            Out::Mov => Some("mov"),
        }
    }
}

/// how the picture comes to its size
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Picture {
    Kept,
    /// the whole of it, scaled
    Scaled,
    /// this part of it (x, y, width, height), scaled
    Cropped(u32, u32, u32, u32),
    /// the whole of it fitted inside, with black about it
    Bars,
    /// black added right and below, to whole blocks of 4 (hap's)
    Padded,
}

/// the encoder's own setting for the quality stop
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Quality {
    None,
    /// nvidia's constant quality: `-rc vbr -cq`
    Cq(u32),
    /// apple's quality on apple silicon: `-q:v`
    Q(u32),
    /// bits a second for the picture
    Bits(u64),
    /// prores' profile, by videotoolbox's name for it
    Profile(&'static str),
    /// hap's format: hap, or hap_q
    Hap(&'static str),
}

/// the new file's sound
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sound {
    /// ffmpeg's encoder: aac_mf, aac_at or pcm_s24le. None for a copy's, which is the source's own, and for aac before
    /// the probe
    pub(crate) encoder: Option<&'static str>,
    /// aac's kb/s: what the encoder gives, and what the preset asked
    pub(crate) kbps: Option<(u32, u32)>,
}

/// the machine, as a refusal names it
const MACHINE: &str = if cfg!(target_os = "macos") { "this mac" } else { "this pc" };

/// each codec's encoders, best first, by ffmpeg's names: the graphics card's, apple's, then windows' own, whose h.264
/// is baseline only (adr 0011); ffmpeg's own for prores, hap and png. one list for every system: the probe tries only
/// its own, so the order across systems never matters.
fn candidates(codec: Codec) -> &'static [&'static str] {
    match codec {
        Codec::H264 => &["h264_nvenc", "h264_qsv", "h264_amf", "h264_videotoolbox", "h264_mf"],
        Codec::Hevc => &["hevc_nvenc", "hevc_qsv", "hevc_amf", "hevc_videotoolbox", "hevc_mf"],
        Codec::ProRes => &["prores_videotoolbox", "prores_ks"],
        Codec::Hap => &["hap"],
        Codec::Png => &["png"],
    }
}

/// aac from the system only, never ffmpeg's own (adr 0011), and the most kb/s each gives (measured 2026-11-27, adr 0011)
const AAC: [(&str, u32); 2] = [("aac_mf", 256), ("aac_at", 320)];

/// the most kb/s this system's aac gives, before the probe has said which it has
const AAC_HERE: u32 = if cfg!(target_os = "macos") { 320 } else { 256 };

/// `-q:v` is apple silicon's: an intel mac's encoder takes a bit rate
const APPLE_SILICON: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

/// prores' profiles on the stops, by videotoolbox's names: the preset's own, 422 hq, in the middle
const PRORES: [&str; 5] = ["lt", "standard", "hq", "4444", "xq"];

fn pick(codec: Codec, encoders: &Encoders) -> Option<&'static str> {
    candidates(codec).iter().copied().find(|name| encoders.working.iter().any(|w| w == name))
}

/// what the foot calls an encoder
fn encoder_words(name: &str) -> &'static str {
    match name {
        "h264_nvenc" => "nvidia h.264",
        "hevc_nvenc" => "nvidia hevc",
        "h264_qsv" => "intel h.264",
        "hevc_qsv" => "intel hevc",
        "h264_amf" => "amd h.264",
        "hevc_amf" => "amd hevc",
        "h264_videotoolbox" => "apple h.264",
        "hevc_videotoolbox" => "apple hevc",
        "h264_mf" => "windows' own h.264, baseline only",
        "hevc_mf" => "windows' own hevc",
        "prores_videotoolbox" => "apple prores",
        "prores_ks" => "ffmpeg prores",
        "hap" => "ffmpeg hap",
        "png" => "ffmpeg png",
        _ => "ffmpeg",
    }
}

fn codec_words(codec: Codec, r: &Recipe) -> String {
    match (codec, r.quality) {
        (Codec::H264, _) => "h.264".into(),
        (Codec::Hevc, _) if r.deep => "hevc 10-bit".into(),
        (Codec::Hevc, _) => "hevc".into(),
        (Codec::ProRes, Quality::Profile(p)) => ["prores 422 lt", "prores 422", "prores 422 hq", "prores 4444", "prores 4444 xq"][PRORES.iter().position(|q| *q == p).unwrap_or(2)].into(),
        (Codec::ProRes, _) => "prores".into(),
        (Codec::Hap, Quality::Hap("hap")) => "hap".into(),
        (Codec::Hap, _) => "hap q".into(),
        (Codec::Png, _) if r.deep => "png 16-bit".into(),
        (Codec::Png, _) => "png 8-bit".into(),
    }
}

/// the encoder runs on the graphics card (or apple's media engine), or on the cpu. before the probe, h.264 and hevc
/// are taken to be the card's, and prores on a mac apple's
fn engine_of(preset: Preset, codec: Option<Codec>, encoder: Option<&str>) -> Engine {
    match (preset.group(), codec, encoder) {
        (Group::Copy, ..) => Engine::Copy,
        (_, _, Some(name)) if ["_nvenc", "_qsv", "_amf", "_videotoolbox"].iter().any(|end| name.ends_with(end)) => Engine::Gpu,
        (_, _, Some(_)) => Engine::Cpu,
        (_, Some(Codec::H264 | Codec::Hevc), None) => Engine::Gpu,
        (_, Some(Codec::ProRes), None) if cfg!(target_os = "macos") => Engine::Gpu,
        _ => Engine::Cpu,
    }
}

/// the picture's codec: none for a copy; youtube takes hevc too, and an hdr source goes as hevc, 10-bit, as youtube
/// asks of hdr
fn codec_of(spec: &Spec, source: &Source) -> Option<Codec> {
    if spec.preset.group() == Group::Copy {
        return None;
    }
    Some(spec.advanced.codec.unwrap_or(match spec.preset {
        Preset::ProRes => Codec::ProRes,
        Preset::HapQ => Codec::Hap,
        Preset::ImageSequence => Codec::Png,
        Preset::YouTube if source.hdr => Codec::Hevc,
        _ => Codec::H264,
    }))
}

fn out_of(spec: &Spec, source: &Source, codec: Option<Codec>) -> Out {
    match (spec.preset, codec) {
        (Preset::SoundAlone, _) => Out::Wav,
        (_, None) => Out::Same(source.path.extension().map_or(String::new(), |e| e.to_string_lossy().into_owned())),
        (_, Some(Codec::Png)) => Out::Png,
        (_, Some(codec)) => match spec.advanced.container.unwrap_or(if matches!(codec, Codec::ProRes | Codec::Hap) { Container::Mov } else { Container::Mp4 }) {
            Container::Mp4 => Out::Mp4,
            Container::Mov => Out::Mov,
        },
    }
}

/// the nearest even number, at least 2: 4:2:0's chroma takes whole pairs
fn even(x: f64) -> u32 {
    ((x / 2.0).round() as u32 * 2).max(2)
}

/// the largest size that fits in `bounds`, turned to the picture's way (a tall picture in a tall box), keeping the
/// picture's shape, never larger than it is, each side even
fn fit((w, h): (u32, u32), (bw, bh): (u32, u32)) -> (u32, u32) {
    let (bw, bh) = if h > w { (bh, bw) } else { (bw, bh) };
    let s = (bw as f64 / w.max(1) as f64).min(bh as f64 / h.max(1) as f64).min(1.0);
    (even(w as f64 * s), even(h as f64 * s))
}

/// 9:16 at 1080 × 1920: the widest 9:16 part of a wider picture at `at`, the middle of a taller one; or the whole
/// picture fitted, with bars
fn vertical((w, h): (u32, u32), frame: Frame) -> ((u32, u32), Picture) {
    let size = (1080, 1920);
    match frame {
        Frame::Bars => (size, Picture::Bars),
        Frame::Crop { at } if w as u64 * 16 > h as u64 * 9 => {
            let part = (h as u64 * 9 / 16) as u32 & !1;
            (size, Picture::Cropped(((w - part) as f32 * at.clamp(0.0, 1.0)).round() as u32, 0, part, h))
        }
        Frame::Crop { .. } => {
            let part = ((w as u64 * 16 / 9) as u32 & !1).min(h);
            (size, Picture::Cropped(0, (h - part) / 2, w, part))
        }
    }
}

fn size_of(spec: &Spec, (w, h): (u32, u32), codec: Option<Codec>) -> ((u32, u32), Picture) {
    let scaled = |to: (u32, u32)| (to, if to == (w, h) { Picture::Kept } else { Picture::Scaled });
    if let (Some(size), Some(_)) = (spec.advanced.size, codec) {
        return scaled(size);
    }
    match (spec.preset, codec) {
        (_, None) => ((w, h), Picture::Kept),
        (Preset::Vertical, _) => vertical((w, h), spec.frame),
        (Preset::Review | Preset::Facebook | Preset::LinkedIn, _) => scaled(fit((w, h), (1920, 1080))),
        (Preset::X, _) => scaled(fit((w, h), (1920, 1200))),
        (Preset::FrameRate, _) => scaled(fit((w, h), (3840, 2160))),
        // hap is stored in blocks of 4 × 4
        (_, Some(Codec::Hap)) => ((w.div_ceil(4) * 4, h.div_ceil(4) * 4), if w % 4 == 0 && h % 4 == 0 { Picture::Kept } else { Picture::Padded }),
        (_, Some(Codec::H264 | Codec::Hevc)) => scaled(fit((w, h), (u32::MAX, u32::MAX))),
        _ => ((w, h), Picture::Kept),
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.abs().max(1) } else { gcd(b, a % b) }
}

fn lowest((n, d): (i64, i64)) -> (i64, i64) {
    let common = gcd(n, d);
    (n / common, d / common)
}

/// a platform's rate: the source's, divided down to 60 frames a second or fewer (120 is 60, 119.88 is 59.94)
fn at_most_60((n, d): (i64, i64)) -> (i64, i64) {
    let by = ((n as f64 / d as f64) / 60.0 - 1e-9).ceil().max(1.0) as i64;
    lowest((n, d * by))
}

/// youtube's bit rates for uploads, in Mb/s, by the picture's short side, at up to 30 frames a second and at 48 to 60;
/// where youtube gives a range, its middle (youtube's help, "recommended upload encoding settings")
fn youtube(short: u32, fast: bool, hdr: bool) -> f64 {
    let (sdr, hdr_rates) = match short {
        0..=360 => ((1.0, 1.5), None),
        361..=480 => ((2.5, 4.0), None),
        481..=720 => ((5.0, 7.5), Some((6.5, 9.5))),
        721..=1080 => ((8.0, 12.0), Some((10.0, 15.0))),
        1081..=1440 => ((16.0, 24.0), Some((20.0, 30.0))),
        _ => ((40.0, 60.0), Some((50.0, 75.0))),
    };
    let (normal, high) = if hdr { hdr_rates.unwrap_or(sdr) } else { sdr };
    if fast { high } else { normal }
}

/// x's most
const X_MOST: u64 = 25_000_000;

/// the preset's own bit rate for this picture, in bits a second: the platform's published figure (decision 2), which
/// is the quality slider's middle stop. review's, and the platforms that publish none, are youtube's
fn figure(preset: Preset, (w, h): (u32, u32), fps: f64, hdr: bool) -> u64 {
    let short = w.min(h);
    let mbps = match preset {
        Preset::Vertical => 10.0,
        Preset::FrameRate if short > 1080 => 40.0,
        Preset::FrameRate => 10.0,
        _ => youtube(short, fps >= 47.0, hdr),
    };
    let bits = (mbps * 1e6) as u64;
    if preset == Preset::X { bits.min(X_MOST) } else { bits }
}

/// the stops as multiples of the preset's figure, for an encoder that takes a bit rate
fn ladder(stop: Stop) -> f64 {
    [0.5, 0.75, 1.0, 1.5, 2.0][stop as usize]
}

/// what `encoder` is set to for `stop`, at `figure` bits a second where it takes a bit rate. `bits` is a bit rate asked
/// for (a platform's, a size to fit under, advanced mode's), which h.264 and hevc take in place of their quality.
/// starting values, not measured against picture quality yet (decision 10)
pub(crate) fn quality(encoder: &str, stop: Stop, figure: u64, bits: Option<u64>, apple_silicon: bool) -> Quality {
    let i = stop as usize;
    match (encoder, bits) {
        (e, _) if e.starts_with("prores") => Quality::Profile(PRORES[i]),
        ("hap", _) => Quality::Hap(if stop <= Stop::Small { "hap" } else { "hap_q" }),
        ("png", _) => Quality::None,
        (_, Some(bits)) => Quality::Bits(bits),
        (e, None) if e.ends_with("_nvenc") => Quality::Cq([30, 27, 23, 20, 17][i]),
        (e, None) if e.ends_with("_videotoolbox") && apple_silicon => Quality::Q([45, 55, 65, 75, 85][i]),
        _ => Quality::Bits((figure as f64 * ladder(stop)) as u64),
    }
}

/// apple's published target rate for a prores profile, at 1920 × 1080 and 29.97 frames a second, in Mb/s (apple's
/// prores white paper), scaled to the picture and the rate: worked out, not promised
fn prores_rate(profile: &str, (w, h): (u32, u32), fps: f64) -> u64 {
    let mbps = match profile {
        "lt" => 102.0,
        "standard" => 147.0,
        "hq" => 220.0,
        "4444" => 330.0,
        _ => 500.0,
    };
    (mbps * 1e6 * (w as f64 * h as f64) / (1920.0 * 1080.0) * fps / 29.97) as u64
}

/// the picture's least bit rate a size to fit under may leave it
const LEAST: u64 = 100_000;

/// what `spec` makes of `source` here, and why it cannot be made, when it cannot. the first reason is the one said.
pub(crate) fn recipe(spec: &Spec, source: &Source, encoders: &Encoders) -> (Recipe, Option<String>) {
    let group = spec.preset.group();
    let codec = codec_of(spec, source);
    let out = out_of(spec, source, codec);
    let encoder = codec.and_then(|codec| pick(codec, encoders));
    let probed = !encoders.working.is_empty();
    let (size, picture) = size_of(spec, (source.width, source.height), codec);
    let frames = match spec.trim {
        Some((from, to)) => (from as u64, to as u64),
        None => (0, source.frames.saturating_sub(1)),
    };
    let kept = if source.frames == 0 && spec.trim.is_none() { 0 } else { (frames.1 + 1).saturating_sub(frames.0) };
    // in its lowest terms, as a file's clock gives it in its own (12288/512 is 24)
    let rate_in = source.rate.map(lowest);
    let rate = match (codec, spec.advanced.rate) {
        (Some(_), Some(asked)) => Some(asked),
        (Some(_), None) if group == Group::Platform => rate_in.map(at_most_60),
        _ => rate_in,
    };
    // a new rate keeps the length: the frames of it that start within the source's
    let count = match (rate_in, rate) {
        (Some((n0, d0)), Some((n1, d1))) if (n0, d0) != (n1, d1) => (kept as u128 * (n1 as u128 * d0 as u128)).div_ceil(d1 as u128 * n0 as u128) as u64,
        _ => kept,
    };
    let fps = rate.map(|(n, d)| n as f64 / d as f64);
    let seconds = fps.filter(|_| count > 0).map(|fps| count as f64 / fps);
    let deep = match codec {
        Some(Codec::Hevc) => source.hdr || source.bit_depth > 8,
        Some(Codec::Png) => source.bit_depth > 8,
        _ => false,
    };

    // the sound: a copy's own, wav from a decode, pcm in mov, and the system's aac in mp4
    let sound_on = source.sound && match spec.preset {
        Preset::RemoveAudio => false,
        Preset::SoundAlone => true,
        _ => spec.sound,
    };
    let aac = AAC.iter().find(|(name, _)| encoders.working.iter().any(|w| w == name)).copied();
    let sound = match &out {
        _ if !sound_on => None,
        Out::Png => None,
        Out::Same(_) => Some(Sound { encoder: None, kbps: None }),
        Out::Wav | Out::Mov => Some(Sound { encoder: Some("pcm_s24le"), kbps: None }),
        Out::Mp4 => {
            let asked = if spec.preset == Preset::YouTube { 384 } else { 256 };
            Some(Sound { encoder: aac.map(|(name, _)| name), kbps: Some((asked.min(aac.map_or(AAC_HERE, |(_, most)| most)), asked)) })
        }
    };
    let sound_bits = sound.and_then(|s| s.kbps).map_or(0, |(kbps, _)| kbps as u64 * 1000);

    // the picture's quality: a bit rate where one is asked for. "fit under" works it out from the length, up to the
    // platform's most, or else the top stop: a short clip would take it far past that
    let figure = figure(spec.preset, size, fps.unwrap_or(30.0), source.hdr);
    let most = if spec.preset == Preset::X { X_MOST } else { figure * 2 };
    let fit = spec.fit_under.zip(seconds).map(|(bytes, s)| ((bytes as f64 * 8.0 * 0.97 / s) as u64).saturating_sub(sound_bits).min(most));
    let bits = spec.advanced.bit_rate.or(fit).or((group == Group::Platform).then(|| (figure as f64 * ladder(spec.quality)) as u64)).map(|b| if spec.preset == Preset::X { b.min(X_MOST) } else { b });
    // before the probe, the encoder this system most likely has: apple's on a mac, the card's elsewhere
    let likely = codec.and_then(|codec| {
        let list = candidates(codec);
        list.iter().find(|name| name.ends_with("_videotoolbox") == cfg!(target_os = "macos")).or(list.first()).copied()
    });
    let quality = match (codec, encoder.or(likely)) {
        (Some(_), Some(name)) => quality(name, spec.quality, figure, bits, APPLE_SILICON),
        _ => Quality::None,
    };
    let video_bits = match quality {
        Quality::Bits(b) => Some(b),
        Quality::Profile(p) => fps.map(|fps| prores_rate(p, size, fps)),
        _ => None,
    };
    let bit_rate = match (video_bits, &sound) {
        (Some(v), None) => Some(v),
        (Some(v), Some(Sound { kbps: Some(_), .. })) => Some(v + sound_bits),
        (Some(v), Some(_)) if codec == Some(Codec::ProRes) => Some(v),
        _ => None,
    };

    let trim_outside = spec.trim.is_some_and(|(from, to)| from > to || (source.frames > 0 && to as u64 >= source.frames));
    let container = match (codec, &out) {
        (Some(Codec::ProRes), Out::Mp4) => Some("prores goes in mov, not mp4"),
        (Some(Codec::Hap), Out::Mp4) => Some("hap goes in mov, not mp4"),
        _ => None,
    };
    let codec_name = |codec: Codec| match codec {
        Codec::H264 => "h.264",
        Codec::Hevc => "hevc",
        Codec::ProRes => "prores",
        Codec::Hap => "hap",
        Codec::Png => "png",
    };
    let refused = [
        (group == Group::Copy && source.sequence).then(|| "an image sequence is not copied: choose a re-encode".to_string()),
        trim_outside.then(|| "the trim is not in this clip".to_string()),
        // a copy cuts by the file's own table; an encode and sound alone cut by time, at the clip's one rate
        ((group != Group::Copy || spec.preset == Preset::SoundAlone) && spec.trim.is_some() && rate_in.is_none()).then(|| "a trim of a clip whose frames do not all last the same is not exported yet: export the whole clip".to_string()),
        (spec.preset == Preset::SoundAlone && !source.sound).then(|| "the clip has no sound".to_string()),
        (spec.preset == Preset::RemoveAudio && !source.sound).then(|| "the clip has no sound to leave out".to_string()),
        container.map(str::to_string),
        codec.filter(|_| probed && encoder.is_none()).map(|codec| format!("{MACHINE} has no encoder for {}", codec_name(codec))),
        (probed && matches!(sound, Some(Sound { kbps: Some(_), encoder: None }))).then(|| format!("{MACHINE} has no aac encoder: turn the sound off")),
        fit.filter(|bits| *bits < LEAST).and(spec.fit_under).map(|bytes| format!("{} is too little for this length", size_words(bytes))),
    ]
    .into_iter()
    .flatten()
    .next();
    let all_key = spec.advanced.all_key_frames.unwrap_or(false);
    (Recipe { out, codec, encoder, size, picture, rate_in, rate, frames, count, quality, deep, all_key, sound, loudness: spec.loudness && sound.is_some(), bit_rate }, refused)
}

/// a size in bytes as people say it, and as the panel's field takes it, in thousands: 512 MB, 5 GB
fn size_words(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000_000 && b % 1_000_000_000 == 0 => format!("{} GB", b / 1_000_000_000),
        b if b >= 1_000_000_000 => format!("{:.1} GB", b as f64 / 1e9),
        b if b >= 1_000_000 => format!("{} MB", (b as f64 / 1e6).round()),
        b => format!("{} KB", b / 1000),
    }
}

/// the name a new file's starts with: the clip's own, less its extension; a numbered run's, less its number
fn stem(source: &Source) -> String {
    let file = source.path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let run = source.sequence.then(|| crate::browse::frame_number(&file)).flatten().map(|(before, _, _)| before.trim_end_matches(['.', '_', '-', ' ']).to_string());
    match run {
        Some(before) if !before.is_empty() => before,
        Some(_) => "frames".to_string(),
        None => source.path.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned()),
    }
}

/// the new file's `n`th name to try: in the folder asked for, or beside the clip; the clip's name, what the preset
/// adds, and a number from the second on. `wall.mov` for review is `wall_review.mp4`, then `wall_review 2.mp4`; an
/// image sequence is a folder, `wall_png`, of `wall.0000.png` and on
pub fn name(spec: &Spec, source: &Source, n: usize) -> PathBuf {
    let out = out_of(spec, source, codec_of(spec, source));
    let folder = spec.folder.clone().or_else(|| source.path.parent().map(PathBuf::from)).unwrap_or_default();
    let sound = spec.preset != Preset::RemoveAudio && spec.sound;
    let number = if n > 1 { format!(" {n}") } else { String::new() };
    let ext = out.ext().map_or(String::new(), |e| format!(".{e}"));
    folder.join(format!("{}{}{number}{ext}", stem(source), spec.preset.suffix(spec.trim.is_some(), sound)))
}

/// where an export writes until it is whole: its name with `.partial` before the extension, so the extension still
/// names the kind of file; a folder's with `.partial` after it.
pub fn partial(to: &Path, folder: bool) -> PathBuf {
    let named = |name: String| to.with_file_name(name);
    match (folder, to.file_stem(), to.extension()) {
        (false, Some(stem), Some(ext)) => named(format!("{}.partial.{}", stem.to_string_lossy(), ext.to_string_lossy())),
        _ => named(format!("{}.partial", to.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()))),
    }
}

/// which waiting exports start now, by their place in the list: in the list's order, every copy, and at most one on
/// the graphics card and one on the cpu at a time, counting those running (decision 6). an encode waits for the
/// encoders to be known (`ready`).
pub(crate) fn startable(rows: &[(Engine, &State)], ready: bool) -> Vec<usize> {
    let running = |engine: Engine| rows.iter().any(|(e, state)| *e == engine && matches!(state, State::Running { .. }));
    let (mut gpu, mut cpu) = (running(Engine::Gpu), running(Engine::Cpu));
    let mut start = Vec::new();
    for (i, (engine, state)) in rows.iter().enumerate() {
        if **state != State::Waiting {
            continue;
        }
        let free = match engine {
            Engine::Copy => true,
            Engine::Gpu if ready && !gpu => {
                gpu = true;
                true
            }
            Engine::Cpu if ready && !cpu => {
                cpu = true;
                true
            }
            _ => false,
        };
        if free {
            start.push(i);
        }
    }
    start
}

/// one export in the panel's list, and in the strip's "exporting 2 of 4".
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u64,
    pub source: PathBuf,
    pub preset: Preset,
    /// the file it makes, its name held for it from the moment it joins the list
    pub to: PathBuf,
    pub engine: Engine,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Waiting,
    Running { frame: u64, of: u64, per_second: f64 },
    Done { bytes: u64, took: Duration },
    Canceled { at: u64, of: u64 },
    /// in plain words, never a code from ffmpeg
    Failed { why: String },
    /// the source file itself could not be read on, in plain words: a fault in the file, the one failure the list marks
    /// in amber (the ui's, 2026-11-27)
    Damaged { why: String },
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn spec(preset: Preset) -> Spec {
        Spec { preset, trim: None, quality: Stop::Balanced, sound: true, notes: false, folder: None, frame: Frame::Crop { at: 0.5 }, loudness: false, fit_under: preset.fit_under(), advanced: Advanced::default() }
    }

    /// a 4k clip of 600 frames at 25, 10-bit prores with sound, beside it on d:
    pub(crate) fn uhd() -> Source {
        Source { path: PathBuf::from("D:/shots/wall.mov"), width: 3840, height: 2160, rate: Some((25, 1)), frames: 600, codec: "prores 422 hq".into(), bit_depth: 10, sound: true, sequence: false, hdr: false }
    }

    fn here(names: &[&str]) -> Encoders {
        Encoders { working: names.iter().map(|n| n.to_string()).collect() }
    }

    /// the dev pc's encoders, as adr 0011 measured them
    fn pc() -> Encoders {
        here(&["h264_nvenc", "hevc_nvenc", "h264_mf", "aac_mf", "prores_ks", "hap", "png", "pcm_s24le"])
    }

    /// the base m2's, as the probe found them on 2026-11-28, hap among them now its ffmpeg has snappy (adr 0011)
    fn mac() -> Encoders {
        here(&["h264_videotoolbox", "hevc_videotoolbox", "prores_videotoolbox", "prores_ks", "hap", "aac_at", "png", "pcm_s24le"])
    }

    /// what each preset makes of a 4k prores clip with sound on the dev pc: its name, size, rate, words and engine
    #[test]
    fn every_preset_is_planned() {
        let plans: Vec<(Preset, Plan)> = Preset::ALL.iter().map(|&preset| (preset, plan(&spec(preset), &uhd(), &pc()))).collect();
        let rows: Vec<(Preset, &str, (u32, u32), &str, &str, &str, Engine)> = plans
            .iter()
            .map(|(preset, p)| {
                assert_eq!(p.refused, None, "{preset:?}");
                assert_eq!((p.rate, p.frames), (Some((25, 1)), 600), "{preset:?}");
                (*preset, p.to.file_name().unwrap().to_str().unwrap(), (p.width, p.height), p.codec.as_str(), p.sound.as_str(), p.encoder.as_str(), p.engine)
            })
            .collect();
        let want = [
            (Preset::SameAsSource, "wall_copy.mov", (3840, 2160), "prores 422 hq", "as the source", "copied, not re-encoded", Engine::Copy),
            (Preset::RemoveAudio, "wall_nosound.mov", (3840, 2160), "prores 422 hq", "no audio", "copied, not re-encoded", Engine::Copy),
            (Preset::SoundAlone, "wall_sound.wav", (3840, 2160), "no picture", "pcm 24-bit", "decoded by eyepiece", Engine::Copy),
            (Preset::Review, "wall_review.mp4", (1920, 1080), "h.264", "aac 256 kb/s", "nvidia h.264", Engine::Gpu),
            (Preset::ProRes, "wall_prores.mov", (3840, 2160), "prores 422 hq", "pcm 24-bit", "ffmpeg prores", Engine::Cpu),
            (Preset::HapQ, "wall_hapq.mov", (3840, 2160), "hap q", "pcm 24-bit", "ffmpeg hap", Engine::Cpu),
            (Preset::ImageSequence, "wall_png", (3840, 2160), "png 16-bit", "no audio", "ffmpeg png", Engine::Cpu),
            (Preset::YouTube, "wall_youtube.mp4", (3840, 2160), "h.264", "aac 256 kb/s · 384 asked", "nvidia h.264", Engine::Gpu),
            (Preset::Vertical, "wall_vertical.mp4", (1080, 1920), "h.264", "aac 256 kb/s", "nvidia h.264", Engine::Gpu),
            (Preset::FrameRate, "wall_framerate.mp4", (3840, 2160), "h.264", "aac 256 kb/s", "nvidia h.264", Engine::Gpu),
            (Preset::X, "wall_x.mp4", (1920, 1080), "h.264", "aac 256 kb/s", "nvidia h.264", Engine::Gpu),
            (Preset::Facebook, "wall_facebook.mp4", (1920, 1080), "h.264", "aac 256 kb/s", "nvidia h.264", Engine::Gpu),
            (Preset::LinkedIn, "wall_linkedin.mp4", (1920, 1080), "h.264", "aac 256 kb/s", "nvidia h.264", Engine::Gpu),
            (Preset::Vimeo, "wall_vimeo.mp4", (3840, 2160), "h.264", "aac 256 kb/s", "nvidia h.264", Engine::Gpu),
        ];
        assert_eq!(rows, want);
    }

    /// on the mac: apple's h.264, hevc and prores on its media engine, apple's aac up to 320, and ffmpeg's hap
    #[test]
    fn a_mac_plans_with_apples_encoders() {
        let words = |preset| {
            let p = plan(&spec(preset), &uhd(), &mac());
            (p.encoder, p.sound, p.engine, p.refused)
        };
        assert_eq!(words(Preset::Review), ("apple h.264".into(), "aac 256 kb/s".into(), Engine::Gpu, None));
        assert_eq!(words(Preset::YouTube), ("apple h.264".into(), "aac 320 kb/s · 384 asked".into(), Engine::Gpu, None));
        assert_eq!(words(Preset::ProRes), ("apple prores".into(), "pcm 24-bit".into(), Engine::Gpu, None));
        assert_eq!(words(Preset::HapQ), ("ffmpeg hap".into(), "pcm 24-bit".into(), Engine::Cpu, None));
    }

    /// the platforms' bit rates are their own figures at the middle stop: youtube's at 4k 25 fps 40 Mb/s with 256 kb/s
    /// of sound, its 1080p at 60 12 Mb/s, framerate.tv's 1080p 10, 9:16's 10, x's never over 25
    #[test]
    fn a_platforms_middle_stop_is_its_figure() {
        let bits = |preset, source: &Source| plan(&spec(preset), source, &pc()).bit_rate;
        assert_eq!(bits(Preset::YouTube, &uhd()), Some(40_256_000));
        let hd60 = Source { width: 1920, height: 1080, rate: Some((60, 1)), ..uhd() };
        assert_eq!(bits(Preset::YouTube, &hd60), Some(12_256_000));
        assert_eq!(bits(Preset::FrameRate, &hd60), Some(10_256_000));
        assert_eq!(bits(Preset::Vertical, &hd60), Some(10_256_000));
        assert_eq!(bits(Preset::Facebook, &hd60), Some(12_256_000));
        // x fits under 512 MB: 600 frames at 25 is 24 s, which would allow about 165 Mb/s; x takes 25 at most
        assert_eq!(bits(Preset::X, &uhd()), Some(25_000_000 + 256_000));
        let hdr = Source { hdr: true, ..uhd() };
        let p = plan(&spec(Preset::YouTube), &hdr, &pc());
        assert_eq!((p.codec.as_str(), p.encoder.as_str(), p.bit_rate), ("hevc 10-bit · hdr, as the source", "nvidia hevc", Some(50_256_000)));
        // review at the middle stop takes nvidia's quality, so its size is not known ahead
        assert_eq!(plan(&spec(Preset::Review), &uhd(), &pc()).bit_rate, None);
        // and its size from the bit rate and the length: 40.256 Mb/s for 24 s
        assert_eq!(plan(&spec(Preset::YouTube), &uhd(), &pc()).bytes, Some(120_768_000));
    }

    /// each encoder's setting for each stop (decision 10): nvidia's -cq, apple silicon's -q:v, a bit rate around the
    /// figure for the rest; prores' profiles with 422 hq in the middle, hap or hap q, and png none
    #[test]
    fn the_stops_are_each_encoders_own() {
        let stops = [Stop::Smallest, Stop::Small, Stop::Balanced, Stop::High, Stop::Highest];
        let each = |encoder: &str, apple: bool| stops.map(|stop| quality(encoder, stop, 8_000_000, None, apple));
        assert_eq!(each("h264_nvenc", false), [30, 27, 23, 20, 17].map(Quality::Cq));
        assert_eq!(each("hevc_nvenc", false), [30, 27, 23, 20, 17].map(Quality::Cq));
        assert_eq!(each("h264_videotoolbox", true), [45, 55, 65, 75, 85].map(Quality::Q));
        // an intel mac's takes a bit rate, as windows' own and the other cards' do
        for encoder in ["h264_videotoolbox", "h264_mf", "h264_qsv", "hevc_amf"] {
            assert_eq!(each(encoder, false), [4_000_000, 6_000_000, 8_000_000, 12_000_000, 16_000_000].map(Quality::Bits), "{encoder}");
        }
        assert_eq!(each("prores_ks", false), ["lt", "standard", "hq", "4444", "xq"].map(Quality::Profile));
        assert_eq!(each("prores_videotoolbox", true), ["lt", "standard", "hq", "4444", "xq"].map(Quality::Profile));
        assert_eq!(each("hap", false), ["hap", "hap", "hap_q", "hap_q", "hap_q"].map(Quality::Hap));
        assert_eq!(each("png", false), [Quality::None; 5]);
        // a bit rate asked for beats the slider
        assert_eq!(quality("h264_nvenc", Stop::Highest, 8_000_000, Some(3_000_000), false), Quality::Bits(3_000_000));
        // the platforms walk the ladder about their figure on every encoder
        let at = |stop| plan(&Spec { quality: stop, ..spec(Preset::Facebook) }, &uhd(), &pc()).bit_rate.map(|b| b - 256_000);
        assert_eq!(stops.map(at), [4_000_000, 6_000_000, 8_000_000, 12_000_000, 16_000_000].map(Some));
        // and prores' words follow the profile
        let words = |stop| plan(&Spec { quality: stop, ..spec(Preset::ProRes) }, &uhd(), &pc()).codec;
        assert_eq!(stops.map(words), ["prores 422 lt", "prores 422", "prores 422 hq", "prores 4444", "prores 4444 xq"]);
    }

    /// "fit under" works the bit rate out from the length, less the sound, with room for the container: 100 MB for 24 s
    #[test]
    fn fit_under_works_the_bit_rate_out_from_the_length() {
        let fit = Spec { fit_under: Some(20 << 20), ..spec(Preset::Review) };
        let p = plan(&fit, &uhd(), &pc());
        assert_eq!(p.bit_rate, Some(((20u64 << 20) as f64 * 8.0 * 0.97 / 24.0) as u64));
        assert!(p.bytes.unwrap() <= 20 << 20 && p.bytes.unwrap() > 19 << 20, "{p:?}");
        // never past the top stop, which a short clip would otherwise take far beyond
        assert_eq!(plan(&Spec { fit_under: Some(5 << 30), ..spec(Preset::Review) }, &uhd(), &pc()).bit_rate, Some(16_256_000));
        // a size too small for the length is refused
        let tiny = Spec { fit_under: Some(100_000), ..spec(Preset::Review) };
        assert_eq!(plan(&tiny, &uhd(), &pc()).refused.as_deref(), Some("100 KB is too little for this length"));
    }

    /// sizes: review fits 1920 × 1080 either way up and never grows a picture; 9:16 crops a wide picture at the part
    /// asked, or fits it with bars; hap pads to blocks of 4; h.264 evens an odd side
    #[test]
    fn sizes_keep_the_shape() {
        let at = |preset, (width, height): (u32, u32)| {
            let p = plan(&spec(preset), &Source { width, height, ..uhd() }, &pc());
            (p.width, p.height)
        };
        assert_eq!(at(Preset::Review, (4096, 2160)), (1920, 1012));
        assert_eq!(at(Preset::Review, (1080, 1920)), (1080, 1920));
        assert_eq!(at(Preset::Review, (2160, 3840)), (1080, 1920));
        assert_eq!(at(Preset::Review, (1280, 720)), (1280, 720));
        assert_eq!(at(Preset::X, (1920, 1200)), (1920, 1200));
        assert_eq!(at(Preset::Vimeo, (1919, 1081)), (1920, 1082));
        assert_eq!(at(Preset::HapQ, (1918, 1081)), (1920, 1084));
        let (size, picture) = vertical((3840, 2160), Frame::Crop { at: 0.0 });
        assert_eq!((size, picture), ((1080, 1920), Picture::Cropped(0, 0, 1214, 2160)));
        assert_eq!(vertical((3840, 2160), Frame::Crop { at: 1.0 }).1, Picture::Cropped(2626, 0, 1214, 2160));
        assert_eq!(vertical((1080, 2400), Frame::Crop { at: 0.3 }).1, Picture::Cropped(0, 240, 1080, 1920));
        assert_eq!(vertical((3840, 2160), Frame::Bars).1, Picture::Bars);
        let asked = Spec { advanced: Advanced { size: Some((1280, 720)), ..Advanced::default() }, ..spec(Preset::ProRes) };
        assert_eq!(recipe(&asked, &uhd(), &pc()).0.picture, Picture::Scaled);
    }

    /// a platform's rate is the source's at 60 or under: 120 goes at 60, 119.88 at 59.94, with half the frames
    #[test]
    fn a_platform_takes_60_frames_a_second_at_most() {
        assert_eq!([(120, 1), (120000, 1001), (60, 1), (100, 1), (24000, 1001), (240, 1)].map(at_most_60), [(60, 1), (60000, 1001), (60, 1), (50, 1), (24000, 1001), (60, 1)]);
        // a rate in a file's own terms is the same rate: 12288/512 is 24, and nothing changes it
        assert_eq!(plan(&spec(Preset::YouTube), &Source { rate: Some((12288, 512)), ..uhd() }, &pc()).rate, Some((24, 1)));
        assert_eq!(recipe(&spec(Preset::YouTube), &Source { rate: Some((12288, 512)), ..uhd() }, &pc()).0.rate_in, Some((24, 1)));
        let fast = Source { rate: Some((120, 1)), frames: 75, ..uhd() };
        let p = plan(&spec(Preset::YouTube), &fast, &pc());
        assert_eq!((p.rate, p.frames), (Some((60, 1)), 38));
        // review and the copies keep it
        assert_eq!(plan(&spec(Preset::Review), &fast, &pc()).rate, Some((120, 1)));
        let half = Spec { advanced: Advanced { rate: Some((60, 1)), ..Advanced::default() }, ..spec(Preset::ProRes) };
        assert_eq!(plan(&half, &fast, &pc()).frames, 38);
    }

    /// a trim keeps its out frame, as editors' marks do: in 55, out 129 is 75 frames
    #[test]
    fn a_trim_keeps_its_out_frame() {
        let trimmed = Spec { trim: Some((55, 129)), ..spec(Preset::ProRes) };
        let (r, refused) = recipe(&trimmed, &uhd(), &pc());
        assert_eq!((r.frames, r.count, refused), ((55, 129), 75, None));
        assert_eq!(plan(&trimmed, &uhd(), &pc()).to, PathBuf::from("D:/shots/wall_prores.mov"));
        assert_eq!(plan(&Spec { trim: Some((55, 129)), ..spec(Preset::SameAsSource) }, &uhd(), &pc()).to, PathBuf::from("D:/shots/wall_trim.mov"));
    }

    /// every refusal, in plain words
    #[test]
    fn refusals_say_why() {
        let refused = |spec: &Spec, source: &Source, encoders: &Encoders| plan(spec, source, encoders).refused;
        let seq = Source { path: PathBuf::from("D:/shots/plate.0001.exr"), sequence: true, sound: false, codec: "exr".into(), ..uhd() };
        for preset in [Preset::SameAsSource, Preset::RemoveAudio, Preset::SoundAlone] {
            assert_eq!(refused(&spec(preset), &seq, &pc()).as_deref(), Some("an image sequence is not copied: choose a re-encode"), "{preset:?}");
        }
        assert_eq!(refused(&spec(Preset::ProRes), &seq, &pc()), None, "a re-encode takes a sequence");
        let silent = Source { sound: false, ..uhd() };
        assert_eq!(refused(&spec(Preset::SoundAlone), &silent, &pc()).as_deref(), Some("the clip has no sound"));
        assert_eq!(refused(&spec(Preset::RemoveAudio), &silent, &pc()).as_deref(), Some("the clip has no sound to leave out"));
        assert_eq!(refused(&Spec { trim: Some((10, 600)), ..spec(Preset::Review) }, &uhd(), &pc()).as_deref(), Some("the trim is not in this clip"));
        let varying = Source { rate: None, ..uhd() };
        assert_eq!(refused(&Spec { trim: Some((10, 20)), ..spec(Preset::Review) }, &varying, &pc()).as_deref(), Some("a trim of a clip whose frames do not all last the same is not exported yet: export the whole clip"));
        assert_eq!(refused(&Spec { trim: Some((10, 20)), ..spec(Preset::SameAsSource) }, &varying, &pc()), None, "a copy cuts by the file's own table");
        let mp4 = |preset| Spec { advanced: Advanced { container: Some(Container::Mp4), ..Advanced::default() }, ..spec(preset) };
        assert_eq!(refused(&mp4(Preset::ProRes), &uhd(), &pc()).as_deref(), Some("prores goes in mov, not mp4"));
        assert_eq!(refused(&mp4(Preset::HapQ), &uhd(), &pc()).as_deref(), Some("hap goes in mov, not mp4"));
        let hevc = Spec { advanced: Advanced { codec: Some(Codec::Hevc), ..Advanced::default() }, ..spec(Preset::Review) };
        let windows_own = here(&["h264_mf", "aac_mf", "prores_ks", "png"]);
        assert_eq!(refused(&hevc, &uhd(), &windows_own), Some(format!("{MACHINE} has no encoder for hevc")));
        let p = plan(&spec(Preset::Review), &uhd(), &windows_own);
        assert_eq!((p.encoder.as_str(), p.engine, p.refused), ("windows' own h.264, baseline only", Engine::Cpu, None));
        let no_aac = here(&["h264_nvenc", "prores_ks", "png"]);
        assert_eq!(refused(&spec(Preset::Review), &uhd(), &no_aac), Some(format!("{MACHINE} has no aac encoder: turn the sound off")));
        assert_eq!(refused(&Spec { sound: false, ..spec(Preset::Review) }, &uhd(), &no_aac), None);
    }

    /// before the first export has probed, nothing is refused for want of an encoder, and the foot says when it is found
    #[test]
    fn a_plan_before_the_probe_refuses_nothing() {
        for preset in Preset::ALL {
            let p = plan(&spec(preset), &uhd(), &Encoders::default());
            assert_eq!(p.refused, None, "{preset:?}");
            if preset.group() != Group::Copy {
                assert_eq!(p.encoder, "found as the first export starts", "{preset:?}");
            }
        }
        assert_eq!(plan(&spec(Preset::YouTube), &uhd(), &Encoders::default()).sound, format!("aac {AAC_HERE} kb/s · 384 asked"));
        assert_eq!(plan(&spec(Preset::Review), &uhd(), &Encoders::default()).engine, Engine::Gpu);
    }

    /// names: beside the clip or in the folder asked for, numbered from the second, a sequence's without its number
    #[test]
    fn names_are_the_clips_and_the_presets() {
        let source = Source { path: PathBuf::from("D:/shots/shot.v2.mov"), ..uhd() };
        assert_eq!(name(&spec(Preset::Review), &source, 1), PathBuf::from("D:/shots/shot.v2_review.mp4"));
        assert_eq!(name(&spec(Preset::Review), &source, 3), PathBuf::from("D:/shots/shot.v2_review 3.mp4"));
        assert_eq!(name(&Spec { folder: Some("E:/out".into()), ..spec(Preset::ProRes) }, &source, 1), PathBuf::from("E:/out/shot.v2_prores.mov"));
        assert_eq!(name(&Spec { sound: false, ..spec(Preset::SameAsSource) }, &source, 1), PathBuf::from("D:/shots/shot.v2_nosound.mov"));
        assert_eq!(name(&Spec { trim: Some((1, 2)), ..spec(Preset::RemoveAudio) }, &source, 1), PathBuf::from("D:/shots/shot.v2_trim_nosound.mov"));
        let seq = Source { path: PathBuf::from("D:/shots/plate_0012.exr"), sequence: true, ..uhd() };
        assert_eq!(name(&spec(Preset::ImageSequence), &seq, 1), PathBuf::from("D:/shots/plate_png"));
        assert_eq!(name(&spec(Preset::Vertical), &seq, 2), PathBuf::from("D:/shots/plate_vertical 2.mp4"));
        let hevc_mov = Spec { advanced: Advanced { codec: Some(Codec::Hevc), container: Some(Container::Mov), ..Advanced::default() }, ..spec(Preset::Review) };
        assert_eq!(name(&hevc_mov, &source, 1), PathBuf::from("D:/shots/shot.v2_review.mov"));
    }

    /// the partial name keeps the extension last, so the kind of file is still named; a folder's goes after it
    #[test]
    fn the_partial_name_keeps_the_extension() {
        assert_eq!(partial(Path::new("D:/a/wall_review.mp4"), false), PathBuf::from("D:/a/wall_review.partial.mp4"));
        assert_eq!(partial(Path::new("D:/a/wall_review 2.mp4"), false), PathBuf::from("D:/a/wall_review 2.partial.mp4"));
        assert_eq!(partial(Path::new("D:/a/shot.v2_png"), true), PathBuf::from("D:/a/shot.v2_png.partial"));
    }

    /// the panel calls plan every frame: it opens nothing and starts nothing, and a thousand of every preset take a
    /// small part of a frame even in a debug build
    #[test]
    fn a_plan_is_quick_enough_for_every_frame() {
        let started = std::time::Instant::now();
        for _ in 0..1000 {
            for preset in Preset::ALL {
                std::hint::black_box(plan(&spec(preset), &uhd(), &pc()));
            }
        }
        let each = started.elapsed() / 14_000;
        println!("a plan: {} µs", each.as_secs_f64() * 1e6);
        assert!(each < Duration::from_micros(200), "{each:?}");
    }

    /// one export on the graphics card and one on the cpu at a time, in the list's order, and every copy; encodes wait
    /// for the probe
    #[test]
    fn the_scheduler_keeps_its_limits() {
        let (w, r) = (State::Waiting, State::Running { frame: 1, of: 9, per_second: 0.0 });
        let done = State::Done { bytes: 1, took: Duration::ZERO };
        let list = [(Engine::Gpu, &w), (Engine::Gpu, &w), (Engine::Cpu, &w), (Engine::Copy, &w), (Engine::Cpu, &w), (Engine::Copy, &w)];
        assert_eq!(startable(&list, true), [0, 2, 3, 5]);
        assert_eq!(startable(&list, false), [3, 5]);
        let busy = [(Engine::Gpu, &r), (Engine::Gpu, &w), (Engine::Cpu, &done), (Engine::Cpu, &w), (Engine::Copy, &r), (Engine::Copy, &w)];
        assert_eq!(startable(&busy, true), [3, 5]);
        assert!(startable(&[(Engine::Cpu, &r), (Engine::Cpu, &w)], true).is_empty());
    }
}
