//! what a sound tab's picture area shows (adr 0012, concept d): the whole file's waveform, a lane a channel, the
//! played part bright and a clip in amber; under it the spectrum of what plays; at the right the master meters. a
//! video with sound has the spectrum and the meters in the meters' panel, and small meters on the bar. drawn here,
//! with the ui, so both systems draw it alike; nothing here reads sound, it is handed what to draw.

use super::{font, AMBER, DIM, FG, MONO};
use crate::sound::Level;
use egui::{Align2, Color32, Painter, Pos2, Rect, Vec2};

/// the meters' scale and the spectrum's, in dBFS: the bottom of each
pub const METER_FLOOR: f32 = -60.0;
pub const BAND_FLOOR: f32 = -72.0;
/// the dB lines the meters are marked at
const MARKS: [f32; 5] = [0.0, -6.0, -12.0, -24.0, -48.0];
/// the spectrum's bands named under it: every third, from 31.5 Hz (the bands are 20 Hz to 20 kHz, a third of an octave
/// each, so band 2 is 31.5 Hz)
const BAND_NAMES: [(usize, &str); 10] = [(2, "31"), (5, "63"), (8, "125"), (11, "250"), (14, "500"), (17, "1k"), (20, "2k"), (23, "4k"), (26, "8k"), (29, "16k")];
/// how wide the meters' column is, two channels with their scale
pub const METERS_WIDE: f32 = 78.0;
/// the room the scale's numbers take after the meters
const SCALE: f32 = 16.0;
const PLAYED: Color32 = Color32::from_rgba_premultiplied(213, 213, 213, 230); // FG at .9
const UNPLAYED: Color32 = Color32::from_rgba_premultiplied(62, 62, 62, 102); // DIM at .4
const BAR: Color32 = Color32::from_rgba_premultiplied(194, 194, 194, 209); // FG at .82
const WELL: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1c);
const RULE: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2a);

/// what plays now: the spectrum's bands, and a meter an output channel with whether it has clipped since the meters
/// were last reset, all in dBFS
#[derive(Clone, Copy)]
pub struct Now<'a> {
    pub bands: &'a [Level],
    pub meters: &'a [Level],
    pub clipped: &'a [bool],
}

/// the whole file's waveform as drawn: a lane a channel, a (min, max) a column from -1 to 1, and the columns a clip
/// falls in
#[derive(Clone, Copy)]
pub struct Wave<'a> {
    pub lanes: &'a [Vec<(f32, f32)>],
    pub clipped: &'a [bool],
    /// what each lane is called: L and R, or the layout's names
    pub names: &'a [&'a str],
}

/// what the waveform's place shows instead, when there is none to draw
#[derive(Clone, Copy)]
pub enum NoWave<'a> {
    /// being read: how far, 0 to 1
    Reading(f32),
    /// not read, and why, in a sentence
    Said(&'a str),
}

/// a sound tab's whole picture area. `at` is how far it has played, 0 to 1.
pub fn picture(painter: &Painter, area: Rect, wave: Result<Wave, NoWave>, at: f32, now: &Now) {
    let left = with_meters(painter, area, now);
    let (top, under) = (Rect::from_min_max(left.min, Pos2::new(left.max.x, left.min.y + left.height() * 0.56)), Rect::from_min_max(Pos2::new(left.min.x, left.min.y + left.height() * 0.56), left.max));
    match wave {
        Ok(wave) => waveform(painter, top.shrink2(Vec2::new(0.0, 8.0)), &wave, at),
        Err(NoWave::Reading(done)) => {
            // where the waveform will be: a thin track filling as the read goes, so the place does not jump when it lands
            let line = Rect::from_center_size(top.center(), Vec2::new(top.width() * 0.4, 2.0));
            painter.rect_filled(line, 0.0, WELL);
            painter.rect_filled(Rect::from_min_size(line.min, Vec2::new(line.width() * done.clamp(0.0, 1.0), 2.0)), 0.0, DIM);
            painter.text(line.center_bottom() + Vec2::new(0.0, 10.0), Align2::CENTER_TOP, "reading the waveform", font(super::SANS, 13.0), DIM);
        }
        Err(NoWave::Said(why)) => {
            painter.text(top.center(), Align2::CENTER_CENTER, why, font(super::SANS, 13.0), DIM);
        }
    }
    painter.line_segment([under.left_top(), under.right_top()], (1.0, RULE));
    spectrum(painter, under.shrink2(Vec2::new(10.0, 10.0)), now.bands);
}

