//! Figures (step 8b): the axes in a graph (axes_of), text that stands in a drawing as its labels
//! (figures_of and its tests), and the figure above a caption (caption_zones).
use crate::blocks::{Block, Blk};
use crate::drawing::{Drawing, Rule, MARK_SIZE, RULE_THICK};
use crate::geometry::overlaps;
use crate::glyphs::{face, NOISE};
use crate::hidden::WIDE;
use crate::layout::{Box_, Bx, Wd};
use crate::py;
use crate::records::{identical, one_of, Rec, F};
use crate::unicode;
use crate::maps::IndexMap;
use crate::maps::HashSet;
use std::sync::OnceLock;

type K4 = (f64, f64, f64, f64);

/// `PLAIN_NUMBER.fullmatch(t)`: a number as it stands on an axis, »1.400.000«, »−3,5«, »12%«, with its unit's sign: a
/// currency's before it, »$2500«, »$1,000«, as a percent's after it.
fn plain_number(t: &str) -> bool {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"\A(?:(?:[−-]\p{Sc}?|\p{Sc}[−-]?)?(\d{1,3}([.,]\d{3})+|\d+([.,]\d+)?)%?)\z").unwrap()).is_match(t)
}

/// `THOUSANDS.fullmatch(t)`: a number written in groups of thousands: »1.400.000«, »1,400,000«, »$1,000«.
fn thousands(t: &str) -> bool {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"\A(?:(?:[−-]\p{Sc}?|\p{Sc}[−-]?)?\d{1,3}([.,]\d{3})+%?)\z").unwrap()).is_match(t)
}

/// A currency's sign alone: »$« set apart from the number it is the unit of, »$ 150«.
fn currency(t: &str) -> bool {
    let mut cs = t.chars();
    matches!((cs.next(), cs.next()), (Some(c), None) if unicode::category(c) == "Sc")
}

/// `float(t)` of a plain number's text: Python reads the digits of any script as their values.
fn float_of(t: &str) -> f64 {
    let ascii: String = t.chars().map(|c| unicode::decimal(c).map(|d| (b'0' + d) as char).unwrap_or(c)).collect();
    ascii.parse().unwrap()
}

