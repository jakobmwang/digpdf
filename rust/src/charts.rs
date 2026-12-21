//! Charts drawn in bars (steps 8c, 8d): a horizontal bar chart read bar by bar (bar_charts), and a chart in
//! bars as a figure, one region whose text is read inside it (charts_of and its tests); a value alone (value_box).
use crate::blocks::{Block, Blk};
use crate::boundaries::{is_bullet, numeric, SIGNS};
use crate::drawing::{like_colour, rule_key, Drawing, Ground, Rgb, DRAWN_BULLET, MARK_SIZE, RULE_THICK};
use crate::figures::axes_of;
use crate::geometry::overlaps;
use crate::glyphs::NOISE;
use crate::hidden::WIDE;
use crate::layout::{Box_, Bx, Wd};
use crate::parts::Part;
use crate::py;
use crate::records::{identical, one_of, Rec, F};
use crate::unicode;
use crate::maps::IndexMap;
use std::collections::BTreeSet;
use crate::maps::{HashMap, HashSet};

type K4 = (f64, f64, f64, f64);
type Key = (F, F, F, F);

fn key4(k: K4) -> Key {
    (F(k.0), F(k.1), F(k.2), F(k.3))
}

/// b stands inside r, h out to each side.
pub fn inside(b: K4, r: K4, h: f64) -> bool {
    r.0 - h <= b.0 && r.1 - h <= b.1 && b.2 <= r.2 + h && b.3 <= r.3 + h
}

/// The box is a value alone: its words without letters, and not a running number (»1.«, »(3)«, is_bullet) - a page
/// number, an amount, a value's sign (SIGNS), or the mark that stands for one, »[§]« for fewer than half a unit. Not a
/// sign of math alone: the pieces of a matrix's brackets, »⎛« and »⎟ ⎟ 22«, are a formula's. Not a formula's box, nor
/// turned text.
pub fn value_box(x: &Box_) -> bool {
    if x.turned != 0.0 || x.formula_box || x.garbled || x.built() || x.words.is_empty() {
        return false;
    }
    let digits = |t: &str| t.chars().any(unicode::isdigit);
    if x.words.len() == 1 && is_bullet(&x.words[0].r()) && digits(&x.words[0].r().text) {
        return false;
    }
    x.words.iter().all(|w| {
        let w = w.r();
        numeric(&w) && (digits(&w.text) || SIGNS.contains(&w.text.as_str()) || !w.text.chars().any(|c| unicode::category(c) == "Sm"))
    })
}

pub fn text_box(x: &Box_) -> bool {
    x.words.iter().any(|w| w.r().text.chars().any(unicode::isalpha))
}

/// The block is turned text (turned_blocks): all its lines stand turned against the page's reading direction.
pub fn turned(b: &Block) -> bool {
    b.frame.is_none() && !b.boxes.is_empty() && b.boxes.iter().all(|x| x.r().turned != 0.0)
}

/// The boxes sorted as `sorted(bs, key=lambda x: (-x.baseline, x.x))`.
fn by_line(bs: &mut [Bx]) {
    bs.sort_by(|a, b| {
        let (a, b) = (a.r(), b.r());
        (-a.baseline()).partial_cmp(&-b.baseline()).unwrap().then(a.x().partial_cmp(&b.x()).unwrap())
    });
}

/// (8c) A horizontal bar chart is read bar by bar: each bar with its label and its value. Stream writes all the labels
/// and then all the values (or the other way round), and read as it stands - the labels as one column, the values as
/// another - each value stands apart from its label: the years of the CO2 fleet emissions and, after all of them, the
/// grams, the regions of the salary ratio and, after all of them, the two percentages of each. The bar is drawn: it
/// ties what stands at its height on its two sides, and the drawing weighs more than the distances and the stream.
///
/// A bar is a filled box wider than tall that holds no text and stands free: no other fill without text touches it. A
/// flag, an icon or a logo is fills on fills - the green of the Brazilian flag under its yellow and its blue, the
/// stripes of the French flag on its red, in the board's table, where two of them stood at one x by chance and took the
/// sex and the number of shares of two members out of their rows - while the panel behind a chart holds the chart's
/// text. The bars of one chart begin at one axis - the same x - stand each at its own height and end where their values
/// put them, not all at one x: the cells of a table filled in grey hold their text or begin where their columns do (the
/// head of note 7, the empty cells of the payment table). At a bar's height, the text nearest to its left - each of its
/// lines with nothing between it and the bar - is its label, and the text nearest to its right is its value: a number
/// (as the values of a chart standing over its labels, regions_of), with a number right after it closer than it stands
/// to the bar (the note »1« after »100«). A value is one bar's only; a label can be several bars': »France« between the
/// bars of women and men, each with its percentage at its end. The bars that share a label are one row, and the rows
/// stand from the top; a chart is the bars that stand one under the other without other text between them.
///
/// The chart is one block in the page's layout, with its rows (Block.bars), and the boxes it takes leave the blocks
/// they stood in. Returns the blocks.
pub fn bar_charts(blocks: &[Blk], fills: &[crate::drawing::FillBox]) -> Vec<Blk> {
    let boxes: Vec<Bx> = blocks
        .iter()
        .filter(|b| b.r().frame.is_none() && !b.r().formula.as_ref().is_some_and(|f| !f.is_empty()))
        .flat_map(|b| b.r().boxes.iter().filter(|x| !x.r().text().is_empty()).cloned().collect::<Vec<_>>())
        .collect();
    if boxes.is_empty() {
        return blocks.to_vec();
    }
    let tol = 0.1 * py::min_of(boxes.iter().map(|x| x.r().lh()));
    let at = |x: &Box_, f: K4| overlaps(x.baseline(), x.top(), f.1, f.3);
    let number = |x: &Box_| {
        x.words.iter().all(|w| w.r().text.chars().any(unicode::isdigit) && !w.r().text.chars().any(unicode::isalpha))
    };
    let holds = |f: K4| boxes.iter().any(|x| at(&x.r(), f) && overlaps(x.r().x(), x.r().r(), f.0, f.2));
    let mut order: IndexMap<Key, K4> = IndexMap::default(); // in the order they are drawn
    for f in fills {
        order.entry(key4((f.0, f.1, f.2, f.3))).or_insert((f.0, f.1, f.2, f.3));
    }
    let empty: Vec<K4> = order.values().copied().filter(|f| !holds(*f)).collect();
    let touch = |f: K4, g: K4| f.0 < g.2 && g.0 < f.2 && f.1 <= g.3 && g.1 <= f.3;
    let mut bars: Vec<K4> = empty
        .iter()
        .copied()
        .filter(|&f| f.2 - f.0 > f.3 - f.1 && f.3 - f.1 > 0.0 && !empty.iter().any(|&g| key4(g) != key4(f) && touch(f, g)))
        .collect();
    bars.sort_by(|a, b| (-a.3).partial_cmp(&-b.3).unwrap());
    let mut found: Vec<(K4, Vec<Bx>, Vec<Bx>)> = vec![]; // (bar, its label's boxes, its value's boxes)
    for &f in &bars {
        let side: Vec<Bx> = boxes.iter().filter(|x| at(&x.r(), f)).cloned().collect();
        let label: Vec<Bx> = side
            .iter()
            .filter(|x| {
                let xr = x.r();
                xr.r() <= f.0
                    && !boxes.iter().any(|y| {
                        !identical(Some(y), Some(*x))
                            && xr.r() <= y.r().x()
                            && y.r().r() <= f.0
                            && overlaps(xr.baseline(), xr.top(), y.r().baseline(), y.r().top())
                    })
            })
            .cloned()
            .collect();
        let mut right: Vec<Bx> = side.iter().filter(|x| x.r().x() >= f.2).cloned().collect();
        right.sort_by(|a, b| a.r().x().partial_cmp(&b.r().x()).unwrap());
        if label.is_empty() || right.is_empty() || !number(&right[0].r()) {
            continue;
        }
        let mut value = vec![right[0].clone()];
        for x in &right[1..] {
            if !number(&x.r()) || x.r().x() - value.last().unwrap().r().r() >= right[0].r().x() - f.2 {
                break;
            }
            value.push(x.clone());
        }
        found.push((f, label, value));
    }
    let mut charts: Vec<Vec<usize>> = vec![]; // bars from one axis, one under the other without other text between
    let taken: HashSet<u64> = found.iter().flat_map(|(_, l, v)| l.iter().chain(v).map(|x| x.r().id)).collect();
    for (ti, t) in found.iter().enumerate() {
        let mut c = charts.iter().rposition(|c| (found[*c.last().unwrap()].0 .0 - t.0 .0).abs() <= tol);
        if let Some(ci) = c {
            let (f, g) = (found[*charts[ci].last().unwrap()].0, t.0);
            let all: Vec<usize> = charts[ci].iter().copied().chain(std::iter::once(ti)).collect();
            let x0 = py::min_of(all.iter().flat_map(|&k| found[k].1.iter().map(|x| x.r().x()).collect::<Vec<_>>()));
            let x1 = py::max_of(all.iter().flat_map(|&k| found[k].2.iter().map(|x| x.r().r()).collect::<Vec<_>>()));
            if boxes.iter().any(|x| {
                let x = x.r();
                !taken.contains(&x.id) && overlaps(x.x(), x.r(), x0, x1) && g.3 <= x.top() && x.baseline() <= f.1
            }) {
                c = None;
            }
        }
        match c {
            None => charts.push(vec![ti]),
            Some(ci) => charts[ci].push(ti),
        }
    }
    let mut out: Vec<Blk> = blocks.to_vec();
    for c in &charts {
        let c: Vec<&(K4, Vec<Bx>, Vec<Bx>)> = c.iter().map(|&k| &found[k]).collect();
        let values: HashSet<u64> = c.iter().flat_map(|(_, _, v)| v.iter().map(|x| x.r().id)).collect();
        if c.len() < 2
            || c.windows(2).any(|p| overlaps(p[0].0 .1, p[0].0 .3, p[1].0 .1, p[1].0 .3))
            || py::max_of(c.iter().map(|t| t.0 .2)) - py::min_of(c.iter().map(|t| t.0 .2)) <= tol
            || values.len() < c.iter().map(|t| t.2.len()).sum::<usize>()
        {
            continue;
        }
        let mut rows: Vec<(Vec<Bx>, Vec<Bx>)> = vec![];
        for (_, label, value) in &c {
            let r = rows.iter().position(|r| label.iter().any(|x| r.0.iter().any(|y| identical(Some(x), Some(y)))));
            match r {
                None => rows.push((label.clone(), value.clone())),
                Some(r) => {
                    let add: Vec<Bx> = label.iter().filter(|x| !one_of(x, &rows[r].0)).cloned().collect();
                    rows[r].0.extend(add);
                    rows[r].1.extend(value.iter().cloned());
                }
            }
        }
        // from the top, a line at a time - a box whose middle stands within its first box's height is on it, the note
        // »1« beside »100« - and each line from the left
        let reading = |bs: &[Bx]| -> Vec<Bx> {
            let mut lines: Vec<Vec<Bx>> = vec![];
            let mut sorted = bs.to_vec();
            sorted.sort_by(|a, b| (-a.r().top()).partial_cmp(&-b.r().top()).unwrap());
            for x in sorted {
                let mid = (x.r().baseline() + x.r().top()) / 2.0;
                match lines.last_mut() {
                    Some(l) if l[0].r().baseline() <= mid && mid <= l[0].r().top() => l.push(x),
                    _ => lines.push(vec![x]),
                }
            }
            lines
                .into_iter()
                .flat_map(|mut l| {
                    l.sort_by(|a, b| a.r().x().partial_cmp(&b.r().x()).unwrap());
                    l
                })
                .collect()
        };
        let rows: Vec<(Vec<Bx>, Vec<Bx>)> = rows.iter().map(|(l, v)| (reading(l), reading(v))).collect();
        let mine: HashSet<u64> = rows.iter().flat_map(|(l, v)| l.iter().chain(v).map(|x| x.r().id)).collect();
        let mut left = vec![];
        for b in &out {
            if b.r().boxes.iter().any(|x| mine.contains(&x.r().id)) {
                let keep: Vec<Bx> = b.r().boxes.iter().filter(|x| !mine.contains(&x.r().id)).cloned().collect();
                b.w().boxes = keep;
                if b.r().boxes.is_empty() {
                    continue;
                }
            }
            left.push(b.clone());
        }
        out = left;
        let mut bs: Vec<Bx> = rows.iter().flat_map(|(l, v)| l.iter().chain(v).cloned()).collect();
        by_line(&mut bs);
        out.push(Rec::new(Block { bars: Some(rows), ..Block::new(bs) }));
    }
    out
}

