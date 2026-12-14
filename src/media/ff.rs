//! ffmpeg, behind small safe wrappers. it reads containers and decodes; it never opens a file itself.

use super::dnx::levels::{self, Levels};
use ffmpeg_sys_next as ffi;
use std::ffi::{c_int, c_void, CStr, CString};
use std::sync::atomic::AtomicBool;
use std::fs::File;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

pub use ffi::AVMediaType;

// the two errno values ffmpeg's error codes are built from, the same on every system we build for
const EIO: c_int = 5;
const EINVAL: c_int = 22;
const IO_BUFFER: usize = 1 << 16;

pub fn err(code: i32) -> String {
    let mut buf = [0i8; 128];
    unsafe {
        ffi::av_strerror(code, buf.as_mut_ptr(), buf.len());
        CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
    }
}

/// a codec tag as its four letters.
pub fn fourcc(tag: u32) -> String {
    tag.to_le_bytes().iter().map(|&b| if (32..127).contains(&b) { b as char } else { '.' }).collect()
}

/// reads up to `buf.len()` bytes at `pos`, without a shared file position: safe from any thread.
pub fn read_some(f: &File, buf: &mut [u8], pos: u64) -> std::io::Result<usize> {
    #[cfg(windows)]
    {
        std::os::windows::fs::FileExt::seek_read(f, buf, pos)
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_at(f, buf, pos)
    }
}

/// reads exactly `buf.len()` bytes at `pos`.
pub fn read_at(f: &File, buf: &mut [u8], pos: u64) -> std::io::Result<()> {
    let mut done = 0;
    while done < buf.len() {
        match read_some(f, &mut buf[done..], pos + done as u64)? {
            0 => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            n => done += n,
        }
    }
    Ok(())
}

/// opens a media file the only way the player may: shared for read, write and delete, so a render can overwrite,
/// rename over or delete and recreate a clip that is open (gate 5). rust's own open does this on windows, and
/// nothing is ever refused on the other systems; ffmpeg's own open does not, which is why it never gets the path.
pub fn open_shared(path: &str) -> Result<File, String> {
    File::open(path).map_err(|e| format!("{path}: {e}"))
}

/// what ffmpeg reads through: our own handle and our own position.
struct Io {
    file: File,
    pos: u64,
}

unsafe extern "C" fn io_read(opaque: *mut c_void, buf: *mut u8, size: c_int) -> c_int {
    let io = &mut *(opaque as *mut Io);
    match read_some(&io.file, std::slice::from_raw_parts_mut(buf, size as usize), io.pos) {
        Ok(0) => ffi::AVERROR_EOF,
        Ok(n) => {
            io.pos += n as u64;
            n as c_int
        }
        Err(_) => -EIO,
    }
}

unsafe extern "C" fn io_seek(opaque: *mut c_void, offset: i64, whence: c_int) -> i64 {
    let io = &mut *(opaque as *mut Io);
    let len = io.file.metadata().map(|m| m.len() as i64).unwrap_or(-1);
    if whence & ffi::AVSEEK_SIZE as c_int != 0 {
        return len;
    }
    let to = match whence & 3 {
        0 => offset,
        1 => io.pos as i64 + offset,
        2 => len + offset,
        _ => -1,
    };
    if to < 0 {
        return -EINVAL as i64;
    }
    io.pos = to as u64;
    to
}

/// one video stream as the container describes it. the frame count and rate are not here on purpose: they come from
/// the sample table (see `Timeline`), never from ffmpeg's summary fields (adr 0003).
pub struct Video {
    pub index: usize,
    pub codec_name: String,
    pub tag: u32,
    pub width: usize,
    pub height: usize,
    /// seconds per time unit, as a ratio
    pub time_base: (i64, i64),
}

/// one stored sample of a stream: where it lies in the file, its time in the stream's units (from a sample table its
/// decode time; counted by `Input::count`, when it is shown, which is what mov's and mkv's seeking go by), and whether
/// decoding can start at it.
#[derive(Clone, Copy)]
pub struct Sample {
    pub pos: u64,
    pub size: usize,
    pub time: i64,
    pub key: bool,
    /// stored but not shown: an edit list starts the clip after it (a clip cut out of a longer one keeps the frames
    /// its first shown frame was built from). the decoder still needs it; it is not a frame of the clip
    pub hidden: bool,
}

