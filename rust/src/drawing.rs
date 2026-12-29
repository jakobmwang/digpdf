//! Drawn things: the rules, boxes, images and fills on a page (drawn_objects), turned into the page's
//! reading direction (drawing_of), and the edges of columns that go on under a fill (hidden_edges).
use crate::frame::mirrored;
use crate::geometry::{rotate, rotate_box, EDGE_NOISE};
use crate::paint::{clips_of, colour_of, form_matrices, Area, Box4, Colour4, Pt};
use crate::pdfium::{Page, PageObject, R};
use crate::py;
use crate::glyphs::{STRIKE, UNDERLINE};
use crate::records::{yes, GlyphSpan, Inline, RawWord, Rec, Value, W};
use crate::render::{COLOUR_TOL, GRID};
use crate::maps::IndexMap;
use std::collections::BTreeSet;
use crate::maps::HashMap;
use std::os::raw::c_int;
use std::rc::Rc;

/// pt: a path this thin (and long) is a drawn rule, not a box or a shading
pub const RULE_THICK: f64 = 2.5;
/// the cells each way of the grid what is painted is sought in (drawn_on): how fast, never what is read
pub const UNDER_CELLS: i64 = 64;

/// A rule: (y, x0, x1) for a horizontal, (x, y0, y1) for a vertical.
pub type Rule = (f64, f64, f64);
/// A colour without its alpha.
pub type Rgb = (u32, u32, u32);
/// A drawing that is no box (drawn_objects): its box (l, b, r, t), whether it is an open slanted line, the colour it is
/// filled in, where it is filled in one colour, seen whole - the slices of a pie each in the colour of its legend's
/// swatch - and whether it is a slice of a pie (slice).
pub type Curve = (f64, f64, f64, f64, bool, Option<Rgb>, bool);
/// An area painted: its subpaths as polygons, and whether it fills by the even-odd rule.
pub type Shape = Vec<(Vec<Vec<Pt>>, bool)>;

/// What text drawn on something stands on (ground_of): its one colour, True where it is not one colour (an image, a
/// shading, a fill seen through), None for the paper.
#[derive(Clone, Debug, PartialEq)]
pub enum Ground {
    Paper,
    Mixed,
    Col(Rgb),
}

/// (l, b, r, t, colour, shape): what text can stand on (ground_of).
pub type GroundBox = (f64, f64, f64, f64, Ground, Shape);
/// (l, b, r, t, colour): a box filled with a colour - Mixed (True) where it is not one colour known.
pub type FillBox = (f64, f64, f64, f64, Ground);
/// Whether a rule shows (True, False, or None: the page decides), the indexes of the objects that draw it among the
/// page's objects, and its colour.
pub type Seen = (Option<bool>, BTreeSet<usize>, Option<Colour4>);

/// The colour col (r, g, b, alpha), painted, is the colour other within rounding: 5 of 255 in each channel.
pub fn like_colour(col: Option<Colour4>, other: Option<Rgb>) -> bool {
    match (col, other) {
        (Some(c), Some(o)) => c.3 > 0 && (c.0 as i64 - o.0 as i64).abs() <= 5 && (c.1 as i64 - o.1 as i64).abs() <= 5
            && (c.2 as i64 - o.2 as i64).abs() <= 5,
        _ => false,
    }
}

/// A box carried through a chain of matrices, innermost first: its four corners mapped, their extent taken.
pub fn carried_box(bx: Box4, mats: &[R::FS_MATRIX]) -> Box4 {
    let (mut l, mut b, mut r, mut t) = bx;
    for m in mats {
        let (a, mb, c, d, e, f) = (m.a as f64, m.b as f64, m.c as f64, m.d as f64, m.e as f64, m.f as f64);
        let pts: Vec<Pt> = [l, r].iter().flat_map(|&x| [b, t].map(move |y| (a * x + c * y + e, mb * x + d * y + f))).collect();
        (l, r) = (py::min_of(pts.iter().map(|p| p.0)), py::max_of(pts.iter().map(|p| p.0)));
        (b, t) = (py::min_of(pts.iter().map(|p| p.1)), py::max_of(pts.iter().map(|p| p.1)));
    }
    (l, b, r, t)
}

/// The values drawn_objects reads pdfium's answers into, kept from one object to the next:
/// where pdfium does not answer, the last answer stands.
#[derive(Default)]
pub struct Reads {
    pub fl: [f32; 4],
    pub sw: f32,
    pub fill: c_int,
    pub stroke: c_int,
    pub px: f32,
    pub py: f32,
}

impl Reads {
    fn point(&mut self, sg: R::FPDF_PATHSEGMENT) -> Pt {
        unsafe { R::FPDFPathSegment_GetPoint(sg, &mut self.px, &mut self.py) };
        (self.px as f64, self.py as f64)
    }
    /// How the path is painted: filled (by which rule) and stroked. A fill paints what its path encloses, and a path
    /// whose every subpath lies on one straight line encloses nothing: stroked, it paints what its stroke paints and no
    /// more - a strike drawn as a line to its end and back, filled and stroked 2 pt wide, as a marked-up form strikes
    /// its words. Filled only, it is read as it was: a thin piece of a rule.
    fn draw_mode(&mut self, obj: &PageObject) {
        unsafe { R::FPDFPath_GetDrawMode(obj.raw, &mut self.fill, &mut self.stroke) };
        if self.fill != 0 && self.stroke != 0 && encloses_nothing(obj, self) {
            self.fill = 0;
        }
    }
}

/// Three of the lines or more lie one beyond the other, each no farther from the next than a rule is thick: no text
/// stands between them, as it does between the rules of a table. Two are a double rule.
fn hatched(ks: &[Box4]) -> bool {
    [true, false].into_iter().any(|level| {
        // (across: from, to, along: from, to), sorted by place across
        let mut ls: Vec<Box4> = ks.iter().filter(|k| (k.2 - k.0 > k.3 - k.1) == level).map(|k| if level { (k.1, k.3, k.0, k.2) } else { (k.0, k.2, k.1, k.3) }).collect();
        ls.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let next = |i: usize| (i + 1..ls.len()).take_while(|&j| ls[j].0 - ls[i].1 <= RULE_THICK)
            .find(|&j| ls[j].0 >= ls[i].1 && py::min(ls[i].3, ls[j].3) > py::max(ls[i].2, ls[j].2));
        (0..ls.len()).any(|i| next(i).is_some_and(|j| next(j).is_some()))
    })
}

/// Every subpath of the path lies on one straight line (draw_mode): the points of each, a curve's control points too,
/// on the line through its first two that differ, within the precision pdfium gives points in.
fn encloses_nothing(obj: &PageObject, rd: &mut Reads) -> bool {
    let mut pts: Vec<Pt> = vec![];
    let on_line = |pts: &[Pt]| {
        let Some(&p) = pts.first() else { return true };
        let Some(&q) = pts.iter().find(|&&q| q != p) else { return true };
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        pts.iter().all(|&(x, y)| {
            let (ex, ey) = (x - p.0, y - p.1);
            (dx * ey - dy * ex).abs() <= f32::EPSILON as f64 * dx.hypot(dy) * ex.hypot(ey)
        })
    };
    for i in 0..segments(obj) {
        let sg = segment(obj, i);
        if kind_of(sg) == R::FPDF_SEGMENT_MOVETO {
            if !on_line(&pts) {
                return false;
            }
            pts.clear();
        }
        pts.push(rd.point(sg));
    }
    on_line(&pts)
}

fn own_matrix(obj: &PageObject) -> R::FS_MATRIX {
    let mut own = R::FS_MATRIX::default();
    unsafe { R::FPDFPageObj_GetMatrix(obj.raw, &mut own) };
    own
}

fn segments(obj: &PageObject) -> i32 {
    unsafe { R::FPDFPath_CountSegments(obj.raw) }
}

fn segment(obj: &PageObject, i: i32) -> R::FPDF_PATHSEGMENT {
    unsafe { R::FPDFPath_GetPathSegment(obj.raw, i) }
}

fn kind_of(sg: R::FPDF_PATHSEGMENT) -> c_int {
    unsafe { R::FPDFPathSegment_GetType(sg) }
}

/// What a stroke-only path paints: one box per segment, half the stroke width around it, on the page. A path's bounding box is
/// not its ink: eight crop marks in the bleed span the whole page and paint nothing on it (Politik for aktivt ejerskab: vector 1.0
/// on seven pages of plain text), a frame around the page is four thin lines. A fill paints its interior, and its box stands for it.
pub fn stroke_ink(obj: &PageObject, chain: &[R::FS_MATRIX], rd: &mut Reads) -> Vec<Box4> {
    unsafe { R::FPDFPageObj_GetStrokeWidth(obj.raw, &mut rd.sw) };
    let half = rd.sw as f64 / 2.0;
    let mut mats = vec![own_matrix(obj)];
    mats.extend_from_slice(chain);
    let bx = |p: Pt, q: Pt| carried_box((py::min(p.0, q.0) - half, py::min(p.1, q.1) - half, py::max(p.0, q.0) + half, py::max(p.1, q.1) + half), &mats);
    let mut out = vec![];
    let (mut prev, mut start): (Option<Pt>, Option<Pt>) = (None, None);
    for i in 0..segments(obj) {
        let sg = segment(obj, i);
        let p = rd.point(sg);
        if kind_of(sg) == R::FPDF_SEGMENT_MOVETO {
            start = Some(p);
        } else if let Some(q) = prev {
            out.push(bx(q, p));
        }
        if unsafe { R::FPDFPathSegment_GetClose(sg) } != 0 && start.is_some_and(|s| p != s) {
            out.push(bx(p, start.unwrap()));
        }
        prev = Some(p);
    }
    out
}

/// A filled path whose every subpath is a rectangle, none overlapping another, paints those rectangles, not its
/// bounding box: Word draws the edges between the cells of a table row as one path of thin boxes, one per edge, and as
/// a whole it is a black box over the row; Excel fills the grey rows of a sheet as one path of rectangles, and as a
/// whole it is a grey box over the white rows between them too. A rectangle inside another is a frame drawn as a ring,
/// not two fills. The rectangles on the page, or None - and with alone, also the one rectangle a path of one is.
pub fn path_rectangles(obj: &PageObject, chain: &[R::FS_MATRIX], rd: &mut Reads, alone: bool) -> Option<Vec<Box4>> {
    let mut mats = vec![own_matrix(obj)];
    mats.extend_from_slice(chain);
    let mut subpaths: Vec<Vec<Pt>> = vec![];
    for i in 0..segments(obj) {
        let sg = segment(obj, i);
        if kind_of(sg) == R::FPDF_SEGMENT_BEZIERTO {
            return None;
        }
        let p = rd.point(sg);
        if kind_of(sg) == R::FPDF_SEGMENT_MOVETO || subpaths.is_empty() {
            subpaths.push(vec![]);
        }
        subpaths.last_mut().unwrap().push(p);
    }
    if subpaths.len() < if alone { 1 } else { 2 } {
        return None;
    }
    let mut out = vec![];
    for pts in &subpaths {
        // four corners, and the first again
        if !(4..=5).contains(&pts.len()) {
            return None;
        }
        for (k, p) in pts.iter().enumerate() {
            let q = pts[(k + 1) % pts.len()];
            let (dx, dy) = ((q.0 - p.0).abs(), (q.1 - p.1).abs());
            if py::min(dx, dy) > 0.01 * py::max(dx, dy) {
                return None;
            }
        }
        out.push(carried_box((py::min_of(pts.iter().map(|p| p.0)), py::min_of(pts.iter().map(|p| p.1)),
                              py::max_of(pts.iter().map(|p| p.0)), py::max_of(pts.iter().map(|p| p.1))), &mats));
    }
    let mut ordered = out.clone();
    sort_boxes(&mut ordered);
    // by the left edge: only those that begin before k ends can overlap it. Two that meet edge to edge do not overlap,
    // where a program writes the one's corner and width rounded, and the edges miss each other by the last digit
    let into = |a0: f64, a1: f64, b0: f64, b1: f64| py::min(a1, b1) - py::max(a0, b0) > 0.01 * py::min(a1 - a0, b1 - b0);
    for (n, k) in ordered.iter().enumerate() {
        for m in &ordered[n + 1..] {
            if m.0 >= k.2 {
                break;
            }
            if into(k.0, k.2, m.0, m.2) && into(k.1, k.3, m.1, m.3) {
                return None;
            }
        }
    }
    Some(whole_fields(out))
}

/// The rectangles of one path, painted in one colour, with a thin one that stands along a wider one's whole side as part
/// of that one: its edge is not seen, and it is no rule. A program fills a cell as its two margins, its values and the
/// piece left over between them, and that piece can be as thin as a rule.
fn whole_fields(mut out: Vec<Box4>) -> Vec<Box4> {
    let thin = |k: &Box4| py::min(k.2 - k.0, k.3 - k.1) <= RULE_THICK;
    if !out.iter().any(thin) || out.iter().all(thin) {
        return out;
    }
    // across, and then up: the rectangle turned, so that one rule reads both
    for _ in 0..2 {
        let mut by_left: Vec<usize> = (0..out.len()).collect();
        by_left.sort_by(|&a, &b| out[a].0.total_cmp(&out[b].0));
        let mut by_right: Vec<usize> = (0..out.len()).collect();
        by_right.sort_by(|&a, &b| out[a].2.total_cmp(&out[b].2));
        // the field each thin one is a part of
        let field: Vec<Option<usize>> = out.iter().map(|k| {
            if k.2 - k.0 > RULE_THICK || k.3 - k.1 <= RULE_THICK {
                return None;
            }
            let near = 0.01 * (k.3 - k.1);
            let level = |j: &usize| !thin(&out[*j]) && (out[*j].1 - k.1).abs() <= near && (out[*j].3 - k.3).abs() <= near;
            let left = by_right[by_right.partition_point(|&j| out[j].2 < k.0 - near)..].iter().copied()
                .take_while(|&j| out[j].2 <= k.0 + near).find(level);
            left.or_else(|| by_left[by_left.partition_point(|&j| out[j].0 < k.2 - near)..].iter().copied()
                .take_while(|&j| out[j].0 <= k.2 + near).find(level))
        }).collect();
        for (i, f) in field.iter().enumerate() {
            if let Some(j) = *f {
                out[j] = (py::min(out[j].0, out[i].0), out[j].1, py::max(out[j].2, out[i].2), out[j].3);
            }
        }
        out = out.into_iter().zip(field).filter(|(_, f)| f.is_none()).map(|(k, _)| k).collect();
        out = out.into_iter().map(|k| (k.1, k.0, k.3, k.2)).collect();
    }
    out
}

/// `sorted(boxes)`: by their l, b, r, t in turn.
fn sort_boxes(v: &mut [Box4]) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
}

/// The path's subpaths as polygons on the page, a curve by points along it.
pub fn path_polygons(obj: &PageObject, chain: &[R::FS_MATRIX], rd: &mut Reads) -> Vec<Vec<Pt>> {
    let mut mats = vec![own_matrix(obj)];
    mats.extend_from_slice(chain);
    let mut out: Vec<Vec<Pt>> = vec![];
    let mut bent: Vec<Pt> = vec![];
    for i in 0..segments(obj) {
        let sg = segment(obj, i);
        let p = rd.point(sg);
        let kind = kind_of(sg);
        if kind == R::FPDF_SEGMENT_MOVETO || out.is_empty() {
            out.push(vec![p]);
        } else if kind != R::FPDF_SEGMENT_BEZIERTO {
            out.last_mut().unwrap().push(p);
        } else {
            // a curve is three points: two that steer it and the one it ends at
            bent.push(p);
            if bent.len() < 3 {
                continue;
            }
            let (x0, y0) = *out.last().unwrap().last().unwrap();
            let [(x1, y1), (x2, y2), (x3, y3)] = [bent[0], bent[1], bent[2]];
            bent.clear();
            for s in [0.25f64, 0.5, 0.75, 1.0] {
                let u = 1.0 - s;
                let at = |a: f64, b: f64, c: f64, d: f64| {
                    py::pow(u, 3.0) * a + 3.0 * py::pow(u, 2.0) * s * b + 3.0 * u * s * s * c + py::pow(s, 3.0) * d
                };
                out.last_mut().unwrap().push((at(x0, x1, x2, x3), at(y0, y1, y2, y3)));
            }
        }
    }
    for m in &mats {
        let (a, b, c, d, e, f) = (m.a as f64, m.b as f64, m.c as f64, m.d as f64, m.e as f64, m.f as f64);
        out = out.into_iter().map(|poly| poly.into_iter().map(|(x, y)| (a * x + c * y + e, b * x + d * y + f)).collect()).collect();
    }
    out
}

/// What text drawn on the object stands on (word_fills), as (l, b, r, t, colour, shape): its colour where it paints one
/// colour, opaque, and True where it does not - an image, a shading, a fill seen through; shape the areas it paints
/// only inside all of, each as (its subpaths as polygons, whether it fills by the even-odd rule): its own where it is
/// no rectangle (a rectangle, each of a path of them, paints all of its box), and its clipping paths and those of its
/// forms (clips, clips_of) - a green field drawn over the whole floor plan and clipped to its corridors. What only
/// strokes paints a line, and a rule is no ground (a strike drawn over the word): neither is one.
#[allow(clippy::too_many_arguments)]
pub fn ground_of(obj: &Rc<PageObject>, chain: &[R::FS_MATRIX], k: Box4, shows: Option<Box4>, clips: &[Area], rd: &mut Reads) -> Vec<GroundBox> {
    let clips: Shape = clips.iter().map(|c| (c.polys.clone(), c.fill_rule == R::FPDF_FILLMODE_ALTERNATE)).collect();
    if obj.kind != R::FPDF_PAGEOBJ_PATH {
        return vec![(k.0, k.1, k.2, k.3, Ground::Mixed, clips)];
    }
    rd.draw_mode(obj);
    let rule = rd.fill;
    if rule == 0 {
        return vec![];
    }
    let mut col = colour_of(obj.raw, R::FPDFPageObj_GetFillColor);
    let mut form = Some(obj.clone());
    // seen through, itself or the form it lies in: a blue box in a see-through form is pale
    while col.is_some() {
        let Some(f) = form else { break };
        if unsafe { R::FPDFPageObj_HasTransparency(f.raw) } != 0 {
            col = None;
        }
        form = f.container.clone();
    }
    let col = match col {
        Some(c) if c.3 == 255 => Ground::Col((c.0, c.1, c.2)),
        _ => Ground::Mixed,
    };
    if let Some(parts) = path_rectangles(obj, chain, rd, true).filter(|p| !p.is_empty()) {
        return parts.into_iter().map(|p| cut_box(p, shows)).filter(|p| py::min(p.2 - p.0, p.3 - p.1) > RULE_THICK)
            .map(|p| (p.0, p.1, p.2, p.3, col.clone(), clips.clone())).collect();
    }
    if py::min(k.2 - k.0, k.3 - k.1) <= RULE_THICK {
        return vec![];
    }
    let mut shape: Shape = vec![(path_polygons(obj, chain, rd), rule == R::FPDF_FILLMODE_ALTERNATE)];
    shape.extend(clips);
    vec![(k.0, k.1, k.2, k.3, col, shape)]
}

/// The path closes on itself: a subpath is closed, or it ends where it began.
pub fn path_closed(obj: &PageObject, rd: &mut Reads) -> bool {
    let (mut first, mut last): (Option<Pt>, Option<Pt>) = (None, None);
    for i in 0..segments(obj) {
        let sg = segment(obj, i);
        if unsafe { R::FPDFPathSegment_GetClose(sg) } != 0 {
            return true;
        }
        last = Some(rd.point(sg));
        if first.is_none() {
            first = last;
        }
    }
    match (first, last) {
        (Some(f), Some(l)) => (f.0 - l.0).abs() < 0.01 && (f.1 - l.1).abs() < 0.01,
        _ => false,
    }
}

/// The path is drawn with straight lines only, and one of them is neither horizontal nor vertical and at least half as
/// long as the path's box is at its longest: a triangle's side, not the mitred end of a strip that draws a table's
/// border. Measured on the path's own points, so a box turned with its form is no such shape.
fn straight_slanted(obj: &PageObject, rd: &mut Reads) -> bool {
    let n = segments(obj);
    let pts: Vec<Pt> = (0..n).map(|i| rd.point(segment(obj, i))).collect();
    let (x0, x1) = (py::min_of(pts.iter().map(|p| p.0)), py::max_of(pts.iter().map(|p| p.0)));
    let (y0, y1) = (py::min_of(pts.iter().map(|p| p.1)), py::max_of(pts.iter().map(|p| p.1)));
    let longest = py::max(x1 - x0, y1 - y0);
    let mut prev: Option<Pt> = None;
    let mut slanted = false;
    for i in 0..n {
        let sg = segment(obj, i);
        let p = rd.point(sg);
        let kind = kind_of(sg);
        if kind == R::FPDF_SEGMENT_BEZIERTO {
            return false;
        }
        if kind == R::FPDF_SEGMENT_LINETO {
            if let Some(q) = prev {
                let (dx, dy) = ((p.0 - q.0).abs(), (p.1 - q.1).abs());
                if py::min(dx, dy) > 0.01 * py::max(dx, dy) && 2.0 * dx.hypot(dy) >= longest {
                    slanted = true;
                }
            }
        }
        prev = Some(p);
    }
    slanted
}

