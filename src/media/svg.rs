//! a drawing (svg) into one picture. ffmpeg has no svg decoder, so resvg draws it. a drawing has no pixels of its own:
//! it is drawn at the size it states, brought within a floor and a cap (`drawn_size`), and what it states is kept
//! beside the picture for the metadata panel. it is untrusted: it is read whole up to a size, nothing it names outside
//! itself is read, what drawing it would take is counted before it is drawn (`Cost`), and a fault in it, or in resvg,
//! is an error, never a crash.

use super::ff;
use super::still::{Image, Samples};
use resvg::tiny_skia;
use resvg::usvg::{self, roxmltree, ImageKind, Node, Paint, Rect, Transform};
use std::path::Path;
use std::sync::OnceLock;

/// the longer side a drawing is drawn at: at least this, so an icon that states 16 × 16 is sharp at fit on a 4K
/// screen, and at most this, so one that states a huge size cannot take the memory (4096 × 4096 is 64 MB)
const FLOOR: f32 = 2048.0;
const CAP: f32 = 4096.0;
/// the most of a file read. an svg is text: one larger is refused unread
const MOST: u64 = 64 << 20;
/// the most drawing one picture may take, in pixels painted, and in pixels of layers held at once (256 MB). a drawing
/// that asks for more is drawn smaller, down to `SMALLEST` on its longer side, and refused below it. targets, not
/// measured limits: a 1.2 KB file of 10,000 copies of a shape that fills the picture, or of one filter whose region is
/// 21 times the picture's width, held a debug build past 20 s or at 1.9 GB before them (2026-12-07)
const WORK: f64 = (1u64 << 26) as f64;
const HELD: f64 = (1u64 << 26) as f64;
const SMALLEST: f32 = 512.0;
/// the most pixels an image inside a drawing may have, as its own header states them: 4096 × 4096 (64 MB). a 507 KB
/// png that states 20000 × 20000 held a debug build at 1.9 GB after 20 s before it (2026-12-07)
const RASTER_MOST: u64 = 4096 * 4096;
/// the stack a drawing is drawn on, and a part of it drawn again (`Vector::draw`). usvg and resvg go down a drawing's nesting by calling themselves, and the 1,023
/// levels usvg allows overflowed 1 MB, the main thread's on windows, at 500 in a debug build, and fit in 4 MB (2026-12-07)
pub(crate) const STACK: usize = 16 << 20;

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
    /// drawn smaller than the floor and the cap would have it: it asks for more drawing than one picture may take
    pub reduced: bool,
}

pub fn is_svg(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// a drawing as usvg reads it, kept while its tab shows it, to draw a part of it again at the zoom on screen
/// (`draw`, `crate::sharp`) without reading the file again
pub struct Vector {
    tree: usvg::Tree,
    /// the base picture's pixels for one of the drawing's units, across and down: the picture `open` drew
    base: (f32, f32),
}

/// reads a drawing through our own shared handle and draws it, into `spare` when it is the size this one needs.
pub fn decode_into(path: &str, spare: Vec<u8>) -> Result<Image, String> {
    read_and_draw(path, spare).map(|(image, _)| image)
}

/// `decode_into`, with the drawing kept.
pub fn open(path: &str) -> Result<(Image, Vector), String> {
    read_and_draw(path, Vec::new())
}

/// what a drawing says of itself and the size it would be drawn at, with nothing drawn: `data` is empty.
pub fn facts(path: &str) -> Result<Image, String> {
    let bytes = read(path, MOST)?;
    own_stack(move || parse(&bytes).map(|(image, _)| image)).map_err(|e| format!("{path}: {e}"))
}

/// drawn on a thread of its own, with the stack it needs, where a panic in resvg ends that thread and not the player
fn read_and_draw(path: &str, spare: Vec<u8>) -> Result<(Image, Vector), String> {
    let bytes = read(path, MOST)?;
    own_stack(move || draw(&bytes, spare)).map_err(|e| format!("{path}: {e}"))
}

/// `work`, on a thread with `STACK`, waited for. a panic in it is an error
fn own_stack<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    std::thread::Builder::new()
        .name("svg".into())
        .stack_size(STACK)
        .spawn(work)
        .map_err(|e| e.to_string())
        .and_then(|drawing| drawing.join().unwrap_or_else(|_| Err("resvg stopped on it".into())))
}