/// the meters' panel's body over a video: the spectrum, and the meters at its right
pub fn panel(painter: &Painter, area: Rect, now: &Now) {
    let left = with_meters(painter, area, now);
    spectrum(painter, left.shrink2(Vec2::new(8.0, 0.0)), now.bands);
}

/// the meters' column at the area's right, with a rule at its left. returns the rest of the area
fn with_meters(painter: &Painter, area: Rect, now: &Now) -> Rect {
    let (left, column) = split_meters(area);
    meters_column(painter, column, now);
    painter.line_segment([column.left_top(), column.left_bottom()], (1.0, RULE));
    left
}

/// the rungs of each small meter on the bar, 12 dB each
const RUNGS: usize = 5;

/// the small meters on the bar's button (the owner's word, 2026-12-06: "more like a ladder, with different levels
/// filling in"): a ladder a channel, at most 8, of short rungs 2 high and 1 apart, lit from the bottom as far as the
/// level reaches, the rest faint. a rung is wider than it is high, so lit or not they never read as the pause icon's
/// two tall bars. each edge falls on a whole pixel at `ppp` pixels a point, so they stay crisp at any display scale;
/// the box is the same whatever the levels. each rung, and whether it is lit
pub fn small(button: Rect, meters: &[Level], ppp: f32) -> Vec<(Rect, bool)> {
    let n = meters.len().min(8);
    // in the display's pixels: a ladder's width and the gap between ladders, a rung's height and the gap between rungs
    let px = |points: f32| (points * ppp).round().max(1.0);
    let (wide, apart) = match n {
        0..=2 => (px(5.0), px(2.0)),
        3..=4 => (px(3.0), px(1.0)),
        _ => (px(2.0), px(1.0)),
    };
    let (rung, between) = (px(2.0), px(1.0));
    let across = n as f32 * wide + n.saturating_sub(1) as f32 * apart;
    let high = RUNGS as f32 * rung + (RUNGS - 1) as f32 * between;
    let center = button.center() * ppp;
    let (left, bottom) = ((center.x - across / 2.0).round(), (center.y + high / 2.0).round());
    let mut rungs = Vec::new();
    for (j, meter) in meters.iter().take(n).enumerate() {
        let x = left + j as f32 * (wide + apart);
        let lit = (height_of(meter.now, METER_FLOOR) * RUNGS as f32).round() as usize;
        for k in 0..RUNGS {
            let y = bottom - k as f32 * (rung + between);
            rungs.push((Rect::from_min_max(Pos2::new(x, y - rung) / ppp, Pos2::new(x + wide, y) / ppp), k < lit));
        }
    }
    rungs
}

/// the area less the meters' column at its right, and that column
fn split_meters(area: Rect) -> (Rect, Rect) {
    let at = area.max.x - METERS_WIDE.min(area.width() / 3.0);
    (Rect::from_min_max(area.min, Pos2::new(at, area.max.y)), Rect::from_min_max(Pos2::new(at, area.min.y), area.max))
}

/// whether anything drawn of what plays is still above its scale's floor: while it is, it is falling and the window
/// draws again; after, a still sound tab draws nothing more
pub fn settling(now: &Now) -> bool {
    now.bands.iter().any(|b| b.peak > BAND_FLOOR) || now.meters.iter().any(|m| m.peak > METER_FLOOR)
}

/// where `db` stands on a scale from `floor` (0) to 0 dBFS (1)
pub fn height_of(db: f32, floor: f32) -> f32 {
    if db.is_nan() {
        return 0.0;
    }
    ((db - floor) / -floor).clamp(0.0, 1.0)
}