pub struct Input {
    pub ctx: *mut ffi::AVFormatContext,
    pb: *mut ffi::AVIOContext,
    io: *mut Io,
    /// a second probe of an mxf crashes ffmpeg's reader, so a file is probed once
    probed: bool,
    /// the picture stream and its rgb levels, where the dnx container gives them
    dnx_rgb: Option<(usize, Levels)>,
    /// media composer's export settings, for the metadata panel only
    adhr: Option<(usize, levels::Adhr)>,
}

// the context is only ever used by the thread that holds the Input
unsafe impl Send for Input {}

impl Input {
    /// reads a container's header through our own shared handle. nothing is decoded.
    pub fn open(path: &str) -> Result<Input, String> {
        let file = open_shared(path)?;
        let name = CString::new(path).map_err(|e| e.to_string())?;
        unsafe {
            let io = Box::into_raw(Box::new(Io { file, pos: 0 }));
            let mut pb = ffi::avio_alloc_context(ffi::av_malloc(IO_BUFFER) as *mut u8, IO_BUFFER as c_int, 0, io as *mut c_void, Some(io_read), None, Some(io_seek));
            let mut ctx = ffi::avformat_alloc_context();
            (*ctx).pb = pb;
            // the name is only a hint for telling the container apart; ffmpeg has the handle already and opens nothing
            let r = ffi::avformat_open_input(&mut ctx, name.as_ptr(), ptr::null(), ptr::null_mut());
            if r < 0 {
                // ffmpeg freed its own context on failure; the i/o side is ours
                ffi::av_freep(&mut (*pb).buffer as *mut *mut u8 as *mut c_void);
                ffi::avio_context_free(&mut pb);
                drop(Box::from_raw(io));
                return Err(format!("{path}: {}", err(r)));
            }
            let mut input = Input { ctx, pb, io, probed: false, dnx_rgb: None, adhr: None };
            // mxf's reader gives the picture's stored height (1088 for 1080 lines) and no pixel format (which a copy
            // into mxf needs), which only a probe of the stream puts right
            let mxf = input.format_name() == "mxf";
            if mxf {
                input.probe().map_err(|e| format!("{path}: {e}"))?;
            }
            input.dnx_rgb = input.read_dnx_tags(mxf);
            Ok(input)
        }
    }

    /// fill in the range tags the demuxers skip. codecpar feeds metadata and the muxer of a trim as well as
    /// decoding. a quicktime track has its own id. in mxf only take the descriptor of a lone picture stream.
    fn read_dnx_tags(&mut self, mxf: bool) -> Option<(usize, Levels)> {
        use ffi::AVColorRange::*;
        unsafe {
            let stream = |i| *(*self.ctx).streams.add(i);
            let mut pictures = (0..self.streams()).filter(|&i| (*(*stream(i)).codecpar).codec_type == AVMediaType::AVMEDIA_TYPE_VIDEO);
            let i = pictures.next()?;
            let st = stream(i);
            let par = (*st).codecpar;
            if (*par).codec_id != ffi::AVCodecID::AV_CODEC_ID_DNXHD {
                return None;
            }
            let file = &(*self.io).file;
            if (*par).codec_tag == u32::from_le_bytes(*b"AVdh") {
                self.adhr = levels::mov(file, (*st).id as u32).map(|tags| (i, tags));
            }
            if (*par).color_range != AVCOL_RANGE_UNSPECIFIED {
                return None;
            }
            let (range, rgb) = if mxf && pictures.next().is_none() {
                (levels::mxf(file)?.levels, true)
            } else {
                let (_, tags) = self.adhr.as_ref()?;
                (tags.levels?, tags.cid == 1270)
            };
            (*par).color_range = match range { Levels::Video => AVCOL_RANGE_MPEG, Levels::Full => AVCOL_RANGE_JPEG };
            rgb.then_some((i, range))
        }
    }