/// The path has a segment that is neither horizontal nor vertical, or a curve: not the grid of a table, which is
/// drawn with horizontal and vertical lines only. A curve whose points all stand on one horizontal or vertical line is
/// such a line.
pub fn path_slanted(obj: &PageObject, rd: &mut Reads) -> bool {
    let mut prev: Option<Pt> = None;
    let mut curve: Vec<Pt> = vec![]; // the points of the curve so far: where it begins, its two control points, its end
    for i in 0..segments(obj) {
        let sg = segment(obj, i);
        let p = rd.point(sg);
        let kind = kind_of(sg);
        if kind == R::FPDF_SEGMENT_BEZIERTO {
            if curve.is_empty() {
                curve.extend(prev);
            }
            curve.push(p);
            if curve.len() == 4 {
                let span = |f: fn(&Pt) -> f64| py::max_of(curve.iter().map(f)) - py::min_of(curve.iter().map(f));
                let (dx, dy) = (span(|p| p.0), span(|p| p.1));
                if py::min(dx, dy) > 0.01 * py::max(dx, dy) {
                    return true;
                }
                curve.clear();
            }
            prev = Some(p);
            continue;
        }
        if kind == R::FPDF_SEGMENT_LINETO {
            if let Some(q) = prev {
                let (dx, dy) = ((p.0 - q.0).abs(), (p.1 - q.1).abs());
                if py::min(dx, dy) > 0.01 * py::max(dx, dy) {
                    return true;
                }
            }
        }
        prev = Some(p);
    }
    false
}

/// The path runs along the border of its own box: a rectangle (five segments at most), a rounded one, a circle - what a panel, a fill,
/// a box around a label or a ring around it looks like. A polyline, a curve, an arrow passes through its box and is a drawing whatever
/// text its box happens to hold. Measured on the path's own points, so a rotated form changes nothing.
pub fn is_frame(obj: &PageObject, rd: &mut Reads) -> bool {
    let n = segments(obj);
    if n <= 5 {
        return !slice(obj, rd);
    }
    let pts: Vec<Pt> = (0..n).map(|i| rd.point(segment(obj, i))).collect();
    let (x0, x1) = (py::min_of(pts.iter().map(|p| p.0)), py::max_of(pts.iter().map(|p| p.0)));
    let (y0, y1) = (py::min_of(pts.iter().map(|p| p.1)), py::max_of(pts.iter().map(|p| p.1)));
    let tol = 0.1 * py::max_of([x1 - x0, y1 - y0, 1e-6]);
    pts.iter().all(|&(x, y)| py::min_of([x - x0, x1 - x, y - y0, y1 - y]) <= tol) && !slice(obj, rd)
}

/// The path is a slice of a pie, filled: two straight edges from its tip and an arc between their other ends - one run
/// of curves. The arc's control points stand on the border of its box where it bends a quarter turn, as a rounded box's
/// do, and its tip at a corner or a side of it, so it ran along its box's border and was read as a box around the value
/// it holds. A box, a circle, a ring, a dot drawn with lines between its curves, a cell with its corners rounded off,
/// is no slice.
fn slice(obj: &PageObject, rd: &mut Reads) -> bool {
    rd.draw_mode(obj);
    if rd.fill == 0 {
        return false;
    }
    // the path's pieces in order, each straight or a curve, from its first point round to it again: a subpath of its
    // own after a move is no slice
    let mut pieces: Vec<bool> = vec![]; // true: a curve
    let (mut first, mut last): (Option<Pt>, Option<Pt>) = (None, None);
    let mut run = 0;
    for i in 0..segments(obj) {
        let sg = segment(obj, i);
        let p = rd.point(sg);
        match kind_of(sg) {
            k if k == R::FPDF_SEGMENT_MOVETO => {
                if first.is_some() {
                    return false;
                }
                first = Some(p);
            }
            k if k == R::FPDF_SEGMENT_LINETO => {
                if last != Some(p) {
                    pieces.push(false);
                }
            }
            k if k == R::FPDF_SEGMENT_BEZIERTO => {
                run += 1;
                if run % 3 == 0 {
                    pieces.push(true);
                }
            }
            _ => return false,
        }
        if kind_of(sg) != R::FPDF_SEGMENT_BEZIERTO {
            run = 0;
        }
        last = Some(p);
    }
    let (Some(f), Some(l)) = (first, last) else { return false };
    if (f.0 - l.0).abs() > 0.01 || (f.1 - l.1).abs() > 0.01 {
        pieces.push(false); // closed back to its first point
    }
    // round the cycle: the curves one run, the straight pieces two, side by side
    let n = pieces.len();
    let straight = pieces.iter().filter(|c| !**c).count();
    let turns = (0..n).filter(|&i| pieces[i] != pieces[(i + 1) % n]).count();
    straight == 2 && n > 2 && turns == 2
}

/// The box the object's clipping paths leave, and those of the forms it lies in (clips_of): the extent of each
/// path's points (a curve's control points stand for it, so the box holds all of what shows), or None without a
/// clip.
pub fn clip_box(clips: &[Area]) -> Option<Box4> {
    let mut k = None;
    for c in clips {
        let xs: Vec<f64> = c.polys.iter().flat_map(|p| p.iter().map(|q| q.0)).collect();
        let ys: Vec<f64> = c.polys.iter().flat_map(|p| p.iter().map(|q| q.1)).collect();
        k = Some(cut_box((py::min_of(xs.iter().copied()), py::min_of(ys.iter().copied()), py::max_of(xs.iter().copied()),
                          py::max_of(ys.iter().copied())), k));
    }
    k
}

/// `cut_box(box, k)`: the box within k, where k is given.
pub fn cut_box(bx: Box4, k: Option<Box4>) -> Box4 {
    match k {
        None => bx,
        Some(k) => (py::max(bx.0, k.0), py::max(bx.1, k.1), py::min(bx.2, k.2), py::min(bx.3, k.3)),
    }
}

/// Whether a rule in the colour col, drawn on the colour ground (drawn_on), shows on the page: not where it is
/// transparent or in its ground's colour - a white box behind the text of a floor plan's title block on white paper,
/// the lines of a slide's squared paper in the colour of the field they are drawn on. None where its colour or its
/// ground is not one colour that is known: the page decides (rules_shown).
pub fn seen_on(col: Option<Colour4>, ground: Option<Rgb>) -> Option<bool> {
    if col.is_some_and(|c| c.3 == 0) {
        return Some(false);
    }
    if col.is_none() || ground.is_none() { None } else { Some(!like_colour(col, ground)) }
}

/// The path changes the page: its fill or its stroke is in another colour than the paper and than the box it
/// is drawn on (drawn_on).
pub fn path_paints(obj: &PageObject, ground: Option<Rgb>, rd: &mut Reads, paper: Rgb) -> bool {
    rd.draw_mode(obj);
    type Getter = unsafe extern "C" fn(R::FPDF_PAGEOBJECT, *mut u32, *mut u32, *mut u32, *mut u32) -> R::FPDF_BOOL;
    let ways: [(c_int, Getter); 2] = [(rd.fill, R::FPDFPageObj_GetFillColor), (rd.stroke, R::FPDFPageObj_GetStrokeColor)];
    for (on, getter) in ways {
        if on == 0 {
            continue;
        }
        let col = colour_of(obj.raw, getter);
        // colour unknown: assume visible
        let Some(c) = col else { return true };
        if c.3 > 0 && !like_colour(col, Some(paper)) && !like_colour(col, ground) {
            return true;
        }
    }
    false
}

/// The path in the paper's colour shows on the field it is drawn on (drawn_on, field_under), where that is known and
/// of another colour: its fill or its stroke is not in the field's colour.
fn path_shows(obj: &PageObject, field: Option<Rgb>, rd: &mut Reads) -> bool {
    let Some(f) = field else { return false };
    rd.draw_mode(obj);
    type Getter = unsafe extern "C" fn(R::FPDF_PAGEOBJECT, *mut u32, *mut u32, *mut u32, *mut u32) -> R::FPDF_BOOL;
    let ways: [(c_int, Getter); 2] = [(rd.fill, R::FPDFPageObj_GetFillColor), (rd.stroke, R::FPDFPageObj_GetStrokeColor)];
    ways.into_iter().any(|(on, getter)| {
        let col = colour_of(obj.raw, getter);
        on != 0 && col.is_some_and(|c| c.3 > 0) && !like_colour(col, Some(f))
    })
}

/// What is painted, in stream order: (box, its colour, or None where it is not one colour, the boxes it paints all
/// of, or None where they are not known), and for each cell of a grid over the page what is painted in it, in that
/// order.
pub struct Under {
    pub under: Vec<(Box4, Option<Rgb>, Option<Vec<Box4>>)>,
    /// the fills in under painted in a form seen through: they need not cover what is under them (shows_under)
    pub through: crate::maps::HashSet<usize>,
    pub cells: HashMap<(i64, i64), Vec<usize>>,
    pub side: f64,
}

/// The cells of the grid the box k reaches: (first column, last column, first row, last row), held to the grid -
/// what lies beyond the page's edge is in the cells at its edge. None where a side of it is no number: such a box
/// overlaps nothing.
pub fn grid_span(k: Box4, side: f64) -> Option<(i64, i64, i64, i64)> {
    if [k.0, k.1, k.2, k.3].iter().any(|v| v.is_nan()) {
        return None;
    }
    let at = |v: f64| py::min(py::max(v / side, 0.0), (UNDER_CELLS - 1) as f64) as i64;
    Some((at(py::min(k.0, k.2)), at(py::max(k.0, k.2)), at(py::min(k.1, k.3)), at(py::max(k.1, k.3))))
}

/// u is painted, over all that was painted before it: it is in the cells its boxes reach.
pub fn paint_under(u: Box4, c: Option<Rgb>, full: Option<Vec<Box4>>, under: &mut Under) {
    let ps: Vec<Box4> = full.clone().unwrap_or_else(|| vec![u]);
    under.under.push((u, c, full));
    let i = under.under.len() - 1;
    for p in ps {
        let Some(s) = grid_span(p, under.side) else { continue };
        for cx in s.0..=s.1 {
            for cy in s.2..=s.3 {
                let held = under.cells.entry((cx, cy)).or_default();
                if held.last() != Some(&i) {
                    held.push(i);
                }
            }
        }
    }
}

/// The one colour all of the box k is drawn on: the paper where nothing is painted under any of it, or the colour of
/// the last fill painted under it, where that fill is a box that holds all of k - a rectangle, or one of a path of them
/// (rectangles). None where it is drawn on more than one colour, on an image or a shading, or on a shape that need not
/// paint all of its box: a rounded field, a ring, a circle, a curve. Only what is painted before the first `before`
/// things counts, where it is given: a path is not drawn on itself. What is painted under k is sought in the cells k
/// reaches, the last painted first - what overlaps k is in one of them - and among all that is painted where k reaches
/// more than UNDER_CELLS cells: a page of 82217 paths was minutes in this, each of them sought among all painted before
/// it.
pub fn drawn_on(k: Box4, under: &Under, paper: Rgb, before: Option<usize>) -> Option<Rgb> {
    ground_under(k, under, paper, before, false)
}

/// The field all of the box k is drawn on, where what is drawn on (drawn_on) is not one colour because things painted
/// before it overlap only a part of it: the colour of the last fill painted under all of k, as drawn_on tells it, those
/// that overlap a part passed by - the band the letters of a logo are drawn on, where the box of each letter overlaps
/// the one before it.
pub fn field_under(k: Box4, under: &Under, paper: Rgb) -> Option<Rgb> {
    ground_under(k, under, paper, None, true)
}

/// drawn_on, and with through, field_under.
fn ground_under(k: Box4, under: &Under, paper: Rgb, before: Option<usize>, through: bool) -> Option<Rgb> {
    let end = match before { None => under.under.len(), Some(b) => b.min(under.under.len()) };
    let Some(s) = grid_span(k, under.side) else { return Some(paper) };
    let order: Vec<usize> = if (s.1 - s.0 + 1) * (s.3 - s.2 + 1) > UNDER_CELLS {
        (0..end).rev().collect()
    } else {
        let mut set: BTreeSet<usize> = BTreeSet::new();
        for cx in s.0..=s.1 {
            for cy in s.2..=s.3 {
                if let Some(v) = under.cells.get(&(cx, cy)) {
                    set.extend(v.iter().copied().filter(|&i| i < end));
                }
            }
        }
        set.into_iter().rev().collect()
    };
    for i in order {
        let (u, c, full) = &under.under[i];
        let ps: Vec<Box4> = full.clone().unwrap_or_else(|| vec![*u]);
        for p in ps {
            if p.0 < k.2 && k.0 < p.2 && p.1 < k.3 && k.1 < p.3 {
                let all = p.0 <= k.0 && k.2 <= p.2 && p.1 <= k.1 && k.3 <= p.3;
                if through && !all {
                    continue;
                }
                return if c.is_some() && full.as_ref().is_some_and(|f| !f.is_empty()) && all { *c } else { None };
            }
        }
    }
    Some(paper)
}

/// Whether what is drawn in the box k shows for what is painted over it later, after the first `from` things: not where
/// a fill painted later holds all of it - a rectangle, or one of a path of them, in one colour - for the page shows the
/// fill there and not what is under it: a page drawn twice, the second time a grey box over the first time's
/// underlines. None where something else painted later holds all of its box - an image, a shading, a fill seen through,
/// itself or the form it lies in, or one that need not paint all of its box: the page decides (rules_shown). Some(true)
/// where nothing painted later holds all of it: it shows where it is not covered. What holds all of k is in the cell of
/// k's first corner.
pub fn shows_under(k: Box4, under: &Under, from: usize) -> Option<bool> {
    let Some(s) = grid_span(k, under.side) else { return Some(true) };
    let mut out = Some(true);
    for &i in under.cells.get(&(s.0, s.2)).map(|v| v.as_slice()).unwrap_or(&[]) {
        if i < from {
            continue;
        }
        let (u, c, full) = &under.under[i];
        let holds = |p: &Box4| p.0 <= k.0 && k.2 <= p.2 && p.1 <= k.1 && k.3 <= p.3;
        match full {
            Some(ps) if c.is_some() && !under.through.contains(&i) && ps.iter().any(holds) => return Some(false),
            _ if holds(u) => out = None,
            _ => {}
        }
    }
    out
}

/// The parts of a thin piece that no fill painted later takes away, or the whole piece, as one that does not show, where
/// none is left. A fill takes away the part of the piece where it holds all of the thickness of the piece's box, if it is
/// a rectangle, or one of a path of them, not seen through, and in the colour that part of the piece is drawn on, where
/// the piece itself is in another colour: the page then looks as if nothing were drawn there. A white box over the middle
/// of a black line on white paper divides the line in two. A fill in another colour than the ground takes nothing away:
/// the lines of a chart go on behind its bars.
fn uncovered(piece: Piece, under: &Under, paper: Rgb) -> Vec<Piece> {
    let k = piece.k;
    let Some(s) = grid_span(k, under.side) else { return vec![piece] };
    let level = k.2 - k.0 >= k.3 - k.1;
    let part = |k: Box4, a: f64, b: f64| if level { (py::max(k.0, a), k.1, py::min(k.2, b), k.3) } else { (k.0, py::max(k.1, a), k.2, py::min(k.3, b)) };
    // the colour is asked for at eight points of the part, for the field under it may be painted cell by cell, and the
    // line may be drawn where two cells meet; none of the points is on the middle of the part, where cells often meet
    let on = |c: Rgb, p: Box4| [0.125, 0.375, 0.625, 0.875].iter().all(|a| [0.25, 0.75].iter().all(|b| {
        let (x, y) = if level { (p.0 + a * (p.2 - p.0), p.1 + b * (p.3 - p.1)) } else { (p.0 + b * (p.2 - p.0), p.1 + a * (p.3 - p.1)) };
        like_colour(Some((c.0, c.1, c.2, 255)), ground_under((x, y, x, y), under, paper, Some(piece.on), true))
    }));
    let mut over: BTreeSet<usize> = BTreeSet::new();
    for cx in s.0..=s.1 {
        for cy in s.2..=s.3 {
            over.extend(under.cells.get(&(cx, cy)).into_iter().flatten().copied().filter(|&i| i >= piece.at && !under.through.contains(&i)));
        }
    }
    // the parts left, along the piece
    let mut left = vec![if level { (k.0, k.2) } else { (k.1, k.3) }];
    let whole = left.clone();
    for i in over {
        let (_, c, full) = &under.under[i];
        let (Some(c), Some(full)) = (c, full) else { continue };
        if like_colour(piece.colour, Some(*c)) {
            continue;
        }
        for f in full {
            let (from, to, holds) = if level { (f.0, f.2, f.1 <= k.1 && k.3 <= f.3) } else { (f.1, f.3, f.0 <= k.0 && k.2 <= f.2) };
            if holds && from < to && left.iter().any(|&(a, b)| from < b && a < to) && on(*c, part(k, from, to)) {
                left = left.into_iter().flat_map(|(a, b)| if from < b && a < to { vec![(a, from), (to, b)] } else { vec![(a, b)] }).filter(|(a, b)| a < b).collect();
            }
        }
    }
    if left == whole {
        return vec![piece];
    }
    let parts: Vec<Piece> = left.into_iter().map(|(a, b)| Piece { k: part(k, a, b), inked: part(piece.inked, a, b), ..piece.clone() })
        .filter(|p| p.inked.0 <= p.inked.2 && p.inked.1 <= p.inked.3).collect();
    if parts.is_empty() { vec![Piece { seen: Some(false), ..piece }] } else { parts }
}

/// What is painted over a thin piece later says whether it shows as far as it says it (shows_under): a piece a later
/// fill covers does not show, whatever it is drawn on.
pub fn covered_later(seen: Option<bool>, over: Option<bool>) -> Option<bool> {
    match over {
        Some(false) => Some(false),
        None if seen != Some(false) => None,
        _ => seen,
    }
}

/// A rule of pieces shows where one of them shows, the page decides where one of them is not known and none
/// shows, and it shows nowhere where none does.
pub fn rule_shows(seen: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    let seen: Vec<Option<bool>> = seen.into_iter().collect();
    if seen.contains(&Some(true)) { Some(true) } else if seen.contains(&None) { None } else { Some(false) }
}

/// A thin piece of a rule as drawn_objects holds it: its box, where it was put in (raster, vector, curves, ink,
/// fills) as (list, from, to), its colour, its object's index, whether it shows, how many things were painted before it
/// (what it is drawn on), and how many when it was drawn (what is painted after it may cover it: shows_under).
#[derive(Clone, Debug)]
pub struct Piece {
    pub k: Box4,
    pub made: Vec<(usize, usize, usize)>,
    pub colour: Option<Colour4>,
    pub index: usize,
    pub seen: Option<bool>,
    pub on: usize,
    pub at: usize,
    /// drawn by a path only stroked with a segment neither level nor upright, or a curve (path_slanted)
    pub slanted: bool,
    /// what it paints: of a path only stroked its lines, half the stroke's width around them (stroke_ink). Its box k is
    /// pdfium's, and reaches further at the line's ends
    pub inked: Box4,
}

/// Two pieces of a line, each long enough to be a rule on its own, with more air between what they paint than they are
/// thick are two rules: one under »2017« over its two columns and one under »2016« over the next two, 4 pt apart and 1 pt
/// thick. pdfium's boxes of such lines reach towards each other, so that the air between the boxes is too little. Shorter
/// pieces are the dots and dashes of one line.
fn two_rules(a: &Piece, b: &Piece, horizontal: bool) -> bool {
    let along = |k: &Piece| if horizontal { (k.inked.0, k.inked.2) } else { (k.inked.1, k.inked.3) };
    let thick = |k: &Piece| if horizontal { k.inked.3 - k.inked.1 } else { k.inked.2 - k.inked.0 };
    let long = |k: &Piece| along(k).1 - along(k).0 > 4.0 * RULE_THICK;
    long(a) && long(b) && along(b).0 - along(a).1 > py::max(thick(a), thick(b))
}

/// `str(colour)` as Python writes a tuple of ints or None: a rule's colour as a key.
pub fn colour_key(c: Option<Colour4>) -> String {
    match c {
        None => "None".into(),
        Some(c) => format!("({}, {}, {}, {})", c.0, c.1, c.2, c.3),
    }
}

/// (horizontal, colour): a piece no longer than a rule is thick is a piece both ways
pub fn piece_ways(k: &Piece) -> Vec<(bool, String)> {
    let (w, h) = (k.k.2 - k.k.0, k.k.3 - k.k.1);
    [true, false].into_iter().filter(|&horizontal| py::max(w, h) <= RULE_THICK || (w > h) == horizontal)
        .map(|horizontal| (horizontal, colour_key(k.colour))).collect()
}

pub fn across_piece(k: &Piece, horizontal: bool) -> (f64, f64) {
    if horizontal { (k.k.1, k.k.3) } else { (k.k.0, k.k.2) }
}

pub fn along_piece(k: &Piece, horizontal: bool) -> (f64, f64) {
    if horizontal { (k.k.0, k.k.2) } else { (k.k.1, k.k.3) }
}

pub fn piece_middle(k: &Piece, horizontal: bool) -> f64 {
    let (a, b) = across_piece(k, horizontal);
    py::sum([a, b]) / 2.0
}

pub fn piece_thick(k: &Piece, horizontal: bool) -> f64 {
    let (a, b) = across_piece(k, horizontal);
    b - a
}

