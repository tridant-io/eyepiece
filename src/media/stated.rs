//! what a jpeg, a tiff, a tga or a dpx states of its color, read from the file's own structure: ffmpeg's decoders do
//! not pass it on. only that it states one, and which: none of it is applied to the picture.

use super::ff;
use super::still::Color;
use std::fs::File;

/// the color a still of this kind states, or that it states none. unread where the file could not be followed, and
/// for the kinds not read here: exr, and png, which is read with its header (`still::facts`)
pub fn color(path: &str, kind: &str) -> Color {
    let read = || {
        let file = ff::open_shared(path).ok()?;
        match kind {
            "jpeg" => jpeg(&file),
            "tiff" => tags(&|at, len| bytes(&file, at, len)),
            "tga" => tga(&file),
            "dpx" => dpx(&file),
            _ => None,
        }
    };
    read().unwrap_or(Color::Unread)
}

fn bytes(file: &File, at: u64, len: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0; len];
    ff::read_at(file, &mut buf, at).ok()?;
    Some(buf)
}

/// a jpeg's segments before its picture: an icc profile (app2), else what its exif says (app1)
fn jpeg(file: &File) -> Option<Color> {
    let (mut at, mut exif) = (2, None);
    // no file is followed further than this many segments
    for _ in 0..1000 {
        let head = bytes(file, at, 4)?;
        let (marker, len) = (head[1], u16::from_be_bytes([head[2], head[3]]) as u64);
        match marker {
            _ if head[0] != 0xff => return None,
            // a fill byte, and the markers that have no length
            0xff => {
                at += 1;
                continue;
            }
            0x01 | 0xd0..=0xd8 => {
                at += 2;
                continue;
            }
            // the picture starts
            0xda => break,
            _ if len < 2 => return None,
            0xe2 if len >= 14 && bytes(file, at + 4, 12)? == b"ICC_PROFILE\0" => return Some(Color::Stated("an icc profile".into())),
            0xe1 if exif.is_none() && len >= 16 && bytes(file, at + 4, 6)? == b"Exif\0\0" => {
                let body = bytes(file, at + 10, len as usize - 8)?;
                exif = Some(tags(&|at, len| body.get(at as usize..)?.get(..len).map(<[u8]>::to_vec))?);
            }
            _ => {}
        }
        at += 2 + len;
    }
    Some(exif.unwrap_or(Color::Unstated))
}

/// a tiff structure, which a tiff file and a jpeg's exif both are, read through `get`: an icc profile in its first
/// directory, or a transfer function or chromaticities of its own there; else srgb, where its exif directory's color
/// space is 1 (its other value, 65535, is "uncalibrated")
fn tags(get: &dyn Fn(u64, usize) -> Option<Vec<u8>>) -> Option<Color> {
    let head = get(0, 8)?;
    let le = match &head[..4] {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |b: &[u8]| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) };
    let long = |b: &[u8]| if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) };
    // a directory's entries: each tag with the four bytes that are its value, or where its value is
    let directory = |at: u32| -> Option<Vec<(u16, [u8; 4])>> {
        let count = short(&get(at as u64, 2)?) as usize;
        Some(get(at as u64 + 2, count * 12)?.chunks_exact(12).map(|e| (short(e), [e[8], e[9], e[10], e[11]])).collect())
    };
    let first = directory(long(&head[4..]))?;
    let has = |tags: &[u16]| first.iter().any(|(tag, _)| tags.contains(tag));
    if has(&[34675]) {
        return Some(Color::Stated("an icc profile".into()));
    }
    if has(&[301, 318, 319]) {
        return Some(Color::Stated("a transfer function or chromaticities of its own".into()));
    }
    let Some((_, at)) = first.iter().find(|(tag, _)| *tag == 34665) else { return Some(Color::Unstated) };
    let srgb = directory(long(at))?.iter().any(|(tag, value)| *tag == 0xa001 && short(value) == 1);
    Some(if srgb { Color::Stated("srgb".into()) } else { Color::Unstated })
}

/// a tga's gamma, which only a version 2 file's extension area has a place for
fn tga(file: &File) -> Option<Color> {
    let len = file.metadata().ok()?.len();
    let foot = len.checked_sub(26).and_then(|at| bytes(file, at, 26)).filter(|foot| &foot[8..] == b"TRUEVISION-XFILE.\0");
    let extension = foot.map_or(0, |foot| u32::from_le_bytes([foot[0], foot[1], foot[2], foot[3]]) as u64);
    if extension == 0 {
        return Some(Color::Unstated);
    }
    let gamma = bytes(file, extension + 478, 4)?;
    let (over, under) = (u16::from_le_bytes([gamma[0], gamma[1]]), u16::from_le_bytes([gamma[2], gamma[3]]));
    Some(if under == 0 { Color::Unstated } else { Color::Stated(format!("gamma {}", over as f32 / under as f32)) })
}