impl Vector {
    /// draws the drawing into a picture `size` big, `to` taking the base picture's pixels to its own (as
    /// `tiny_skia::Transform::from_row`'s numbers): a part of it, at another scale. within the same bounds as a whole
    /// drawing (`Cost`), counted for this picture alone. straight alpha, as the base picture. on its own stack
    pub fn draw(self: &std::sync::Arc<Self>, to: [f32; 6], size: (u32, u32)) -> Result<Vec<u8>, String> {
        let vector = self.clone();
        own_stack(move || vector.draw_here(to, size))
    }

    fn draw_here(&self, to: [f32; 6], (w, h): (u32, u32)) -> Result<Vec<u8>, String> {
        let to = Transform::from_row(to[0], to[1], to[2], to[3], to[4], to[5]).pre_scale(self.base.0, self.base.1);
        let mut cost = Cost::default();
        let onto = Rect::from_xywh(0.0, 0.0, w as f32, h as f32).ok_or("no picture of its size")?;
        group_cost(self.tree.root(), to, onto, 0.0, &mut cost);
        if cost.work > WORK || cost.held > HELD {
            return Err("too much to draw at this zoom".into());
        }
        let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or("no picture of its size")?;
        resvg::render(&self.tree, to, &mut pixmap.as_mut());
        Ok(pixmap.take_demultiplied())
    }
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

fn draw(bytes: &[u8], spare: Vec<u8>) -> Result<(Image, Vector), String> {
    let (mut image, vector) = parse(bytes)?;
    let (width, height) = (image.width as u32, image.height as u32);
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
    resvg::render(&vector.tree, tiny_skia::Transform::from_scale(vector.base.0, vector.base.1), &mut pixmap.as_mut());
    // straight alpha, as a png's
    image.data = pixmap.take_demultiplied();
    Ok((image, vector))
}

/// a drawing read and measured: what its picture will be, with no pixels yet, and the drawing to draw it from
fn parse(bytes: &[u8]) -> Result<(Image, Vector), String> {
    // utf-8 text only, read here: usvg's own read would inflate a gzipped file, with no limit
    let text = std::str::from_utf8(bytes).map_err(|_| "not an svg: not utf-8 text".to_string())?;
    // a doctype's entities are allowed, as illustrator writes them. roxmltree bounds their expansion and reads no
    // external entity
    let xml = roxmltree::Document::parse_with_options(text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| e.to_string())?;
    let from = size_from(xml.root_element());
    if marker_elements(&xml) > 1_000_000 {
        return Err("too much to draw: its markers would make more than a million elements".into());
    }
    let resolvers = usvg::Resolvers {
        // an image named by a path or url is not read: only one inside the file, as a data url, and then only a png,
        // jpeg, gif or webp whose header states a size within `RASTER_MOST`. an svg inside an svg is not drawn
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|mime, data, options, resolvers| {
                raster_size(&data).filter(|&(w, h)| w as u64 * h as u64 <= RASTER_MOST)?;
                (usvg::ImageHrefResolver::default_data_resolver())(mime, data, options, resolvers).filter(|kind| !matches!(kind, ImageKind::SVG(_)))
            }),
            resolve_string: Box::new(|_, _, _| None),
        },
        font: fonts(),
    };
    let tree = usvg::Tree::from_xmltree(&xml, &usvg::Options::default(), &resolvers).map_err(|e| e.to_string())?;
    drop(xml);
    // usvg would give it a size of its own making
    if from == SizeFrom::Drawn && !tree.root().has_children() {
        return Err("it states no size and draws nothing".into());
    }
    let size = (tree.size().width(), tree.size().height());
    let ((width, height), reduced) = drawn_size(size, &cost(&tree))?;
    let image = Image { width: width as usize, height: height as usize, samples: Samples::U8, has_alpha: true, bits: 8, data: Vec::new(), codec: "svg", rate: None, drawing: Some(Drawing { size, from, reduced }), color: super::still::Color::Unread };
    Ok((image, Vector { tree, base: (width as f32 / size.0, height as f32 / size.1) }))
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