/// A rule's measures as drawn_objects keeps them: its thickness, its colour as a key, whether it shows, the objects
/// that draw it, and its colour.
pub type Width = (f64, String, Option<bool>, BTreeSet<usize>, Option<Colour4>);

/// `bisect.bisect_left(line, (x,))` on (line, index) pairs sorted: the first whose line is not below x.
fn bisect_line(line: &[(f64, usize)], x: f64) -> usize {
    let (mut lo, mut hi) = (0, line.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        // (a, i) < (x,): a < x, or a == x and the shorter tuple is less - (x,) < (x, i)
        if line[mid].0 < x { lo = mid + 1 } else { hi = mid }
    }
    lo
}

/// The rules across the other way that the end touches - it stands on the rule's ink, within the line's own
/// thickness - and that reach over it.
#[allow(clippy::too_many_arguments)]
pub fn rule_meets(horizontal: bool, at: f64, end: f64, thick: f64, v: &[Rule], width: &HashMap<bool, Vec<Width>>,
                  by_line: &HashMap<bool, Vec<(f64, usize)>>, h: &[Rule], thickest: &HashMap<bool, f64>) -> Vec<f64> {
    let (rules, widths, line) = if horizontal { (v, &width[&false], &by_line[&false]) } else { (h, &width[&true], &by_line[&true]) };
    // a point more, so no rounding leaves one out
    let reach = thick + thickest[&!horizontal] / 2.0 + 1.0;
    let mut out: Vec<f64> = vec![];
    for k in bisect_line(line, end - reach)..line.len() {
        let (y, i) = line[k];
        if y > end + reach {
            break;
        }
        let ((y, a, b), w) = (rules[i], widths[i].0);
        if (y - end).abs() <= thick + w / 2.0 && a - thick <= at && at <= b + thick {
            let r = py::round_to(y, 1);
            if !out.contains(&r) {
                out.push(r);
            }
        }
    }
    out
}

/// Which images of the file paint all of their box, as their own dictionaries say (paints_all), the file read by
/// lopdf once, when it is first asked.
#[derive(Default)]
struct OwnMasks {
    pdf: Option<Option<lopdf::Document>>,
    known: HashMap<String, bool>,
}

impl OwnMasks {
    /// The image with the SHA-256 sha paints all of its box: its dictionary gives it no mask of its own - no soft mask,
    /// no mask, it is no stencil - and its data is no JPEG 2000, which can hold its own transparency. pdfium does not
    /// tell it: the photograph with its soft mask over the whole slide, the heading's small image under it. An image
    /// lopdf does not find - in a file it does not read, or in a page's content - is not known to: nothing is promised
    /// on missing evidence.
    fn paints_all(&mut self, page: &Page, sha: &str) -> bool {
        if let Some(&v) = self.known.get(sha) {
            return v;
        }
        let pdf = self.pdf.get_or_insert_with(|| lopdf::Document::load_mem(page.doc.data()).ok());
        let v = pdf.as_ref().is_some_and(|pdf| crate::file::image_stream(pdf, sha).is_some_and(|s| {
            let d = &s.dict;
            let value = |key: &[u8]| d.get(key).ok().map(|o| match o {
                lopdf::Object::Reference(id) => pdf.get_object(*id).ok(),
                _ => Some(o),
            });
            // a filter or a stencil the file names by reference to an object lopdf does not find is not known
            let jpx = match value(b"Filter") {
                None => false,
                Some(Some(lopdf::Object::Name(n))) => n == b"JPXDecode",
                Some(Some(lopdf::Object::Array(a))) => a.iter().any(|f| !matches!(f, lopdf::Object::Name(n) if n != b"JPXDecode")),
                Some(_) => true,
            };
            let stencil = !matches!(value(b"ImageMask"), None | Some(Some(lopdf::Object::Boolean(false))));
            !jpx && !stencil && d.get(b"SMask").is_err() && d.get(b"Mask").is_err()
        }));
        self.known.insert(sha.to_string(), v);
        v
    }
}

/// The ways an image is hidden that paints nothing as it is drawn (None where it paints something): every pixel is
/// transparent - its alpha channel, its soft mask or its stencil applied - or in the colour of the ground it is drawn
/// on (ground: the one colour all of its box is drawn on, drawn_on, or None where it is not known), as text in the
/// background's colour is hidden (hidden_glyphs). Every page of one report has a transparent one over the whole page,
/// under the text, and every page of another a white one of two pixels on the white paper at its edge - but the white
/// hand on the red field is seen, and so is the white heart whose middle is on the paper and whose top is on the green
/// band at the head of the page. Every pixel clear is invisible; some in the ground's colour, samecolour.
pub fn paints_nothing(page: &Page, obj: &PageObject, ground: Option<Rgb>) -> Option<crate::hidden::Ways> {
    let bm = unsafe { R::FPDFImageObj_GetRenderedBitmap(page.doc.raw, page.raw, obj.raw) };
    if bm.is_null() {
        return None;
    }
    struct Bm(R::FPDF_BITMAP);
    impl Drop for Bm {
        fn drop(&mut self) {
            unsafe { R::FPDFBitmap_Destroy(self.0) }
        }
    }
    let bm = Bm(bm);
    let fmt = unsafe { R::FPDFBitmap_GetFormat(bm.0) };
    let n: usize = match fmt {
        R::FPDFBitmap_BGR => 3,
        R::FPDFBitmap_BGRx | R::FPDFBitmap_BGRA => 4,
        _ => return None,
    };
    // a pixel in the ground's colour seen: the image is in its colour, not wholly clear
    let mut seen = false;
    let (w, h, st) = unsafe { (R::FPDFBitmap_GetWidth(bm.0) as usize, R::FPDFBitmap_GetHeight(bm.0) as usize, R::FPDFBitmap_GetStride(bm.0) as usize) };
    let buf = unsafe { std::slice::from_raw_parts(R::FPDFBitmap_GetBuffer(bm.0) as *const u8, st * h) };
    // a pixel in the ground's colour, as pdfium writes it
    let blank: Option<Vec<u8>> = ground.map(|g| {
        let mut v = vec![g.2 as u8, g.1 as u8, g.0 as u8];
        v.extend(std::iter::repeat_n(0xffu8, n - 3));
        v
    });
    for y in 0..h {
        let row = &buf[y * st..(y * st + n * w).min(buf.len())];
        if fmt == R::FPDFBitmap_BGRA && row.iter().skip(3).step_by(4).filter(|&&a| a == 0).count() == w {
            continue;
        }
        if blank.as_ref().is_some_and(|b| row.len() == b.len() * w && row.chunks(b.len()).all(|c| c == b.as_slice())) {
            seen = true;
            continue;
        }
        for x in (0..n * w).step_by(n) {
            let clear = fmt == R::FPDFBitmap_BGRA && row[x + 3] == 0;
            let grounded = ground.is_some_and(|g| {
                let g = [g.0 as i32, g.1 as i32, g.2 as i32];
                (0..3).all(|i| (row[x + i] as i32 - g[2 - i]).abs() <= COLOUR_TOL)
            });
            if !(clear || grounded) {
                return None;
            }
            seen |= !clear;
        }
    }
    // every pixel clear where pdfium can read the image: one it cannot decode it paints clear too, and other readers
    // may show it - a JPEG in a colour space pdfium refuses: nothing is promised on missing evidence
    if !seen {
        let read = unsafe { R::FPDFImageObj_GetBitmap(obj.raw) };
        if read.is_null() {
            return None;
        }
        unsafe { R::FPDFBitmap_Destroy(read) };
    }
    Some(if seen { crate::hidden::SAMECOLOUR } else { crate::hidden::INVISIBLE })
}

/// The box k is a thin piece of a fill drawn in pieces: thinner than a rule (RULE_THICK) and between two fills
/// (fills: the boxes thicker than a rule in its own colour), each meeting it along all of its length - a row
/// filled across a table, drawn cell by cell with a sliver in the cell's colour between two cells. It is a piece of
/// the fill they make, and no rule (drawn_objects), as the pieces of a row filled in one colour are one fill and no
/// bar (row_fills, charts_of).
pub fn sliver(k: Box4, fills: &[Box4]) -> bool {
    let (l, b, r, t) = k;
    let w = py::min(r - l, t - b);
    if w > RULE_THICK {
        return false;
    }
    let tol = w / 2.0;
    if r - l < t - b {
        return fills.iter().any(|u| (u.2 - l).abs() <= tol && u.1 <= b + tol && u.3 >= t - tol)
            && fills.iter().any(|u| (u.0 - r).abs() <= tol && u.1 <= b + tol && u.3 >= t - tol);
    }
    fills.iter().any(|u| (u.3 - b).abs() <= tol && u.0 <= l + tol && u.2 >= r - tol)
        && fills.iter().any(|u| (u.1 - t).abs() <= tol && u.0 <= l + tol && u.2 >= r - tol)
}

/// What drawn_objects finds on the page.
pub struct Drawn {
    /// the lines drawn in rules with little air between them (two_rules): (horizontal, the line from the first rule to the
    /// last, its rules, its thickness, whether it shows and its objects)
    pub parted: Vec<(bool, Rule, Vec<Rule>, f64, Seen)>,
    pub h: Vec<Rule>,
    pub v: Vec<Rule>,
    pub raster: Vec<Box4>,
    /// every image drawn as raster takes it, its box as drawn and the SHA-256 of its data as the file stores it
    /// (PageObject::image_sha256), in the order the page draws them
    pub sha256: Vec<(Box4, String)>,
    /// the images the page does not show, each its box, its SHA-256 and the ways it is hidden
    pub hidden_images: Vec<(Box4, String, crate::hidden::Ways)>,
    pub vector: Vec<Box4>,
    pub curves: Vec<Curve>,
    /// the paths in the paper's colour drawn on a field of another (path_shows)
    pub reversed: Vec<Box4>,
    /// the fields cut into a shape, each group with the shape that cuts them as one box (Drawing.shaped)
    pub shaped: Vec<Box4>,
    pub ink: Vec<Box4>,
    pub fills: Vec<FillBox>,
    pub hw: Vec<f64>,
    pub vw: Vec<f64>,
    pub seen: IndexMap<(bool, RuleKey), Seen>,
    pub grounds: Vec<GroundBox>,
    /// the runs of thin pieces too short to be a rule on their own, each its box and its colour: the strokes of a
    /// line drawn in pieces (Drawing.strokes)
    pub strokes: Vec<(Box4, Option<Colour4>)>,
    /// the straight lines stroked thicker than a rule's box allows that are no rule (lined), each its box, its pen, its
    /// object and whether it shows: they may decorate text (Drawing.lines)
    pub lines: Vec<(Box4, Option<Colour4>, usize, Option<bool>)>,
}

/// A rule as the key of a dict: its three numbers, equal where they are equal.
pub type RuleKey = (crate::records::F, crate::records::F, crate::records::F);

pub fn rule_key(r: Rule) -> RuleKey {
    use crate::records::F;
    (F(r.0), F(r.1), F(r.2))
}