/// The axes in a graph: at least three plain numbers on the same baseline (horizontal) or with the same right edge
/// (vertical), whose values stand in an arithmetic series and whose placing is linear in the value - five numbers on a
/// line with the same step and the same distance - with a drawn rule perpendicular to the axis level with each number
/// (a tick or a grid line: level with the number's middle within half a line height, at most WIDE line heights away -
/// on a vertical axis from the number's edge), and where at most half of the numbers have another word close by on the
/// line (at most WIDE line heights away): a running number in a table has its text right after it (»2 SAND, fint -
/// mellem …« in the borehole log). Axes side by side on the same baseline are each their own. Measured on the test
/// documents: 29 axes in the graphs, and without the rule about neighbours the running numbers in the borehole logs'
/// layer table; with it none in tables or text. A number written in groups of thousands is read without them: »500« and
/// »1.000« on one axis are 500 and 1000, not 500 and 1.0, and »1.400.000« is a number. With a drawing's box (side), the
/// axis needs no ticks: the numbers stand along the drawing's edge instead - each at most WIDE line heights outside it,
/// its middle within the edge's extent, and under a horizontal axis no column of numbers - the axes of a plot drawn
/// without ticks. The axis of a chart's bars (past, charts_of) goes on past them: the scale's last steps stand over the
/// tallest bar, »35« and »40« over the bar of 28,7, »73« over the bar of 72 - so every number stands beside the edge,
/// and at least WIDE of them along it. Returns [(box around the numbers and the rules level with them, the numbers)].
pub fn axes_of(words: &[Wd], drawing: &Drawing, side: Option<K4>, past: bool) -> Vec<(K4, Vec<Wd>)> {
    let rules: Vec<K4> = drawing
        .horizontals
        .iter()
        .map(|&(y, x0, x1)| (x0, y, x1, y))
        .chain(drawing.verticals.iter().map(|&(x, y0, y1)| (x, y0, x, y1)))
        .chain(drawing.shapes.iter().chain(&drawing.segments).filter(|t| py::min(t.2 - t.0, t.3 - t.1) <= RULE_THICK).copied())
        .collect();
    let numbers: Vec<Wd> = words.iter().filter(|w| plain_number(&w.r().text) && w.r().degrees == 0.0).cloned().collect();
    let value = |w: &Wd| -> f64 {
        let text = w.r().text.clone();
        let t: String = text.replace('−', "-").chars().filter(|c| unicode::category(*c) != "Sc").collect();
        let t = t.trim_end_matches('%');
        float_of(&if thousands(&text) { t.replace('.', "").replace(',', "") } else { t.replace(',', ".") })
    };
    let mut out = vec![];
    for horizontal in [true, false] {
        let pos = |w: &Wd| if horizontal { (w.r().x + w.r().r) / 2.0 } else { w.r().y };
        // on the same baseline or with the same right edge: within a quarter line height of the one before, not in the
        // same bin of a quarter line height - »500« and »3.500« with a line height of 7.56 fell in another bin than
        // »1.000« with 7.53 at the same right edge
        let edge = |w: &Wd| if horizontal { w.r().y } else { w.r().r };
        let mut groups: Vec<Vec<Wd>> = vec![];
        let mut by_edge = numbers.clone();
        by_edge.sort_by(|a, b| edge(a).partial_cmp(&edge(b)).unwrap());
        for w in by_edge {
            match groups.last_mut() {
                Some(g) if edge(&w) - edge(g.last().unwrap()) <= 0.25 * w.r().lh => g.push(w),
                _ => groups.push(vec![w]),
            }
        }
        for mut v in groups {
            v.sort_by(|a, b| pos(a).partial_cmp(&pos(b)).unwrap());
            let mut i = 0;
            while (i as i64) < v.len() as i64 - 2 {
                let mut j = i + 1;
                let dv = value(&v[j]) - value(&v[i]);
                let dp = pos(&v[j]) - pos(&v[i]);
                while j + 1 < v.len()
                    && dv != 0.0
                    && dp > 0.0
                    && (value(&v[j + 1]) - value(&v[j]) - dv).abs() <= 1e-6 * py::max(dv.abs(), 1.0)
                    && (pos(&v[j + 1]) - pos(&v[j]) - dp).abs() <= 0.1 * dp
                {
                    j += 1;
                }
                if j - i < 2 {
                    i += 1;
                    continue;
                }
                let a: Vec<Wd> = v[i..j + 1].to_vec();
                i = j + 1;
                let level_with = |st: &K4, w: &Wd| -> bool {
                    let w = w.r();
                    let (cx, cy) = ((w.x + w.r) / 2.0, w.y + w.lh / 3.0);
                    if horizontal {
                        return st.2 - st.0 <= RULE_THICK
                            && ((st.0 + st.2) / 2.0 - cx).abs() <= w.lh / 2.0
                            && st.1 - WIDE * w.lh <= cy
                            && cy <= st.3 + WIDE * w.lh;
                    }
                    // a vertical axis: the rule's distance is the air between it and the number, not the number's
                    // middle - the numbers are as wide as they are written, and »400.000« stands 10 pt from its grid
                    // line with the middle 26 pt away
                    st.3 - st.1 <= RULE_THICK
                        && ((st.1 + st.3) / 2.0 - cy).abs() <= w.lh / 2.0
                        && st.0 - WIDE * w.lh <= w.r
                        && w.x <= st.2 + WIDE * w.lh
                };
                let rules_at = |w: &Wd| -> Vec<K4> { rules.iter().filter(|st| level_with(st, w)).copied().collect() };
                let ticks: Vec<Vec<K4>>;
                if let Some((l, b, r, t)) = side {
                    let beside = |w: &Wd| -> bool {
                        let w_ = w.r();
                        // under the drawing, and not at the head of a column of numbers: a table's years over its
                        // values (»2025 2024 2023« under a box)
                        if horizontal {
                            let d = b - (w_.y + w_.lh);
                            return 0.0 <= d
                                && d <= WIDE * w_.lh
                                && !numbers.iter().any(|u| {
                                    let u_ = u.r();
                                    !identical(Some(u), Some(w))
                                        && overlaps(u_.x, u_.r, w_.x, w_.r)
                                        && 0.0 < w_.y - u_.y
                                        && w_.y - u_.y <= WIDE * w_.lh + u_.lh
                                });
                        }
                        let (dl, dr) = (l - w_.r, w_.x - r);
                        0.0 <= dl && dl <= WIDE * w_.lh || 0.0 <= dr && dr <= WIDE * w_.lh
                    };
                    let along = |w: &Wd| -> bool {
                        let w = w.r();
                        if horizontal {
                            let c = (w.x + w.r) / 2.0;
                            return l - w.lh <= c && c <= r + w.lh;
                        }
                        let c = w.y + w.lh / 3.0;
                        b - w.lh <= c && c <= t + w.lh
                    };
                    let alongs = a.iter().filter(|w| along(w)).count();
                    if !a.iter().all(beside) || !(if past { alongs as f64 >= WIDE } else { alongs == a.len() }) {
                        continue;
                    }
                    ticks = a.iter().map(|_| vec![]).collect();
                } else {
                    ticks = a.iter().map(rules_at).collect();
                    if !ticks.iter().all(|t| !t.is_empty()) {
                        continue;
                    }
                }
                let of_a: HashSet<u64> = a.iter().map(|w| w.r().id).collect();
                let neighbour = |w: &Wd| -> bool {
                    let w = w.r();
                    words.iter().any(|u| {
                        let u = u.r();
                        let (d0, d1) = (u.x - w.r, w.x - u.r);
                        !of_a.contains(&u.id)
                            && u.degrees == 0.0
                            && !currency(&u.text)
                            && (u.y - w.y).abs() <= w.lh / 2.0
                            && (0.0 <= d0 && d0 <= WIDE * w.lh || 0.0 <= d1 && d1 <= WIDE * w.lh)
                    })
                };
                if 2 * a.iter().filter(|w| neighbour(w)).count() > a.len() {
                    continue;
                }
                // the numbers of an axis stand alone in their line: with words between two of them they are cells in a
                // table's column, the years over the rows of each year. A number between them is the axis's own, out of
                // step with the others: 65 between 50 and 100, where a curve begins
                let (lo, hi) = if horizontal {
                    (py::min_of(a.iter().map(|w| w.r().y)), py::max_of(a.iter().map(|w| w.r().y + w.r().lh)))
                } else {
                    (py::min_of(a.iter().map(|w| w.r().x)), py::max_of(a.iter().map(|w| w.r().r)))
                };
                let first = pos(&a[0]) + a[0].r().lh / 2.0;
                let last = pos(a.last().unwrap()) - a[0].r().lh / 2.0;
                if words.iter().any(|w| {
                    let u = w.r();
                    let (u0, u1) = if horizontal { (u.y + u.lh / 4.0, u.y + u.lh / 2.0) } else { (u.x, u.r) };
                    u.degrees == 0.0 && !of_a.contains(&u.id) && u.text.chars().any(unicode::isalpha) && overlaps(u0, u1, lo, hi)
                        && first < pos(w) && pos(w) < last && !a.iter().any(|n| (pos(n) - pos(w)).abs() <= n.r().lh / 2.0)
                }) {
                    continue;
                }
                // a rule between a table's rows runs over or under all the words of a row, a grid line starts beside its
                // number, and nothing else stands level with the number on it
                let in_row = |w: &Wd, ts: &[K4]| -> bool {
                    let n = w.r();
                    !horizontal && ts.iter().any(|t| {
                        overlaps(n.x, n.r, t.0, t.2) && words.iter().any(|u| {
                            let u = u.r();
                            !of_a.contains(&u.id) && u.degrees == 0.0 && (u.y - n.y).abs() <= n.lh / 2.0 && overlaps(u.x, u.r, t.0, t.2)
                        })
                    })
                };
                if 2 * a.iter().zip(&ticks).filter(|(w, t)| in_row(w, t)).count() > a.len() {
                    continue;
                }
                // the box is around the numbers and all the rules level with them: ticks and grid lines that show the
                // graph's area
                let ks: Vec<K4> = a
                    .iter()
                    .map(|w| {
                        let w = w.r();
                        (w.x, w.y, w.r, w.y + w.lh)
                    })
                    .chain(ticks.iter().flatten().copied())
                    .collect();
                out.push((
                    (
                        py::min_of(ks.iter().map(|k| k.0)),
                        py::min_of(ks.iter().map(|k| k.1)),
                        py::max_of(ks.iter().map(|k| k.2)),
                        py::max_of(ks.iter().map(|k| k.3)),
                    ),
                    a,
                ));
            }
        }
    }
    out
}

pub fn centres_of(bs: &[Bx]) -> Vec<(f64, f64)> {
    bs.iter()
        .map(|b| {
            let b = b.r();
            ((b.x() + b.r()) / 2.0, if b.turned != 0.0 { (b.baseline() + b.top()) / 2.0 } else { b.baseline() + b.lh() / 2.0 })
        })
        .collect()
}

/// A box's centre is in m.
pub fn holds_text(m: K4, cs: &[(f64, f64)]) -> bool {
    cs.iter().any(|&(x, y)| m.0 <= x && x <= m.2 && m.1 <= y && y <= m.3)
}

/// `is_mark(m, ...)`, where passes is `len(m) > 4 and m[4] is True`: an open, slanted curve passes the text in it.
fn is_mark(m: K4, passes: bool, h: f64, box_centres: &[(f64, f64)], w: f64, hs: f64) -> bool {
    (m.2 - m.0 > MARK_SIZE * h || m.3 - m.1 > MARK_SIZE * h)
        && (passes || !holds_text(m, box_centres))
        && m.2 - m.0 < 0.9 * w
        && m.3 - m.1 < 0.9 * hs // an image across the page's whole width is background
}