/// A fill drawn in pieces side by side in one height is one fill: the fills of one colour (f[4]) that meet edge to
/// edge in one height, as (box, colour, the number of pieces).
pub fn row_fills(fills: &[(K4, Ground)], tol: f64) -> Vec<(K4, Ground, usize)> {
    if tol <= 0.0 {
        return fills.iter().map(|(k, c)| (*k, c.clone(), 1)).collect();
    }
    let name = |c: &Ground| match c {
        Ground::Paper => "None".to_string(),
        Ground::Mixed => "True".to_string(),
        Ground::Col((r, g, b)) => format!("({r}, {g}, {b})"),
    };
    let mut sorted: Vec<&(K4, Ground)> = fills.iter().collect();
    sorted.sort_by(|a, b| {
        (name(&a.1), py::round(a.0 .1 / tol), py::round(a.0 .3 / tol))
            .cmp(&(name(&b.1), py::round(b.0 .1 / tol), py::round(b.0 .3 / tol)))
            .then(a.0 .0.partial_cmp(&b.0 .0).unwrap())
    });
    let mut out: Vec<(K4, Ground, usize)> = vec![];
    for (f, c) in sorted {
        match out.last_mut() {
            Some(g) if g.1 == *c && (g.0 .1 - f.1).abs() <= tol && (g.0 .3 - f.3).abs() <= tol && g.0 .0 - tol <= f.0 && f.0 <= g.0 .2 + tol => {
                *g = ((g.0 .0, g.0 .1, py::max(g.0 .2, f.2), g.0 .3), g.1.clone(), g.2 + 1);
            }
            _ => out.push((*f, c.clone(), 1)),
        }
    }
    out
}

fn boxes_held(f: K4, mids: &[(f64, f64, Bx)]) -> Vec<Bx> {
    mids.iter().filter(|(cx, cy, _)| f.0 <= *cx && *cx <= f.2 && f.1 <= *cy && *cy <= f.3).map(|(_, _, x)| x.clone()).collect()
}

fn bar_across(f: K4, vertical: bool) -> (f64, f64) {
    if vertical { (f.0, f.2) } else { (f.1, f.3) }
}

fn bar_ends(f: K4, vertical: bool) -> (f64, f64) {
    if vertical { (f.1, f.3) } else { (f.0, f.2) }
}

fn bar_line(e: f64, k: K4, rules: &[(f64, f64, f64, f64)], tol: f64, vertical: bool) -> (f64, i64) {
    rules
        .iter()
        .enumerate()
        .find(|&(_, &(at, lo, hi, w))| (e - at).abs() <= w / 2.0 + tol && lo - tol <= bar_across(k, vertical).0 && bar_across(k, vertical).1 <= hi + tol)
        .map(|(n, r)| (r.0, n as i64))
        .unwrap_or((e, -1))
}

fn bar_panel(j: usize, bars: &[K4], panel_of: &mut HashMap<usize, Option<K4>>, panels: &[K4], tol: f64) -> Option<K4> {
    let k = bars[j];
    if !panel_of.contains_key(&j) {
        let area = |f: &K4| (f.2 - f.0) * (f.3 - f.1);
        let under = panels
            .iter()
            .filter(|f| f.0 <= k.0 + tol && f.1 <= k.1 + tol && k.2 <= f.2 + tol && k.3 <= f.3 + tol && area(f) > area(&k) + tol * tol);
        panel_of.insert(j, py::min_by_key(under, |f| area(f)).copied());
    }
    panel_of[&j]
}

fn seam_cuts(j: usize, seams: &HashMap<usize, Vec<f64>>, base: f64, tol: f64) -> Vec<f64> {
    seams.get(&j).map(|v| v.iter().copied().filter(|v| (v - base).abs() > tol).collect()).unwrap_or_default()
}

fn seam_goes_on(v: f64, k: K4, fills: &[K4], vertical: bool, tol: f64) -> Option<bool> {
    let touch: Vec<&K4> = fills
        .iter()
        .filter(|f| {
            ((bar_across(**f, vertical).1 - bar_across(k, vertical).0).abs() <= tol || (bar_across(**f, vertical).0 - bar_across(k, vertical).1).abs() <= tol)
                && bar_ends(**f, vertical).0 - tol <= v
                && v <= bar_ends(**f, vertical).1 + tol
        })
        .collect();
    if touch.is_empty() {
        return None;
    }
    Some(touch.iter().any(|f| {
        let (a, b) = bar_ends(**f, vertical);
        (a - v).abs() <= tol || (b - v).abs() <= tol
    }))
}

/// The bar has text of its own: in line with it, a label beyond its base or a value at its other end - in it or within
/// reach beyond it, WIDE of its line heights. The arms of an arrow drawn in fills from one stroke have none, nor have a
/// table's filled cells.
fn bar_own_text(k: K4, vertical: bool, base: f64, boxes: &[Bx], tol: f64) -> bool {
    let (lo, hi) = if vertical { (k.0, k.2) } else { (k.1, k.3) };
    let (e0, e1) = if vertical { (k.1, k.3) } else { (k.0, k.2) };
    let up = (e0 - base).abs() <= (e1 - base).abs(); // the base at the bar's low end
    for x in boxes {
        let x = x.r();
        let (a0, a1, b0, b1) = if vertical { (x.x(), x.r(), x.baseline(), x.top()) } else { (x.baseline(), x.top(), x.x(), x.r()) };
        if !overlaps(a0, a1, lo, hi) {
            continue;
        }
        let r = WIDE * x.lh();
        if up && b1 <= e0 + tol && e0 - b1 <= r || !up && b0 >= e1 - tol && b0 - e1 <= r {
            return true;
        }
        if value_box(&x) && (up && e0 < (b0 + b1) / 2.0 && b0 - e1 <= r || !up && (b0 + b1) / 2.0 < e1 && e0 - b1 <= r) {
            return true;
        }
    }
    false
}

/// Between two bars side by side, as far as they reach, no text stands but values and what stands in line with a bar:
/// the lines of a table stand between its filled rows. A value beside a bar is its piece's (»446« beside the foot of a
/// stacked bar), and the values over the floating bars of a waterfall stand in line with them.
fn bars_clear(g: &[K4], vertical: bool, tol: f64, fills: &[K4], drawing: &Drawing, mids: &[(f64, f64, Bx)], boxes: &[Bx]) -> bool {
    let k0 = py::min_of(g.iter().map(|k| bar_ends(*k, vertical).0));
    let k1 = py::max_of(g.iter().map(|k| bar_ends(*k, vertical).1));
    for p in g.windows(2) {
        let (a, b) = (p[0], p[1]);
        let (lo, hi) = (bar_across(a, vertical).1, bar_across(b, vertical).0);
        if hi - lo <= tol {
            continue;
        }
        // what is drawn between them, a floating bar or a step drawn as a line (»Réut. eaux de procédé«) - within the
        // gap, as a bar stands: a rule of a table under its head, across the gap and on, excuses nothing
        let between: Vec<K4> = fills
            .iter()
            .copied()
            .chain(drawing.shapes.iter().chain(&drawing.segments).copied())
            .filter(|f| {
                let (e0, e1) = bar_ends(*f, vertical);
                lo - tol <= bar_across(*f, vertical).0
                    && bar_across(*f, vertical).1 <= hi + tol
                    && overlaps(e0, e1, k0, k1)
                    && boxes_held(*f, mids).iter().all(|x| value_box(&x.r()))
            })
            .collect();
        for x in boxes {
            let x = x.r();
            let (c, d) = if vertical { ((x.x(), x.r()), (x.baseline(), x.top())) } else { ((x.baseline(), x.top()), (x.x(), x.r())) };
            if overlaps(c.0, c.1, lo, hi)
                && overlaps(d.0, d.1, k0, k1)
                && !value_box(&x)
                && !between.iter().chain([a, b].iter()).any(|f| {
                    let (u, v) = bar_across(*f, vertical);
                    overlaps(c.0, c.1, u, v)
                })
            {
                return false;
            }
        }
    }
    true
}