/// Everything drawn on the page, in page coordinates: rules, raster boxes, vector boxes. Rules (structure, not
/// graphics): thin, long objects. Word, LibreOffice and Google Docs draw every cell border as its own thin filled
/// rectangle, LaTeX as a stroked line, and dvips-made PDFs (RoBERTa) as 1-pixel images scaled to a line - so thin
/// images count as rules too. Horizontal rules as (y, x0, x1), vertical as (x, y0, y1); a box (both dimensions large)
/// is not a rule. Objects inside form XObjects (charts, embedded figures) have their bounds in the form's own
/// coordinate system and are mapped to the page through the chain of form matrices - untransformed, a chart's gridlines
/// land on the page's prose. Raster = image objects that are not rules; vector = paths and shadings that are not rules
/// and paint something on the paper; ink = what they paint, counted for the visual share: a stroke-only path paints its
/// segments, not its bounding box (ink_of). The paper is white unless the page opens with a fill covering the whole
/// page (a page colour, a slide background): then that fill's colour is the paper, the fill itself is not a mark, and a
/// mark is anything painted in another colour (62 of 580 pages open with such a fill, 38 of them coloured, all drawn
/// before anything visible). A fill or shading covering the whole page is ground wherever it comes in the stream - a
/// slide's theme colour behind a white page fill, a translucent tint over a full-page photo (20 % teal over the picture
/// put a page that IS its picture at vector 1.0) - and only the opening one names the paper's colour; a mark is smaller
/// than the page. The page is open until something VISIBLE is drawn: white paths on white paper before the cover's teal
/// fill settle nothing (the logo first in the stream). A path with neither fill nor stroke is a clip, a fill in the
/// paper's colour without a stroke is background, and one in the colour of the box painted under all of it (drawn_on)
/// changes nothing on the page: none is a mark (an invisible full-page rectangle put 26 pages of one document at visual
/// 100 %; a strip in the cell's own grey at the foot of every grey cell made two tables figures). A colour pdfium
/// cannot read counts as visible: nothing is promised on missing evidence. Grounds: what text can stand on, in the
/// order it is painted (ground_of).
pub fn drawn_objects(page: &Page) -> Drawn {
    let (mut h, mut v): (Vec<Rule>, Vec<Rule>) = (vec![], vec![]);
    let (mut raster, mut vector, mut curves, mut ink, mut fills): (Vec<Box4>, Vec<Box4>, Vec<Curve>, Vec<Box4>, Vec<FillBox>) =
        (vec![], vec![], vec![], vec![], vec![]);
    let mut reversed: Vec<Box4> = vec![];
    let mut shaped: Vec<Box4> = vec![];
    let mut sha256: Vec<(Box4, String)> = vec![];
    // each image the page shows as it is drawn, before its clips: its box and its SHA-256
    let mut shown_drawn: Vec<(Box4, String)> = vec![];
    // the images the page does not show, each its place in the stream, its box, its SHA-256 and the ways it is hidden
    let mut hidden_images: Vec<(usize, Box4, String, crate::hidden::Ways, Box4)> = vec![];
    // what paints over what is drawn before it, each its place in the stream and the ground it is (ground_of): a fill
    // in one colour seen through by nothing, and an image seen through by nothing with its SHA-256, which paints all
    // of its box only where it has no mask of its own (paints_all); and each image, its place, its box, its SHA-256
    // and where it paints (its clips)
    let mut covers: Vec<(usize, GroundBox, Option<String>)> = vec![];
    let mut images_drawn: Vec<(usize, Box4, String, Shape, Box4)> = vec![];
    // the page as it is shown (its bounding box): what lies beyond it is not seen
    let on_page = { let k = crate::page::shown(page); (k.0 as f64, k.1 as f64, k.2 as f64, k.3 as f64) };
    let mut pieces: Vec<Piece> = vec![];
    let mut lined: Vec<(Box4, Vec<(usize, usize, usize)>, Option<Colour4>, usize, Option<bool>, usize)> = vec![];
    // the lines of each path of upright lines alone
    let mut combs: Vec<Vec<Piece>> = vec![];
    let mut grounds: Vec<GroundBox> = vec![];
    let mut rd = Reads::default();
    let (mut w_, mut hp) = page.size();
    let mut paper: Rgb = (255, 255, 255);
    let mut opening = true;
    // pdfium's measures are the page's as shown; the drawing is in the file's
    if page.rotation() == 90 || page.rotation() == 270 {
        (w_, hp) = (hp, w_);
    }
    let side = { let s = py::max(w_, hp) / UNDER_CELLS as f64; if s != 0.0 { s } else { 1.0 } };
    let mut under = Under { under: vec![], through: Default::default(), cells: HashMap::default(), side };
    // the forms (None: the page) in which text has been added to the clipping path (render modes 4 to 7): what they
    // draw after it may paint only inside its letters, and pdfium does not tell its clip - the layers of a figure, each
    // image drawn over the whole of it and clipped to its own labels, »λ«, »(a)«, »(b)«. It covers nothing: nothing is
    // promised on missing evidence
    let mut text_clipped: crate::maps::HashSet<Option<usize>> = Default::default();
    for (index, obj) in page.objects(4).iter().enumerate() {
        let kind = obj.kind;
        if kind == R::FPDF_PAGEOBJ_TEXT && (4..=7).contains(&(unsafe { R::FPDFTextObj_GetTextRenderMode(obj.raw) } as i64)) {
            text_clipped.insert(obj.container.as_ref().map(|c| c.raw as usize));
        }
        if kind != R::FPDF_PAGEOBJ_PATH && kind != R::FPDF_PAGEOBJ_IMAGE && kind != R::FPDF_PAGEOBJ_SHADING {
            continue;
        }
        unsafe {
            let [a, b, c, d] = &mut rd.fl;
            R::FPDFPageObj_GetBounds(obj.raw, a, b, c, d);
        }
        let chain = form_matrices(obj);
        // innermost form first, then its container
        let (l, b, r, t) = carried_box((rd.fl[0] as f64, rd.fl[1] as f64, rd.fl[2] as f64, rd.fl[3] as f64), &chain);
        let whole = r - l >= 0.98 * w_ && t - b >= 0.98 * hp && l <= 0.02 * w_ && b <= 0.02 * hp;
        // what is drawn is what shows: the box is cut by the object's clipping paths and those of the forms it lies
        // in - an icon's path that reaches 230 pt up over the page's text, clipped at the figure's edge. What covers
        // the page is ground as it is placed: a picture bled over the page and clipped to its lower part stays the
        // page's background
        let clips = if !whole { clips_of(obj) } else { vec![] };
        let shows = clip_box(&clips);
        let drawn_box = (l, b, r, t);
        let (l, b, r, t) = cut_box((l, b, r, t), shows);
        // an image the page does not show is hidden, as text is, and stands where it stands: clipped away, wholly off
        // the page, painting nothing
        let off = |k: Box4| !(k.2 > on_page.0 && k.0 < on_page.2 && k.3 > on_page.1 && k.1 < on_page.3);
        // an image its clip leaves no area of - no width or no height - shows nothing: the newspaper's photograph drawn
        // again clipped to a line
        let cut = r < l || t < b || kind == R::FPDF_PAGEOBJ_IMAGE && (r <= l || t <= b);
        if kind == R::FPDF_PAGEOBJ_IMAGE && (cut || off((l, b, r, t))) {
            // clipped away, and off the page as well where it is drawn there; or what its clip leaves of it off the
            // page, its part on the page clipped away where it has one
            let mut ways = crate::hidden::Ways::default();
            if cut {
                ways |= crate::hidden::CLIPPED;
                if off(drawn_box) {
                    ways |= crate::hidden::OFFPAGE;
                }
            } else {
                ways |= crate::hidden::OFFPAGE;
                if !off(drawn_box) {
                    ways |= crate::hidden::CLIPPED;
                }
            }
            hidden_images.push((index, if cut { drawn_box } else { (l, b, r, t) }, obj.image_sha256(), ways, drawn_box));
            continue;
        }
        if cut {
            continue; // clipped away: nothing shows
        }
        // it paints nothing: nothing shows
        if kind == R::FPDF_PAGEOBJ_IMAGE {
            if let Some(ways) = paints_nothing(page, obj, drawn_on((l, b, r, t), &under, paper, None)) {
                hidden_images.push((index, (l, b, r, t), obj.image_sha256(), ways, drawn_box));
                continue;
            }
        }
        let beneath = drawn_on((l, b, r, t), &under, paper, None);
        // what a path is seen on: the field under all of it where what is under it is not one colour (field_under)
        let field = if kind == R::FPDF_PAGEOBJ_PATH { beneath.or_else(|| field_under((l, b, r, t), &under, paper)) } else { beneath };
        let painted = under.under.len();
        if kind == R::FPDF_PAGEOBJ_PATH {
            rd.draw_mode(obj);
            let col = if rd.fill != 0 { colour_of(obj.raw, R::FPDFPageObj_GetFillColor) } else { None };
            if col.is_some_and(|c| c.3 == 255) && unsafe { R::FPDFPageObj_HasTransparency(obj.raw) } == 0 {
                let c = col.unwrap();
                let mut full = path_rectangles(obj, &chain, &mut rd, true);
                if let Some(f) = full.take().filter(|f| !f.is_empty()) {
                    let kept: Vec<Box4> = f.into_iter().map(|k| cut_box(k, shows)).filter(|k| k.2 >= k.0 && k.3 >= k.1).collect();
                    full = if kept.is_empty() { None } else { Some(kept) };
                }
                paint_under((l, b, r, t), Some((c.0, c.1, c.2)), full, &mut under);
                // in a form seen through - or one that is only a group, which pdfium does not tell apart - it may not
                // cover what is under it: a grey field over the whole page in a form drawn through a soft mask, a
                // title's shadow, paints the shadow only
                if std::iter::successors(obj.container.clone(), |o| o.container.clone()).any(|o| unsafe { R::FPDFPageObj_HasTransparency(o.raw) } != 0) {
                    under.through.insert(under.under.len() - 1);
                }
            } else if rd.fill != 0 {
                paint_under((l, b, r, t), None, None, &mut under);
            }
        } else {
            paint_under((l, b, r, t), None, None, &mut under);
        }
        let ground = ground_of(obj, &chain, (l, b, r, t), shows, &clips, &mut rd);
        // what covers the page is read without its clips (clips above): as a cover it counts only where it has none
        let text_clip = std::iter::successors(obj.container.clone(), |o| o.container.clone()).map(|c| Some(c.raw as usize))
            .chain([None]).any(|k| text_clipped.contains(&k)) || whole && !clips_of(obj).is_empty();
        // as a cover, a clipping path shows inside it by the even-odd rule: pdfium does not tell the rule it was set
        // by, and what is inside by the even-odd rule is inside by the nonzero one too - the fills of a floor plan
        // clipped to its rooms, the fire extinguisher's sign in a hole of the clip. The clips are the last of a
        // ground's shape
        let cover = |g: &GroundBox| -> GroundBox {
            let mut g = g.clone();
            let own = g.5.len().saturating_sub(clips.len());
            for c in g.5.iter_mut().skip(own) {
                c.1 = true;
            }
            g
        };
        if !text_clip {
            covers.extend(ground.iter().filter(|g| matches!(g.4, Ground::Col(_))).map(|g| (index, cover(g), None)));
        }
        let image_sha = if kind == R::FPDF_PAGEOBJ_IMAGE { Some(obj.image_sha256()) } else { None };
        let mut image_shape: Shape = vec![];
        if let Some(sha) = &image_sha {
            if !text_clip && std::iter::successors(Some(obj.clone()), |o| o.container.clone()).all(|o| unsafe { R::FPDFPageObj_HasTransparency(o.raw) } == 0) {
                covers.extend(ground.iter().map(|g| (index, cover(g), Some(sha.clone()))));
            }
            image_shape = ground.first().map(|g| g.5.clone()).unwrap_or_default();
        }
        grounds.extend(ground);
        if whole && kind == R::FPDF_PAGEOBJ_SHADING {
            continue; // ground, not a mark
        }
        if whole && kind == R::FPDF_PAGEOBJ_PATH {
            rd.draw_mode(obj);
            if rd.fill != 0 {
                // a fill covering the page is ground, wherever it comes
                let col = colour_of(obj.raw, R::FPDFPageObj_GetFillColor);
                if opening && col.is_some_and(|c| c.3 > 0) {
                    let c = col.unwrap();
                    paper = (c.0, c.1, c.2); // the first one names the page colour
                }
                continue;
            }
        }
        // something visible drawn: the paper is settled
        if kind != R::FPDF_PAGEOBJ_PATH || path_paints(obj, beneath, &mut rd, paper) {
            opening = false;
        }
        if kind == R::FPDF_PAGEOBJ_PATH {
            rd.draw_mode(obj);
        }
        let mut parts = if kind == R::FPDF_PAGEOBJ_PATH && rd.fill != 0 { path_rectangles(obj, &chain, &mut rd, false) } else { None };
        if let Some(p) = parts.take().filter(|p| !p.is_empty()) {
            let kept: Vec<Box4> = p.into_iter().map(|k| cut_box(k, shows)).filter(|k| k.2 >= k.0 && k.3 >= k.1).collect();
            parts = if kept.is_empty() { None } else { Some(kept) };
        }
        // rules are taken whatever their colour: a white border over a shaded cell is visible, and the veto layer is not touched here.
        // A thin object is a piece of a rule; a long one is a rule on its own, a short one is a mark as well, until the pieces are
        // joined below. A path of rectangles is each of them, as if drawn alone
        let boxes: Vec<Box4> = parts.clone().unwrap_or_else(|| vec![(l, b, r, t)]);
        // a line only stroked is its segments; a fill's outline may climb at its round ends and the fill lie level
        let slanted = kind == R::FPDF_PAGEOBJ_PATH && { rd.draw_mode(obj); rd.fill == 0 } && path_slanted(obj, &mut rd);
        // a shape in the paper's colour paints nothing of its own over the fields drawn before it: it cuts them, and
        // where its edge is slanted, what shows of them is a shape of its own - the white triangle over the five bands
        // of a pyramid diagram leaves them as the layers of a pyramid. The shape and the fields it cuts are one drawing
        // (shaped). A field it lies wholly in, or that lies wholly in it, is not cut; and a shape that cuts one field
        // only is the corner of a tab or a ribbon, the white notch at the end of a band: a drawing is laid across
        // several. A shape in a colour of its own paints on the fields: the slanted bands over a blue ground are a
        // page's decoration, not its drawing
        if kind == R::FPDF_PAGEOBJ_PATH && parts.is_none() && { rd.draw_mode(obj); rd.fill != 0 }
            && colour_of(obj.raw, R::FPDFPageObj_GetFillColor).is_some_and(|c| c.3 > 0 && like_colour(Some(c), Some(paper)))
            && straight_slanted(obj, &mut rd)
        {
            let k = (l, b, r, t);
            let holds = |o: &Box4, i: &Box4| o.0 <= i.0 && i.2 <= o.2 && o.1 <= i.1 && i.3 <= o.3;
            let cut: Vec<Box4> = fills.iter().map(|f| (f.0, f.1, f.2, f.3))
                .filter(|f| f.0 < k.2 && k.0 < f.2 && f.1 < k.3 && k.1 < f.3 && !holds(f, &k) && !holds(&k, f)).collect();
            if cut.len() as f64 >= crate::hidden::WIDE {
                shaped.push(cut.iter().fold(k, |u, f| (u.0.min(f.0), u.1.min(f.1), u.2.max(f.2), u.3.max(f.3))));
            }
        }
        for (l, b, r, t) in boxes {
            let thin = kind != R::FPDF_PAGEOBJ_SHADING && py::min(r - l, t - b) <= RULE_THICK;
            // a straight line that is only stroked is as thick as its stroke: pdfium's box reaches a whole stroke width
            // beyond the line on each side. One stroked thicker than a rule's box allows, but no thicker than a rule,
            // is held as a line until the rules are known (lined). A segment drawn within what another paints adds
            // nothing to it: a line drawn to its end and back is one line
            let mut line = None;
            if !thin && kind == R::FPDF_PAGEOBJ_PATH && rd.stroke != 0 && rd.fill == 0 {
                let all: Vec<Box4> = stroke_ink(obj, &chain, &mut rd).into_iter().map(|k| cut_box(k, shows))
                    .filter(|k| k.2 >= k.0 && k.3 >= k.1).collect();
                let within = |k: &Box4, o: &Box4| o.0 <= k.0 && k.2 <= o.2 && o.1 <= k.1 && k.3 <= o.3;
                let ks: Vec<Box4> = all.iter().enumerate().filter(|(i, k)| {
                    !all.iter().enumerate().any(|(j, o)| j != *i && within(k, o) && (!within(o, k) || j < *i))
                }).map(|(_, k)| *k).collect();
                if ks.len() == 1 && py::min(ks[0].2 - ks[0].0, ks[0].3 - ks[0].1) <= RULE_THICK {
                    line = Some(ks[0]);
                }
                // a path of several level or upright lines, each a subpath of its own, paints what each of them drawn
                // alone paints: a program strokes all the rules of a page's tables as one path. Each line is a piece
                // of a rule - and the path stays the drawing it is, whose extent a figure is found by. Lines joined at
                // their ends are an outline, the counties of a map, and lines closer than a rule is thick are a
                // hatching (hatched), the stripes of a flag. Upright lines alone wait for the level ones (combs); several
                // in one place are an error bar
                if ks.len() > 1 && ks.iter().all(|k| py::min(k.2 - k.0, k.3 - k.1) <= RULE_THICK) && encloses_nothing(obj, &mut rd) && !hatched(&ks) {
                    let pen = colour_of(obj.raw, R::FPDFPageObj_GetStrokeColor);
                    let lines: Vec<Piece> = ks.iter().map(|&k| Piece {
                        k, made: vec![], colour: pen, index, seen: seen_on(pen, drawn_on(k, &under, paper, Some(painted))), on: painted, at: under.under.len(), slanted: false, inked: k
                    }).collect();
                    // a line no longer than a rule is thick is a dot: the cap of an error bar
                    let long: Vec<&Box4> = ks.iter().filter(|k| py::max(k.2 - k.0, k.3 - k.1) > RULE_THICK).collect();
                    if long.iter().any(|k| k.2 - k.0 > k.3 - k.1) {
                        pieces.extend(lines);
                    } else if long.iter().any(|k| (k.0 - long[0].0).abs() > RULE_THICK) {
                        combs.push(lines);
                    }
                }
            }
            let ink_colour = if thin && kind == R::FPDF_PAGEOBJ_PATH {
                rd.draw_mode(obj);
                colour_of(obj.raw, if rd.fill != 0 { R::FPDFPageObj_GetFillColor } else { R::FPDFPageObj_GetStrokeColor })
            } else {
                None
            };
            // an image paints itself
            let seen = if thin && kind == R::FPDF_PAGEOBJ_PATH {
                seen_on(ink_colour, if parts.is_some() { drawn_on((l, b, r, t), &under, paper, Some(painted)) } else { beneath })
            } else {
                Some(true)
            };
            if thin && py::max(r - l, t - b) > 4.0 * RULE_THICK {
                let strokes = if kind == R::FPDF_PAGEOBJ_PATH && rd.fill == 0 { stroke_ink(obj, &chain, &mut rd) } else { vec![] };
                let inked = strokes.into_iter().map(|k| cut_box(k, shows)).filter(|k| k.2 >= k.0 && k.3 >= k.1)
                    .reduce(|u, k| (py::min(u.0, k.0), py::min(u.1, k.1), py::max(u.2, k.2), py::max(u.3, k.3)));
                pieces.push(Piece { k: (l, b, r, t), made: vec![], colour: ink_colour, index, seen, on: painted, at: under.under.len(), slanted, inked: inked.unwrap_or((l, b, r, t)) });
                continue;
            }
            let before = [raster.len(), vector.len(), curves.len(), ink.len(), fills.len()];
            if kind == R::FPDF_PAGEOBJ_IMAGE {
                raster.push((l, b, r, t));
                let sha = image_sha.clone().unwrap_or_default();
                sha256.push(((l, b, r, t), sha.clone()));
                shown_drawn.push((drawn_box, sha.clone()));
                images_drawn.push((index, (l, b, r, t), sha, image_shape.clone(), drawn_box));
            } else if kind == R::FPDF_PAGEOBJ_SHADING || path_paints(obj, beneath, &mut rd, paper) {
                // a clip or a fill in its ground's colour is no mark
                vector.push((l, b, r, t));
                // paints() read the draw mode: stroke only
                let stroked = kind == R::FPDF_PAGEOBJ_PATH && rd.fill == 0;
                if stroked {
                    ink.extend(stroke_ink(obj, &chain, &mut rd).into_iter().map(|k| cut_box(k, shows)).filter(|k| k.2 >= k.0 && k.3 >= k.1));
                } else {
                    ink.push((l, b, r, t));
                }
                if kind == R::FPDF_PAGEOBJ_PATH && parts.is_none() && !is_frame(obj, &mut rd) {
                    // a drawing, not a box (doc_figures); open and slanted: a line, not a field or a grid
                    let open = stroked && !path_closed(obj, &mut rd) && path_slanted(obj, &mut rd);
                    let colour = if stroked || unsafe { R::FPDFPageObj_HasTransparency(obj.raw) } != 0 { None } else {
                        colour_of(obj.raw, R::FPDFPageObj_GetFillColor).filter(|c| c.3 == 255).map(|c| (c.0, c.1, c.2))
                    };
                    let piece = slice(obj, &mut rd);
                    curves.push((l, b, r, t, open, colour, piece));
                } else if kind == R::FPDF_PAGEOBJ_SHADING || rd.fill != 0 {
                    // a box painted full, with its colour: the fill the style layer reads under a word
                    let col = if kind == R::FPDF_PAGEOBJ_PATH { colour_of(obj.raw, R::FPDFPageObj_GetFillColor) } else { None };
                    fills.push((l, b, r, t, match col { Some(c) => Ground::Col((c.0, c.1, c.2)), None => Ground::Mixed }));
                }
            } else if kind == R::FPDF_PAGEOBJ_PATH && !thin && r > on_page.0 && l < on_page.2 && t > on_page.1 && b < on_page.3 && parts.is_none()
                && path_shows(obj, field, &mut rd) && !is_frame(obj, &mut rd) {
                // in the paper's colour on a field of another, on the page: a drawing to be seen (drawings_of), no
                // fill, frame or ink the text is read by - not the white beside the page's edge, in the bleed of the
                // spread it is cut from; a thin one is a piece of a rule, which is taken whatever its colour
                reversed.push((l, b, r, t));
            }
            let after = [raster.len(), vector.len(), curves.len(), ink.len(), fills.len()];
            let made: Vec<(usize, usize, usize)> = (0..5).map(|j| (j, before[j], after[j])).collect();
            if thin {
                pieces.push(Piece { k: (l, b, r, t), made: made.clone(), colour: ink_colour, index, seen, on: painted, at: under.under.len(), slanted, inked: (l, b, r, t) });
            }
            if let Some(line) = line {
                let pen = colour_of(obj.raw, R::FPDFPageObj_GetStrokeColor);
                lined.push((line, made, pen, index, seen_on(pen, beneath), under.under.len()));
            }
        }
    }
    // a path of upright lines alone draws a table's columns where one of them meets a level line, or a line of another
    // such path that does - a program draws the columns' lines anew in each row, end to end; where none does, they are
    // the marks between the groups on a chart's axis, »Real | Inflation | Reaction«
    let meet = |r: &Box4, k: &Box4| r.0 - RULE_THICK <= k.2 && k.0 <= r.2 + RULE_THICK && r.1 - RULE_THICK <= k.3 && k.1 <= r.3 + RULE_THICK;
    let mut known: Vec<Box4> = if combs.is_empty() { vec![] } else {
        pieces.iter().map(|p| p.k).chain(lined.iter().map(|l| l.0)).filter(|k| k.2 - k.0 > k.3 - k.1).collect()
    };
    // or where one of them stands with both its ends on level edges of drawn boxes wider than the path itself, the frame
    // around a form's columns and the box of its heads; the marks on a chart's axis stand in no such box
    let boxes: Vec<Box4> = if combs.is_empty() { vec![] } else { fills.iter().map(|f| (f.0, f.1, f.2, f.3)).chain(vector.iter().map(|f| (f.0, f.1, f.2, f.3))).collect() };
    let (framed, left): (Vec<_>, Vec<_>) = combs.into_iter().partition(|c| {
        let (x0, x1) = (py::min_of(c.iter().map(|p| p.k.0)), py::max_of(c.iter().map(|p| p.k.2)));
        let on = |y: f64| boxes.iter().any(|f| f.0 < x0 - RULE_THICK && f.2 > x1 + RULE_THICK && ((f.1 - y).abs() <= RULE_THICK || (f.3 - y).abs() <= RULE_THICK));
        c.iter().any(|p| on(p.k.1) && on(p.k.3))
    });
    combs = left;
    known.extend(framed.iter().flatten().map(|p| p.k));
    pieces.extend(framed.into_iter().flatten());
    while !known.is_empty() {
        let (found, left): (Vec<_>, Vec<_>) = combs.into_iter().partition(|c| c.iter().any(|p| known.iter().any(|r| meet(r, &p.k))));
        combs = left;
        known = found.iter().flatten().map(|p| p.k).collect();
        pieces.extend(found.into_iter().flatten());
    }
    // what is painted later may cover a part of a piece (uncovered), or all of a piece or a line (shows_under)
    pieces = pieces.into_iter().flat_map(|k| uncovered(k, &under, paper)).collect();
    for k in pieces.iter_mut() {
        k.seen = covered_later(k.seen, shows_under(k.k, &under, k.at));
    }
    for l in lined.iter_mut() {
        l.4 = covered_later(l.4, shows_under(l.0, &under, l.5));
    }
    // a thin piece between two fills of its own colour is a piece of the fill they make, no rule (sliver): it is one
    // of the fills, where it shows
    let mut painted: HashMap<Rgb, Vec<Box4>> = HashMap::default(); // colour -> the fills painted in it, boxes thicker than a rule
    for (u, c, _) in &under.under {
        if let Some(c) = c {
            if py::min(u.2 - u.0, u.3 - u.1) > RULE_THICK {
                painted.entry(*c).or_default().push(*u);
            }
        }
    }
    let mut kept = vec![];
    for k in pieces {
        let Some(c) = k.colour else { kept.push(k); continue };
        let rgb = (c.0, c.1, c.2);
        if !sliver(k.k, painted.get(&rgb).map(|v| v.as_slice()).unwrap_or(&[])) {
            kept.push(k);
        } else if k.made.is_empty() && k.seen != Some(false) {
            fills.push((k.k.0, k.k.1, k.k.2, k.k.3, Ground::Col(rgb)));
        }
    }
    let pieces = kept;
    // pieces that touch are one rule: pieces in the same colour that stand on the same line - the middle of each within
    // the other's thickness, so the short strokes of a door's arc on a floor plan are no line - and that overlap or
    // have no more air between them than they are thick: two fraction bars side by side, 2.4 pt apart, are two (»1/8π3
    // mk/ħ2«), and white pieces in the gaps between the columns' underlines are no part of them. A piece no longer than
    // a rule is thick is a piece both ways: Word draws the crossing of two cell edges as a square of its own, and the
    // edge goes on through it. LaTeX draws a table's vertical rule one piece per line of the table. A joined rule
    // longer than 4 x RULE_THICK is a rule, and so is a shorter one that reaches from one rule across it to another,
    // each end touching a rule's ink within the line's own thickness: the edge of a cell in a row of one line (8.8 pt
    // between the table's top rule and the rule under the header), and Excel's edge of a column, drawn one piece per
    // row from the edge of the rule over the row to the edge of the rule under it, 0.2 pt from their middles. The
    // pieces of a rule are no marks; the others stay what they were
    let mut drop: HashMap<usize, crate::maps::HashSet<usize>> = HashMap::default(); // the place of a list -> the places it drops
    // (horizontal, at, lo, hi, pieces, thickness) for the joined pieces too short to be a rule on their own
    let mut short: Vec<(bool, f64, f64, f64, Vec<Piece>, f64, String)> = vec![];
    // (thickness, colour as a key, whether it shows, its objects, its colour) of each rule in H (True) and V (False)
    let mut width: HashMap<bool, Vec<Width>> = HashMap::from_iter([(true, vec![]), (false, vec![])]);
    let mut keyed: Vec<((bool, String), Piece)> = pieces.iter().flat_map(|k| piece_ways(k).into_iter().map(move |key| (key, k.clone()))).collect();
    // sorted as Python sorts the tuples: the key, then the piece - its box, its places, its object (the colour is the key's)
    keyed.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.k.partial_cmp(&b.1.k).unwrap_or(std::cmp::Ordering::Equal))
            .then(a.1.made.cmp(&b.1.made))
            .then(a.1.index.cmp(&b.1.index))
    });
    // the ends of two rules on one line that are not joined (two_rules), as (horizontal, end, begin)
    let mut breaks: Vec<(bool, f64, f64)> = vec![];
    let mut g = 0;
    while g < keyed.len() {
        let mut e = g;
        while e < keyed.len() && keyed[e].0 == keyed[g].0 {
            e += 1;
        }
        let (horizontal, ink_colour) = keyed[g].0.clone();
        let mut own: Vec<Piece> = keyed[g..e].iter().map(|(_, k)| k.clone()).collect();
        g = e;
        // pieces on one line: each one's middle within the first one's thickness, and the other way round
        let mut lines: Vec<(Piece, Vec<Piece>)> = vec![];
        own.sort_by(|a, b| piece_middle(a, horizontal).partial_cmp(&piece_middle(b, horizontal)).unwrap_or(std::cmp::Ordering::Equal));
        for k in own {
            let joins = lines.last().is_some_and(|(first, _)| {
                let (fa, fb) = across_piece(first, horizontal);
                let (ka, kb) = across_piece(&k, horizontal);
                let (km, fm) = (piece_middle(&k, horizontal), piece_middle(first, horizontal));
                fa <= km && km <= fb && ka <= fm && fm <= kb
            });
            if joins { lines.last_mut().unwrap().1.push(k) } else { lines.push((k.clone(), vec![k])) }
        }
        for (_, mut line) in lines {
            let mut runs: Vec<(Vec<Piece>, f64, f64)> = vec![];
            line.sort_by(|a, b| along_piece(a, horizontal).0.partial_cmp(&along_piece(b, horizontal).0).unwrap_or(std::cmp::Ordering::Equal));
            for k in line {
                let (mut lo, hi) = along_piece(&k, horizontal);
                let mut joins = runs.last().is_some_and(|(run, _, end)| {
                    lo <= end + py::max(piece_thick(&k, horizontal), piece_thick(run.last().unwrap(), horizontal))
                });
                if joins {
                    let last = runs.last_mut().unwrap();
                    let end = last.2;
                    if last.0.iter().filter(|p| along_piece(p, horizontal).1 >= end).all(|p| two_rules(p, &k, horizontal)) {
                        joins = false;
                        last.2 = last.0.iter().map(|p| if horizontal { p.inked.2 } else { p.inked.3 }).fold(last.1, f64::max);
                        lo = if horizontal { k.inked.0 } else { k.inked.1 };
                        breaks.push((horizontal, last.2, lo));
                    }
                }
                if joins {
                    let last = runs.last_mut().unwrap();
                    last.0.push(k);
                    last.2 = py::max(last.2, hi);
                } else {
                    runs.push((vec![k], lo, hi));
                }
            }
            for (run, lo, hi) in runs {
                let at = py::median(run.iter().map(|k| { let (a, b) = across_piece(k, horizontal); py::sum([a, b]) / 2.0 }));
                let thick = py::max_of(run.iter().map(|k| piece_thick(k, horizontal)));
                if hi - lo <= 4.0 * RULE_THICK {
                    short.push((horizontal, at, lo, hi, run, thick, ink_colour.clone()));
                    continue;
                }
                if horizontal { h.push((at, lo, hi)) } else { v.push((at, lo, hi)) }
                width.get_mut(&horizontal).unwrap().push((thick, ink_colour.clone(), rule_shows(run.iter().map(|k| k.seen)),
                                                         run.iter().map(|k| k.index).collect(), run[0].colour));
                for k in &run {
                    for &(j, n, m) in &k.made {
                        drop.entry(j).or_default().extend(n..m);
                    }
                }
            }
        }
    }
    // the rules each way by their line (y of a horizontal, x of a vertical), and the thickest of them: an end is sought
    // among the rules whose line stands within its reach, not among all
    // (a line that is no number, NaN, touches nothing)
    let by = |rs: &[Rule]| {
        let mut v: Vec<(f64, usize)> = rs.iter().enumerate().filter(|(_, r)| !r.0.is_nan()).map(|(i, r)| (r.0, i)).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v
    };
    let mut by_line: HashMap<bool, Vec<(f64, usize)>> = HashMap::from_iter([(true, by(&h)), (false, by(&v))]);
    let mut thickest: HashMap<bool, f64> = [true, false].into_iter().map(|k| {
        let ws = &width[&k];
        (k, if ws.is_empty() { 0.0 } else { py::max_of(ws.iter().map(|w| w.0)) })
    }).collect();
    let mut strokes: Vec<(Box4, Option<Colour4>)> = vec![];
    for (horizontal, at, lo, hi, run, thick, ink_colour) in short {
        let ends = (rule_meets(horizontal, at, lo, thick, &v, &width, &by_line, &h, &thickest),
                    rule_meets(horizontal, at, hi, thick, &v, &width, &by_line, &h, &thickest));
        // two rules, one at each end
        if !ends.0.iter().any(|u| ends.1.iter().any(|w| (u - w).abs() > thick)) {
            let k = if horizontal { (lo, at - thick / 2.0, hi, at + thick / 2.0) } else { (at - thick / 2.0, lo, at + thick / 2.0, hi) };
            // one drawn in the colour it is drawn on is no stroke, nor is a piece no longer than it is thick taken the
            // other way: the dots of a dotted rule under a table's row are pieces both ways, and along the rule they
            // are one. A stroke of a line is level: a piece that climbs along it is a drawing's - a door's arc drawn in
            // short chords, one of them through the »4« of a room's »495A«
            if hi - lo > thick && rule_shows(run.iter().map(|k| k.seen)) != Some(false) && !run.iter().any(|k| k.slanted)
                && !strokes.iter().any(|s| s.0 == k) {
                strokes.push((k, run[0].colour));
            }
            continue;
        }
        let n = if horizontal { h.push((at, lo, hi)); h.len() } else { v.push((at, lo, hi)); v.len() };
        width.get_mut(&horizontal).unwrap().push((thick, ink_colour, rule_shows(run.iter().map(|k| k.seen)),
                                                 run.iter().map(|k| k.index).collect(), run[0].colour));
        if !at.is_nan() {
            // bisect.insort: after the equal ones
            let line = by_line.get_mut(&horizontal).unwrap();
            let item = (at, n - 1);
            let pos = line.partition_point(|x| x.partial_cmp(&item).is_some_and(|o| o != std::cmp::Ordering::Greater));
            line.insert(pos, item);
        }
        let t = thickest.get_mut(&horizontal).unwrap();
        *t = py::max(*t, thick);
        for k in &run {
            for &(j, n, m) in &k.made {
                drop.entry(j).or_default().extend(n..m);
            }
        }
    }
    // a straight line stroked thicker than a rule's box allows (lined) is a rule where it meets a rule across it in its
    // own colour - one of their grid: the line stroked 2 pt between the two sides of a ledger account, its box 4 pt
    // wide, crosses the rule under the heads. Elsewhere it stays the drawing it was: the line of a scenario through the
    // rows of a chart, in its own colour over the chart's grey lines, and the lines of a figure or of a table drawn in
    // outlines - and a line it may be over text, which it may decorate as any line may: the green strikes stroked 2.25
    // pt through the headings of a city's code
    let mut lines: Vec<(Box4, Option<Colour4>, usize, Option<bool>)> = vec![];
    for ((l, b, r, t), made, pen, index, shown, _) in lined {
        let horizontal = r - l >= t - b;
        let (at, lo, hi, thick) = if horizontal { ((b + t) / 2.0, l, r, t - b) } else { ((l + r) / 2.0, b, t, r - l) };
        let key = colour_key(pen);
        let (across, aw) = if horizontal { (&v, &width[&false]) } else { (&h, &width[&true]) };
        if !across.iter().zip(aw).any(|((y, a, z), (w, c, ..))| {
            *c == key && a - thick <= at && at <= z + thick && lo - w / 2.0 - thick <= *y && *y <= hi + w / 2.0 + thick
        }) {
            lines.push(((l, b, r, t), pen, index, shown));
            continue;
        }
        if horizontal { h.push((at, lo, hi)) } else { v.push((at, lo, hi)) }
        width.get_mut(&horizontal).unwrap().push((thick, key, shown, BTreeSet::from([index]), pen));
        for (j, n, m) in made {
            drop.entry(j).or_default().extend(n..m);
        }
    }
    // two rules in the same colour on one line, whose ends touch the same rule across from either side, are one rule:
    // the rule across is drawn over the crossing, and the line goes on through it - Excel stops a column's edge at the
    // edge of each rule between two rows, so the edge of the column is as many rules as there are rows
    let mut parted: Vec<(bool, Rule, Vec<Rule>, f64, Seen)> = vec![];
    // two rules are not joined there: their ends stand at such a break, within the thickness t - the same rule drawn twice
    // ends in two places
    let broken = |horizontal: bool, end: f64, begin: f64, t: f64| breaks.iter().any(|&(h, e, b)| h == horizontal && (e - end).abs() <= t && (b - begin).abs() <= t);
    for horizontal in [true, false] {
        let mut rules: Vec<(Rule, Width)> = (if horizontal { &h } else { &v }).iter().copied().zip(width[&horizontal].iter().cloned()).collect();
        rules.sort_by(|a, b| (a.0.0, a.0.1).partial_cmp(&(b.0.0, b.0.1)).unwrap_or(std::cmp::Ordering::Equal));
        let across: Vec<(Rule, Width)> = (if horizontal { &v } else { &h }).iter().copied().zip(width[&!horizontal].iter().cloned()).collect();
        // a rule in another colour fills the gap between two rules on one line, from the one to the other: the white rule
        // between the black edges of two groups of columns drawn apart, where the lines of neither go on. A longer one is
        // a line of its own, under or over both
        let every = rules.clone();
        let painted = |at: f64, end: f64, begin: f64, col: &String, t: f64| every.iter().any(|((y, a, b), (w, c, ..))| {
            c != col && (y - at).abs() <= py::max(*w, t) / 2.0 && (a - end).abs() <= t && (b - begin).abs() <= t
        });
        // rules of one colour on one line: each one's middle within the first one's thickness. A white line of the table's
        // ground between two black ones is no part of theirs
        let mut lines: Vec<Vec<(Rule, Width)>> = vec![];
        let mut last: HashMap<String, usize> = HashMap::default(); // the last line of each colour
        for r in rules {
            match last.get(&r.1.1).copied().filter(|&n| (r.0.0 - lines[n][0].0.0).abs() <= py::max(r.1.0, lines[n][0].1.0) / 2.0) {
                Some(n) => lines[n].push(r),
                None => {
                    last.insert(r.1.1.clone(), lines.len());
                    lines.push(vec![r]);
                }
            }
        }
        let mut out: Vec<(Rule, Width)> = vec![];
        for mut line in lines {
            let mut joined: Vec<(Rule, Width)> = vec![];
            line.sort_by(|a, b| a.0.1.partial_cmp(&b.0.1).unwrap_or(std::cmp::Ordering::Equal));
            for ((at, lo, hi), (w, col, seen, objs, shade)) in line {
                if let Some(((at0, lo0, hi0), (w0, col0, seen0, objs0, _))) = joined.last() {
                    let t = py::max(w, *w0);
                    if col == *col0 && (lo <= hi0 + t && !broken(horizontal, *hi0, lo, t) || !painted(*at0, *hi0, lo, col0, t) && across.iter().any(|((y, a, b), (vw, ..))| {
                        y - vw / 2.0 - t <= *hi0 && lo <= y + vw / 2.0 + t && a - t <= at && at <= b + t
                    })) {
                        let merged = ((*at0, *lo0, py::max(*hi0, hi)), (t, col, rule_shows([*seen0, seen]), objs0.union(&objs).copied().collect(), shade));
                        *joined.last_mut().unwrap() = merged;
                        continue;
                    }
                }
                joined.push(((at, lo, hi), (w, col, seen, objs, shade)));
            }
            for run in joined.chunk_by(|a, b| broken(horizontal, a.0.2, b.0.1, py::max(a.1.0, b.1.0))).filter(|r| r.len() > 1) {
                let ((at, lo, _), (.., shade)) = &run[0];
                let objs = run.iter().flat_map(|(_, w)| w.3.iter().copied()).collect();
                parted.push((horizontal, (*at, *lo, run[run.len() - 1].0.2), run.iter().map(|(r, _)| *r).collect(),
                             py::max_of(run.iter().map(|(_, w)| w.0)), (rule_shows(run.iter().map(|(_, w)| w.2)), objs, *shade)));
            }
            out.extend(joined);
        }
        let rs: Vec<Rule> = out.iter().map(|(r, _)| *r).collect();
        if horizontal { h = rs } else { v = rs }
        width.insert(horizontal, out.into_iter().map(|(_, k)| k).collect());
    }
    for (j, list) in [0usize, 1, 2, 3, 4].into_iter().zip(0..) {
        let _ = list;
        let Some(d) = drop.get(&j).filter(|d| !d.is_empty()) else { continue };
        match j {
            0 => raster = raster.into_iter().enumerate().filter(|(i, _)| !d.contains(i)).map(|(_, x)| x).collect(),
            1 => vector = vector.into_iter().enumerate().filter(|(i, _)| !d.contains(i)).map(|(_, x)| x).collect(),
            2 => curves = curves.into_iter().enumerate().filter(|(i, _)| !d.contains(i)).map(|(_, x)| x).collect(),
            3 => ink = ink.into_iter().enumerate().filter(|(i, _)| !d.contains(i)).map(|(_, x)| x).collect(),
            _ => fills = fills.into_iter().enumerate().filter(|(i, _)| !d.contains(i)).map(|(_, x)| x).collect(),
        }
    }
    // a slice filled in the colour of a fill it touches is a piece of the fill they make: the rounded corners of a
    // panel, each drawn as a quarter of a disc on the panel's edge, are the panel's, as a slice of a pie is no piece of
    // the slices beside it, in colours of their own or drawn apart
    let boxes_of: Vec<(Box4, Rgb)> = fills.iter().filter_map(|f| match f.4 { Ground::Col(c) => Some(((f.0, f.1, f.2, f.3), c)), _ => None }).collect();
    let mut kept_curves = vec![];
    for c in curves {
        let k = (c.0, c.1, c.2, c.3);
        let part = c.6 && c.5.is_some_and(|col| boxes_of.iter().any(|(u, d)| {
            like_colour(Some((col.0, col.1, col.2, 255)), Some(*d))
                && u.0 <= k.2 + RULE_THICK && k.0 <= u.2 + RULE_THICK && u.1 <= k.3 + RULE_THICK && k.1 <= u.3 + RULE_THICK
        }));
        if part {
            fills.push((c.0, c.1, c.2, c.3, Ground::Col(c.5.unwrap())));
        } else {
            kept_curves.push(c);
        }
    }
    curves = kept_curves;
    let mut seen: IndexMap<(bool, RuleKey), Seen> = IndexMap::default();
    for horizontal in [true, false] {
        for (r, (_, _, s, objs, shade)) in (if horizontal { &h } else { &v }).iter().zip(&width[&horizontal]) {
            seen.insert((horizontal, rule_key(*r)), (*s, objs.clone(), *shade));
        }
    }
    let hw = width[&true].iter().map(|w| w.0).collect();
    let vw = width[&false].iter().map(|w| w.0).collect();
    // an image that what is drawn after it, seen through by nothing, paints over all of is hidden, covered: a white box
    // laid over a picture, the two pie charts drawn again over a picture of them, the small copy of each photograph
    // under the large one and its white frame. What paints is a cover's shape inside its clips, as the ground a word
    // stands on (word_fills): a frame drawn as a ring paints its edge. All of the image is looked at where it paints,
    // inside its own clips: at the middles of GRID x GRID cells of its box and a quarter of a point in from each edge -
    // a strip narrower than half a pixel of the page drawn at RENDER_SCALE is not seen, a wider one is: the frame
    // around a screenshot under it. It leaves the images the page shows, once, as it was drawn. The same image drawn
    // again over it, in its box, is the image the page shows, drawn twice, as text drawn twice is read once: no image
    // is hidden - the labels of the plots, each drawn as an image again and again in one place; in its box within
    // EDGE_NOISE of its size
    let same = |a: &Box4, b: &Box4| {
        let tol = EDGE_NOISE * py::min(a.2 - a.0, a.3 - a.1).max(0.0);
        (a.0 - b.0).abs() <= tol && (a.1 - b.1).abs() <= tol && (a.2 - b.2).abs() <= tol && (a.3 - b.3).abs() <= tol
    };
    let edge = 0.5 / crate::render::RENDER_SCALE;
    let at = |lo: f64, hi: f64| -> Vec<f64> {
        let inset = py::min(edge, (hi - lo) / 4.0);
        let mut v = vec![lo + inset];
        v.extend((0..GRID).map(|g| lo + (hi - lo) * (g as f64 + 0.5) / GRID as f64));
        v.push(hi - inset);
        v
    };
    let mut masks = OwnMasks::default();
    let mut covered_images: Vec<usize> = vec![];
    for (n, (k, kb, _, shape, _)) in images_drawn.iter().enumerate() {
        let over: Vec<&(usize, GroundBox, Option<String>)> =
            covers.iter().filter(|(i, g, _)| i > k && g.0 < kb.2 && kb.0 < g.2 && g.1 < kb.3 && kb.1 < g.3).collect();
        if over.is_empty() {
            continue;
        }
        let points: Vec<Pt> = at(kb.1, kb.3).into_iter()
            .flat_map(|y| at(kb.0, kb.2).into_iter().map(move |x| (x, y)))
            .filter(|&(x, y)| shape.iter().all(|s| painted_at(s, x, y)))
            .collect();
        let in_box = |g: &GroundBox, (x, y): Pt| g.0 <= x && x <= g.2 && g.1 <= y && y <= g.3;
        // each point in a cover's box first, as cheap to tell: one outside all of them is seen
        if points.is_empty() || !points.iter().all(|&p| over.iter().any(|(_, g, _)| in_box(g, p))) {
            continue;
        }
        let mut covered = true;
        for &p in &points {
            let mut painted = false;
            for (_, g, sha) in &over {
                if in_box(g, p) && g.5.iter().all(|s| painted_at(s, p.0, p.1))
                    && sha.as_ref().is_none_or(|s| masks.paints_all(page, s))
                {
                    painted = true;
                    break;
                }
            }
            if !painted {
                covered = false;
                break;
            }
        }
        if covered {
            covered_images.push(n);
        }
    }
    for n in covered_images {
        let (k, kb, sha, _, drawn) = &images_drawn[n];
        if let Some(at) = raster.iter().position(|r| r == kb) {
            raster.remove(at);
        }
        if let Some(at) = sha256.iter().position(|(r, s)| r == kb && s == sha) {
            sha256.remove(at);
            shown_drawn.remove(at);
        }
        if !images_drawn.iter().any(|(i, b, s, _, _)| i > k && s == sha && same(b, kb)) {
            hidden_images.push((*k, *kb, sha.clone(), crate::hidden::COVERED, *drawn));
        }
    }
    // and an image the page shows, drawn again where it is drawn - its box before its clips - in a way that is not
    // seen, is the image the page shows, however the other is hidden: the newspaper's photograph drawn three times in
    // one box, twice clipped to a line
    hidden_images.retain(|(_, _, sha, _, drawn)| !shown_drawn.iter().any(|(b, s)| s == sha && same(b, drawn)));
    hidden_images.sort_by_key(|x| x.0);
    let hidden_images: Vec<(Box4, String, crate::hidden::Ways)> = hidden_images.into_iter().map(|(_, b, s, w, _)| (b, s, w)).collect();
    Drawn { parted, h, v, raster, sha256, hidden_images, vector, curves, reversed, shaped, ink, fills, hw, vw, seen, grounds, strokes, lines }
}

