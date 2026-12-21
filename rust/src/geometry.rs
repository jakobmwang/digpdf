//! The measures of the page's geometry, which the reader's parts share: a frame that stands turned against the page's
//! (cos_sin, rotate, rotate_box, angle), two intervals that overlap (overlaps), and two words that stand in each
//! other's slice (in_slice).
use crate::py;

/// x the largest word's band: the baseline stands at most this high up; the cap at most this far down
pub const SLICE_REACH: f64 = 0.75;
/// x glyph height: two edges of the glyphs' advances that stand closer are one edge - the file's placement
pub const EDGE_NOISE: f64 = 0.05;

/// A box (l, b, r, t).
pub type Box4 = (f64, f64, f64, f64);

/// cos and sin for g degrees - exact for a multiple of 90, so a rotated page stands without noise.
pub fn cos_sin(g: f64) -> (f64, f64) {
    if py::rem(g, 90.0) == 0.0 {
        // they are whole numbers: a float times 1, 0 or -1 is the same as times 1.0, 0.0 or -1.0
        return [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][py::rem_int(py::floordiv(g, 90.0) as i64, 4) as usize];
    }
    (py::cos(py::radians(g)), py::sin(py::radians(g)))
}

/// Points on the page in a frame that stands g degrees against the page's: x along the text, y up from it. A text
/// at 90 degrees runs upwards on the page (y grows), and the line below it stands to the right (x grows): in the frame
/// it runs to the right, and the line below stands lower.
pub fn rotate(pts: &[(f64, f64)], g: f64) -> Vec<(f64, f64)> {
    let (c, s) = cos_sin(g);
    pts.iter().map(|&(x, y)| (x * c + y * s, -x * s + y * c)).collect()
}

/// One point rotated: `(x, y), = rotate([(x, y)], g)`.
pub fn rotate1(x: f64, y: f64, g: f64) -> (f64, f64) {
    rotate(&[(x, y)], g)[0]
}

/// A box (l, b, r, t) on the page as a box in the frame: the corners rotated and their extent taken.
pub fn rotate_box(k: Box4, g: f64) -> Box4 {
    let (l, b, r, t) = k;
    let pts = rotate(&[(l, b), (l, t), (r, b), (r, t)], g);
    (py::min_of(pts.iter().map(|p| p.0)), py::min_of(pts.iter().map(|p| p.1)), py::max_of(pts.iter().map(|p| p.0)),
     py::max_of(pts.iter().map(|p| p.1)))
}

/// An angle in degrees between -180 and 180.
pub fn angle(g: f64) -> f64 {
    py::rem(g + 180.0, 360.0) - 180.0
}

/// `angle(g)` of a whole number, where the angle is an int.
pub fn angle_int(g: i64) -> i64 {
    py::rem_int(g + 180, 360) - 180
}

/// Whether two intervals have a piece in common. Touching is not overlapping.
pub fn overlaps(a0: f64, a1: f64, b0: f64, b1: f64) -> bool {
    py::min(a1, b1) > py::max(a0, b0)
}

/// What in_slice asks of a word: its baseline (y), its band's height (lh) and its angle (degrees).
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub y: f64,
    pub lh: f64,
    pub degrees: f64,
}

/// Whether two words on each their own baseline stand in each other's slice: the baseline stands at most `reach` up in
/// the larger one's band, and the cap stands at most `reach` down. It is not the script rule - there is no requirement
/// on size and no lower edge, so two words of the same size whose baselines are 0,000183 pt apart stand in the slice.
///
/// A word that stands lower has its baseline just under the larger one's baseline (z_s: 0,17 of the band), so it is
/// measured on the cap: measured there they stand at 0,46-0,49.
pub fn in_slice(a: &Slot, b: &Slot, reach: f64) -> bool {
    if a.degrees != 0.0 || b.degrees != 0.0 {
        return false;
    }
    let (large, small) = if a.lh >= b.lh { (a, b) } else { (b, a) };
    if large.lh == 0.0 {
        return false;
    }
    let high = (small.y - large.y) / large.lh;
    let low = ((large.y + large.lh) - (small.y + small.lh)) / large.lh;
    small.y > large.y && high <= reach || small.y < large.y && low <= reach
}