    pub fn dnx_rgb(&self, stream: usize) -> Option<Levels> {
        self.dnx_rgb.filter(|&(i, _)| i == stream).map(|(_, range)| range)
    }

    pub fn avid_depth(&self, stream: usize, cid: u32) -> Option<u32> {
        let (i, tags) = self.adhr.as_ref()?;
        if *i == stream && tags.cid == cid { tags.bits } else { None }
    }

    /// the first picture stream. an attached picture (an mp3's or m4a's cover art) is no picture of the clip's: a file
    /// with only that is sound.
    pub fn first_video(&self) -> Option<Video> {
        let n = unsafe { (*self.ctx).nb_streams } as usize;
        (0..n).find_map(|i| unsafe {
            let st = *(*self.ctx).streams.add(i);
            let par = (*st).codecpar;
            ((*par).codec_type == AVMediaType::AVMEDIA_TYPE_VIDEO && (*st).disposition & ffi::AV_DISPOSITION_ATTACHED_PIC == 0).then(|| Video {
                index: i,
                codec_name: CStr::from_ptr(ffi::avcodec_get_name((*par).codec_id)).to_string_lossy().into_owned(),
                tag: (*par).codec_tag,
                width: (*par).width.max(0) as usize,
                height: (*par).height.max(0) as usize,
                time_base: ((*st).time_base.num as i64, (*st).time_base.den as i64),
            })
        })
    }

    /// the index of the first sound stream.
    pub fn first_audio(&self) -> Option<usize> {
        let n = unsafe { (*self.ctx).nb_streams } as usize;
        (0..n).find(|&i| unsafe { (*(**(*self.ctx).streams.add(i)).codecpar).codec_type == AVMediaType::AVMEDIA_TYPE_AUDIO })
    }

    /// every stored sample of a stream, in file order, from the container's own table. the header alone gives this.
    pub fn samples(&self, stream: usize) -> Vec<Sample> {
        unsafe {
            let st = *(*self.ctx).streams.add(stream);
            let n = ffi::avformat_index_get_entries_count(st);
            (0..n)
                .filter_map(|i| {
                    let e = ffi::avformat_index_get_entry(st, i);
                    (!e.is_null()).then(|| Sample { pos: (*e).pos as u64, size: (*e).size() as usize, time: (*e).timestamp, key: (*e).flags() & ffi::AVINDEX_KEYFRAME != 0, hidden: (*e).flags() & ffi::AVINDEX_DISCARD_FRAME != 0 })
                })
                .collect()
        }
    }

    /// how many samples the container's header says a stream has, which for mov and mp4 is the moov's own table:
    /// none, or only the first, for a fragmented mp4. not a frame count (adr 0003).
    pub fn listed(&self, stream: usize) -> i64 {
        unsafe { (**(*self.ctx).streams.add(stream)).nb_frames }
    }

    /// the packet pass: every stored sample of a stream, counted by reading the file's packets from where the reader
    /// is to the end, for a container that lists none up front or whose times do not say when frames are shown.
    /// nothing is decoded, but every packet of the stream is read whole. also gives the times the frames are shown,
    /// in order, leaving out what an edit list hides. `counted` follows how many samples are counted so far, and
    /// setting `stop` ends the pass at the next packet, with an error.
    pub fn count(&mut self, stream: usize, counted: &AtomicUsize, stop: &AtomicBool) -> Result<(Vec<Sample>, Vec<i64>), String> {
        let (mut samples, mut shown) = (Vec::new(), Vec::new());
        unsafe {
            for i in 0..self.streams() {
                (**(*self.ctx).streams.add(i)).discard = if i == stream { ffi::AVDiscard::AVDISCARD_DEFAULT } else { ffi::AVDiscard::AVDISCARD_ALL };
            }
            let mut packet = ffi::av_packet_alloc();
            let end = loop {
                let r = ffi::av_read_frame(self.ctx, packet);
                if r < 0 {
                    break r;
                }
                let p = &*packet;
                if p.stream_index as usize == stream {
                    let hidden = p.flags & ffi::AV_PKT_FLAG_DISCARD != 0;
                    let time = if p.pts != ffi::AV_NOPTS_VALUE { p.pts } else { p.dts };
                    samples.push(Sample { pos: p.pos.max(0) as u64, size: p.size.max(0) as usize, time, key: p.flags & ffi::AV_PKT_FLAG_KEY != 0, hidden });
                    if !hidden {
                        shown.push(time);
                    }
                    counted.store(samples.len(), Ordering::Relaxed);
                }
                ffi::av_packet_unref(packet);
                if stop.load(Ordering::Relaxed) {
                    ffi::av_packet_free(&mut packet);
                    return Err("the count was stopped".into());
                }
            };
            ffi::av_packet_free(&mut packet);
            if end != ffi::AVERROR_EOF {
                return Err(err(end));
            }
        }
        shown.sort_unstable();
        Ok((samples, shown))
    }