/// The drawn things on a page (drawing_of), in the page's reading direction: the rules, horizontals as (y, x0, x1)
/// and verticals as (x, y0, y1), each one's thickness and whether it shows (seen) by (horizontal, rule); the images,
/// shapes, curves and fills as boxes (l, b, r, t), a fill with its colour; the ground the text can stand on; the edges
/// of columns hidden under a fill (hidden); the page's size and direction, and whether it is read in the mirror. The
/// drawn bullets and the images set in lines as glyphs are added as the words are read (page_words).
#[derive(Clone, Debug)]
pub struct Drawing {
    pub horizontals: Vec<Rule>,
    pub verticals: Vec<Rule>,
    pub images: Vec<Box4>,
    pub ground: Vec<Box4>,
    pub shapes: Vec<Box4>,
    pub curves: Vec<Curve>,
    /// the paths in the paper's colour drawn on a field of another colour: drawings to be seen (drawings_of) - the
    /// white logo on the dark band at the foot of a poster - and nothing else
    pub reversed: Vec<Box4>,
    /// the fields a shape in the paper's colour with a slanted edge cuts into shapes of their own - several at once -
    /// with the shape, each group as one box (drawn_objects): the layers of a pyramid drawn as bands with a white
    /// triangle laid over them
    pub shaped: Vec<Box4>,
    pub fill: Vec<FillBox>,
    pub grounds: Vec<GroundBox>,
    pub page: (f64, f64),
    /// the page's edges, as pdfium shows it (page::shown)
    pub edges: Box4,
    pub direction: f64,
    pub segments: Vec<Box4>,
    pub thickness: IndexMap<(bool, RuleKey), f64>,
    /// (whether it shows, its box on the page, the objects that draw it, its colour)
    pub seen: IndexMap<(bool, RuleKey), (Option<bool>, Box4, BTreeSet<usize>, Option<Colour4>)>,
    pub mirror: bool,
    pub hidden: Vec<Rule>,
    pub bullets: Vec<Box4>,
    /// the images set in lines as glyphs (inline_images)
    pub inline: Vec<Box4>,
    /// every image the page draws, its box, the SHA-256 of its data as the file stores it, and whether it covers the
    /// page (ground), in the order the page draws them (Drawn.sha256): what an image written with a box is made of
    /// (sha256_in)
    pub sha256: Vec<(Box4, String, bool)>,
    /// the images the page does not show, each its box, its SHA-256 and the ways it is hidden (Drawn.hidden_images):
    /// written <img hidden> with no box, where an image with that box would stand (hidden_images_of)
    pub hidden_images: Vec<(Box4, String, crate::hidden::Ways)>,
    /// the boxes and the fields nothing is typed in of a form that stand on no line, each its field's box and what it
    /// writes (fields_in_lines)
    pub fields: Vec<(Box4, String)>,
    /// the runs of thin pieces too short to be a rule on their own that lie along the text, as (y, x0, x1), their
    /// thickness and colour: the strokes of a line drawn in pieces, which may decorate text (word_decorations)
    pub strokes: Vec<(Rule, f64, Option<Colour4>)>,
    /// the straight lines stroked thicker than a rule's box allows that are no rule and lie along the text, as
    /// (y, x0, x1), their thickness and colour: they may decorate text as a rule may (word_decorations), and are in
    /// seen as rules are
    pub lines: Vec<(Rule, f64, Option<Colour4>)>,
    /// the horizontal lines drawn in rules with little air between them (two_rules), each the line from its first rule to
    /// its last, and its rules: such a line decorates text as one, and the rules it is drawn in do not each
    pub parted: Vec<(Rule, Vec<Rule>)>,
}

impl Drawing {
    /// The horizontal rules that show on the page: not one drawn in the colour of what is under it, or covered.
    pub fn shown_across(&self) -> Vec<Rule> {
        self.horizontals.iter().copied().filter(|r| self.seen.get(&(true, rule_key(*r))).is_none_or(|s| s.0 != Some(false))).collect()
    }
}

