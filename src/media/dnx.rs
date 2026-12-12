//! avid dnx frames: what a frame header states, and whether the picture is coded as rgb, laid out as ffmpeg's
//! dnxhddec.c reads a frame.
//!
//! a 4:4:4 frame is coded as rgb or as y'cbcr, and the decoder does not say which: a frame whose header allows the
//! color transform comes out of ffmpeg labeled y'cbcr even when every block is rgb (adobe media encoder's "rgb 444"
//! writes that), and rgb comes out in red, green, blue order, where ffmpeg's rgb planes are green, blue, red. so the
//! player reads it here, from the bitstream.

use super::ff::{self, Sample};

/// the most bytes of key and length an mxf element (klv) puts before its value: a 16-byte key and a 9-byte length.
pub const KLV_MAX: usize = 25;

/// the bytes of a frame that hold what `header` reads.
pub const HEADER: usize = 0x2d;

/// a header's table of where each row of blocks starts: at 0x170, four bytes a row, up to 512 rows.
const ROWS_AT: usize = 0x170;
const ROWS_MAX: usize = 512;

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
    /// a 4:4:4 picture coded as rgb. from the header alone that is only one that does not allow the color transform;
    /// `read` looks at the blocks too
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

/// the first frame's header, with `rgb` from its blocks too: each block says whether it is transformed, and the
/// first of each row is read. a frame whose rows differ does not play: this ffmpeg draws such a frame wrong.
pub fn read(path: &str, sample: &Sample) -> Result<Header, String> {
    let file = ff::open_shared(path)?;
    let mut raw = vec![0u8; sample.size.min(KLV_MAX + ROWS_AT + 4 * ROWS_MAX)];
    ff::read_at(&file, &mut raw, sample.pos).map_err(|e| format!("{path}: {e}"))?;
    let frame = klv_value(&raw);
    let at = sample.pos + (raw.len() - frame.len()) as u64;
    let mut h = header(frame)?;
    if !h.full_chroma || h.rgb {
        return Ok(h);
    }
    let offset = data_offset(frame).ok_or("no dnx frame header in the first frame")?;
    let short = "the frame header's row table is cut short";
    let rows = frame.get(0x16c..0x16e).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize).ok_or(short)?;
    let table = frame.get(ROWS_AT..ROWS_AT + 4 * rows).filter(|_| rows <= ROWS_MAX).ok_or(short)?;
    let mut coded = Vec::with_capacity(rows);
    for row in table.chunks(4) {
        // a block starts with 11 bits of quantizer (or 1 of interlace and 10), then its transform bit
        let start = offset + u32::from_be_bytes([row[0], row[1], row[2], row[3]]) as usize;
        let mut two = [0u8; 2];
        ff::read_at(&file, &mut two, at + start as u64).map_err(|e| format!("{path}: {e}"))?;
        coded.push(two[1] & 0x10 != 0);
    }
    match (coded.iter().all(|&t| t), coded.iter().all(|&t| !t)) {
        (true, _) => {}
        (_, true) => h = Header { rgb: true, matrix: 0, ..h },
        _ => return Err("a 4:4:4 frame coded partly as rgb and partly as y'cbcr does not play yet".into()),
    }
    Ok(h)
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
    use crate::media::copy::tests::{media, scratch, tidy};
    use crate::media::ff::Input;

    fn first(path: &str) -> Sample {
        let input = Input::open(path).unwrap();
        input.samples(input.first_video().unwrap().index)[0]
    }

    fn read_clip(name: &str) -> Result<Header, String> {
        let path = media(name).to_string_lossy().into_owned();
        read(&path, &first(&path))
    }

    /// rgb is read from the blocks as well as the header: a header that allows the color transform with blocks that
    /// do not use it is rgb (adobe media encoder's "rgb 444"), blocks that use it are y'cbcr, and 4:2:2 is never rgb
    #[test]
    fn rgb_is_read_from_the_blocks() {
        let said = |name: &str| read_clip(name).map(|h| (h.full_chroma, h.rgb, h.matrix)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(said("dnxhr444_rgb_256.mov"), (true, true, 0));
        assert_eq!(said("dnxhr444_act_rgb_256.mov"), (true, true, 0));
        assert_eq!(said("dnxhr444_256.mov"), (true, false, 1));
        assert_eq!(said("dnxhr_hqx_256.mov"), (false, false, 1));
        // the header alone cannot tell the second
        let header_of = |name: &str| {
            let path = media(name).to_string_lossy().into_owned();
            let s = first(&path);
            let mut raw = vec![0u8; s.size];
            ff::read_at(&ff::open_shared(&path).unwrap(), &mut raw, s.pos).unwrap();
            header(&raw).unwrap().rgb
        };
        assert_eq!((header_of("dnxhr444_rgb_256.mov"), header_of("dnxhr444_act_rgb_256.mov")), (true, false));
    }

    /// a first frame too short for its row table is refused, not read past
    #[test]
    fn a_frame_cut_short_is_refused() {
        let path = media("dnxhr444_act_rgb_256.mov").to_string_lossy().into_owned();
        let s = Sample { size: 0x100, ..first(&path) };
        assert_eq!(read(&path, &s).err().as_deref(), Some("the frame header's row table is cut short"));
    }

    /// a frame whose rows are coded some as rgb and some as y'cbcr is refused in plain words, not drawn wrong
    #[test]
    fn a_frame_coded_both_ways_is_refused() {
        let dir = scratch("dnx-mixed", &["dnxhr444_act_rgb_256.mov"]);
        let path = dir.join("dnxhr444_act_rgb_256.mov").to_string_lossy().into_owned();
        let s = first(&path);
        let mut raw = std::fs::read(&path).unwrap();
        // the second row's first block says it is transformed
        let frame = s.pos as usize;
        let row = u32::from_be_bytes(raw[frame + ROWS_AT + 4..frame + ROWS_AT + 8].try_into().unwrap()) as usize;
        raw[frame + 0x280 + row + 1] |= 0x10;
        std::fs::write(&path, raw).unwrap();
        let refused = read(&path, &s).err().expect("refused");
        assert!(refused.contains("partly as rgb and partly as y'cbcr"), "{refused}");
        tidy(&dir);
    }
}
