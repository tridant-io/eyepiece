//! a drawing (svg) into one picture. ffmpeg has no svg decoder, so resvg draws it. a drawing has no pixels of its own:
//! it is drawn at the size it states, brought within a floor and a cap (`drawn_size`), and what it states is kept
//! beside the picture for the metadata panel. it is untrusted: it is read whole up to a size, nothing it names outside
//! itself is read, and a fault in it, or in resvg, is an error, never a crash.

use super::ff;
use super::still::{Image, Samples};
use resvg::usvg::{self, roxmltree};
use resvg::tiny_skia;
use std::path::Path;
use std::sync::OnceLock;

/// the longer side a drawing is drawn at: at least this, so an icon that states 16 × 16 is sharp at fit on a 4K
/// screen, and at most this, so one that states a huge size cannot take the memory (4096 × 4096 is 64 MB)
const FLOOR: f32 = 2048.0;
const CAP: f32 = 4096.0;
/// the most of a file read. an svg is text: one larger is refused unread
const MOST: u64 = 64 << 20;
/// the stack a drawing is drawn on. usvg and resvg go down a drawing's nesting by calling themselves, and the 1,023
/// levels usvg allows overflowed 1 MB, the main thread's on windows, at 500 in a debug build, and fit in 4 MB (2026-12-07)
const STACK: usize = 16 << 20;

/// how a drawing's own size was found
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SizeFrom {
    /// its width and height (one of them, the other from its viewbox's shape)
    Stated,
    ViewBox,
    /// it states neither: the extent of what it draws
    Drawn,
}

/// what a drawing says of its size, in css pixels. it has no pixels of its own: the picture is drawn from it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawing {
    pub size: (f32, f32),
    pub from: SizeFrom,
}

pub fn is_svg(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// reads a drawing through our own shared handle and draws it, into `spare` when it is the size this one needs. it is
/// drawn on a thread of its own, with the stack it needs, where a panic in resvg ends that thread and not the player
pub fn decode_into(path: &str, spare: Vec<u8>) -> Result<Image, String> {
    let bytes = read(path, MOST)?;
    std::thread::Builder::new()
        .name("svg".into())
        .stack_size(STACK)
        .spawn(move || draw(&bytes, spare))
        .map_err(|e| e.to_string())
        .and_then(|drawing| drawing.join().unwrap_or_else(|_| Err("resvg stopped on it".into())))
        .map_err(|e| format!("{path}: {e}"))
}

fn read(path: &str, most: u64) -> Result<Vec<u8>, String> {
    let file = ff::open_shared(path)?;
    let len = file.metadata().map_err(|e| format!("{path}: {e}"))?.len();
    if len > most {
        return Err(format!("{path}: larger than the {} MB an svg is read up to", most >> 20));
    }
    let mut bytes = vec![0; len as usize];
    ff::read_at(&file, &mut bytes, 0).map_err(|e| format!("{path}: {e}"))?;
    Ok(bytes)
}

/// the system's fonts, for text: loaded once, by the first drawing whose text needs a font
fn fonts() -> &'static usvg::FontdbResolver {
    static FONTS: OnceLock<usvg::FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(usvg::FontdbResolver::system)
}

fn draw(bytes: &[u8], spare: Vec<u8>) -> Result<Image, String> {
    // utf-8 text only, read here: usvg's own read would inflate a gzipped file, with no limit
    let text = std::str::from_utf8(bytes).map_err(|_| "not an svg: not utf-8 text".to_string())?;
    // a doctype's entities are allowed, as illustrator writes them. roxmltree bounds their expansion and reads no
    // external entity
    let xml = roxmltree::Document::parse_with_options(text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| e.to_string())?;
    let from = size_from(xml.root_element());
    let resolvers = usvg::Resolvers {
        // an image named by a path or url is not read: only one inside the file, as a data url
        image_href: usvg::ImageHrefResolver { resolve_data: usvg::ImageHrefResolver::default_data_resolver(), resolve_string: Box::new(|_, _, _| None) },
        font: fonts(),
    };
    let tree = usvg::Tree::from_xmltree(&xml, &usvg::Options::default(), &resolvers).map_err(|e| e.to_string())?;
    drop(xml);
    // usvg would give it a size of its own making
    if from == SizeFrom::Drawn && !tree.root().has_children() {
        return Err("it states no size and draws nothing".into());
    }
    let size = (tree.size().width(), tree.size().height());
    let (width, height) = drawn_size(size)?;
    let len = width as usize * height as usize * 4;
    // cleared: resvg draws over what is there
    let data = if spare.len() == len {
        let mut spare = spare;
        spare.fill(0);
        spare
    } else {
        vec![0; len]
    };
    let mut pixmap = tiny_skia::IntSize::from_wh(width, height).and_then(|size| tiny_skia::Pixmap::from_vec(data, size)).ok_or("no picture of its size")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(width as f32 / size.0, height as f32 / size.1), &mut pixmap.as_mut());
    // straight alpha, as a png's
    let data = pixmap.take_demultiplied();
    Ok(Image { width: width as usize, height: height as usize, samples: Samples::U8, has_alpha: true, bits: 8, data, codec: "svg", rate: None, drawing: Some(Drawing { size, from }) })
}