    /// when a stream's first stored sample is, in its units: from the index, or where the index has none of it (mkv's
    /// sound) from the stream's first packet, read from where the reader is. 0 for a stream with no packet.
    pub fn first_time(&mut self, stream: usize) -> i64 {
        unsafe {
            let entry = ffi::avformat_index_get_entry(*(*self.ctx).streams.add(stream), 0);
            if !entry.is_null() {
                return (*entry).timestamp;
            }
            let mut packet = ffi::av_packet_alloc();
            let mut time = 0;
            while ffi::av_read_frame(self.ctx, packet) >= 0 {
                let p = &*packet;
                let found = p.stream_index as usize == stream;
                if found {
                    time = if p.dts != ffi::AV_NOPTS_VALUE { p.dts } else { p.pts };
                }
                ffi::av_packet_unref(packet);
                if found {
                    break;
                }
            }
            ffi::av_packet_free(&mut packet);
            time
        }
    }

    /// how long a stream is, as (units, units a second): the stream's own length, else the file's. before `probe`
    /// that is what the container's header states; after it, where the header stated none, ffmpeg's guess from the
    /// bit rate.
    pub fn length(&self, stream: usize) -> Option<(u64, u64)> {
        unsafe {
            let st = *(*self.ctx).streams.add(stream);
            let tb = (*st).time_base;
            match ((*st).duration, (*self.ctx).duration) {
                (d, _) if d != ffi::AV_NOPTS_VALUE && d >= 0 && tb.num > 0 && tb.den > 0 => Some((d as u64 * tb.num as u64, tb.den as u64)),
                (_, d) if d != ffi::AV_NOPTS_VALUE && d >= 0 => Some((d as u64, ffi::AV_TIME_BASE as u64)),
                _ => None,
            }
        }
    }

    /// the container's kind as ffmpeg names it, such as "mov,mp4,m4a,3gp,3g2,mj2" or "matroska,webm".
    pub fn format_name(&self) -> String {
        unsafe { CStr::from_ptr((*(*self.ctx).iformat).name).to_string_lossy().into_owned() }
    }

    pub fn streams(&self) -> usize {
        unsafe { (*self.ctx).nb_streams as usize }
    }

    /// frame numbers a second on a quicktime timecode track, when the file has one: the track's own count, which
    /// need not be the picture's (59.94 pictures are often counted at 30).
    pub fn timecode_base(&self) -> Option<u32> {
        (0..self.streams()).find_map(|i| unsafe {
            let st = *(*self.ctx).streams.add(i);
            let rate = (*st).avg_frame_rate;
            ((*(*st).codecpar).codec_tag == u32::from_le_bytes(*b"tmcd") && rate.num > 0 && rate.den > 0).then(|| (rate.num as f64 / rate.den as f64).round() as u32)
        })
    }

    /// a value from a stream's metadata, or from the container's with no stream.
    pub fn tag(&self, stream: Option<usize>, key: &str) -> Option<String> {
        let key = CString::new(key).ok()?;
        unsafe {
            let dict = match stream {
                Some(i) => (**(*self.ctx).streams.add(i)).metadata,
                None => (*self.ctx).metadata,
            };
            let e = ffi::av_dict_get(dict, key.as_ptr(), ptr::null(), 0);
            (!e.is_null()).then(|| CStr::from_ptr((*e).value).to_string_lossy().into_owned())
        }
    }

