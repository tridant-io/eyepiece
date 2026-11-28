//! export (adr 0009, adr 0011): a clip, or the videos picked in the browser, copied or re-encoded to a preset and
//! written beside the clip. these are the shapes the panel (`ui::export`) and the engine agree on: what an export is
//! asked to make (`Spec`), and how each one stands in the list (`Row`). the design is the review page "Eyepiece export
//! panel", decisions 1 to 15 (the owner, 2026-11-27).

use std::path::PathBuf;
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
    pub width: u32,
    pub height: u32,
    /// the file's own rate, when it has one
    pub rate: Option<(i64, i64)>,
    pub frames: u64,
    /// as the metadata panel names it: "h.264", "prores 422 hq"
    pub codec: String,
    pub bit_depth: u32,
    pub sound: bool,
    /// a numbered run of stills (re-encodes take one; copies don't)
    pub sequence: bool,
    /// hlg or pq: kept as it is, and said so (decision 15)
    pub hdr: bool,
}

/// what this machine can encode, as the first export found it (adr 0011). the engine fills it.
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

/// works out what `spec` makes of `source` on a machine with `encoders`. the engine's; this stand-in names the file
/// and keeps the source's shape until it lands.
pub fn plan(spec: &Spec, source: &Source, _encoders: &Encoders) -> Plan {
    let stem = source.path.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let folder = spec.folder.clone().or_else(|| source.path.parent().map(PathBuf::from)).unwrap_or_default();
    Plan {
        to: folder.join(format!("{stem}_export")),
        width: source.width,
        height: source.height,
        rate: source.rate,
        frames: spec.trim.map_or(source.frames, |(from, to)| (to + 1 - from) as u64),
        codec: source.codec.clone(),
        sound: if spec.sound && source.sound { "sound".into() } else { "no audio".into() },
        engine: if spec.preset.group() == Group::Copy { Engine::Copy } else { Engine::Gpu },
        encoder: String::new(),
        bit_rate: None,
        bytes: None,
        refused: None,
    }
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