fn waveform(painter: &Painter, area: Rect, wave: &Wave, at: f32) {
    let n = wave.lanes.len().max(1);
    let lane_high = area.height() / n as f32;
    let cut = area.min.x + area.width() * at.clamp(0.0, 1.0);
    for (c, lane) in wave.lanes.iter().enumerate() {
        let top = area.min.y + lane_high * c as f32;
        let middle = top + lane_high / 2.0;
        // a bar a pixel of the screen, each the reach of the columns that fall in it: columns drawn at their own pitch
        // ran between pixels and striped
        for (x, (low, high), clipped) in pixels(lane, wave.clipped, area.min.x, area.width(), painter.pixels_per_point()) {
            let color = if clipped { AMBER } else if x < cut { PLAYED } else { UNPLAYED };
            // a quiet column still shows as a hairline, as silence reads in an editor
            let (y0, y1) = (middle - high.max(0.0) * lane_high * 0.45, middle - low.min(0.0) * lane_high * 0.45);
            painter.rect_filled(Rect::from_min_max(Pos2::new(x, y0.min(middle - 0.5)), Pos2::new(x + 1.0 / painter.pixels_per_point(), y1.max(middle + 0.5))), 0.0, color);
        }
        if c > 0 {
            painter.line_segment([Pos2::new(area.min.x, top), Pos2::new(area.max.x, top)], (1.0, RULE));
        }
        if let Some(name) = wave.names.get(c) {
            painter.text(Pos2::new(area.min.x + 6.0, top + 4.0), Align2::LEFT_TOP, *name, font(MONO, 10.0), DIM);
        }
    }
    painter.line_segment([Pos2::new(cut, area.min.y), Pos2::new(cut, area.max.y)], (1.2, Color32::WHITE));
}

/// a lane's columns gathered into the screen's pixels from `left` across `wide` points: each pixel's left edge, the
/// lowest and highest of the columns in it, and whether one of them clips
fn pixels<'a>(lane: &'a [(f32, f32)], clipped: &'a [bool], left: f32, wide: f32, ppp: f32) -> impl Iterator<Item = (f32, (f32, f32), bool)> + 'a {
    let (n, count) = (lane.len(), (wide * ppp).round().max(1.0) as usize);
    (0..count).filter(move |_| n > 0).map(move |p| {
        let (from, to) = (p * n / count, ((p + 1) * n / count).max(p * n / count + 1).min(n));
        let reach = lane[from..to].iter().fold((0.0f32, 0.0f32), |(low, high), &(a, b)| (low.min(a), high.max(b)));
        (left + p as f32 / ppp, reach, clipped.get(from..to).is_some_and(|c| c.iter().any(|&c| c)))
    })
}

fn spectrum(painter: &Painter, area: Rect, bands: &[Level]) {
    if bands.is_empty() {
        return;
    }
    let labels = 14.0;
    let n = bands.len() as f32;
    // the meters' panel is narrow: its bands stand closer
    let gap = (area.width() / n / 4.0).clamp(1.0, 3.0);
    let wide = ((area.width() - gap * (n - 1.0)) / n).max(1.0);
    let base = area.max.y - labels;
    let high = (area.height() - labels - 4.0).max(0.0);
    for (k, band) in bands.iter().enumerate() {
        let x = area.min.x + k as f32 * (wide + gap);
        let level = height_of(band.now, BAND_FLOOR) * high;
        painter.rect_filled(Rect::from_min_max(Pos2::new(x, base - level), Pos2::new(x + wide, base)), 0.0, BAR);
        let peak = base - height_of(band.peak, BAND_FLOOR) * high;
        painter.rect_filled(Rect::from_min_max(Pos2::new(x, peak - 2.0), Pos2::new(x + wide, peak - 0.5)), 0.0, FG);
    }
    // every other name when the bars are narrow, so names never touch
    let every = if wide + gap < 9.0 { 2 } else { 1 };
    for (j, (k, name)) in BAND_NAMES.iter().enumerate() {
        if j % every == 0 && *k < bands.len() {
            let x = area.min.x + *k as f32 * (wide + gap) + wide / 2.0;
            painter.text(Pos2::new(x, area.max.y), Align2::CENTER_BOTTOM, *name, font(MONO, 9.5), DIM);
        }
    }
}

