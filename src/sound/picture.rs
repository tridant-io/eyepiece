//! a sound file's pictures for its card and its tab: the poster drawn from its waveform, and the cover art the file
//! carries. both as the preview reader gives frames: four 16-bit numbers a pixel (red, green, blue, alpha), row by
//! row.

use super::{Peaks, CLIP};
use crate::media::color::{self, Matrix, Stored};
use crate::media::ff::Input;
use ffmpeg_sys_next as ffi;
use std::ptr;

/// the poster's ground, its waveform (#ededed at 70% over the ground), and a column that clips (amber)
const GROUND: [u16; 4] = rgb(0x11, 0x11, 0x11);
const WAVE: [u16; 4] = rgb(0xab, 0xab, 0xab);
const AMBER: [u16; 4] = rgb(0xff, 0xc4, 0x6b);

const fn rgb(r: u8, g: u8, b: u8) -> [u16; 4] {
    [r as u16 * 257, g as u16 * 257, b as u16 * 257, u16::MAX]
}

/// the waveform `w` x `h`: every channel at once, each column as far from the middle as any channel reaches, the same
/// up as down, and amber where it clips. silence is a line through the middle.
pub fn poster(peaks: &Peaks, w: u32, h: u32) -> Vec<u16> {
    let (w, h) = (w.max(1) as usize, h.max(1) as usize);
    let channels = peaks.columns(w);
    let mut out = GROUND.repeat(w * h);
    for x in 0..w {
        let (lo, hi) = channels.iter().fold((0.0f32, 0.0f32), |(lo, hi), c| (lo.min(c[x].0), hi.max(c[x].1)));
        let color = if hi >= CLIP || lo <= -CLIP { AMBER } else { WAVE };
        let half = hi.max(-lo).min(1.0) * h as f32 / 2.0;
        let top = (h as f32 / 2.0 - half).floor().max(0.0) as usize;
        let bottom = ((h as f32 / 2.0 + half).ceil() as usize).clamp(top + 1, h);
        for y in top..bottom {
            out[(y * w + x) * 4..][..4].copy_from_slice(&color);
        }
    }
    out
}

/// the picture `path` carries as its cover (an mp3's, an m4a's or a flac's attached picture), made to fit inside `w`
/// x `h` with its shape kept and never made larger: its size and its pixels. None when there is none, or it is stored
/// in a way not read here (anything but 8 bits a number).
pub fn cover(path: &str, w: u32, h: u32) -> Option<(u32, u32, Vec<u16>)> {
    let input = Input::open(path).ok()?;
    unsafe {
        let streams = std::slice::from_raw_parts((*input.ctx).streams, (*input.ctx).nb_streams as usize);
        let st = &**streams.iter().find(|&&st| (*st).disposition & ffi::AV_DISPOSITION_ATTACHED_PIC as i32 != 0 && (*st).attached_pic.size > 0)?;
        let codec = ffi::avcodec_find_decoder((*st.codecpar).codec_id);
        if codec.is_null() {
            return None;
        }
        let mut ctx = ffi::avcodec_alloc_context3(codec);
        let mut frame = ffi::av_frame_alloc();
        let decoded = !ctx.is_null()
            && !frame.is_null()
            && ffi::avcodec_parameters_to_context(ctx, st.codecpar) >= 0
            && ffi::avcodec_open2(ctx, codec, ptr::null_mut()) >= 0
            && ffi::avcodec_send_packet(ctx, &st.attached_pic) >= 0
            && ffi::avcodec_send_packet(ctx, ptr::null()) >= 0
            && ffi::avcodec_receive_frame(ctx, frame) >= 0;
        let picture = if decoded { fit(&*frame, w, h) } else { None };
        ffi::av_frame_free(&mut frame);
        ffi::avcodec_free_context(&mut ctx);
        picture
    }
}