fn label_reach(x: &Box_) -> f64 {
    WIDE * x.lh()
}

fn near_frame(x: &Box_, frame: K4) -> bool {
    let r = label_reach(x);
    frame.0 - r <= x.r() && x.x() <= frame.2 + r && frame.1 - r <= x.top() && x.baseline() <= frame.3 + r
}

/// Within the chart's extent along the side the block stands at.
fn along_frame(bl: &Block, frame: K4) -> bool {
    let r = WIDE * py::max_of(bl.boxes.iter().map(|x| x.r().lh()));
    if bl.r() <= frame.0 || bl.x() >= frame.2 {
        return frame.1 - r <= bl.bottom() && bl.top() <= frame.3 + r;
    }
    if bl.top() <= frame.1 || bl.bottom() >= frame.3 {
        return frame.0 - r <= bl.x() && bl.r() <= frame.2 + r;
    }
    frame.0 - r <= bl.x() && bl.r() <= frame.2 + r && frame.1 - r <= bl.bottom() && bl.top() <= frame.3 + r
}

fn meets_frame(f: K4, frame: K4) -> bool {
    overlaps(f.0, f.2, frame.0, frame.2) && overlaps(f.1, f.3, frame.1, frame.3)
}

/// `max(a, b, c, d, 0)`: the first of the greatest, the int 0 where none is greater (its value is all that counts).
fn max5(a: f64, b: f64, c: f64, d: f64) -> f64 {
    [b, c, d, 0.0].into_iter().fold(a, py::max)
}

fn box_gap(x: &Box_, k: K4) -> f64 {
    max5(k.0 - x.r(), x.x() - k.2, k.1 - x.top(), x.baseline() - k.3)
}

fn boxes_apart(x: &Box_, y: &Box_) -> f64 {
    max5(y.x() - x.r(), x.x() - y.r(), y.baseline() - x.top(), x.baseline() - y.top())
}

fn value_by(x: &Box_, v: &Box_) -> bool {
    value_box(x)
        && v.x() - WIDE * x.lh() <= x.r()
        && x.x() <= v.r() + WIDE * x.lh()
        && v.baseline() - WIDE * x.lh() <= x.top()
        && x.baseline() <= v.top() + WIDE * x.lh()
}

fn block_gap(bl: &Block, k: K4) -> f64 {
    max5(k.0 - bl.r(), bl.x() - k.2, k.1 - bl.top(), bl.bottom() - k.3)
}

fn chart_owns(bl: &Blk, plot: K4, others: &[K4], notes: &[Blk], vertical: bool) -> bool {
    let b = bl.r();
    others.iter().all(|f| block_gap(&b, plot) <= block_gap(&b, *f)) && !over_plot(bl, plot, notes) && !beside_plot(&b, vertical, plot)
}

fn beside_plot(bl: &Block, vertical: bool, plot: K4) -> bool {
    let out_of = if vertical { bl.r() <= plot.0 || bl.x() >= plot.2 } else { bl.top() <= plot.1 || bl.bottom() >= plot.3 };
    out_of && !bl.boxes.iter().all(|x| value_box(&x.r()))
}

fn over_plot(bl: &Blk, plot: K4, notes: &[Blk]) -> bool {
    let b = bl.r();
    (b.bottom() + b.top()) / 2.0 >= plot.3 && !b.boxes.iter().all(|x| valueish(&x.r())) && !one_of(bl, notes)
}

fn valueish(x: &Box_) -> bool {
    !x.words.is_empty() && {
        let t = &x.words[0].r().text;
        t.chars().any(unicode::isdigit) && !t.chars().any(unicode::isalpha)
    }
}

fn in_chart_field(bl: &Block, vertical: bool, base: f64, far: f64, tol: f64, plot: K4) -> bool {
    let mid = if vertical { (bl.bottom() + bl.top()) / 2.0 } else { (bl.x() + bl.r()) / 2.0 };
    let beyond = py::min(base, far) + tol < mid && mid < py::max(base, far);
    let across_ = if vertical { overlaps(bl.x(), bl.r(), plot.0, plot.2) } else { overlaps(bl.bottom(), bl.top(), plot.1, plot.3) };
    beyond && across_ && !bl.boxes.iter().all(|x| valueish(&x.r()))
}

fn all_marks(bl: &Block) -> bool {
    bl.boxes.iter().all(|x| {
        x.r().words.iter().all(|w| {
            let w = w.r();
            is_bullet(&w) || w.raw.as_ref().is_some_and(|r| r.r().drawn == Some(true))
        })
    })
}

fn out_of_plot(bl: &Block, plot: K4) -> bool {
    !overlaps(bl.x(), bl.r(), plot.0, plot.2) || !overlaps(bl.bottom(), bl.top(), plot.1, plot.3)
}

fn larger_label(bl: &Blk, labels: &[Blk]) -> bool {
    let rest: Vec<f64> = labels
        .iter()
        .filter(|e| !identical(Some(*e), Some(bl)) && !e.r().boxes.is_empty() && !all_marks(&e.r()))
        .flat_map(|e| e.r().boxes.iter().map(|x| x.r().lh()).collect::<Vec<_>>())
        .collect();
    !rest.is_empty() && py::max_of(bl.r().boxes.iter().map(|x| x.r().lh())) > py::max_of(rest) * (1.0 + NOISE)
}

/// A block of text that is no formula (`bl.frame is None and not bl.formula and bl.boxes`).
fn plain(bl: &Block) -> bool {
    bl.frame.is_none() && !bl.formula.as_ref().is_some_and(|f| !f.is_empty()) && !bl.boxes.is_empty()
}

