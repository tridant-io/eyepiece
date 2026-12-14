//! range and depth carried outside the dnx frame, in places our ffmpeg does not read. the rgb levels describe the picture
//! before the adaptive color transform, so even the blocks coded as y'cbcr have to come back to these levels.

use super::ff;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Levels {
    Video,
    Full,
}

/// the two four-byte values in an mxf rgba picture descriptor, and where the muxer put them in a new copy.
pub struct Rgba {
    pub levels: Levels,
    pub bits: u8,
    pub min_at: u64,
    pub max_at: u64,
}

/// smpte st 377-1, rgba picture essence descriptor. only take the two references together, at a known depth.
fn rgba(mut data: &[u8], mut pos: u64) -> Option<Rgba> {
    let (mut bits, mut min, mut max) = (None, None, None);
    while !data.is_empty() {
        let (head, rest) = data.split_at_checked(4)?;
        let tag = u16::from_be_bytes([head[0], head[1]]);
        let (value, rest) = rest.split_at_checked(u16::from_be_bytes([head[2], head[3]]) as usize)?;
        match tag {
            0x3401 => match value {
                [b'R', r @ (10 | 12), b'G', g, b'B', b, ..] if r == g && g == b && bits.is_none() => bits = Some(*r),
                _ => return None,
            },
            0x3406 | 0x3407 => {
                let field = if tag == 0x3406 { &mut max } else { &mut min };
                if field.replace((u32::from_be_bytes(value.try_into().ok()?), pos + 4)).is_some() {
                    return None;
                }
            }
            _ => {}
        }
        pos += 4 + value.len() as u64;
        data = rest;
    }
    let (bits, (min, min_at), (max, max_at)) = (bits?, min?, max?);
    let levels = if (min, max) == (16 << (bits - 8), 235 << (bits - 8)) {
        Levels::Video
    } else if (min, max) == (0, (1 << bits) - 1) {
        Levels::Full
    } else {
        return None;
    };
    Some(Rgba { levels, bits, min_at, max_at })
}

/// follow the header's klvs. an avid op-atom file can have hundreds of dictionary entries before the descriptor,
/// with the descriptor key itself in the dictionary. stop at another partition or the essence.
pub fn mxf(file: &File) -> Option<Rgba> {
    const RGBA: [u8; 16] = [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x53, 0x01, 0x01, 0x0d, 0x01, 0x01, 0x01, 0x01, 0x01, 0x29, 0x00];
    let mut reader = BufReader::new(file);
    reader.rewind().ok()?;
    let mut pos = 0u64;
    for _ in 0..4096 {
        let mut head = [0; 17];
        reader.read_exact(&mut head).ok()?;
        let key = &head[..16];
        let partition = key[8..13] == [0x0d, 1, 2, 1, 1] && matches!(key[13], 2..=4);
        if !key.starts_with(&RGBA[..4]) || (pos != 0 && partition) || key[8..12] == [0x0d, 1, 3, 1] {
            return None;
        }
        pos += 17;
        let n = head[16];
        let len = match n {
            0..=127 => n as u64,
            129..=136 => {
                let mut bytes = [0; 8];
                let count = n & 0x7f;
                reader.read_exact(&mut bytes[8 - count as usize..]).ok()?;
                pos += u64::from(count);
                u64::from_be_bytes(bytes)
            }
            _ => return None,
        };
        if pos.checked_add(len)? > 4 << 20 {
            return None;
        }
        if key == RGBA {
            if len > 65536 {
                return None;
            }
            let mut data = vec![0; len as usize];
            reader.read_exact(&mut data).ok()?;
            return rgba(&data, pos);
        }
        reader.seek_relative(len as i64).ok()?;
        pos += len;
    }
    None
}

/// a quicktime atom's contents, bounded by the parent. skip the media itself, even when the moov comes last.
fn atom(file: &File, mut within: Range<u64>, kind: &[u8; 4]) -> Option<Range<u64>> {
    for _ in 0..256 {
        let mut head = [0; 8];
        if within.end.checked_sub(within.start)? < 8 {
            return None;
        }
        ff::read_at(file, &mut head, within.start).ok()?;
        let mut start = within.start + 8;
        let end = match u32::from_be_bytes(head[..4].try_into().ok()?) {
            0 => within.end,
            1 => {
                if within.end - start < 8 {
                    return None;
                }
                let mut wide = [0; 8];
                ff::read_at(file, &mut wide, start).ok()?;
                start += 8;
                within.start.checked_add(u64::from_be_bytes(wide))?
            }
            len => within.start.checked_add(len as u64)?,
        };
        if end < start || end > within.end {
            return None;
        }
        if &head[4..] == kind {
            return Some(start..end);
        }
        within.start = end;
    }
    None
}

/// media composer's export depth can differ from the frame header even within a single profile.
pub struct Adhr {
    pub cid: u32,
    pub bits: Option<u32>,
    pub levels: Option<Levels>,
}