/// a decoded picture made to fit inside `w` x `h`, each pixel the mean of the block of the picture it covers.
unsafe fn fit(f: &ffi::AVFrame, w: u32, h: u32) -> Option<(u32, u32, Vec<u16>)> {
    let desc = ffi::av_pix_fmt_desc_get(std::mem::transmute::<i32, ffi::AVPixelFormat>(f.format));
    if desc.is_null() || f.width <= 0 || f.height <= 0 {
        return None;
    }
    let desc = &*desc;
    let comps = &desc.comp[..desc.nb_components as usize];
    let flag = |bit: i32| desc.flags & bit as u64 != 0;
    let odd = ffi::AV_PIX_FMT_FLAG_PAL | ffi::AV_PIX_FMT_FLAG_BITSTREAM | ffi::AV_PIX_FMT_FLAG_HWACCEL | ffi::AV_PIX_FMT_FLAG_BAYER | ffi::AV_PIX_FMT_FLAG_XYZ | ffi::AV_PIX_FMT_FLAG_FLOAT;
    if flag(odd) || comps.iter().any(|c| c.depth != 8 || c.shift != 0) {
        return None;
    }
    let ycbcr = comps.len() >= 3 && !flag(ffi::AV_PIX_FMT_FLAG_RGB);
    // jpeg stores full range unless it says otherwise; a cover is a jpeg or a png
    let c = color::conversion(Stored { bits: 8, texel_bits: 8, top_aligned: false, full_range: f.color_range != ffi::AVColorRange::AVCOL_RANGE_MPEG }, Matrix::Bt601);
    let (sx, sy) = (desc.log2_chroma_w as usize, desc.log2_chroma_h as usize);
    let byte = |comp: &ffi::AVComponentDescriptor, x: usize, y: usize| {
        let plane = comp.plane as usize;
        *f.data[plane].offset(y as isize * f.linesize[plane] as isize + (comp.offset as usize + x * comp.step as usize) as isize) as f32 / 255.0
    };
    let pixel = |x: usize, y: usize| -> [f32; 4] {
        let alpha = if flag(ffi::AV_PIX_FMT_FLAG_ALPHA) { byte(&comps[comps.len() - 1], x, y) } else { 1.0 };
        if ycbcr {
            let luma = byte(&comps[0], x, y) * c.y_scale + c.y_offset;
            let cb = byte(&comps[1], x >> sx, y >> sy) * c.c_scale + c.c_offset;
            let cr = byte(&comps[2], x >> sx, y >> sy) * c.c_scale + c.c_offset;
            [luma + c.cr_to_r * cr, luma + c.cb_to_g * cb + c.cr_to_g * cr, luma + c.cb_to_b * cb, alpha]
        } else if comps.len() >= 3 {
            [byte(&comps[0], x, y), byte(&comps[1], x, y), byte(&comps[2], x, y), alpha]
        } else {
            let gray = byte(&comps[0], x, y);
            [gray, gray, gray, alpha]
        }
    };
    let (pw, ph) = (f.width as usize, f.height as usize);
    let scale = (w.max(1) as f64 / pw as f64).min(h.max(1) as f64 / ph as f64).min(1.0);
    let (ow, oh) = (((pw as f64 * scale).round() as usize).max(1), ((ph as f64 * scale).round() as usize).max(1));
    let mut out = Vec::with_capacity(ow * oh * 4);
    for oy in 0..oh {
        let rows = oy * ph / oh..((oy + 1) * ph / oh).max(oy * ph / oh + 1);
        for ox in 0..ow {
            let cols = ox * pw / ow..((ox + 1) * pw / ow).max(ox * pw / ow + 1);
            let mut sum = [0.0f32; 4];
            for (y, x) in rows.clone().flat_map(|y| cols.clone().map(move |x| (y, x))) {
                sum.iter_mut().zip(pixel(x, y)).for_each(|(s, v)| *s += v);
            }
            let n = (rows.len() * cols.len()) as f32;
            // a float cast to an integer saturates, so what the matrix takes past either end is held to it
            out.extend(sum.map(|s| (s / n * 65_535.0 + 0.5) as u16));
        }
    }
    Some((ow as u32, oh as u32, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::wav::Wav;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;

    fn px(pixels: &[u16], w: usize, x: usize, y: usize) -> [u16; 4] {
        pixels[(y * w + x) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn the_poster_is_the_waveform_about_the_middle_and_amber_where_it_clips() {
        // a quarter of silence, a quarter at half scale on the right only, a quarter clipping on the left, then silence
        let mut samples = vec![0.0; 2 * 1000];
        samples.extend((0..1000).flat_map(|i| [0.0, if i % 2 == 0 { 0.5 } else { -0.5 }]));
        samples.extend((0..1000).flat_map(|i| [if i % 2 == 0 { 1.0 } else { -1.0 }, 0.0]));
        samples.extend(vec![0.0; 2 * 1000]);
        let wav = Wav::new("poster", 48_000, 2, true, &samples);
        let peaks = super::super::read(wav.path(), &AtomicBool::new(false), |_| {}).unwrap().unwrap();
        let (w, h) = (8, 20);
        let pixels = poster(&peaks, w as u32, h as u32);
        assert_eq!(pixels.len(), w * h * 4);
        // silence: one line through the middle and ground above and below
        assert_eq!((px(&pixels, w, 0, 10), px(&pixels, w, 0, 9), px(&pixels, w, 0, 11)), (WAVE, GROUND, GROUND));
        // half scale: from a quarter of the way down to three quarters
        assert_eq!((px(&pixels, w, 2, 4), px(&pixels, w, 2, 5), px(&pixels, w, 2, 14), px(&pixels, w, 2, 15)), (GROUND, WAVE, WAVE, GROUND));
        // clipping: top to bottom, amber
        assert_eq!((px(&pixels, w, 4, 0), px(&pixels, w, 5, 19)), (AMBER, AMBER));
        assert_eq!(px(&pixels, w, 7, 10), WAVE);
    }

    /// a flac file of no sound whose only other block is a picture: `png`, a png file's bytes
    fn flac_with_cover(png: &[u8]) -> PathBuf {
        let mut flac = b"fLaC".to_vec();
        // streaminfo: blocks of 4096 frames, frame sizes not known, 44.1 khz, 2 channels, 16 bits, no frames, no md5
        flac.extend([0x00, 0, 0, 34, 0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0]);
        flac.extend(((44_100u64 << 44) | (1 << 41) | (15 << 36)).to_be_bytes());
        flac.extend([0; 16]);
        // the last block: a front cover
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
            &(png.len() as u32).to_be_bytes(),
            png,
        ];
        let picture = fields.concat();
        flac.push(0x86);
        flac.extend(&(picture.len() as u32).to_be_bytes()[1..]);
        flac.extend(picture);
        let path = std::env::temp_dir().join(format!("eyepiece-sound-cover-{}.flac", std::process::id()));
        std::fs::write(&path, flac).unwrap();
        path
    }

    #[test]
    fn the_cover_a_file_carries_is_made_to_fit() {
        // 40 x 20: the left half red, the right half blue
        let rgb: Vec<u8> = (0..20 * 40).flat_map(|i| if i % 40 < 20 { [255, 0, 0] } else { [0, 0, 255] }).collect();
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 40, 20);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&rgb).unwrap();
        let path = flac_with_cover(&png);
        let (fitted, whole) = (cover(path.to_str().unwrap(), 10, 10), cover(path.to_str().unwrap(), 400, 400));
        std::fs::remove_file(&path).unwrap();
        let (w, h, pixels) = fitted.expect("a cover");
        assert_eq!((w, h, pixels.len()), (10, 5, 10 * 5 * 4));
        assert_eq!((px(&pixels, 10, 0, 0), px(&pixels, 10, 9, 4)), ([65_535, 0, 0, 65_535], [0, 0, 65_535, 65_535]));
        // never larger than it is
        assert_eq!(whole.map(|(w, h, _)| (w, h)), Some((40, 20)));
        // a file with no cover has none
        assert!(cover(Wav::new("no-cover", 48_000, 1, false, &[0.0; 10]).path(), 10, 10).is_none());
    }
}