    /// a stream's color tags as h.273 codes: primaries, transfer, matrix, then range (0 not stated, 1 video, 2 full).
    /// after `open` they are the container's; after `probe`, also what the decoder took from the stream or assumed
    pub fn color(&self, stream: usize) -> [i32; 4] {
        unsafe {
            let par = (**(*self.ctx).streams.add(stream)).codecpar;
            [(*par).color_primaries as i32, (*par).color_trc as i32, (*par).color_space as i32, (*par).color_range as i32]
        }
    }

    /// a stream's pixel aspect, as (the container's, the coded stream's), each (width, height) where it is stated: the
    /// container's from its own header (mov's pasp, mkv's display size), the stream's from its parameters (h.264's
    /// and hevc's vui, read by `probe`).
    pub fn pixel_aspect(&self, stream: usize) -> (Option<(i32, i32)>, Option<(i32, i32)>) {
        let stated = |q: ffi::AVRational| (q.num > 0 && q.den > 0).then_some((q.num, q.den));
        unsafe {
            let st = *(*self.ctx).streams.add(stream);
            (stated((*st).sample_aspect_ratio), stated((*(*st).codecpar).sample_aspect_ratio))
        }
    }

    /// how a stream asks to be turned for the screen, from its display matrix (`rotation`). None when it has none.
    pub fn turn(&self, stream: usize) -> Option<(f64, bool)> {
        unsafe {
            let par = (**(*self.ctx).streams.add(stream)).codecpar;
            let side = ffi::av_packet_side_data_get((*par).coded_side_data, (*par).nb_coded_side_data, ffi::AVPacketSideDataType::AV_PKT_DATA_DISPLAYMATRIX);
            (!side.is_null() && (*side).size >= 36).then(|| rotation(ptr::read_unaligned((*side).data as *const [i32; 9])))
        }
    }

    /// after `probe`: the coded stream's profile, by the codec's own name for it, and its level as the stream numbers
    /// it. none where the stream does not say.
    pub fn profile(&self, stream: usize) -> (Option<String>, Option<i32>) {
        unsafe {
            let par = (**(*self.ctx).streams.add(stream)).codecpar;
            let name = ffi::avcodec_profile_name((*par).codec_id, (*par).profile);
            let name = (!name.is_null()).then(|| CStr::from_ptr(name).to_string_lossy().to_lowercase());
            (name, ((*par).level > 0).then_some((*par).level))
        }
    }

    /// every audio stream, as the container describes it. read before `probe`, which fills a missing length with a guess.
    pub fn audio(&self) -> Vec<Audio> {
        (0..self.streams())
            .filter_map(|i| unsafe {
                let st = *(*self.ctx).streams.add(i);
                let par = (*st).codecpar;
                ((*par).codec_type == AVMediaType::AVMEDIA_TYPE_AUDIO).then(|| Audio {
                    codec_name: CStr::from_ptr(ffi::avcodec_get_name((*par).codec_id)).to_string_lossy().into_owned(),
                    channels: (*par).ch_layout.nb_channels.max(0) as usize,
                    sample_rate: (*par).sample_rate.max(0) as usize,
                    seconds: ((*st).duration != ffi::AV_NOPTS_VALUE).then(|| (*st).duration as f64 * (*st).time_base.num as f64 / (*st).time_base.den as f64),
                })
            })
            .collect()
    }

    /// one sound stream as far as it is described yet: before `probe` by the container alone, after it by the stream's
    /// own headers too, and its length then perhaps guessed (`length`).
    pub fn sound(&self, stream: usize) -> Sound {
        unsafe {
            let st = *(*self.ctx).streams.add(stream);
            let par = (*st).codecpar;
            let layout = &(*par).ch_layout;
            // a layout that names its channels, as "stereo" or "5.1(side)"; none where the file gives only a count
            let named = (layout.order != ffi::AVChannelOrder::AV_CHANNEL_ORDER_UNSPEC && layout.nb_channels > 0).then(|| {
                let mut buf = [0i8; 64];
                ffi::av_channel_layout_describe(layout, buf.as_mut_ptr(), buf.len());
                CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
            });
            Sound {
                codec_name: CStr::from_ptr(ffi::avcodec_get_name((*par).codec_id)).to_string_lossy().into_owned(),
                sample_rate: (*par).sample_rate.max(0) as u32,
                channels: layout.nb_channels.max(0) as u32,
                layout: named,
                bits: (*par).bits_per_raw_sample.max(0) as u32,
                duration: ((*st).duration != ffi::AV_NOPTS_VALUE && (*st).duration > 0).then_some((*st).duration),
                time_base: ((*st).time_base.num as i64, (*st).time_base.den as i64),
            }
        }
    }