/// ADHR version 0002 on a media composer AVdh track. range and export depth are independent.
pub fn mov(file: &File, track: u32) -> Option<Adhr> {
    let mut movie = atom(file, 0..file.metadata().ok()?.len(), b"moov")?;
    for _ in 0..64 {
        let tr = atom(file, movie.clone(), b"trak")?;
        movie.start = tr.end;
        let tk = atom(file, tr.clone(), b"tkhd")?;
        let mut head = [0; 24];
        if tk.end - tk.start < 24 {
            return None;
        }
        ff::read_at(file, &mut head, tk.start).ok()?;
        let i = match head[0] { 0 => 12, 1 => 20, _ => return None };
        if u32::from_be_bytes(head[i..i + 4].try_into().ok()?) != track {
            continue;
        }
        let mut table = tr;
        for kind in [b"mdia", b"minf", b"stbl", b"stsd"] {
            table = atom(file, table, kind)?;
        }
        let entry = atom(file, table.start + 8..table.end, b"AVdh")?;
        let adhr = atom(file, entry.start + 78..entry.end, b"ADHR")?;
        if adhr.end - adhr.start != 28 {
            return None;
        }
        let mut data = [0; 28];
        ff::read_at(file, &mut data, adhr.start).ok()?;
        if &data[..4] != b"0002" {
            return None;
        }
        let cid = u32::from_be_bytes(data[4..8].try_into().ok()?);
        if !(1270..=1274).contains(&cid) {
            return None;
        }
        let bits = match u32::from_be_bytes(data[12..16].try_into().ok()?) {
            1 => Some(8),
            2 => Some(10),
            3 => Some(12),
            _ => None,
        };
        let levels = match u32::from_be_bytes(data[24..].try_into().ok()?) {
            1 => Some(Levels::Video),
            2 => Some(Levels::Full),
            _ => None,
        };
        return Some(Adhr { cid, bits, levels });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::copy::tests::{media, scratch, tidy};

    #[test]
    fn rgba_needs_both_references_and_matching_component_depths() {
        let mut data = *b"\x34\x01\0\x08R\x0cG\x0cB\x0c\0\0\x34\x07\0\x04\0\0\x01\0\x34\x06\0\x04\0\0\x0e\xb0";
        let d = rgba(&data, 100).unwrap();
        assert_eq!((d.levels, d.bits, d.min_at, d.max_at), (Levels::Video, 12, 116, 124));
        for n in 0..data.len() {
            assert!(rgba(&data[..n], 0).is_none());
        }
        data[7] = 10;
        assert!(rgba(&data, 0).is_none());
        data[7] = 12;
        data[27] = 0;
        assert!(rgba(&data, 0).is_none());
    }

    #[test]
    fn only_the_selected_tracks_version_two_adhr_gives_depth_and_range() {
        // replace the 24-byte ACLR and 32-byte ADHR with a 20-byte free atom and a 36-byte ADHR.
        let name = "dnxhr444_act_rgb_256.mov";
        let mut data = std::fs::read(media(name)).unwrap();
        let start = data.windows(8).position(|b| b == b"\0\0\0\x18ACLR").unwrap();
        let atoms = &mut data[start..start + 56];
        atoms.copy_within(24..56, 20);
        atoms[..8].copy_from_slice(b"\0\0\0\x14free");
        atoms[23] = 36;
        atoms[31] = b'2';
        let dir = scratch("adhr", &[]);
        let path = dir.join("no-depth-in-name.mov");
        for (code, expected, depth, bits) in [
            (1, Some(Levels::Video), 1, Some(8)),
            (2, Some(Levels::Full), 2, Some(10)),
            (3, None, 3, Some(12)),
            (2, Some(Levels::Full), 4, None),
        ] {
            data[start + 40..start + 44].copy_from_slice(&u32::to_be_bytes(depth));
            data[start + 52..start + 56].copy_from_slice(&u32::to_be_bytes(code));
            std::fs::write(&path, &data).unwrap();
            let input = ff::Input::open(path.to_str().unwrap()).unwrap();
            assert_eq!(input.dnx_rgb(0), expected);
            assert_eq!(input.avid_depth(0, 1270), bits);
            assert_eq!(input.avid_depth(1, 1270), None);
            assert_eq!(input.avid_depth(0, 1271), None);
            let meta = crate::media::meta::Meta::read(path.to_str().unwrap()).unwrap();
            let value = &meta.groups.iter().flatten().find(|r| r.label == "bit depth").unwrap().value;
            let expected = match bits {
                Some(8) => "8-bit avid · 10-bit decoded · ",
                Some(12) => "12-bit avid · 10-bit decoded · ",
                _ => "10-bit · ",
            };
            assert!(value.starts_with(expected), "{value}");
            assert!(mov(&File::open(&path).unwrap(), 2).is_none());
        }
        data[start + 31] = b'1';
        data[start + 55] = 2;
        std::fs::write(&path, data).unwrap();
        assert!(mov(&File::open(&path).unwrap(), 1).is_none());
        tidy(&dir);
    }
}