/// the picture's size for a drawing of `size`: its shape, the longer side brought up to the floor or down to the cap,
/// then down as far as `cost` needs to stay within `WORK` and `HELD`, with whether it was. both grow with the square of
/// the scale
fn drawn_size((w, h): (f32, f32), cost: &Cost) -> Result<((u32, u32), bool), String> {
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return Err("its size is not a size".into());
    }
    let longer = w.max(h);
    let scale = longer.clamp(FLOOR, CAP) / longer;
    let square = (scale * scale) as f64;
    let fits = (WORK / (cost.work * square)).min(HELD / (cost.held * square)).min(1.0).sqrt() as f32;
    if longer * scale * fits < SMALLEST {
        return Err("too much to draw: it asks for more than one picture may take".into());
    }
    let scale = scale * fits;
    Ok((((w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32), fits < 1.0))
}

/// what drawing a tree takes from resvg at one pixel a css pixel: the pixels painted, and the most pixels of layers
/// held at once (a group drawn on its own: with opacity, a clip, a mask or a filter; and a pattern's tile)
#[derive(Debug, Default)]
struct Cost {
    work: f64,
    held: f64,
}

fn cost(tree: &usvg::Tree) -> Cost {
    let mut cost = Cost::default();
    let canvas = Rect::from_xywh(0.0, 0.0, tree.size().width(), tree.size().height());
    if let Some(canvas) = canvas {
        group_cost(tree.root(), Transform::identity(), canvas, 0.0, &mut cost);
    }
    cost
}

/// adds what drawing `group`'s children takes onto a pixmap that is `onto` in pixels, `to` taking the coordinates of
/// the tree the group is in to pixels, while `held` pixels of layers are held around it. as resvg draws: a group
/// drawn on its own takes a layer of its bounds within the pixmap, and with a filter within two pixmaps' widths past
/// each side of it (its `max_filter_bbox`), and a copy of it for each filter, clip and mask; what those draw is drawn
/// onto the layer. a pattern's tile is its size at the scale it is painted at
fn group_cost(group: &usvg::Group, to: Transform, onto: Rect, held: f64, cost: &mut Cost) {
    let area = |rect: Option<Rect>, within: Rect| rect.and_then(|r| r.intersect(&within)).map_or(0.0, |r| r.width() as f64 * r.height() as f64);
    for node in group.children() {
        let bounds = node.abs_layer_bounding_box().and_then(|b| b.transform(to)).map(|b| b.to_rect());
        match node {
            Node::Group(g) => {
                let mut inner = (to, onto, held);
                if g.should_isolate() {
                    let within = if g.filters().is_empty() { Some(onto) } else { Rect::from_ltrb(onto.left() - 2.0 * onto.width(), onto.top() - 2.0 * onto.height(), onto.right() + 2.0 * onto.width(), onto.bottom() + 2.0 * onto.height()) };
                    let layer = within.and_then(|within| bounds.and_then(|b| b.intersect(&within)));
                    // the layer, and a copy for a clip, a mask, and a filter's input and result. each of a filter's steps
                    // works over all of it
                    let copies = 1 + 2 * g.filters().len() + g.clip_path().is_some() as usize + g.mask().is_some() as usize;
                    let steps: f64 = g.filters().iter().flat_map(|f| f.nodes()).map(|step| step_cost(&step.primitive)).sum();
                    let layer_area = layer.map_or(0.0, |l| l.width() as f64 * l.height() as f64);
                    let pixels = layer_area * copies as f64;
                    cost.work += pixels + layer_area * steps;
                    cost.held = cost.held.max(held + pixels);
                    let Some(layer) = layer else { continue };
                    inner = (to, layer, held + pixels);
                    // a clip's, a mask's and a filter's own content, in their own coordinates
                    node.subroots(|root| group_cost(root, to.pre_concat(g.abs_transform()), layer, held + pixels, cost));
                }
                group_cost(g, inner.0, inner.1, inner.2, cost);
            }
            Node::Path(path) => {
                // usvg gives no bounds to a path with no height or no width, whatever its stroke paints
                let within = if bounds.is_some() { area(bounds, onto) } else { area(Some(onto), onto) };
                cost.work += within.min(painted(path, to.pre_concat(path.abs_transform()).get_scale()));
                for paint in [path.fill().map(|f| f.paint()), path.stroke().map(|s| s.paint())].into_iter().flatten() {
                    if let Paint::Pattern(pattern) = paint {
                        let (sx, sy) = to.pre_concat(path.abs_transform()).pre_concat(pattern.transform()).get_scale();
                        let Some(tile) = Rect::from_xywh(0.0, 0.0, pattern.rect().width() * sx, pattern.rect().height() * sy) else { continue };
                        let pixels = area(Some(tile), tile);
                        cost.work += pixels;
                        cost.held = cost.held.max(held + pixels);
                        group_cost(pattern.root(), Transform::from_scale(sx, sy), tile, held + pixels, cost);
                    }
                }
            }
            Node::Image(_) => cost.work += area(bounds, onto),
            Node::Text(text) => group_cost(text.flattened(), to, onto, held, cost),
        }
    }
}