/// a dpx's transfer characteristic and colorimetric specification for its first image element, by the names smpte
/// 268m gives their codes
fn dpx(file: &File) -> Option<Color> {
    let head = bytes(file, 0, 804)?;
    if !matches!(&head[..4], b"SDPX" | b"XPDS") {
        return None;
    }
    let name = |code: u8| match code {
        0 => "user defined".to_string(),
        1 => "printing density".into(),
        2 => "linear".into(),
        3 => "logarithmic".into(),
        4 => "unspecified video".into(),
        5 => "smpte 274m".into(),
        6 => "itu-r 709-4".into(),
        7 => "itu-r 601-5 system b or g".into(),
        8 => "itu-r 601-5 system m".into(),
        9 => "composite video (ntsc)".into(),
        10 => "composite video (pal)".into(),
        11 => "z linear".into(),
        12 => "z homogeneous".into(),
        code => format!("code {code}"),
    };
    let (transfer, colorimetry) = (name(head[801]), name(head[802]));
    Some(Color::Stated(if transfer == colorimetry { format!("{transfer} transfer and colorimetry") } else { format!("{transfer} transfer, {colorimetry} colorimetry") }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::tests::Scratch;

    fn media(name: &str) -> String {
        format!("{}/tests/media/{name}", env!("CARGO_MANIFEST_DIR"))
    }

    fn stated(said: &str) -> Color {
        Color::Stated(said.into())
    }

    /// `bytes` as a file in the scratch folder, and what it states
    fn written(s: &mut Scratch, name: &str, bytes: &[u8], kind: &str) -> Color {
        let path = s.dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        s.made.push((path.clone(), false));
        color(&path.to_string_lossy(), kind)
    }

    /// the test stills, made by ffmpeg, state no color but the dpx, whose header always has the two codes
    #[test]
    fn the_test_stills_say_what_their_headers_say() {
        assert_eq!(color(&media("still.jpg"), "jpeg"), Color::Unstated);
        assert_eq!(color(&media("still_16bit.tif"), "tiff"), Color::Unstated);
        assert_eq!(color(&media("still.tga"), "tga"), Color::Unstated);
        assert_eq!(color(&media("still_10bit.dpx"), "dpx"), stated("unspecified video transfer and colorimetry"));
        // not read here, and a file that is not what its name says is not followed
        assert_eq!((color(&media("still_half.exr"), "exr"), color(&media("still.tga"), "jpeg"), color(&media("still.jpg"), "dpx")), (Color::Unread, Color::Unread, Color::Unread));
    }

    /// a jpeg with an icc profile says so, one whose exif says srgb says that, and the profile comes first. the
    /// picture's facts are still read of both
    #[test]
    fn a_jpeg_states_an_icc_profile_or_its_exifs_color_space() {
        let mut s = Scratch::new("stated-jpeg");
        let jpeg = std::fs::read(media("still.jpg")).unwrap();
        let segment = |marker: u8, body: &[u8]| [&[0xff, marker][..], &(body.len() as u16 + 2).to_be_bytes(), body].concat();
        let with = |segments: &[Vec<u8>]| [&jpeg[..2], &segments.concat(), &jpeg[2..]].concat();
        let icc = segment(0xe2, b"ICC_PROFILE\0\x01\x01not a real profile");
        // little-endian: one directory with the exif pointer, the exif directory with color space 1
        let exif = |space: u16| {
            let tiff = [&b"II*\0\x08\0\0\0"[..], b"\x01\0", b"\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0", b"\0\0\0\0", b"\x01\0", b"\x01\xa0\x03\0\x01\0\0\0", &space.to_le_bytes(), b"\0\0", b"\0\0\0\0"].concat();
            segment(0xe1, &[&b"Exif\0\0"[..], &tiff].concat())
        };
        assert_eq!(written(&mut s, "icc.jpg", &with(&[icc.clone()]), "jpeg"), stated("an icc profile"));
        assert_eq!(written(&mut s, "srgb.jpg", &with(&[exif(1)]), "jpeg"), stated("srgb"));
        assert_eq!(written(&mut s, "uncalibrated.jpg", &with(&[exif(65535)]), "jpeg"), Color::Unstated);
        assert_eq!(written(&mut s, "both.jpg", &with(&[exif(1), icc]), "jpeg"), stated("an icc profile"));
        // an exif that cannot be followed is not taken for one that states nothing
        assert_eq!(written(&mut s, "broken.jpg", &with(&[segment(0xe1, b"Exif\0\0II*\0\xff\xff\0\0")]), "jpeg"), Color::Unread);
        for name in ["icc.jpg", "srgb.jpg"] {
            let image = crate::media::still::facts(&s.dir.join(name).to_string_lossy()).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!((image.width, image.height, image.codec), (16, 16, "jpeg"), "{name}");
        }
    }

    /// a tiff structure with an icc profile in its first directory says so, big-endian too
    #[test]
    fn a_tiff_states_an_icc_profile() {
        let be = [&b"MM\0*\0\0\0\x08"[..], b"\0\x01", b"\x87\x73\0\x07\0\0\0\x04\0\0\0\0", b"\0\0\0\0"].concat();
        assert_eq!(tags(&|at, len| be.get(at as usize..)?.get(..len).map(<[u8]>::to_vec)), Some(stated("an icc profile")));
        assert_eq!(tags(&|_, _| Some(b"not tiff".to_vec())), None);
    }

    /// a version 2 tga's gamma is in its extension area; zero under the line means it states none
    #[test]
    fn a_tga_states_its_gamma() {
        let mut s = Scratch::new("stated-tga");
        let tga = std::fs::read(media("still.tga")).unwrap();
        let picture = &tga[..tga.len() - 26];
        let with = |over: u16, under: u16| {
            let mut area = vec![0u8; 495];
            area[478..482].copy_from_slice(&[over.to_le_bytes(), under.to_le_bytes()].concat());
            [picture, &area, &(picture.len() as u32).to_le_bytes(), &[0; 4], b"TRUEVISION-XFILE.\0"].concat()
        };
        assert_eq!(written(&mut s, "gamma.tga", &with(22, 10), "tga"), stated("gamma 2.2"));
        assert_eq!(written(&mut s, "none.tga", &with(0, 0), "tga"), Color::Unstated);
        // a version 1 file has no footer
        assert_eq!(written(&mut s, "one.tga", picture, "tga"), Color::Unstated);
    }
}