/// A rule stands at v, within a rule's thickness, and reaches from lo to hi.
fn on_rule(v: f64, lo: f64, hi: f64, rules: &[Rule]) -> bool {
    rules.iter().any(|&(at, a, b)| (at - v).abs() <= RULE_THICK && a <= lo + RULE_THICK && b >= hi - RULE_THICK)
}

/// Two boxes stand in one column of cells: their left and their right edges are level, within a rule's thickness.
fn one_column(m: K4, k: K4) -> bool {
    (m.0 - k.0).abs() <= RULE_THICK && (m.2 - k.2).abs() <= RULE_THICK
}

/// Two boxes stand in one row of cells: their bottom and their top edges are level, within a rule's thickness.
fn one_row(m: K4, k: K4) -> bool {
    (m.1 - k.1).abs() <= RULE_THICK && (m.3 - k.3).abs() <= RULE_THICK
}

/// An empty cell: a box with text stands at the same height, or the box stands in a grid.
fn empty_cell(m: K4, with_text: &[K4], drawing: &Drawing) -> bool {
    with_text.iter().any(|k| py::min(m.3, k.3) - py::max(m.1, k.1) > py::max(m.3 - m.1, k.3 - k.1) / 2.0)
        || on_rule(m.0, m.1, m.3, &drawing.verticals) && on_rule(m.2, m.1, m.3, &drawing.verticals)
        || on_rule(m.1, m.0, m.2, &drawing.horizontals) && on_rule(m.3, m.0, m.2, &drawing.horizontals)
}

pub fn marks_touch(m: K4, k: K4, h: f64) -> bool {
    m.0 - h < k.2 && k.0 - h < m.2 && m.1 - h < k.3 && k.1 - h < m.3
}

pub fn main_face(bs: &[Bx]) -> Option<String> {
    most_set_in(bs, |f| face(Some(f)))
}

/// The family (heads::family) most of the boxes' letters are set in.
fn main_family(bs: &[Bx]) -> Option<String> {
    most_set_in(bs, |f| crate::heads::family(&face(Some(f))))
}

fn most_set_in(bs: &[Bx], key: impl Fn(&str) -> String) -> Option<String> {
    let mut n: IndexMap<String, usize> = IndexMap::default();
    for b in bs {
        for w in &b.r().words {
            let w = w.r();
            if !w.font.is_empty() && !w.text.is_empty() {
                *n.entry(key(&w.font)).or_default() += w.text.chars().count();
            }
        }
    }
    py::max_by_key(n.iter(), |(_, c)| **c).map(|(f, _)| f.clone())
}

pub fn within_margin(b: &Box_, t: K4, margin: f64) -> bool {
    t.0 - margin <= b.x() && b.r() <= t.2 + margin && t.1 - margin <= b.baseline() && b.top() <= t.3 + margin
}

pub fn in_margin(b: &Box_, k: K4, mg: f64) -> bool {
    k.0 - mg <= b.x() && b.r() <= k.2 + mg && k.1 - mg <= b.baseline() && b.top() <= k.3 + mg
}

pub fn soi_span(x: &Box_) -> (usize, usize) {
    (x.words.iter().map(|w| w.r().soi).min().unwrap(), x.words.iter().map(|w| w.r().soi).max().unwrap())
}

pub fn in_row(x: &Bx) -> bool {
    let xr = x.r();
    if xr.words.is_empty() {
        return false;
    }
    let (x0, x1) = soi_span(&xr);
    let line = xr.line();
    let boxes = line.r().boxes.clone();
    boxes.iter().any(|y| {
        !identical(Some(y), Some(x)) && !y.r().words.is_empty() && {
            let (y0, y1) = soi_span(&y.r());
            y0 == x1 + 1 || x0 == y1 + 1
        }
    })
}

pub fn cell_over(x: &Bx, b: &Bx) -> bool {
    let (xr, br) = (x.r(), b.r());
    in_row(x)
        && in_row(b)
        && xr.lh() <= br.lh() * (1.0 + NOISE)
        && overlaps(xr.x(), xr.r(), br.x(), br.r())
        && 0.0 < xr.baseline() - br.baseline()
        && xr.baseline() - br.baseline() <= WIDE * br.lh()
        && !br.line().r().boxes.iter().any(|y| !identical(Some(y), Some(b)) && overlaps(xr.x(), xr.r(), y.r().x(), y.r().r()))
}

pub fn heading_over(bl: &Block, k: K4, h: f64, out: &[Blk]) -> bool {
    if bl.boxes.len() != 1 {
        return false;
    }
    let b0 = &bl.boxes[0];
    let (base, lh) = (b0.r().baseline(), b0.r().lh());
    k.0 - h <= bl.x()
        && bl.r() <= k.2 + h
        && k.3 - h <= base
        && base <= k.3 + h
        && !b0.r().line().r().boxes.iter().any(|x| {
            !identical(Some(x), Some(b0)) && {
                let (xx, xr) = (x.r().x(), x.r().r());
                xr <= bl.x() && bl.x() <= xr + WIDE * lh || bl.r() <= xx && xx <= bl.r() + WIDE * lh
            }
        })
        && !out.iter().any(|o| o.r().boxes.iter().any(|x| cell_over(x, b0)))
}

pub fn sheet_title(bl: &Block, mid: f64) -> bool {
    py::median(bl.boxes.iter().map(|b| b.r().lh())) >= WIDE * mid
}

pub fn label_after(x: &Bx) -> Option<Bx> {
    let xr = x.r();
    let line = xr.line();
    let boxes = line.r().boxes.clone();
    py::min_by_key(boxes.iter().filter(|y| !identical(Some(*y), Some(x)) && y.r().x() >= xr.r()), |y| y.r().x()).cloned()
}

fn text_between(item: &[Blk], frame: K4, labels: &[Blk], kface: &str, mid: f64, out: &[Blk]) -> bool {
    let (x0, b0, x1, t0) = item_extent(item);
    let stands: Box<dyn Fn(&Block) -> bool>;
    let gap: Option<(f64, f64)>;
    if overlaps(x0, x1, frame.0, frame.2) {
        let (lo, hi) = (py::max(x0, frame.0), py::min(x1, frame.2));
        gap = if t0 <= frame.1 { Some((t0, frame.1)) } else if b0 >= frame.3 { Some((frame.3, b0)) } else { None };
        let g = gap.unwrap_or((0.0, 0.0));
        stands = Box::new(move |x: &Block| overlaps(x.x(), x.r(), lo, hi) && overlaps(x.bottom(), x.top(), g.0, g.1));
    } else if overlaps(b0, t0, frame.1, frame.3) {
        let (lo, hi) = (py::max(b0, frame.1), py::min(t0, frame.3));
        let g = if x1 <= frame.0 { (x1, frame.0) } else { (frame.2, x0) };
        gap = Some(g);
        stands = Box::new(move |x: &Block| overlaps(x.bottom(), x.top(), lo, hi) && overlaps(x.x(), x.r(), g.0, g.1));
    } else {
        return false;
    }
    gap.is_some()
        && out.iter().any(|x| {
            let xr = x.r();
            xr.frame.is_none() && !one_of(x, item) && !xr.boxes.is_empty() && !one_of(x, labels) && {
                let f = main_face(&xr.boxes);
                f.is_some() && (f.as_deref() != Some(kface) || sheet_title(&xr, mid))
            } && stands(&xr)
        })
}