fn meters_column(painter: &Painter, column: Rect, now: &Now) {
    let meters = now.meters;
    let inner = column.shrink2(Vec2::new(8.0, 10.0));
    let names = 14.0;
    let (top, bottom) = (inner.min.y + 8.0, inner.max.y - names);
    let high = (bottom - top).max(0.0);
    let pitch = meter_pitch(inner.width(), meters.len().min(8));
    let (each, gap) = (pitch * 2.0 / 3.0, pitch / 3.0);
    for (j, meter) in meters.iter().take(8).enumerate() {
        let x = inner.min.x + j as f32 * (each + gap);
        let well = Rect::from_min_max(Pos2::new(x, top), Pos2::new(x + each, bottom));
        painter.rect_filled(well, 0.0, WELL);
        let level = height_of(meter.now, METER_FLOOR) * high;
        painter.rect_filled(Rect::from_min_max(Pos2::new(x, bottom - level), well.max), 0.0, BAR);
        let held = bottom - height_of(meter.peak, METER_FLOOR) * high;
        if meter.peak > METER_FLOOR {
            painter.rect_filled(Rect::from_min_max(Pos2::new(x, held - 1.0), Pos2::new(x + each, held + 0.5)), 0.0, FG);
        }
        // the clip light over each channel: amber once it has clipped, until the meters are reset
        painter.rect_filled(Rect::from_min_max(Pos2::new(x, top - 7.0), Pos2::new(x + each, top - 3.0)), 0.0, if now.clipped.get(j).copied().unwrap_or(false) { AMBER } else { Color32::from_rgb(0x33, 0x33, 0x33) });
        let name = if meters.len() == 2 { ["L", "R"][j] } else { "" };
        let name = if name.is_empty() { (j + 1).to_string() } else { name.to_string() };
        // a name is a figure wide: under narrower meters names would run together
        if pitch >= 10.0 {
            painter.text(Pos2::new(x + each / 2.0, inner.max.y), Align2::CENTER_BOTTOM, name, font(MONO, 9.5), DIM);
        }
    }
    let scale_x = inner.min.x + meters.len().min(8) as f32 * pitch + 2.0;
    if scale_x + 14.0 < column.max.x {
        for db in MARKS {
            let y = bottom - height_of(db, METER_FLOOR) * high;
            painter.text(Pos2::new(scale_x, y), Align2::LEFT_CENTER, format!("{db:.0}"), font(MONO, 9.0), DIM);
        }
    }
}