/// (8d) A chart drawn in bars is a figure, in whatever font its text is set: the bars say what the text does not - the
/// volume of banknotes month by month, read off thirteen bars of which no value is written - and an agent that reads
/// only the text of the axis and the labels does not know it has not read the chart. So the chart is a region, one
/// block in the page's layout, and its text is read inside it as the page's text is read: a value with its label
/// (regions_of, bar_charts), the panels side by side apart - the bar chart of »Volumes raffinés« and the ring chart
/// beside it stood in one row of a table.
///
/// A bar is a fill that holds no text but its value, thicker than a rule (RULE_THICK); the pieces of a stacked bar, one
/// on the other in the same width, are one bar. The bars of a chart are of one thickness and stand each at its own
/// place across, with one end on one line - the base: the bottom of the bars that go up, the top of those that go down
/// from it, the left of a bar that goes right - and they are not all of one length: the fills of a table's cells in a
/// row are of one height, a column's are one under the other, and a gradient is drawn in strips as thin as rules - and
/// the pieces of a stacked bar do not meet where the fills beside it meet, as a table's cells filled in the shades of a
/// heat map do. The longest bar is longer than a bullet (MARK_SIZE glyph heights). The bars are read off an axis, or
/// each has its label or its value, and then there are more than WIDE of them; between two bars stands no text but
/// values and what stands in line with a bar - a table's lines stand between its filled rows (clear). What else is
/// drawn over the bars belongs to the chart - the base line, the floating bars of a waterfall between the first and the
/// last, a line over the bars - but not the panel under it, which holds all of it; and so does the axis beside the
/// bars, which goes on past them (axes_of).
///
/// Its labels are the blocks that stand within reach of it - WIDE of their own line heights, the size the chart's text
/// is set in: the months and the years under the bars, the values over them - and lie within its extent along the side
/// they stand at, so the text in the layout column beside the chart is not a label of it - and a bar's value and its
/// name, the nearest text beyond its end and before its base in line with it, further off. Out of the plot, text set
/// larger than all the chart's own is the page's: the heading under it. The chart's title, its legend and its source
/// stand further off, and they are read where they stand. So does turned text that reaches into the chart's reach, as
/// into a figure's (figures_of): the names of the bars standing up under them. Returns the blocks and the turned blocks
/// it has taken.
pub fn charts_of(blocks: &[Blk], drawing: &Drawing, h: f64, rotated: &[Blk]) -> (Vec<Blk>, Vec<Blk>) {
    let texts: Vec<Bx> = blocks
        .iter()
        .filter(|b| !b.r().formula.as_ref().is_some_and(|f| !f.is_empty()))
        .flat_map(|b| b.r().boxes.iter().filter(|x| !x.r().text().is_empty()).cloned().collect::<Vec<_>>())
        .collect();
    let boxes: Vec<Bx> = blocks
        .iter()
        .filter(|b| b.r().frame.is_none() && !b.r().formula.as_ref().is_some_and(|f| !f.is_empty()))
        .flat_map(|b| b.r().boxes.iter().filter(|x| !x.r().text().is_empty()).cloned().collect::<Vec<_>>())
        .collect();
    if boxes.is_empty() {
        return (blocks.to_vec(), vec![]);
    }
    let tol = 0.1 * py::min_of(boxes.iter().map(|x| x.r().lh()));
    let frames: Vec<K4> = blocks.iter().filter_map(|b| b.r().frame).collect();
    let mids: Vec<(f64, f64, Bx)> = boxes.iter().map(|x| ((x.r().x() + x.r().r()) / 2.0, (x.r().baseline() + x.r().top()) / 2.0, x.clone())).collect();
    let mut panels_at: IndexMap<Key, K4> = IndexMap::default(); // in the order they are drawn
    let mut colour: IndexMap<Key, Ground> = IndexMap::default();
    for f in &drawing.fill {
        let k = (f.0, f.1, f.2, f.3);
        panels_at.entry(key4(k)).or_insert(k);
        colour.insert(key4(k), f.4.clone());
    }
    let panels: Vec<K4> = panels_at.values().copied().collect();
    // a bar is filled in a colour: what a shading paints - the letters of a title painted in a gradient, »universel
    // 2025« on one baseline over the line under it - has no one colour (drawn_objects) - and a fill drawn in pieces
    // side by side in one height is one fill (row_fills), and where it holds more than one thing it is a row of cells,
    // no bar: a row filled across a table, drawn cell by cell with the pieces between the cells, and a run of a heat
    // map's cells in one shade
    let coloured: Vec<(K4, Ground)> =
        panels.iter().filter(|f| colour[&key4(**f)] != Ground::Mixed).map(|f| (*f, colour[&key4(*f)].clone())).collect();
    let whole = row_fills(&coloured, tol);
    for (f, c, _) in &whole {
        colour.insert(key4(*f), c.clone());
    }
    let fills: Vec<K4> = whole
        .iter()
        .filter(|(f, _, n)| {
            let held = boxes_held(*f, &mids);
            !frames.iter().any(|k| inside(*f, *k, 0.0)) && held.iter().all(|x| value_box(&x.r())) && (*n == 1 || held.len() <= 1)
        })
        .map(|(f, _, _)| *f)
        .collect();
    let mut groups: Vec<(K4, Vec<K4>, bool, f64)> = vec![];
    for vertical in [true, false] {
        // the pieces of a stacked bar, one on the other in the same width, are one bar - each in its series' colour:
        // the cells of a table's column, filled in one colour one under the other, are no bar
        let mut bars: Vec<K4> = vec![];
        let mut seen_colours: HashMap<usize, Vec<Ground>> = HashMap::default();
        let mut seams: HashMap<usize, Vec<f64>> = HashMap::default(); // where a bar's pieces meet
        // (a bar is told by its place in bars, which only grows)
        let mut sorted = fills.clone();
        sorted.sort_by(|a, b| {
            let (p, q) = ((bar_across(*a, vertical).0, bar_ends(*a, vertical).0), (bar_across(*b, vertical).0, bar_ends(*b, vertical).0));
            p.0.partial_cmp(&q.0).unwrap().then(p.1.partial_cmp(&q.1).unwrap())
        });
        for f in sorted {
            let mut j = bars.iter().position(|k| {
                (bar_across(*k, vertical).0 - bar_across(f, vertical).0).abs() <= tol
                    && (bar_across(*k, vertical).1 - bar_across(f, vertical).1).abs() <= tol
                    && bar_ends(f, vertical).0 <= bar_ends(*k, vertical).1 + tol
                    && bar_ends(*k, vertical).0 <= bar_ends(f, vertical).1 + tol
            });
            let c = colour[&key4(f)].clone();
            if let Some(jj) = j {
                if seen_colours[&jj].contains(&c) {
                    j = None;
                }
            }
            match j {
                None => {
                    bars.push(f);
                    seen_colours.insert(bars.len() - 1, vec![c]);
                }
                Some(j) => {
                    let k = bars[j];
                    seams.entry(j).or_default().push(bar_ends(f, vertical).0);
                    bars[j] = (py::min(k.0, f.0), py::min(k.1, f.1), py::max(k.2, f.2), py::max(k.3, f.3));
                    let s = seen_colours.get_mut(&j).unwrap();
                    if !s.contains(&c) {
                        s.push(c);
                    }
                }
            }
        }
        let width = |k: K4| bar_across(k, vertical).1 - bar_across(k, vertical).0;
        let live: Vec<usize> = (0..bars.len()).filter(|&j| width(bars[j]) > RULE_THICK).collect();
        // an end on a rule drawn along the base stands on the rule's line: the bars that go up from the zero line begin
        // at its top edge, those that go down end at its bottom edge
        let rules: Vec<(f64, f64, f64, f64)> = (if vertical { &drawing.horizontals } else { &drawing.verticals })
            .iter()
            .map(|r| (r.0, r.1, r.2, drawing.thickness.get(&(vertical, rule_key(*r))).copied().unwrap_or(0.0)))
            .collect();
        // and an end that is no rule's stands on no rule's line: the bars of panel A end where the zero line of panel B
        // is drawn beside them
        let mut on_line: Vec<((f64, i64), usize)> = vec![];
        for &j in &live {
            let (e0, e1) = bar_ends(bars[j], vertical);
            for e in [e0, e1] {
                on_line.push((bar_line(e, bars[j], &rules, tol, vertical), j));
            }
        }
        on_line.sort_by(|a, b| a.0 .1.cmp(&b.0 .1).then(a.0 .0.partial_cmp(&b.0 .0).unwrap()));
        let mut lines: Vec<Vec<(f64, i64, usize)>> = vec![];
        for ((v, n), i) in on_line {
            match lines.last_mut() {
                Some(l) if l.last().unwrap().1 == n && (n >= 0 || v - l.last().unwrap().0 <= tol) => l.push((v, n, i)),
                _ => lines.push(vec![(v, n, i)]),
            }
        }
        let lines: Vec<Vec<(f64, usize)>> = lines.into_iter().map(|l| l.into_iter().map(|(v, _, i)| (v, i)).collect()).collect();
        // bars on two panels are two charts: »Taux d'utilisation« and »Production de produits pétrochimiques« side by
        // side on one line, in bars of one width. A bar's panel is the smallest fill it stands in
        let mut panel_of: HashMap<usize, Option<K4>> = HashMap::default(); // each bar's panel, sought once
        let mut seen: HashSet<BTreeSet<usize>> = HashSet::default();
        let mut pairs: Vec<(usize, Option<K4>)> = vec![];
        for (li, ln) in lines.iter().enumerate() {
            let ids: HashSet<usize> = ln.iter().map(|(_, i)| *i).collect();
            let mut grounds: Vec<Option<Key>> = vec![];
            for &j in &live {
                if ids.contains(&j) {
                    let p = bar_panel(j, &bars, &mut panel_of, &panels, tol);
                    let pk = p.map(key4);
                    if !grounds.contains(&pk) {
                        grounds.push(pk);
                        pairs.push((li, p));
                    }
                }
            }
        }
        for (li, ground) in pairs {
            let ln = &lines[li];
            let ids: HashSet<usize> = ln.iter().map(|(_, i)| *i).collect();
            let on: Vec<usize> = live
                .iter()
                .copied()
                .filter(|j| ids.contains(j) && bar_panel(*j, &bars, &mut panel_of, &panels, tol).map(key4) == ground.map(key4))
                .collect();
            let mut thick: Vec<f64> = vec![];
            for &j in &on {
                let t = width(bars[j]);
                if !thick.iter().any(|u| *u == t) {
                    thick.push(t);
                }
            }
            py::sort_floats(&mut thick);
            for t in thick {
                let mut gi: Vec<usize> = vec![];
                let mut same: Vec<usize> = on.iter().copied().filter(|&j| (width(bars[j]) - t).abs() <= tol).collect();
                same.sort_by(|a, b| bar_across(bars[*a], vertical).0.partial_cmp(&bar_across(bars[*b], vertical).0).unwrap());
                for j in same {
                    if gi.is_empty() || bar_across(bars[j], vertical).0 >= bar_across(bars[*gi.last().unwrap()], vertical).1 - tol {
                        gi.push(j);
                    }
                }
                let key: BTreeSet<usize> = gi.iter().copied().collect();
                if seen.contains(&key) {
                    continue;
                }
                seen.insert(key);
                let g: Vec<K4> = gi.iter().map(|&j| bars[j]).collect();
                // the lengths are values, not the sizes of a table's cells: not all of one length - the head cells of
                // two tables on the two pages of a spread are 0.2 pt apart - and no one length is more than half the
                // bars' - five of the seven cells of the filled column of a table are of one width, two narrower. One
                // length is one to NOISE: the bars of 428, 430 and 432 employees are 0.4 pt apart
                let lengths: Vec<f64> = g.iter().map(|k| bar_ends(*k, vertical).1 - bar_ends(*k, vertical).0).collect();
                if g.is_empty() {
                    continue;
                }
                let bx = (
                    py::min_of(g.iter().map(|k| k.0)),
                    py::min_of(g.iter().map(|k| k.1)),
                    py::max_of(g.iter().map(|k| k.2)),
                    py::max_of(g.iter().map(|k| k.3)),
                );
                // and the longest is longer than a bullet (MARK_SIZE glyph heights): the dots of the dotted edges of a
                // tree of nodes stand on a line in a row and the pieces of a stacked bar meet at its values, each bar
                // at its own: where they meet where the fills that touch the bar beside it meet too, every time, they
                // are the cells of a table, its rows going on across its columns - the counts of a table of years whose
                // cells are filled in the shades of a heat map, one under the other in many colours. Where no fill
                // touches the bar there, the seam tells nothing: a cell left white, a gap between two bars. A seam on
                // the base is no value: the pieces under and over the zero line meet on it
                let base = ln[0].0;
                let told: Vec<Option<bool>> = gi
                    .iter()
                    .flat_map(|&j| seam_cuts(j, &seams, base, tol).into_iter().map(move |v| (j, v)))
                    .map(|(j, v)| seam_goes_on(v, bars[j], &fills, vertical, tol))
                    .collect();
                let grid = told.iter().filter(|t| t.is_some()).count() as f64 >= WIDE && !told.iter().any(|t| *t == Some(false));
                // and a bar ends at its value, a table's cell where a column ends: a fill shorter than the longest that
                // ends on a line drawn across it, a rule in a colour none of the page's fills has - no bar of a chart
                // thin as a rule, as those of a stacked chart beside its pieces are - which runs on past all the page's
                // fills that end on it, a fill's thickness and more into the rows beside them, ends where a table's
                // column does - each of them so: the cells a rate sheet fills dark where it gives no price, longer row
                // by row down the table, end on its column rules, and so do the cells a form greys out. The floating
                // bars of a waterfall end on the lines that join each to the next bar, which run no further
                let top_len = py::max_of(lengths.iter().copied());
                let cells = gi.iter().zip(&lengths).all(|(&j, &len)| {
                    if top_len - len <= tol {
                        return true;
                    }
                    let (e0, e1) = bar_ends(bars[j], vertical);
                    let free = if (e0 - base).abs() <= (e1 - base).abs() { e1 } else { e0 };
                    let (at, n) = bar_line(free, bars[j], &rules, tol, vertical);
                    if n < 0 {
                        return false;
                    }
                    let (_, lo, hi, _) = rules[n as usize];
                    let rule = (if vertical { &drawing.horizontals } else { &drawing.verticals })[n as usize];
                    let pen = drawing.seen.get(&(vertical, rule_key(rule))).and_then(|s| s.3);
                    let own = fills.iter().any(|f| matches!(&colour[&key4(*f)], Ground::Col(rgb) if like_colour(pen, Some(*rgb))));
                    let on: Vec<(f64, f64)> = fills
                        .iter()
                        .filter(|f| {
                            let (o0, o1) = bar_ends(**f, vertical);
                            let (a0, a1) = bar_across(**f, vertical);
                            ((o0 - at).abs() <= tol || (o1 - at).abs() <= tol) && lo - tol <= a0 && a1 <= hi + tol
                        })
                        .map(|f| bar_across(*f, vertical))
                        .chain(std::iter::once(bar_across(bars[j], vertical)))
                        .collect();
                    let (u0, u1) = (py::min_of(on.iter().map(|u| u.0)), py::max_of(on.iter().map(|u| u.1)));
                    let thick = width(bars[j]);
                    !own && (lo < u0 - thick || hi > u1 + thick)
                });
                let longest = py::max_of(lengths.iter().copied());
                let alike = lengths.iter().map(|l| lengths.iter().filter(|m| (*m - l).abs() <= NOISE * h).count()).max().unwrap();
                if g.len() >= 2 && longest - py::min_of(lengths.iter().copied()) > tol && 2 * alike <= g.len() && longest > MARK_SIZE * h && !grid && !cells {
                    groups.push((bx, g, vertical, ln[0].0));
                }
            }
        }
    }
    // the largest first; a group inside a chart is the chart's
    groups.sort_by(|a, b| {
        let area = |t: &(K4, Vec<K4>, bool, f64)| -(t.0 .2 - t.0 .0) * (t.0 .3 - t.0 .1);
        area(a).partial_cmp(&area(b)).unwrap()
    });
    // the axes are read from all the page's numbers, also those a figure has taken: the axes under three panels of
    // bars, read as one figure of their own
    let words: Vec<Wd> = texts.iter().flat_map(|x| x.r().words.clone()).collect();
    let (w_, hs) = drawing.page;
    let drawn: Vec<K4> = drawing
        .shapes
        .iter()
        .copied()
        .chain(drawing.curves.iter().map(|t| (t.0, t.1, t.2, t.3)))
        .chain(drawing.images.iter().copied())
        .chain(drawing.segments.iter().copied())
        .chain(drawing.horizontals.iter().map(|&(y, x0, x1)| (x0, y, x1, y)))
        .chain(drawing.verticals.iter().map(|&(x, y0, y1)| (x, y0, x, y1)))
        .filter(|t| t.2 - t.0 < 0.9 * w_ && t.3 - t.1 < 0.9 * hs)
        .collect();
    let mut out: Vec<Blk> = blocks.to_vec();
    let mut charts: Vec<K4> = vec![];
    let mut used: Vec<Blk> = vec![];
    let every: Vec<K4> = groups.iter().flat_map(|(_, g, _, _)| g.iter().copied()).collect();
    for (gn, (bx, g, vertical, base)) in groups.iter().enumerate() {
        let (bx, vertical, base) = (*bx, *vertical, *base);
        if charts.iter().any(|c| inside(bx, *c, 0.0)) || !bars_clear(g, vertical, tol, &fills, drawing, &mids, &boxes) {
            continue;
        }
        let mut frame = bx;
        // what is drawn over the bars, not the panel under them that holds them all
        for t in &drawn {
            if t.0 <= bx.2 + tol && bx.0 - tol <= t.2 && t.1 <= bx.3 + tol && bx.1 - tol <= t.3 && !inside(bx, *t, 0.0) {
                frame = (py::min(frame.0, t.0), py::min(frame.1, t.1), py::max(frame.2, t.2), py::max(frame.3, t.3));
            }
        }
        let axes = axes_of(&words, drawing, Some(frame), true);
        // the axis the bars are read off runs along them - the years under the bars are their labels, set as a series
        let mut axis_words: HashSet<u64> = HashSet::default();
        for (_, ws) in &axes {
            let spread_y = py::max_of(ws.iter().map(|w| w.r().y)) - py::min_of(ws.iter().map(|w| w.r().y));
            let spread_x = py::max_of(ws.iter().map(|w| w.r().x)) - py::min_of(ws.iter().map(|w| w.r().x));
            if (spread_y > spread_x) == vertical {
                axis_words.extend(ws.iter().map(|w| w.r().id));
            }
        }
        // a chart's bars are read off an axis, or each has its label or its value - and then they are more than WIDE:
        // two cells of a table, one longer than the other, hang from one rule with their text by them
        if axes.is_empty() && !(g.len() as f64 > WIDE && g.iter().all(|k| bar_own_text(*k, vertical, base, &boxes, tol))) {
            continue;
        }
        for (a, _) in &axes {
            frame = (py::min(frame.0, a.0), py::min(frame.1, a.1), py::max(frame.2, a.2), py::max(frame.3, a.3));
        }
        let mut plot = frame;
        // the turned names of the bars are the axis's, and the names of their groups under them are in reach of them
        let turned_in: Vec<Blk> = rotated
            .iter()
            .filter(|bl| {
                let b = bl.r();
                !one_of(bl, &used)
                    && !b.boxes.is_empty()
                    && overlaps(b.x(), b.r(), frame.0 - WIDE * h, frame.2 + WIDE * h)
                    && overlaps(b.bottom(), b.top(), frame.1 - WIDE * h, frame.3 + WIDE * h)
            })
            .cloned()
            .collect();
        for bl in &turned_in {
            let b = bl.r();
            frame = (py::min(frame.0, b.x()), py::min(frame.1, b.bottom()), py::max(frame.2, b.r()), py::max(frame.3, b.top()));
        }
        // and a figure drawn over the chart is part of it: the curves at the tops of its bars, a figure of their own
        // whose region stood apart from the chart (»（人）«) and a bar's value is the number nearest beyond its end in
        // line with it, however far: the deliveries in thousands stand in a column at the right of the page, the bars
        // of the models end where their numbers say, as a bar chart reads them (bar_charts) - nearer to it than to any
        // other bar on the page: the years under the bars of »Work satisfaction« stand over those of »Absence due to
        // illness«, nearest the bars they name
        let across = |x: &Box_| if vertical { (x.x(), x.r()) } else { (x.baseline(), x.top()) };
        let mut ends_at: Vec<Bx> = vec![];
        for k in g {
            let c = if vertical { (k.0, k.2) } else { (k.1, k.3) };
            let e1 = if vertical { k.3 } else { k.2 };
            let start = |x: &Box_| if vertical { x.baseline() } else { x.x() };
            let past: Vec<&Bx> = boxes
                .iter()
                .filter(|x| {
                    let x = x.r();
                    let (a0, a1) = across(&x);
                    overlaps(a0, a1, c.0, c.1) && start(&x) >= e1 - tol
                })
                .collect();
            let first = py::min_by_key(past.into_iter(), |x| start(&x.r()));
            if let Some(first) = first {
                if value_box(&first.r()) && every.iter().all(|j| box_gap(&first.r(), *k) <= box_gap(&first.r(), *j)) {
                    ends_at.push(first.clone());
                }
            }
        }
        // and a bar's name is the text nearest before its base in line with it, nearer to it than the bar is thick,
        // than to any other bar, and than to any other text - the years left of the bars of the deals by type, »2018«
        // more than two of its line heights from the base, out of a label's reach. All the page's text counts, what a
        // figure has taken too: the names under the bars stand between them and the page's footer
        let mut names_at: Vec<Bx> = vec![];
        for k in g {
            let c = if vertical { (k.0, k.2) } else { (k.1, k.3) };
            let e0 = if vertical { k.1 } else { k.0 };
            let end = |x: &Box_| if vertical { x.top() } else { x.r() };
            let before: Vec<&Bx> = texts
                .iter()
                .filter(|x| {
                    let x = x.r();
                    let (a0, a1) = across(&x);
                    overlaps(a0, a1, c.0, c.1) && end(&x) <= e0 + tol
                })
                .collect();
            let first = py::max_by_key(before.into_iter(), |x| end(&x.r()));
            if let Some(first) = first {
                let fr = first.r();
                let gap = box_gap(&fr, *k);
                if one_of(first, &boxes)
                    && gap <= c.1 - c.0
                    && every.iter().all(|j| gap <= box_gap(&fr, *j))
                    && texts.iter().all(|y| identical(Some(y), Some(first)) || gap < boxes_apart(&fr, &y.r()))
                {
                    drop(fr);
                    names_at.push(first.clone());
                }
            }
        }
        // with what stands right by the value: the note »1« after »131« and a label is nearer to this chart than to any
        // other drawing: the title of panel C under the axis of panel A heads the figure under it
        let others: Vec<K4> = frames
            .iter()
            .copied()
            .filter(|f| !meets_frame(*f, frame))
            .chain(groups.iter().enumerate().filter(|(m, (b, _, _, _))| *m != gn && !inside(*b, plot, 0.0)).map(|(_, (b, _, _, _))| *b))
            .collect();
        // and beside the bars' ends - left or right of upright bars - stand only numbers: the axis, the values. The
        // paragraph in the layout column to the left of a chart, within reach of its base line, is no label of it, nor
        // are the names in the table to the right of one and the text over the chart - its title, its unit - is read
        // before it, where it stands, as its legend and its source are read after it: otherwise the title of panel A
        // stands in one row with the title of panel B beside it, and the panels are read in bands. Not the values over
        // the bars, which are read with their labels and in the bars' field - on the side of the base the bars go to -
        // stand values, a number with its unit (»26 GW«, »-40% (a)«): the names stand on the other side. Text there is
        // a note set in the chart, and so is what goes on over it at its left edge in its size: the list of the year's
        // new capacities over the bars of the years before, its lead-in and its first items over the chart, which was
        // cut in two and mixed with the values. The note is read on its own, before the values (read_page)
        let ups = g.iter().filter(|k| (bar_ends(**k, vertical).0 - base).abs() <= (bar_ends(**k, vertical).1 - base).abs()).count();
        let far = if 2 * ups >= g.len() {
            py::max_of(g.iter().map(|k| bar_ends(*k, vertical).1))
        } else {
            py::min_of(g.iter().map(|k| bar_ends(*k, vertical).0))
        };
        let mut notes: Vec<Blk> = out.iter().filter(|bl| plain(&bl.r()) && in_chart_field(&bl.r(), vertical, base, far, tol, plot)).cloned().collect();
        let mut grown = true;
        while grown {
            grown = false;
            for bl in &out {
                if !plain(&bl.r()) || one_of(bl, &notes) {
                    continue;
                }
                let b = bl.r();
                let lh = py::max_of(b.boxes.iter().map(|x| x.r().lh()));
                let lines: HashSet<u64> = notes.iter().flat_map(|n| n.r().boxes.iter().map(|x| x.r().line().r().id).collect::<Vec<_>>()).collect();
                let by_note = notes.iter().any(|n| {
                    let n = n.r();
                    (b.x() - n.x()).abs() <= tol
                        && 0.0 <= b.bottom() - n.top()
                        && b.bottom() - n.top() <= WIDE * lh
                        && lh <= py::max_of(n.boxes.iter().map(|x| x.r().lh())) * (1.0 + NOISE)
                });
                if by_note || b.boxes.iter().all(|x| lines.contains(&x.r().line().r().id)) && !b.boxes.iter().all(|x| valueish(&x.r())) {
                    drop(b);
                    notes.push(bl.clone());
                    grown = true;
                }
            }
        }
        let mut labels: Vec<Blk> = out
            .iter()
            .filter(|bl| {
                let b = bl.r();
                plain(&b)
                    && chart_owns(bl, plot, &others, &notes, vertical)
                    && (b.boxes.iter().any(|x| near_frame(&x.r(), frame)) && along_frame(&b, frame)
                        || b.boxes.iter().any(|x| ends_at.iter().any(|v| identical(Some(x), Some(v)) || value_by(&x.r(), &v.r())))
                        || b.boxes.iter().any(|x| names_at.iter().any(|v| identical(Some(x), Some(v)))))
                    || b.frame.is_some() && !b.chart && meets_frame(b.frame.unwrap(), frame)
            })
            .cloned()
            .collect();
        // and out of the plot, text set larger than all the chart's other text is the page's: the heading of the
        // section under the chart, »Pionniers dans la détection et la mesure des émissions de méthane« under the years
        // of the bars. Bullets apart: the marks of a legend reach higher than its names
        let all_labels = labels.clone();
        labels.retain(|bl| {
            let b = bl.r();
            !(!b.boxes.is_empty() && !all_marks(&b) && out_of_plot(&b, plot) && larger_label(bl, &all_labels))
        });
        if !labels.iter().any(|bl| !bl.r().boxes.is_empty()) {
            continue;
        }
        used.extend(turned_in.iter().cloned());
        labels.extend(turned_in.iter().cloned());
        let grow = |frame: K4, bls: &[Blk]| -> K4 {
            (
                py::min_of(std::iter::once(frame.0).chain(bls.iter().map(|b| b.r().x()))),
                py::min_of(std::iter::once(frame.1).chain(bls.iter().map(|b| b.r().bottom()))),
                py::max_of(std::iter::once(frame.2).chain(bls.iter().map(|b| b.r().r()))),
                py::max_of(std::iter::once(frame.3).chain(bls.iter().map(|b| b.r().top()))),
            )
        };
        frame = grow(frame, &labels);
        // and what stands within reach of the labels on one line of its own, one step and no more: the names of the
        // groups of bars under the names of the bars, »3-month yield« under »Investment« and »Non-investment« - not a
        // paragraph under the chart's note and set no larger than the labels: the heading of the section under a chart
        // is no name of its groups
        let size = labels.iter().flat_map(|bl| bl.r().boxes.iter().map(|x| x.r().lh()).collect::<Vec<_>>()).fold(None, |m: Option<f64>, v| {
            Some(match m {
                None => v,
                Some(m) => py::max(m, v),
            })
        });
        let size = size.unwrap_or(0.0);
        let more: Vec<Blk> = out
            .iter()
            .filter(|bl| {
                let b = bl.r();
                plain(&b)
                    && !one_of(bl, &labels)
                    && b.boxes.iter().map(|x| x.r().line().r().id).collect::<HashSet<_>>().len() == 1
                    && py::max_of(b.boxes.iter().map(|x| x.r().lh())) <= size * (1.0 + NOISE)
                    && !over_plot(bl, plot, &notes)
                    && !beside_plot(&b, vertical, plot)
                    && others.iter().all(|f| block_gap(&b, frame) <= block_gap(&b, *f))
                    && b.boxes.iter().any(|x| near_frame(&x.r(), frame))
                    && along_frame(&b, frame)
            })
            .cloned()
            .collect();
        labels.extend(more.iter().cloned());
        frame = grow(frame, &more);
        // charts that reach into each other are one: the three panels of bars beside one column of names, with one line
        // of axes under them
        let mut note_ids: HashSet<u64> = HashSet::default();
        let joined: Vec<Blk> = out.iter().filter(|bl| bl.r().chart && meets_frame(bl.r().frame.unwrap(), frame)).cloned().collect();
        for c in &joined {
            let c = c.r();
            labels.extend(c.blocks.clone().unwrap_or_default());
            let (f, p) = (c.frame.unwrap(), c.plot.unwrap());
            frame = (py::min(frame.0, f.0), py::min(frame.1, f.1), py::max(frame.2, f.2), py::max(frame.3, f.3));
            plot = (py::min(plot.0, p.0), py::min(plot.1, p.1), py::max(plot.2, p.2), py::max(plot.3, p.3));
            axis_words.extend(c.axis.clone().unwrap_or_default());
            note_ids.extend(c.notes.clone().unwrap_or_default());
        }
        // and what stands in the chart is the chart's: the value at the first bar of the middle panel
        let inner: Vec<Blk> = out
            .iter()
            .filter(|bl| {
                let b = bl.r();
                plain(&b)
                    && !one_of(bl, &labels)
                    && !over_plot(bl, plot, &notes)
                    && !beside_plot(&b, vertical, plot)
                    && b.boxes.iter().all(|x| {
                        let x = x.r();
                        let (cx, cy) = ((x.x() + x.r()) / 2.0, (x.baseline() + x.top()) / 2.0);
                        frame.0 <= cx && cx <= frame.2 && frame.1 <= cy && cy <= frame.3
                    })
            })
            .cloned()
            .collect();
        labels.extend(inner);
        let gone: Vec<Blk> = labels.iter().chain(&joined).cloned().collect();
        out.retain(|bl| !one_of(bl, &gone));
        note_ids.extend(notes.iter().filter(|n| one_of(n, &labels)).map(|n| n.r().id));
        let mut bs: Vec<Bx> = labels.iter().flat_map(|bl| bl.r().boxes.clone()).collect();
        bs.sort_by_key(|x| x.r().soi());
        out.push(Rec::new(Block {
            frame: Some(frame),
            blocks: Some(labels),
            chart: true,
            plot: Some(plot),
            axis: Some(axis_words),
            notes: Some(note_ids),
            ..Block::new(bs)
        }));
        charts.push(frame);
    }
    (out, used)
}