    /// after `probe`: the whole file's length in seconds as ffmpeg has it, and whether it was only worked out from the
    /// bit rate, the file stating none.
    pub fn file_length(&self) -> Option<(f64, bool)> {
        unsafe {
            let d = (*self.ctx).duration;
            (d != ffi::AV_NOPTS_VALUE && d > 0).then(|| (d as f64 / ffi::AV_TIME_BASE as f64, (*self.ctx).duration_estimation_method == ffi::AVDurationEstimationMethod::AVFMT_DURATION_FROM_BITRATE))
        }
    }

    /// reads and decodes the first packets until every stream's parameters are filled in. what it fills mixes the
    /// file's own values with the decoder's defaults (adr 0003), so callers take only what they can tell apart.
    pub fn probe(&mut self) -> Result<(), String> {
        if self.probed {
            return Ok(());
        }
        match unsafe { ffi::avformat_find_stream_info(self.ctx, ptr::null_mut()) } {
            r if r < 0 => Err(err(r)),
            _ => {
                self.probed = true;
                Ok(())
            }
        }
    }

    /// after `probe`: bits per sample and the chroma subsampling (as powers of two) of the pixels the decoder puts out.
    pub fn depth(&self, stream: usize) -> Option<(u32, (u32, u32))> {
        unsafe {
            let par = (**(*self.ctx).streams.add(stream)).codecpar;
            // the format is a plain int in the c struct
            let d = ffi::av_pix_fmt_desc_get(std::mem::transmute::<i32, ffi::AVPixelFormat>((*par).format));
            (!d.is_null()).then(|| ((*d).comp[0].depth as u32, ((*d).log2_chroma_w as u32, (*d).log2_chroma_h as u32)))
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            ffi::avformat_close_input(&mut self.ctx);
            ffi::av_freep(&mut (*self.pb).buffer as *mut *mut u8 as *mut c_void);
            ffi::avio_context_free(&mut self.pb);
            drop(Box::from_raw(self.io));
        }
    }
}

/// what a display matrix asks of a player: degrees clockwise from 0 to 360, and whether the picture is mirrored
/// first. ffmpeg's angle is counter-clockwise. a matrix that turns the picture over (its determinant is negative) has
/// its mirror taken out first, as a mirror of the stored picture's left and right.
pub fn rotation(mut m: [i32; 9]) -> (f64, bool) {
    let mirror = (m[0] as i64 * m[4] as i64) < (m[1] as i64 * m[3] as i64);
    if mirror {
        // the stored picture's x is what these two multiply
        (m[0], m[1]) = (-m[0], -m[1]);
    }
    ((-unsafe { ffi::av_display_rotation_get(m.as_ptr()) }).rem_euclid(360.0), mirror)
}

/// one sound stream, for a sound file's metadata (`Input::sound`)
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub codec_name: String,
    pub sample_rate: u32,
    pub channels: u32,
    /// ffmpeg's name for the layout, where the file names one
    pub layout: Option<String>,
    /// bits a sample, where the stream states them (pcm by its codec, flac by its header); 0 where it does not
    pub bits: u32,
    /// its length in `time_base` units, where it is stated
    pub duration: Option<i64>,
    pub time_base: (i64, i64),
}

/// one audio stream as the container describes it.
pub struct Audio {
    pub codec_name: String,
    pub channels: usize,
    pub sample_rate: usize,
    /// how long the container says the track is, when it says
    pub seconds: Option<f64>,
}
