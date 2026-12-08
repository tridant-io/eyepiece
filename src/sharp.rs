//! a drawing (svg) kept sharp at any zoom. its base picture, drawn once when it opens, is what everything that counts
//! in pixels counts in: the title's size, 1:1 and the zoom, the pixel readout, marks, the full-frame screenshot. what
//! the window shows of it past one screen pixel to a base pixel is drawn again from the drawing, at the window's own
//! pixels, once the view has stood still for `QUIET`, and shown in the base's place while the view stays as it was
//! drawn for. one draw at a time, on a thread of its own: a view that changed meanwhile is drawn after it, and what
//! was drawn for a view that is gone is let go. the platform-neutral half: the window's painter holds the pixels.

use crate::media::svg::Vector;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// how long the view stands still before what it shows is drawn again: past a wheel's notches and the steps of a
/// drag, which come tens of milliseconds apart
pub const QUIET: Duration = Duration::from_millis(150);

/// a part of the window to draw the drawing into: its place and size in the window's pixels, and the transform from
/// the base picture's pixels to it (`tiny_skia::Transform::from_row`'s numbers)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub at: (u32, u32),
    pub size: (u32, u32),
    pub to: [f32; 6],
}

/// the part of a window `window` big that a picture drawn into `rect` covers (left, top, width, height, on whole
/// pixels, as `view::Framing::rect` gives it), `shown` pixels across and down as shown, turned by `turned` (`view::
/// Look::to_source`). None where a base pixel takes a screen pixel or less: the base is as sharp as the screen there.
pub fn region(window: (f32, f32), rect: (f32, f32, f32, f32), shown: (f32, f32), turned: ([f32; 4], [f32; 2])) -> Option<Region> {
    let (x, y, w, h) = rect;
    let scale = (w / shown.0, h / shown.1);
    if scale.0 <= 1.0 + 1e-4 && scale.1 <= 1.0 + 1e-4 {
        return None;
    }
    let (left, top) = (x.max(0.0), y.max(0.0));
    let (right, bottom) = ((x + w).min(window.0), (y + h).min(window.1));
    if right <= left || bottom <= top {
        return None;
    }
    // the base's place to the place shown: the look's matrix undone (source = m · shown + add)
    let ([a, b, c, d], [ax, ay]) = turned;
    let det = a * d - b * c;
    let inverse = [d / det, -b / det, -c / det, a / det];
    // then shown pixels to the window's, and to the region's
    let to = [
        inverse[0] * scale.0,
        inverse[2] * scale.1,
        inverse[1] * scale.0,
        inverse[3] * scale.1,
        x - left - (inverse[0] * ax + inverse[1] * ay) * scale.0,
        y - top - (inverse[2] * ax + inverse[3] * ay) * scale.1,
    ];
    Some(Region { at: (left as u32, top as u32), size: ((right - left) as u32, (bottom - top) as u32), to })
}

/// what one drawing's tab asks of its draws
pub struct Sharp {
    vector: Arc<Vector>,
    /// the region the view showed when last told, and since when
    view: Option<(Region, Instant)>,
    /// the draw under way, and its region
    running: Option<(Region, Receiver<Result<Vec<u8>, String>>)>,
    /// the region last refused, or whose draw failed: it is not tried again while the view stays on it. one drawn is
    /// the painter's to hold (`have`), and is drawn again if the painter let it go
    refused: Option<Region>,
}

impl Sharp {
    pub fn new(vector: Arc<Vector>) -> Sharp {
        Sharp { vector, view: None, running: None, refused: None }
    }

    /// tells it that what came for `region` could not be shown, so that it is not drawn again for it.
    pub fn refuse(&mut self, region: Region) {
        self.refused = Some(region);
    }