/// the most a path paints at `(sx, sy)` pixels a unit, however its bounds: a fill no more than the triangles from each
/// of its subpaths' first point to each of its edges, however they wind (a curve's by its control points), and a
/// stroke no more than its length times its width, and its width squared, times the miter limit, at each point for its
/// caps and joins
fn painted(path: &usvg::Path, (sx, sy): (f32, f32)) -> f64 {
    use usvg::tiny_skia_path::PathSegment;
    let (mut fill, mut length, mut points) = (0.0f64, 0.0f64, 0usize);
    let (mut start, mut last) = (usvg::tiny_skia_path::Point::zero(), usvg::tiny_skia_path::Point::zero());
    let mut to = |p: usvg::tiny_skia_path::Point, start: usvg::tiny_skia_path::Point, last: &mut usvg::tiny_skia_path::Point| {
        let (a, b) = ((last.x - start.x, last.y - start.y), (p.x - start.x, p.y - start.y));
        fill += (a.0 * b.1 - a.1 * b.0).abs() as f64 / 2.0;
        length += ((p.x - last.x) * sx).hypot((p.y - last.y) * sy) as f64;
        points += 1;
        *last = p;
    };
    for segment in path.data().segments() {
        match segment {
            PathSegment::MoveTo(p) => (start, last) = (p, p),
            PathSegment::LineTo(p) => to(p, start, &mut last),
            PathSegment::QuadTo(c, p) => [c, p].into_iter().for_each(|p| to(p, start, &mut last)),
            PathSegment::CubicTo(c1, c2, p) => [c1, c2, p].into_iter().for_each(|p| to(p, start, &mut last)),
            PathSegment::Close => to(start, start, &mut last),
        }
    }
    let fill = path.fill().map_or(0.0, |_| fill * (sx * sy) as f64);
    let stroke = path.stroke().map_or(0.0, |s| {
        let width = (s.width().get() * sx.max(sy)) as f64;
        let miter = if matches!(s.linejoin(), usvg::LineJoin::Miter | usvg::LineJoin::MiterClip) { s.miterlimit().get().max(1.0) as f64 } else { 1.0 };
        length * width + (points + 2) as f64 * width * width * miter
    });
    fill + stroke
}

/// the work of one of a filter's steps over its layer, as so many paintings of it: most are a pass or a few. the
/// noise of turbulence takes a pass for each of its octaves, and a convolution one for each number of its kernel,
/// both as the file asks
fn step_cost(step: &usvg::filtra_types::Primitive<usvg::Group>) -> f64 {
    use usvg::filtra_types::Primitive;
    match step {
        Primitive::Turbulence(t) => 4.0 * t.num_octaves.max(1) as f64,
        Primitive::ConvolveMatrix(c) => 4.0 * c.order_x as f64 * c.order_y as f64,
        _ => 4.0,
    }
}