pub fn item_extent(item: &[Blk]) -> K4 {
    (
        py::min_of(item.iter().map(|i| i.r().x())),
        py::min_of(item.iter().map(|i| i.r().bottom())),
        py::max_of(item.iter().map(|i| i.r().r())),
        py::max_of(item.iter().map(|i| i.r().top())),
    )
}

pub fn boxes_meet(t: K4, f: K4) -> bool {
    t.0 < f.2 && f.0 < t.2 && t.1 < f.3 && f.1 < t.3
}

/// A box's four first values as a key: floats compared as Python compares them (0.0 is -0.0).
fn key4(k: K4) -> (F, F, F, F) {
    (F(k.0), F(k.1), F(k.2), F(k.3))
}

/// A drawing found by figures_of: its box, and - where its text is its labels - the margin they stand in and the font
/// they are set in, when it is the drawing's own.
#[derive(Clone, Debug)]
struct Fig {
    k: K4,
    wide: Option<(f64, Option<String>)>,
    /// told by an axis alone: nothing drawn to be measured (Block::unplotted)
    unplotted: bool,
}

/// The boxes of the blocks, in stream order (`sorted((b for e in bls for b in e.boxes), key=lambda b: b.soi)`).
fn boxes_by_soi(bls: &[Blk]) -> Vec<Bx> {
    let mut bs: Vec<Bx> = bls.iter().flat_map(|e| e.r().boxes.clone()).collect();
    bs.sort_by_key(|b| b.r().soi());
    bs
}