    /// tells it the region the view shows now (`want`, None while the base will do) and the one the painter holds
    /// (`have`). gives the pixels of a draw that came for the view as it is now, and when to look again: when the
    /// view will have stood for `QUIET`. `wake` is called when a draw ends. a draw that failed or was refused (`Vector::
    /// draw`) leaves the base up and is not tried again for that view.
    pub fn look(&mut self, want: Option<Region>, have: Option<Region>, now: Instant, wake: impl Fn() + Send + 'static) -> (Option<(Region, Vec<u8>)>, Option<Instant>) {
        if want != self.view.map(|(region, _)| region) {
            self.view = want.map(|region| (region, now));
        }
        let mut ready = None;
        if let Some((region, done)) = &self.running {
            let region = *region;
            match done.try_recv() {
                Err(TryRecvError::Empty) => {}
                Ok(Ok(pixels)) => {
                    self.running = None;
                    ready = Some((region, pixels)).filter(|_| want == Some(region));
                }
                // refused, failed, or ended by a panic
                _ => (self.running, self.refused) = (None, Some(region)),
            }
        }
        // what is given now is the painter's from here
        let have = ready.as_ref().map(|(region, _)| *region).or(have);
        let Some((region, since)) = self.view.filter(|(region, _)| self.running.is_none() && Some(*region) != have && self.refused != Some(*region)) else { return (ready, None) };
        if now < since + QUIET {
            return (ready, Some(since + QUIET));
        }
        let (tell, done) = mpsc::channel();
        let vector = self.vector.clone();
        std::thread::spawn(move || {
            let _ = tell.send(vector.draw(region.to, region.size));
            wake();
        });
        self.running = Some((region, done));
        (ready, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::tests::Scratch;
    use crate::view::{Framing, Look};

    const WINDOW: (f32, f32) = (640.0, 360.0);

    /// at fit and at 1:1 the base is drawn as it is; past it, the region is what the window shows of the picture, at
    /// the window's pixels, and the transform takes the base's pixels there
    #[test]
    fn a_zoomed_view_asks_for_the_window_at_its_own_pixels() {
        let size = (2048, 1024);
        let at = |zoom: Option<f32>, look: Look| {
            let mut framing = Framing::new(look.shown(size));
            framing.set_zoom(zoom, None, WINDOW);
            let shown = look.shown(size);
            region(WINDOW, framing.rect(WINDOW), (shown.0 as f32, shown.1 as f32), look.to_source(size))
        };
        assert_eq!((at(None, Look::default()), at(Some(1.0), Look::default())), (None, None));
        let r = at(Some(4.0), Look::default()).expect("a region");
        assert_eq!((r.at, r.size), ((0, 0), (640, 360)));
        // the middle of the base under the middle of the window, four screen pixels to one of the base's
        let place = |r: Region, p: (f32, f32)| (r.to[0] * p.0 + r.to[2] * p.1 + r.to[4], r.to[1] * p.0 + r.to[3] * p.1 + r.to[5]);
        assert_eq!((place(r, (1024.0, 512.0)), place(r, (1025.0, 512.0))), ((320.0, 180.0), (324.0, 180.0)));
        // mirrored, the base's left is the window's right: one base pixel right of the middle lands left of it
        let mirrored = at(Some(4.0), Look { mirror: true, ..Look::default() }).unwrap();
        assert_eq!(place(mirrored, (1025.0, 512.0)), (316.0, 180.0));
        // a picture smaller than the window at its zoom: the region is the picture's place alone
        let small = { let mut f = Framing::new((100, 50)); f.set_zoom(Some(2.0), None, WINDOW); region(WINDOW, f.rect(WINDOW), (100.0, 50.0), Look::default().to_source((100, 50))) }.unwrap();
        assert_eq!((small.at, small.size, place(small, (0.0, 0.0))), ((220, 130), (200, 100), (0.0, 0.0)));
    }

    /// a drawing kept from the file, for the draws
    fn vector(s: &mut Scratch, name: &str, text: &str) -> Arc<Vector> {
        let path = s.dir.join(name);
        std::fs::write(&path, text).unwrap();
        s.made.push((path.clone(), false));
        Arc::new(crate::media::svg::open(&path.to_string_lossy()).unwrap().1)
    }

    /// `look` again and again until it gives pixels or stops asking to be looked at, up to five seconds
    fn settle(sharp: &mut Sharp, want: Option<Region>, have: Option<Region>) -> Option<(Region, Vec<u8>)> {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            let (ready, due) = sharp.look(want, have, Instant::now(), || {});
            if ready.is_some() || (due.is_none() && sharp.running.is_none()) {
                return ready;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    /// nothing is drawn until the view has stood for `QUIET`; then the view's region is drawn, once. a view that
    /// comes while a draw is under way waits for it, and what came for the view before is let go
    #[test]
    fn the_newest_view_wins() {
        let mut s = Scratch::new("sharp-newest");
        let mut sharp = Sharp::new(vector(&mut s, "square.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="5" height="5" fill="red"/></svg>"#));
        let r = |scale: f32| Region { at: (0, 0), size: (64, 64), to: [scale, 0.0, 0.0, scale, 0.0, 0.0] };
        let now = Instant::now();
        let (ready, due) = sharp.look(Some(r(2.0)), None, now, || {});
        assert!(ready.is_none() && due == Some(now + QUIET) && sharp.running.is_none());
        // a view that moves starts its wait again
        let later = now + QUIET / 2;
        assert_eq!(sharp.look(Some(r(3.0)), None, later, || {}).1, Some(later + QUIET));
        // it stood: its draw starts, and the view moves on before it ends
        assert!(sharp.look(Some(r(3.0)), None, later + QUIET, || {}).0.is_none() && sharp.running.is_some());
        let (ready, _) = sharp.look(Some(r(4.0)), None, later + QUIET, || {});
        assert!(ready.is_none());
        // the stale draw ends and is let go; the newest view is drawn after it
        let (region, pixels) = settle(&mut sharp, Some(r(4.0)), None).expect("the newest view drawn");
        assert_eq!((region, pixels.len()), (r(4.0), 64 * 64 * 4));
        // the square's corner, at the region's corner
        assert_eq!(&pixels[..4], &[255, 0, 0, 255]);
        // held by the painter, the view is not drawn again
        assert!(settle(&mut sharp, Some(r(4.0)), Some(r(4.0))).is_none() && sharp.running.is_none());
    }

    /// a draw past what one picture may take is refused: nothing comes, the base stays, and the same view does not
    /// ask again
    #[test]
    fn a_refused_draw_leaves_the_base() {
        let mut s = Scratch::new("sharp-refused");
        let heavy = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{}</svg>"#, r#"<rect width="10" height="10" fill="red"/>"#.repeat(40));
        let mut sharp = Sharp::new(vector(&mut s, "heavy.svg", &heavy));
        // the whole of it at 4096 by 4096 window pixels: forty times that is past `WORK`
        let r = Region { at: (0, 0), size: (4096, 4096), to: [4.0, 0.0, 0.0, 4.0, 0.0, 0.0] };
        assert!(settle(&mut sharp, Some(r), None).is_none());
        assert_eq!((sharp.refused, sharp.look(Some(r), None, Instant::now() + QUIET * 4, || {}).1), (Some(r), None));
        assert!(sharp.running.is_none());
    }
}