/// how usvg finds the size: a width or height in units, else the viewbox, else the extent of what is drawn
fn size_from(svg: roxmltree::Node) -> SizeFrom {
    let stated = |name| svg.attribute(name).is_some_and(|v: &str| !v.trim_end().ends_with('%'));
    if stated("width") || stated("height") {
        SizeFrom::Stated
    } else if svg.has_attribute("viewBox") {
        SizeFrom::ViewBox
    } else {
        SizeFrom::Drawn
    }
}

/// the picture's size for a drawing of `size`: its shape, the longer side brought up to the floor or down to the cap
fn drawn_size((w, h): (f32, f32)) -> Result<(u32, u32), String> {
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return Err("its size is not a size".into());
    }
    let longer = w.max(h);
    let scale = longer.clamp(FLOOR, CAP) / longer;
    Ok(((w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::tests::Scratch;
    use crate::media::still::{self, Samples};

    fn file(s: &mut Scratch, name: &str, text: &str) -> String {
        let path = s.dir.join(name);
        std::fs::write(&path, text).unwrap();
        s.made.push((path.clone(), false));
        path.to_string_lossy().into_owned()
    }

    /// pixel (x, y) as its four numbers
    fn px(image: &Image, x: usize, y: usize) -> [u8; 4] {
        let at = (y * image.width + x) * 4;
        image.data[at..at + 4].try_into().unwrap()
    }

    /// a drawing is drawn at the size it states, its longer side brought up to 2048 or down to 4096; one that states
    /// no size by its viewbox's, else by the extent of what it draws
    #[test]
    fn a_drawing_is_drawn_at_its_own_size_within_a_floor_and_a_cap() {
        let mut s = Scratch::new("svg-size");
        let rect = r#"<rect width="10" height="10" fill="red"/>"#;
        let cases = [
            ("stated.svg", r#"width="3000" height="1000" viewBox="0 0 30 10""#, (3000.0, 1000.0), SizeFrom::Stated, (3000, 1000)),
            ("one side.svg", r#"width="300" viewBox="0 0 30 15""#, (300.0, 150.0), SizeFrom::Stated, (2048, 1024)),
            ("viewbox.svg", r#"viewBox="0 0 640 480""#, (640.0, 480.0), SizeFrom::ViewBox, (2048, 1536)),
            ("percent.svg", r#"width="100%" height="100%" viewBox="0 0 640 480""#, (640.0, 480.0), SizeFrom::ViewBox, (2048, 1536)),
            ("tiny.svg", r#"width="16" height="16""#, (16.0, 16.0), SizeFrom::Stated, (2048, 2048)),
            ("huge.svg", r#"width="20000" height="10000""#, (20000.0, 10000.0), SizeFrom::Stated, (4096, 2048)),
            // 1 in is 96 css pixels
            ("inches.svg", r#"width="4in" height="2in""#, (384.0, 192.0), SizeFrom::Stated, (2048, 1024)),
            ("neither.svg", "", (10.0, 10.0), SizeFrom::Drawn, (2048, 2048)),
        ];
        for (name, attributes, size, from, drawn) in cases {
            let path = file(&mut s, name, &format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {attributes}>{rect}</svg>"#));
            let image = still::decode(&path).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!((image.codec, image.samples, image.bits, image.has_alpha, image.rate), ("svg", Samples::U8, 8, true, None), "{name}");
            assert_eq!((image.width, image.height), drawn, "{name}");
            assert_eq!(image.data.len(), drawn.0 * drawn.1 * 4, "{name}");
            assert_eq!(image.drawing, Some(Drawing { size, from }), "{name}");
        }
    }

    /// the picture is the drawing, scaled to fill it, with straight alpha as a png's: nothing drawn is clear, and a
    /// half-clear red is red at half alpha, not darkened by it
    #[test]
    fn a_drawing_fills_its_picture_with_straight_alpha() {
        let mut s = Scratch::new("svg-pixels");
        let path = file(
            &mut s,
            "halves.svg",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="10" height="5" fill="#00ff00"/><rect x="10" width="10" height="5" fill="red" fill-opacity="0.5"/></svg>"##,
        );
        let image = still::decode(&path).unwrap();
        assert_eq!((image.width, image.height), (2048, 1024));
        assert_eq!(px(&image, 100, 100), [0, 255, 0, 255]);
        let half = px(&image, 1500, 100);
        assert!(half[0] == 255 && half[1] == 0 && half[2] == 0 && half[3].abs_diff(128) <= 1, "{half:?}");
        assert_eq!(px(&image, 100, 900)[3], 0);
        // into a finished picture's memory of the right size, every byte written again
        let again = still::decode_into(&path, vec![7u8; image.data.len()]).unwrap();
        assert_eq!(again.data, image.data);
    }

    /// text is drawn in the system's fonts, loaded once, when the first text needs them
    #[test]
    fn text_is_drawn() {
        let mut s = Scratch::new("svg-text");
        let path = file(&mut s, "text.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="40"><text x="5" y="30" font-size="30" font-family="Arial, sans-serif">Ab</text></svg>"#);
        let image = still::decode(&path).unwrap();
        assert!(image.data.chunks_exact(4).filter(|p| p[3] == 255).count() > 1000, "no text drawn");
    }

    /// what is not a drawing, or is a broken one, is an error with the file's name, as a broken png is
    #[test]
    fn a_broken_drawing_is_an_error() {
        let mut s = Scratch::new("svg-broken");
        let cases: [(&str, &[u8]); 7] = [
            ("cut.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="5"#),
            ("empty.svg", b""),
            ("not text.svg", b"\xff\xfe\x00<\x00s\x00v\x00g"),
            // gzip's start: an svgz is not inflated
            ("zipped.svg", b"\x1f\x8b\x08\x00\x00\x00\x00\x00"),
            ("html.svg", b"<html><body>hello</body></html>"),
            ("no size.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="10"/>"#),
            ("nothing.svg", br#"<svg xmlns="http://www.w3.org/2000/svg"/>"#),
        ];
        for (name, bytes) in cases {
            let path = s.dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            s.made.push((path.clone(), false));
            let path = path.to_string_lossy().into_owned();
            let e = still::decode(&path).err().unwrap_or_else(|| panic!("{name} was read"));
            assert!(e.starts_with(&format!("{path}: ")), "{e}");
        }
        assert!(still::decode(&s.dir.join("no such file.svg").to_string_lossy()).is_err());
    }

    /// nesting as deep as usvg allows is drawn, from a thread with the 1 MB stack of windows' main thread, and deeper is
    /// refused
    #[test]
    fn deep_nesting_is_drawn_or_refused_not_a_crash() {
        let mut s = Scratch::new("svg-deep");
        for (depth, drawn) in [(1023, true), (5000, false)] {
            let text = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{}<rect width="10" height="10"/>{}</svg>"#, "<g>".repeat(depth), "</g>".repeat(depth));
            let path = file(&mut s, &format!("deep {depth}.svg"), &text);
            let read = std::thread::Builder::new().stack_size(1 << 20).spawn(move || still::decode(&path).map(|image| image.width)).unwrap().join().unwrap();
            assert_eq!(read.is_ok(), drawn, "{depth}: {read:?}");
        }
    }

    /// a file larger than the most read is refused before it is read
    #[test]
    fn a_drawing_is_read_up_to_a_size() {
        let mut s = Scratch::new("svg-big");
        let path = file(&mut s, "big.svg", &format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><!--{}--></svg>"#, " ".repeat(2000)));
        assert!(read(&path, 1000).err().unwrap().contains("larger than"));
        assert!(read(&path, 4000).is_ok());
    }

    /// what a drawing names outside itself is not read: an image beside it, by its full path or its own name, stays
    /// out. an image inside it, as a data url, is drawn
    #[test]
    fn a_drawing_reads_nothing_outside_itself() {
        let mut s = Scratch::new("svg-outside");
        let png = format!("{}/tests/media/still_8bit.png", env!("CARGO_MANIFEST_DIR"));
        let beside = s.dir.join("beside.png");
        std::fs::copy(&png, &beside).unwrap();
        s.made.push((beside, false));
        let image = |href: &str| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="16" height="16"><image width="16" height="16" xlink:href="{href}"/></svg>"#);
        for (name, href) in [("full path.svg", png.replace('\\', "/")), ("beside.svg", "beside.png".to_string()), ("file url.svg", format!("file:///{}", png.replace('\\', "/")))] {
            let drawn = still::decode(&file(&mut s, name, &image(&href))).unwrap();
            assert!(drawn.data.chunks_exact(4).all(|p| p[3] == 0), "{name} drew what it names");
        }
        let inside = file(&mut s, "inside.svg", &image(&format!("data:image/png;base64,{}", base64(&std::fs::read(&png).unwrap()))));
        let drawn = still::decode(&inside).unwrap();
        // still_8bit.png's pixel (3, 5), at the middle of its place in the 2048-wide picture
        assert_eq!(px(&drawn, 3 * 128 + 64, 5 * 128 + 64), [48, 80, 128, 255]);
    }

    fn base64(bytes: &[u8]) -> String {
        const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
            for i in 0..4 {
                out.push(if i <= chunk.len() { SET[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        out
    }

    #[test]
    fn svg_by_its_name() {
        assert!(is_svg("a.svg") && is_svg("b.SVG") && !is_svg("c.svgz") && !is_svg("svg") && !is_svg("d.png"));
        assert!(still::is_still("a.Svg"));
    }
}