/// an upper bound on the elements usvg makes of a drawing's markers, which it makes again at every point of every
/// shape that asks for one, after its own count of a million elements: the largest marker's elements times every
/// shape's points, both counted through `use` upon `use`. a point takes at least two bytes of a path's text
fn marker_elements(xml: &roxmltree::Document) -> u64 {
    use std::collections::HashMap;
    let markers: Vec<roxmltree::Node> = xml.descendants().filter(|n| n.tag_name().name() == "marker").collect();
    if markers.is_empty() {
        return 0;
    }
    let ids: HashMap<&str, roxmltree::Node> = xml.descendants().filter_map(|n| Some((n.attribute("id")?, n))).collect();
    // (elements, points) of each element counted, none while it is being counted (a use of itself)
    let mut counted: HashMap<roxmltree::NodeId, (u64, u64)> = HashMap::new();
    fn count<'a>(node: roxmltree::Node<'a, 'a>, ids: &HashMap<&str, roxmltree::Node<'a, 'a>>, counted: &mut HashMap<roxmltree::NodeId, (u64, u64)>) -> (u64, u64) {
        if let Some(&known) = counted.get(&node.id()) {
            return known;
        }
        counted.insert(node.id(), (0, 0));
        let text = node.attribute("d").or_else(|| node.attribute("points")).map_or(0, str::len) as u64;
        let mut total = (1u64, text / 2 + 4);
        let linked = (node.tag_name().name() == "use").then(|| node.attribute(("http://www.w3.org/1999/xlink", "href")).or_else(|| node.attribute("href"))).flatten();
        let target = linked.and_then(|href| ids.get(href.trim_start_matches('#')).copied());
        for child in node.children().filter(roxmltree::Node::is_element).chain(target) {
            let (elements, points) = count(child, ids, counted);
            total = (total.0.saturating_add(elements), total.1.saturating_add(points));
        }
        counted.insert(node.id(), total);
        total
    }
    let most = markers.iter().map(|m| count(*m, &ids, &mut counted).0).max().unwrap_or(0);
    most.saturating_mul(count(xml.root_element(), &ids, &mut counted).1)
}