/// (8b) The figures: text that stands in a drawing is labels.
///
/// A mark is something drawn - a curve, an arrow, an image - that is larger than a bullet (MARK_SIZE glyph heights) and
/// does not itself hold a word. If it holds words, it is a wrapper around text: the image behind a table, the circles
/// around labels, the box around a page number. Marks that touch each other within a glyph height are one drawing, and
/// a block that stands wholly inside the drawing, a glyph height out to each side, is one of its labels: the numbers on
/// a chart's axes, the fields in a diagram. So is a line just above the drawing - the baseline at most a glyph height
/// above its top, within its width - its title: »Egenlast, tag« with the baseline 2.6 pt above a beam diagram.
///
/// A drawing grows with the frames, rules and images that overlap it - the panels around a diagram's fields, the grid
/// lines and the axes of a chart - when the text in the grown drawing stands in its own font; then its labels are also
/// those that stand WIDE glyph heights outside (the numbers on the axes). A filled field, a frame around the whole
/// sheet and an image across the whole width of the page are not part of it (see the comments in the code).
///
/// A drawing with labels is one block with the drawing's extent (frame). Then it stands in the layout where the drawing
/// stands, and the labels are not mixed with the text beside it. Text beside a drawing is not its label - an icon with
/// »i«, a list beside an image. A drawing without labels is not included: as a block without text, the images in the
/// poster's panels moved the reading order.
///
/// Turned text that stands inside a drawing (rotated: its blocks, turned_blocks) is also its labels: the rotated words
/// in a paper's attention figures. The rest of the turned text stands in the page's layout (read_page).
pub fn figures_of(blocks: &[Blk], drawing: &Drawing, h: f64, rotated: &[Blk]) -> (Vec<Blk>, Vec<Blk>) {
    let boxes: Vec<Bx> = blocks.iter().flat_map(|bl| bl.r().boxes.clone()).collect();
    let box_centres = centres_of(&boxes);
    let (w_, hs) = drawing.page;
    // an open, slanted rule - a line, a polyline, an arrow, a curve in a graph - passes the text in its box and is a
    // mark whatever the box holds: the diagonal in a scatter plot, the curves in a borehole log that hold »Crv« and
    // »Cfv«. A closed shape encloses its text and is a field: curved fields around the text. And a rule that is only
    // horizontal and vertical is a grid: a drawing's title block. Measured on the test documents: open rules with text
    // in the box stand in regions of the expected output 24 times, in tables 3 (the title block) and in text never;
    // closed shapes with text in text 81 times, in regions 5 a box without text - a bar in a bar chart, a field in a
    // legend - is a faint mark: it only becomes a figure when the grown drawing has at least WIDE of them, stands in
    // its own font and has short labels - at most WIDE words per box (bars in Arial on a page in Times). An empty cell
    // in a table - a box at the same height as a box with text, or a box between the rules of a grid, its two sides on
    // drawn rules that reach over it (whose vertical rules go through the whole table) - and a coloured field for
    // decoration are not a figure
    let curve: HashSet<(F, F, F, F)> = drawing.curves.iter().map(|m| key4((m.0, m.1, m.2, m.3))).collect();
    let with_text: Vec<K4> = drawing.shapes.iter().filter(|m| holds_text(**m, &box_centres)).copied().collect();
    let rotated_boxes: Vec<Bx> = rotated.iter().flat_map(|bl| bl.r().boxes.clone()).collect();
    let rotated_centres = centres_of(&rotated_boxes); // a field with rotated text on it is a label's background
    // an axis (axes_of) is a strong mark that holds its own numbers: the graph becomes a figure even when its curves
    // hold labels, and the axes with the numbers belong to it
    let all_words: Vec<Wd> = boxes.iter().flat_map(|b| b.r().words.clone()).collect();
    let mut marks: Vec<(K4, bool)> = vec![];
    // a slice of a pie (drawing::slice) passes the text in its box as well: what it holds is its label, its value and
    // its name, not text it is drawn around
    for m in &drawing.curves {
        let k = (m.0, m.1, m.2, m.3);
        if is_mark(k, m.4 || m.6, h, &box_centres, w_, hs) {
            marks.push((k, false));
        }
    }
    for m in &drawing.images {
        if is_mark(*m, false, h, &box_centres, w_, hs) {
            marks.push((*m, false));
        }
    }
    // fields cut into shapes by a shape in the paper's colour (drawing::shaped) are drawn, as a pie's slices are, and
    // pass the text in them: the names of a pyramid's layers are its labels. However wide, they are no ground of the
    // page: a background is a box (whose bands reach nine tenths across)
    for m in &drawing.shaped {
        if m.2 - m.0 > MARK_SIZE * h || m.3 - m.1 > MARK_SIZE * h {
            marks.push((*m, false));
        }
    }
    let empty: Vec<K4> = drawing
        .shapes
        .iter()
        .filter(|m| {
            !curve.contains(&key4(**m))
                && is_mark(**m, false, h, &box_centres, w_, hs)
                && !empty_cell(**m, &with_text, drawing)
                && !holds_text(**m, &rotated_centres)
        })
        .copied()
        .collect();
    // a row of a table with no text in any of its cells: a cell with text stands in the column of one of them, over or
    // under it. The air between two parts of a table, filled as the rows are, one box per cell. The cells of a row are
    // level: where a box with text overlaps it from another column and is not level with it, the boxes are the parts of
    // stacked bars, each as high as its value
    let mut rows: Vec<K4> = vec![];
    for m in &empty {
        let stacked = || {
            with_text.iter().any(|k| {
                (k.2 <= m.0 || m.2 <= k.0) && py::min(m.3, k.3) - py::max(m.1, k.1) > RULE_THICK && !one_row(*m, *k)
            })
        };
        if !rows.iter().any(|r| one_row(*m, *r)) && with_text.iter().any(|k| one_column(*m, *k)) && !stacked() {
            rows.push(*m);
        }
    }
    marks.extend(empty.into_iter().filter(|m| !rows.iter().any(|r| one_row(*m, *r))).map(|m| (m, true)));
    // the marks drawn to be measured - curves, images, fields, bars - stand before the axes
    let plotted_marks = marks.len();
    for (k, _) in axes_of(&all_words, drawing, None, false) {
        marks.push((k, false));
    }
    let margin = WIDE * h; // the labels': the numbers on the axes stand up to two glyph heights outside
    let mut drawings: Vec<K4> = vec![];
    let mut faint: HashSet<usize> = HashSet::default(); // faint: the drawing is faint marks that only touch - an arrow from a caption
    let mut serial: Vec<usize> = vec![]; // down into a screenshot does not make the image larger. serial: each
    for (n, &(m, s_)) in marks.iter().enumerate() {
        // drawing's own number, the place of the mark it was begun from
        let mut m = m;
        let snapshot: Vec<(K4, usize)> = drawings.iter().copied().zip(serial.iter().copied()).collect();
        for (k, sk) in snapshot {
            if faint.contains(&sk) == s_ && marks_touch(m, k, h) {
                m = (py::min(m.0, k.0), py::min(m.1, k.1), py::max(m.2, k.2), py::max(m.3, k.3));
                // list.index: the first drawing equal to k
                let i = drawings.iter().position(|d| key4(*d) == key4(k)).unwrap();
                drawings.remove(i);
                serial.remove(i);
                faint.remove(&sk);
            }
        }
        drawings.push(m);
        serial.push(n);
        if s_ {
            faint.insert(n);
        }
    }
    let strong: Vec<K4> = drawings.iter().zip(&serial).filter(|(_, sk)| !faint.contains(sk)).map(|(k, _)| *k).collect();
    let kept: Vec<(K4, usize)> = drawings
        .iter()
        .zip(&serial)
        .filter(|(k, sk)| !faint.contains(sk) || !strong.iter().any(|t| marks_touch(**k, *t, h)))
        .map(|(k, sk)| (*k, *sk))
        .collect();
    let mut drawings: Vec<K4> = kept.iter().map(|(k, _)| *k).collect();
    let serial: Vec<usize> = kept.iter().map(|(_, sk)| *sk).collect();
    // an axis without ticks along a drawing's edge is part of the drawing (axes_of with the drawing as edge)
    let mut edge_axes: Vec<K4> = vec![];
    for k in drawings.iter_mut() {
        for (a, _) in axes_of(&all_words, drawing, Some(*k), false) {
            edge_axes.push(a);
            *k = (py::min(k.0, a.0), py::min(k.1, a.1), py::max(k.2, a.2), py::max(k.3, a.3));
        }
    }
    // a drawing grows with everything else drawn that overlaps it - the panels and frames around the labels, grid
    // lines, fills - but not with what stands beside it: the tables by a beam diagram. And only when the text in the
    // grown drawing stands in its own font: the one most of the glyphs inside have is not the one most of the glyphs
    // outside have, and there are at least WIDE boxes to see it on. An inserted figure is set in its own program; a
    // table with a screenshot in a cell and a slide where a logo stands on a coloured field are set in the page's font,
    // and a bullet in Symbol beside a screenshot is one glyph. If all the page's text stands in the drawing - a drawing
    // sheet with its frame - there is no font outside to look at, and then it is the labels when they are short - at
    // most WIDE words per box - and the drawing has many curves: at least one per WIDE boxes (not a slide with a table
    // of crosses on a background image)
    let filled: HashSet<(F, F, F, F)> = drawing.fill.iter().map(|f| key4((f.0, f.1, f.2, f.3))).collect();
    let other: Vec<K4> = drawing
        .shapes
        .iter()
        .chain(&drawing.images)
        .filter(|t| !filled.contains(&key4(**t)))
        .copied()
        .chain(drawing.horizontals.iter().map(|&(y, x0, x1)| (x0, y, x1, y)))
        .chain(drawing.verticals.iter().map(|&(x, y0, y1)| (x, y0, x, y1)))
        .filter(|t| t.2 - t.0 < 0.9 * w_ && t.3 - t.1 < 0.9 * hs) // a frame around the sheet is not the figure's
        .collect();
    let mut figs: Vec<Option<Fig>> = vec![];
    for (k, sk) in drawings.iter().zip(&serial) {
        // the smallest box around k that holds everything drawn that overlaps it (min(t2, v2) >= max(t0, v0) and the
        // same in y, written out as comparisons); what it has taken in is not looked at again
        let (mut v0, mut v1, mut v2, mut v3) = *k;
        let mut rest: Vec<K4> = other.clone();
        loop {
            let mut keep = vec![];
            for &t in &rest {
                let (t0, t1, t2, t3) = t;
                if t2 >= t0 && t2 >= v0 && v2 >= t0 && v2 >= v0 && t3 >= t1 && t3 >= v1 && v3 >= t1 && v3 >= v1 {
                    if t0 < v0 {
                        v0 = t0;
                    }
                    if t1 < v1 {
                        v1 = t1;
                    }
                    if t2 > v2 {
                        v2 = t2;
                    }
                    if t3 > v3 {
                        v3 = t3;
                    }
                } else {
                    keep.push(t);
                }
            }
            if keep.len() == rest.len() {
                break;
            }
            rest = keep;
        }
        let v = (v0, v1, v2, v3);
        // something drawn beside the axes to be measured - a curve, a bar, a field, an image: one of the page's marks
        // in the drawing as it has grown, or a curve of a mark's size whatever its box holds. Where nothing is, the
        // drawing is told by an axis alone (Block::unplotted)
        let within = |m: &K4| overlaps(m.0, m.2, v.0, v.2) && overlaps(m.1, m.3, v.1, v.3);
        let curve_in = drawing.curves.iter().any(|c| (c.2 - c.0 > MARK_SIZE * h || c.3 - c.1 > MARK_SIZE * h) && within(&(c.0, c.1, c.2, c.3)));
        let unplotted = !curve_in && !marks[..plotted_marks].iter().any(|(m, _)| within(m));
        let inner_boxes: Vec<Bx> = boxes.iter().filter(|b| within_margin(&b.r(), v, margin)).cloned().collect();
        let outer_boxes: Vec<Bx> = boxes.iter().filter(|b| !within_margin(&b.r(), v, margin)).cloned().collect();
        let (inner, outer) = (main_face(&inner_boxes), main_face(&outer_boxes));
        let own_face = if inner.is_some() { outer.is_some() && inner != outer } else { false };
        let curves_in = drawing.curves.iter().filter(|mk| v.0 <= mk.0 && mk.2 <= v.2 && v.1 <= mk.1 && mk.3 <= v.3).count();
        let many = WIDE * curves_in as f64 >= inner_boxes.len() as f64;
        let median_words = || py::median(inner_boxes.iter().map(|b| b.r().words.len() as f64));
        let labels_short = if !inner_boxes.is_empty() { median_words() <= WIDE } else { false };
        let short = outer.is_none() && many && labels_short;
        let n_inner = inner_boxes.len() as f64;
        if faint.contains(sk) {
            // faint marks with rotated text inside are also a figure when the rotated text is the drawing's text:
            // labels that stand rotated between the drawn things (drawn as filled fields) - not rotated headings above
            // a table with horizontal text in the cells. When all the faint marks are horizontal lines thinner than a
            // glyph height, they are thick rules between rows. The text by them is their labels only when it is set in
            // a family other than the page's, because the bold of the page's family is still the page's text: »2015 |
            // 2014 | 2013 | Amount | Percent« in Times bold stands over a rule 3 pt thick drawn in seven pieces, over
            // rows in Times. Other faint marks are labelled by text in a face of its own, whatever its family: the
            // boxes of a flowchart labelled in the page's font, and lines that also run up the page, the sides of a
            // diagram
            let faint_in: Vec<K4> = marks.iter().filter(|(m, s_)| *s_ && v.0 <= m.0 && m.2 <= v.2 && v.1 <= m.1 && m.3 <= v.3).map(|(m, _)| *m).collect();
            let lines = faint_in.iter().all(|m| m.3 - m.1 < h && m.2 - m.0 > m.3 - m.1);
            let own = if lines { main_family(&inner_boxes).is_some_and(|f| main_family(&outer_boxes).is_some_and(|g| f != g)) } else { own_face };
            let n = faint_in.len() as f64;
            let n_rotated = rotated_boxes.iter().filter(|b| within_margin(&b.r(), v, margin)).count() as f64;
            if !(n_inner >= WIDE && own && n >= WIDE && median_words() <= WIDE || n >= WIDE && n_rotated >= WIDE && n_rotated >= n_inner) {
                figs.push(None);
                continue;
            }
            if n_rotated >= WIDE && n_rotated >= n_inner {
                figs.push(Some(Fig { k: v, wide: Some((margin, None)), unplotted }));
                continue;
            }
        }
        // the text in its own font is the drawing's labels when they are short, or when they stand among many drawn
        // lines - the boxes and arrows of a flowchart. A text box in its own font with a picture beside it in the frame
        // is neither: its lines are sentences (»Découverte du gisement de gaz de Lacq (France) par la SNPA.«)
        if n_inner >= WIDE && (own_face && (labels_short || many) || short) {
            figs.push(Some(Fig { k: v, wide: Some((margin, if own_face { inner.clone() } else { None })), unplotted }));
        } else {
            figs.push(Some(Fig { k: *k, wide: None, unplotted }));
        }
    }
    let figs: Vec<Fig> = figs.into_iter().flatten().collect();
    let mut out: Vec<Blk> = blocks.to_vec();
    let mut used: Vec<Blk> = vec![];
    for fig in &figs {
        let k = fig.k;
        let mg = fig.wide.as_ref().map(|w| w.0).unwrap_or(h); // a figure in its own font has the wide margin, the others one glyph height
        // a title stands alone above the drawing: if it has a cell close in front of it on the line - a bullet at most
        // WIDE line heights in front - it is an item in a list beside an image, not a table's heading far to the left;
        // and if it has one close after it, it is the bullet - the legend's last square above the graph, with »China«
        // after it. Nor is it the last cell of a column, with the cell of the row before right over it: both stand in
        // rows - each has a box on its line that stream writes right before or after it - and the box over it is set in
        // no larger type and stands over no other box of its line, the baseline at most WIDE line heights higher. A
        // caption over a table is set larger than its heads: »表 2 2« over »加分«, and so is a panel's title over the unit
        // of its axis, »A. Real shocks« over »Percent«. The legend's last value, »– 4,3 %« under »+ 23,0 %«, stands a
        // third of a point above the chart's top grid line. A line over several boxes of the line is no such cell - a
        // table's caption over its heads »Range«, »Midpoint« and »Frequency«, the paragraph's last line over »Beam
        // Properties« and »Egenlast, tag« - and a line is no row because something stands at its height: the note over
        // »Three-Year Graduation Rate« has the side bar's »Awarded in« beside it, the title its »2019-20«
        let mut labels: Vec<Blk> = out
            .iter()
            .filter(|bl| {
                let b = bl.r();
                b.frame.is_none() && (b.boxes.iter().all(|x| in_margin(&x.r(), k, mg)) || heading_over(&b, k, h, &out))
            })
            .cloned()
            .collect();
        // a heading in the drawing's frame is not its label: a block that stands at least WIDE times as tall as the
        // labels' median (if they are fewer than WIDE, the page's glyph height) is the sheet's title (»Bilag 2;
        // Tværsnit konstruktion fra facade« above the drawing)
        let mid = if labels.len() as f64 >= WIDE {
            py::median(labels.iter().flat_map(|bl| bl.r().boxes.iter().map(|b| b.r().lh()).collect::<Vec<_>>()))
        } else {
            h // few: the page's glyph height
        };
        labels.retain(|bl| !sheet_title(&bl.r(), mid));
        // turned text that reaches into the drawing's margin is its label, also where it reaches out of it: the names
        // slanted over a heatmap's columns from its top edge, of which only the short ones stood in its margin, and the
        // years standing under a chart's axis, which stood with the titles of the charts under it
        for bl in rotated {
            let b = bl.r();
            if !one_of(bl, &used) && overlaps(b.x(), b.r(), k.0 - mg, k.2 + mg) && overlaps(b.bottom(), b.top(), k.1 - mg, k.3 + mg) {
                labels.push(bl.clone());
            }
        }
        if labels.is_empty() {
            continue;
        }
        used.extend(labels.iter().filter(|bl| one_of(bl, rotated)).cloned());
        // a figure in its own font also takes the blocks in the same font that reach into it - the names level with the
        // bars, the title above it and the axis name below it - and grows with them. A block reaches WIDE of its own
        // line heights: the figure's text is set in its own size, and its labels stand as far from the drawing as that
        // size sets them - the legend 11 pt under the years in 9 pt Calibri, where WIDE of the page's glyph heights is
        // 10.8 pt. But text that is not the figure's own, standing between the figure and a block, separates them: the
        // panel's title in the page's font between one panel's axis and the next panel's legend (»D. Impact of 25 basis
        // point shock on real export growth«). A drawn bullet has no font: it is neither the figure's text nor other
        // text, so it does not separate, and it goes where the label it stands in front of goes, as one item with it -
        // the legend's marks in front of their labels, not the marks without their labels in another font
        let mut frame = k;
        if let Some((_, Some(kface))) = &fig.wide {
            let mut grown = true;
            while grown {
                grown = false;
                for bl in &out {
                    {
                        let b = bl.r();
                        if b.frame.is_some() || one_of(bl, &labels) || main_face(&b.boxes).as_deref() != Some(kface.as_str()) || sheet_title(&b, mid) {
                            continue;
                        }
                    }
                    // the block with the drawn bullets in front of it is one item
                    let mut item: Vec<Blk> = vec![bl.clone()];
                    for x in &out {
                        let xr = x.r();
                        if xr.frame.is_none()
                            && !xr.boxes.is_empty()
                            && main_face(&xr.boxes).is_none()
                            && !one_of(x, &labels)
                            && xr.boxes.iter().any(|b| {
                                let after = label_after(b);
                                bl.r().boxes.iter().any(|y| identical(after.as_ref(), Some(y)))
                            })
                        {
                            item.push(x.clone());
                        }
                    }
                    let reach = WIDE * py::median(bl.r().boxes.iter().map(|b| b.r().lh()));
                    let (x0, b0, x1, t0) = item_extent(&item);
                    if x0 < frame.2 + reach
                        && x1 > frame.0 - reach
                        && b0 < frame.3 + reach
                        && t0 > frame.1 - reach
                        && !text_between(&item, frame, &labels, kface, mid, &out)
                    {
                        labels.extend(item);
                        grown = true;
                        frame = (py::min(frame.0, x0), py::min(frame.1, b0), py::max(frame.2, x1), py::max(frame.3, t0));
                    }
                }
            }
        }
        out.retain(|bl| !one_of(bl, &labels));
        let bs = boxes_by_soi(&labels);
        out.push(Rec::new(Block { frame: Some(frame), blocks: Some(labels), unplotted: fig.unplotted, ..Block::new(bs) }));
    }
    let mut out = caption_zones(&out, rotated, &mut used, h, drawing);
    // a figure where nothing is drawn but images - no curve, no faint mark, no axis in its frame - is a picture with its
    // text: an image is the sign to look at the page, and it does not make the text by it unintelligible (write)
    let image_keys: HashSet<(F, F, F, F)> = drawing.images.iter().map(|i| key4(*i)).collect();
    let drawn: Vec<K4> = marks.iter().filter(|(m, s_)| *s_ || !image_keys.contains(&key4(*m))).map(|(m, _)| *m).chain(edge_axes).collect();
    let images: Vec<K4> = drawing.images.iter().filter(|i| i.2 - i.0 > MARK_SIZE * h || i.3 - i.1 > MARK_SIZE * h).copied().collect();
    for bl in &out {
        let f = bl.r().frame;
        if let Some(f) = f {
            if images.iter().any(|i| boxes_meet(*i, f)) && !drawn.iter().any(|m| boxes_meet(*m, f)) {
                bl.w().picture = true;
            }
        }
    }
    // a picture's text is all the text in its frame, also a heading that was kept out of a figure's labels as its title
    // (title in the loop above): read as text, it stands where it stands - »Vers un modèle intégré« over the timeline
    // beside the photo, which as a block of its own was read after the picture
    let pictures: Vec<Blk> = out.iter().filter(|b| b.r().picture).cloned().collect();
    for bl in pictures {
        let f = bl.r().frame.unwrap();
        let inside: Vec<Blk> = out
            .iter()
            .filter(|x| {
                let x = x.r();
                x.frame.is_none() && !x.boxes.is_empty() && f.0 - h <= x.x() && x.r() <= f.2 + h && f.1 - h <= x.bottom() && x.top() <= f.3 + h
            })
            .cloned()
            .collect();
        if inside.is_empty() {
            continue;
        }
        out.retain(|x| !one_of(x, &inside));
        let mut b = bl.w();
        let mut blocks = b.blocks.clone().unwrap_or_default();
        blocks.extend(inside.iter().cloned());
        b.blocks = Some(blocks);
        let mut bs: Vec<Bx> = b.boxes.clone();
        bs.extend(inside.iter().flat_map(|x| x.r().boxes.clone()));
        bs.sort_by_key(|x| x.r().soi());
        b.boxes = bs;
    }
    (out, used)
}

