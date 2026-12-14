//! avid dnx frames: what a frame header states, laid out as ffmpeg's dnxhddec.c reads a frame.
//!
//! a 4:4:4 frame is coded as rgb, or, where its header allows the color transform, block by block as y'cbcr or rgb
//! (davinci resolve and nuke switch to rgb where color is saturated; adobe media encoder's "rgb 444" codes every block
//! so). our ffmpeg turns those rgb blocks into the frame's y'cbcr (scripts/ffmpeg-patches), so such a frame is y'cbcr.
//! a frame coded as rgb throughout comes out of ffmpeg labeled as its green, blue, red planes while they are red,
//! green, blue: the player reads which it is here.

use super::ff::{self, Sample};

pub mod levels;

/// how an export gets the same rgb picture as the player. the decoder hands over separate rgb planes only if
/// the header rules out the color transform. otherwise it combines both kinds of block into y'cbcr.
#[derive(Clone, Copy)]
pub struct Rgb {
    pub bits: u32,
    pub planes: bool,
    pub levels: levels::Levels,
}

/// the most bytes of key and length an mxf element (klv) puts before its value: a 16-byte key and a 9-byte length.
pub const KLV_MAX: usize = 25;

/// the bytes of a frame that hold what `header` reads.
pub const HEADER: usize = 0x2d;

/// the value of an mxf element, where a frame's place in an mxf file is its element's, else the bytes as they are.
pub fn klv_value(raw: &[u8]) -> &[u8] {
    if !raw.starts_with(&[0x06, 0x0e, 0x2b, 0x34]) || raw.len() < 17 {
        return raw;
    }
    // a length under 128 is its own byte; else the byte says how many bytes hold it
    let start = 17 + if raw[16] < 0x80 { 0 } else { (raw[16] & 0x7f) as usize };
    raw.get(start..).unwrap_or(raw)
}

/// what a dnx frame header states.
pub struct Header {
    /// the compression id, which names the profile
    pub cid: u32,
    pub bits: u32,
    /// 4:4:4, else 4:2:2
    pub full_chroma: bool,
    /// a 4:4:4 picture coded as rgb throughout: one whose header does not allow the color transform
    pub rgb: bool,
    pub alpha: bool,
    /// the matrix as an iso/iec 23091-2 code, as the decoder takes it: 0 for rgb, 2 where the header does not say
    pub matrix: i32,
}

pub fn header(raw: &[u8]) -> Result<Header, String> {
    let (full_chroma, transformed) = (raw.get(0x2c).is_some_and(|b| (b >> 6) & 1 == 1), raw.get(0x2c).is_some_and(|b| b & 1 == 1));
    let bits = check(raw)?;
    let rgb = full_chroma && !transformed;
    Ok(Header { cid: u32::from_be_bytes([raw[0x28], raw[0x29], raw[0x2a], raw[0x2b]]), bits, full_chroma, rgb, alpha: raw[7] & 1 == 1, matrix: matrix(raw[0x2c], rgb) })
}

/// the depth, when `raw` starts with a dnx frame header.
fn check(raw: &[u8]) -> Result<u32, String> {
    match data_offset(raw) {
        Some(_) if raw.len() >= HEADER => {}
        _ => return Err("no dnx frame header in the first frame".into()),
    }
    match raw[0x21] >> 5 {
        1 => Ok(8),
        2 => Ok(10),
        3 => Ok(12),
        other => Err(format!("unknown depth {other} in the frame header")),
    }
}

/// where the blocks start: dnxhd's two header kinds say 0x280, dnxhr's names its own.
fn data_offset(raw: &[u8]) -> Option<usize> {
    let o = u16::from_be_bytes([*raw.get(2)?, *raw.get(3)?]);
    let known = raw[..2] == [0, 0] && (o == 0x280 && matches!(raw.get(4), Some(1 | 2)) || raw.get(4) == Some(&3) && (0x280..=0x2170).contains(&o) && o % 4 == 0);
    known.then_some(o as usize)
}

fn matrix(flags: u8, rgb: bool) -> i32 {
    if rgb { 0 } else { [1, 9, 10, 2][((flags >> 1) & 3) as usize] }
}

/// the first frame's header.
pub fn read(path: &str, sample: &Sample) -> Result<Header, String> {
    let mut raw = vec![0u8; sample.size.min(KLV_MAX + HEADER)];
    ff::read_at(&ff::open_shared(path)?, &mut raw, sample.pos).map_err(|e| format!("{path}: {e}"))?;
    header(klv_value(&raw))
}

/// a dnx profile by its compression id, as dnxhddec.c names them. dnxhd's many ids are its bit rates at each size.
pub fn profile(cid: u32) -> String {
    match cid {
        1270 => "dnxhr 444".into(),
        1271 => "dnxhr hqx".into(),
        1272 => "dnxhr hq".into(),
        1273 => "dnxhr sq".into(),
        1274 => "dnxhr lb".into(),
        _ => format!("dnxhd · cid {cid}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::copy::tests::media;
    use crate::media::ff::Input;

    fn first(path: &str) -> Sample {
        let input = Input::open(path).unwrap();
        input.samples(input.first_video().unwrap().index)[0]
    }

    fn read_clip(name: &str) -> Result<Header, String> {
        let path = media(name).to_string_lossy().into_owned();
        read(&path, &first(&path))
    }

    /// rgb is a 4:4:4 header that does not allow the color transform. one that allows it is y'cbcr, whatever its blocks
    /// are coded as (all rgb, or rgb and y'cbcr by turns), and 4:2:2 is never rgb
    #[test]
    fn rgb_is_what_the_header_says() {
        let said = |name: &str| read_clip(name).map(|h| (h.full_chroma, h.rgb, h.matrix)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(said("dnxhr444_rgb_256.mov"), (true, true, 0));
        assert_eq!(said("dnxhr444_act_rgb_256.mov"), (true, false, 1));
        assert_eq!(said("dnxhr444_mixed_256.mov"), (true, false, 1));
        assert_eq!(said("dnxhr444_256.mov"), (true, false, 1));
        assert_eq!(said("dnxhr_hqx_256.mov"), (false, false, 1));
    }

    /// a first frame too short for a header is refused, not read past
    #[test]
    fn a_frame_cut_short_is_refused() {
        let path = media("dnxhr444_rgb_256.mov").to_string_lossy().into_owned();
        let s = Sample { size: 0x20, ..first(&path) };
        assert_eq!(read(&path, &s).err().as_deref(), Some("no dnx frame header in the first frame"));
    }
}