/// The drawn things on the page, in the page's coordinates (drawn_objects) - rotated into the page's reading direction
/// (reading_direction), so they stand where the text stands. A drawing that covers the page is background and is not in
/// images, shapes, curves and fill - but an image that covers the page is an image on the page all the same: the
/// scanned page with nothing else on it, the photo behind a slide's text. It is in ground: no mark in the layout, but
/// marked where it stands (images_of).
///
///   horizontals   rules as (y, x0, x1)
///   verticals     rules as (x, y0, y1)
///   images        images as boxes (l, b, r, t)
///   ground        the images that cover the page, as boxes
///   shapes        paths and shadings that draw something, as boxes
///   curves        those of them that are a drawing and not a box (a curve, an arrow, an icon)
///   fill          boxes filled with a colour, as (l, b, r, t, colour)
///   grounds       what text can stand on, in the order it is painted, as (l, b, r, t, colour, shape) (ground_of) -
///                 what covers the page with colour None: the paper
///   thickness     each rule's thickness, by (horizontal, rule)
///   seen          for each rule, by (horizontal, rule), whether it shows on the page - False where it is drawn in the
///                 colour it is drawn on, None where the page decides (rules_shown) - and where and how: (its box on
///                 the page as pdfium gives it, the indexes of the objects that draw it among the page's objects, its
///                 colour (r, g, b, alpha) or None)
///   hidden        the edges of columns that go on under a fill, as (x, y0, y1) - no drawn rules (hidden_edges)
///   page          the page's width and height in the reading direction
/// and in the mirror of a page read from the right (read_in_mirror), where its text is: mirror says so.
pub fn drawing_of(page: &Page, direction: f64, mirror: bool) -> Drawing {
    let d = drawn_objects(page);
    let (mut w_, mut hs) = page.size();
    if page.rotation() == 90 || page.rotation() == 270 {
        (w_, hs) = (hs, w_);
    }
    let small = |b: (f64, f64, f64, f64)| (b.2 - b.0) * (b.3 - b.1) < 0.9 * w_ * hs;
    // the segments of the paths that are only stroke, as thin boxes: a grid drawn as one path with many subpaths is
    // neither a horizontal nor a vertical rule as a whole, but each of its lines is (axes_of)
    let segments: Vec<Box4> = d.ink.iter().copied().filter(|b| py::min(b.2 - b.0, b.3 - b.1) <= RULE_THICK).collect();
    let mut thickness: IndexMap<(bool, RuleKey), f64> = IndexMap::default();
    for (r, w) in d.h.iter().zip(&d.hw) {
        thickness.insert((true, rule_key(*r)), *w);
    }
    for (r, w) in d.v.iter().zip(&d.vw) {
        thickness.insert((false, rule_key(*r)), *w);
    }
    let mut out = Drawing {
        horizontals: d.h.clone(),
        verticals: d.v.clone(),
        images: d.raster.iter().copied().filter(|b| small(*b)).collect(),
        ground: d.raster.iter().copied().filter(|b| !small(*b)).collect(),
        shapes: d.vector.iter().copied().filter(|b| small(*b)).collect(),
        curves: d.curves.iter().copied().filter(|b| small((b.0, b.1, b.2, b.3))).collect(),
        reversed: d.reversed.iter().copied().filter(|b| small(*b)).collect(),
        shaped: d.shaped.iter().copied().filter(|b| small(*b)).collect(),
        fill: d.fills.iter().cloned().filter(|b| small((b.0, b.1, b.2, b.3))).collect(),
        grounds: d.grounds.iter().map(|g| if small((g.0, g.1, g.2, g.3)) { g.clone() } else { (g.0, g.1, g.2, g.3, Ground::Paper, vec![]) }).collect(),
        page: (w_, hs),
        edges: { let k = crate::page::shown(page); (k.0 as f64, k.1 as f64, k.2 as f64, k.3 as f64) },
        direction,
        segments,
        thickness,
        seen: IndexMap::default(),
        mirror: false,
        hidden: vec![],
        bullets: vec![],
        inline: vec![],
        sha256: d.sha256.iter().map(|(b, s)| (*b, s.clone(), !small(*b))).collect(),
        hidden_images: d.hidden_images.clone(),
        fields: vec![],
        strokes: strokes_of(&d.strokes, |k| k),
        lines: vec![],
        parted: vec![],
    };
    // where each rule is drawn on the page, for the page to say whether it shows
    let drawn = |horizontal: bool, r: Rule, w: f64| {
        let (s, objs, col) = d.seen[&(horizontal, rule_key(r))].clone();
        let (at, lo, hi) = r;
        (s, if horizontal { (lo, at - w / 2.0, hi, at + w / 2.0) } else { (at - w / 2.0, lo, at + w / 2.0, hi) }, objs, col)
    };
    let keys: Vec<((bool, Rule), f64)> = d.h.iter().zip(&d.hw).map(|(r, w)| ((true, *r), *w))
        .chain(d.v.iter().zip(&d.vw).map(|(r, w)| ((false, *r), *w))).collect();
    for ((horizontal, r), w) in keys {
        // two rules in one place: it shows where one of them does
        let s = drawn(horizontal, r, w);
        let key = (horizontal, rule_key(r));
        let replace = match out.seen.get(&key) { None => true, Some(o) => o.0 != Some(true) && s.0 != Some(false) };
        if replace {
            out.seen.insert(key, s);
        }
    }
    out.mirror = mirror;
    // the lines that may decorate text, and where each is drawn on the page, as a rule's
    let lines_of = |out: &mut Drawing, turn: &dyn Fn(Box4) -> Box4| {
        out.lines = vec![];
        for &(k, pen, index, shown) in &d.lines {
            let (l, b, r, t) = turn(k);
            if r - l < t - b {
                continue;
            }
            let rule = ((b + t) / 2.0, l, r);
            out.lines.push((rule, t - b, pen));
            out.seen.entry((true, rule_key(rule))).or_insert((shown, k, BTreeSet::from([index]), pen));
        }
        let boxed = |horizontal: bool, (at, lo, hi): Rule| if horizontal { (lo, at, hi, at) } else { (at, lo, at, hi) };
        for (horizontal, line, rules, w, (shown, objs, pen)) in &d.parted {
            let across = |r: Rule| {
                let (l, b, r, t) = turn(boxed(*horizontal, r));
                (r - l >= t - b).then_some(((b + t) / 2.0, l, r))
            };
            let Some(whole) = across(*line) else { continue };
            let (l, b, r, t) = boxed(*horizontal, *line);
            let h = w / 2.0;
            let k = if *horizontal { (l, b - h, r, t + h) } else { (l - h, b, r + h, t) };
            out.parted.push((whole, rules.iter().filter_map(|&r| across(r)).collect()));
            out.thickness.insert((true, rule_key(whole)), *w);
            out.seen.entry((true, rule_key(whole))).or_insert((*shown, k, objs.clone(), *pen));
        }
    };
    if direction == 0.0 && !mirror {
        lines_of(&mut out, &|k| k);
        out.hidden = hidden_edges(&out);
        return out;
    }
    // rotated: the boxes are rotated, and a rule is horizontal or vertical by how it stands in the frame
    let turn = |k: Box4| mirrored(rotate_box(k, direction), mirror);
    let mut rules: Vec<(Box4, f64, (Option<bool>, Box4, BTreeSet<usize>, Option<Colour4>))> = vec![];
    for ((y, x0, x1), w) in d.h.iter().zip(&d.hw) {
        rules.push((turn((*x0, *y, *x1, *y)), *w, out.seen[&(true, rule_key((*y, *x0, *x1)))].clone()));
    }
    for ((x, y0, y1), w) in d.v.iter().zip(&d.vw) {
        rules.push((turn((*x, *y0, *x, *y1)), *w, out.seen[&(false, rule_key((*x, *y0, *y1)))].clone()));
    }
    let rule = |k: Box4| -> (bool, Rule) {
        let (l, b, r, t) = k;
        if r - l >= t - b { (true, ((b + t) / 2.0, l, r)) } else { (false, ((l + r) / 2.0, b, t)) }
    };
    out.horizontals = rules.iter().filter(|(k, _, _)| k.2 - k.0 >= k.3 - k.1).map(|(k, _, _)| ((k.1 + k.3) / 2.0, k.0, k.2)).collect();
    out.verticals = rules.iter().filter(|(k, _, _)| k.2 - k.0 < k.3 - k.1).map(|(k, _, _)| ((k.0 + k.2) / 2.0, k.1, k.3)).collect();
    out.thickness = IndexMap::default();
    for (k, w, _) in &rules {
        let (hz, r) = rule(*k);
        out.thickness.insert((hz, rule_key(r)), *w);
    }
    out.seen = IndexMap::default();
    for (k, _, s) in &rules {
        let (hz, r) = rule(*k);
        out.seen.insert((hz, rule_key(r)), s.clone());
    }
    out.images = out.images.iter().map(|b| turn(*b)).collect();
    out.ground = out.ground.iter().map(|b| turn(*b)).collect();
    out.sha256 = out.sha256.iter().map(|(b, s, g)| (turn(*b), s.clone(), *g)).collect();
    out.hidden_images = out.hidden_images.iter().map(|(b, s, w)| (turn(*b), s.clone(), *w)).collect();
    out.shapes = out.shapes.iter().map(|b| turn(*b)).collect();
    out.curves = out.curves.iter().map(|c| { let k = turn((c.0, c.1, c.2, c.3)); (k.0, k.1, k.2, k.3, c.4, c.5, c.6) }).collect();
    out.reversed = out.reversed.iter().map(|b| turn(*b)).collect();
    out.shaped = out.shaped.iter().map(|b| turn(*b)).collect();
    out.fill = out.fill.iter().map(|c| { let k = turn((c.0, c.1, c.2, c.3)); (k.0, k.1, k.2, k.3, c.4.clone()) }).collect();
    out.segments = out.segments.iter().map(|b| turn(*b)).collect();
    out.strokes = strokes_of(&d.strokes, turn);
    lines_of(&mut out, &turn);
    out.grounds = out.grounds.iter().map(|g| {
        let k = turn((g.0, g.1, g.2, g.3));
        let shape: Shape = g.5.iter().map(|(polys, even_odd)| {
            (polys.iter().map(|poly| rotate(poly, direction).into_iter().map(|(x, y)| (if mirror { -x } else { x }, y)).collect()).collect(), *even_odd)
        }).collect();
        (k.0, k.1, k.2, k.3, g.4.clone(), shape)
    }).collect();
    let (l, b, r, t) = rotate_box((0.0, 0.0, w_, hs), direction);
    out.page = (r - l, t - b);
    out.edges = turn(out.edges);
    out.hidden = hidden_edges(&out);
    out
}

/// The strokes that lie along the text, each box turned into the reading direction (turn): (y, x0, x1), thickness
/// and colour of each that is longer than it is thick there.
fn strokes_of(strokes: &[(Box4, Option<Colour4>)], turn: impl Fn(Box4) -> Box4) -> Vec<(Rule, f64, Option<Colour4>)> {
    strokes.iter().map(|(k, c)| (turn(*k), *c)).filter(|((l, b, r, t), _)| r - l >= t - b)
        .map(|((l, b, r, t), c)| (((b + t) / 2.0, l, r), t - b, c)).collect()
}