/// the width and height an image's header states: png, jpeg, gif or webp. none for anything else
fn raster_size(data: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?) as u32);
    let le16 = |at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) as u32);
    let le24 = |at: usize| Some(u32::from_le_bytes([*data.get(at)?, *data.get(at + 1)?, *data.get(at + 2)?, 0]));
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        let be32 = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
        return Some((be32(16)?, be32(20)?));
    }
    if data.starts_with(b"GIF8") {
        return Some((le16(6)?, le16(8)?));
    }
    if data.starts_with(b"\xff\xd8") {
        // the segments up to the first start of frame, which states the size
        let mut at = 2;
        loop {
            while *data.get(at)? != 0xff || *data.get(at + 1)? == 0xff {
                at += 1;
            }
            let marker = *data.get(at + 1)?;
            if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                return Some((be16(at + 7)?, be16(at + 5)?));
            }
            at += 2 + be16(at + 2)? as usize;
        }
    }
    if data.starts_with(b"RIFF") && data.get(8..12)? == b"WEBP" {
        return match data.get(12..16)? {
            b"VP8 " => Some((le16(26)? & 0x3fff, le16(28)? & 0x3fff)),
            b"VP8L" => {
                let bits = u32::from_le_bytes(data.get(21..25)?.try_into().ok()?);
                Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
            }
            b"VP8X" => Some((le24(24)? + 1, le24(27)? + 1)),
            _ => None,
        };
    }
    None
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
            assert_eq!(image.drawing, Some(Drawing { size, from, reduced: false }), "{name}");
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

    /// `levels` of groups that each use the one below `fan` times, round `leaf`: fan^levels copies of it from a file
    /// of a kilobyte or two
    fn copies(levels: usize, fan: usize, leaf: &str) -> String {
        let mut text = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="100"><defs><g id="a0">{leaf}</g>"#);
        for level in 1..=levels {
            text += &format!(r#"<g id="a{level}">{}</g>"#, format!(r##"<use xlink:href="#a{}"/>"##, level - 1).repeat(fan));
        }
        text + &format!(r##"</defs><use xlink:href="#a{levels}"/></svg>"##)
    }

    /// copies of a shape that fills the picture, by use upon use: past what one picture may take they are refused
    /// before anything is drawn; up to it they are drawn smaller, and say so. the shape's own copies stop at usvg's
    /// million elements
    #[test]
    fn copies_upon_copies_are_drawn_smaller_or_refused() {
        let mut s = Scratch::new("svg-copies");
        let fill = r#"<rect width="100" height="100" fill="red" fill-opacity="0.5"/>"#;
        // a shape that fills the picture, a fill whose second part does, and a stroke whose square caps do
        let sliver = r#"<path d="M50,0 L25,50 M0,100 L50,0 L100,100 Z" fill="red" fill-opacity="0.5"/>"#;
        let dot = r#"<line x1="50" y1="50" x2="50.01" y2="50" stroke="red" stroke-opacity="0.5" stroke-width="100" stroke-linecap="square"/>"#;
        for (name, leaf) in [("fills", fill), ("slivers", sliver), ("dots", dot)] {
            let e = still::decode(&file(&mut s, &format!("ten thousand {name}.svg"), &copies(4, 10, leaf))).err().expect("drawn");
            assert!(e.ends_with("too much to draw: it asks for more than one picture may take"), "{leaf}: {e}");
        }
        let image = still::decode(&file(&mut s, "a hundred.svg", &copies(2, 10, fill))).unwrap();
        assert!(image.width < 2048 && image.width >= 512 && image.drawing.unwrap().reduced, "{}", image.width);
        // a few are as any drawing
        let image = still::decode(&file(&mut s, "four.svg", &copies(2, 2, fill))).unwrap();
        assert!(image.width == 2048 && !image.drawing.unwrap().reduced);
        // lines that cross the whole picture paint their length, not their bounds: five hundred of them are drawn whole
        let lines: String = (0..500).map(|i| format!(r#"<line x1="0" y1="{}" x2="100" y2="{}" stroke="white" stroke-width="0.2"/>"#, i % 100, 99 - i % 100)).collect();
        let image = still::decode(&file(&mut s, "lines.svg", &format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">{lines}</svg>"#))).unwrap();
        assert!(image.width == 2048 && !image.drawing.unwrap().reduced);
    }

    /// a filter's region may ask for a layer many times the picture: it is drawn smaller to keep its layers within
    /// what one picture may hold, and filters inside filters inside filters are refused
    #[test]
    fn a_filter_region_is_held_within_bounds() {
        let mut s = Scratch::new("svg-filter");
        let filtered = |nest: usize| {
            let mut body = r#"<rect width="2048" height="2048" fill="red"/>"#.to_string();
            for _ in 0..nest {
                body = format!(r#"<g filter="url(#f)">{body}</g>"#);
            }
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="2048" height="2048"><defs><filter id="f" filterUnits="userSpaceOnUse" x="-20480" y="-20480" width="43008" height="43008"><feOffset dx="1" dy="1"/></filter></defs>{body}</svg>"#)
        };
        let image = still::decode(&file(&mut s, "one.svg", &filtered(1))).unwrap();
        assert!(image.width < 2048 && image.width >= 512 && image.drawing.unwrap().reduced, "{}", image.width);
        assert!(still::decode(&file(&mut s, "three.svg", &filtered(3))).is_err());
        // a step whose work the file sets: noise of a thousand octaves
        let noise = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><defs><filter id="f"><feTurbulence baseFrequency="0.05" numOctaves="1000"/></filter></defs><rect width="100" height="100" filter="url(#f)"/></svg>"#;
        assert!(still::decode(&file(&mut s, "noise.svg", noise)).is_err());
        // a drop shadow, its region a tenth past each side as by default, is as any drawing
        let shadow = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><defs><filter id="s"><feGaussianBlur stdDeviation="2"/></filter></defs><rect x="10" y="10" width="80" height="80" filter="url(#s)"/></svg>"#;
        let image = still::decode(&file(&mut s, "shadow.svg", shadow)).unwrap();
        assert!(image.width == 2048 && !image.drawing.unwrap().reduced);
    }

    /// a pattern's tile is counted as it is painted, a pattern inside a pattern too, and a marker at every point of a
    /// path: past what one picture may take they are refused before anything is made of them. an arrowhead is as any
    /// drawing
    #[test]
    fn patterns_and_markers_are_counted() {
        let mut s = Scratch::new("svg-patterns");
        let pattern = |inner: &str, size: u32, scale: u32| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><defs><pattern id="q" patternUnits="userSpaceOnUse" width="10" height="10"><rect width="10" height="10" fill="blue"/></pattern><pattern id="p" patternUnits="userSpaceOnUse" width="{size}" height="{size}" patternTransform="scale({scale})"><rect width="10" height="10" fill="{inner}"/></pattern></defs><rect width="{size}" height="{size}" fill="url(#p)"/></svg>"#);
        assert!(still::decode(&file(&mut s, "huge tile.svg", &pattern("red", 100000, 1))).is_err());
        assert!(still::decode(&file(&mut s, "scaled.svg", &pattern("url(#q)", 10, 500))).is_err());
        let image = still::decode(&file(&mut s, "checks.svg", &pattern("url(#q)", 20, 1))).unwrap();
        assert!(image.width == 2048 && !image.drawing.unwrap().reduced);
        let marked = |points: usize, marker: &str| {
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="100"><defs><marker id="m" markerWidth="4" markerHeight="4" orient="auto">{marker}</marker></defs><path d="M1,1{}" stroke="black" fill="none" marker-mid="url(#m)"/></svg>"#, " h0.01".repeat(points))
        };
        let arrow = r#"<path d="M0,0 L4,2 L0,4 Z"/>"#;
        let (bomb, at) = (format!("{}<use xlink:href=\"#a3\"/>", copies(3, 10, arrow).split("<defs>").nth(1).unwrap().split("</defs>").next().unwrap()), std::time::Instant::now());
        let e = still::decode(&file(&mut s, "marked.svg", &marked(2000, &bomb))).err().expect("drawn");
        assert!(e.ends_with("too much to draw: its markers would make more than a million elements") && at.elapsed().as_secs() < 5, "{e}");
        let image = still::decode(&file(&mut s, "arrows.svg", &marked(200, arrow))).unwrap();
        assert!(image.width == 2048 && !image.drawing.unwrap().reduced);
    }

    /// an image inside a drawing is drawn only when its header states a size within 4096 × 4096: a few bytes may
    /// state a png of 20000 × 20000, which would take 1.6 GB drawn
    #[test]
    fn an_image_inside_is_drawn_only_within_a_size() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend(20000u32.to_be_bytes());
        png.extend(30000u32.to_be_bytes());
        assert_eq!(raster_size(&png), Some((20000, 30000)));
        assert_eq!(raster_size(b"GIF89a\x10\x00\x20\x00"), Some((16, 32)));
        // jpeg: an app0 segment, then a start of frame stating 480 high and 640 wide
        assert_eq!(raster_size(b"\xff\xd8\xff\xe0\x00\x04ab\xff\xc0\x00\x11\x08\x01\xe0\x02\x80"), Some((640, 480)));
        let webp = |kind: &[u8], header: &[u8]| [b"RIFF\0\0\0\0WEBP".as_slice(), kind, &[0; 4], header].concat();
        assert_eq!(raster_size(&webp(b"VP8X", &[0, 0, 0, 0, 0x7f, 0x02, 0, 0xdf, 0x01, 0])), Some((640, 480)));
        assert_eq!(raster_size(&webp(b"VP8L", &[0x2f, 0x7f, 0xc2, 0x77, 0x00])), Some((640, 480)));
        assert_eq!(raster_size(&webp(b"VP8 ", &[0, 0, 0, 0x9d, 0x01, 0x2a, 0x80, 0x02, 0xe0, 0x01])), Some((640, 480)));
        assert_eq!((raster_size(b"<svg/>"), raster_size(b"\xff\xd8\xff")), (None, None));
        let mut s = Scratch::new("svg-raster");
        let path = file(&mut s, "huge.svg", &format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><image width="100" height="100" href="data:image/png;base64,{}"/></svg>"#, base64(&png)));
        let image = still::decode(&path).unwrap();
        assert!(image.data.chunks_exact(4).all(|p| p[3] == 0));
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

    /// a part drawn again at 64 window pixels a base pixel, the player's deepest zoom, far from the picture's corner
    /// on the largest base (4096): an edge 4000.3 base pixels in lands within a fiftieth of a window pixel of where it
    /// should, at the region's pixel 100
    #[test]
    fn a_part_is_drawn_exactly_at_the_deepest_zoom() {
        let mut s = Scratch::new("svg-deep-zoom");
        let path = file(&mut s, "wide.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" width="4096" height="4096"><rect width="4000.3" height="4096" fill="red"/></svg>"#);
        let vector = std::sync::Arc::new(open(&path).unwrap().1);
        let pixels = vector.draw([64.0, 0.0, 0.0, 64.0, 100.0 - 4000.3 * 64.0, -2000.0 * 64.0], (200, 4)).unwrap();
        let alpha = |x: usize| pixels[x * 4 + 3];
        assert!((0..100).all(|x| alpha(x) == 255) && (101..200).all(|x| alpha(x) == 0), "{:?}", (98..103).map(alpha).collect::<Vec<_>>());
        assert!(alpha(100) <= 5, "{}", alpha(100));
    }

    #[test]
    fn svg_by_its_name() {
        assert!(is_svg("a.svg") && is_svg("b.SVG") && !is_svg("c.svgz") && !is_svg("svg") && !is_svg("d.png"));
        assert!(still::is_still("a.Svg"));
    }
}