/// `CAPTION.match(t)`: a figure's caption, »Fig. 4.«, »Figure 1:«. Python's \s is a space as str.isspace has it.
fn caption(t: &str) -> bool {
    static R: OnceLock<fancy_regex::Regex> = OnceLock::new();
    R.get_or_init(|| {
        fancy_regex::Regex::new(concat!(
            r"\A(?i)[\s\x1c-\x1f]*(?:(?:extended[\s\x1c-\x1f]+data|supplementary)[\s\x1c-\x1f]+)?fig(?:ure?|\.)?[\s\x1c-\x1f]*",
            r"(?:[a-z]\.?)?\d+(?:\.\d+)*[\s\x1c-\x1f]*[.:|](?!\d)"
        ))
        .unwrap()
    })
    .is_match(t)
    .unwrap()
}

/// (8b) A figure stands above its caption: a block whose first line begins with »Fig. 4.«, »Figure 1:« (CAPTION).
/// Measured on the development documents: 47 lines match, 46 are captions. The zone above the caption - in its width,
/// up to the nearest paragraph (a block over at least two lines, at least half as wide as the caption) or another
/// caption, and up to the figures' top - is one figure when a figure stands in it: the panels beside each other, the
/// axes and their titles and the legend under the graph (where only one panel had been found). What does not stand in a
/// figure comes along, also rotated text. The caption itself is ordinary text.
///
/// If no figure stands in the zone, but something drawn - at least WIDE paths, curves or images - the drawn things and
/// the text by them are the figure, as the caption says: block diagrams whose boxes hold text and whose arrows are
/// short rules and triangles, so nothing in them is a mark; an image with labels.
pub fn caption_zones(blocks: &[Blk], rotated: &[Blk], used: &mut Vec<Blk>, h: f64, drawing: &Drawing) -> Vec<Blk> {
    let texts: Vec<Blk> = blocks
        .iter()
        .filter(|bl| {
            let b = bl.r();
            b.frame.is_none() && !b.boxes.is_empty() && caption(&b.boxes[0].r().text())
        })
        .cloned()
        .collect();
    let mut out: Vec<Blk> = blocks.to_vec();
    let (w_, _hs) = drawing.page;
    for c_ in &texts {
        let (cx, cr, ctop) = (c_.r().x(), c_.r().r(), c_.r().top());
        // the zone stops at a paragraph or a caption that reaches in over it, also when they are wider than it: a
        // caption across the whole page above a figure in the right layout column
        let over = |out: &[Blk], x0: f64, x1: f64| -> Vec<Blk> {
            let mut v: Vec<Blk> = out
                .iter()
                .filter(|bl| !identical(Some(*bl), Some(c_)) && bl.r().bottom() >= ctop && overlaps(bl.r().x(), bl.r().r(), x0, x1))
                .cloned()
                .collect();
            v.sort_by(|a, b| a.r().bottom().partial_cmp(&b.r().bottom()).unwrap()); // the nearest above the caption first
            v
        };
        // and it stops at a drawn rule that reaches across it and out beyond it, outside the figures: the bottom rule
        // of a table across the page above a figure in one layout column (TABLE II over Fig. 5, whose right half the
        // zone took in) is not the figure's - but the axis of a graph wider than its caption is
        let frames: Vec<K4> = out.iter().filter_map(|bl| bl.r().frame).collect();
        let walk_out = |out: &[Blk], x0: f64, x1: f64| -> (Vec<Blk>, f64) {
            let mut out_ = vec![];
            let mut ceiling = drawing
                .horizontals
                .iter()
                .filter(|&&(y, a, b)| {
                    y >= ctop
                        && a <= x0 + h
                        && b >= x1 - h
                        && (a < x0 - h || b > x1 + h)
                        && !frames.iter().any(|f| f.0 - h <= a && b <= f.2 + h && f.1 - h <= y && y <= f.3 + h)
                })
                .map(|r| r.0)
                .fold(f64::INFINITY, py::min);
            for bl in over(out, x0, x1) {
                let b = bl.r();
                if b.bottom() >= ceiling {
                    break;
                }
                if b.frame.is_none() && (b.boxes.len() >= 2 && b.r() - b.x() >= (cr - cx) / 2.0 || one_of(&bl, &texts)) {
                    ceiling = b.bottom();
                    break;
                }
                drop(b);
                out_.push(bl);
            }
            (out_, ceiling)
        };
        // the figures just above the caption that reach in over it give the zone's width: a short caption in the middle
        // under two panels
        let (mut set_, mut ceiling) = walk_out(&out, cx - h, cr + h);
        let mut figures: Vec<Blk> = set_.iter().filter(|bl| bl.r().frame.is_some()).cloned().collect();
        let x0 = py::min_of(std::iter::once(cx).chain(figures.iter().map(|f| f.r().x()))) - h;
        let x1 = py::max_of(std::iter::once(cr).chain(figures.iter().map(|f| f.r().r()))) + h;
        if !figures.is_empty() {
            (set_, ceiling) = walk_out(&out, x0, x1);
        }
        figures = set_.iter().filter(|bl| bl.r().frame.is_some()).cloned().collect();
        let mut others: Vec<Blk> = set_.iter().filter(|bl| bl.r().frame.is_none() && bl.r().x() >= x0 && bl.r().r() <= x1).cloned().collect();
        let shapes: Vec<K4> = drawing
            .shapes
            .iter()
            .copied()
            .chain(drawing.curves.iter().map(|t| (t.0, t.1, t.2, t.3)))
            .chain(drawing.images.iter().copied())
            .filter(|t| t.0 >= x0 && t.2 <= x1 && t.1 >= ctop - h && t.3 <= ceiling && t.2 - t.0 < 0.9 * w_)
            .collect();
        if figures.is_empty() {
            let distinct: HashSet<(F, F, F, F)> = shapes.iter().map(|t| key4(*t)).collect();
            if (distinct.len() as f64) < WIDE || others.is_empty() {
                continue;
            }
            let f = (
                py::min_of(shapes.iter().map(|t| t.0)),
                py::min_of(shapes.iter().map(|t| t.1)),
                py::max_of(shapes.iter().map(|t| t.2)),
                py::max_of(shapes.iter().map(|t| t.3)),
            );
            figures = vec![Rec::new(Block { frame: Some(f), ..Block::new(vec![]) })];
        }
        // vertically from the caption up to the figures' top - not a table above the figure (TABLE IV above Fig. 5),
        // the header at the top of the page or a heading just above the figure (»Attention Visualizations«) and up to
        // the top of the drawn things that hang together with the figures - images, boxes, curves that touch them
        // within a glyph height, step by step: the heatmap beside the colour scale, a box at the top of a diagram; a
        // table above the figure does not hang together with it
        let mut frame = (
            py::min_of(figures.iter().map(|f| f.r().x())),
            py::min_of(figures.iter().map(|f| f.r().bottom())),
            py::max_of(figures.iter().map(|f| f.r().r())),
            py::max_of(figures.iter().map(|f| f.r().top())),
        );
        let mut grown = true;
        while grown {
            grown = false;
            for t in &shapes {
                if t.0 - h < frame.2
                    && frame.0 - h < t.2
                    && t.1 - h < frame.3
                    && frame.1 - h < t.3
                    && !(frame.0 <= t.0 && frame.1 <= t.1 && t.2 <= frame.2 && t.3 <= frame.3)
                {
                    frame = (py::min(frame.0, t.0), py::min(frame.1, t.1), py::max(frame.2, t.2), py::max(frame.3, t.3));
                    grown = true;
                }
            }
        }
        let top = frame.3;
        others.retain(|bl| bl.r().top() <= top);
        // turned text that reaches into it, also where it reaches out over its top: the names slanted over a heatmap's
        // columns from its top edge, of which only the short ones stood under its top
        for bl in rotated {
            let b = bl.r();
            if !one_of(bl, used) && b.x() >= x0 && b.r() <= x1 && ctop <= b.bottom() && b.bottom() <= top + h {
                others.push(bl.clone());
            }
        }
        used.extend(others.iter().filter(|bl| one_of(bl, rotated)).cloned());
        let all_: Vec<Blk> = figures.iter().chain(&others).cloned().collect();
        if !all_.iter().any(|bl| !bl.r().boxes.is_empty()) {
            continue; // drawn things without text by them are no figure here
        }
        let frame = (
            py::min_of(all_.iter().map(|bl| bl.r().x())),
            py::min_of(all_.iter().map(|bl| bl.r().bottom())),
            py::max_of(all_.iter().map(|bl| bl.r().r())),
            py::max_of(all_.iter().map(|bl| bl.r().top())),
        );
        out.retain(|bl| !one_of(bl, &all_));
        let inner: Vec<Blk> = all_
            .iter()
            .flat_map(|bl| {
                let b = bl.r();
                match &b.blocks {
                    Some(bs) => bs.clone(),
                    None if !b.boxes.is_empty() => vec![bl.clone()],
                    None => vec![],
                }
            })
            .collect();
        let bs = boxes_by_soi(&all_);
        out.push(Rec::new(Block { frame: Some(frame), blocks: Some(inner), ..Block::new(bs) }));
    }
    out
}