/// how far apart `n` meters stand, each two thirds of it wide, so that they and the scale after them fit `wide`: 18
/// at most, as two do in the column (a surround device has six or eight)
fn meter_pitch(wide: f32, n: usize) -> f32 {
    ((wide - SCALE) / n.max(1) as f32).min(18.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_stands_on_its_scale_and_never_off_it() {
        assert_eq!(height_of(0.0, METER_FLOOR), 1.0);
        assert_eq!(height_of(-30.0, METER_FLOOR), 0.5);
        assert_eq!(height_of(-90.0, METER_FLOOR), 0.0);
        assert_eq!(height_of(3.0, METER_FLOOR), 1.0);
        assert_eq!(height_of(f32::NEG_INFINITY, BAND_FLOOR), 0.0);
        assert_eq!(height_of(f32::NAN, BAND_FLOOR), 0.0);
    }

    #[test]
    fn the_band_names_fall_on_their_bands() {
        // third-octave centers from 20 Hz: band k is 20 * 2^(k/3), so each name is its band's center, rounded as named
        for (k, name) in BAND_NAMES {
            let hz = 20.0 * 2f32.powf(k as f32 / 3.0);
            let said: f32 = if let Some(k) = name.strip_suffix('k') { k.parse::<f32>().unwrap() * 1000.0 } else { name.parse().unwrap() };
            assert!((hz / said - 1.0).abs() < 0.04, "band {k} is {hz} Hz, named {name}");
        }
    }

    #[test]
    fn the_waveform_is_a_bar_a_pixel_of_the_columns_in_it() {
        // four columns on two pixels: each pixel the reach of its two, and the clip in the second marks it
        let lane = [(-0.1, 0.2), (-0.5, 0.1), (0.0, 0.3), (-0.2, 1.0)];
        let drawn: Vec<_> = pixels(&lane, &[false, false, false, true], 10.0, 2.0, 1.0).collect();
        assert_eq!(drawn, [(10.0, (-0.5, 0.2), false), (11.0, (-0.2, 1.0), true)]);
        // more pixels than columns: each column stands on the pixels it covers, every pixel drawn
        let drawn: Vec<_> = pixels(&lane[..2], &[false, false], 0.0, 2.0, 2.0).map(|(x, reach, _)| (x, reach)).collect();
        assert_eq!(drawn, [(0.0, (-0.1, 0.2)), (0.5, (-0.1, 0.2)), (1.0, (-0.5, 0.1)), (1.5, (-0.5, 0.1))]);
    }

    #[test]
    fn the_meters_take_their_column_and_leave_the_rest() {
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 500.0));
        let (left, column) = split_meters(area);
        assert_eq!((left.max.x, column.min.x, column.width()), (960.0 - METERS_WIDE, 960.0 - METERS_WIDE, METERS_WIDE));
        // a narrow window keeps two thirds for the sound
        let (left, _) = split_meters(Rect::from_min_size(Pos2::ZERO, Vec2::new(120.0, 100.0)));
        assert_eq!(left.width(), 80.0);
    }

    /// the meters keep to their column, the scale after them, however many channels the device has: two stand as they
    /// always did, and up to eight narrow to fit, in a sound tab's column and in the meters' panel's narrower one
    #[test]
    fn the_meters_fit_their_column_for_any_device() {
        // the panel's body is 214 wide, of which the column takes a third
        for column in [METERS_WIDE, 214.0 / 3.0] {
            let wide = column - 16.0;
            assert_eq!(meter_pitch(wide, 2), 18.0);
            for n in 1..=8 {
                assert!(n as f32 * meter_pitch(wide, n) + SCALE <= wide, "{n} meters in {column}");
            }
        }
    }

    /// the small meters on the bar are ladders, a channel each, at most 8, of 5 rungs: every rung a rect of its own on
    /// whole pixels at 100%, 150% and 200%, none touching another, wider than high for one or two channels (the pause
    /// icon is two bars five times as high as wide), lit from the bottom as far as the level reaches. the rungs stand
    /// in one place whatever the levels, inside the button: it never changes size as they move
    #[test]
    fn the_small_meters_are_ladders_of_separate_rungs() {
        let button = Rect::from_min_size(Pos2::new(570.0, 319.0), Vec2::new(30.0, 28.0));
        let level = |now: f32| {
            let mut level = Level::default();
            level.now = now;
            level
        };
        let whole = |v: f32, ppp: f32| ((v * ppp) - (v * ppp).round()).abs() < 1e-3;
        for ppp in [1.0, 1.5, 2.0] {
            for channels in [0, 1, 2, 6, 8, 12] {
                let mut places = Vec::new();
                for (now, lit) in [(f32::NEG_INFINITY, 0), (-90.0, 0), (f32::NAN, 0), (-30.0, 3), (-6.0, 5), (0.0, 5), (6.0, 5)] {
                    let rungs = small(button, &vec![level(now); channels], ppp);
                    let n = channels.min(8);
                    assert_eq!(rungs.len(), n * RUNGS, "{channels} channels");
                    assert_eq!(rungs.iter().filter(|(_, on)| *on).count(), n * lit, "{channels} channels at {now} dB, {ppp}");
                    for (i, (rung, on)) in rungs.iter().enumerate() {
                        assert!([rung.min.x, rung.min.y, rung.max.x, rung.max.y].iter().all(|v| whole(*v, ppp)), "{rung:?} at {ppp}");
                        assert!(button.shrink(2.0).contains_rect(*rung), "{rung:?} at {ppp}");
                        assert!(rungs[i + 1..].iter().all(|(other, _)| !other.intersects(*rung)), "{channels} channels at {ppp}: rungs touch");
                        if n <= 2 {
                            assert!(rung.width() > rung.height());
                        }
                        // the rung under a lit one is lit
                        assert!(!on || i % RUNGS == 0 || rungs[i - 1].1);
                    }
                    places.push(rungs.into_iter().map(|(rung, _)| rung).collect::<Vec<_>>());
                }
                assert!(places.windows(2).all(|w| w[0] == w[1]), "{channels} channels at {ppp}: the rungs moved with the level");
            }
        }
    }
}