/// The edges of columns hidden under a fill, as (x, y0, y1): a vertical rule that stops at the edge of a fill and goes
/// on at its other edge goes on under it, and so does one that stops where two fills side by side meet on its line.
/// Excel draws no gridline in a filled cell, so the edge of a column stops at the top and the bottom of every grey row
/// and goes on in the white ones, and under the grey head the edges between R2025 and B2030 are drawn nowhere, from the
/// rule under the head to the rule over it. Through fills that touch each other, as one; on the other side a rule on
/// the same line begins, or a rule across stands there. Not where a rule across ends the rule at the fill: a filled
/// title row with a border under it, where the edges of the columns below stop, is one cell. A rule that ends inside a
/// fill ends there, on top of it: a letter of a logo drawn as a thin stroke on a coloured cover. A fill is a box, not a
/// thin piece of a rule. The hidden edges are no drawn rules: where a rule is not drawn, the text decides (grid_cells).
pub fn hidden_edges(drawing: &Drawing) -> Vec<Rule> {
    let boxes: Vec<Box4> = drawing.fill.iter().map(|f| (f.0, f.1, f.2, f.3)).filter(|f| py::min(f.2 - f.0, f.3 - f.1) > RULE_THICK).collect();
    if boxes.is_empty() {
        return vec![];
    }
    let thick = &drawing.thickness;
    let vs = &drawing.verticals;
    // the horizontal rules by their y, and the thickest of them: a rule's end is sought among those within its reach
    // (a y that is no number, NaN, ends nothing)
    let hs = &drawing.horizontals;
    let widths: Vec<f64> = hs.iter().map(|r| thick.get(&(true, rule_key(*r))).copied().unwrap_or(0.0)).collect();
    let mut by_y: Vec<(f64, usize)> = hs.iter().enumerate().filter(|(_, r)| !r.0.is_nan()).map(|(i, r)| (r.0, i)).collect();
    by_y.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let thickest = if widths.is_empty() { 0.0 } else { py::max_of(widths.iter().copied()) };
    let ended = |x: f64, end: f64, w: f64| {
        let reach = w + thickest / 2.0 + 1.0; // a point more, so no rounding leaves one out
        for k in bisect_line(&by_y, end - reach)..by_y.len() {
            let (y, i) = by_y[k];
            if y > end + reach {
                break;
            }
            let (y, a, b) = hs[i];
            if (y - end).abs() <= w + widths[i] / 2.0 && a - w <= x && x <= b + w {
                return true;
            }
        }
        false
    };
    let resumes = |x: f64, end: f64, w: f64, step: i32| {
        vs.iter().any(|&(x2, a, b)| {
            let t = py::max(w, thick.get(&(false, rule_key((x2, a, b)))).copied().unwrap_or(0.0));
            (x2 - x).abs() <= t / 2.0 && ((if step == 1 { a } else { b }) - end).abs() <= t
        })
    };
    let mut out: Vec<Rule> = vec![]; // a set: one of each
    let mut add = |r: Rule| if !out.contains(&r) { out.push(r) };
    for &(x, lo, hi) in vs {
        let w = thick.get(&(false, rule_key((x, lo, hi)))).copied().unwrap_or(0.0);
        for step in [1, -1] {
            let end = if step == 1 { hi } else { lo };
            let mut far = end;
            if ended(x, end, w) {
                continue;
            }
            // two fills side by side that meet on the rule's line, where it stops, are two cells: the edge between them
            // is the column's edge, and it goes on as far as both go - the grey head of a balance sheet drawn as a box
            // for each column's head, where the rules between the columns of numbers stop (»Tobacco Endowment Fund« |
            // »Other Governmental Funds« | »Total Governmental Funds«)
            let begins = |b: f64, t: f64| ((if step == 1 { b } else { t }) - end).abs() <= w;
            let left: Vec<f64> = boxes.iter().filter(|k| (k.2 - x).abs() <= w && begins(k.1, k.3)).map(|k| if step == 1 { k.3 } else { k.1 }).collect();
            let right: Vec<f64> = boxes.iter().filter(|k| (k.0 - x).abs() <= w && begins(k.1, k.3)).map(|k| if step == 1 { k.3 } else { k.1 }).collect();
            if !left.is_empty() && !right.is_empty() {
                far = if step == 1 {
                    py::min(py::max_of(left.iter().copied()), py::max_of(right.iter().copied()))
                } else {
                    py::max(py::min_of(left.iter().copied()), py::min_of(right.iter().copied()))
                };
                add((x, py::min(end, far), py::max(end, far)));
                continue;
            }
            // the first fill begins at the end; the next ones go on from where the one before ends
            loop {
                let nxt: Vec<f64> = boxes.iter().filter(|&&(l, b, r, t)| {
                    l < x && x < r && if far == end {
                        ((if step == 1 { b } else { t }) - far).abs() <= w
                    } else if step == 1 {
                        b - w <= far && far < t
                    } else {
                        b < far && far <= t + w
                    }
                }).map(|&(_, b, _, t)| if step == 1 { t } else { b }).collect();
                if nxt.is_empty() {
                    break;
                }
                far = if step == 1 { py::max_of(nxt.iter().copied()) } else { py::min_of(nxt.iter().copied()) };
            }
            if far != end && (ended(x, far, w) || resumes(x, far, w, step)) {
                add((x, py::min(end, far), py::max(end, far)));
            }
        }
    }
    out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// x page median glyph height: two words within this of each other share a baseline
pub const BASE_TOL: f64 = 0.35;
/// x glyph height: a drawn mark no larger than this each way (and at least 0.15) is bullet-sized
pub const MARK_SIZE: f64 = 1.2;
/// the placeholder text of a drawn bullet: a private-use character no font uses
pub const DRAWN_BULLET: &str = "\u{e000}";
/// the placeholder text of an image that stands on a line as a glyph (inline_images)
pub const IMAGE_WORD: &str = "\u{e001}";

/// Placeholder words for the drawn marks that stand where a bullet stands. A mark is bullet-sized (0.15-MARK_SIZE glyph
/// heights each way) and stands alone: not inside a small drawing (the dot of an "i" in its circle; a hollow square
/// with a filled one inside is one composite bullet, the inner piece goes, the outer stays) and no other small drawing
/// within a glyph height of it that is not inside it (the stem under the dot). Its text line is the line whose first
/// word it ends before, within 3 glyph heights, its centre in the line's band - or, where two marks or more at the same
/// x stand before a word with no word ending just before them and touch no drawn rule and no larger drawing, that
/// word's line (head_of, on_rule, by_drawing). And it exists because of that line: where a mark at the same x on the
/// page stands before no line, the x is a graphic pattern (a dotted rule along a table's edge) and none of its marks
/// are bullets. One mark per line, the nearest; it goes into the stream right before the word and starts the line in
/// its place, carrying the word's keys, so nothing downstream tells it apart but its text and the flag drawn.
pub fn drawn_bullets(words: Vec<W>, figures: &[Box4], h: f64, rules: Option<(&[Rule], &[Rule])>) -> Vec<W> {
    if words.is_empty() {
        return words;
    }
    // the marks and the drawings by their places in figures: a mark is told from every other drawing by its place
    let small: Vec<usize> = (0..figures.len()).filter(|&i| {
        let f = figures[i];
        0.15 * h <= f.2 - f.0 && f.2 - f.0 <= MARK_SIZE * h && 0.15 * h <= f.3 - f.1 && f.3 - f.1 <= MARK_SIZE * h
    }).collect();
    if small.is_empty() {
        return words;
    }
    // icon-sized: what a piece can belong to
    let drawings: Vec<usize> = (0..figures.len()).filter(|&i| figures[i].2 - figures[i].0 <= 4.0 * h && figures[i].3 - figures[i].1 <= 4.0 * h).collect();
    let inside = |f: Box4, g: Box4| { let tol = 0.5; g.0 <= f.0 + tol && g.1 <= f.1 + tol && g.2 >= f.2 - tol && g.3 >= f.3 - tol };
    // only drawings within pad of a mark can matter
    let pad = py::max(h, 0.5);
    let cell = py::max(4.0 * h, 1.0);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::default();
    for (i, &d) in drawings.iter().enumerate() {
        let g = figures[d];
        for cx in ((g.0 - pad) / cell).floor() as i64..((g.2 + pad) / cell).floor() as i64 + 1 {
            for cy in ((g.1 - pad) / cell).floor() as i64..((g.3 + pad) / cell).floor() as i64 + 1 {
                grid.entry((cx, cy)).or_default().push(i);
            }
        }
    }
    let near = |f: Box4| -> Vec<usize> {
        let mut found: BTreeSet<usize> = BTreeSet::new();
        for cx in (f.0 / cell).floor() as i64..(f.2 / cell).floor() as i64 + 1 {
            for cy in (f.1 / cell).floor() as i64..(f.3 / cell).floor() as i64 + 1 {
                if let Some(v) = grid.get(&(cx, cy)) {
                    found.extend(v.iter().copied());
                }
            }
        }
        found.into_iter().map(|i| drawings[i]).collect()
    };
    let alone = |k: usize| {
        let f = figures[k];
        for j in near(f) {
            if j == k {
                continue;
            }
            let g = figures[j];
            if inside(f, g) && (g.2 - g.0 > f.2 - f.0 || g.3 - g.1 > f.3 - f.1) {
                return false;
            }
            if g.0 < f.2 + h && g.2 > f.0 - h && g.1 < f.3 + h && g.3 > f.1 - h && !inside(g, f) {
                return false;
            }
        }
        true
    };
    let mut heads: IndexMap<crate::records::F, W> = IndexMap::default();
    for w in &words {
        let (wy, wx) = (w.r().y.unwrap(), w.r().x.unwrap());
        let key = heads.keys().find(|k| (k.0 - wy).abs() <= BASE_TOL * h).copied();
        match key {
            None => { heads.insert(crate::records::F(wy), w.clone()); }
            Some(k) => {
                if wx < heads[&k].r().x.unwrap() {
                    heads.insert(k, w.clone());
                }
            }
        }
    }
    // The word the mark stands before: the nearest word to its right, within 3 glyph heights, the mark's centre in its
    // band - the first word of the page's line (leading), or else any word with no word ending just before the mark (a
    // slide's right panel).
    let head_of = |f: Box4, leading: bool| -> Option<W> {
        let cy = (f.1 + f.3) / 2.0;
        let on_line = |w: &W| { let w = w.r(); let (y, lh) = (w.y.unwrap(), w.lh.unwrap()); y - 0.1 * lh <= cy && cy <= y + lh };
        let pool: Vec<&W> = if leading { heads.values().collect() } else { words.iter().collect() };
        let cands: Vec<&W> = pool.into_iter().filter(|w| {
            let x = w.r().x.unwrap();
            f.2 <= x + 0.5 && x - f.2 <= 3.0 * h && on_line(w)
        }).collect();
        let w = py::min_by_key(cands.into_iter(), |w| w.r().x.unwrap() - f.2)?;
        // a mark that starts the page's line stands level with its word, not with a word to its left on its line - the
        // square that ends a proof, set on the baseline of the proof's last line at the right edge of the left layout
        // column, its middle 0.45 pt from the middle of the ink of »batch.« and 4.75 from »A.«'s, became the bullet of
        // the heading across the gutter, »A. Experimental Setup«, and tipped the two layout columns into a table; a
        // legend's swatches stand level with their labels' ink, whatever tick of the chart's axis stands on their line
        // far to the left - »6« 2.0 pt off, »Indv.,« 0.3
        let off = |v: &W| {
            let v = v.r();
            match v.box_ {
                Some(k) => ((k.1 + k.3) / 2.0 - cy).abs(),
                None => (v.y.unwrap() + v.lh.unwrap() / 2.0 - cy).abs(),
            }
        };
        if leading && words.iter().any(|v| v.r().r.unwrap() <= f.0 + 0.5 && on_line(v) && off(v) < off(w)) {
            return None;
        }
        if !leading && words.iter().any(|v| v.id() != w.id() && on_line(v) && f.0 - 3.0 * h <= v.r().r.unwrap() && v.r().r.unwrap() <= f.0 + 0.5) {
            return None;
        }
        Some(w.clone())
    };
    let lone: Vec<usize> = small.iter().copied().filter(|&k| alone(k)).collect();
    let mut line_of: HashMap<usize, Option<W>> = lone.iter().map(|&k| (k, head_of(figures[k], true))).collect();
    // a mark before a word that is not the first of the page's line is a bullet only when another mark at its x is too:
    // a list, not a mark in a figure, a callout's dot or a legend's swatch The mark touches a drawn rule: the dot at
    // the end of a callout's leader line.
    let on_rule = |f: Box4| {
        let (hs, vs) = rules.unwrap();
        hs.iter().any(|&(y, x0, x1)| x0 - 0.5 * h <= f.2 && f.0 <= x1 + 0.5 * h && f.1 - 0.5 * h <= y && y <= f.3 + 0.5 * h)
            || vs.iter().any(|&(x, y0, y1)| y0 - 0.5 * h <= f.3 && f.1 <= y1 + 0.5 * h && f.0 - 0.5 * h <= x && x <= f.2 + 0.5 * h)
    };
    // The mark touches a larger drawing without standing inside it: a colour bar's tick. A bullet inside a panel stands
    // inside the panel's fill.
    let by_drawing = |f: Box4| {
        figures.iter().any(|&g| (g.2 - g.0) * (g.3 - g.1) > (f.2 - f.0) * (f.3 - f.1) && !inside(f, g)
            && g.0 - 0.5 * h <= f.2 && f.0 <= g.2 + 0.5 * h && g.1 - 0.5 * h <= f.3 && f.1 <= g.3 + 0.5 * h)
    };
    let mut inner: HashMap<usize, Option<W>> = HashMap::default();
    for &k in &lone {
        if line_of[&k].is_none() && !(rules.is_some() && on_rule(figures[k])) && !by_drawing(figures[k]) {
            inner.insert(k, head_of(figures[k], false));
        }
    }
    let has_inner = |k: usize| inner.get(&k).is_some_and(|w| w.is_some());
    for &k in &lone {
        let f = figures[k];
        if line_of[&k].is_none() && has_inner(k) && lone.iter().any(|&j| j != k && has_inner(j) && (figures[j].0 - f.0).abs() <= 0.5 * h) {
            line_of.insert(k, inner[&k].clone());
        }
    }
    let mut marks: HashMap<u64, Box4> = HashMap::default();
    for &k in &lone {
        let f = figures[k];
        let Some(w) = line_of[&k].clone() else { continue };
        if lone.iter().any(|&j| (figures[j].0 - f.0).abs() <= 0.5 * h && line_of[&j].is_none()) {
            continue;
        }
        if marks.get(&w.id()).is_none_or(|m| f.2 > m.2) {
            marks.insert(w.id(), f);
        }
    }
    if marks.is_empty() {
        return words;
    }
    let mut out = vec![];
    for w in words {
        if let Some(&(l, b, r, t)) = marks.get(&w.id()) {
            let p = {
                let w = w.r();
                RawWord { x: Some(l), r: Some(r), text: Some(DRAWN_BULLET.into()), cw: r - l, link: None, font: None, weight: None,
                          italic: None, drawn: Some(true), style: Some(IndexMap::default()), strike_y: None, inline: Some(vec![]),
                          glyph_spans: None, box_: Some((l, b, r, t)), field: None, ..w.copy() }
            };
            out.push(Rec::new(p));
            w.w().sol = Some(false);
        }
        out.push(w);
    }
    out
}

/// The images a box written as one image is made of (images_of, inline_images): the SHA-256 of each image drawn
/// within it (Drawing.sha256), in the order the page draws them, each once. Images that touch are one, their box the
/// box around theirs (tiles), so each lies within it. They are tiled apart: the images that cover the page are one
/// image under all the others (ground), whose box holds them all, and a drawn bullet is no image (bullets) - an image
/// that covers the page is made of those that do, any other of those that do not.
pub fn sha256_in(k: Box4, drawn: &[(Box4, String, bool)], bullets: &[Box4]) -> Vec<String> {
    let within = |b: &Box4| k.0 - 1e-6 <= b.0 && b.2 <= k.2 + 1e-6 && k.1 - 1e-6 <= b.1 && b.3 <= k.3 + 1e-6;
    let ground = drawn.iter().any(|(b, _, g)| *g && within(b));
    let mut out: Vec<String> = vec![];
    for (b, s, g) in drawn {
        if *g == ground && within(b) && !bullets.contains(b) && !out.contains(s) {
            out.push(s.clone());
        }
    }
    out
}

/// Images that touch each other within a glyph height h are one image: a figure in tiles, a picture cut into strips.
/// But a rule drawn between two of them, in the air between them or along the edge where they meet, parts them
/// (horizontals, verticals: the page's rules): the screenshots in the rows of a drawn table, one under the other, 0.3
/// to 5 pt apart with the rule between the rows there, are one in each row. Boxes (l, b, r, t).
pub fn tiles(bs: &[Box4], h: f64, horizontals: &[Rule], verticals: &[Rule]) -> Vec<Box4> {
    // the air between a and b on one axis, from the end of the one to the start of the other, and the stretch both
    // cover on the other axis. Each of the two is larger than a glyph both ways: the strips a shading is drawn in, a
    // tenth of a point high, with its hairlines between them, are one image
    let parted = |a: &Box4, b: &Box4| -> bool {
        let large = |k: &Box4| k.2 - k.0 > h && k.3 - k.1 > h;
        let across = |lo: f64, hi: f64, s0: f64, s1: f64, rules: &[Rule]| {
            rules.iter().any(|&(at, r0, r1)| lo - 1.0 <= at && at <= hi + 1.0 && r0 <= s0 + 1.0 && s1 - 1.0 <= r1)
        };
        if !large(a) || !large(b) {
            return false;
        }
        let (x0, x1) = (py::max(a.0, b.0), py::min(a.2, b.2));
        let (y0, y1) = (py::max(a.1, b.1), py::min(a.3, b.3));
        let over = |lo: f64, hi: f64| if lo <= hi { None } else { Some((hi, lo)) };
        over(py::max(a.1, b.1), py::min(a.3, b.3)).is_some_and(|(lo, hi)| x0 < x1 && across(lo, hi, x0, x1, horizontals))
            || over(py::max(a.0, b.0), py::min(a.2, b.2)).is_some_and(|(lo, hi)| y0 < y1 && across(lo, hi, y0, y1, verticals))
    };
    let mut out: Vec<Box4> = vec![];
    for &b in bs {
        let mut b = b;
        let mut grown = true;
        // grown, it can touch one it did not touch before
        while grown {
            grown = false;
            for k in out.clone() {
                if b.0 - h < k.2 && k.0 - h < b.2 && b.1 - h < k.3 && k.1 - h < b.3 && !parted(&b, &k) {
                    b = (py::min(b.0, k.0), py::min(b.1, k.1), py::max(b.2, k.2), py::max(b.3, k.3));
                    let at = out.iter().position(|x| *x == k).unwrap();
                    out.remove(at);
                    grown = true;
                }
            }
        }
        out.push(b);
    }
    out
}

/// The point (x, y) is inside the shape (ground_of): its subpaths as polygons, filled by the even-odd rule, or else
/// by the nonzero winding rule.
pub fn painted_at(shape: &(Vec<Vec<Pt>>, bool), x: f64, y: f64) -> bool {
    let (polys, even_odd) = shape;
    let (mut crossings, mut winding) = (0i64, 0i64);
    for poly in polys {
        for (k, &(x0, y0)) in poly.iter().enumerate() {
            let (x1, y1) = poly[(k + 1) % poly.len()];
            if (y0 <= y) != (y1 <= y) && x0 + (y - y0) * (x1 - x0) / (y1 - y0) > x {
                crossings += 1;
                winding += if y1 > y0 { 1 } else { -1 };
            }
        }
    }
    if *even_odd { crossings % 2 == 1 } else { winding != 0 }
}

/// The ground a word stands on, marked in its style as its colour, None on the paper and True where it has no one
/// colour. A word stands on what is painted last at three points at the middle of its lower case: in the middle of the
/// word and in the air just before and after it, a tenth of a line height out (a white panel over a coloured band).
/// Where the three stand on one colour, opaque, the word stands on that colour; where they do not, the word stands over
/// an edge, or on an image, a shading or a fill seen through, and its ground has no one colour. White is the paper's: a
/// white cell that ends at its text, its neighbour the paper, is no edge. What paints is the shape inside its clip, not
/// its box: a frame drawn as a ring paints its edge, not what it rings, and a rounded panel paints its inside. A ground
/// paints the air around the word too: the word's own letters drawn as shapes under it are not what it stands on. A
/// rule is no ground, and what covers the page is the paper (drawing_of), wherever it is painted: white text on a teal
/// panel stands on teal, black text on white paper on none.
pub fn word_fills(words: &[W], grounds: &[GroundBox]) {
    if grounds.is_empty() {
        return;
    }
    for g in words {
        let mut w = g.w();
        if py::strip(w.text.as_deref().unwrap()).is_empty() || w.rot.is_some_and(|r| r != 0.0) {
            continue;
        }
        let lh = match w.lh { Some(v) if v != 0.0 => v, _ => 1.0 };
        let (wx, wr, wy) = (w.x.unwrap(), w.r.unwrap(), w.y.unwrap());
        let out = 0.1 * lh;
        let cy = wy + 0.3 * lh;
        let mut on: Vec<Value> = vec![];
        for x in [wx - out, (wx + wr) / 2.0, wr + out] {
            let col = grounds.iter().rev().find(|(l, b, r, t, _, shape)| {
                *b <= cy && cy <= *t && *l <= x && x <= *r && shape.iter().all(|s| painted_at(s, x, cy))
            }).map(|g| g.4.clone());
            let v = match col {
                None | Some(Ground::Paper) => Value::None,
                Some(Ground::Col((255, 255, 255))) => Value::None,
                Some(Ground::Col(c)) => Value::Colour(c),
                Some(Ground::Mixed) => Value::Bool(true),
            };
            if !on.contains(&v) {
                on.push(v);
            }
        }
        let style = w.style.as_mut().expect("a word with a style");
        let n: i64 = style.get("background-color").map(|c| c.values().sum()).unwrap_or(0);
        let v = if on.len() == 1 { on.pop().unwrap() } else { Value::Bool(true) };
        style.insert("background-color", IndexMap::from_iter([(v, n)]));
    }
}

/// What a decoration shows on: [(rule, kind, run)] -> {(rule, kind): whether it is drawn on the text} (page_words).
pub type Shown<'a> = &'a dyn Fn(&[(Rule, &'static str, Vec<W>)]) -> HashMap<(RuleKey, &'static str), bool>;

/// x a word's band (under_band): an underline stands at most this far under the baseline of the words it underlines
const UNDER_DEPTH: f64 = 0.17;

/// The height an underline's place under a word's baseline is measured in: its line height, and at least the size it is
/// drawn in. A font's box can be lower than its type: Word's own PDF export writes a cut box for Arial and Times New
/// Roman bold, 0.94 and 0.90 of the size, and draws their underline where it draws it under every text, 0.16 of the
/// size under the baseline - 0.17 to 0.18 of that box: »Question 1«, »Aufgabe 1«.
fn under_band(w: &RawWord) -> f64 {
    let lh = w.lh.unwrap();
    match w.size {
        Some(s) if s > lh => s,
        _ => lh,
    }
}

/// A piece of a line drawn on the page that may decorate text: its line (y, x0, x1), its thickness and its colour, and
/// whether it is a line in its own right - a rule of the layout (drawing.horizontals) or a line stroked thicker than a
/// rule (drawing.lines) - or a stroke too short to be one on its own (strokes).
pub type LinePiece = (Rule, f64, Option<Colour4>, bool);

/// Text-sized horizontal rules are decorations, and so are the lines their pieces make (skipped_ink). An underline is
/// near the baseline (-0.05..UNDER_DEPTH of the words' band below, under_band); a strike crosses the word's letters in
/// the middle half of their height, between a quarter and three quarters of the way up from the baseline to the median
/// top of its letters and digits (strike_y). A font sets its strike at one height over the baseline whatever the
/// letters are, under the centre of capitals and digits and over that of letters that hang below the line: the line
/// through the struck rate »$0.3465« stands 0.11 line heights under the centre of its digits, the underline of »(g)«
/// only 0.22 under the centre of its letters. A decoration lies on the glyphs whose middle is on it and marks those,
/// not their whole words (glyphs_on, mark_glyphs), where it cuts a word only where the word's glyphs change
/// (cuts_explained); its ends must match those of the glyphs it marks within half a line height, so a longer table
/// border is no decoration - or run on to where another decoration of the line takes over. Underline and strike are
/// independent booleans; their absence has the same character count as their presence. A word that several decorations
/// of one kind lie on in parts counts the glyphs they lie on together: a redline underlines »(1A)« in three pieces, »(«
/// and »A« in the line's teal and the inserted »1« in the darker blue it is set in. A decoration is drawn on the text
/// where the page shows it, and a strike lies over the text it strikes (shown: [(rule, kind, run)] -> {(rule, kind):
/// whether it is drawn on the text}, page_words): a line drawn in the colour of what it is drawn on decorates nothing,
/// nor does one the text is drawn over in another colour, and it is no rule in the layout either. The decorations are
/// returned.
pub fn word_decorations(words: &[W], pieces: &[LinePiece], shown: Option<Shown>) -> Vec<Rule> {
    let mut decorations: Vec<Rule> = vec![];
    let mut found: Vec<(Rule, &'static str, Vec<W>)> = vec![];
    // for each found, the glyphs of each of its words the rule lies on, None for the whole word
    let mut lying_on: Vec<Vec<Option<Vec<bool>>>> = vec![];
    // (rule, kind, tol, [(word, the glyphs it lies on or None for the whole word)]) of the rules that may decorate,
    // and the line each is of
    let mut candidates: Vec<Candidate> = vec![];
    // for each candidate, whether it is a strike drawn for the glyphs it lies on: it may cut a word where nothing changes
    let mut fitted: Vec<bool> = vec![];
    let mut line_of: Vec<usize> = vec![];
    // for each candidate, the baseline of its words, its line's thickness, its words' band height, and the middles
    // of the first and the last glyph on its line of any word there (met)
    let mut placed: Vec<(f64, f64, f64, (f64, f64))> = vec![];
    // for each candidate, the glyphs of every word on its baseline, as (l, r): where the words beside its own end
    let mut beside_glyphs: Vec<Vec<(f64, f64)>> = vec![];
    let lines = skipped_ink(words, pieces);
    for (n, &(rule, _, _, thick, _)) in lines.iter().enumerate() {
        let (y, x0, x1) = rule;
        for kind in ["underline", "line-through"] {
            let distance = |w: &RawWord| {
                let target = if kind == "underline" { w.y } else { w.strike_y };
                target.map(|t| t - y)
            };
            let mut near: Vec<W> = vec![];
            // the words of signs alone under the line, which have no letters or digits to give a strike its height, and
            // the words a strike lies on, between their baseline and the top of their letters, but not near the middle
            let mut signs: Vec<W> = vec![];
            let mut beside: Vec<W> = vec![];
            for g in words {
                let w = g.r();
                if w.rot.is_some_and(|r| r != 0.0) || yes(w.drawn) || !(w.r.unwrap() > x0 && w.x.unwrap() < x1) {
                    continue;
                }
                let Some(d) = distance(&w) else {
                    if w.y.is_some() && w.lh.is_some() {
                        signs.push(g.clone());
                    }
                    continue;
                };
                let near_line = if kind == "underline" {
                    let band = under_band(&w);
                    -0.05 * band <= d && d <= UNDER_DEPTH * band
                } else {
                    d.abs() <= 0.5 * (w.strike_y.unwrap() - w.y.unwrap())
                };
                if near_line {
                    near.push(g.clone());
                } else if kind == "line-through" && d.abs() < w.strike_y.unwrap() - w.y.unwrap() {
                    beside.push(g.clone());
                }
            }
            if near.is_empty() {
                continue;
            }
            let base = py::min_by_key(near.iter(), |w| distance(&w.r()).unwrap().abs()).unwrap().r().y.unwrap();
            let tol = 0.5 * py::median(near.iter().map(|w| w.r().lh.unwrap()));
            // the words on its line: those near it on the baseline it is nearest to, the words of signs alone on that
            // baseline, which stand where the words beside them stand - a bullet, »$«, »--«: the strike through a
            // list's item from its bullet on, through »5,109 $« in a struck column of figures - and the words there a
            // strike lies on, over their letters: a font sets its strike at one height over the baseline whatever the
            // letters are. PowerPoint strikes a line of 18 pt at 0.38 of its size, through the middle of »NAIC« and
            // over the top of »not subject to open records laws«, a bill in Letter Gothic at 0.47, through »in« and
            // »shall« and over the top of »no event«. A line over the words is no strike of theirs: the table's rule
            // through a figure »2« of 174 pt, whose baseline the line of 12 pt beside it shares
            let on_line: Vec<&W> = near.iter().chain(&signs).chain(&beside).filter(|g| (g.r().y.unwrap() - base).abs() <= 0.05 * g.r().lh.unwrap()).collect();
            // the middles of the glyphs on the line it lies on, of every word there
            let lying: Vec<f64> = on_line.iter().flat_map(|g| {
                let w = g.r();
                match (glyphs_on(&w, x0, x1), w.glyph_spans.as_ref()) {
                    (Some(on), Some(spans)) => spans.iter().zip(on).filter(|(_, o)| *o).map(|(s, _)| (s.l + s.r) / 2.0).collect(),
                    _ => vec![(w.x.unwrap() + w.r.unwrap()) / 2.0],
                }
            }).collect();
            let into = |w: &RawWord| w.r.unwrap() > x0 + tol && w.x.unwrap() < x1 - tol;
            // a line no word reaches into so far, and a line of strokes alone, too short to be a rule, decorates the
            // glyphs it lies on only where its ends stand at the ends of their advances, within noise (EDGE_NOISE x
            // their band's height), and it is drawn in their colour - where it cuts a word, the word's glyphs change
            // there as any cut needs (cuts_explained): Word draws an underline and a strike over the advances of the
            // characters it marks, in their colour, so the two red strokes on a red struck and underlined »6« are as
            // wide as its advance to a fiftieth of a point, and the red stroke over the old capital of »~~F~~farmer«,
            // the new small letter underlined in blue, is as wide as the »F« - where a fraction's bar stands 2.3 pt
            // inside its numerator's advance (»１６« over »３«), and the blue strokes of a plot pass under the black
            // labels in 1.5 pt drawn over it, some of them as wide as a label's advance A line some word reaches into
            // by more than tol marks every word on its line it lies on, whole or in part, out to its ends, as it marks
            // glyphs: the comma of »year,«, whose letters are underlined once and the comma twice, the double line
            // going on under »except as«; a short word at its end as any other, the »a« a struck line ends with, the
            // »1« of an underlined »Aufgabe 1«
            let (_, _, ref line_rules, _, line_colour) = lines[n];
            let run: Vec<W> = if !line_rules.is_empty() && on_line.iter().any(|g| into(&g.r())) {
                on_line.into_iter().filter(|g| {
                    let w = g.r();
                    into(&w) || glyphs_on(&w, x0, x1).is_some_and(|on| on.contains(&true))
                }).cloned().collect()
            } else {
                let on: Vec<(&W, Option<Vec<bool>>)> = on_line.iter().map(|g| (*g, glyphs_on(&g.r(), x0, x1))).collect();
                // the glyphs it lies on, of every word there; a word whose glyphs are not known as they stand takes none
                let lying: Option<Vec<GlyphSpan>> = on.iter().map(|(g, o)| o.as_ref().map(|o| {
                    g.r().glyph_spans.clone().unwrap_or_default().into_iter().zip(o.clone()).filter(|(_, x)| *x).map(|(s, _)| s).collect::<Vec<_>>()
                })).collect::<Option<Vec<_>>>().map(|v| v.concat());
                let coloured = |spans: &[GlyphSpan]| line_colour.is_some_and(|c| spans.iter().all(|s| s.colour == Some((c.0, c.1, c.2))));
                let noise = EDGE_NOISE * 2.0 * tol;
                match lying {
                    Some(s) if !s.is_empty() && coloured(&s) && (py::min_of(s.iter().map(|g| g.al)) - x0).abs() <= noise
                        && (py::max_of(s.iter().map(|g| g.ar)) - x1).abs() <= noise => {
                        on.iter().filter(|(_, o)| o.as_ref().is_some_and(|o| o.contains(&true))).map(|(g, _)| (*g).clone()).collect()
                    }
                    _ => vec![],
                }
            };
            // a word is decorated in the glyphs the rule lies on: »if« of »[if« struck, not its bracket, »2024« of
            // »2024April« struck and »April« underlined, the old date and the new one set with no space between
            let parts: Vec<(W, Option<Vec<bool>>)> = run.iter().filter_map(|g| match glyphs_on(&g.r(), x0, x1) {
                Some(on) if !on.contains(&true) => None,
                Some(on) if !on.contains(&false) => Some((g.clone(), None)),
                on => Some((g.clone(), on)),
            }).collect();
            // a strike drawn for the glyphs it lies on: its ends stand at the ends of their advances, within noise, and
            // it is in their colour - Word strikes the characters it deletes over their advances, also where the
            // insertion beside them is set as they are, or there is none: »community~~-based~~«, »~~(f)~~(e)«. A line
            // under letters as wide as their advances may be the table's: the rule under a column's head, drawn in
            // pieces as wide as its digits
            let fits = kind == "line-through" && {
                let lying: Option<Vec<GlyphSpan>> = parts.iter().map(|(g, on)| g.r().glyph_spans.clone().map(|spans| match on {
                    Some(on) => spans.into_iter().zip(on.clone()).filter(|(_, x)| *x).map(|(s, _)| s).collect::<Vec<_>>(),
                    None => spans,
                })).collect::<Option<Vec<_>>>().map(|v| v.concat());
                let noise = EDGE_NOISE * 2.0 * tol;
                lying.is_some_and(|s| !s.is_empty() && line_colour.is_some_and(|c| s.iter().all(|g| g.colour == Some((c.0, c.1, c.2))))
                    && (py::min_of(s.iter().map(|g| g.al)) - x0).abs() <= noise && (py::max_of(s.iter().map(|g| g.ar)) - x1).abs() <= noise)
            };
            // its decorated glyphs reach its ends, or fall short of an end that may meet another decoration (met)
            if glyph_ends(&parts).is_some_and(|(lo, hi)| lo >= x0 - tol && hi <= x1 + tol) {
                candidates.push((rule, kind, tol, parts));
                fitted.push(fits);
                line_of.push(n);
                placed.push((base, thick, 2.0 * tol, (py::min_of(lying.iter().copied()), py::max_of(lying.iter().copied()))));
                beside_glyphs.push(words.iter().filter(|g| {
                    let w = g.r();
                    !w.rot.is_some_and(|r| r != 0.0) && !yes(w.drawn) && w.y.zip(w.lh).is_some_and(|(y, lh)| (y - base).abs() <= 0.05 * lh)
                }).flat_map(|g| {
                    let w = g.r();
                    match w.glyph_spans.as_ref() {
                        Some(spans) => spans.iter().map(|s| (s.l, s.r)).collect::<Vec<_>>(),
                        None => vec![(w.x.unwrap(), w.r.unwrap())],
                    }
                }).collect());
            }
        }
    }
    // a decoration cuts a word only where its glyphs change (cuts_explained); a word it would cut elsewhere counts
    // whole, and its ends must then match the decoration's as they did: the lines of a picture behind a heading cross
    // »CityCenter« and »iconic« at the height of a strike and of an underline and end inside their letters - and
    // another decoration explains a cut only while it decorates itself: the pieces of an underline broken around the
    // letters that hang below it do not hold each other up
    let explained = |i: usize, alive: &[bool]| -> Vec<(W, Option<Vec<bool>>)> {
        candidates[i].3.iter().map(|(g, on)| (g.clone(), on.clone().filter(|on| fitted[i] || cuts_explained(g, on, i, &candidates, alive)))).collect()
    };
    // - and its ends match those of the glyphs it marks within tol, or an end runs on past them through the air to
    // where another decoration of the line begins or ends, that matches its glyphs there: one underline goes on in
    // another look, the double line under »accrued by the manufacturer for the model year.« on over the two spaces to
    // the single one under »Medium-duty fleet average«. The two meet where they are no further apart than the thicker
    // is thick, on one baseline, and no glyph of the line lies on the air it runs on through A line begins as well
    // where the spaces typed before its first word begin, within noise (EDGE_NOISE x the band's height): Word
    // underlines and strikes the spaces a cell's text begins with, »    Frame«, »      BV« and »    Brick« in the head
    // of a struck rate table. And an end stands as well at the glyph beside the words it marks, the last one before
    // them or the first one after them on their baseline, within noise and half its thickness, the cap its ink reaches
    // past the point it is drawn to: Word and a legislature's typesetter strike and underline the space a run begins or
    // ends with, as wide as justification sets it - »state ~~health care~~ healthcare«, struck from the end of »state«
    // over 7.4 pt, »An ~~activated~~ overlapping«, struck on to the start of »overlapping«. A space, not a gutter: the
    // glyph beside stands no farther from the words than their band is high (2 x tol) - the spaces of those pages are
    // 0.54 to 0.69 of it - where a cell's bottom edge runs on through the gutter to the »$« of the next cell, 161 pt
    // past »Cash and cash equivalents, end of year«, and the top edge of a row's grey band 75 pt past »Operating
    // income«
    let n = candidates.len();
    let mut alive = vec![true; n];
    loop {
        let parts: Vec<Vec<(W, Option<Vec<bool>>)>> = (0..n).map(|i| if alive[i] { explained(i, &alive) } else { vec![] }).collect();
        let ends: Vec<Option<(f64, f64)>> = parts.iter().map(|p| glyph_ends(p)).collect();
        let typed_before = |i: usize, lo: f64, x0: f64| {
            let noise = EDGE_NOISE * 2.0 * candidates[i].2;
            parts[i].iter().any(|(g, on)| {
                let w = g.r();
                w.x == Some(lo) && on.as_ref().is_none_or(|on| on.first() == Some(&true)) && w.typed_from.is_some_and(|f| (f - x0).abs() <= noise)
            })
        };
        let fits = |i: usize| -> (bool, bool) {
            let ((_, x0, x1), _, tol, _) = candidates[i];
            ends[i].map_or((false, false), |(lo, hi)| {
                let reach = EDGE_NOISE * 2.0 * tol + placed[i].1 / 2.0;
                let mid = |e: &(f64, f64)| (e.0 + e.1) / 2.0;
                let before = beside_glyphs[i].iter().filter(|e| mid(e) < lo).map(|e| e.1).fold(None, |m: Option<f64>, r| Some(m.map_or(r, |m| py::max(m, r))))
                    .filter(|r| lo - r <= 2.0 * tol);
                let after = beside_glyphs[i].iter().filter(|e| mid(e) > hi).map(|e| e.0).fold(None, |m: Option<f64>, l| Some(m.map_or(l, |m| py::min(m, l))))
                    .filter(|l| l - hi <= 2.0 * tol);
                ((lo - x0).abs() <= tol || typed_before(i, lo, x0) || before.is_some_and(|r| (r - x0).abs() <= reach),
                 (hi - x1).abs() <= tol || after.is_some_and(|l| (l - x1).abs() <= reach))
            })
        };
        let met = |i: usize, at: f64, start: bool| {
            let (base, thick, lh, _) = placed[i];
            (0..n).any(|j| j != i && ends[j].is_some() && (placed[j].0 - base).abs() <= 0.05 * lh && {
                let (_, jx0, jx1) = candidates[j].0;
                if start { (jx1 - at).abs() <= py::max(thick, placed[j].1) && fits(j).1 } else { (jx0 - at).abs() <= py::max(thick, placed[j].1) && fits(j).0 }
            })
        };
        let next: Vec<bool> = (0..n).map(|i| {
            let Some((lo, hi)) = ends[i] else { return false };
            let ((_, x0, x1), ..) = candidates[i];
            let (first, last) = placed[i].3;
            let (start, end) = fits(i);
            (start || lo > x0 && first >= lo && met(i, x0, true)) && (end || hi < x1 && last <= hi && met(i, x1, false))
        }).collect();
        if next == alive {
            break;
        }
        alive = next;
    }
    for (i, (_, kind, _, _)) in candidates.iter().enumerate() {
        if !alive[i] {
            continue;
        }
        let parts = explained(i, &alive);
        let (_, key, ref rules, ..) = lines[line_of[i]];
        for r in rules {
            if !decorations.contains(r) {
                decorations.push(*r);
            }
        }
        found.push((key, *kind, parts.iter().map(|p| p.0.clone()).collect()));
        lying_on.push(parts.into_iter().map(|p| p.1).collect());
    }
    let seen = match shown { Some(f) if !found.is_empty() => f(&found), _ => HashMap::default() };
    // the glyphs of each word that the decorations of one kind lie on, all of them together
    let mut marked: HashMap<(u64, &'static str), Vec<bool>> = HashMap::default();
    for ((rule, kind, run), ons) in found.iter().zip(&lying_on) {
        if !seen.get(&(rule_key(*rule), *kind)).copied().unwrap_or(true) {
            continue;
        }
        let bit = if *kind == "underline" { UNDERLINE } else { STRIKE };
        for (g, on) in run.iter().zip(ons) {
            let id = g.id();
            let mut w = g.w();
            let spans = w.glyph_spans.clone();
            let style = w.style.as_mut().expect("a word with a style");
            let n: i64 = style.get(*kind).map(|c| c.values().sum()).unwrap_or(0);
            match (on, &spans) {
                (Some(on), Some(spans)) => {
                    let all = marked.entry((id, *kind)).or_insert_with(|| vec![false; on.len()]);
                    for (a, o) in all.iter_mut().zip(on) {
                        *a |= *o;
                    }
                    let k = spans.iter().zip(all.iter()).filter(|(s, o)| s.alnum && **o).count() as i64;
                    if n != 0 {
                        let counts = [(Value::Bool(true), k.min(n)), (Value::Bool(false), n - k.min(n))];
                        style.insert(kind, IndexMap::from_iter(counts.into_iter().filter(|c| c.1 > 0)));
                    }
                    if let Some(inline) = w.inline.as_mut() {
                        *inline = mark_glyphs(inline, spans, on, bit);
                    }
                }
                _ => {
                    if let Some(spans) = &spans {
                        marked.insert((id, *kind), vec![true; spans.len()]);
                    }
                    if n != 0 {
                        style.insert(kind, IndexMap::from_iter([(Value::Bool(true), n)]));
                    }
                    if let Some(inline) = w.inline.as_mut() {
                        for run in inline.iter_mut() {
                            run.1 |= bit;
                        }
                    }
                }
            }
        }
    }
    decorations
}

/// The lines the pieces make, each (its line (y, x0, x1), the rule it is known by, the rules of the layout among its
/// pieces, its thickness and its colour), in the order of their first pieces. An underline breaks where the ink of a
/// glyph hangs from its baseline down into it - a browser draws it so, around the tails of »g« and »p«, a comma and a
/// bracket, with air around their ink (skip-ink) - and its pieces are one line: »December 31, 1976
/// (https://www.o=cialgazette.gov.ph/…)« is underlined in eight pieces, broken at »,«, »(«, »p«, »g«, »g«, »p« and »)«,
/// and »GOVPH (/)« in three, broken at »(« and »)«. Pieces in one colour on one line (each one's middle within the
/// other's thickness, as drawn_objects joins pieces) are one line where the air between them lies within the boxes of
/// glyphs that hang into the line, each widened by the line's thickness on either side: the air the browser leaves
/// around the ink reaches up to 0.4 of the line's thickness past the glyph's box there. A glyph hangs into a line that
/// stands under its word's baseline no deeper than an underline does, where its ink reaches under its baseline and
/// below the line's top, each by more than noise (EDGE_NOISE x its height): the round letters that dip a hair under the
/// baseline do not break a line, nor do the digits of a chart's labels in 1.5 pt over the strokes of its plot, which
/// reach a tenth of a point into them. A line is known by its longest rule, so it shows where that rule shows
/// (word_decorations' shown); a stroke alone is a line of its own, and so is a rule.
fn skipped_ink(words: &[W], pieces: &[LinePiece]) -> Vec<(Rule, Rule, Vec<Rule>, f64, Option<Colour4>)> {
    // the glyphs whose ink hangs under their baseline by more than noise, as (l, r, b, t, baseline, band height
    // (under_band))
    let hanging: Vec<(f64, f64, f64, f64, f64, f64)> = words.iter().flat_map(|g| {
        let w = g.r();
        match (w.y, w.lh, w.glyph_spans.as_ref()) {
            (Some(y), Some(_), Some(spans)) if !w.rot.is_some_and(|r| r != 0.0) && !yes(w.drawn) => {
                let band = under_band(&w);
                spans.iter().filter(|s| y - s.b > EDGE_NOISE * (s.t - s.b)).map(|s| (s.l, s.r, s.b, s.t, y, band)).collect()
            }
            _ => vec![],
        }
    }).collect();
    // the air between two pieces of a line at `at`, thick, from x0 to x1, lies within the widened boxes of the glyphs
    // that hang into it
    let bridged = |at: f64, thick: f64, x0: f64, x1: f64| {
        let top = at + thick / 2.0;
        let mut hulls: Vec<(f64, f64)> = hanging.iter().filter(|&&(_, _, b, t, y, band)| {
            at < y && y - at <= UNDER_DEPTH * band && top - b > EDGE_NOISE * (t - b)
        }).map(|&(l, r, ..)| (l - thick, r + thick)).filter(|&(l, r)| l < x1 && r > x0).collect();
        hulls.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut reach = x0;
        for (l, r) in hulls {
            if l <= reach {
                reach = py::max(reach, r);
            }
        }
        reach >= x1
    };
    // the pieces on one line, in one colour
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by(|&i, &j| (colour_key(pieces[i].2), pieces[i].0 .0, i).partial_cmp(&(colour_key(pieces[j].2), pieces[j].0 .0, j))
        .unwrap_or(std::cmp::Ordering::Equal));
    let mut on_lines: Vec<Vec<usize>> = vec![];
    for i in order {
        let joins = on_lines.last().is_some_and(|l| {
            let (f, k) = (&pieces[l[0]], &pieces[i]);
            colour_key(f.2) == colour_key(k.2) && (k.0 .0 - f.0 .0).abs() <= f.1 / 2.0 && (k.0 .0 - f.0 .0).abs() <= k.1 / 2.0
        });
        if joins { on_lines.last_mut().unwrap().push(i) } else { on_lines.push(vec![i]) }
    }
    let mut runs: Vec<Vec<usize>> = vec![];
    for mut line in on_lines {
        line.sort_by(|&i, &j| (pieces[i].0 .1, i).partial_cmp(&(pieces[j].0 .1, j)).unwrap_or(std::cmp::Ordering::Equal));
        let mut run: Vec<usize> = vec![];
        for i in line {
            let joins = run.last().is_some_and(|_| {
                let end = py::max_of(run.iter().map(|&k| pieces[k].0 .2));
                let thick = py::max_of(run.iter().chain([&i]).map(|&k| pieces[k].1));
                let at = pieces[run[0]].0 .0;
                end < pieces[i].0 .1 && bridged(at, thick, end, pieces[i].0 .1)
            });
            if !joins && !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
            run.push(i);
        }
        runs.push(run);
    }
    runs.sort_by_key(|run| run.iter().copied().min());
    runs.into_iter().filter_map(|run| {
        let rules: Vec<Rule> = run.iter().filter(|&&k| pieces[k].3).map(|&k| pieces[k].0).collect();
        if run.len() == 1 {
            let r = pieces[run[0]].0;
            return Some((r, r, rules, pieces[run[0]].1, pieces[run[0]].2));
        }
        let line = (py::median(run.iter().map(|&k| pieces[k].0 .0)), py::min_of(run.iter().map(|&k| pieces[k].0 .1)),
                    py::max_of(run.iter().map(|&k| pieces[k].0 .2)));
        let key = py::max_by_key(rules.iter(), |r| r.2 - r.1).copied().unwrap_or(line);
        Some((line, key, rules, py::max_of(run.iter().map(|&k| pieces[k].1)), pieces[run[0]].2))
    }).collect()
}

/// A rule that may decorate words: (rule, kind, tol, [(word, the glyphs it lies on, None for the whole word)]).
type Candidate = (Rule, &'static str, f64, Vec<(W, Option<Vec<bool>>)>);

/// Where the decorated glyphs of the words begin and end: the glyphs it lies on where it cuts a word, the whole word
/// where not; None where there are none.
fn glyph_ends(parts: &[(W, Option<Vec<bool>>)]) -> Option<(f64, f64)> {
    let ends: Vec<(f64, f64)> = parts.iter().map(|(g, on)| {
        let w = g.r();
        match (on, w.glyph_spans.as_ref()) {
            (Some(on), Some(spans)) => {
                let lying: Vec<&GlyphSpan> = spans.iter().zip(on).filter(|(_, o)| **o).map(|(s, _)| s).collect();
                (py::min_of(lying.iter().map(|s| s.l)), py::max_of(lying.iter().map(|s| s.r)))
            }
            _ => (w.x.unwrap(), w.r.unwrap()),
        }
    }).collect();
    if ends.is_empty() { None } else { Some((py::min_of(ends.iter().map(|e| e.0)), py::max_of(ends.iter().map(|e| e.1)))) }
}

/// A decoration (candidates[i]) cuts the word g, lying on its glyphs `on`, only where the glyphs change: where the
/// glyphs it leaves on that side are no letters or digits (the full stop after a link, the brackets around a struck
/// amount - not the full stop inside a link it underlines in part), or those it lies on on the other side (the comma an
/// inserted clause begins with, underlined after »suspended«), where the glyph before and the one after differ in
/// colour or look (a redline's changed letters), or where another decoration that is alive lies on the glyph it leaves
/// (»2024« struck and »April« underlined). Its line ends between letters of one look nowhere else - but for a strike
/// drawn for the glyphs it lies on (word_decorations: fitted).
fn cuts_explained(g: &W, on: &[bool], i: usize, candidates: &[Candidate], alive: &[bool]) -> bool {
    let w = g.r();
    let Some(spans) = w.glyph_spans.as_ref() else { return false };
    let id = g.id();
    let other = |k: usize| candidates.iter().enumerate().any(|(j, c)| {
        j != i && alive[j] && c.0 != candidates[i].0 && c.3.iter().any(|(h, o)| h.id() == id && o.as_ref().is_none_or(|o| o[k]))
    });
    (0..spans.len().saturating_sub(1)).filter(|&k| on[k] != on[k + 1]).all(|k| {
        let out = if on[k] { k + 1 } else { k };
        // the glyphs it leaves on that side, up to the word's end or to the next it lies on
        let left: Vec<usize> = if on[k] {
            (k + 1..spans.len()).take_while(|&j| !on[j]).collect()
        } else {
            (0..=k).rev().take_while(|&j| !on[j]).collect()
        };
        // and those it lies on on the other side, up to the word's end or to the next it leaves
        let kept: Vec<usize> = if on[k] {
            (0..=k).rev().take_while(|&j| on[j]).collect()
        } else {
            (k + 1..spans.len()).take_while(|&j| on[j]).collect()
        };
        let (a, b) = (&spans[k], &spans[k + 1]);
        left.iter().all(|&j| !spans[j].alnum) || kept.iter().all(|&j| !spans[j].alnum) || a.colour != b.colour || a.look != b.look
            || other(out)
    })
}

/// Which of a word's glyphs a rule from x0 to x1 lies on: those whose middle is on it - or None where its glyphs are
/// not known as they stand in its runs (glyph_spans: their bytes add up to its runs' text, its left is the first
/// one's and its right the rightmost one's).
fn glyphs_on(w: &RawWord, x0: f64, x1: f64) -> Option<Vec<bool>> {
    let spans = w.glyph_spans.as_ref()?;
    let inline = w.inline.as_ref()?;
    let bytes: usize = inline.iter().map(|r| r.0.len()).sum();
    let (x, r) = (w.x?, w.r?);
    if spans.is_empty() || spans.iter().map(|s| s.bytes).sum::<usize>() != bytes || spans[0].l != x
        || py::max_of(spans.iter().map(|s| s.r)) != r {
        return None;
    }
    Some(spans.iter().map(|s| x0 <= (s.l + s.r) / 2.0 && (s.l + s.r) / 2.0 <= x1).collect())
}

/// A word's runs with `bit` set on the glyphs `on` names (glyph_spans: the bytes of the runs' text each glyph writes),
/// the runs cut where it starts or stops. A glyph writes its text within one run (inline_runs).
fn mark_glyphs(inline: &Inline, spans: &[GlyphSpan], on: &[bool], bit: i64) -> Inline {
    let mut out: Inline = vec![];
    let (mut k, mut at) = (0, 0);
    for (s, o) in spans.iter().zip(on) {
        if s.bytes == 0 {
            continue;
        }
        let Some((t, bits, target)) = inline.get(k) else { return inline.clone() };
        let Some(piece) = t.get(at..at + s.bytes) else { return inline.clone() };
        let b = if *o { bits | bit } else { *bits };
        match out.last_mut() {
            Some(last) if last.1 == b && last.2 == *target => last.0.push_str(piece),
            _ => out.push((piece.to_string(), b, target.clone())),
        }
        at += s.bytes;
        if at == t.len() {
            k += 1;
            at = 0;
        }
    }
    if k != inline.len() {
        return inline.clone();
    }
    out
}