/// A part's blocks: a block's, or a row's cells.
fn part_blocks(p: &Part) -> Vec<Blk> {
    match p {
        Part::Block(b) => vec![b.clone()],
        Part::Row(r) => r.r().cells.clone(),
        Part::Table(_) => vec![],
    }
}

/// A figure's legend is the figure's. A swatch - a fill set on its label's line, no taller than a bullet (MARK_SIZE of
/// the label's line heights), no wider than its label or WIDE line heights, at least 0.15 of one each way, or a short
/// rule that ends right before the label, the sample of a line - in the colour of something the figure draws in fills
/// larger than a bullet and thicker than a rule (a bar, a piece of a stacked bar), with its label right after it on the
/// label's line, says which of the drawn things is which, and only the page ties the two: read apart from the chart,
/// »Gold Production« and »Silver Production« stood under it as two lines of text, and the region's image held bars in
/// two colours and no name for either. A part of the page's text that begins with such a label - a block, or a row of
/// one-line cells one of which does - is the figure's where it stands within reach of the figure, WIDE of its own line
/// heights, and the figure grows with it and its swatches, so the items of a legend under one another join one after
/// the other; an item whose colour more than one figure draws goes to the nearest.
///
/// The legend is taken from the parts in their reading order (page_parts), as the page's layout has read them, and
/// stands in the figure's region after the figure's own text: the layout is read with the legend where it stands, as
/// the page's text, and taken out of it the left column of an annual report's page had too little text left for its
/// gutter, and a chart's title was read in one line with the paragraph beside it. Parts and the places of the pictures
/// and charts among them (page_parts) in, the same out.
pub fn legends_of(parts: Vec<Part>, pictures: Vec<(usize, usize, Option<K4>)>, charts: Vec<(usize, usize, Option<K4>)>, drawing: &Drawing, h: f64)
    -> (Vec<Part>, Vec<(usize, usize, Option<K4>)>, Vec<(usize, usize, Option<K4>)>) {
    let fills: Vec<(K4, Rgb)> = drawing.fill.iter().filter_map(|f| match f.4 { Ground::Col(c) => Some(((f.0, f.1, f.2, f.3), c)), _ => None }).collect();
    // the lines across drawn in a colour - not black, not grey: a fraction's bar and the outline of a callout are
    // drawn in black - each as its box and its colour: the rules, and the runs of pieces too short to be a rule (a
    // dashed or a dotted line, Drawing.strokes)
    let coloured = |c: crate::paint::Colour4| c.3 > 0 && c.0.max(c.1).max(c.2) - c.0.min(c.1).min(c.2) > 5;
    let lines: Vec<(K4, Rgb)> = drawing.horizontals.iter().filter_map(|r| {
        let c = drawing.seen.get(&(true, rule_key(*r))).and_then(|s| s.3).filter(|c| coloured(*c))?;
        let th = drawing.thickness.get(&(true, rule_key(*r))).copied().unwrap_or(0.0) / 2.0;
        Some(((r.1, r.0 - th, r.2, r.0 + th), (c.0, c.1, c.2)))
    }).chain(drawing.strokes.iter().filter_map(|(r, th, c)| {
        let c = c.filter(|c| coloured(*c))?;
        Some(((r.1, r.0 - th / 2.0, r.2, r.0 + th / 2.0), (c.0, c.1, c.2)))
    })).collect();
    // the figures: a figure's block among the parts, or a chart's parts (charts, by its index there), each with the
    // box its region has, around its frame and its text: the reach is measured from what the region shows - the years
    // under the axis of yanbaor2_b997efc0…_46 stand in it, under the frame of its plot
    let around = |f: K4, bs: &[Blk]| bs.iter().flat_map(|b| b.r().boxes.clone()).fold(f, |k, x| {
        let x = x.r();
        (py::min(k.0, x.x()), py::min(k.1, x.baseline()), py::max(k.2, x.r()), py::max(k.3, x.top()))
    });
    let mut targets: Vec<(Option<usize>, Option<usize>, K4)> = vec![];
    for (i, p) in parts.iter().enumerate() {
        if let Some(b) = p.block() {
            let r = b.r();
            if let (Some(f), false, false) = (r.frame, r.picture, r.chart) {
                targets.push((Some(i), None, around(f, &[b.clone()])));
            }
        }
    }
    for (j, c) in charts.iter().enumerate() {
        if let (Some(f), true) = (c.2, c.1 > c.0) {
            let bs: Vec<Blk> = parts[c.0..c.1].iter().flat_map(part_blocks).collect();
            targets.push((None, Some(j), around(f, &bs)));
        }
    }
    if targets.is_empty() {
        return (parts, pictures, charts);
    }
    let in_range = |i: usize| pictures.iter().any(|p| p.0 <= i && i < p.1);
    let gap = |k: K4, f: K4| py::max_of([f.0 - k.2, k.0 - f.2, f.1 - k.3, k.1 - f.3, 0.0]);
    let alike = |a: Rgb, b: Rgb| like_colour(Some((a.0, a.1, a.2, 255)), Some(b));
    // a text box's swatch: the fill that ends right before it on its line - or under its first word, a swatch read as a
    // drawn bullet - and stands alone, no other fill of its colour touching it: the pieces a table's shaded row or
    // column is drawn in, one beside the other, are no swatches. The label is a name, with letters, set straight: a
    // value with a piece of shading before it is no label, nor is the turned title in the page's margin. And the swatch
    // holds none of the label's glyphs - but a drawn bullet's: the field set behind »問« at the head of each notice of a
    // newsletter is its ground
    let swatch = |x: &Bx| -> Option<(K4, Rgb)> {
        let x = x.r();
        let lh = x.lh();
        if !text_box(&x) || x.turned != 0.0 {
            return None;
        }
        let touch = |a: K4, b: K4| a.0 <= b.2 + lh / 8.0 && b.0 <= a.2 + lh / 8.0 && a.1 <= b.3 + lh / 8.0 && b.1 <= a.3 + lh / 8.0;
        fills.iter().filter(|(k, c)| {
            let (w, t) = (k.2 - k.0, k.3 - k.1);
            let mid = (k.1 + k.3) / 2.0;
            t <= MARK_SIZE * lh && w <= py::max(WIDE * lh, x.r() - x.x()) && py::min(w, t) >= 0.15 * lh
                && x.baseline() - lh / 4.0 <= mid && mid <= x.top()
                && k.0 < x.x() + lh / 2.0 && x.x() - WIDE * lh <= k.2
                && !fills.iter().any(|(o, d)| o != k && alike(*c, *d) && touch(*k, *o))
                && !x.words.iter().any(|w| {
                    let w = w.r();
                    let (cx, cy) = ((w.x + w.r) / 2.0, w.y + w.lh / 3.0);
                    w.text != DRAWN_BULLET && k.0 <= cx && cx <= k.2 && k.1 <= cy && cy <= k.3
                })
        }).min_by(|a, b| (x.x() - a.0 .2).abs().partial_cmp(&(x.x() - b.0 .2).abs()).unwrap()).cloned()
        // or a line: a line in a colour set on the label's line, over its baseline, that ends right before it - short,
        // half a line height at least and twice WIDE line heights at most - and stands alone, no other line of its
        // colour touching it: the samples of a chart's lines, solid, dotted and dashed, before »total HICP (left-hand
        // scale)«, »unprocessed food (left-hand scale)« and »energy (right-hand scale)« over the plot, which the layout
        // read as a paragraph of its own outside the chart's region. The rule drawn from the page's edge to a heading,
        // in the colour of the bars above it, is no sample (»Success for the 2017 Freshman Cohort«). A dashed line
        // drawn in pieces is one line where its pieces follow each other in one colour with less than half a line
        // height between them: the dashes before »other Asian countries«
        .or_else(|| {
            let on: Vec<&(K4, Rgb)> = lines.iter().filter(|(k, _)| {
                let mid = (k.1 + k.3) / 2.0;
                x.baseline() < mid && mid <= x.top() && k.2 <= x.x() + lh / 4.0
            }).collect();
            let last = on.iter().filter(|(k, _)| x.x() - WIDE * lh <= k.2).max_by(|a, b| a.0 .2.partial_cmp(&b.0 .2).unwrap())?;
            let c = last.1;
            let mut pieces: Vec<K4> = vec![last.0];
            let mut run = last.0;
            let mut left: Vec<&(K4, Rgb)> = on.iter().filter(|(k, d)| alike(c, *d) && k.2 < last.0 .0 + lh / 8.0).copied().collect();
            left.sort_by(|a, b| b.0 .2.partial_cmp(&a.0 .2).unwrap());
            for (k, _) in left {
                if run.0 - k.2 > lh / 2.0 {
                    break;
                }
                pieces.push(*k);
                run = (py::min(run.0, k.0), py::min(run.1, k.1), run.2, py::max(run.3, k.3));
            }
            let w = run.2 - run.0;
            (lh / 2.0 <= w && w <= 2.0 * WIDE * lh && !lines.iter().any(|(o, d)| !pieces.contains(o) && alike(c, *d) && touch(run, *o)))
                .then_some((run, c))
        })
    };
    // each part of the text that holds a swatch's label: its box, its line height and its swatches
    let mut items: Vec<(usize, K4, f64, Vec<(K4, Rgb)>)> = vec![];
    for (i, p) in parts.iter().enumerate() {
        let bs = part_blocks(p);
        if in_range(i) || bs.is_empty() || bs.iter().any(|b| { let r = b.r(); r.frame.is_some() || r.boxes.is_empty() || r.formula.as_ref().is_some_and(|f| !f.is_empty()) }) {
            continue;
        }
        // a block begins with a label: the paragraph beside a chart, read in one block with the values that have their
        // swatches, is no item of a legend; and a row of them is one line, a cell of it beginning with one - the other
        // an item whose swatch is a line (»# of deals closed« beside »Deal value ($M)«)
        let boxes: Vec<Bx> = bs.iter().flat_map(|b| b.r().boxes.clone()).collect();
        let sw: Vec<(K4, Rgb)> = boxes.iter().filter_map(|x| swatch(x)).collect();
        let begins = |b: &Blk| b.r().boxes.iter().min_by_key(|x| x.r().soi()).is_some_and(|x| swatch(x).is_some());
        let item = match p {
            Part::Row(_) => bs.iter().all(|b| b.r().boxes.len() == 1) && bs.iter().any(begins),
            _ => bs.iter().all(begins),
        };
        if sw.is_empty() || !item {
            continue;
        }
        let k = (py::min_of(bs.iter().map(|b| b.r().x())), py::min_of(bs.iter().map(|b| b.r().bottom())),
                 py::max_of(bs.iter().map(|b| b.r().r())), py::max_of(bs.iter().map(|b| b.r().top())));
        let k = sw.iter().fold(k, |k, (s, _)| (py::min(k.0, s.0), py::min(k.1, s.1), py::max(k.2, s.2), py::max(k.3, s.3)));
        items.push((i, k, py::median(boxes.iter().map(|x| x.r().lh())), sw));
    }
    // a label runs on over lines: the line stream writes right after the label's last word, set under the label where
    // it begins and within a line height, is the label's next line - »(incl. Royalties)« under »Cash Cost« in a chart's
    // legend, read by the layout as a block of its own - and goes where its item goes. Stream order is the tie: a line
    // set under a label that stream writes elsewhere is no line of it. The label begins where stream begins writing it
    // in its line: its words in a row of soi up to the word before the next line's first
    let ids: HashSet<usize> = items.iter().map(|x| x.0).collect();
    let runs_on = |have: &[Bx], x: &Bx| -> bool {
        let x = x.r();
        let s = x.soi();
        have.iter().any(|b| {
            let b = b.r();
            let words: Vec<Wd> = b.words.iter().cloned().collect();
            let Some(last) = words.iter().find(|w| w.r().soi + 1 == s) else { return false };
            let mut first = last.clone();
            while let Some(w) = words.iter().find(|w| w.r().soi + 1 == first.r().soi) {
                first = w.clone();
            }
            let lh = b.lh();
            (x.x() - first.r().x).abs() < lh / 2.0 && x.baseline() < b.baseline() && b.baseline() - x.top() < lh
        })
    };
    let mut lines_of: HashMap<usize, Vec<usize>> = HashMap::default(); // an item's part -> the parts of its labels' next lines
    for it in items.iter_mut() {
        let mut have: Vec<Bx> = part_blocks(&parts[it.0]).iter().flat_map(|b| b.r().boxes.clone()).collect();
        let mut grown = true;
        while grown {
            grown = false;
            for (j, p) in parts.iter().enumerate() {
                let bs = part_blocks(p);
                if ids.contains(&j) || lines_of.values().any(|v| v.contains(&j)) || in_range(j) || bs.is_empty()
                    || bs.iter().any(|b| { let r = b.r(); r.frame.is_some() || r.boxes.is_empty() || r.formula.as_ref().is_some_and(|f| !f.is_empty()) }) {
                    continue;
                }
                let mut bx: Vec<Bx> = bs.iter().flat_map(|b| b.r().boxes.clone()).collect();
                bx.sort_by_key(|x| x.r().soi());
                let mut seen = have.clone();
                if bx.iter().all(|x| { let r = runs_on(&seen, x); seen.push(x.clone()); r }) {
                    lines_of.entry(it.0).or_default().push(j);
                    have = seen;
                    let k = it.1;
                    it.1 = bs.iter().fold(k, |k, b| { let b = b.r(); (py::min(k.0, b.x()), py::min(k.1, b.bottom()), py::max(k.2, b.r()), py::max(k.3, b.top())) });
                    grown = true;
                }
            }
        }
    }
    // an item is a label of its own, with no text set right under it, within a line height and beginning where its
    // label begins, that is not an item too - the source a line under a legend, set from the page's margin, is no part
    // of an item: the names of the sites under a map, each with its description under it, are a list, its bullets in
    // the map's colours, and taken out of it the names stood apart from what they name
    let texts: Vec<(usize, K4)> = parts.iter().enumerate().filter(|(i, p)| !in_range(*i) && p.block().is_some_and(|b| b.r().frame.is_none()) || p.row().is_some())
        .map(|(i, p)| {
            let bs = part_blocks(p);
            (i, (py::min_of(bs.iter().map(|b| b.r().x())), py::min_of(bs.iter().map(|b| b.r().bottom())),
                 py::max_of(bs.iter().map(|b| b.r().r())), py::max_of(bs.iter().map(|b| b.r().top()))))
        }).filter(|(_, k)| k.0.is_finite()).collect();
    let parts_x: HashMap<usize, f64> = items.iter().map(|x| (x.0, py::min_of(part_blocks(&parts[x.0]).iter().map(|b| b.r().x())))).collect();
    items.retain(|(i, k, lh, _)| !texts.iter().any(|(j, o)| {
        let x = parts_x[i];
        !ids.contains(j) && j != i && !lines_of.get(i).is_some_and(|v| v.contains(j)) && (o.0 - x).abs() < lh / 2.0 && o.3 <= k.1 && k.1 - o.3 < *lh
    }));
    // the colours each figure draws in fills larger than a bullet, and thicker than a rule: the line drawn under a
    // map's key is no bar, and the bullets of the list of sites under the map, in its colour, no legend of the map -
    // and the colours of the drawings filled in one, a pie's slices
    let painted: Vec<(K4, Rgb)> = fills.iter().copied()
        .chain(drawing.curves.iter().filter_map(|c| c.5.map(|col| ((c.0, c.1, c.2, c.3), col)))).collect();
    let colours: Vec<Vec<Rgb>> = targets.iter().map(|t| {
        let fr = t.2;
        painted.iter().filter(|(k, _)| {
            let (cx, cy) = ((k.0 + k.2) / 2.0, (k.1 + k.3) / 2.0);
            fr.0 <= cx && cx <= fr.2 && fr.1 <= cy && cy <= fr.3 && py::max(k.2 - k.0, k.3 - k.1) > MARK_SIZE * h
                && py::min(k.2 - k.0, k.3 - k.1) > RULE_THICK
        }).map(|(_, c)| *c).collect()
    }).collect();
    let mut frames: Vec<K4> = targets.iter().map(|t| t.2).collect();
    let mut taken: HashMap<usize, usize> = HashMap::default(); // the item's part -> the figure it joins
    let mut grown = true;
    while grown {
        grown = false;
        for (i, k, lh, sw) in &items {
            if taken.contains_key(i) {
                continue;
            }
            let near = (0..targets.len())
                .filter(|&t| sw.iter().any(|(_, c)| colours[t].iter().any(|o| alike(*c, *o))) && gap(*k, frames[t]) <= WIDE * lh)
                .min_by(|&a, &b| gap(*k, frames[a]).partial_cmp(&gap(*k, frames[b])).unwrap());
            if let Some(t) = near {
                taken.insert(*i, t);
                let f = frames[t];
                frames[t] = (py::min(f.0, k.0), py::min(f.1, k.1), py::max(f.2, k.2), py::max(f.3, k.3));
                grown = true;
            }
        }
    }
    // and labels that stream writes within a figure's own text - after some of it and before more of it, with nothing
    // of the page's other parts written in between - are the figure's, where they stand within its reach, WIDE line
    // heights of their own or of the figure's text, the smaller: a banner set large over the page, »Q1 April–June
    // 2016«, reached the chart under the report's title. the months under the plot of Figure SA4, »Jan … Dec«, which
    // stream writes between the axis's »2000« and its »0«, stood as a line of their own after the chart's region.
    // Stream order is the tie, the reach keeps them near. A label is lines each a block of its own: a paragraph, or a
    // table, written in the run says the run is not the figure's alone - the columns of text that stream writes between
    // the running foot and a map, the table under the highlighted column read as a figure
    let own_soi = |t: usize, taken: &HashMap<usize, usize>| -> Vec<usize> {
        let (b, c, _) = targets[t];
        let mut bs: Vec<Blk> = match (b, c) {
            (Some(i), _) => part_blocks(&parts[i]),
            (None, Some(j)) => parts[charts[j].0..charts[j].1].iter().flat_map(part_blocks).collect(),
            _ => vec![],
        };
        bs.extend(taken.iter().filter(|(_, x)| **x == t).flat_map(|(i, _)| part_blocks(&parts[*i])));
        bs.iter().flat_map(|b| b.r().boxes.iter().map(|x| x.r().soi()).collect::<Vec<_>>()).collect()
    };
    let target_of = |i: usize| targets.iter().position(|x| x.0 == Some(i) || x.1.is_some_and(|j| charts[j].0 <= i && i < charts[j].1));
    let text_part = |p: &Part| {
        let bs = part_blocks(p);
        !bs.is_empty() && !bs.iter().any(|b| { let r = b.r(); r.frame.is_some() || r.boxes.is_empty() || r.formula.as_ref().is_some_and(|f| !f.is_empty()) })
    };
    for t in 0..targets.len() {
        let own = own_soi(t, &taken);
        let flh = {
            let (b, c, _) = targets[t];
            let bs: Vec<Blk> = match (b, c) {
                (Some(i), _) => part_blocks(&parts[i]),
                (None, Some(j)) => parts[charts[j].0..charts[j].1].iter().flat_map(part_blocks).collect(),
                _ => vec![],
            };
            let lhs: Vec<f64> = bs.iter().flat_map(|b| b.r().boxes.iter().map(|x| x.r().lh()).collect::<Vec<_>>()).collect();
            if lhs.is_empty() { f64::INFINITY } else { py::median(lhs) }
        };
        let (Some(&lo), Some(&hi)) = (own.iter().min(), own.iter().max()) else { continue };
        // the parts stream writes within the figure's text, a table's cells too
        let boxes_of = |p: &Part| -> Vec<Bx> {
            match p {
                Part::Table(t) => t.r().rows.iter().flat_map(|r| r.r().cells.iter().flat_map(|c| c.r().boxes.clone()).collect::<Vec<_>>()).collect(),
                _ => part_blocks(p).iter().flat_map(|b| b.r().boxes.clone()).collect(),
            }
        };
        let within: Vec<usize> = (0..parts.len()).filter(|&i| target_of(i).is_none() && !taken.contains_key(&i))
            .filter(|&i| boxes_of(&parts[i]).iter().any(|x| lo < x.r().soi() && x.r().soi() < hi)).collect();
        // all of each wholly within, text that stands within reach - or the run is not the figure's alone
        let near = |i: usize| {
            let bs = part_blocks(&parts[i]);
            if bs.is_empty() || !text_part(&parts[i]) {
                return None;
            }
            let all_in = bs.iter().all(|b| b.r().boxes.len() == 1 && b.r().boxes.iter().all(|x| lo < x.r().soi() && x.r().soi() < hi));
            let k = (py::min_of(bs.iter().map(|b| b.r().x())), py::min_of(bs.iter().map(|b| b.r().bottom())),
                     py::max_of(bs.iter().map(|b| b.r().r())), py::max_of(bs.iter().map(|b| b.r().top())));
            let lh = py::median(bs.iter().flat_map(|b| b.r().boxes.iter().map(|x| x.r().lh()).collect::<Vec<_>>()));
            (all_in && !in_range(i) && gap(k, frames[t]) <= WIDE * py::min(lh, flh)).then_some(k)
        };
        let ks: Vec<Option<K4>> = within.iter().map(|&i| near(i)).collect();
        if within.is_empty() || ks.iter().any(|k| k.is_none()) {
            continue;
        }
        for (&i, k) in within.iter().zip(ks) {
            let k = k.unwrap();
            taken.insert(i, t);
            let f = frames[t];
            frames[t] = (py::min(f.0, k.0), py::min(f.1, k.1), py::max(f.2, k.2), py::max(f.3, k.3));
        }
    }
    if taken.is_empty() {
        return (parts, pictures, charts);
    }
    // an item's labels' next lines go with it
    for (i, t) in taken.clone() {
        for j in lines_of.get(&i).into_iter().flatten() {
            taken.insert(*j, t);
        }
    }
    // the figure's block takes the items' blocks as its labels; a chart's parts end with them
    let mut out: Vec<Part> = vec![];
    let mut at: Vec<usize> = vec![0; parts.len() + 1]; // each old part's place among the new ones
    let ends: HashMap<usize, usize> = targets.iter().enumerate().filter_map(|(t, x)| x.1.map(|j| (charts[j].1 - 1, t))).collect();
    let of = |t: usize| -> Vec<usize> {
        let mut v: Vec<usize> = taken.iter().filter(|(_, x)| **x == t).map(|(i, _)| *i).collect();
        v.sort();
        v
    };
    for (i, p) in parts.iter().enumerate() {
        at[i] = out.len();
        if taken.contains_key(&i) {
            continue;
        }
        if let Some(t) = targets.iter().position(|x| x.0 == Some(i)) {
            let b = p.block().unwrap();
            let joined: Vec<Blk> = of(t).iter().flat_map(|j| part_blocks(&parts[*j])).collect();
            if !joined.is_empty() {
                let mut w = b.w();
                w.frame = Some(frames[t]);
                let mut labels = w.blocks.clone().unwrap_or_default();
                labels.extend(joined.iter().cloned());
                w.blocks = Some(labels);
                w.boxes.extend(joined.iter().flat_map(|x| x.r().boxes.clone()));
                w.boxes.sort_by_key(|x| x.r().soi());
            }
        }
        out.push(p.clone());
        if let Some(&t) = ends.get(&i) {
            for j in of(t) {
                out.push(parts[j].clone());
            }
        }
    }
    at[parts.len()] = out.len();
    // the places of the pictures and charts among the new parts: a chart ends after its legend
    let place = |c: &(usize, usize, Option<K4>)| -> (usize, usize, Option<K4>) {
        let t = targets.iter().position(|x| x.1.is_some_and(|j| charts[j].0 == c.0 && charts[j].1 == c.1));
        match t {
            Some(t) => (at[c.0], at[c.1 - 1] + 1 + of(t).len(), Some(frames[t])),
            None => (at[c.0], at[c.1], c.2),
        }
    };
    let pictures: Vec<(usize, usize, Option<K4>)> = pictures.iter().map(place).collect();
    let charts: Vec<(usize, usize, Option<K4>)> = charts.iter().map(place).collect();
    (out, pictures, charts)
}
