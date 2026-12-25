//! Tables as they are written: a table's rows as fields, one per column (table_rows and its tests), a
//! cell's text (cell_text, grid_text), a cell split at a gutter (split_cell); and the parts made ready to be written -
//! rows that are no table's (singles), the grids' tables in place (in_grids), a table cut where its head comes again
//! (head_again).
use crate::bands::{height_of, turned};
use crate::blocks::Blk;
use crate::boundaries::{numeric, SIGNS};
use crate::drawing::{FillBox, Rule};
use crate::geometry::{overlaps, EDGE_NOISE};
use crate::grids::{centred_over, glyph_box, ruled_off};
use crate::hidden::WIDE;
use crate::words::HALFWAY;
use crate::layout::{Box_, Bx};
use crate::parts::{block_of, merge, BoxEdges, Edges, Part, Row, Rw, Slot, Table, Tb};
use crate::py;
use crate::records::{identical, next_id, Rec};
use crate::regions::G2;
use crate::unicode;
use crate::writer::{formula_line, numbered};
use crate::maps::{IndexMap, IndexSet};
use std::collections::BTreeMap;
use crate::maps::{HashMap, HashSet};
use std::sync::LazyLock;

type K4 = (f64, f64, f64, f64);

/// A field of a table's row (table_rows): its text, or a slot a cell covers - from the left (LEFT) or from above (UP).
#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Text(String),
    Left,
    Up,
}

impl Field {
    /// `str(c).strip()`: the text, or a covered slot's mark (Covered).
    pub fn mark(&self) -> String {
        match self {
            Field::Text(t) => py::strip(t).to_string(),
            Field::Left => "|".into(),
            Field::Up => "^^ |".into(),
        }
    }
    /// `bool(c)`: text that is not empty; a covered slot is nothing.
    pub fn truthy(&self) -> bool {
        matches!(self, Field::Text(t) if !t.is_empty())
    }
    fn empty(&self) -> bool {
        matches!(self, Field::Text(t) if t.is_empty())
    }
}

/// A tag in written text (styled, write): the text's own < and > are &lt; and &gt;
static TAG: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"<[^>]*>").unwrap());
/// a mark of hidden text where it stands (Hidden.mark)
static HIDDEN_MARK: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r" ?<span hidden [^>]*></span>").unwrap());
static BRACKETED: LazyLock<regex::Regex> = LazyLock::new(|| {
    let s = py::S;
    regex::Regex::new(&format!(r"^(?:\(?[$€£¥]?[{s}]?\d[\d.,{s}]*(\)%?|%))\z")).unwrap()
});

fn boxes_in(bd: &[Blk]) -> Vec<Bx> {
    bd.iter().flat_map(|b| b.r().boxes.clone()).collect()
}

/// A cell over several lines gets <br>, also between the lines of turned text (turned_blocks). A line that is only the
/// tail of a hyphenation stands with the line before. Boxes side by side on a line are one line of the cell, with a
/// space between them, as in a grid (grid_text): the dash of a list item and its text, »– Transition risks: …«, in the
/// summary drawn over three rows.
pub fn cell_text(block: &Blk) -> String {
    grid_text(block)
}

/// The lines of a cell as the page has them, top to bottom (the rendered page is the reference), where they stand in
/// one column, each over or under every other: over some of its width, and wholly above or below it (its lowest
/// baseline and the top of its glyphs; None for text turned against the page, whose lines do not go down the page:
/// »المستوى« and »1« up the side of a table, read in their own direction). In a drawn cell that holds the lines of
/// several rows, stream wrote the last two lines first: the earnings per share »1.03 / 1.02« before »469,333 … 53,711«
/// of the 2019 column above them, so that by its lines Net Sales read 1.03. Where two things stand side by side, or one
/// in the lines of the other, stream's order stands: a sheet printed into one drawn cell is written as stream gives it,
/// row by row, and set in columns it would come apart by its columns.
pub fn page_order<T: Clone>(items: Vec<T>, place: impl Fn(&T) -> Option<(f64, f64, f64, f64)>) -> Vec<T> {
    let Some(at) = items.iter().map(&place).collect::<Option<Vec<(f64, f64, f64, f64)>>>() else { return items };
    let column = at.iter().enumerate().all(|(i, a)| at[i + 1..].iter().all(|b| overlaps(a.0, a.1, b.0, b.1) && (a.2 >= b.3 || b.2 >= a.3)));
    if !column {
        return items;
    }
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&i, &j| at[j].2.partial_cmp(&at[i].2).unwrap_or(std::cmp::Ordering::Equal));
    order.into_iter().map(|i| items[i].clone()).collect()
}

/// A box's place in page_order: the left and right of its glyphs, its baseline and the top of its glyphs.
fn box_place(x: &Bx) -> Option<(f64, f64, f64, f64)> {
    let k = glyph_box(x);
    (x.r().turned == 0.0).then_some((k.0, k.2, x.baseline(), k.3))
}

/// A cell in a grid (grid_cells): its boxes as the page has them (page_order), a space between two that stand side by
/// side on a line - the next one to the right of the one before, at its height - and <br> between lines. A formula is
/// its line (formulas_of), where it stands beside something in a row: »+« and »2« opening the second line of formula 15
/// stood in a row with it, and its numerators and denominators were read as lines of a cell.
pub fn grid_text(block: &Blk) -> String {
    let b = block.r();
    if b.formula.is_some() {
        let words: Vec<crate::layout::Wd> = b.boxes.iter().filter(|x| !identical(Some(*x), b.number.as_ref())).flat_map(|x| x.r().words.clone()).collect();
        return numbered(&formula_line(&words, true), b.number.as_ref(), &b.boxes, " ", true);
    }
    let mut out = String::new();
    let mut before: Option<Bx> = None;
    for x in &page_order(b.boxes.clone(), box_place) {
        let t = x.r().written();
        if t.is_empty() {
            continue;
        }
        if !out.is_empty() {
            let (k, n) = (glyph_box(before.as_ref().unwrap()), glyph_box(x));
            out += if overlaps(k.1, k.3, n.1, n.3) && n.0 >= k.2 { " " } else { "<br>" };
        }
        out += &t.replace('\n', "<br>");
        before = Some(x.clone());
    }
    out
}

/// A cell that stands across the edge between two of the table's columns, with air there, is a cell in each: a line of
/// it is cut at a wide gap that stands in the gutter between them - the one of its gaps that holds most of the gutter -
/// where the gap stands out from the line's other gaps: »SQuAD  MNLI-m  SST-2« over three columns of numbers,
/// »Chance-expected  Raw excess« over two, »Boring  Terrænkote  AFR-kote …«, »Total  3 368 392«. A word gap is no air:
/// a line of text over several columns, a heading or a note, has its words across the gutters, and a gap that is wide
/// only as the line's others are is a justified line's. Heads set close are cut where the air is not wide: a line that
/// falls, cut at its gap in each gutter it crosses, into pieces that each stand in one column, centred on the values
/// under them there, with the air at the gutters wider than all the line's other gaps - »Avg. rank« and »#wins« over
/// »35.8« and »0.0«, 0.64 em apart where »Avg.« and »rank« are 0.40 em apart. A heading over several columns is not cut
/// so: its pieces are centred on columns only by chance. A line of two words has no other gap to tell its air from a
/// word gap by: »Reclassified from« in a head centred over three years, its words centred on the last two by chance. A
/// line with air between all its words is cut where it falls into three pieces or more, each centred on a column of its
/// own: »Rinse Sensitivity resolution roughness« over four columns. Nor does a column of currency signs or marks alone
/// have values to centre on: »one« of »one year or« over the »$« of »$ 187«. Between two numbers on a cell's one line
/// there is no text to stand out from: »1024  4096  16« in the row »big« under a row that spans the columns, ».« for no
/// figure in each of the columns of »2025 Q1« - but not in a number written in groups, nor in a mark of full stops,
/// which are one value each (boundaries_of: »des 1 600 entreprises« in a paragraph across a table). Nor need the air be
/// wide there, between two numbers alone on the cell's line, where the gutter of the table goes through it: a table set
/// close has its values nearer each other than twice the page's word gap, and the head shows the columns - »207.090
/// 259.747« under »DL8.5« and »DL8.5 lb« in the lower part of TABLE III, 0.9 em apart where the page's word gap is
/// 0.47, in two rows only under the head, too few for a column of numbers on the page's lines. At least half a word
/// gap, as between numbers on a line (boundaries_of), and a line of values only: »July 25, 2019« in »Single models on
/// test (as of July 25, 2019)« over the columns of table 6, and a sign without digits, »0.487 → 0.914«, are no two
/// values. Nor is a number that opens with a sign after a number: it is the far end of a range, as a sign after a
/// number at a word gap joins one (boundaries_of) - »5,5 –6,5« under »Ursprüngliche Prognose für 2025«, cut at a gutter
/// of the table inside that column, stood as two values, the second one negative. The lines of the cell go with the
/// piece over whose columns they stand: »(v1.1/2.0)« under »SQuAD«.
pub fn split_cell(c: &Blk, g_: &[G2], under: &[Option<G2>]) -> Vec<Blk> {
    // the gutters the cell is cut at
    let mut cut: HashSet<usize> = HashSet::default();
    // per line, its pieces and the gutter each piece after the first is cut from the one before at
    let mut pieces: Vec<Vec<(Vec<crate::layout::Wd>, Option<usize>)>> = vec![];
    let boxes = c.r().boxes.clone();
    for b in &boxes {
        let br = b.r();
        let mut gap: HashMap<(u64, u64), crate::layout::Gp> = HashMap::default();
        if !(br.turned != 0.0 || br.formula_box) {
            for g in br.line().r().gaps.iter() {
                gap.insert((g.r().left.id(), g.r().right.id()), g.clone());
            }
        }
        let words = br.words.clone();
        // a line of values: every word a number with digits, none with letters or punctuation after it
        let values = boxes.len() == 1 && words.iter().all(|w| {
            let w = w.r();
            numeric(&w) && w.text.chars().any(unicode::isdigit) && w.text.chars().last().is_some_and(|ch| !",;:".contains(ch))
        });
        // gutter -> (overlap, the gap's place in the line, the gap): each gutter's air is one gap
        let mut at: IndexMap<usize, (f64, usize)> = IndexMap::default();
        for j in 0..words.len().saturating_sub(1) {
            let (v, w) = (&words[j], &words[j + 1]);
            let Some(g) = gap.get(&(v.id(), w.id())) else { continue };
            let gr = g.r();
            let first: String = w.r().text.chars().take(1).collect();
            if gr.group || !(gr.wide || values && gr.width() >= gr.ws / WIDE && !gr.grid && !SIGNS.contains(&first.as_str())) {
                continue;
            }
            let (vr, wx) = (v.r().r, w.r().x);
            for (k, &(lo, hi)) in g_.iter().enumerate() {
                let o = py::min(wx, hi) - py::max(vr, lo);
                if overlaps(vr, wx, lo, hi) && at.get(&k).is_none_or(|a| o > a.0) {
                    at.insert(k, (o, j));
                }
            }
        }
        // gutter -> (overlap, the gap's place in the line) for every gap at a gutter, wide or not
        let mut near: IndexMap<usize, (f64, usize)> = IndexMap::default();
        for j in 0..words.len().saturating_sub(1) {
            let (v, w) = (&words[j], &words[j + 1]);
            let Some(g) = gap.get(&(v.id(), w.id())) else { continue };
            if g.r().group {
                continue;
            }
            let (vr, wx) = (v.r().r, w.r().x);
            for (k, &(lo, hi)) in g_.iter().enumerate() {
                let o = py::min(wx, hi) - py::max(vr, lo);
                if overlaps(vr, wx, lo, hi) && near.get(&k).is_none_or(|a| o > a.0) {
                    near.insert(k, (o, j));
                }
            }
        }
        // heads set close: cut at each gutter, the line falls into pieces that each stand centred on the column under
        // it, though the air between them is not wide
        let close = near.values().any(|&(_, j)| !at.values().any(|&(_, i)| i == j)) && {
            let places: HashMap<usize, usize> = near.iter().map(|(&k, &(_, j))| (j, k)).collect();
            let width = |j: usize| gap.get(&(words[j].id(), words[j + 1].id())).map(|g| g.r().width());
            // the line's other gaps are its word gaps; a line cut in two pieces with no other gap shows none to measure
            // the air by, where three pieces or more each centred on a column of its own are no chance
            let others: Vec<f64> = (0..words.len().saturating_sub(1)).filter(|j| !places.contains_key(j)).filter_map(width).collect();
            let mut pieces: Vec<(f64, f64)> = vec![(words[0].r().x, words[0].r().r)];
            for (j, w) in words[1..].iter().enumerate() {
                if places.contains_key(&j) {
                    pieces.push((w.r().x, w.r().r));
                }
                pieces.last_mut().unwrap().1 = w.r().r;
            }
            // each piece stands in one column, between the gutters around it, centred on the values under it in that column
            let tol = EDGE_NOISE * br.lh();
            (!others.is_empty() || pieces.len() > 2) && places.keys().all(|&j| width(j).is_some_and(|w| w > others.iter().copied().fold(0.0, py::max))) && pieces.iter().all(|&(x, r)| {
                let m = (x + r) / 2.0;
                let k = g_.iter().filter(|&&(lo, hi)| (lo + hi) / 2.0 < m).count();
                (k == 0 || x > g_[k - 1].0) && (k == g_.len() || r < g_[k].1)
                    && under.get(k).copied().flatten().is_some_and(|(lo, hi)| (m - (lo + hi) / 2.0).abs() <= tol)
            })
        };
        let mut by_place: IndexMap<usize, usize> = IndexMap::default();
        for (k, (_, j)) in if close { &near } else { &at } {
            by_place.insert(*j, *k);
        }
        let rest: Vec<f64> = (0..words.len().saturating_sub(1)).filter(|j| !by_place.contains_key(j))
            .filter_map(|j| gap.get(&(words[j].id(), words[j + 1].id())).map(|g| g.r().width())).collect();
        let by_place: IndexMap<usize, usize> = by_place.into_iter().filter(|(j, _)| {
            close || rest.is_empty() || gap[&(words[*j].id(), words[*j + 1].id())].r().width() >= WIDE * py::max_of(rest.iter().copied())
                || boxes.len() == 1 && numeric(&words[*j].r()) && numeric(&words[*j + 1].r())
        }).collect();
        let mut parts: Vec<(Vec<crate::layout::Wd>, Option<usize>)> = vec![(vec![words[0].clone()], None)];
        for (j, w) in words[1..].iter().enumerate() {
            if let Some(k) = by_place.get(&j) {
                parts.push((vec![], Some(*k)));
            }
            parts.last_mut().unwrap().0.push(w.clone());
        }
        cut.extend(by_place.values().copied());
        pieces.push(parts);
    }
    if cut.is_empty() {
        return vec![c.clone()];
    }
    // each piece in the slot after the gutter it is cut at; a line that is not cut stands in the slot its middle
    // stands in
    let mut k_: Vec<usize> = cut.into_iter().collect();
    k_.sort();
    let mut out: BTreeMap<usize, Vec<Bx>> = BTreeMap::new();
    for (b, parts) in boxes.iter().zip(&pieces) {
        for (d, k) in parts {
            let s = if parts.len() > 1 {
                match k { Some(k) => k_.iter().position(|m| m == k).unwrap() + 1, None => 0 }
            } else {
                let mid = (d[0].r().x + d[d.len() - 1].r().r) / 2.0;
                k_.iter().filter(|&&m| (g_[m].0 + g_[m].1) / 2.0 < mid).count()
            };
            out.entry(s).or_default().push(Rec::new(Box_ { words: d.clone(), line: b.r().line.clone(), formula_box: false, garbled: false, turned: 0.0, id: next_id() }));
        }
    }
    out.into_values().map(block_of).collect()
}

pub fn cell_ends(c: &Blk) -> Vec<f64> {
    c.r().boxes.iter().map(|b| py::max_of(b.r().words.iter().map(|w| w.r().raw.as_ref().unwrap().r().end.unwrap()))).collect()
}

pub fn digits_ends(c: &Blk) -> Vec<f64> {
    let mut out = vec![];
    for b in c.r().boxes.iter() {
        let ws = b.r().words.clone();
        let end = |w: &crate::layout::Wd| w.r().raw.as_ref().unwrap().r().end.unwrap();
        let last = py::max_by_key(ws.iter(), |w| end(w)).unwrap();
        let text = ws.iter().map(|w| w.r().text.clone()).collect::<Vec<_>>().join(" ");
        let raw = last.r().raw.clone().unwrap();
        out.push(if BRACKETED.is_match(&text) { raw.r().hung.unwrap_or(raw.r().end.unwrap()) } else { raw.r().end.unwrap() });
    }
    out
}

/// The cells end at the edge e: each of their lines where it ends, or each where its digits end.
pub fn set_at(cs: &[Blk], e: f64, lh: f64) -> bool {
    [cell_ends as fn(&Blk) -> Vec<f64>, digits_ends].iter().any(|f| cs.iter().all(|c| f(c).iter().all(|v| (v - e).abs() <= EDGE_NOISE * lh)))
}

fn own_cells(m: usize, t: &Tb, body: &[G2]) -> Vec<Blk> {
    t.r().rows.iter().flat_map(|r| r.r().cells.clone()).filter(|c| body[m].0 <= c.x() && c.rt() <= body[m].1).collect()
}

pub fn column_edge(m: usize, t: &Tb, body: &[G2]) -> Option<f64> {
    edge_of(&own_cells(m, t, body))
}

/// Where the cells end on the right, when there are two at least and all of them end there.
fn edge_of(own: &[Blk]) -> Option<f64> {
    if own.len() < 2 {
        return None;
    }
    let lh = py::min_of(boxes_in(own).iter().map(|b| b.lh()));
    for f in [cell_ends as fn(&Blk) -> Vec<f64>, digits_ends] {
        let e: Vec<f64> = own.iter().flat_map(f).collect();
        let mid = py::median(e.iter().copied());
        if e.iter().all(|v| (v - mid).abs() <= EDGE_NOISE * lh) {
            return Some(mid);
        }
    }
    None
}

/// The column's edge on the left, the same way: where its own cells begin, when all of them begin there.
pub fn column_start(m: usize, t: &Tb, body: &[G2]) -> Option<f64> {
    let own = own_cells(m, t, body);
    if own.len() < 2 {
        return None;
    }
    let bs = boxes_in(&own);
    let e: Vec<f64> = bs.iter().map(|b| b.x()).collect();
    let mid = py::median(e.iter().copied());
    let lh = py::min_of(bs.iter().map(|b| b.lh()));
    if e.iter().all(|v| (v - mid).abs() <= EDGE_NOISE * lh) { Some(mid) } else { None }
}

/// The rule drawn right under the cell - under its last line, within a glyph height - that stands under no
/// other cell of its row and is wider than the cell, or None.
pub fn rule_under(c: &Blk, others: &[Blk], horizontals: &[Rule]) -> Option<G2> {
    let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
    let (bottom, x, r) = (c.bottom(), c.x(), c.rt());
    let under: Vec<Rule> = horizontals.iter().filter(|&&(y, a, b)| bottom - lh < y && y < bottom && overlaps(a, b, x, r)).copied().collect();
    let (_, a, b) = py::max_by_key(under.into_iter(), |r| *r)?;
    if a < x && r < b && !others.iter().any(|d| overlaps(a, b, d.x(), d.rt())) { Some((a, b)) } else { None }
}

/// The rule under the cell together with the rules beside it on the same line, each a gap narrower than a glyph height
/// from the next, that no other cell of the row stands over: a run of them for each place it can begin and end.
fn rules_beside(rule: G2, c: &Blk, others: &[Blk], horizontals: &[Rule]) -> Vec<G2> {
    let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
    let Some(&(y, _, _)) = horizontals.iter().find(|r| (r.1, r.2) == rule && c.bottom() - lh < r.0 && r.0 < c.bottom()) else { return vec![] };
    let free: Vec<G2> = horizontals.iter().filter(|r| (r.0 - y).abs() <= EDGE_NOISE * lh && !others.iter().any(|d| overlaps(r.1, r.2, d.x(), d.rt()))).map(|r| (r.1, r.2)).collect();
    let (mut from, mut to) = (vec![rule.0], vec![rule.1]);
    while let Some(r) = free.iter().find(|r| r.1 <= from[from.len() - 1] && from[from.len() - 1] - r.1 < lh) {
        from.push(r.0);
    }
    while let Some(r) = free.iter().find(|r| r.0 >= to[to.len() - 1] && r.0 - to[to.len() - 1] < lh) {
        to.push(r.1);
    }
    from.iter().flat_map(|&a| to.iter().map(move |&b| (a, b))).filter(|&r| r != rule).collect()
}

/// The rule under the cell (rule_under) when the cell is centred on it within a glyph height, or else, where the rule
/// goes under several columns, on it and the rules beside it that stand under no other cell of the row (rules_beside:
/// »Number and nature of facilities« over the rule of three columns and the one of »Total«, in the middle of both) - a
/// head beside others, no value: that is its own column's, wherever on the rule it is set -, or, for a cell alone in
/// its row, a head over the table, when the rule begins at a column after the first: the rule under it when it stands
/// over the rule's middle, or the rule that ties it to the row under it (head_rules: right under it, across it, over
/// two cells of that row or more and cutting none, the head written by stream with that row). A rule from the table's
/// edge is the border of the row, under a head set right (»2025«), while one that begins at a column of numbers is the
/// head's: »Effectifs au 31 décembre«, set off the middle of its rule over the columns of »Europe«, »dont France« and
/// »Afrique«; »December 31,« set right over its rule over 2006, 2005 and 2004; »Year Ended December 31,« over a rule
/// further down than a glyph height, over 2003, 2002 and 2001. A value beside others in its row stands over the rule of
/// a group of columns (»-38%« under the band of 2025), and an hour alone in its row stands at one end of the row's
/// border, written with the hours over and under it (»0« in a timetable). under: the cells of the row under the cell,
/// table: the table's cells. Or None.
pub fn own_rule(c: &Blk, others: &[Blk], horizontals: &[Rule], g_: &[G2], body: &[G2], under: &[Blk], table: &[Blk]) -> Option<G2> {
    let after_first = |a: f64| column_begins_at(a, g_, body).unwrap_or(0) > 0;
    if let Some(rule) = rule_under(c, others, horizontals) {
        let mid = (rule.0 + rule.1) / 2.0;
        let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
        let off = |(a, b): G2| ((a + b) / 2.0 - (c.x() + c.rt()) / 2.0).abs();
        let several = column_begins_at(rule.0, g_, body).zip(column_ends_at(rule.1, g_, body)).is_some_and(|(f, l)| f < l);
        if off(rule) > lh && several && !others.is_empty() && !valued(&cell_text(c)) {
            if let Some(whole) = rules_beside(rule, c, others, horizontals).into_iter().filter(|&r| off(r) <= lh).min_by(|p, q| off(*p).total_cmp(&off(*q))) {
                return Some(whole);
            }
        }
        if off(rule) <= lh
            || others.is_empty() && c.x() <= mid && mid <= c.rt() && after_first(rule.0) {
            return Some(rule);
        }
    }
    if !others.is_empty() {
        return None;
    }
    let tied = crate::regions::head_rules(under, std::slice::from_ref(c), table, horizontals);
    let (_, a, b) = py::max_by_key(tied.into_iter().filter(|r| after_first(r.1)), |r| *r)?;
    Some((a, b))
}

/// The column a rule that begins at x begins at - the one after the gutter it begins in, or the one whose text it is
/// trimmed into by less than the narrowest gutter is wide - or None. A table of one column has no gutter: a rule begins
/// at its column (the rows of a table the distances read that a grid took the rest of).
pub fn column_begins_at(x: f64, g_: &[G2], body: &[G2]) -> Option<usize> {
    let m = (0..g_.len() + 1).find(|&m| x <= body[m].1 || m == g_.len()).unwrap();
    if g_.is_empty() || x - body[m].0 < py::min_of(g_.iter().map(|&(lo, hi)| hi - lo)) { Some(m) } else { None }
}

/// The column a rule that ends at x ends at, the same way from the right, or None.
pub fn column_ends_at(x: f64, g_: &[G2], body: &[G2]) -> Option<usize> {
    let m = (0..g_.len() + 1).rev().find(|&m| x >= body[m].0 || m == 0).unwrap();
    if g_.is_empty() || body[m].1 - x < py::min_of(g_.iter().map(|&(lo, hi)| hi - lo)) { Some(m) } else { None }
}

/// The groups of columns a row's texts repeat over (the group): [(first, last), ...], the widest run of them,
/// or [].
pub fn groups_of(texts: &[String]) -> Vec<(usize, usize)> {
    let mut best: Vec<(usize, usize)> = vec![];
    for p in 2..texts.len() / 2 + 1 {
        for a in 0..(texts.len() + 1).saturating_sub(2 * p) {
            let block = &texts[a..a + p];
            if !block.iter().all(|t| !t.is_empty()) || block.iter().collect::<HashSet<_>>().len() < p {
                continue;
            }
            let mut n = 1;
            while py::slice(texts, (a + n * p) as i64, (a + (n + 1) * p) as i64) == block {
                n += 1;
            }
            if n >= 2 && n * p > best.iter().map(|(f, l)| l - f + 1).sum::<usize>() {
                best = (0..n).map(|i| (a + i * p, a + i * p + p - 1)).collect();
            }
        }
    }
    best
}

/// Whether a box (a, b) is centred on a box whose edges stand in the gutters around the columns f to l - at the
/// table's edge no further beyond their text than the gutter on the other side is wide.
pub fn centred_on(a: f64, b: f64, f: usize, l: usize, g_: &[G2], body: &[G2]) -> bool {
    let before = if f > 0 { Some(g_[f - 1]) } else { None };
    let after = if l < g_.len() { Some(g_[l]) } else { None };
    let lo = (match before { Some(bf) => bf.0, None => body[f].0 - after.map_or(0.0, |af| af.1 - af.0) }, body[f].0);
    let hi = (body[l].1, match after { Some(af) => af.1, None => body[l].1 + before.map_or(0.0, |bf| bf.1 - bf.0) });
    let m = (a + b) / 2.0;
    (lo.0 + hi.0) / 2.0 <= m && m <= (lo.1 + hi.1) / 2.0
}

/// Whether the cell lines up with the columns f to l (the group): centred on a box whose edges stand in the
/// gutters around them, at the table's edge no further beyond their text than the gutter on the other side is
/// wide, or over a rule of its own (rule_under) that begins at f and ends at l.
pub fn lines_up(c: &Blk, f: usize, l: usize, others: &[Blk], g_: &[G2], body: &[G2], horizontals: &[Rule]) -> bool {
    if centred_on(c.x(), c.rt(), f, l, g_, body) {
        return true;
    }
    rule_under(c, others, horizontals).is_some_and(|rule| column_begins_at(rule.0, g_, body) == Some(f) && column_ends_at(rule.1, g_, body) == Some(l))
}

/// The row's fields: each cell's text in its column, a cell under another in the same column after <br>.
pub fn fields_of(cells: &[Blk], ks: &[usize], g_: &[G2]) -> Vec<String> {
    let mut fields: Vec<String> = vec![String::new(); g_.len() + 1];
    let mut last: Vec<Option<Blk>> = vec![None; g_.len() + 1];
    // the cells of a field as the page has them (page_order), each in the place one of them had
    let mut placed: Vec<(Blk, usize)> = cells.iter().cloned().zip(ks.iter().copied()).collect();
    for k in ks.iter().copied().collect::<IndexSet<usize>>() {
        let at: Vec<usize> = (0..placed.len()).filter(|&i| placed[i].1 == k && placed[i].0.has_boxes()).collect();
        let field: Vec<Blk> = at.iter().map(|&i| placed[i].0.clone()).collect();
        let field = page_order(field, |c| {
            let bs = &c.r().boxes;
            bs.iter().all(|x| x.r().turned == 0.0).then(|| {
                (c.x(), c.rt(), py::min_of(bs.iter().map(|x| x.baseline())), py::max_of(bs.iter().map(|x| glyph_box(x).3)))
            })
        });
        for (&i, c) in at.iter().zip(field) {
            placed[i].0 = c;
        }
    }
    for (c, k) in placed.iter() {
        let (c, k) = (c, *k);
        // cell below, same field
        let under = last[k].as_ref().is_some_and(|l| c.top() <= py::min_of(l.r().boxes.iter().map(|b| b.baseline())));
        let text = cell_text(c);
        if text.is_empty() {
            continue;
        }
        fields[k] = if fields[k].is_empty() { text } else { format!("{}{}{}", fields[k], if under { "<br>" } else { " " }, text) };
        last[k] = Some(c.clone());
    }
    fields
}

/// The cell stands on the fill: the fill holds each of its lines' width, a fifth of a glyph height spared at
/// each end, at the height of its lower case (as word_fills).
pub fn on_fill(f: &FillBox, c: &Blk) -> bool {
    c.r().boxes.iter().all(|b| {
        let (x, r, y, lh) = (b.x(), b.rt(), b.baseline(), b.lh());
        f.0 <= x + 0.2 * lh && f.2 >= r - 0.2 * lh && f.1 <= y + 0.3 * lh && y + 0.3 * lh <= f.3
    })
}

pub fn own_fills<'a>(c: &Blk, n: usize, fills: &'a [FillBox], standing: &[Vec<(usize, Blk)>]) -> Vec<&'a FillBox> {
    fills.iter().zip(standing).filter(|(f, on_it)| on_fill(f, c) && on_it.iter().all(|(m, d)| identical(Some(d), Some(c)) || *m > n)).map(|(f, _)| f).collect()
}

/// Where the cell in row n begins: where the fill it stands on begins, when no other cell of its row, nor of a row over
/// it, stands on it - the fill the cell heads - else where its text begins. »2025« heads the band of its two columns,
/// but the tint the whole table stands on is no group name's, alone in its row on it.
pub fn cell_begins(c: &Blk, n: usize, fills: &[FillBox], standing: &[Vec<(usize, Blk)>]) -> f64 {
    own_fills(c, n, fills, standing).iter().fold(c.x(), |m, f| py::min(m, f.0))
}

/// Where the cell ends, the same way: its fill or its text.
pub fn cell_stops(c: &Blk, n: usize, fills: &[FillBox], standing: &[Vec<(usize, Blk)>]) -> f64 {
    own_fills(c, n, fills, standing).iter().fold(c.rt(), |m, f| py::max(m, f.2))
}

/// The cells of the other rows that stand in column m - the column they begin in. A cell that stands over two cells of
/// the row is over them both, a head of several columns or a line under them, which begins in column m and says nothing
/// of it: »Year Ended December 31,« over the three years begins in the column of 2006, and »As Restated (1)« under
/// »2005«, which begins in the gutter after the numbers of 2006, stayed under 2006; »(In thousands)« under both »As
/// Restated (1)« begins in the column of the dollar signs of 2005 and made it as wide as the two years.
pub fn column_cells(m: usize, row: &Rw, t: &Tb, dividers: &[f64]) -> Vec<Blk> {
    let cells = row.r().cells.clone();
    t.r().rows.iter().filter(|r| !identical(Some(*r), Some(row))).flat_map(|r| r.r().cells.clone())
        .filter(|d| dividers.iter().filter(|&&x| x < d.x()).count() == m)
        .filter(|d| cells.iter().filter(|e| overlaps(d.x(), d.rt(), e.x(), e.rt())).count() < 2).collect()
}

/// The cell stands over column m: over most of its cells - the rows agree, not a running head in the table.
pub fn covers_column(c: &Blk, m: usize, row: &Rw, t: &Tb, dividers: &[f64]) -> bool {
    let own = column_cells(m, row, t, dividers);
    2 * own.iter().filter(|d| overlaps(c.x(), c.rt(), d.x(), d.rt())).count() > own.len()
}

pub fn touches_column(c: &Blk, m: usize, row: &Rw, t: &Tb, dividers: &[f64]) -> bool {
    column_cells(m, row, t, dividers).iter().any(|d| overlaps(c.x(), c.rt(), d.x(), d.rt()))
}

/// The cell stands nearer the middle of column m than the middle of columns m - 1 and m together.
pub fn nearer_column(c: &Blk, m: usize, row: &Rw, t: &Tb, dividers: &[f64]) -> bool {
    let (a, b) = (column_cells(m - 1, row, t, dividers), column_cells(m, row, t, dividers));
    if a.is_empty() || b.is_empty() {
        return true;
    }
    let mid = (c.x() + c.rt()) / 2.0;
    let bmax = py::max_of(b.iter().map(|d| d.rt()));
    (mid - (py::min_of(b.iter().map(|d| d.x())) + bmax) / 2.0).abs() < (mid - (py::min_of(a.iter().map(|d| d.x())) + bmax) / 2.0).abs()
}

/// The runs of cells of the row under a cell (first, last, indices into under, which stand by x) that it stands
/// centred on: two cells or more side by side, their middle within a glyph height of its middle (as a head on a rule
/// of its own, own_rule: a printer centres it on the columns' places, not on their text).
fn centred_runs(c: &Blk, under: &[Blk]) -> Vec<(usize, usize)> {
    let (mid, lh) = ((c.x() + c.rt()) / 2.0, py::max_of(c.r().boxes.iter().map(|b| b.lh())));
    let mut runs = vec![];
    for f in 0..under.len() {
        for l in f + 1..under.len() {
            let (x0, x1) = (under[f].x(), py::max_of(under[f..=l].iter().map(|d| d.rt())));
            if !(f..l).any(|q| under[q].rt() > under[q + 1].x()) && ((x0 + x1) / 2.0 - mid).abs() <= lh {
                runs.push((f, l));
            }
        }
    }
    runs
}

/// The cells of the row under that a cell stands over (indices into under).
fn over_of(d: &Blk, under: &[Blk]) -> Vec<usize> {
    (0..under.len()).filter(|&q| overlaps(d.x(), d.rt(), under[q].x(), under[q].rt())).collect()
}

/// Whether a cell stands wider than the place of the cell of the row under it that it stands over - past the middle of
/// the air between that cell and the next one on each side, or over the air between two cells in columns side by side
/// (next: one per two cells side by side), across its middle - and stream does not write it right before or after that
/// cell, as it writes the lines of one head (run_headed). »2023« set beside the end of »Q3« under it, over the air
/// after it but short of its middle, stands over »Q3«; »Increase (Decrease) From LQ«, over the air between the dates of
/// two groups, heads the columns of the change between them.
fn heads_wide(c: &Blk, under: &[Blk], next: &[bool]) -> bool {
    let mid = (c.x() + c.rt()) / 2.0;
    let sois = |d: &Blk| -> Vec<usize> { d.r().boxes.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().soi).collect::<Vec<_>>()).collect() };
    let own = sois(c);
    let (Some(&first), Some(&last)) = (own.iter().min(), own.iter().max()) else { return false };
    let air = |q: usize| (under[q].rt() + under[q + 1].x()) / 2.0;
    let Some(q) = under.iter().position(|d| d.x() <= mid && mid <= d.rt()) else {
        return (0..under.len().saturating_sub(1)).any(|q| next[q] && under[q].rt() < mid && mid < under[q + 1].x() && c.x() < air(q) && air(q) < c.rt());
    };
    let s = sois(&under[q]);
    let written = s.iter().min().is_some_and(|&a| a == last + 1) || s.iter().max().is_some_and(|&b| b + 1 == first);
    !written && (q == 0 || c.x() < air(q - 1)) && (q + 1 == under.len() || c.rt() > air(q))
}

/// The run of cells of the row under a cell that the cell heads (first, last, indices into under, which stand by x).
/// The cell stands wider than the place of the cell under it (heads_wide), as »Years ended December 31,« over »2007«,
/// not a short line of a column's head, »Fiscal« over »2011«. The run is one it stands centred on (centred_runs) that
/// holds every cell it stands over, crosses no rule drawn down between its columns (walls: one per two cells side by
/// side), stands within the rule drawn right under the cell, if one is (rule), also where it goes on under the heads
/// beside it - »Number and nature of facilities«, set off the middle of its rule, which ends before »Total«,
/// »International« over the rule drawn on under »U.S.«, which ends before the columns of »Retiree Medical« - and holds
/// none another cell of its row (others) stands over or, standing as wide, heads by its narrowest run; with nothing
/// narrower than the run over the cell in the row over it (as head_lines' runs). Of those the widest, for a head
/// centred on a run is centred as well on its middle: »Income quintile« on »2nd« to »4th« and on »Lowest« to »Highest«.
/// »2022«, set left of the middle of its quarters, which stand right in their cells, stands centred on the run from the
/// last quarter of 2023, across the rule drawn before 2022's first. A number over numbers heads none of them: a value
/// of a row over the values of the next (»222.455«), while a year heads the quarters under it. A head set left or right
/// with a cell under it - its edge the cell's edge (EDGE_NOISE) - is set at that cell, not centred on a run, and says
/// nothing of how far it reaches: »Group 2« at the left of »VF1«, the first of its five columns, »Loss Adjustment
/// Expense Amounts« at the left of its »Paid«. Or None. over: the row over it; next: as heads_wide.
fn run_headed(c: &Blk, others: &[Blk], over: &[Blk], under: &[Blk], walls: &[bool], next: &[bool], rule: Option<G2>) -> Option<(usize, usize)> {
    let walled = |f: usize, l: usize| (f..l).any(|q| walls[q]);
    let ruled = |q: usize| rule.is_none_or(|(a, b)| { let m = (under[q].x() + under[q].rt()) / 2.0; a <= m && m <= b });
    let number = |d: &Blk| crate::heads::number(&crate::heads::plain(&cell_text(d)));
    let claimed: HashSet<usize> = others.iter().flat_map(|d| {
        let mut v = over_of(d, under);
        if heads_wide(d, under, next) {
            let held = centred_runs(d, under).into_iter().filter(|&(f, l)| v.iter().all(|&q| f <= q && q <= l) && !walled(f, l))
                .min_by_key(|&(f, l)| l - f).map_or(0..0, |(f, l)| f..l + 1);
            v.extend(held);
        }
        v
    }).collect();
    let own_cells = over_of(c, under);
    let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
    let set = under.iter().any(|d| (d.x() - c.x()).abs() <= EDGE_NOISE * lh || (d.rt() - c.rt()).abs() <= EDGE_NOISE * lh);
    if set || !heads_wide(c, under, next) {
        return None;
    }
    let mut best: Option<(usize, usize)> = None;
    for (f, l) in centred_runs(c, under) {
        let (x0, x1) = (under[f].x(), py::max_of(under[f..=l].iter().map(|d| d.rt())));
        if walled(f, l) || !ruled(f) || !ruled(l) || (f..=l).any(|q| claimed.contains(&q)) || own_cells.iter().any(|&q| q < f || q > l)
            || others.iter().any(|d| overlaps(d.x(), d.rt(), x0, x1))
            || over.iter().any(|d| overlaps(d.x(), d.rt(), c.x(), c.rt()) && d.rt() - d.x() < x1 - x0)
            || number(c) && under[f..=l].iter().any(number) {
            continue;
        }
        if best.is_none_or(|(bf, bl)| l - f > bl - bf) {
            best = Some((f, l));
        }
    }
    best
}

/// The line c is the upper line of the one cell it stands over in the row under it (under): words over words with no
/// rule between, apart times the line's height apart at most or written right before it in stream, as the lines of one
/// name are - »Other foreign« over »countries« (lone_under, below), »Gross« over »Unrealized«, which heads the gains
/// and the losses.
fn upper_line(c: &Blk, under: &[Blk], horizontals: &[Rule], apart: f64) -> bool {
    let below: Vec<&Blk> = under.iter().filter(|d| overlaps(c.x(), c.rt(), d.x(), d.rt())).collect();
    let [d] = below[..] else { return false };
    let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
    let low = py::min_of(c.r().boxes.iter().map(|b| b.baseline()));
    let top = py::max_of(d.r().boxes.iter().map(|b| b.baseline()));
    let sois = |x: &Blk| -> Vec<usize> { x.r().boxes.iter().flat_map(|b| b.r().words.iter().map(|w| w.r().soi).collect::<Vec<_>>()).collect() };
    let written = sois(c).iter().max().zip(sois(d).iter().min().copied()).is_some_and(|(&a, b)| a + 1 == b);
    !crate::heads::number(&crate::heads::plain(&cell_text(d))) && !marks_only(&cell_text(d))
        && (written || low - top <= apart * py::max(lh, py::max_of(d.r().boxes.iter().map(|b| b.lh()))))
        && !ruled_off(std::slice::from_ref(c), std::slice::from_ref(d), horizontals)
}

/// The columns (first, last) a line alone in its row stands under: those of what it is centred under in the row over it
/// (over: its cells by x, each with its column and its box; ends: the column each one's box ends in). A unit line under
/// a head, »(In thousands)«, is set in the middle of the columns it speaks of, and it begins in one of them: it stood
/// in that one alone, »(in thousands)« in the column of »Building and Improvements« under »As of December 31, 2016«,
/// which covers the six columns. Under a cell that covers several columns, centred on it as its lines are on each
/// other - within a glyph height - and no wider, it covers the same; else under the widest run of two cells or more
/// side by side, right of the labels' column, that it is centred on, with no rule drawn down between them (drawn: per
/// divider) - on the cells' boxes, their rules or their text, or on the place of their columns (body), from where the
/// first one's text begins to where the last one's ends: »Millions of yen« under »North America«, »Europe«, »countries«
/// and the short »Total«, off the middle of the names' text. But where the one cell it stands under is the only
/// one of the run over values (measured: by columns, first and last), it is that one's: »(In thousands)« under »Income«,
/// between the columns of states and of dates, is the unit of the incomes alone. A line centred on a run is centred as well on the run's
/// middle cell: the line under one cell of the run alone is that cell's next line - »(per share)« under »Price« -
/// unless a rule is drawn between them, which ends the cell over it: »(In thousands)« under the rule of »2006«, the
/// middle one of three years. A number under numbers is a value under values. And the one cell it stands under is the
/// run's middle one, as many cells before it as after it: »(in thousands)« under »Square Footage (i)«, the second of
/// the four names right of the labels', is set under that name. The line is none of these where it is the upper line of
/// the one cell it stands over in the row under it (under), words over words with no rule between, a line apart at
/// most - »Other foreign« over »countries«, in the middle of the seven columns under »Fiscal year 2002« - or written
/// right before it in stream, as the lines of one name are: »Weighted Average« under »Options Outstanding«, an empty
/// line over »Contractual Life / (in years)«. Nor where it is set at an edge of the words it stands under, its edge
/// theirs (EDGE_NOISE): a label under a label, with a rule between them as between all the table's rows. A turned line
/// and a formula's are placed as they stand.
fn lone_under(c: &Blk, over: &[(Blk, usize, G2)], under: &[Blk], ends: &[usize], body: &[G2], drawn: &[bool], horizontals: &[Rule], measured: &dyn Fn(usize, usize) -> bool) -> Option<(usize, usize)> {
    let (mid, lh) = ((c.x() + c.rt()) / 2.0, py::max_of(c.r().boxes.iter().map(|b| b.lh())));
    if c.r().boxes.iter().any(|b| b.r().turned != 0.0 || b.r().formula_box) {
        return None;
    }
    let number = |d: &Blk| crate::heads::number(&crate::heads::plain(&cell_text(d)));
    if upper_line(c, under, horizontals, HALFWAY) {
        return None;
    }
    let set = |a: f64, b: f64| (c.x() - a).abs() <= EDGE_NOISE * lh || (c.rt() - b).abs() <= EDGE_NOISE * lh;
    let centred = |a: f64, b: f64| ((a + b) / 2.0 - mid).abs() <= lh && a <= c.x() && c.rt() <= b && !set(a, b);
    let own = (0..over.len()).find(|&q| ends[q] > over[q].1 && centred(over[q].2.0, over[q].2.1) && !set(over[q].0.x(), over[q].0.rt()));
    // the middle cell of a run ends at the rule drawn under it, whether it covers one column or several, and the line
    // under the rule is the run's: »(in thousands)« under the ruled »2017«, over the columns of »$« and of its amounts,
    // between »2018« and »2016«
    let ruled = |q: usize| ruled_off(std::slice::from_ref(&over[q].0), std::slice::from_ref(c), horizontals);
    let above = |f: usize, l: usize| -> Vec<usize> { (f..=l).filter(|&q| overlaps(c.x(), c.rt(), over[q].2.0, over[q].2.1)).collect() };
    let mut best: Option<(usize, usize)> = None;
    for f in 0..over.len() {
        for l in f + 1..over.len() {
            if over[f].1 == 0 || (f..l).any(|q| over[q].2.1 > over[q + 1].2.0 || (ends[q]..over[q + 1].1.max(ends[q])).any(|k| drawn[k]))
                || !(centred(over[f].2.0, py::max_of(over[f..=l].iter().map(|d| d.2.1))) || centred(body[over[f].1].0, body[ends[l]].1))
                || (f..=l).any(|q| marks_only(&cell_text(&over[q].0)))
                || number(c) && over[f..=l].iter().any(|d| number(&d.0)) {
                continue;
            }
            if above(f, l) == (f..=l).filter(|&q| measured(over[q].1, ends[q])).collect::<Vec<_>>() && above(f, l).len() == 1 {
                continue;
            }
            if best.is_none_or(|(bf, bl)| l - f > bl - bf) {
                best = Some((f, l));
            }
        }
    }
    if let Some(q) = own.filter(|&q| !best.is_some_and(|(f, l)| above(f, l) == [q] && ruled(q) && q - f == l - q)) {
        return Some((over[q].1, ends[q]));
    }
    let (f, l) = best?;
    let above = above(f, l);
    if above.len() == 1 && (!ruled(above[0]) || above[0] - f != l - above[0])
        || above.iter().any(|&q| !number(&over[q].0) && set(over[q].0.x(), over[q].0.rt())) {
        return None;
    }
    Some((over[f].1, ends[l]))
}

pub fn to_rule(i: usize, m: usize, rule: G2, ks: &mut [usize], boxes: &mut [G2]) -> bool {
    let k = ks[i];
    if !ks.iter().enumerate().any(|(j, &n)| j != i && m.min(k) <= n && n <= m.max(k) && n != k) {
        ks[i] = m;
        boxes[i] = rule;
        return true;
    }
    false
}

pub fn cells_height(cs: &[Blk]) -> G2 {
    let hs: Vec<G2> = cs.iter().map(|c| height_of(&c.r())).collect();
    (py::min_of(hs.iter().map(|h| h.0)), py::max_of(hs.iter().map(|h| h.1)))
}

/// Whether cells of the height h reach into a row under them of the height hj: their lowest line stands on a baseline
/// under the row's top. Lines set closer than their font is tall share a strip of their heights and stand one over the
/// other all the same: »Average« over »Price«, whose descenders reach below the top of »Price«. A cell the page gives a
/// height beyond its lines (reach) reaches as far as that.
fn reaches_into(cs: &[Blk], h: G2, hj: G2) -> bool {
    let boxes = boxes_in(cs);
    overlaps(h.0, h.1, hj.0, hj.1)
        && (cs.iter().any(|c| c.r().reach.is_some()) || boxes.is_empty() || boxes.iter().any(|b| b.r().turned != 0.0) || py::min_of(boxes.iter().map(|b| b.baseline())) < hj.1)
}

/// A row of the table placed in its columns (table_rows): its cells, the column each stands in, whether each is a
/// title, and each one's box.
struct Placed {
    cells: Vec<Blk>,
    ks: Vec<usize>,
    titles: Vec<bool>,
    boxes: Vec<G2>,
}

/// The table's rows as fields, one per column, split at each of the table's gutters. (table_rows: its documentation
/// says in full what a cell lines up with - a rule of its own, the next column, the group - and what it covers.) A
/// table is read in its columns: the columns are the ones its rows have, and the ones its rules draw down through them,
/// and every line in it - its head's too - is read in them. A cell that stands across the edge between two columns,
/// with air there, is a cell in each (split_cell). A cell stands in the column it begins in: after each divider to the
/// left of it, and the divider is the drawn vertical rule in the gutter where there is one, otherwise the middle of the
/// gutter. None of the evidence moves a cell into a column where another cell of its row stands. A row with one cell
/// stands in the first column when it is centred over the table, across a divider - a title (»Selfweight«) - and
/// otherwise in the column it begins in.
pub fn table_rows(t: &Tb, verticals: &[Rule], horizontals: &[Rule], fills: &[FillBox]) -> Vec<Option<Vec<Field>>> {
    table_rows_with(t, verticals, horizontals, fills, &[], &[]).0
}

/// table_rows, with the things on no line - images, drawings, and the boxes and empty fields of a form, each its box
/// (l, b, r, t) and what is written for it - that stand in the table's cells written in them (in_cells), and the
/// indexes of those things. others: the boxes of the glyphs of the page's other parts.
pub fn table_rows_with(t: &Tb, verticals: &[Rule], horizontals: &[Rule], fills: &[FillBox], things: &[(K4, String)], others: &[K4])
                       -> (Vec<Option<Vec<Field>>>, Vec<usize>) {
    let (fields, used) = table_fields(t, verticals, horizontals, fills, things, others);
    (signs_joined(fields), used)
}

/// The things on no line that stand in a table's cells (an image stands where it stands in the reading order, and a
/// drawing without words is a region): an image, a drawing, or a box or a field nothing is typed in of a form, that
/// lies within the table - its middle within its text, a line height out to each side: a field fills its cell, past the
/// text of its column (»Samlever (beløb)«) - and reaches into the height of one of its rows, the height of the row's
/// glyphs, stands in that row: in the cell whose text it lies on, otherwise in the column its middle stands in
/// (column), or where the rules hold it, as said below. Where it reaches into a row's height by more than noise
/// (EDGE_NOISE: two edges closer than that are one edge), a row it reaches into by no more is no row of its - it
/// touches it - and it lies on a cell's text, on one of its lines, only by more than noise: the circle before »Ja« stood
/// under the end of a question's first line, right of its second, and is no part of the question; the box after »Set a Maximum on Specialty Rx
/// Coinsurance Payments?« reached 0.1 pt into the height of the line over it, stood in two rows' height and so after
/// the table, and so did the box of the row under it. A thing that only touches one row and reaches into none stands in
/// that row: the symbols of »(Selected)« stand under the line of its text, 0.5 pt into its height. A row's height is
/// that of the cells that stand in it alone: a cell over several rows stands in the height of each of them, and counts
/// in none. The field under »Designee's telephone number« lay in the height of »Third Party Designee«, a cell beside
/// five rows, and so in the height of two rows, and stood after the table; and the field under »Address« lay in the
/// height of »Does your name match the name on your social security card? …«, a cell beside two. spans: per row, per
/// cell, whether it stands over several rows, as the table says; frame: a table drawn as a grid, its outer column
/// lines - a column line between them is its own, no end of it. Where the table is drawn - rules between its rows and
/// between its columns - its rules decide (they weigh more than the distances): a thing that the rules drawn across the
/// table over and under it hold with one row's text, and with no text of the page's other parts across the table,
/// stands in that row - a field under its label in the cell drawn around both, below the height of the label's glyphs,
/// and in a column whose text ends before it (»Adresse:«, »By:«, »Telefon:«). Where the rules hold the thing with
/// several rows, it stands in the one whose height holds its middle: the label »Annan telefon (dagtid)« and the value
/// under it are two rows where the cell beside it holds a typed value, and the empty field drawn under the label,
/// reaching 2 pt into the label's height, stood after the table. Not where a rule is drawn across the thing, more than
/// half a line inside its edges - a field is drawn a hair over the rules of its cell (»Titel«, »Virksomhed«): then it
/// lies over several drawn rows - the icon of a bar chart set over four rows of a framed table stays where it stood.
/// Rules with other text between them hold no cell: the panel drawn behind a table of one row and the rows under it,
/// which are no part of the table, put the fields of those rows in that row's cells; the symbol under the heading
/// »Localizer Depiction« was read into the last row of the drawings above it; and the logo over a table into the head
/// of the table under that one. Nor does a rule drawn up the page between the table's text and the thing, beyond its
/// text: the table ends there - the symbols of the column »WAYPOINTS RNAV« beside a table of the columns »VHF/UHF«,
/// »LF/MF« and »REPORTING FUNCTION«, under the same rules drawn across the page, stood in its last column. Rules drawn
/// across with no column drawn are no cells, but lines: the signature over the line a name stands under was read with
/// the name over it, of the row above. A fill behind the table's text bounds it as a rule does: the logo over a table
/// stood in its first row, the title on a black band under it. A thing the rules hold stands in that row in the cell
/// the rules draw around it, as it is read there: after the text of that cell over it, in the column of the last of
/// that text; and where no text of its cell stands over it, in the first column it covers - whose middle it holds
/// (middles: each column's) - as a cell over several columns stands in the first. The cell's sides are the sides drawn
/// beside the thing, in its own height, nearest its edges, each on its side of its middle: a thing that fills its cell
/// stands a hair over its rule, and the rule between two columns of the rows above that ends a hair into the row of the
/// field under »Current name, address …« is no side of it. The field under »Legal name of entity« and the one under
/// »County and state where principal business is located«, each in a cell drawn over the whole table, stood in the
/// column of the labels of the table's right half, and the fields under the labels of that half in a column of their
/// own after them; the field beside »Indtægter i alt«, in a cell drawn over the table's three columns of amounts, in
/// the middle one. Text beside the thing is no text over it: an arrow in a timetable's row, between the rules under its
/// rows, stands in its own column, not in the one of the time before it. It is written in that cell, before the cell's
/// text where it stands to the left of it or wholly above it and after it otherwise, or in the cell that covers the
/// slot. The icon of the railway station beside the stop »Norwich Rd for Rail Stn« on a timetable's panel stood after
/// the table, in no row, the ticks drawn as images in a form's boxes after the form. A thing between two rows, in
/// neither's height and in no cell the rules draw, stands where it stood, and so does one over several: one in the
/// height of two rows or more - the watermark behind a page whose definitions stand in a table - or on the text of two
/// cells or more, the ground of a legend »0 - 25% … 76 - 100%«. [(index in things, row, column, before)], rows: the
/// rows' cells, each with its column.
fn in_cells(things: &[(K4, String)], rows: &[Vec<(Blk, usize)>], spans: &[Vec<bool>], (column, middles, frame): (&dyn Fn(f64) -> usize, &[f64], Option<G2>), (horizontals, verticals, fills): (&[Rule], &[Rule], &[FillBox]), others: &[K4])
            -> Vec<(usize, usize, usize, bool)> {
    let all: Vec<&Blk> = rows.iter().flat_map(|r| r.iter().map(|(c, _)| c)).collect();
    if things.is_empty() || all.is_empty() {
        return vec![];
    }
    let lh = py::median(all.iter().flat_map(|c| c.r().boxes.iter().map(|b| b.lh()).collect::<Vec<_>>()));
    // a cell's ink: the box around its glyphs
    let ink = |c: &Blk| -> K4 {
        let ks: Vec<K4> = c.r().boxes.iter().map(glyph_box).collect();
        if ks.is_empty() {
            return (c.x(), c.bottom(), c.rt(), c.top());
        }
        (py::min_of(ks.iter().map(|k| k.0)), py::min_of(ks.iter().map(|k| k.1)), py::max_of(ks.iter().map(|k| k.2)), py::max_of(ks.iter().map(|k| k.3)))
    };
    let inks: Vec<Vec<K4>> = rows.iter().map(|cs| cs.iter().map(|(c, _)| ink(c)).collect()).collect();
    let every: Vec<K4> = inks.iter().flatten().copied().collect();
    let (x0, x1) = (py::min_of(every.iter().map(|k| k.0)), py::max_of(every.iter().map(|k| k.2)));
    let (y0, y1) = (py::min_of(every.iter().map(|k| k.1)), py::max_of(every.iter().map(|k| k.3)));
    let heights: Vec<Option<G2>> = inks.iter().zip(spans).map(|(ks, over)| {
        let ks: Vec<K4> = ks.iter().zip(over).filter(|(_, o)| !**o).map(|(k, _)| *k).collect();
        (!ks.is_empty()).then(|| (py::min_of(ks.iter().map(|k| k.1)), py::max_of(ks.iter().map(|k| k.3))))
    }).collect();
    // the rules drawn across the table - over its text - at x, and the edges of a fill behind its text
    let behind = |f: &&FillBox| every.iter().any(|g| { let (gx, gy) = ((g.0 + g.2) / 2.0, (g.1 + g.3) / 2.0); f.0 <= gx && gx <= f.2 && f.1 <= gy && gy <= f.3 });
    let edges: Vec<Rule> = horizontals.iter().copied().chain(fills.iter().filter(behind).flat_map(|f| [(f.1, f.0, f.2), (f.3, f.0, f.2)])).collect();
    let across = |x: f64| edges.iter().filter(move |r| r.1 <= x && x <= r.2 && overlaps(r.1, r.2, x0, x1)).copied();
    // a column drawn in the table between lo and hi: a rule drawn up through it, or the side of a fill behind its text
    let sides: Vec<Rule> = verticals.iter().copied().chain(fills.iter().filter(behind).flat_map(|f| [(f.0, f.1, f.3), (f.2, f.1, f.3)])).collect();
    let tol = EDGE_NOISE * lh;
    // a table drawn as a grid goes on to its outer column lines (frame), past its text: its column lines are the
    // table's own - its frame beside labels set well in from it, and the rule between them and the column of empty
    // fields beside them past their text, which is no end of the table (»1. Stamdata«, »Den daglige leder er
    // udpeget/ansat«) - and a thing within them lies within the table: the fields beside »Mail«, »Telefon« and
    // »Adresse«. Text of the page's other parts between them is no text of the table's, though: a postal district's
    // name, read on its own in the cell beside the field under »Adresse:«, put that field after the table
    let own = |x: f64| frame.is_some_and(|(l, r)| l - tol <= x && x <= r + tol);
    let inside = |x: f64| frame.is_some_and(|(l, r)| l + tol < x && x < r - tol);
    let columned = |lo: f64, hi: f64| sides.iter().any(|&(x, a, b)| (x0 - lh <= x && x <= x1 + lh || own(x)) && overlaps(a, b, lo, hi));
    let mut out = vec![];
    for (i, (k, _)) in things.iter().enumerate() {
        let mx = (k.0 + k.2) / 2.0;
        // the rows the rules drawn across the table over and under the thing hold, with no text of the page's other
        // parts between them, and no rule drawn up between the table's text and the thing
        let my = (k.1 + k.3) / 2.0;
        let walled = verticals.iter().any(|&(x, a, b)| a <= my && my <= b && !inside(x) && (x1 < x && x < k.0 - tol || k.2 + tol < x && x < x0));
        let over = py::min_by_key(across(mx).filter(|r| r.0 >= k.3 - tol), |r| r.0);
        let under = py::max_by_key(across(mx).filter(|r| r.0 <= k.1 + tol), |r| r.0);
        let held: Vec<usize> = match (over, under) {
            (Some((hi, ..)), Some((lo, ..))) if !walled && columned(lo, hi) && !others.iter().any(|g| {
                let (gx, gy) = ((g.0 + g.2) / 2.0, (g.1 + g.3) / 2.0);
                lo < gy && gy < hi && x0 <= gx && gx <= x1
            }) => (0..rows.len()).filter(|&n| heights[n].is_some_and(|(h0, h1)| lo <= h0 && h1 <= hi)).collect(),
            _ => vec![],
        };
        // where the rules hold the thing with several rows - a label and the value under it read as two rows - and
        // no rule is drawn across it, the rows and the thing are one drawn cell: it stands in the row whose height
        // holds its middle. A rule within half a line of its edge is its cell's edge, which a field is drawn a hair
        // over
        let held: Vec<usize> = if held.len() > 1 && !across(mx).any(|r| k.1 + lh / 2.0 < r.0 && r.0 < k.3 - lh / 2.0) {
            let mid: Vec<usize> = held.iter().copied().filter(|&n| heights[n].is_some_and(|(h0, h1)| h0 <= my && my <= h1)).collect();
            if mid.len() == 1 { mid } else { held }
        } else {
            held
        };
        let drawn = held.len() == 1;
        let reach: Vec<usize> = if held.len() == 1 {
            held
        } else {
            if !((x0 - lh <= mx && mx <= x1 + lh || own(mx)) && y0 - lh <= k.1 && k.3 <= y1 + lh) {
                continue;
            }
            // the rows whose height it reaches into; where it reaches into one by more than noise, a row it reaches
            // into by no more is no row of its: it only touches it
            let at = |d: f64| (0..rows.len()).filter(|&n| heights[n].is_some_and(|(lo, hi)| overlaps(lo + d, hi - d, k.1, k.3))).collect::<Vec<usize>>();
            let beyond = at(tol);
            if beyond.is_empty() { at(0.0) } else { beyond }
        };
        let [n] = reach[..] else { continue };
        let texted: Vec<(K4, usize)> = rows[n].iter().zip(&inks[n]).filter(|((c, _), _)| !cell_text(c).is_empty()).map(|((_, m), g)| (*g, *m)).collect();
        let on: IndexSet<usize> = rows[n].iter().filter(|(c, _)| !cell_text(c).is_empty() && c.r().boxes.iter().map(glyph_box).any(|g| {
            overlaps(g.0 + tol, g.2 - tol, k.0, k.2) && overlaps(g.1 + tol, g.3 - tol, k.1, k.3)
        })).map(|(_, m)| *m).collect();
        if on.len() > 1 {
            continue;
        }
        let m = match (on.first(), drawn) {
            (Some(&m), _) => m,
            (None, true) => {
                // the cell the rules draw around the thing: its sides are the sides drawn beside it, in its own
                // height, nearest its edges, each on its side of its middle - a thing that fills its cell stands a
                // hair over the rule
                let up: Vec<f64> = sides.iter().filter(|&&(_, a, b)| overlaps(a, b, k.1, k.3)).map(|r| r.0).collect();
                let left = py::min_by_key(up.iter().copied().filter(|&x| x < mx), |&x| (x - k.0).abs()).unwrap_or(f64::NEG_INFINITY);
                let right = py::min_by_key(up.iter().copied().filter(|&x| x > mx), |&x| (x - k.2).abs()).unwrap_or(f64::INFINITY);
                // the text of that cell over the thing, which is read before it
                texted.iter().filter(|(g, _)| {
                    let gx = (g.0 + g.2) / 2.0;
                    left < gx && gx < right && g.1 >= k.3 - tol
                }).map(|(_, j)| *j).max()
                    .unwrap_or_else(|| middles.iter().position(|&x| k.0 <= x && x <= k.2).unwrap_or_else(|| column(mx)))
            }
            (None, false) => column(mx),
        };
        let text: Vec<K4> = texted.iter().filter(|(_, j)| *j == m).map(|(g, _)| *g).collect();
        let before = !text.is_empty() && (k.2 <= py::min_of(text.iter().map(|g| g.0)) || k.1 >= py::max_of(text.iter().map(|g| g.3)));
        out.push((i, n, m, before));
    }
    out
}

/// The fields with the things that stand in their cells written in them (in_cells): in a slot a cell covers, in
/// that cell. A thing and the text beside it stand a space apart, things in one cell in the order they stand on the
/// page: line by line from the top - things that overlap in height stand on one line - and from the left on a line.
fn things_written(fields: &mut [Vec<Field>], things: &[(K4, String)], at: &[(usize, usize, usize, bool)]) {
    let mut at: Vec<(usize, usize, usize, bool)> = py::sorted_by_key(at.iter().copied(), |a| -things[a.0].0.3);
    let mut line: HashMap<usize, usize> = HashMap::default();
    let (mut lo, mut n) = (f64::INFINITY, 0usize);
    for a in &at {
        let k = things[a.0].0;
        if k.3 <= lo && !line.is_empty() {
            n += 1;
            lo = k.1;
        }
        lo = py::min(lo, k.1);
        line.insert(a.0, n);
    }
    at.sort_by(|p, q| (line[&p.0], things[p.0].0.0).partial_cmp(&(line[&q.0], things[q.0].0.0)).unwrap_or(std::cmp::Ordering::Equal));
    let mut before: IndexMap<(usize, usize), Vec<String>> = IndexMap::default();
    let mut after: IndexMap<(usize, usize), Vec<String>> = IndexMap::default();
    for &(i, n, c, b) in &at {
        let (mut n, mut c) = (n, c);
        while c < fields[n].len() && matches!(fields[n][c], Field::Left | Field::Up) {
            if fields[n][c] == Field::Left && c > 0 {
                c -= 1;
            } else if fields[n][c] == Field::Up && n > 0 {
                n -= 1;
            } else {
                break;
            }
        }
        if c >= fields[n].len() || !matches!(fields[n][c], Field::Text(_)) {
            continue;
        }
        (if b { &mut before } else { &mut after }).entry((n, c)).or_default().push(things[i].1.clone());
    }
    let keys: IndexSet<(usize, usize)> = before.keys().chain(after.keys()).copied().collect();
    for (n, c) in keys {
        if let Field::Text(t) = &fields[n][c] {
            let mut parts: Vec<String> = before.get(&(n, c)).cloned().unwrap_or_default();
            if !t.is_empty() {
                parts.push(t.clone());
            }
            parts.extend(after.get(&(n, c)).cloned().unwrap_or_default());
            fields[n][c] = Field::Text(parts.join(" "));
        }
    }
}

/// The table's rows as fields as its columns give them, before a column of currency signs joins its values
/// (table_rows), with the things in its cells (in_cells) and their indexes in things.
fn table_fields(t: &Tb, verticals: &[Rule], horizontals: &[Rule], fills: &[FillBox], things: &[(K4, String)], others: &[K4]) -> (Vec<Option<Vec<Field>>>, Vec<usize>) {
    if let Some(slots) = t.r().slots.as_ref().filter(|s| !s.is_empty()) {
        let mut fields: Vec<Vec<Field>> = slots.iter().map(|row| row.iter().map(|c| match c {
            Slot::Left => Field::Left,
            Slot::Up => Field::Up,
            Slot::Cell(b) => Field::Text(grid_text(b)),
            Slot::Empty => Field::Text(String::new()),
        }).collect()).collect();
        // a slot's column: between the line it begins at and the next kept column's
        let (lines, used) = { let t = t.r(); (t.columns.clone().unwrap_or_default(), t.used.clone().unwrap_or_default()) };
        let column = |x: f64| used.iter().filter(|&&i| lines.get(i).is_some_and(|&l| l < x)).count().saturating_sub(1);
        let rows: Vec<Vec<(Blk, usize)>> = slots.iter().map(|row| row.iter().enumerate().filter_map(|(j, c)| c.cell().map(|b| (b.clone(), j))).collect()).collect();
        // a cell over several rows: the slot under it is covered by it
        let spans: Vec<Vec<bool>> = rows.iter().enumerate().map(|(n, cs)| cs.iter().map(|&(_, j)| slots.get(n + 1).is_some_and(|r| matches!(r[j], Slot::Up))).collect()).collect();
        let middles: Vec<f64> = used.windows(2).filter_map(|w| Some((lines.get(w[0])? + lines.get(w[1])?) / 2.0)).collect();
        let frame = lines.first().zip(lines.last()).map(|(&l, &r)| (l, r));
        let at = in_cells(things, &rows, &spans, (&column, &middles, frame), (horizontals, verticals, fills), others);
        things_written(&mut fields, things, &at);
        return (fields.into_iter().map(Some).collect(), at.iter().map(|a| a.0).collect());
    }
    let rows: Vec<Rw> = t.r().rows.clone();
    // the columns are measured from the rows with the most cells first: a row with fewer cells has a cell over several
    // columns, and its gutters fall between those of the fullest rows - the heads of two groups of columns, »BILANZ
    // MITTELKURS AM 31.12.« over »2025« and »2024«, first in the table, put a gutter in the middle of the column under
    // »2024«. Between two cells that stand above each other in a row there is no gutter (»Abwicklung« under
    // »Barausgleich oder«)
    let mut g_: Vec<G2> = vec![];
    for r in py::sorted_by_key(rows.iter().cloned(), |r| -(r.r().cells.len() as i64)) {
        let gs: Vec<G2> = r.r().gutters().into_iter().filter(|&(lo, hi)| lo < hi).collect();
        g_ = merge(&g_, &gs);
    }
    let all: Vec<Blk> = rows.iter().flat_map(|r| r.r().cells.clone()).collect();
    let (x0, x1) = (py::min_of(all.iter().map(|c| c.x())), py::max_of(all.iter().map(|c| c.rt())));
    let (y0, y1) = (py::min_of(all.iter().map(|c| c.bottom())), py::max_of(all.iter().map(|c| c.top())));
    // where a table's columns are drawn, the rules decide (they weigh more than the distances): a rule drawn down
    // through the rows is a column's edge where no cell crosses it, also where no row has text on both its sides - the
    // box drawn around the heads of the quarters, »Q4/24 … Q4/22«, under the line of »($ millions)«; the column of the
    // conditions »T J = 25°C« and »V O ≤ 5V«, whose rows have no value under MIN beside them; the column of the row
    // codes »R0300 …« before »I alt«, whose values stand at the far side of their cells. They stood in one column with
    // what is beside them, a head over the wrong values. A rule through two rows or more, with cells on each side in
    // them; two rules with no cell between them are one edge (a frame drawn twice, each table its own), and a rule in a
    // gutter is that gutter's divider
    for &(x, a, b) in verticals {
        let apart = |lo: f64, hi: f64| all.iter().any(|c| {
            let m = (c.x() + c.rt()) / 2.0;
            py::min(x, lo) < m && m < py::max(x, hi)
        });
        if !(x0 < x && x < x1) || g_.iter().any(|&(lo, hi)| lo <= x && x <= hi || !apart(lo, hi)) {
            continue;
        }
        let through: Vec<&Rw> = rows.iter().filter(|r| {
            let cs = &r.r().cells;
            !cs.is_empty() && {
                let (rb, rt) = (py::min_of(cs.iter().map(|c| c.bottom())), py::max_of(cs.iter().map(|c| c.top())));
                a <= (rb + rt) / 2.0 && (rb + rt) / 2.0 <= b
            }
        }).collect();
        let cells: Vec<Blk> = through.iter().flat_map(|r| r.r().cells.clone()).collect();
        if through.len() >= 2 && !cells.iter().any(|c| c.x() < x && x < c.rt()) && cells.iter().any(|c| c.rt() <= x) && cells.iter().any(|c| c.x() >= x) {
            g_.push((x, x));
        }
    }
    g_.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    g_.dedup();
    let ng = g_.len();
    let dividers: Vec<f64> = g_.iter().map(|&(lo, hi)| {
        verticals.iter().find(|&&(x, a, b)| lo <= x && x <= hi && overlaps(a, b, y0, y1)).map(|r| r.0).unwrap_or((lo + hi) / 2.0)
    }).collect();
    // each column's edge on the right: where its own cells - those that stand between its gutters - end, each line at
    // the end of its last glyph's advance, when all of them end there (a column set right), and at least two do or
    // where its digits end: accounting sets a number in brackets with its closing bracket past the column's edge, and a
    // percent sign after it, so its digits stand under the other numbers' digits - »(13)« under »220«, a column whose
    // »—« ends where the digits of »(44)« do, »67.1%« under »1,903«
    let body: Vec<G2> = (0..ng + 1).map(|m| (if m > 0 { g_[m - 1].1 } else { x0 }, if m < ng { g_[m].0 } else { x1 })).collect();
    let edges: Vec<Option<f64>> = (0..ng + 1).map(|m| column_edge(m, t, &body)).collect();
    let starts: Vec<Option<f64>> = (0..ng + 1).map(|m| column_start(m, t, &body)).collect();
    // and where its amounts end, when all of them end there: the heads over them are centred, and end elsewhere
    let value = |c: &Blk| { let t = cell_text(c); amount(&t) && !years(&t) };
    let value_edges: Vec<Option<f64>> = (0..ng + 1).map(|m| edge_of(&own_cells(m, t, &body).into_iter().filter(value).collect::<Vec<_>>())).collect();
    // the ends of the cells that stand in each column, between its gutters, and reach on beyond it
    let reach: Vec<Vec<f64>> = (0..ng + 1).map(|m| all.iter().filter(|c| body[m].0 <= c.x() && c.x() <= body[m].1).flat_map(cell_ends).collect()).collect();
    let drawn: Vec<bool> = g_.iter().map(|&(lo, hi)| verticals.iter().any(|&(x, a, b)| lo <= x && x <= hi && overlaps(a, b, y0, y1))).collect();
    // the columns whose own cells - those that stand between its gutters - are each a currency sign
    let signs: Vec<bool> = (0..ng + 1).map(|m| {
        let own: Vec<&Blk> = all.iter().filter(|c| body[m].0 <= c.x() && c.rt() <= body[m].1).collect();
        !own.is_empty() && own.iter().all(|c| currency(&cell_text(c)))
    }).collect();
    // the columns whose own cells each hold no letter and no digit: signs set apart from their numbers, as the »%«
    // after each value
    let marks: Vec<bool> = (0..ng + 1).map(|m| {
        let own: Vec<&Blk> = all.iter().filter(|c| body[m].0 <= c.x() && c.rt() <= body[m].1).collect();
        !own.is_empty() && own.iter().all(|c| marks_only(&cell_text(c)))
    }).collect();
    // per fill, the cells on it
    let standing: Vec<Vec<(usize, Blk)>> = fills.iter().map(|f| {
        rows.iter().enumerate().flat_map(|(n, r)| r.r().cells.iter().filter(|d| on_fill(f, d)).map(|d| (n, d.clone())).collect::<Vec<_>>()).collect()
    }).collect();
    // per row, the extent of the cells under it in each column, those that stand between its gutters, and whether
    // each of them is a currency sign or marks alone
    let mut below: Vec<Vec<Option<(G2, bool)>>> = vec![vec![None; ng + 1]; rows.len()];
    for n in (0..rows.len().saturating_sub(1)).rev() {
        below[n] = below[n + 1].clone();
        for c in &rows[n + 1].r().cells {
            if let Some(m) = (0..ng + 1).find(|&m| body[m].0 <= c.x() && c.rt() <= body[m].1) {
                let t = cell_text(c);
                let sign = currency(&t) || marks_only(&t);
                below[n][m] = Some(below[n][m].map_or(((c.x(), c.rt()), sign), |((lo, hi), s)| ((py::min(lo, c.x()), py::max(hi, c.rt())), s && sign)));
            }
        }
    }
    // the values under a row: a column of signs alone holds none
    let values_below = |n: usize| -> Vec<Option<G2>> { below[n].iter().map(|e| e.and_then(|(g, sign)| (!sign).then_some(g))).collect() };
    let mut placed: Vec<Placed> = vec![];
    for (n, r) in rows.iter().enumerate() {
        let rcells = r.r().cells.clone();
        let cells: Vec<Blk> = rcells.iter().flat_map(|c| split_cell(c, &g_, &values_below(n))).collect();
        let under: Vec<Blk> = rows.get(n + 1).map(|r| r.r().cells.clone()).unwrap_or_default();
        // a title: centred over the table, across a divider - unless it stands over a rule of its own that begins at
        // one of its columns, which says the columns it heads (»Additions« over »Charged to Income« and »Charged to
        // Other Accounts«, centred on the table by chance). A rule whose first column is not found says none: »Pension
        // Benefits« over the columns of »U.S.« and »U.K.«, whose rule begins inside the column of the dollar signs
        // before »2009«
        let titles: Vec<bool> = cells.iter().map(|c| {
            rcells.len() == 1 && ((c.x() + c.rt()) / 2.0 - (x0 + x1) / 2.0).abs() <= py::max_of(c.r().boxes.iter().map(|b| b.lh()))
                && dividers.iter().any(|&x| c.x() < x && x < c.rt())
                && !c.r().set_in.or_else(|| own_rule(c, &[], horizontals, &g_, &body, &under, &all)).is_some_and(|r| column_begins_at(r.0, &g_, &body).is_some())
        }).collect();
        let mut ks: Vec<usize> = cells.iter().zip(&titles).map(|(c, &title)| if title { 0 } else { dividers.iter().filter(|&&x| x < c.x()).count() }).collect();
        // A head (words or a year) in a row of heads that begins in a gutter belongs to the next column when its middle
        // lies past the gutter's divider. A printer centres a head over its column, and a column of amounts can have a
        // column of currency signs set apart before it, so a head centred over »$ 21« begins in the gutter between the
        // sign and the amount, and a head set flush right a little short of the numbers under it begins in the gutter
        // before them. Read by its left edge, the head stood one column left of its values: »2016« over the »$« of »$
        // 21« and »2017« over »21«, »Change %« over the values of »2011«, »September 30,« over those of »June 30,«,
        // »Level 3« between the values under »Level 2« and the dashes of its own column. A head moves only over a
        // column of amounts: the cells of a table of words stay, and so does the label of a row, its first cell in the
        // first column, as a label set in from the edge of a patent's front page, »(45) Date of Patent:«, over numbers
        // of patents. The heads are taken from the right, because a head that moves out of a column frees that column
        // for the head before it. The rule leaves these cells where they are:
        // - an amount, such as the values of a column set apart from the totals beside them, »447.601« beside
        //   »222.455«;
        // - a currency sign, such as a »$« alone before the amounts of a total;
        // - a head that reaches over an amount of its own column;
        // - a head over a rule of its own, because the rule places it;
        // - a head centred over or under a run of heads, a group it heads or one that heads it, when the run's first
        //   head stands in its column: »Year Ended December 31,« over »2020« and »2019«, »2017« over »Carrying Amount«
        //   and »Fair Value«, »2008« under »United States« and »Int'l«. Such a head moves with the run's first head
        //   where that head stands in the next column: »Commercial Lease« over its »2017« and »2016«.
        let col = |d: &Blk| dividers.iter().filter(|&&x| x < d.x()).count();
        let mid_col = |d: &Blk| dividers.iter().filter(|&&x| x < (d.x() + d.rt()) / 2.0).count();
        let head_like = |d: &Blk| {
            let t = cell_text(d);
            !bare(&t).is_empty() && (!amount(&t) && !currency(&t) || years(&t))
        };
        // a row of heads: no amount stands in it, nor in a row before it
        let no_amount = |cs: &[Blk]| !cs.iter().any(|d| {
            let t = cell_text(d);
            amount(&t) && !years(&t)
        });
        let heads_row = no_amount(&cells) && rows[..n].iter().all(|r| no_amount(&r.r().cells));
        let heads = |r: &[Blk]| {
            let mut h: Vec<Blk> = r.iter().filter(|d| head_like(d)).cloned().collect();
            h.sort_by(|p, q| p.x().partial_cmp(&q.x()).unwrap_or(std::cmp::Ordering::Equal));
            h
        };
        let one = |j: usize| if signs.get(j) == Some(&true) { j + 1 } else { j };
        // a head over the values of two columns or more (a column of currency signs and the amounts after it are one)
        let wide = |d: &Blk| {
            let mut over: Vec<usize> = (0..ng + 1).filter(|&m| overlaps(d.x(), d.rt(), body[m].0, body[m].1)).map(one).collect();
            over.dedup();
            over.len() >= 2
        };
        // the rows of heads under row m, down to the first row with an amount
        let heads_under = |m: usize| -> Vec<Vec<Blk>> {
            rows[(m + 1).min(rows.len())..].iter().map(|r| r.r().cells.clone()).take_while(|cs| no_amount(cs)).map(|cs| heads(&cs)).collect()
        };
        // the first head of the group a head of row m heads: of a run of heads of a row under it that it stands centred
        // on (centred_runs), or of the head its middle stands over and the one before, where it reaches past the middle
        // of the air between them - a head set right over its group, as »Calendar 2003« over »As Reported« and
        // »Restated« - or the one after. Of several, the widest is its group, as the spans take it: »ERNST & YOUNG
        // Audit« is centred on its four years and on the middle two of them as well
        let first_of = |d: &Blk, m: usize| -> Option<Blk> {
            let mid = (d.x() + d.rt()) / 2.0;
            // a run holds no head another head of its row stands over: »2011«, »Change %« and »Change %« are centred on
            // »2013-2012« as well, but »2012-2011« stands over the second »Change %«
            let others: Vec<Blk> = heads(&rows[m].r().cells).into_iter().filter(|e| !identical(Some(e), Some(d))).collect();
            let free = |run: &[Blk]| !run.iter().any(|e| others.iter().any(|o| overlaps(o.x(), o.rt(), e.x(), e.rt())));
            // each run's first head, with the run's width
            let width = |run: &[Blk]| py::max_of(run.iter().map(|e| e.rt())) - run[0].x();
            heads_under(m).iter().flat_map(|h| {
                let mut f: Vec<(Blk, f64)> = centred_runs(d, h).into_iter().filter(|&(f, l)| free(&h[f..=l])).map(|(f, l)| (h[f].clone(), width(&h[f..=l]))).collect();
                if let Some(q) = h.iter().position(|e| e.x() <= mid && mid <= e.rt()) {
                    if q > 0 && d.x() < (h[q - 1].rt() + h[q].x()) / 2.0 && free(&h[q - 1..=q]) {
                        f.push((h[q - 1].clone(), width(&h[q - 1..=q])));
                    } else if q + 1 < h.len() && d.rt() > (h[q].rt() + h[q + 1].x()) / 2.0 && free(&h[q..=q + 1]) {
                        f.push((h[q].clone(), width(&h[q..=q + 1])));
                    }
                }
                f
            }).max_by(|(p, wp), (q, wq)| wp.partial_cmp(wq).unwrap_or(std::cmp::Ordering::Equal)
                .then((q.x() - d.x()).abs().partial_cmp(&(p.x() - d.x()).abs()).unwrap_or(std::cmp::Ordering::Equal))).map(|(e, _)| e)
        };
        // a cell of row m with a rule of its own (own_rule)
        let ruled_at = |d: &Blk, m: usize| {
            let rest: Vec<Blk> = rows[m].r().cells.iter().filter(|e| !identical(Some(*e), Some(d))).cloned().collect();
            let next: Vec<Blk> = rows.get(m + 1).map(|r| r.r().cells.clone()).unwrap_or_default();
            d.r().set_in.or_else(|| own_rule(d, &rest, horizontals, &g_, &body, &next, &all)).is_some()
        };
        // the heads of the row over it and of the row under it, each with its row
        let beside: Vec<(Blk, usize)> = (n.saturating_sub(1)..(n + 2).min(rows.len())).filter(|&m| m != n)
            .flat_map(|m| heads(&rows[m].r().cells).into_iter().map(move |d| (d, m))).collect();
        // a line alone in its row is a unit line or the head of all the columns, which lone_under places
        let alone = cells.iter().filter(|d| !bare(&cell_text(d)).is_empty()).count() == 1;
        for i in (0..cells.len()).rev() {
            let (k, c) = (ks[i], &cells[i]);
            // the label of its row: the first cell of the row, in the first column
            let label = k == 0 && !cells.iter().any(|d| !identical(Some(d), Some(c)) && d.x() < c.x());
            if !heads_row || alone || label || titles[i] || !head_like(c) || k >= ng || signs[k] || drawn[k] {
                continue;
            }
            // another cell of its row over or under it: the two are lines of one head, cut apart at a gap that stands
            // in the gutter (split_cell), as »Point Decrease« under »One-Percentage«, of which »Decrease« stood alone
            let other_at = |a: f64, b: f64| cells.iter().any(|d| !identical(Some(d), Some(c)) && !bare(&cell_text(d)).is_empty() && overlaps(d.x(), d.rt(), a, b));
            if other_at(c.x(), c.rt()) {
                continue;
            }
            // the amounts under it, in the rows after its own; and the next column - the column after it, where the
            // next is a column of currency signs - which it heads: most of its cells under the head are amounts. The
            // lines of heads in the rows under its own are no values of the column: the lines of »(c) Total Number of
            // Shares (or Units) Purchased as Part of Publicly Announced Plans or Programs«, a row a line, over a column
            // of »--«
            let over_amount = || rows[n + 1..].iter().any(|r| r.r().cells.iter().any(|d| {
                let t = cell_text(d);
                col(d) == k && amount(&t) && !years(&t) && overlaps(d.x(), d.rt(), c.x(), c.rt())
            }));
            let next = if signs.get(k + 1) == Some(&true) { k + 2 } else { k + 1 };
            let heads_amounts = || {
                let below: Vec<String> = rows[n + 1..].iter().skip_while(|r| no_amount(&r.r().cells))
                    .flat_map(|r| r.r().cells.iter().filter(|d| col(d) == next).map(cell_text).collect::<Vec<_>>())
                    .filter(|t| !bare(t).is_empty()).collect();
                let amounts = below.iter().filter(|t| amount(t) && !years(t)).count();
                amounts > 0 && 2 * amounts > below.len()
            };
            if !heads_amounts() || over_amount() {
                continue;
            }
            // the head and the lines stacked over and under it, centred on it - the lines of one head of one column, as
            // »Balance at End« over »of Year«: they stand where the whole head stands, by its left edge and its middle
            let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
            let group = first_of(c, n);
            // the lines over and under it, row by row while each row has one
            let line_at = |m: usize| heads(&rows[m].r().cells).into_iter()
                .find(|d| ((d.x() + d.rt()) / 2.0 - (c.x() + c.rt()) / 2.0).abs() <= lh && !wide(d) && first_of(d, m).is_none());
            let stacked: Vec<(Blk, usize)> = if group.is_some() || wide(c) { vec![] } else {
                (0..n).rev().map_while(|m| line_at(m).map(|d| (d, m))).chain((n + 1..rows.len()).map_while(|m| line_at(m).map(|d| (d, m)))).collect()
            };
            let x0 = stacked.iter().fold(c.x(), |a, (d, _)| py::min(a, d.x()));
            let mid = (x0 + stacked.iter().fold(c.rt(), |a, (d, _)| py::max(a, d.rt()))) / 2.0;
            if !(g_[k].0 < x0) || mid <= dividers[k] {
                continue;
            }
            // a line of no group of heads under it, centred within its height on the values of three columns or more
            // from its own on, under a row with one head over each of them, and over which no other cell of its row
            // stands, is theirs: a unit line, which the spans spread over them from the column it begins in - »(In
            // thousands)« under »Expense« and its three dates, the one line of its row there. A column of currency
            // signs or of marks holds no values of its own, and a run ends at no column of signs
            let x1 = stacked.iter().fold(c.rt(), |a, (d, _)| py::max(a, d.rt()));
            let unit_line = || (k + 1..ng + 1).any(|l| {
                let values: Vec<usize> = (k..l + 1).filter(|&j| !signs[j] && !marks[j]).collect();
                let headed = |m: usize| {
                    let h = heads(&rows[m].r().cells);
                    values.iter().all(|&j| h.iter().filter(|d| overlaps(d.x(), d.rt(), body[j].0, body[j].1)).count() == 1)
                        && h.iter().filter(|d| overlaps(d.x(), d.rt(), body[k].0, body[l].1)).count() == values.len()
                };
                !signs[l] && values.len() >= 3 && ((x0 + x1) / 2.0 - (body[k].0 + body[l].1) / 2.0).abs() <= lh
                    && !other_at(body[k].0, body[l].1) && (0..n).any(headed)
            });
            let ruled = || ruled_at(c, n) || stacked.iter().any(|(d, m)| ruled_at(d, *m));
            // the column it belongs to: the one its middle stands in - or, for a head centred over or under a run of
            // heads (centred_runs), or under a head over the values of two columns, a group it heads or one that heads
            // it, the column of the group's first head: the one it begins in where it covers two columns itself, as »At
            // December 31, 2008« under »Percent of Publicly Traded Common Stock Portfolio«, the one its middle stands
            // in otherwise. A head stacked over or under another head of one column, as »2013-2012« over »Change %«, is
            // no group. A column of currency signs and the amounts after it are one column here
            let target = || {
                let at = |x: f64| dividers.iter().filter(|&&d| d < x).count();
                if let Some((d, _)) = beside.iter().find(|(d, _)| ((d.x() + d.rt()) / 2.0 - mid).abs() <= lh && wide(d)) {
                    return one(col(d));
                }
                match &group {
                    Some(d) if wide(d) => one(col(d)),
                    Some(d) => one(mid_col(d)),
                    None if unit_line() => k,
                    None => at(mid),
                }
            };
            if target() > k && !ruled() && !(0..cells.len()).any(|j| j != i && ks[j] == k + 1) {
                ks[i] = k + 1;
            }
        }
        // each cell's box (spans): a title's is the table, a cell's its text and the fill of its own it stands on
        let mut boxes: Vec<G2> = cells.iter().zip(&titles).map(|(c, &title)| {
            if title { (x0, x1) } else { (cell_begins(c, n, fills, &standing), cell_stops(c, n, fills, &standing)) }
        }).collect();
        // a head over its own rule, or a line set into a rule, stands in the column the rule begins at, and its box is
        // the rule - through no column where another cell of its row stands, but out of its own where one does, and
        // after the heads beyond it have moved to theirs: three heads over rules of their own over numbers set right at
        // the rules' ends began in the first two columns, and the first two stood as one cell (»April 25, 2025 April
        // 26, 2024«)
        let mut blocked: Vec<(usize, usize, G2)> = vec![];
        for (i, c) in cells.iter().enumerate() {
            if titles[i] {
                continue;
            }
            let k = ks[i];
            let others: Vec<usize> = (0..cells.len()).filter(|&j| j != i).map(|j| ks[j]).collect();
            let rest: Vec<Blk> = cells.iter().filter(|d| !identical(Some(*d), Some(c))).cloned().collect();
            let rule = c.r().set_in.or_else(|| own_rule(c, &rest, horizontals, &g_, &body, &under, &all));
            if let Some(rule) = rule {
                if let Some(m) = column_begins_at(rule.0, &g_, &body) {
                    if !to_rule(i, m, rule, &mut ks, &mut boxes) {
                        blocked.push((i, m, rule));
                    }
                }
            } else if k < ng && g_[k].0 < c.x() && !drawn[k] && !others.contains(&(k + 1))
                && g_[k].0 < cell_begins(c, n, fills, &standing)
                && ({
                    let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
                    edges[k + 1].is_some_and(|e| set_at(std::slice::from_ref(c), e, lh)
                        && !reach[k].iter().any(|v| (v - e).abs() <= EDGE_NOISE * lh))
                } || covers_column(c, k + 1, r, t, &dividers) && !touches_column(c, k, r, t, &dividers) && nearer_column(c, k + 1, r, t, &dividers)
                  || {
                    let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
                    column_cells(k + 1, r, t, &dividers).iter().any(|d| (d.x() - c.x()).abs() <= EDGE_NOISE * lh)
                }) {
                // a cell that begins in the gutter to the right of its column and lines up with the next column: it
                // ends at that column's edge, as the column's own cells end there - its lines, or its digits, a number
                // in brackets with its closing bracket past the edge: »(586,414)« under »TransDigm Group« began in the
                // gutter after the column of the »$« set apart before the column's values and stood in that column, so
                // the signs were kept as a column of their own - or it stands over most of that column's cells, over
                // none of its own, and nearer the next column's middle than the middle of the two - a head centred over
                // both heads both - or it begins where cells of that column begin: the lines under the code of a
                // poster's list, which begin at the left edge of its labels and its other lines, a »T« or a »V« a hair
                // further left than the middle of the gutter that the large »2.« over the list's letters leaves to its
                // heading
                ks[i] = k + 1;
            }
            // a cell that stands in a column of currency signs, set apart before the values of the column after it, and
            // ends where most of that column's cells end - their lines, or their digits - is that column's: a number
            // wider than those over it reaches left into the column of the »$« - »23,574« under »$  6,101«, which stood
            // one column left of its year
            let k = ks[i];
            if k < ng && signs[k] && !drawn[k] && !others.contains(&(k + 1)) && {
                let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
                let last = |f: fn(&Blk) -> Vec<f64>, d: &Blk| f(d).last().copied();
                let fs = [cell_ends as fn(&Blk) -> Vec<f64>, digits_ends];
                let next = own_cells(k + 1, t, &body);
                let with = next.iter().filter(|d| fs.iter().any(|&f| fs.iter().any(|&g| {
                    last(f, c).zip(last(g, d)).is_some_and(|(a, b)| (a - b).abs() <= EDGE_NOISE * lh)
                }))).count();
                with >= 2 && 2 * with > next.len()
            } {
                ks[i] = k + 1;
            }
        }
        for &(i, m, rule) in blocked.iter().rev() {
            to_rule(i, m, rule, &mut ks, &mut boxes);
        }
        placed.push(Placed { cells, ks, titles, boxes });
    }
    // the heads of the groups the row under them repeats over (the group), from the bottom up: a head's box is its group
    let mut texts: Vec<Vec<String>> = placed.iter().map(|p| fields_of(&p.cells, &p.ks, &g_)).collect();
    for i in (1..placed.len()).rev() {
        // the words the page shows, not the hidden text nor how they look or link
        let shown: Vec<String> = texts[i].iter().map(|t| TAG.replace_all(&HIDDEN_MARK.replace_all(t, ""), "").into_owned()).collect();
        let groups = groups_of(&shown);
        if groups.is_empty() {
            continue;
        }
        let p = &mut placed[i - 1];
        for j in 0..p.cells.len() {
            let c = p.cells[j].clone();
            let over: Vec<(usize, usize)> = groups.iter().copied().filter(|&(f, l)| c.x() < body[l].1 && c.rt() > body[f].0).collect();
            let others: Vec<Blk> = p.cells.iter().filter(|d| !identical(Some(*d), Some(&c))).cloned().collect();
            if p.titles[j] || over.len() != 1 {
                continue;
            }
            let (f, l) = over[0];
            if !others.iter().any(|d| d.x() < body[l].1 && d.rt() > body[f].0) && lines_up(&c, f, l, &others, &g_, &body, horizontals) {
                p.ks[j] = f;
                p.boxes[j] = (body[f].0, body[l].1);
            }
        }
        texts[i - 1] = fields_of(&p.cells, &p.ks, &g_);
    }
    // the head of a run of the row under it (run_headed), from the bottom up, covers the run's columns: from the column
    // the run's first cell stands in to the one its last cell's box ends in, between the dividers - where it has no box
    // of its own, a rule, a group or a fill (»Grade« on its band), and no other cell of its row stands between, and the
    // run's columns hold its own: the states' names glued in one line over their marks head none of them from the
    // second column on. »Years ended December 31,«, centred over 2008, 2007 and 2006, stood in the column of 2008
    // alone, for it stands as well centred on the columns of the dollar signs before 2008 to the percent signs after
    // 2006; »2010«, centred over its »$« and its numbers, ends in the column of the numbers. A head stands over columns
    // of the table's body, not in its first column, the labels' (»Financiële vaste activa« over the label and the
    // number of the row under it), and has a letter or a digit. A cell with none (marks_only) is no cell of a run:
    // »Intangible Assets« over the air between »$« and »3« stands over the number of one column, not over two, and a
    // label over the dots of the leader under it heads none of them
    for i in (1..placed.len()).rev() {
        let mut under: Vec<(Blk, usize, G2)> = placed[i].cells.iter().zip(&placed[i].ks).zip(&placed[i].boxes)
            .filter(|((d, _), _)| d.has_boxes() && !marks_only(&cell_text(d))).map(|((d, &k), &b)| (d.clone(), k, b)).collect();
        under.sort_by(|a, b| a.0.x().partial_cmp(&b.0.x()).unwrap_or(std::cmp::Ordering::Equal));
        let cells_under: Vec<Blk> = under.iter().map(|u| u.0.clone()).collect();
        // a rule drawn down a gutter between two cells side by side, from the column one ends in to the one the next
        // stands in
        let ends: Vec<usize> = under.iter().map(|(_, k, b)| dividers.iter().filter(|&&x| x < b.1).count().max(*k)).collect();
        let walls: Vec<bool> = (1..under.len()).map(|q| (ends[q - 1]..under[q].1.max(ends[q - 1])).any(|k| drawn[k])).collect();
        // two cells side by side in columns side by side, or two heads with columns of signs alone between them: the
        // »%« after the values under »Cincinnati Financial« stands between it and »S&P 500 Industry Weightings«, the
        // »$« before the values under »Low« between it and »High«. Two amounts with a column of signs between them
        // stand apart: a head over »2« and the »$« of »$ (44)« heads the one or the other
        let head = |d: &Blk| { let t = cell_text(d); !amount(&t) || years(&t) };
        let next: Vec<bool> = (1..under.len()).map(|q| under[q].1 <= ends[q - 1] + 1
            || head(&under[q - 1].0) && head(&under[q].0) && (ends[q - 1] + 1..under[q].1).all(|m| marks[m])).collect();
        // the row over it: the line of a head over it, not a row of numbers - the values of the last row of a table
        // over the head of the next, which repeats it
        let over: Vec<Blk> = if i >= 2 {
            placed[i - 2].cells.iter().filter(|d| d.has_boxes() && !cell_text(d).is_empty() && !crate::heads::number(&crate::heads::plain(&cell_text(d)))).cloned().collect()
        } else {
            vec![]
        };
        let n = i - 1;
        let top = (0..n).all(|q| placed[q].cells.iter().all(|d| cell_text(d).is_empty()));
        let p = &mut placed[n];
        let mut moved = false;
        for j in 0..p.cells.len() {
            let c = p.cells[j].clone();
            if p.titles[j] || p.ks[j] == 0 || c.r().set_in.is_some() || !c.has_boxes() || marks_only(&cell_text(&c))
                || p.boxes[j] != (c.x(), c.rt()) {
                continue;
            }
            let others: Vec<Blk> = p.cells.iter().filter(|d| !identical(Some(*d), Some(&c)) && !cell_text(d).is_empty()).cloned().collect();
            // the rule right under the head, also where it goes on under the heads beside it - the pieces under two
            // groups' heads drawn as one rule
            let bound = {
                let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
                let (bottom, x, r) = (c.bottom(), c.x(), c.rt());
                py::max_by_key(horizontals.iter().filter(|&&(y, a, b)| bottom - lh < y && y < bottom && overlaps(a, b, x, r)).copied(), |r| *r)
                    .map(|(_, a, b)| (a, b))
            };
            // a line alone in the table's top row, centred on all the columns right of the labels' column, heads them
            // all (as a line alone in its row is placed below), not a run of them centred on it as well: »% Change«,
            // »2006« and »% Change« under »Year Ended December 31«, centred on the five columns from 2007 to 2005. A
            // rule right under it says how far it reaches: one that ends short of them, as under »2017 Quarters« over
            // the four quarters between »2017« and »2016«, makes it no head of all. With no rule under it, the upper
            // line of the one head it stands over (upper_line) is a line of that head, centred on all the columns
            // because the head stands over the middle one: »Other« over »financial services HK$’000«, the third of five
            // heads
            let labels = (0..ng + 1).find(|&j| !signs[j]).unwrap_or(0);
            let all_columns = {
                let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
                let (a, b) = (body[(labels + 1).min(ng)].0, body[ng].1);
                let (first, last) = ((body[(labels + 1).min(ng)].0 + body[(labels + 1).min(ng)].1) / 2.0, (body[ng].0 + body[ng].1) / 2.0);
                top && others.is_empty() && labels < ng && ((c.x() + c.rt()) / 2.0 - (a + b) / 2.0).abs() <= lh
                    && match bound { Some((ra, rb)) => ra <= first && last <= rb, None => !upper_line(&c, &cells_under, horizontals, WIDE) }
            };
            if all_columns {
                moved |= to_rule(j, labels + 1, (body[labels + 1].0, body[ng].1), &mut p.ks, &mut p.boxes);
                continue;
            }
            let Some((f, l)) = run_headed(&c, &others, &over, &cells_under, &walls, &next, bound) else { continue };
            let (kf, kl0, end) = (under[f].1, under[l].1, under[l].2.1);
            let kl = dividers.iter().filter(|&&x| x < end).count().max(kl0);
            if kf == 0 || kf > p.ks[j] || kl < dividers.iter().filter(|&&x| x < c.rt()).count() {
                continue;
            }
            moved |= to_rule(j, kf, (body[kf].0, body[kl].1), &mut p.ks, &mut p.boxes);
        }
        if moved {
            texts[n] = fields_of(&p.cells, &p.ks, &g_);
        }
    }
    // a line alone in its row stands under what it is centred under, from the top down (lone_under): it takes the
    // columns of the cell over it, or of the run of cells
    for n in 1..placed.len() {
        let texted = |p: &Placed| -> Vec<usize> { (0..p.cells.len()).filter(|&j| p.cells[j].has_boxes() && !cell_text(&p.cells[j]).is_empty()).collect() };
        let own = texted(&placed[n]);
        let Some(o) = (0..n).rev().find(|&i| !texted(&placed[i]).is_empty()) else { continue };
        if own.len() != 1 {
            continue;
        }
        let j = own[0];
        let c = placed[n].cells[j].clone();
        let k = placed[n].ks[j];
        let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
        if placed[n].titles[j] || k == 0 || c.r().set_in.is_some() || marks_only(&cell_text(&c)) || placed[n].boxes[j] != (c.x(), c.rt())
            || edges[k].is_some_and(|e| set_at(std::slice::from_ref(&c), e, lh))
            || starts[k].is_some_and(|s| c.r().boxes.iter().all(|b| (b.x() - s).abs() <= EDGE_NOISE * lh)) {
            continue;
        }
        let mut over: Vec<(Blk, usize, G2)> = texted(&placed[o]).into_iter().map(|q| (placed[o].cells[q].clone(), placed[o].ks[q], placed[o].boxes[q])).collect();
        over.sort_by(|a, b| a.0.x().partial_cmp(&b.0.x()).unwrap_or(std::cmp::Ordering::Equal));
        // a rule that ends in the gutter does not reach the column after it
        let ends: Vec<usize> = over.iter().map(|(_, kq, b)| (*kq..=dividers.iter().filter(|&&x| x < b.1).count().max(*kq)).rev().find(|&k| k == *kq || body[k].0 < b.1).unwrap_or(*kq)).collect();
        let under: Vec<Blk> = (n + 1..placed.len()).map(|i| texted(&placed[i]).into_iter().map(|q| placed[i].cells[q].clone()).collect::<Vec<_>>())
            .find(|r| !r.is_empty()).unwrap_or_default();
        // under the line, the columns have a value a unit can be of: no date, no years and no percentage
        let measured = |a: usize, b: usize| {
            let texts: Vec<String> = placed[n + 1..].iter().flat_map(|p| texted(p).into_iter().filter(|&q| a <= p.ks[q] && p.ks[q] <= b).map(|q| cell_text(&p.cells[q])).collect::<Vec<_>>()).collect();
            texts.iter().any(|t| valued(t) && !t.contains('%') && !years(t) && !dated(t))
        };
        if let Some((kf, kl)) = lone_under(&c, &over, &under, &ends, &body, &drawn, horizontals, &measured) {
            let bx = (if kf > 0 { body[kf].0 } else { x0 }, if kl < ng { body[kl].1 } else { x1 });
            let p = &mut placed[n];
            if to_rule(j, kf, bx, &mut p.ks, &mut p.boxes) {
                texts[n] = fields_of(&p.cells, &p.ks, &g_);
            }
        }
    }
    let mut texts: Vec<Vec<Field>> = texts.into_iter().map(|row| row.into_iter().map(Field::Text).collect()).collect();
    // the things in its cells, before the cells cover the slots beside and under them: a slot with a thing in it is
    // no empty slot
    let column = |x: f64| dividers.iter().filter(|&&d| d < x).count();
    let cells_of: Vec<Vec<(Blk, usize)>> = placed.iter().map(|p| p.cells.iter().cloned().zip(p.ks.iter().copied()).collect()).collect();
    // a cell over several rows: which rows a cell covers is said below, once the things are in their cells; here, as it
    // is said there, a cell with text whose lines reach into the height of the next row with text, which has no text
    // in its column, with no rule drawn between them
    let texted: Vec<Vec<(Blk, usize)>> = cells_of.iter().map(|cs| cs.iter().filter(|(c, _)| !cell_text(c).is_empty()).cloned().collect()).collect();
    let spans: Vec<Vec<bool>> = cells_of.iter().enumerate().map(|(n, cs)| cs.iter().map(|(c, k)| {
        let Some(next) = texted[n + 1..].iter().find(|r| !r.is_empty()) else { return false };
        let row: Vec<Blk> = next.iter().map(|(d, _)| d.clone()).collect();
        let (h, hj) = (cells_height(std::slice::from_ref(c)), cells_height(&row));
        !cell_text(c).is_empty() && reaches_into(std::slice::from_ref(c), h, hj) && !next.iter().any(|(_, j)| j == k)
            && !ruled_off(std::slice::from_ref(c), &row, horizontals)
    }).collect()).collect();
    let middles: Vec<f64> = body.iter().map(|b| (b.0 + b.1) / 2.0).collect();
    let at = in_cells(things, &cells_of, &spans, (&column, &middles, None), (horizontals, verticals, fills), others);
    things_written(&mut texts, things, &at);
    let used_things: Vec<usize> = at.iter().map(|a| a.0).collect();
    // what each cell covers (a cell over several columns or rows says so), from the column it stands in and as far as
    // its row has nothing else in the columns (table_rows has the evidence in full) per row: column -> its cells and
    // the box around their boxes
    let mut cells_at: Vec<IndexMap<usize, (Vec<Blk>, G2)>> = vec![IndexMap::default(); placed.len()];
    for (n, p) in placed.iter().enumerate() {
        for ((c, &k), &(a, b)) in p.cells.iter().zip(&p.ks).zip(&p.boxes) {
            if cell_text(c).is_empty() {
                continue;
            }
            let (mut cs, (a0, b0)) = cells_at[n].get(&k).cloned().unwrap_or((vec![], (a, b)));
            cs.push(c.clone());
            cells_at[n].insert(k, (cs, (py::min(a, a0), py::max(b, b0))));
        }
    }
    let heights: Vec<Option<G2>> = cells_at.iter().map(|at| {
        if at.is_empty() { None } else { Some(cells_height(&at.values().flat_map(|(cs, _)| cs.iter().cloned()).collect::<Vec<_>>())) }
    }).collect();
    let mid = |j: usize| py::sum([body[j].0, body[j].1]) / 2.0;
    // the labels' column: the first that is no column of currency signs
    let labels = (0..ng + 1).find(|&j| !signs[j]).unwrap_or(0);
    for n in 0..cells_at.len() {
        let mut keys: Vec<usize> = cells_at[n].keys().copied().collect();
        keys.sort();
        for k in keys {
            let (cs, bx) = cells_at[n][&k].clone();
            let mut reach_ = k;
            while reach_ < ng && dividers[reach_] < bx.1 && texts[n][reach_ + 1].empty() {
                reach_ += 1;
            }
            let mut m = if bx.0 < mid(k) { (k + 1..reach_ + 1).filter(|&j| bx.1 > mid(j)).fold(k, |a, j| a.max(j)) } else { k };
            let (mut first, mut end) = (k, k);
            while first > 0 && texts[n][first - 1].empty() {
                first -= 1;
            }
            while end < ng && texts[n][end + 1].empty() {
                end += 1;
            }
            let lh = py::max_of(boxes_in(&cs).iter().map(|b| b.lh()));
            // its fill, rule or group, or the table
            let drawn_box = bx != (py::min_of(cs.iter().map(|c| c.x())), py::max_of(cs.iter().map(|c| c.rt())));
            let set_right: Vec<usize> = (k..reach_ + 1).filter(|&j| edges[j].is_some_and(|e| set_at(&cs, e, lh))).collect();
            m = set_right.iter().fold(m, |a, &j| a.max(j));
            let at_value = || cs.iter().all(value) && value_edges[k].is_some_and(|e| set_at(&cs, e, lh));
            let set_in = !set_right.is_empty() || at_value() || starts[k].is_some_and(|s| boxes_in(&cs).iter().all(|b| (b.x() - s).abs() <= EDGE_NOISE * lh));
            let runs = if drawn_box || set_in {
                vec![]
            } else {
                centred_over(bx, k, &|f, l| (if f > 0 { dividers[f - 1] } else { x0 }, if l < ng { dividers[l] } else { x1 }), (first, end),
                             &|f, l| centred_on(bx.0, bx.1, f, l, &g_, &body))
            };
            if !runs.is_empty() && !runs.iter().any(|&(f, _)| f < k) {
                m = m.max(runs[0].1);
            }
            // a line alone in its row, centred on all the columns right of the first within its height, covers them
            // all: a unit line or a group head over all the values, as heads_over takes it - »(Millions of dollars)«
            // centred over the five segments, which began in the column of the second, »Payments Due by Period« over
            // the five periods. It stands as well centred on runs that begin before its column, and on its own column,
            // but it is the widest run that it heads. A number is a value of its column, and a line set at its column's
            // edge or start is that column's; so is a line of one cell's name, which is centred on all the columns
            // where it stands over the middle one: the upper line of the one cell it stands over in the row under it
            // (upper_line), apart as a head's lines stand (WIDE, head_lines) - »Earnings« over »per Share*«, the middle
            // one of five columns, »Natural Gas« over »Marketing«. It is the table's top line: a line with a row over
            // it stands under what it is centred under there (lone_under), and is centred on all the columns by chance
            // as well - »(in thousands)« under »Square Footage (i)«, the second of four names, »Operations« under
            // »Sequential«. A rule drawn down between the columns at its height ends it at its own column, a turned
            // line and a formula's stand as they are (»Nr.«, turned in its own ruled column under »Prøve«)
            let mut k = k;
            let row_of = |j: usize| -> Vec<Blk> { cells_at[j].values().flat_map(|(v, _)| v.clone()).collect() };
            let alone = cells_at[n].len() == 1 && cs.len() == 1 && labels < k && labels < ng && !drawn_box && !set_in
                && cs[0].r().boxes.iter().all(|b| b.r().turned == 0.0 && !b.r().formula_box)
                && !{ let t = cell_text(&cs[0]); crate::heads::number(&crate::heads::plain(&t)) || marks_only(&t) };
            if alone {
                let (a, b) = (body[labels + 1].0, body[ng].1);
                let under_row: Vec<Blk> = (n + 1..cells_at.len()).find(|&j| !cells_at[j].is_empty()).map(row_of).unwrap_or_default();
                let top = (0..n).all(|j| cells_at[j].is_empty());
                let h = cells_height(&cs);
                let walled = (labels + 1..ng).any(|j| verticals.iter().any(|&(x, y0v, y1v)| g_[j].0 <= x && x <= g_[j].1 && overlaps(y0v, y1v, h.0, h.1)));
                if a <= bx.0 && bx.1 <= b && ((bx.0 + bx.1) / 2.0 - (a + b) / 2.0).abs() <= lh
                    && top && !upper_line(&cs[0], &under_row, horizontals, WIDE) && !walled {
                    if k > labels + 1 {
                        texts[n][labels + 1] = std::mem::replace(&mut texts[n][k], Field::Text(String::new()));
                        k = labels + 1;
                    }
                    m = ng;
                }
            }
            // a head whose text reaches over a column of currency signs, in a row of heads (no amount stands in it),
            // covers the amounts after the signs as well: the signs and their amounts are one column (signs_joined), as
            // »RE — Construction« over »$ 26« and the »$« of »$ 21«. A head that only its box carries over the signs
            // does not: »(In thousands)« under »Number of Shares«
            let heads = || cells_at[n].values().flat_map(|(v, _)| v.iter()).all(|d| { let t = cell_text(d); !amount(&t) || years(&t) });
            if k > labels && k < m && m < ng && signs[m] && py::max_of(cs.iter().map(|c| c.rt())) >= body[m].0 && texts[n][m + 1].empty() && heads() {
                m += 1;
            }
            for j in k + 1..m + 1 {
                texts[n][j] = Field::Left;
            }
            let h = cells_height(&cs);
            for j in n + 1..texts.len() {
                // the tail of a hyphenation
                let Some(hj) = heights[j] else { continue };
                if (k..m + 1).any(|i| !texts[j][i].empty()) || !reaches_into(&cs, h, hj) {
                    break;
                }
                let row: Vec<Blk> = cells_at[j].values().flat_map(|(cs_, _)| cs_.iter().cloned()).collect();
                if ruled_off(&cs, &row, horizontals) {
                    break;
                }
                texts[j][k] = Field::Up;
                for i in k + 1..m + 1 {
                    texts[j][i] = Field::Left;
                }
            }
        }
    }
    // a row without text is only the tail of a hyphenation
    (texts.into_iter().map(|fields| if fields.iter().any(|f| f.truthy()) { Some(fields) } else { None }).collect(), used_things)
}

/// Line distances, in line heights, are told apart at a tenth: the page's line spacing is measured so (spacing_of)
const SPACING_STEP: f64 = 0.1;

/// The lines of a table's head over its rule are one row (look for signals that put the lines of one row together):
/// each column's lines one cell, top to bottom, a line break between them. The head's rule is drawn under each cell of
/// its lowest line - one rule across the table or a piece under each column's head - and under no cell of the row under
/// it: where rules stand under every row, the rule under the head says no more than the others. Where no such rule is
/// drawn, the head stands apart from the rows under it by air: its lowest line, the last row the reader takes for the
/// head, stands farther from the row under it than each of the lines over it from the next, by a tenth of a line height
/// at least, as the reader tells line spacings apart - a head set in its own block, as a paragraph stands apart from
/// the next: »Gross / carrying« over »Customer relationships | 6,276«, 15 points under lines 11 apart, »Estimated /
/// Fair Value after / Hypothetical / Change in Prices«. The head's lines are the rows over its end that the reader
/// takes for the head by how they look or by words over numbers (head_rows), from the end up as long as the line over
/// stands at the line spacing, with no rule between, and in the columns alone: a line with a cell over several
/// columns - a group head centred on a run of columns, »Year Ended December 31,« - ends the head's lines, also where
/// the cell was set in one column of the run, for it stands as well centred on its own column: »Dev Set« over the five
/// columns of tasks, joined to »MRPC«, the middle one, and »Income quintile« to »3rd«, »Involvement of pupils in« to
/// »Production of / materials« - a cell centred on a run of two cells or more of the line under it, over which no other
/// cell of its line stands. A cell with a column's head over it is a line of that head, though it stands centred on a
/// run: »average« under »Weighted-«, over the middle one of three columns set as wide. A line with text only over the
/// first column ends them too, a title over the stub (»Depopulated Claims« over »Year«), and so does a line with a
/// bullet alone in a cell, one mark that is no letter, digit or currency (»($)« is a head): it begins an item of a
/// list, and two items stood as one row, their bullets »• / •« in one cell beside both items' lines. Two lines that
/// have a cell in every column or a number over a number are rows. The summary compensation head over seven lines,
/// »Change in / Pension Value / and Nonqualified / Deferred / Compensation / Earnings / ($)« over its column, stood as
/// seven rows, a word or two each. joinable: the rows that may join (no formula in them).
pub fn head_lines(rows: Vec<(Rw, Vec<Field>)>, joinable: &[bool], horizontals: &[Rule]) -> Vec<(Rw, Vec<Field>)> {
    let n = rows.len();
    let width = rows.first().map_or(0, |r| r.1.len());
    if n < 4 || width < 2 || rows.iter().any(|r| r.1.len() != width) {
        return rows;
    }
    let mut by_y: Vec<Rule> = horizontals.to_vec();
    by_y.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    let boxes = |k: usize| -> Vec<Bx> { rows[k].0.r().cells.iter().flat_map(|c| c.r().boxes.clone()).collect() };
    // the heights of the rules between row k and the row under it: under the lowest baseline of k, over the highest
    // of the row under
    let between = |k: usize| -> Vec<f64> {
        let (a, b) = (boxes(k), boxes(k + 1));
        if a.is_empty() || b.is_empty() {
            return vec![];
        }
        let (hi, lo) = (py::min_of(a.iter().map(|x| x.baseline())), py::max_of(b.iter().map(|x| x.baseline())));
        let (x0, x1) = (py::min_of(a.iter().chain(&b).map(|x| x.x())), py::max_of(a.iter().chain(&b).map(|x| x.rt())));
        let mut ys: Vec<f64> = horizontals.iter().filter(|r| lo < r.0 && r.0 < hi && overlaps(r.1, r.2, x0, x1)).map(|r| r.0).collect();
        py::sort_floats(&mut ys);
        ys.dedup();
        ys
    };
    // every cell of row k with text has a rule under it, from its left to its right (rule_across)
    let underlined = |k: usize| -> bool {
        let ys = between(k);
        let cells: Vec<Blk> = rows[k].0.r().cells.iter().filter(|c| c.has_boxes() && !cell_text(c).is_empty()).cloned().collect();
        !ys.is_empty() && !cells.is_empty() && cells.iter().all(|c| {
            let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
            ys.iter().any(|&y| crate::regions::rule_across(y, c.x(), c.rt(), lh, &by_y).is_some())
        })
    };
    let spanned = |k: usize| rows[k].1.iter().any(|f| matches!(f, Field::Left | Field::Up));
    let filled = |k: usize| -> Vec<bool> { rows[k].1.iter().map(|f| f.truthy()).collect() };
    let numbers = |k: usize| -> Vec<bool> {
        rows[k].1.iter().map(|f| matches!(f, Field::Text(t) if crate::heads::number(&crate::heads::plain(t)))).collect()
    };
    let heads: HashSet<usize> = crate::heads::head_rows(&rows, horizontals).into_iter().collect();
    let texts = |k: usize| -> Vec<Blk> { rows[k].0.r().cells.iter().filter(|c| c.has_boxes() && !cell_text(c).is_empty()).cloned().collect() };
    // a cell of row k is a bullet alone: the row is an item of a list
    let marked = |k: usize| texts(k).iter().any(|c| {
        let ws: Vec<crate::layout::Wd> = c.r().boxes.iter().flat_map(|x| x.r().words.clone()).collect();
        let t: Vec<char> = ws.first().map(|w| w.r().text.chars().collect()).unwrap_or_default();
        ws.len() == 1 && t.len() == 1 && !unicode::isalnum(t[0]) && unicode::category(t[0]) != "Sc" && crate::write::list_marker(&ws[0])
    });
    // a cell of row j stands centred on a run of two cells or more of the row under it, k, over which no other cell of
    // its row stands, and under nothing of one column of the run in the row over it: it may head the run
    let heads_run = |j: usize, k: usize| -> bool {
        let (cj, ck) = (texts(j), py::sorted_by_key(texts(k), |c| c.x()));
        let over: Vec<Blk> = if j > 0 { texts(j - 1) } else { vec![] };
        cj.iter().any(|c| {
            let (mid, lh) = ((c.x() + c.rt()) / 2.0, py::max_of(c.r().boxes.iter().map(|b| b.lh())));
            (0..ck.len()).any(|f| (f + 1..ck.len()).any(|l| {
                let (x0, x1) = (ck[f].x(), py::max_of(ck[f..=l].iter().map(|d| d.rt())));
                ((x0 + x1) / 2.0 - mid).abs() <= lh / 2.0
                    && !cj.iter().any(|d| !identical(Some(d), Some(c)) && overlaps(d.x(), d.rt(), x0, x1))
                    && !over.iter().any(|d| overlaps(d.x(), d.rt(), c.x(), c.rt()) && d.rt() - d.x() < x1 - x0)
            }))
        })
    };
    // the line j over the line under it, k, is a line of the same head row
    let joins = |j: usize, k: usize| -> bool {
        let (fj, fk) = (filled(j), filled(k));
        let (nj, nk) = (numbers(j), numbers(k));
        let (bj, bk) = (boxes(j), boxes(k));
        if !heads.contains(&j) || !joinable[j] || spanned(j) || marked(j) || bj.is_empty() || !between(j).is_empty() {
            return false;
        }
        let lh = py::median(bj.iter().map(|x| x.lh()));
        let close = py::min_of(bj.iter().map(|x| x.baseline())) - py::max_of(bk.iter().map(|x| x.baseline())) <= WIDE * lh;
        // a text in the first column set larger than all of the line under it is not joined with it, it can be the table's
        // title: »Note 18: Supplemental
        // Information« over »2002 | 2001 | 2000«. Where the cells of the two lines that lie over each other begin at the
        // same place, it is a name with a smaller line under it: »Anlægsnr.« over »Jf. nr. på kloakplan«
        let first = fj[0].then(|| texts(j).into_iter().min_by(|a, b| a.x().total_cmp(&b.x()))).flatten();
        if first.is_some_and(|c| py::min_of(c.r().boxes.iter().map(|x| x.lh())) > py::max_of(bk.iter().map(|x| x.lh())) + EDGE_NOISE * lh) {
            let below = texts(k);
            let mut both = texts(j).into_iter().filter_map(|c| below.iter().find(|d| overlaps(c.x(), c.rt(), d.x(), d.rt())).map(|d| (d.x() - c.x()).abs())).peekable();
            if both.peek().is_none() || both.any(|d| d > EDGE_NOISE * lh) {
                return false;
            }
        }
        close && fj[1..].iter().any(|&f| f) && !(fj.iter().all(|&f| f) && fk.iter().all(|&f| f))
            && !(0..width).any(|m| nj[m] && nk[m]) && !heads_run(j, k)
    };
    // the distance from row k's lowest baseline down to the highest of the row under it, in line heights of row i
    let step = |k: usize, i: usize| -> Option<f64> {
        let (a, b, c) = (boxes(k), boxes(k + 1), boxes(i));
        if a.is_empty() || b.is_empty() || c.is_empty() {
            return None;
        }
        let lh = py::median(c.iter().map(|x| x.lh()));
        let d = py::min_of(a.iter().map(|x| x.baseline())) - py::max_of(b.iter().map(|x| x.baseline()));
        if lh > 0.0 && d > 0.0 { Some(d / lh) } else { None }
    };
    let mut out: Vec<(Rw, Vec<Field>)> = vec![];
    let mut taken = 0;
    for i in 1..n - 2 {
        if i < taken || !heads.contains(&i) || !joinable[i] || spanned(i) || marked(i) || filled(i).iter().filter(|&&f| f).count() < 2 {
            continue;
        }
        // the head ends over its rule, or over the air under it: the last row taken for the head, i, stands farther
        // from the row under it than its lines stand from each other
        let ruled = underlined(i) && !underlined(i + 1);
        let air = if ruled || heads.contains(&(i + 1)) { None } else { step(i, i) };
        if !ruled && air.is_none() {
            continue;
        }
        let mut a = i;
        while a > taken && joins(a - 1, a) && air.is_none_or(|g| step(a - 1, i).is_some_and(|s| s + SPACING_STEP <= g)) {
            a -= 1;
        }
        if a == i {
            continue;
        }
        out.extend(rows[taken..a].iter().cloned());
        let cells: Vec<Blk> = (a..=i).flat_map(|k| rows[k].0.r().cells.clone()).collect();
        let fields: Vec<Field> = (0..width).map(|m| {
            let lines: Vec<String> = (a..=i).filter_map(|k| match &rows[k].1[m] {
                Field::Text(t) if !t.is_empty() => Some(t.clone()),
                _ => None,
            }).collect();
            Field::Text(lines.join("<br>"))
        }).collect();
        out.push((Row::new(cells), fields));
        taken = i + 1;
    }
    out.extend(rows[taken..].iter().cloned());
    out
}

/// A cell's text without its tags, a sign of its own or not (signs_joined).
fn bare(t: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in t.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").trim().to_string()
}

/// The cell is a currency sign alone (»$«, »€«).
/// The cell holds no letter and no digit: a sign set apart from its number (»$«, »%«), a leader's dot.
fn marks_only(t: &str) -> bool {
    !bare(t).chars().any(unicode::isalnum)
}

pub fn currency(t: &str) -> bool {
    let b = bare(t);
    !b.is_empty() && b.chars().all(|c| c.is_whitespace() || unicode::category(c) == "Sc")
}

/// The cell is a year and nothing else, the name of a column of a year's values: four digits from 1900 to 2099
/// (»2006«).
pub fn year(t: &str) -> bool {
    let b = bare(t);
    b.len() == 4 && b.chars().all(|c| c.is_ascii_digit()) && (b.starts_with("19") || b.starts_with("20"))
}

/// Thousands as a unit, three zeros after a currency's sign, an apostrophe or both: »$’000«, »€000«, »'000«.
fn thousands(t: &str) -> bool {
    let z = t.trim_start_matches(|c: char| "'’‘`´".contains(c) || unicode::category(c) == "Sc");
    z.len() < t.len() && z.trim_end_matches(|c: char| "'’s".contains(c)) == "000"
}

/// A date's day before its year: one or two digits and a comma, »31,«.
fn day(t: &str) -> bool {
    t.strip_suffix(',').is_some_and(|d| (1..=2).contains(&d.len()) && d.chars().all(|c| c.is_ascii_digit()))
}

/// A year, or years apart from each other by a dash, a slash or »vs.«: »2013-2012«.
pub fn years(t: &str) -> bool {
    let b = bare(t);
    let parts: Vec<&str> = b.split(|ch: char| !ch.is_ascii_digit()).filter(|p| !p.is_empty()).collect();
    !parts.is_empty() && parts.iter().all(|p| year(p)) && b.chars().all(|ch| ch.is_ascii_digit() || " -–—/.vs".contains(ch))
}

/// A date in digits, or its month and year: groups of digits with the same sign between them, a slash, a dash or a
/// point, one or two digits in each but the year's four (»07/01/2014«, »12/2013«, »2015-06-01«, »01.06.15«). Two
/// groups are a date where one is a year and no point stands between them.
fn dated(t: &str) -> bool {
    let b = bare(t);
    let b = b.trim();
    let signs: Vec<char> = b.chars().filter(|c| !c.is_ascii_digit()).collect();
    let groups: Vec<&str> = b.split(|c: char| !c.is_ascii_digit()).collect();
    let years = groups.iter().filter(|g| year(g)).count();
    signs.first().is_some_and(|s| "/-‐–.".contains(*s) && signs.iter().all(|c| c == s) && (groups.len() == 3 || groups.len() == 2 && years == 1 && *s != '.'))
        && years <= 1 && groups.iter().all(|g| year(g) || (1..=2).contains(&g.len()))
}

/// The cell is a value a currency can be the unit of: digits, or a dash for none, and no letter (»14,806«,
/// »(1,124)«, »—«).
fn amount(t: &str) -> bool {
    let b = bare(t);
    !b.is_empty() && !b.chars().any(unicode::isalpha)
        && (b.chars().any(|c| c.is_ascii_digit()) || b.chars().all(|c| c.is_whitespace() || "‐-–—―−".contains(c)))
}

/// The cell is a value (amount), be it a dash with its currency or an amount with a note after it: »$—«, »9,540 (a)«.
fn valued(t: &str) -> bool {
    let b = bare(t);
    let b = b.trim_start_matches(|c: char| c.is_whitespace() || unicode::category(c) == "Sc");
    let note = b.strip_suffix(')').and_then(|b| b.rfind('(').map(|at| (&b[..at], &b[at + 1..])));
    amount(b) || note.is_some_and(|(value, mark)| mark.chars().count() <= 2 && amount(value))
}

/// A currency is the unit of the value it is set with, and says nothing alone: a column of a table whose own
/// cells - those that cover it alone - are each a currency sign or empty, one sign at least, and that no cell under
/// its first sign covers alone over several rows, is no column. Each of its signs stands in the cell of the value beside it in its row:
/// the value after it where every sign has one (»$ 14,806«, where the page sets »$« flush left in the column and
/// the number flush right, a gap of air between them, and the head over both), otherwise the value before it where
/// every sign has one with no sign of its own and nothing after it (»15,003,535.64 €«). A cell that covers the column and the one the signs
/// join covers one column less, and a cell of the column over its first sign, no amount or a year, where the slot
/// after it is empty, is the head over a sign and its value, read into the sign's slot: it stands in the value's. A
/// sign beside no value - before a form's blank, beside a unit's name - stays where it is.
///
/// Two columns are one, too, where a sign of the one stands beside its value in the other and no row has text in both
/// but a sign and its value: the amounts of one column, read as »$ | 784« in one row and as »$(183)« in the next, whose
/// text begins where the sign does. Each row's text stands in the one column. Where a row has a text in each - two
/// years' values, a head for each - they are two columns.
pub fn signs_joined(rows: Vec<Option<Vec<Field>>>) -> Vec<Option<Vec<Field>>> {
    let mut rows = rows;
    let mut c = 0;
    loop {
        let width = rows.iter().flatten().map(|r| r.len()).max().unwrap_or(0);
        if c >= width {
            break;
        }
        fn own(r: &[Field], c: usize) -> Option<&String> {
            match r.get(c) {
                Some(Field::Text(t)) if r.get(c + 1) != Some(&Field::Left) => Some(t),
                _ => None,
            }
        }
        let signed: Vec<usize> = (0..rows.len()).filter(|&n| rows[n].as_ref().is_some_and(|r| own(r, c).is_some_and(|t| currency(t)))).collect();
        // a cell of the column with text that is no sign stands over the sign and the value beside it where the slot
        // beside it is empty: the head over both, read into the sign's slot (»Appropriated Funds« over »$ |
        // 11,684,724«) - over the first sign of the column, and no amount itself (the column of one part of a table can
        // be the values' of another: »100.0 %« over »$ | 50,650«). A year names the column it heads, as words do:
        // »2006« over »$ | 5« and »2005« over »$ | 9«, each centred over its sign and value
        let empty = |r: &[Field], j: usize| matches!(r.get(j), Some(Field::Text(t)) if bare(t).is_empty());
        let top = signed.first().copied().unwrap_or(0);
        let head = |n: usize, r: &[Field]| n < top && own(r, c).is_some_and(|t| !amount(t) || year(t)) && empty(r, c + 1);
        let all_own = rows.iter().enumerate().all(|(n, r)| r.as_ref().is_none_or(|r| {
            own(r, c).is_none_or(|t| bare(t).is_empty() || currency(t) || head(n, r)) && (r.get(c) != Some(&Field::Up) || n < top || r.get(c + 1) == Some(&Field::Left))
        }));
        let text = |r: &Vec<Field>, j: usize| match r.get(j) {
            Some(Field::Text(t)) => Some(t.clone()),
            _ => None,
        };
        // a row whose signs stand after their values: each right after an amount with no sign of its own, and the last of
        // them the last text of the row, »1 000 | € | 1 000 | €«
        let trails = |r: &[Field]| {
            let said: Vec<&String> = r.iter().filter_map(|f| match f { Field::Text(t) if !bare(t).is_empty() => Some(t), _ => None }).collect();
            let plain = |t: &String| amount(t) && !bare(t).chars().any(|ch| unicode::category(ch) == "Sc");
            said.last().is_some_and(|t| currency(t)) && said.iter().enumerate().all(|(i, t)| !currency(t) || i > 0 && plain(said[i - 1]))
        };
        let right = signed.iter().all(|&n| { let r = rows[n].as_ref().unwrap(); text(r, c + 1).is_some_and(|t| amount(&t)) && !trails(r) });
        let left = c > 0 && signed.iter().all(|&n| {
            let r = rows[n].as_ref().unwrap();
            text(r, c - 1).is_some_and(|t| amount(&t) && !bare(&t).chars().any(|ch| unicode::category(ch) == "Sc")) && r.get(c + 1).is_none_or(|f| matches!(f, Field::Text(t) if bare(t).is_empty()))
        });
        let filled = |f: Option<&Field>| matches!(f, Some(Field::Text(t)) if !bare(t).is_empty());
        let pair = |r: &Vec<Field>| !trails(r) && text(r, c).is_some_and(|t| currency(&t)) && text(r, c + 1).is_some_and(|t| amount(&t));
        let one = c + 1 < width && rows.iter().flatten().any(&pair) && rows.iter().flatten().all(|r| match (r.get(c), r.get(c + 1)) {
            (Some(Field::Up), b) => b == Some(&Field::Left) || !filled(b) && b != Some(&Field::Up),
            (a, b) if filled(a) => pair(r) || b == Some(&Field::Left) || b.is_none() || matches!(b, Some(Field::Text(_))) && !filled(b),
            _ => true,
        });
        // a value alone in the first of the two columns moves into the next one. The cell over it that ends at the first
        // column (Left there, and not in the next) goes on over the next one with it - »2006« over »$ | 195«, whose
        // »195« stands in the column of the signs of the table over it. Where another text stands over the next column on
        // that line, the value would come under a head that is not its own: they are two columns there
        let unsigned = |t: &String| amount(t) && !bare(t).chars().any(|ch| unicode::category(ch) == "Sc");
        let alone = |r: &Vec<Field>| own(r, c).is_some_and(&unsigned) && !filled(r.get(c + 1)) && r.get(c + 1) != Some(&Field::Up);
        let mut reach: Vec<usize> = vec![];
        let mut apart = false;
        if one {
            for m in (0..rows.len()).filter(|&m| rows[m].as_ref().is_some_and(&alone)) {
                // the heads over the first column that end there. A row with an amount in it is values, no heads, and a
                // text that begins in the table's first column is a label
                let over = (0..m).rev().filter_map(|n| rows[n].as_ref().map(|r| (n, r)))
                    .take_while(|(_, r)| own(r, c).is_none_or(|t| bare(t).is_empty() || currency(t) || amount(t)))
                    .filter(|(_, r)| r.get(c) == Some(&Field::Left) && r.get(c + 1) != Some(&Field::Left))
                    .filter(|(_, r)| !r.iter().any(|f| matches!(f, Field::Text(t) if amount(t) && !year(t))))
                    .filter(|(_, r)| r[1..c].iter().any(|f| *f != Field::Left));
                // a head that has its amount in the row already, in a column before, has no other here; the heads over
                // one that has none stand over it, and over other columns too
                let has = |r: &Vec<Field>| (0..c).rev().take_while(|&j| j + 1 == c || r[j + 1] == Field::Left)
                    .any(|j| matches!(rows[m].as_ref().unwrap().get(j), Some(Field::Text(t)) if amount(t)));
                for (n, r) in over.skip_while(|(_, r)| has(r)) {
                    apart |= filled(r.get(c + 1));
                    if !reach.contains(&n) { reach.push(n) }
                }
            }
        }
        let one = one && !apart;
        if !one && (signed.is_empty() || !all_own || !(right || left)) {
            c += 1;
            continue;
        }
        let heads: Vec<bool> = rows.iter().enumerate().map(|(n, r)| r.as_ref().is_some_and(|r| head(n, r))).collect();
        for (n, r) in rows.iter_mut().enumerate() {
            let Some(r) = r else { continue };
            if c >= r.len() {
                continue;
            }
            let f = r.remove(c);
            match f {
                Field::Left if one && reach.contains(&n) => {
                    if c < r.len() { r[c] = Field::Left } else { r.push(Field::Left) }
                }
                // a cell over this column and the next: it begins in the next one now
                Field::Text(t) if r.get(c) == Some(&Field::Left) => r[c] = Field::Text(t),
                // a cell over the rows above and this one: it reaches down in the value's slot, where that is free
                Field::Up if r.get(c).is_some_and(|f| *f == Field::Left || f.empty()) => r[c] = Field::Up,
                // a cell over the sign and its value, the slot beside it empty: it stands in the value's slot
                Field::Text(t) if heads[n] && right => r[c] = Field::Text(t),
                // the one text of the row in the two columns
                Field::Text(t) if one && !bare(&t).is_empty() && !filled(r.get(c)) => {
                    if c < r.len() { r[c] = Field::Text(t) } else { r.push(Field::Text(t)) }
                }
                Field::Text(t) if currency(&t) => {
                    if right || one {
                        if let Field::Text(v) = &mut r[c] {
                            *v = format!("{} {}", t, v);
                        }
                    } else if let Field::Text(v) = &mut r[c - 1] {
                        *v = format!("{} {}", v, t);
                    }
                }
                _ => {}
            }
        }
    }
    rows
}

/// Tables side by side, each in its own frame, read as one table: the rules drawn across the rows run from the left
/// edge of the table to a gutter and begin again after it to its right edge, two on each side at least, and no rule
/// crosses that gutter - »Website | Tweets« and »Website | Total Visits«, two boxed tables whose rows stood on one
/// baseline and were read as one table of four columns, each row a pair of unrelated sites. The table is cut there into
/// two, the left read first, as layout columns are; no cell stands across the cut, and each side has two rows of two
/// cells at least, with labels of its own in its first column, or the two sides share no rows. A rule broken at every
/// gutter - a line under each head - runs from no edge, and cuts nothing. A box drawn around a side is its frame, the
/// straight lines of its top and its bottom rules from an edge to the gutter (page_parts) - not the box around a curve,
/// as the dotted circles behind a table, which cut it into two tables of half rows: the ten articles of a newspaper
/// page, each a head over a box with a photo and its text in two columns, two boxes side by side down the page, were
/// read as one table, each row the heads or the texts of two articles.
///
/// A rule that runs from an edge to the gutter and stops there, while the rows on the other side go on past it with no
/// rule between them, closes one side alone: the two sides are two tables, even where a rule drawn under heads that
/// stand on one line crosses the gutter. The appendices of Chinese research reports set two or four tables in two
/// columns, each with its own head and labels, from one sheet whose stream writes the rows across both: the balance
/// sheet's head ruled under on the left where the profit and loss account goes on beside it, the profit and loss
/// account's last row on the left where the ratios go on; each row a row of each, a head in the middle of the other
/// table.
pub fn framed_apart(parts: Vec<Part>, horizontals: &[Rule]) -> Vec<Part> {
    let mut out: Vec<Part> = vec![];
    for d in parts {
        let t = match &d {
            Part::Table(t) if !t.r().slots.as_ref().is_some_and(|s| !s.is_empty()) && t.r().rows.len() >= 2 => t.clone(),
            _ => {
                out.push(d);
                continue;
            }
        };
        let cells: Vec<Blk> = t.r().rows.iter().flat_map(|r| r.r().cells.clone()).collect();
        let boxes = boxes_in(&cells);
        if boxes.is_empty() || !cells.iter().all(|c| c.has_boxes()) {
            out.push(d);
            continue;
        }
        let lh = py::median(boxes.iter().map(|b| b.lh()).collect::<Vec<_>>());
        let (x0, x1) = (py::min_of(cells.iter().map(|c| c.x())), py::max_of(cells.iter().map(|c| c.rt())));
        let (y0, y1) = (py::min_of(cells.iter().map(|c| c.bottom())), py::max_of(cells.iter().map(|c| c.top())));
        let rules: Vec<&Rule> = horizontals.iter().filter(|r| y0 - lh <= r.0 && r.0 <= y1 + lh && r.2 > x0 && r.1 < x1).collect();
        let cut = t.r().gutters.iter().copied().find(|&(lo, hi)| {
            let crossed = rules.iter().any(|r| r.1 < lo && r.2 > hi);
            let left = rules.iter().filter(|r| r.1 <= x0 + lh && lo - lh <= r.2 && r.2 <= hi).count();
            let right = rules.iter().filter(|r| r.2 >= x1 - lh && lo <= r.1 && r.1 <= hi + lh).count();
            let m = (lo + hi) / 2.0;
            // a rule from an edge to the gutter whose other side's rows go on past it: a row of the other side - two
            // cells of it at least - over it and one under it, and no rule reaching that side between them. A head word
            // alone over the stub is no row: the line under the group heads »test-dev« and »test-std« ends at the
            // stub's gutter, with »image« over it
            let one_sided = rules.iter().any(|r| {
                let to_gutter = r.1 <= x0 + lh && lo - lh <= r.2 && r.2 <= hi;
                let from_gutter = r.2 >= x1 - lh && lo <= r.1 && r.1 <= hi + lh;
                if !(to_gutter || from_gutter) {
                    return false;
                }
                let rows: Vec<(f64, f64)> = t.r().rows.iter().filter_map(|row| {
                    let cs: Vec<Blk> = row.r().cells.iter().filter(|c| if to_gutter { c.x() >= m } else { c.rt() <= m }).cloned().collect();
                    (cs.len() >= 2).then(|| (py::min_of(cs.iter().map(|c| c.bottom())), py::max_of(cs.iter().map(|c| c.top()))))
                }).collect();
                let over = rows.iter().map(|&(b, _)| b).filter(|&b| b >= r.0).fold(f64::INFINITY, f64::min);
                let under = rows.iter().map(|&(_, t)| t).filter(|&t| t <= r.0).fold(f64::NEG_INFINITY, f64::max);
                over.is_finite() && under.is_finite()
                    && !rules.iter().any(|s| under <= s.0 && s.0 <= over && if to_gutter { s.2 > hi } else { s.1 < lo })
            });
            // each side a table of its own: two rows of two cells at least, and labels of its own - its first column
            // holds words in most of them (the right half of one table drawn in two frames holds only its values) - or
            // the two sides share no rows, each a key of its own, numbers as they may be. The rows of one table are the
            // rows of all its columns, what is written on them and the rules drawn between them: where each side has
            // rows of its own - two at least where it has two cells and the other side none - or each side has rules of
            // its own - two at least from its outer edge across it, at a height where the other side has none within
            // half a line - its rows are not the other's. The model years and their factors in the box beside the
            // deductible factors, a row of the sheet's on every line both boxes stand on, run on where the deductibles
            // have the space between their groups, and the deductibles go on under »Prior«; the class differentials are
            // ruled into groups a row above the groups of the territories' base rates beside them. The labels of one
            // table have neither: the values of a balance sheet have rows of their own, the totals and the head, and
            // rules of their own, those over the totals, where the labels beside them have none. Rows of its own on one
            // side and rules of its own on the other are one table's: the changes in stockholders' equity, many rows
            // with nothing in the last column, which alone is ruled over its totals
            let mine = |left: bool| t.r().rows.iter().filter(|r| {
                let cs = &r.r().cells;
                cs.iter().filter(|c| (c.rt() <= m) == left).count() >= 2 && cs.iter().all(|c| (c.rt() <= m) == left)
            }).count();
            let across = |r: &Rule, left: bool| if left { r.1 <= x0 + lh && r.2 <= m } else { r.2 >= x1 - lh && r.1 >= m };
            let ruled = |left: bool| rules.iter().filter(|r| across(r, left)).filter(|r| {
                !rules.iter().any(|s| (across(s, !left) || s.1 < lo && s.2 > hi) && (s.0 - r.0).abs() <= lh / 2.0)
            }).count();
            let apart = mine(true) >= 2 && mine(false) >= 2 || ruled(true) >= 2 && ruled(false) >= 2;
            let side = |left: bool| {
                let rows: Vec<Vec<Blk>> = t.r().rows.iter().map(|r| r.r().cells.iter().filter(|c| (c.rt() <= m) == left).cloned().collect::<Vec<_>>())
                    .filter(|cs| cs.len() >= 2).collect();
                let labelled = rows.iter().filter(|cs| cell_text(&cs[0]).chars().any(unicode::isalpha)).count();
                rows.len() >= 2 && (2 * labelled > rows.len() || apart)
            };
            (one_sided || !crossed && left >= 2 && right >= 2) && cells.iter().all(|c| c.rt() <= m || c.x() >= m) && side(true) && side(false)
        });
        let Some((lo, hi)) = cut else {
            out.push(d);
            continue;
        };
        let m = (lo + hi) / 2.0;
        let passes = t.r().passes;
        for side in [true, false] {
            let mut table: Option<Tb> = None;
            for r in &t.r().rows {
                let cs: Vec<Blk> = r.r().cells.iter().filter(|c| (c.rt() <= m) == side).cloned().collect();
                if cs.is_empty() {
                    continue;
                }
                let row = Row::new(cs);
                match &table {
                    None => table = Some(Table::of(row, passes)),
                    Some(tb) => tb.w().add(row),
                }
            }
            if let Some(tb) = table {
                out.push(Part::Table(tb));
            }
        }
    }
    out
}

/// The table of a drawn grid (grid_tables) with the heads that stand over the grid's top rule: the rules draw the rows,
/// and the names of the columns stand over them, outside the drawing - »Primary Inorganics | Specialty Inorganics |
/// Lithium Metal/Ion Battery Materials | Organometallics | Intermediates« over a grid of crosses. The parts right before
/// the table (out) are its heads where each of their cells is plain text between two neighbouring column lines, and no
/// value; where each stands right over the grid or over the head under it in its column, no farther than HALFWAY times
/// its height; where they stand over two columns or more - or, alone, in the middle over the first row's cell in its
/// column and set as it is, with no rule between them, the first line of a head whose other lines the grid has; and where nothing else stands
/// beside them within the grid's width. A text over the first column with nothing beside it is a title, and no head,
/// and so are names side by side over one column. A line of names with wide air between them at the column lines is cut
/// there (split_cell). The lines of one column's head are one cell.
fn drawn_heads(out: &mut Vec<Part>, t: &Tb, after: &[Blk], horizontals: &[Rule]) {
    let (x_, used, slots, rows) = {
        let t = t.r();
        let (Some(x), Some(u), Some(s)) = (t.columns.clone(), t.used.clone(), t.slots.clone()) else { return };
        (x, u, s, t.rows.clone())
    };
    let own: Vec<Blk> = rows.iter().flat_map(|r| r.r().cells.clone()).filter(|c| c.has_boxes()).collect();
    if x_.len() < 3 || slots.is_empty() || own.is_empty() {
        return;
    }
    let lh = |b: &Blk| py::max_of(b.r().boxes.iter().map(|x| x.lh()));
    let top = py::max_of(own.iter().map(|c| c.top()));
    let column = |c: &Blk| -> Option<usize> {
        let k: Vec<(f64, f64, f64, f64)> = c.r().boxes.iter().map(glyph_box).collect();
        let (l, r) = (py::min_of(k.iter().map(|b| b.0)), py::max_of(k.iter().map(|b| b.2)));
        let tol = lh(c) / 10.0;
        (0..x_.len() - 1).find(|&i| x_[i] - tol <= l && r <= x_[i + 1] + tol)
    };
    let name = |c: &Blk| {
        let b = c.r();
        b.frame.is_none() && b.formula.is_none() && !b.boxes.is_empty() && !b.footer && !b.header
            && b.boxes.iter().all(|x| x.r().turned == 0.0 && !x.r().formula_box && !x.r().garbled
                && x.r().words.iter().any(|w| w.r().text.chars().any(unicode::isalpha) || year(&w.r().text)))
    };
    let level = |a: &Blk, b: &Blk| py::min(a.top(), b.top()) - py::max(a.bottom(), b.bottom()) >= py::min(lh(a), lh(b)) / 2.0;
    let cells_of = |p: &Part| -> Vec<Blk> {
        match p {
            Part::Block(b) => vec![b.clone()],
            Part::Row(r) => r.r().cells.clone(),
            Part::Table(t) => t.r().rows.iter().flat_map(|r| r.r().cells.clone()).collect(),
        }
    };
    // (the part, the column, the cell), the nearest part first
    let mut heads: Vec<(usize, usize, Blk)> = vec![];
    let mut k = out.len();
    while k > 0 && !matches!(&out[k - 1], Part::Table(h) if h.r().slots.as_ref().is_some_and(|s| !s.is_empty())) {
        let cs: Vec<Blk> = cells_of(&out[k - 1]).into_iter().flat_map(|c| {
            if !name(&c) || column(&c).is_some() {
                return vec![c];
            }
            let tol = lh(&c) / 10.0;
            let lines: Vec<G2> = x_[1..x_.len() - 1].iter().map(|x| (x - tol, x + tol)).collect();
            split_cell(&c, &lines, &vec![None; x_.len() - 1])
        }).collect();
        let at: Vec<Option<usize>> = cs.iter().map(|c| if name(c) { column(c) } else { None }).collect();
        if at.iter().any(|a| a.is_none()) {
            break;
        }
        k -= 1;
        heads.extend(cs.into_iter().zip(at).map(|(c, a)| (k, a.unwrap(), c)));
    }
    // from the first of them that stands apart, none is a head
    loop {
        let apart = heads.iter().filter(|(_, i, c)| {
            let under = py::max_of(heads.iter().filter(|(_, j, o)| i == j && !identical(Some(c), Some(o)) && o.top() < c.top()).map(|h| h.2.top()).chain([top]));
            let air = c.bottom() - under;
            air > HALFWAY * lh(c) || air < -lh(c) / 2.0 || *i == 0 && !heads.iter().any(|(_, j, o)| *j > 0 && level(c, o))
        }).map(|h| h.0).max();
        let Some(p) = apart else { break };
        heads.retain(|h| h.0 > p);
    }
    let columns: std::collections::BTreeSet<usize> = heads.iter().map(|h| h.1).collect();
    let Some(k) = heads.iter().map(|h| h.0).min() else { return };
    if columns.len() < 2 {
        let first = &heads[0];
        let under = used.iter().position(|u| *u == first.1).and_then(|p| slots[0][p].cell().cloned()).filter(|c| c.has_boxes());
        let mid = |b: &Blk| (b.x() + b.rt()) / 2.0;
        let key = |b: &Blk| crate::parts::style_key(&b.r().boxes[0].r());
        let ruled = |u: &Blk| horizontals.iter().any(|&(y, lo, hi)| u.top() - lh(u) / 2.0 < y && y < first.2.bottom() + lh(&first.2) / 2.0 && overlaps(lo, hi, u.x(), u.rt()));
        if first.1 == 0 || !under.is_some_and(|u| !ruled(&u) && (mid(&u) - mid(&first.2)).abs() <= lh(&first.2) / 2.0 && key(&u) == key(&first.2)) {
            return;
        }
    }
    if heads.iter().any(|(_, i, c)| heads.iter().any(|(_, j, o)| i == j && !identical(Some(c), Some(o)) && level(c, o))) {
        return;
    }
    let beside = |o: &Blk| o.x() < x_[x_.len() - 1] && x_[0] < o.rt() && heads.iter().any(|h| level(o, &h.2));
    if out[..k].iter().flat_map(&cells_of).chain(after.iter().cloned()).any(|o| o.has_boxes() && beside(&o)) {
        return;
    }
    out.truncate(k);
    let mut all: Vec<usize> = used.iter().copied().chain(columns.iter().copied()).collect();
    all.sort();
    all.dedup();
    let head: Vec<Slot> = all.iter().map(|i| {
        let mut bs: Vec<Bx> = heads.iter().filter(|h| h.1 == *i).flat_map(|h| h.2.r().boxes.clone()).collect();
        bs.sort_by(|a, b| b.top().total_cmp(&a.top()));
        if bs.is_empty() { Slot::Empty } else { Slot::Cell(block_of(bs)) }
    }).collect();
    // a column the grid leaves empty, under a cell of it over several columns, is the cell's
    let widened = |s: &Vec<Slot>| -> Vec<Slot> {
        let mut out: Vec<Slot> = all.iter().map(|i| used.iter().position(|u| u == i).map_or(Slot::Empty, |p| s[p].clone())).collect();
        for p in (0..out.len().saturating_sub(1)).rev() {
            if !used.contains(&all[p]) && matches!(out[p + 1], Slot::Left) {
                out[p] = Slot::Left;
            }
        }
        out
    };
    let row = Row::new(head.iter().filter_map(|c| c.cell().cloned()).collect());
    let new: Vec<Vec<Slot>> = std::iter::once(head).chain(slots.iter().map(widened)).collect();
    let mut tw = t.w();
    tw.slots = Some(new);
    tw.used = Some(all);
    tw.rows = std::iter::once(row).chain(rows).collect();
}

/// The parts with each table's head in it. A table's columns are known when its rows are read, and not before, so
/// its head is found from the table, upwards: the lines right over it that stand over its columns and name them.
///
/// Such a line is plain text read right before the table. It begins right of the first column's end - a column of
/// currency signs set apart is its values', and no first column - and ends within the table; it stands over a column
/// right of the first, and over several it stands centred on them, within WIDE times its height, or centred on all the
/// columns right of the first, within its height. Or it stands in the
/// first column, with a line over the other columns over it, or beside it where those are words: it names that
/// column or the rows under it - numbers beside a line in the first column are a row of values.
///
/// It is no line of values - digits and no letter, years apart, which name columns; it is set no larger than the
/// table's largest line; it is no paragraph, whose lines begin at the same place and are not centred on one another;
/// and no cell's text, which over one column begins where the column's cells begin and is set as they are. Nothing
/// that is not taken with it stands beside it at its height within the table's width: a line with other text beside
/// it is that text's. It stands no further over what is under it - a row of the table, a line of the head - than
/// HALFWAY times the height of the table's lines. Lines side by side in one column have more columns than the table:
/// from the lowest such line up, nothing is its head. And from the top, a line alone at its height in the table's
/// middle is the table's title or its caption.
///
/// A list has no head: its markers stand alone in its first column; and a marker alone - a bullet, »a)«, »1.« - is
/// no cell of a head, unless it is the mark of a note, which stands in the cell of the text it follows. A block whose lines stand over columns of their
/// own - their middles in different columns, or one of them cut at a gutter - is a row a line, each line judged as a
/// line of its own; the rows of the head are its levels, each block as many rows up as blocks stand under it. The
/// table's columns are its rows': where a row would be written otherwise with the head over it than without, the
/// lines are not its head.
pub fn heads_over(parts: Vec<Part>, verticals: &[Rule], horizontals: &[Rule], fills: &[FillBox]) -> Vec<Part> {
    let mut out: Vec<Part> = vec![];
    let all: Vec<Part> = parts.clone();
    for (n, d) in parts.into_iter().enumerate() {
        let t = match &d {
            Part::Table(t) if !t.r().slots.as_ref().is_some_and(|s| !s.is_empty()) && t.r().rows.len() >= 2 => t.clone(),
            Part::Table(t) if t.r().slots.is_some() && t.r().rows.len() >= 2 => {
                let after: Vec<Blk> = all[n + 1..].iter().flat_map(|p| match p {
                    Part::Block(b) => vec![b.clone()],
                    Part::Row(r) => r.r().cells.clone(),
                    Part::Table(t) => t.r().rows.iter().flat_map(|r| r.r().cells.clone()).collect(),
                }).collect();
                drawn_heads(&mut out, t, &after, horizontals);
                out.push(d);
                continue;
            }
            _ => {
                out.push(d);
                continue;
            }
        };
        let rows: Vec<Rw> = t.r().rows.clone();
        let mut g_: Vec<G2> = vec![];
        for r in py::sorted_by_key(rows.iter().cloned(), |r| -(r.r().cells.len() as i64)) {
            let gs: Vec<G2> = r.r().gutters().into_iter().filter(|&(lo, hi)| lo < hi).collect();
            g_ = merge(&g_, &gs);
        }
        g_.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
        let all: Vec<Blk> = rows.iter().flat_map(|r| r.r().cells.clone()).collect();
        if g_.is_empty() || all.is_empty() {
            out.push(d);
            continue;
        }
        let ng = g_.len();
        let (x0, x1, top) = (py::min_of(all.iter().map(|c| c.x())), py::max_of(all.iter().map(|c| c.rt())), py::max_of(all.iter().map(|c| c.top())));
        let lh = |b: &Blk| py::max_of(b.r().boxes.iter().map(|x| x.lh()));
        // side by side: on each other's lines, by half a line's height or more. Lines set closer than their font is tall
        // reach into each other, »Average« over »Price«, and stand one over the other
        let level_with = |a: &Blk, b: &Blk| py::min(a.top(), b.top()) - py::max(a.bottom(), b.bottom()) >= py::min(lh(a), lh(b)) / 2.0;
        let (tall, largest) = (py::median(all.iter().map(&lh)), py::max_of(all.iter().map(&lh)));
        // each column's slot between its gutters, and the extent of the cells that stand in it
        let slots: Vec<G2> = (0..ng + 1).map(|m| (if m > 0 { g_[m - 1].1 } else { x0 }, if m < ng { g_[m].0 } else { x1 })).collect();
        let ext: Vec<Option<G2>> = slots.iter().map(|&(lo, hi)| {
            let own: Vec<&Blk> = all.iter().filter(|c| lo <= c.x() && c.rt() <= hi).collect();
            (!own.is_empty()).then(|| (py::min_of(own.iter().map(|c| c.x())), py::max_of(own.iter().map(|c| c.rt()))))
        }).collect();
        // the extent of each column's values: a column of signs alone holds none
        let vals: Vec<Option<G2>> = slots.iter().zip(&ext).map(|(&(lo, hi), &e)| {
            e.filter(|_| !all.iter().filter(|c| lo <= c.x() && c.rt() <= hi).all(|c| {
                let t = cell_text(c);
                currency(&t) || marks_only(&t)
            }))
        }).collect();
        let slot_at = |m: f64| g_.iter().filter(|&&(lo, hi)| (lo + hi) / 2.0 < m).count();
        let slot = |b: &Blk| slot_at((b.x() + b.rt()) / 2.0);
        // a list is tabular, its markers alone in its first column - each row's first cell a marker (list_marker, or
        // one character: »o«): the line over it is no head of its items
        let marks: Vec<Blk> = rows.iter().filter(|r| r.r().cells.len() > 1).map(|r| r.r().cells[0].clone()).collect();
        if !marks.is_empty() && marks.iter().all(|c| {
            let ws: Vec<crate::layout::Wd> = c.r().boxes.iter().flat_map(|x| x.r().words.clone()).collect();
            ws.len() == 1 && (crate::write::list_marker(&ws[0]) || py::len(&ws[0].r().text) == 1)
        }) {
            out.push(d);
            continue;
        }
        // the first column: a column of currency signs set apart before it is its values', and no column
        let Some(s) = (0..ng).find(|&m| {
            let own: Vec<&Blk> = all.iter().filter(|c| slots[m].0 <= c.x() && c.rt() <= slots[m].1).collect();
            own.is_empty() || !own.iter().all(|c| currency(&cell_text(c)))
        }) else {
            out.push(d);
            continue;
        };
        let edge = g_[s];
        let text = |b: &Blk| {
            let b = b.r();
            b.frame.is_none() && b.formula.is_none() && !b.boxes.is_empty() && !b.footer && !b.header
                && b.boxes.iter().all(|x| x.r().turned == 0.0 && !x.r().formula_box && !x.r().garbled)
        };
        // a list's marker alone - a bullet, »a)«, »1.« - is no cell of a head: it begins an item
        let marker = |b: &Blk| {
            let ws: Vec<crate::layout::Wd> = b.r().boxes.iter().flat_map(|x| x.r().words.clone()).collect();
            ws.len() == 1 && {
                let w = ws[0].r();
                crate::write::plain_bullet(&w.text) || crate::records::yes(w.raw.as_ref().unwrap().r().drawn)
                    || w.text.chars().any(unicode::isalnum) && crate::write::list_marker(&ws[0])
            }
        };
        // the blocks of a part
        let blocks_of = |p: &Part| -> Vec<Blk> {
            match p {
                Part::Block(b) => vec![b.clone()],
                Part::Row(r) => r.r().cells.clone(),
                Part::Table(t) => t.r().rows.iter().flat_map(|r| r.r().cells.clone()).collect(),
            }
        };
        // a note's mark, or several of them, »(3) (4)«: right after a text on its line, »(Provision)« and the raised
        // »(1)«, or centred under a text as its next line, »(b)« under »Act Zone Status«. It begins no item: it is that
        // text's
        let marks = |b: &Blk| b.r().boxes.iter().all(|x| x.r().words.iter().all(|w| w.r().text.chars().any(unicode::isalnum) && crate::write::list_marker(w)));
        let follows = |o: &Blk, b: &Blk| {
            let h = lh(b);
            let last = py::max_of(o.r().boxes.iter().filter(|x| py::min(x.top(), b.top()) - py::max(x.baseline(), b.bottom()) >= h / 2.0).map(|x| x.rt()).chain([f64::NEG_INFINITY]));
            (b.x() - last).abs() <= lh(o)
                || (o.bottom() - b.top()).abs() <= h / 2.0 && ((o.x() + o.rt()) / 2.0 - (b.x() + b.rt()) / 2.0).abs() <= h / 2.0
        };
        let texts: Vec<Blk> = out.iter().flat_map(&blocks_of).filter(|b| text(b) && !marker(b) && !marks(b)).collect();
        let note = |b: &Blk| text(b) && marks(b) && texts.iter().any(|o| follows(o, b));
        let above = |b: &Blk| text(b) && !marker(b) && b.bottom() > top - lh(b) / 2.0;
        // the columns right of the first that a line from x to r stands over
        let run_of = |x: f64, r: f64| -> Vec<usize> { (s + 1..ng + 1).filter(|&m| ext[m].is_some_and(|e| overlaps(x, r, e.0, e.1))).collect() };
        // the columns right of the first as a whole: from where the first of them begins to where the last ends
        let whole: Option<G2> = (s + 1..ng + 1).filter_map(|m| ext[m]).fold(None, |a, e| Some(a.map_or(e, |a: G2| (a.0, e.1))));
        // a line over them: over several, centred on them, and so where it ends past the table - a name wider than the
        // values of the last column stands centred on it. Or centred on them all, within its height, its text within
        // them: a unit line or a group head over all the values - »(In thousands)« centred over the four levels and
        // their totals, its text over the middle two, »Year Ended December 31, 2017« over the six companies' columns
        let names = |x: f64, r: f64, h: f64| {
            let ms = run_of(x, r);
            let (Some(&f), Some(&l)) = (ms.first(), ms.last()) else { return false };
            let mid = (x + r) / 2.0;
            let off = (mid - (ext[f].unwrap().0 + ext[l].unwrap().1) / 2.0).abs();
            let all = whole.is_some_and(|(a, b)| (mid - (a + b) / 2.0).abs() <= h && a <= x && r <= b);
            x > edge.0 && (ms.len() < 2 && r <= x1 + h || off <= WIDE * h || all)
        };
        // a line in the gutter between two columns, over neither, names the nearer of them where that one has no other text
        // at the line's height over it and the other has: »（23E）«, set left of the narrow numbers 1.0 and 1.1 of its
        // column, beside the »（22A）« that stands over the column before
        let in_gutter = |b: &Blk| {
            let Some(right) = (s + 1..ng + 1).find(|&m| ext[m].is_some_and(|e| b.rt() <= e.0)) else { return false };
            let Some(left) = (s + 1..right).rev().find(|&m| ext[m].is_some_and(|e| e.1 <= b.x())) else { return false };
            let headed = |m: usize| texts.iter().any(|o| !identical(Some(o), Some(b)) && level_with(o, b) && ext[m].is_some_and(|e| overlaps(o.x(), o.rt(), e.0, e.1)));
            let (near, far) = if ext[right].unwrap().0 - b.rt() <= b.x() - ext[left].unwrap().1 { (right, left) } else { (left, right) };
            run_of(b.x(), b.rt()).is_empty() && !headed(near) && headed(far)
        };
        // where the table ends on the right: its last values, or the rules drawn across all of it, which can go on past
        // them - »Millions of yen« stands over a rule that ends with the rule under »March 31 | 2011 | 2010«
        let foot = py::min_of(all.iter().map(|c| c.bottom()));
        let drawn_right = horizontals.iter().filter(|r| foot - tall <= r.0 && r.0 <= top + tall && r.1 <= x0 + tall && r.2 >= x1).map(|r| r.2).fold(x1, f64::max);
        // a head with a rule of its own under it, wider than its text and with no other text over it (rule_under), stands
        // over the columns the rule is drawn over: »Capacity«, in the middle of its rule, ends left of the numbers set at
        // the rule's right end, and »2014« stands over one of the two columns under its rule and not over the other. A
        // rule that begins in the first column is a border of the table. And the lines right over that head, within its
        // rule and in its middle or at its edge, are the same head's: »Average Seating« over »Capacity«, »December 31,«
        // over »2011« set right. Not a line with others beside it over the rule: »4. kvt.«, »2. kvt.« and »3. kvt.« over
        // »Sæsonkorrigeret realvækst« are the heads of columns of their own
        let own_ruled = |b: &Blk| -> Option<G2> {
            let own: HashSet<u64> = b.r().boxes.iter().map(|x| x.id()).collect();
            let beside: Vec<Blk> = texts.iter().filter(|o| !o.r().boxes.iter().all(|x| own.contains(&x.id())) && level_with(o, b)).cloned().collect();
            rule_under(b, &beside, horizontals).filter(|&(lo, hi)| lo > edge.0 && hi <= drawn_right + lh(b) && !run_of(lo, hi).is_empty())
        };
        // a rule is drawn between a text and one under it
        let ruled_between = |o: &Blk, b: &Blk| horizontals.iter().any(|&(y, lo, hi)| b.top() - lh(b) / 2.0 < y && y < o.bottom() + lh(b) / 2.0
            && o.bottom() - b.top() > -lh(b) / 2.0 && overlaps(lo, hi, b.x(), b.rt()));
        let right_over = |b: &Blk, o: &Blk| {
            let h = lh(o);
            let air = b.bottom() - o.top();
            let set = [(b.x() + b.rt()) / 2.0 - (o.x() + o.rt()) / 2.0, b.x() - o.x(), b.rt() - o.rt()];
            -h / 2.0 <= air && air <= HALFWAY * h && !ruled_between(b, o) && set.iter().any(|d| d.abs() <= h / 2.0)
        };
        let on_ruled = |b: &Blk, o: &Blk, rule: Option<G2>, peers: &[Blk]| {
            let h = lh(o);
            rule.is_some_and(|(lo, hi)| lo - h / 2.0 <= b.x() && b.rt() <= hi + h / 2.0 && right_over(b, o)
                && !peers.iter().any(|c| !identical(Some(c), Some(b)) && level_with(c, b) && overlaps(lo, hi, c.x(), c.rt())))
        };
        let ruled = |b: &Blk| own_ruled(b).is_some() || texts.iter().any(|o| on_ruled(b, o, own_ruled(o), &texts));
        // a column's cells begin at one place and are set alike: where, and how (style_key); None where they do not
        let set_as: Vec<Option<(f64, (Option<i64>, u8))>> = slots.iter().map(|&(lo, hi)| {
            let own: Vec<Bx> = all.iter().filter(|c| lo <= c.x() && c.rt() <= hi).flat_map(|c| c.r().boxes.clone()).collect();
            let first = own.first()?;
            let (x, key, h) = (first.x(), crate::parts::style_key(&first.r()), first.lh());
            (own.len() > 1 && own.iter().all(|b| (b.x() - x).abs() <= EDGE_NOISE * h && crate::parts::style_key(&b.r()) == key)).then_some((x, key))
        }).collect();
        // a line of values: digits and no letter, and not years, which name columns - nor the marks of notes, »(5)«
        // under »Percent Occupied« and »(1) (7)« under »2005«, or a date's day, »31,« under »December«, where the block
        // begins with words or a year. Nor the unit of the values, »$’000« under »2013«, or a number between words, a
        // line of their name: »Less Than / 12 / Months«
        let values = |b: &Blk| {
            let words = |x: &Bx| -> Vec<crate::layout::Wd> { x.r().words.clone() };
            let digit = |w: &crate::layout::Wd| w.r().text.chars().any(unicode::isdigit);
            let letter = |x: &Bx| words(x).iter().any(|w| w.r().text.chars().any(unicode::isalpha));
            let boxes = &b.r().boxes;
            let named = letter(&boxes[0]) || words(&boxes[0]).iter().all(|w| year(&w.r().text));
            boxes.iter().enumerate().any(|(i, x)| {
                let ws = words(x);
                let of_name = |w: &crate::layout::Wd| i > 0 && named && (crate::write::list_marker(w) || day(&w.r().text)
                    || letter(&boxes[0]) && boxes[i + 1..].iter().any(&letter)) || thousands(&w.r().text);
                ws.iter().any(&digit) && !letter(x) && !ws.iter().filter(|w| digit(w)).all(|w| year(&w.r().text) || of_name(w))
            })
        };
        // lines that all end at the same place: a head set right-aligned over its values, no line of it reaching over the
        // values of another column - »As of December 31, 2012« over two columns ends where »Estimated« under it does
        let set_right = |b: &Blk| b.r().boxes.iter().all(|x| b.rt() - x.rt() <= EDGE_NOISE * x.lh())
            && vals.iter().flatten().filter(|&&(lo, hi)| overlaps(b.x(), b.rt(), lo, hi)).count() < 2;
        // its lines stand over columns of their own: one is cut at a gutter, or their middles stand in different columns -
        // not where they are set right-aligned: the middle of »Unrealized«, longer than »Gross« and »Losses«, stands
        // over the currency signs before the values
        let lines_apart = |b: &Blk| {
            let boxes = &b.r().boxes;
            boxes.iter().any(|x| !set_right(b) && slot_at((x.x() + x.rt()) / 2.0) != slot_at((boxes[0].x() + boxes[0].rt()) / 2.0)
                || split_cell(&block_of(vec![x.clone()]), &g_, &vals).len() > 1)
        };
        // a line of it is cut at the table's gutters (split_cell): heads of columns of their own on one line
        let cut_apart = |b: &Blk| b.r().boxes.iter().any(|x| split_cell(&block_of(vec![x.clone()]), &g_, &vals).len() > 1);
        // names side by side: a line that ends past the table, its words apart by wide air that no gutter of the table
        // cuts it at, has a name over no column of the table - »Target Actual Status« over two columns of numbers and a
        // column of drawn squares
        let apart = |b: &Blk| split_cell(b, &g_, &vals).iter().any(|p| p.r().boxes.iter().any(|x| {
            let x = x.r();
            let pairs: HashSet<(u64, u64)> = x.words.windows(2).map(|w| (w[0].id(), w[1].id())).collect();
            x.line().r().gaps.iter().any(|g| g.r().wide && !g.r().group && pairs.contains(&(g.r().left.id(), g.r().right.id())))
        }));
        let stands_over = |b: &Blk| {
            if !above(b) || values(b) || b.rt() > x1 + lh(b) && apart(b) {
                return false;
            }
            let boxes = &b.r().boxes;
            // a head is set no larger than the table's largest line: a larger line over a table is its title
            if lh(b) > largest * (1.0 + EDGE_NOISE) {
                return false;
            }
            // a paragraph: lines that begin at the same place, in a block whose lines are not centred on one another -
            // unless a line of it is cut at the table's gutters: the heads of three columns on one line over the second
            // line of the first of them, »Improv- Avg. rank #wins« over »ability ↓«. Lines whose middles only stand
            // over different columns are a paragraph's: a title of two lines over a wide table. Nor are the lines of a
            // head set right-aligned a paragraph, two of them equally long by chance
            let mid = (b.x() + b.rt()) / 2.0;
            if boxes.iter().enumerate().any(|(i, x)| boxes[i + 1..].iter().any(|y| (x.x() - y.x()).abs() <= EDGE_NOISE * x.lh()))
                && boxes.iter().any(|x| ((x.x() + x.rt()) / 2.0 - mid).abs() > x.lh() / 2.0)
                && !set_right(b) && !cut_apart(b) {
                return false;
            }
            // a cell's text: over one column, it begins where the column's cells begin and is set as they are
            let ms = run_of(b.x(), b.rt());
            if ms.len() == 1 && set_as[ms[0]].is_some_and(|(x, key)| (b.x() - x).abs() <= EDGE_NOISE * lh(b) && crate::parts::style_key(&boxes[0].r()) == key) {
                return false;
            }
            if boxes.len() > 1 && lines_apart(b) {
                return boxes.iter().all(|x| names(x.x(), x.rt(), x.lh())) || ruled(b);
            }
            names(b.x(), b.rt(), lh(b)) || ruled(b) || in_gutter(b)
        };
        // a note's mark stands over the columns with its text
        let over = |b: &Blk| if note(b) { texts.iter().any(|o| follows(o, b) && stands_over(o)) } else { stands_over(b) };
        // in the first column: words that begin in it, or as far left of it as its rows are set in under them (WIDE), and
        // end before the next begins
        // words, or a year, which names its rows
        let lettered = |b: &Blk| b.r().boxes.iter().any(|x| x.r().words.iter().any(|w| w.r().text.chars().any(unicode::isalpha) || year(&w.r().text)));
        let first = |b: &Blk| above(b) && lettered(b) && !over(b) && b.rt() <= edge.1 && b.x() >= x0 - WIDE * lh(b) && b.x() <= edge.0;
        // what stands over the columns, part by part back from the table: a block, or a row or a table whose cells
        // all do - the head read as rows of its own
        let cells_of = |p: &Part| -> Option<Vec<Blk>> {
            match p {
                Part::Block(b) if over(b) || first(b) => Some(vec![b.clone()]),
                Part::Row(r) if r.r().cells.iter().all(|c| over(c) || first(c)) => Some(r.r().cells.clone()),
                Part::Table(h) if !h.r().slots.as_ref().is_some_and(|s| !s.is_empty()) => {
                    let cs: Vec<Blk> = h.r().rows.iter().flat_map(|r| r.r().cells.clone()).collect();
                    cs.iter().all(|c| over(c) || first(c)).then_some(cs)
                }
                _ => None,
            }
        };
        // with nothing else beside it at its height within the table's width - nothing of the parts that are not
        // taken with it: a line with other text beside it is that text's
        let mut k = out.len();
        while k > 0 && cells_of(&out[k - 1]).is_some() {
            k -= 1;
        }
        loop {
            let others: Vec<Blk> = out[..k].iter().flat_map(&blocks_of).filter(|b| b.has_boxes() && b.rt() > x0 && b.x() < x1).collect();
            let beside = |b: &Blk| others.iter().any(|o| level_with(o, b));
            match (k..out.len()).rev().find(|&i| blocks_of(&out[i]).iter().any(&beside)) {
                Some(i) => k = i + 1,
                None => break,
            }
        }
        let mut left: Vec<(usize, Vec<Blk>)> = (k..out.len()).map(|i| (i, cells_of(&out[i]).unwrap())).collect();
        let bottom = |u: &(usize, Vec<Blk>)| py::min_of(u.1.iter().map(|b| b.bottom()));
        left.sort_by(|a, b| bottom(a).partial_cmp(&bottom(b)).unwrap_or(std::cmp::Ordering::Equal));
        // one over the other up from the table's first row
        let mut chain: Vec<(usize, Blk)> = vec![];
        for u in left {
            let under = all.iter().chain(chain.iter().map(|(_, b)| b)).map(|c| c.top()).filter(|&y| y <= bottom(&u) + tall / 2.0);
            let air = bottom(&u) - py::max_of(under);
            if air > HALFWAY * tall {
                break;
            }
            chain.extend(u.1.into_iter().map(|b| (u.0, b)));
        }
        // its parts, and how high each stands: from its lowest line's foot to its highest line's top, and its lines' height
        let mut ups: Vec<(usize, f64, f64, f64)> = vec![];
        for (i, b) in &chain {
            match ups.iter_mut().find(|u| u.0 == *i) {
                Some(u) => *u = (u.0, py::min(u.1, b.bottom()), py::max(u.2, b.top()), py::max(u.3, lh(b))),
                None => ups.push((*i, b.bottom(), b.top(), lh(b))),
            }
        }
        // two parts beside each other: on each other's lines, by half a line's height or more
        let level = |u: &(usize, f64, f64, f64), v: &(usize, f64, f64, f64)| py::min(u.2, v.2) - py::max(u.1, v.1) >= py::min(u.3, v.3) / 2.0;
        // a line alone in its row takes the columns of what stands over it (lone_under), the head's where the head is
        // taken: it is the same row where it covers the columns it covered and more, or some of them - the unit line
        // first in the table covers all its value columns, and under the head it is the next line of the middle year -
        // not where it stands in others
        let alone = |r: &Option<Vec<Field>>| -> Option<String> {
            let said: Vec<&Field> = r.as_ref()?.iter().filter(|f| f.truthy()).collect();
            (said.len() == 1).then(|| said[0].mark())
        };
        let covers = |a: &Option<Vec<Field>>, b: &Option<Vec<Field>>| a.iter().flatten().zip(b.iter().flatten()).all(|(x, y)| y.empty() || !x.empty());
        let wider = |a: &Option<Vec<Field>>, b: &Option<Vec<Field>>| alone(a).is_some() && alone(a) == alone(b) && (covers(a, b) || covers(b, a));
        let mut before: Option<Vec<Option<Vec<Field>>>> = None;
        // the head reaches up as far as the table's rows keep their columns under it: where the whole chain would move
        // a cell of a row, the chain under its topmost line is the head, if the rows keep their columns under that -
        // the head read as a table of its own with »and | Other« cut where the values have no gutter, and under it the
        // unit line and the first row's name. The topmost line goes whole: the highest part, and every part beside it,
        // and beside those - the names of one line, set in one, two or three lines over one foot, »Other (a)« raised by
        // its note: not the names of the last three columns alone, the four before them in the table's head, nor
        // »NEECH« alone of the names
        let mut found: Option<(HashSet<usize>, Tb)> = None;
        let mut tried: Vec<(usize, f64, f64, f64)> = ups.clone();
        while !tried.is_empty() {
            let mut taken: Vec<(usize, Blk)> = chain.iter().filter(|(i, _)| tried.iter().any(|u| u.0 == *i)).cloned().collect();
            let mut line: Vec<(usize, f64, f64, f64)> = vec![*py::max_by_key(tried.iter(), |u| u.1).unwrap()];
            while let Some(u) = tried.iter().find(|u| !line.contains(u) && line.iter().any(|v| level(u, v))) {
                line.push(*u);
            }
            tried.retain(|u| !line.contains(u));
            // lines side by side in one column: from the lowest of them up, nothing is the table's head. A block with a
            // line cut at the table's gutters stands in no one column: »Improv- Avg. rank #wins« over »ability ↓«,
            // beside the »↓« under »Avg. rank«
            let beside = |a: &Blk, b: &Blk| slot(a) == slot(b) && level_with(a, b) && !cut_apart(a) && !cut_apart(b) && !note(a) && !note(b);
            let cut = py::min_of(taken.iter().enumerate().flat_map(|(i, (_, a))| {
                taken[i + 1..].iter().filter(|(_, b)| beside(a, b)).map(|(_, b)| py::min(a.bottom(), b.bottom())).collect::<Vec<_>>()
            }).chain([f64::INFINITY]));
            // lines at two heights or more that a leader's dots run after are rows and no head: from the lowest of them
            // up, nothing is - the five rows »Number of shares granted ..... 108,100 shares« of one table over the head of
            // the next. One such line alone is no evidence
            let led: Vec<f64> = taken.iter().flat_map(|(_, b)| b.r().boxes.iter().filter(|x| crate::layout::leads(&x.r())).map(|x| x.baseline()).collect::<Vec<_>>()).collect();
            let lowest = py::min_of(led.iter().copied().chain([f64::INFINITY]));
            let cut = if led.iter().any(|y| y - lowest > tall / 2.0) { py::min(cut, lowest) } else { cut };
            // a part is taken whole, or not at all
            let lost: HashSet<usize> = taken.iter().filter(|(_, b)| b.top() > cut).map(|(i, _)| *i).collect();
            taken.retain(|(i, _)| !lost.contains(i));
            loop {
                // the lines over the other columns beside it are words - numbers beside a line in the first column are
                // a row of values - or none stands beside it and one stands over it; from the lowest line in the first
                // column that is not the head's up, nothing is
                let named = |b: &Blk| {
                    let side: Vec<&Blk> = taken.iter().map(|(_, v)| v).filter(|v| over(v) && !note(v) && level_with(v, b)).collect();
                    if side.is_empty() { taken.iter().any(|(_, v)| over(v) && v.bottom() > b.bottom()) } else { side.iter().all(|v| lettered(v)) }
                };
                let cut = py::min_of(taken.iter().filter(|(_, b)| !over(b) && !named(b)).map(|(_, b)| b.bottom()).chain([f64::INFINITY]));
                let lost: HashSet<usize> = taken.iter().filter(|(_, b)| b.top() > cut).map(|(i, _)| *i).collect();
                if lost.is_empty() {
                    break;
                }
                taken.retain(|(i, _)| !lost.contains(i));
            }
            // from the top: a line alone at its height in the table's middle, within its own height, is the table's
            // title or its caption, and not its head. The table is its values with the heads over its columns, which
            // can reach past them: »ISSUER REPURCHASES OF EQUITY SECURITIES« stands centred over the heads of five
            // columns, the last of which ends past its column of »--«. Lines in its first column are no heads over
            // columns: »Type choices, press Enter.« under the title of a screen
            loop {
                let Some((i, b)) = py::max_by_key(taken.iter(), |(_, b)| b.top()).cloned() else { break };
                let alone = !taken.iter().any(|(_, o)| !identical(Some(o), Some(&b)) && level_with(o, &b));
                let (lo, hi) = taken.iter().filter(|(_, o)| !identical(Some(o), Some(&b)) && over(o)).fold((x0, x1), |(l, h), (_, o)| (py::min(l, o.x()), py::max(h, o.rt())));
                if !(alone && ((b.x() + b.rt()) / 2.0 - (lo + hi) / 2.0).abs() <= lh(&b)) {
                    break;
                }
                taken.retain(|(j, _)| *j != i);
            }
            if !taken.iter().any(|(_, b)| over(b)) {
                break;
            }
            let gone: HashSet<usize> = taken.iter().map(|(i, _)| *i).collect();
            // a line with the heads of several columns is a cell each where one of them stands right over or under
            // another head: »Fiscal« over the »2010« of »2010 Target 2011«, »Net« over »Investment« in the table's first row. Where none does, the table's columns cut it
            let pieces: Vec<Blk> = taken.iter().flat_map(|(_, b)| b.r().boxes.iter().flat_map(|x| split_cell(&block_of(vec![x.clone()]), &g_, &vals)).collect::<Vec<_>>()).collect();
            let heads_of = |l: &Blk| -> Vec<Blk> {
                let ps = split_cell(l, &g_, &vals);
                if ps.len() > 1 && ps.iter().any(|p| pieces.iter().any(|t| right_over(t, p) || right_over(p, t)) || all.iter().any(|t| right_over(p, t))) { ps } else { vec![l.clone()] }
            };
            // a block whose lines stand over columns of their own is a row a line
            let mut cells: Vec<Blk> = vec![];
            for (_, b) in taken {
                let lines: Vec<Blk> = b.r().boxes.iter().map(|x| block_of(vec![x.clone()])).collect();
                if lines_apart(&b) {
                    cells.extend(lines.iter().flat_map(&heads_of));
                } else {
                    cells.push(b);
                }
            }
            // a note's mark stands in the cell of its text - or in a row of its own, where a rule is drawn between them:
            // »(a)«, »(b)« and »(c)« under the ruled heads of three columns
            let (notes, texts): (Vec<Blk>, Vec<Blk>) = cells.into_iter().partition(&note);
            cells = texts;
            for n in notes {
                match cells.iter_mut().find(|c| follows(c, &n) && !ruled_between(c, &n)) {
                    Some(c) => {
                        let boxes = c.r().boxes.iter().chain(n.r().boxes.iter()).cloned().collect();
                        *c = block_of(boxes);
                    }
                    None => cells.push(n),
                }
            }
            // the lines right over a head on its own rule stand in its cell, the nearest first - and with them the lines
            // beside them that stand so over the heads beside it: »Dividends« over »Declared« beside »Common Stock«
            // over the ruled »Market Price«
            let mut rules: Vec<Option<G2>> = cells.iter().map(&own_ruled).collect();
            let mut joined: Vec<(Blk, Blk)> = vec![];
            loop {
                let beside_joined = |b: &Blk, o: &Blk| joined.iter().any(|(l, h)| level_with(l, b) && level_with(h, o)) && right_over(b, o)
                    && !cells.iter().any(|c| !identical(Some(c), Some(b)) && level_with(c, b) && overlaps(o.x(), o.rt(), c.x(), c.rt())
                        || !identical(Some(c), Some(o)) && level_with(c, o) && overlaps(b.x(), b.rt(), c.x(), c.rt()));
                let Some((i, j)) = (0..cells.len()).flat_map(|i| (0..cells.len()).map(move |j| (i, j)))
                    .filter(|&(i, j)| i != j && rules[i].is_none() && (on_ruled(&cells[i], &cells[j], rules[j], &cells) || beside_joined(&cells[i], &cells[j])))
                    .min_by(|&(i, j), &(k, l)| (cells[i].bottom() - cells[j].top()).total_cmp(&(cells[k].bottom() - cells[l].top()))) else { break };
                joined.push((cells[i].clone(), cells[j].clone()));
                let boxes = cells[i].r().boxes.iter().chain(cells[j].r().boxes.iter()).cloned().collect();
                cells[j] = block_of(boxes);
                cells.remove(i);
                rules.remove(i);
            }
            // the rows of the head: each block as many rows up as blocks stand under it
            cells.sort_by(|a, b| a.bottom().partial_cmp(&b.bottom()).unwrap_or(std::cmp::Ordering::Equal));
            let mut level: Vec<usize> = vec![];
            for (i, c) in cells.iter().enumerate() {
                let under = (0..i).filter(|&j| cells[j].top() <= c.bottom() + lh(c) / 2.0);
                level.push(under.map(|j| level[j] + 1).max().unwrap_or(0));
            }
            let mut head: Vec<Rw> = vec![];
            for n in (0..=level.iter().copied().max().unwrap_or(0)).rev() {
                let row: Vec<Blk> = cells.iter().zip(&level).filter(|(_, l)| **l == n).map(|(c, _)| c.clone()).collect();
                head.push(Row::new(py::sorted_by_key(row, |c| c.x())));
            }
            let lines = head.len();
            let mut it = head.into_iter().chain(rows.iter().cloned());
            let tb = Table::of(it.next().unwrap(), t.r().passes);
            for r in it {
                tb.w().add(r);
            }
            // the table's columns are its rows': a head that would move a cell of a row stands over other columns
            // than the table's, and is not its head
            let before = before.get_or_insert_with(|| table_rows(&t, verticals, horizontals, fills));
            let after = table_rows(&tb, verticals, horizontals, fills);
            if after.len() != before.len() + lines || after[lines..].iter().zip(before.iter()).any(|(a, b)| a != b && !wider(a, b)) {
                continue;
            }
            found = Some((gone, tb));
            break;
        }
        let Some((gone, tb)) = found else {
            out.push(d);
            continue;
        };
        let mut i = 0;
        out.retain(|_| {
            i += 1;
            !gone.contains(&(i - 1))
        });
        out.push(Part::Table(tb));
    }
    out
}

/// x glyph height: a line that begins further in than the line over it by this or more is set in under it. Measured
/// over the test documents: of the labels that go on in the next row, 1 in 100 is set in by less than 0.39.
const SET_IN: f64 = 0.3;
/// x glyph height: a label's next line is set in no further than this (99 in 100 of them by 2.6 or less): what stands
/// further in under a line stands in a column of its own (»Publications« under »ADDITIONAL INFORMATION«).
const HANG: f64 = 3.0;

/// Numbered headings that stand one under the other, each a level under the one over it, are headings and no table: »6
/// | Results« over »6.1 | Machine Translation«, »1. | INDLEDNING« over »1.1 | Baggrund«, a chapter's heading over the
/// heading of its first section. Each row is a line of its own, as a numbered heading that stands alone is. A table
/// whose numbers go on at one level, »1 | 2 | 3«, is a table of numbered rows, and stays one. And a numbered heading in
/// bold under the items of a list, each begun by its marker alone (write::list_marker), ends the list: »2.2 | Fravalg
/// af modeller« under the two bullets before it was the list's last row, and the list a table.
pub fn numbered_heads(parts: Vec<Part>) -> Vec<Part> {
    // a cell's section number, its parts from the left: »6.1« is 6 and 1, »1.« is 1
    let words = |c: &Blk| -> String { c.r().boxes.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().text.clone()).collect::<Vec<_>>()).collect::<Vec<_>>().join(" ") };
    let number = |c: &Blk| -> Option<Vec<String>> {
        let t = words(c);
        let t = t.trim().trim_end_matches('.');
        let ns: Vec<String> = t.split('.').map(String::from).collect();
        (!t.is_empty() && ns.iter().all(|n| !n.is_empty() && n.chars().all(unicode::isdigit))).then_some(ns)
    };
    let heads = |t: &Table| -> bool {
        if t.slots.is_some() || t.rows.len() < 2 {
            return false;
        }
        let mut above: Option<Vec<String>> = None;
        for r in &t.rows {
            let cells = py::sorted_by_key(r.r().cells.clone(), |c| c.x());
            let [n, text] = &cells[..] else { return false };
            let Some(ns) = number(n) else { return false };
            if text.r().boxes.len() != 1 || words(text).trim().is_empty() {
                return false;
            }
            if above.as_ref().is_some_and(|a| ns.len() != a.len() + 1 || ns[..a.len()] != a[..]) {
                return false;
            }
            above = Some(ns);
        }
        true
    };
    // the words of a row's text, its cells after the first
    let text_words = |r: &Rw| -> Vec<crate::layout::Wd> {
        py::sorted_by_key(r.r().cells.clone(), |c| c.x()).iter().skip(1).flat_map(|c| c.r().boxes.iter().flat_map(|x| x.r().words.clone()).collect::<Vec<_>>()).collect()
    };
    let bold = |ws: &[crate::layout::Wd]| !ws.is_empty() && ws.iter().all(|w| crate::boundaries::is_bold(&w.r()));
    // the row is a numbered heading: a section number, and one line of text in bold
    let head_row = |r: &Rw| -> bool {
        let cells = py::sorted_by_key(r.r().cells.clone(), |c| c.x());
        let [n, text] = &cells[..] else { return false };
        number(n).is_some() && text.r().boxes.len() == 1 && bold(&text_words(r))
    };
    // the row is an item of a list: its first cell is a marker alone
    let item = |r: &Rw| -> bool {
        let cells = py::sorted_by_key(r.r().cells.clone(), |c| c.x());
        let ws: Vec<crate::layout::Wd> = cells.first().map(|c| c.r().boxes.iter().flat_map(|x| x.r().words.clone()).collect()).unwrap_or_default();
        cells.len() == 2 && ws.len() == 1 && crate::write::list_marker(&ws[0])
    };
    let mut out = vec![];
    for d in parts {
        match &d {
            Part::Table(t) if heads(&t.r()) => out.extend(t.r().rows.iter().cloned().map(Part::Row)),
            Part::Table(t) if t.r().slots.is_none() && t.r().rows.len() > 2 && {
                let rows = &t.r().rows;
                // set apart from the items by its bold: the last of a list of references set in bold is an item. And a
                // number that goes on from the last item's, »6.« after »5.«, is the list's next item, set in bold as
                // the agenda's point at hand
                let first = |r: &Rw| py::sorted_by_key(r.r().cells.clone(), |c| c.x()).into_iter().next();
                let next = || -> bool {
                    let (Some(a), Some(b)) = (first(&rows[rows.len() - 2]).and_then(|c| number(&c)), first(rows.last().unwrap()).and_then(|c| number(&c))) else { return false };
                    a.len() == b.len() && a[..a.len() - 1] == b[..b.len() - 1]
                        && a.last().unwrap().parse::<u64>().ok().zip(b.last().unwrap().parse::<u64>().ok()).is_some_and(|(x, y)| y == x + 1)
                };
                head_row(rows.last().unwrap()) && rows[..rows.len() - 1].iter().all(|r| item(r) && !bold(&text_words(r))) && !next()
            } => {
                let rows = t.r().rows.clone();
                let (items, last) = rows.split_at(rows.len() - 1);
                let list = Table::of(items[0].clone(), t.r().passes);
                for r in &items[1..] {
                    list.w().add(r.clone());
                }
                out.push(Part::Table(list));
                out.push(Part::Row(last[0].clone()));
            }
            _ => out.push(d),
        }
    }
    out
}

/// The parts, with a label that goes on in the next row of its table as one cell of that row: a row's label too long
/// for its column is broken, and its values stand by its last line - »Net cash provided by (used in) operating« alone
/// in its row, over »activities | $ (716,556) | $ 918,628 …«. The two were two rows, the values under a label that
/// names nothing. Where a table's rows stand further apart than the lines of a cell, the air tells them
/// (regions::row_lines); in a table set close it is the label's indentation: the next line is set in under the label's
/// first line (SET_IN, and no further than HANG), and the row after it stands back at the first line's place or further
/// out - nearer it than the line set in - or has no label, or the table ends. A heading over its rows has them all set
/// in alike: the second of them stands where the first does, and nothing is joined (»Current:« over »Federal« and
/// »State«). A heading over one row alone looks the same as a label over its next line; the label's line is full: the
/// first word of the next line would not have stood on it within the labels' column, which ends where the first gutter
/// of the table begins. And it ends with no colon (»Freight cars:« over »NS Rail«), is set as the next line is (size,
/// weight, slant: a heading over its row is often bold), stands no further from it than a line from the next (HALFWAY),
/// with no rule between them, and on the band the next line stands on, where bands are drawn under the rows. And stream
/// gives the lines together: it writes the next line right after the line, no word of the table between them (6 of
/// 4,086 pairs it does not; where the next line is a row of its own). The label's line is the last line of the cell
/// alone in its row; lines of that cell that stand as far in as the next row's label are next lines already - »Net
/// borrowings (repayments) under bank / credit facilities - maturities of 90 days or« over »less« - and the line they
/// are set in under is the label's first; where the cell has none, the row over it is asked, a label alone in its row
/// too. Each of the label's lines is full. The cell is taken whole, also with a heading over the label in it (»Changes
/// in the fiscal year: / Net changes in items other than stockholders' / equity in the fiscal year«). Measured over the
/// test documents and read as images: 72 of 72 pairs of these kinds are one label; without the full line 18 of 24 (the
/// others a heading over one row: a country over the date of its census), and those are left as they stand.
///
/// A next line that begins with a small letter says itself that it goes on from the line over it, »Net income
/// attributable to« over »noncontrolling interests | $ 12 …«: it need not be set in, the line over it need not be
/// full, and the lines may stand as far apart as the rows of the table do (step). Its look, stream, a rule and a colon
/// are asked as above; a band under one of the two is not, for bands are drawn under each line. It tells nothing in a
/// table where half of the labels or more begin with a small letter - running text read as a table, an index of terms
/// - nor where its first word has a capital in it, »pH«, nor where the label under it stands level with it and begins with a small letter too: »Earnings per share« over
/// »undiluted« and »diluted« is a heading over its rows.
pub fn labels_joined(parts: Vec<Part>, horizontals: &[Rule], fills: &[FillBox]) -> Vec<Part> {
    parts.into_iter().map(|d| {
        let t = match &d {
            Part::Table(t) if !t.r().slots.as_ref().is_some_and(|s| !s.is_empty()) && t.r().rows.len() >= 2 => t.clone(),
            _ => return d,
        };
        let rows: Vec<Rw> = t.r().rows.clone();
        let mut g_: Vec<G2> = vec![];
        for r in py::sorted_by_key(rows.iter().cloned(), |r| -(r.r().cells.len() as i64)) {
            let gs: Vec<G2> = r.r().gutters().into_iter().filter(|&(lo, hi)| lo < hi).collect();
            g_ = merge(&g_, &gs);
        }
        g_.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
        let Some(&(right, far)) = g_.first() else { return d };
        let plain = |b: &Blk| {
            let b = b.r();
            b.frame.is_none() && b.formula.is_none() && !b.footer && !b.header && b.reach.is_none()
                && b.boxes.iter().all(|x| x.r().turned == 0.0 && !x.r().formula_box && !x.r().garbled && !x.r().words.is_empty())
        };
        let said = |r: &Rw| -> Vec<Blk> { r.r().cells.iter().filter(|c| c.has_boxes() && !cell_text(c).is_empty()).cloned().collect() };
        // a row's label: its first cell, where it begins in the first column and is plain text
        let label = |r: &Rw| -> Option<Blk> { said(r).into_iter().next().filter(|c| c.x() < (right + far) / 2.0 && plain(c)) };
        let alone = |r: &Rw| said(r).len() == 1 && label(r).is_some();
        // a cell's lines from the top
        let lines = |c: &Blk| -> Vec<Bx> { py::sorted_by_key(c.r().boxes.iter().cloned(), |x| -x.baseline()) };
        // where stream writes each word of the table
        let written: Vec<usize> = rows.iter().flat_map(|r| r.r().cells.clone()).flat_map(|c| c.r().boxes.clone())
            .flat_map(|x| x.r().words.iter().map(|w| w.r().soi).collect::<Vec<_>>()).collect();
        let mut gone: HashSet<usize> = HashSet::default();
        let mut joined: HashMap<usize, Blk> = HashMap::default();
        let ends = |a: &Bx, ch: char| a.r().words.last().is_some_and(|w| w.r().text.trim_end().ends_with(ch));
        // stream writes the next line right after the line: no word of the table between the two
        let goes_on = |a: &Bx, b: &Bx| {
            let (Some(e), Some(s)) = (a.r().words.last().map(|w| w.r().soi), b.r().words.first().map(|w| w.r().soi)) else { return false };
            e < s && !written.iter().any(|&i| e < i && i < s)
        };
        // a label that begins with a small letter; in a table where most labels do, it tells nothing. A word with a
        // capital in it is written so wherever it stands, »pH«, »www.exampleCo.com«
        let small = |c: &Blk| lines(c)[0].r().words.first().is_some_and(|w| {
            let t = &w.r().text;
            t.chars().next().is_some_and(|ch| ch.is_lowercase()) && !t.chars().any(|ch| ch.is_uppercase())
        });
        let others: Vec<Blk> = (0..rows.len()).filter(|&n| n == 0 || !alone(&rows[n - 1])).filter_map(|n| label(&rows[n])).collect();
        let telling = 2 * others.iter().filter(|c| small(c)).count() < others.len();
        // how far the rows of the table stand from each other, most of them
        let mut steps: Vec<f64> = rows.windows(2).filter_map(|p| Some(lines(&label(&p[0])?).last()?.baseline() - lines(&label(&p[1])?)[0].baseline())).filter(|&s| s > 0.0).collect();
        steps.sort_by(f64::total_cmp);
        let step = steps.get(steps.len() / 2).copied().unwrap_or(0.0);
        for n in 1..rows.len() {
            let cells = said(&rows[n]);
            let Some(d) = label(&rows[n]).filter(|_| cells.len() >= 2 && alone(&rows[n - 1])) else { continue };
            let first = lines(&d)[0].clone();
            let lh = first.lh();
            if telling && small(&d) {
                let mut from = n - 1;
                while from > 0 && small(&label(&rows[from]).unwrap()) && alone(&rows[from - 1]) && !gone.contains(&(from - 1)) {
                    from -= 1;
                }
                let cs: Vec<Blk> = (from..n).map(|i| label(&rows[i]).unwrap()).chain([d.clone()]).collect();
                let sibling = rows.get(n + 1).and_then(&label).is_some_and(|e| small(&e) && (lines(&e)[0].x() - first.x()).abs() <= SET_IN * lh);
                let whole = cs.windows(2).all(|p| {
                    let (a, b) = (lines(&p[0]).pop().unwrap(), lines(&p[1])[0].clone());
                    let (hang, down) = (b.x() - lines(&p[0])[0].x(), a.baseline() - b.baseline());
                    -SET_IN * lh <= hang && hang <= HANG * lh && down <= f64::max(HALFWAY * lh, 1.1 * step) && !ends(&a, ':') && goes_on(&a, &b)
                        && crate::parts::style_key(&a.r()) == crate::parts::style_key(&b.r())
                        && !ruled_off(std::slice::from_ref(&p[0]), std::slice::from_ref(&p[1]), horizontals)
                });
                if whole && !sibling {
                    joined.insert(n, crate::parts::replaced(&d, cs.iter().flat_map(|c| c.r().boxes.clone()).collect()));
                    gone.extend(from..n);
                    continue;
                }
            }
            // the lines over it, from the row right over it up: the next lines already, as far in as it stands, and
            // the line they are set in under
            let (mut over, mut top, mut from) = (vec![], None, n);
            'up: while from > 0 && alone(&rows[from - 1]) && !gone.contains(&(from - 1)) {
                from -= 1;
                for x in lines(&label(&rows[from]).unwrap()).into_iter().rev() {
                    over.push(x.clone());
                    if (x.x() - first.x()).abs() > SET_IN * lh {
                        top = Some(x);
                        break 'up;
                    }
                }
            }
            let Some(top) = top else { continue };
            let hang = first.x() - top.x();
            // from the top down, each line and the one under it
            let chain: Vec<Bx> = over.iter().rev().cloned().chain([first.clone()]).collect();
            let full = |a: &Bx, b: &Bx| b.r().words.first().is_some_and(|w| a.rt() + (w.r().r - w.r().x) > right);
            let cs: Vec<Blk> = (from..n).map(|i| label(&rows[i]).unwrap()).chain([d.clone()]).collect();
            let after = rows.get(n + 1).and_then(&label).map(|e| lines(&e)[0].x());
            if !(SET_IN * lh < hang && hang <= HANG * lh)
                || after.is_some_and(|x| x >= first.x() - hang / 2.0)
                || chain.windows(2).any(|p| !full(&p[0], &p[1]) || !goes_on(&p[0], &p[1]) || ends(&p[0], ':') || p[0].baseline() - p[1].baseline() > HALFWAY * lh
                                        || crate::parts::style_key(&p[0].r()) != crate::parts::style_key(&p[1].r()))
                || cs.windows(2).any(|p| ruled_off(std::slice::from_ref(&p[0]), std::slice::from_ref(&p[1]), horizontals)
                                     || fills.iter().any(|f| on_fill(f, &p[0]) != on_fill(f, &p[1]))) {
                continue;
            }
            let boxes: Vec<Bx> = cs.iter().flat_map(|c| c.r().boxes.clone()).collect();
            joined.insert(n, crate::parts::replaced(&d, boxes));
            gone.extend(from..n);
        }
        if joined.is_empty() {
            return d;
        }
        let mut tb: Option<Tb> = None;
        for (n, r) in rows.iter().enumerate() {
            if gone.contains(&n) {
                continue;
            }
            let r = match joined.get(&n) {
                Some(b) => {
                    let old = label(r).unwrap();
                    Row::new(r.r().cells.iter().map(|c| if identical(Some(c), Some(&old)) { b.clone() } else { c.clone() }).collect())
                }
                None => r.clone(),
            };
            match &tb {
                None => tb = Some(Table::of(r, t.r().passes)),
                Some(x) => x.w().add(r),
            }
        }
        Part::Table(tb.unwrap())
    }).collect()
}

/// The parts, with a heading over a group of rows in a row of its own. A heading that stands as close over its first row
/// as that row's label over a next line is one block with it, »Non-current / Restricted cash | 5,474«, and the values
/// read as the heading's. The values stand level with the label's line. A line over it that ends with a colon ends the
/// heading, »Deferred: / Federal«, unless the next line goes on in small letters with a word that would not have stood on
/// it within the labels' column. Without a colon, the lines over the label's line are the heading where they look otherwise - in size, weight or colour - and the line looks as the whole label of another row with values
/// does. In a table where each row has its name over its description, no label is set as the description alone. And the
/// heading stands about as far over the line as a row over the next (HALFWAY): the two lines of an entry in an index,
/// »Consolidated Statements of Cash Flows / Years ended December 31, 2018«, stand far closer than its entries. A slant is
/// no other look: a name is often given in a second language in italics. A list's marker before the label, »c)«, stands
/// with the heading.
pub fn headings_apart(parts: Vec<Part>) -> Vec<Part> {
    parts.into_iter().map(|d| {
        let t = match &d {
            Part::Table(t) if !t.r().slots.as_ref().is_some_and(|s| !s.is_empty()) && t.r().rows.len() >= 2 => t.clone(),
            _ => return d,
        };
        let rows: Vec<Rw> = t.r().rows.clone();
        type Look = (Option<i64>, bool, Option<(u32, u32, u32)>);
        let look = |x: &Bx| -> Look {
            let (size, set) = crate::parts::style_key(&x.r());
            (size, set & 0b1100 != 0 && set & 0b0011 == 0, x.r().words.first().and_then(|w| w.r().colour))
        };
        let first = py::min_of(rows.iter().flat_map(|r| r.r().cells.iter().map(|c| c.x()).collect::<Vec<_>>()));
        let marker = |c: &Blk| c.r().boxes.len() == 1 && c.r().boxes[0].r().words.len() == 1 && crate::write::list_marker(&c.r().boxes[0].r().words[0]);
        // a row's label, its lines from the top, and the one line of it that all its values stand level with
        let read = |r: &Rw| -> Option<(Blk, Vec<Bx>, usize)> {
            let said: Vec<Blk> = r.r().cells.iter().filter(|c| c.has_boxes() && !cell_text(c).is_empty()).cloned().collect();
            let marked = said.len() > 2 && marker(&said[0]);
            let (d, values) = said[marked as usize..].split_first()?;
            let b = d.r();
            if values.is_empty() || !marked && d.x() > first + HANG * d.r().boxes[0].lh() || b.frame.is_some() || b.formula.is_some()
                || b.boxes.iter().any(|x| x.r().turned != 0.0 || x.r().garbled || x.r().words.is_empty()) {
                return None;
            }
            let lines = py::sorted_by_key(b.boxes.iter().cloned(), |x| -x.baseline());
            let k = lines.iter().position(|x| values.iter().all(|v| v.r().boxes.len() == 1 && (v.r().boxes[0].baseline() - x.baseline()).abs() <= x.lh() / 4.0))?;
            Some((d.clone(), lines, k))
        };
        let labels: Vec<Option<(Blk, Vec<Bx>, usize)>> = rows.iter().map(&read).collect();
        let right = py::max_of(labels.iter().flatten().map(|(d, _, _)| d.rt()).chain([first]));
        // the shortest step from a row's label to the next row's
        let step = labels.windows(2).filter_map(|p| Some(p[0].as_ref()?.1.last()?.baseline() - p[1].as_ref()?.1[0].baseline()))
            .filter(|&s| s > 0.0).fold(f64::INFINITY, f64::min);
        let mut tb: Option<Tb> = None;
        let mut add = |r: Rw| match &tb {
            None => tb = Some(Table::of(r, t.r().passes)),
            Some(x) => x.w().add(r),
        };
        let mut cut = false;
        for (n, r) in rows.iter().enumerate() {
            // the heading's lines are the first h of the label
            let heading = labels[n].as_ref().and_then(|(d, lines, k)| {
                let full = |a: &Bx, b: &Bx| b.r().words.first().is_some_and(|w| a.rt() + (w.r().r - w.r().x) > right);
                let colon = |x: &Bx| x.r().words.last().is_some_and(|w| w.r().text.trim_end().ends_with([':', '：']));
                let small = |x: &Bx| x.r().words.first().is_some_and(|w| w.r().text.chars().find(|&c| unicode::isalnum(c)).is_some_and(char::is_lowercase));
                let named = |ls: &[Bx]| ls.iter().any(|x| x.r().words.iter().any(|w| w.r().text.chars().any(unicode::isalpha)));
                if let Some(j) = (0..*k).rev().find(|&j| colon(&lines[j]) && !(small(&lines[j + 1]) && full(&lines[j], &lines[j + 1]))) {
                    return named(&lines[..j + 1]).then_some((d, lines, j + 1));
                }
                let own = look(&lines[*k]);
                (*k > 0 && named(&lines[..*k]) && step <= HALFWAY * (lines[*k - 1].baseline() - lines[*k].baseline())
                    && lines[..*k].iter().all(|x| look(x) != own) && lines[*k..].iter().all(|x| look(x) == own)
                    && labels.iter().enumerate().any(|(m, l)| m != n && l.as_ref().is_some_and(|(_, ls, _)| ls.iter().all(|x| look(x) == own))))
                    .then_some((d, lines, *k))
            });
            match heading {
                Some((d, lines, h)) => {
                    cut = true;
                    let (mut over, mut row) = (vec![], vec![]);
                    for c in r.r().cells.iter() {
                        if identical(Some(c), Some(d)) {
                            over.push(crate::parts::replaced(d, lines[..h].to_vec()));
                            row.push(crate::parts::replaced(d, lines[h..].to_vec()));
                        } else if c.x() < d.x() && c.has_boxes() && marker(c) {
                            over.push(c.clone());
                        } else {
                            row.push(c.clone());
                        }
                    }
                    add(Row::new(over));
                    add(Row::new(row));
                }
                None => add(r.clone()),
            }
        }
        if cut { Part::Table(tb.unwrap()) } else { d }
    }).collect()
}

/// The parts, with a line of running text that was cut over a table's columns as text before the table or after it:
/// »The $301 million increase in cash used … occurred | in 2024.« over »Capital expenditures«. A word space of the line
/// stood over the gutter between two columns, or under it, and the line was read as a row of the table. No space between
/// its cells is wider than the words of a line stand apart (HALFWAY times the page's word gap, or the line's own where it
/// is set wider), its cells hold letters and no numbers, and one of them begins, ends and is centred as no most of the
/// cells it shares its column with: a head set close to the next, »0 mode (GeV) | 1st KK exc. (GeV)«, stands as its
/// column does. It has more than two words to a cell - »customer_name | account_nbr | check_nbr« are heads - begins over
/// the table's first column, as text does, does not begin with a list's marker, and no line is drawn between its cells. Such rows are taken from the first
/// and from the last, and lines a line apart are one block. Where one row is left it is no table, and where none is, all
/// of it was text. Such a row between others, and one that goes on in a label set in under it, is a row of the table
/// with one cell: »Selected information for plans with | liability for service« over »to date in excess of plan assets«.
pub fn lines_apart(parts: Vec<Part>, verticals: &[Rule]) -> Vec<Part> {
    // the row's lines, each one box, where it is such a row
    let line_of = |r: &Rw, rows: &[Rw]| -> Option<Vec<Bx>> {
        let cells = r.r().cells.clone();
        if cells.len() < 2 || cells.iter().any(|c| !c.has_boxes() || turned(&c.r())) {
            return None;
        }
        let words: Vec<crate::layout::Wd> = cells.iter().flat_map(|c| c.r().boxes.clone()).flat_map(|b| b.r().words.clone()).collect();
        let first: Vec<crate::layout::Wd> = cells[0].r().boxes.iter().flat_map(|b| b.r().words.clone()).collect();
        let marker = first.len() == 1 && {
            let w = first[0].r();
            crate::write::plain_bullet(&w.text) || crate::records::yes(w.raw.as_ref().unwrap().r().drawn) || crate::write::list_marker(&first[0])
        };
        if marker || words.len() <= 2 * cells.len() {
            return None;
        }
        // where the second column begins, in the rows that begin at the table's left
        let lh = cells[0].r().boxes[0].lh();
        let others = || rows.iter().filter(|o| o.id() != r.id()).map(|o| o.r().cells.clone());
        let left = py::min_of(others().map(|o| o[0].x()));
        let second = others().filter(|o| o.len() > 1 && o[0].x() <= left + 2.0 * lh).map(|o| o[1].x()).fold(f64::INFINITY, f64::min);
        if cells[0].x() >= second {
            return None;
        }
        let said = |c: &Blk| c.r().boxes.iter().map(|b| b.r().text()).collect::<Vec<_>>().join(" ");
        if cells.iter().any(|c| { let t = said(c); crate::heads::number(&t) || !t.chars().any(char::is_alphabetic) }) {
            return None;
        }
        for (a, b) in cells.iter().zip(cells.iter().skip(1)) {
            let mut beside = false;
            for x in &a.r().boxes {
                for y in b.r().boxes.iter().filter(|y| y.r().line().id() == x.r().line().id()) {
                    beside = true;
                    let line = x.r().line();
                    let own: Vec<f64> = line.r().gaps.iter().filter(|g| !g.r().boundary).map(|g| g.r().width()).collect();
                    let own = if own.len() >= 3 { py::median(own) } else { 0.0 };
                    let (lo, hi) = (x.rt(), y.x());
                    let wide = line.r().gaps.iter().any(|g| {
                        let g = g.r();
                        g.boundary && g.lo >= lo - EDGE_NOISE && g.hi <= hi + EDGE_NOISE && g.width() > HALFWAY * py::max(g.ws, own)
                    });
                    let ruled = verticals.iter().any(|&(v, b, t)| v >= lo - EDGE_NOISE * x.lh() && v <= hi + EDGE_NOISE * x.lh() && b < x.baseline() + x.lh() && t > x.baseline());
                    if wide || ruled {
                        return None;
                    }
                }
            }
            if !beside {
                return None;
            }
        }
        // a cell that stands as its column does not
        let astray = cells.iter().skip(1).any(|c| {
            let lh = c.r().boxes[0].lh();
            let there: Vec<Blk> = others().flatten()
                .filter(|d| d.has_boxes() && overlaps(c.x(), c.rt(), d.x(), d.rt())).collect();
            let most = |f: &dyn Fn(&Blk) -> f64| 2 * there.iter().filter(|d| (f(d) - f(c)).abs() <= SET_IN * lh).count() > there.len();
            !most(&|b| b.x()) && !most(&|b| b.rt()) && !most(&|b| (b.x() + b.rt()) / 2.0)
        });
        if !astray {
            return None;
        }
        let mut lines: Vec<Vec<Bx>> = vec![];
        for b in cells.iter().flat_map(|c| c.r().boxes.clone()) {
            match lines.iter_mut().find(|l| l[0].r().line().id() == b.r().line().id()) {
                Some(l) => l.push(b),
                None => lines.push(vec![b]),
            }
        }
        let whole = lines.into_iter().map(|l| {
            let words = py::sorted_by_key(l.iter().flat_map(|b| b.r().words.clone()), |w| w.r().x);
            Rec::new(Box_ { words, id: next_id(), ..l[0].r().clone() })
        });
        Some(py::sorted_by_key(whole, |b| -b.baseline()))
    };
    // the lines of the rows, a block for those a line apart
    let text = |rows: Vec<Vec<Bx>>| -> Vec<Part> {
        let mut out: Vec<Vec<Bx>> = vec![];
        for r in rows {
            match out.last_mut() {
                Some(l) if { let b = l[l.len() - 1].clone(); b.baseline() - r[0].baseline() <= HALFWAY * b.lh() } => l.extend(r),
                _ => out.push(r),
            }
        }
        out.into_iter().map(|b| Part::Block(Rec::new(crate::blocks::Block::new(b)))).collect()
    };
    parts.into_iter().flat_map(|d| {
        let Part::Table(t) = &d else { return vec![d] };
        if t.r().slots.is_some() || t.r().passes {
            return vec![d];
        }
        let rows: Vec<Rw> = t.r().rows.clone();
        if rows.len() < 2 {
            return vec![d];
        }
        let mut lines: Vec<Option<Vec<Bx>>> = rows.iter().map(|r| line_of(r, &rows)).collect();
        if lines.iter().all(|l| l.is_none()) {
            return vec![d];
        }
        let mut n = lines.iter().take_while(|l| l.is_some()).count();
        // the last of them goes on in the row under it, a label alone that is set in
        if n > 0 && n < rows.len() {
            let last = lines[n - 1].as_ref().unwrap()[lines[n - 1].as_ref().unwrap().len() - 1].clone();
            let next = rows[n].r().cells.clone();
            if next.len() == 1 && next[0].has_boxes() {
                let b = next[0].r().boxes[0].clone();
                if b.x() - last.x() > SET_IN * last.lh() && last.baseline() - b.baseline() <= HALFWAY * last.lh() {
                    n -= 1;
                }
            }
        }
        let m = lines[n..].iter().rev().take_while(|l| l.is_some()).count();
        let after: Vec<Vec<Bx>> = lines.split_off(rows.len() - m).into_iter().flatten().collect();
        let within = lines.split_off(n);
        let mut out = text(lines.into_iter().flatten().collect());
        let left: Vec<Rw> = rows[n..].iter().zip(within).map(|(r, l)| match l {
            Some(b) => Row::new(vec![Rec::new(crate::blocks::Block::new(b))]),
            None => r.clone(),
        }).collect();
        match &left[..] {
            [] => {}
            [r] => out.push(match &r.r().cells[..] { [c] => Part::Block(c.clone()), _ => Part::Row(r.clone()) }),
            _ => {
                let tb = Table::of(left[0].clone(), false);
                for r in &left[1..] {
                    tb.w().add(r.clone());
                }
                out.push(Part::Table(tb));
            }
        }
        out.extend(text(after));
        out
    }).collect()
}

/// How many of a table's first rows stand over its upper edge: a rule drawn across all of the table, or the top of a
/// coloured field across all of it, with the names of the columns close under it. Where there is more than one such edge
/// the highest is asked. The rows over it are texts before the table: its title, »Table 2 / Tests for sorting.«, the unit
/// beside the title, »Interest Expense | in millions«, the paragraph or the running head over that. 0 where one of the
/// rows over the edge is not such a text.
///
/// The row of the names has three texts at least and is one of the three rows under the edge, with no amount in it or
/// between it and the edge after the first text of a row: under »BLUEVALUE RATES« come »AGE | Plan A | Plan C*«. The names
/// go on over three rows at most, until amounts come in the row under them, or a rule across the table that is not drawn
/// under the next row too. So the coloured rows of a table, every other one, are no edge: there the values begin.
///
/// A row over the edge is a text before the table where it is one text that begins at the left edge of the table, or in the
/// middle of all the table and not of the columns after the first; or two texts, the first at the left edge, the second to
/// the right edge of the table, over its last column alone, as a unit stands, or right after the first, »Table 4. |
/// Controller Pairing and Parameters«, and with no year at its end, »Fiscal year | 2014«. An amount is in none of them. A
/// row that begins over the other columns names them: »Options Outstanding | Options Exercisable«, »Year Ended December
/// 31,«.
fn over_edge(t: &Tb, horizontals: &[Rule], fills: &[FillBox]) -> usize {
    let all: Vec<Rw> = t.r().rows.clone();
    let cells = |r: &Rw| -> Vec<Blk> { r.r().cells.iter().filter(|c| c.has_boxes()).cloned().collect() };
    if all.len() < 4 || all.iter().any(|r| cells(r).is_empty() || r.r().cells.iter().any(|c| turned(&c.r()))) {
        return 0;
    }
    let lh = py::median(all.iter().flat_map(|r| cells(r)).map(|c| c.r().boxes[0].lh()).collect::<Vec<_>>());
    let (foot, head) = (|r: &Rw| py::min_of(cells(r).iter().map(|c| c.bottom())), |r: &Rw| py::max_of(cells(r).iter().map(|c| c.top())));
    let (x0, x1) = (py::min_of(all[1..].iter().flat_map(|r| cells(r)).map(|c| c.x())), py::max_of(all[1..].iter().flat_map(|r| cells(r)).map(|c| c.rt())));
    let edges: Vec<f64> = horizontals.iter().filter(|r| r.1 <= x0 + lh && r.2 >= x1 - lh).map(|r| r.0)
        .chain(fills.iter().filter(|f| f.0 <= x0 + lh && f.2 >= x1 - lh && all.iter().any(|r| cells(r).iter().all(|c| on_fill(f, c)))).map(|f| f.3)).collect();
    let last = all.len() - 1;
    let bottom = foot(&all[last]);
    let highest = edges.iter().copied().filter(|&y| y > bottom && y <= head(&all[0]) + lh).fold(f64::NEG_INFINITY, f64::max);
    let Some(n) = (1..last).find(|&n| highest <= foot(&all[n - 1]) + lh / 2.0 && highest >= head(&all[n]) - lh / 2.0) else { return 0 };
    let said = |c: &Blk| {
        let t = cell_text(c);
        !currency(&t) && (year(&t) || marks_only(&t) || !amount(&t) || c.r().boxes.iter().all(|x| x.r().words.iter().all(crate::write::list_marker)))
    };
    let Some(names) = (n..last.min(n + 3)).take_while(|&m| cells(&all[m]).iter().skip(1).all(&said)).find(|&m| cells(&all[m]).len() >= 3) else { return 0 };
    let across = |m: usize| horizontals.iter().any(|r| r.1 <= x0 + lh && r.2 >= x1 - lh && r.0 <= foot(&all[m]) + lh / 2.0 && r.0 >= head(&all[m + 1]) - lh / 2.0);
    let valued = |m: usize| cells(&all[m]).iter().skip(1).any(|c| !said(c));
    if !(names..last.min(names + 3)).take_while(|&m| m == names || !valued(m)).any(|m| valued(m + 1) || across(m) && (m + 2 > last || !across(m + 1))) {
        return 0;
    }
    let cs = cells(&all[names]);
    let middle = |c: &Blk, a: f64, b: f64, off: f64| ((c.x() + c.rt()) / 2.0 - (a + b) / 2.0).abs() <= off;
    let title = |r: &Rw| match &cells(r)[..] {
        [c] => said(c) && (c.x() <= x0 + lh || middle(c, x0, x1, lh / 2.0) && !middle(c, cs[1].x(), cs[cs.len() - 1].rt(), lh)),
        [c, d] => c.x() <= x0 + lh && said(c) && said(d) && (d.rt() >= x1 - lh || d.x() >= cs[cs.len() - 2].rt() || d.x() - c.rt() <= WIDE * lh) && !cell_text(d).split_whitespace().last().is_some_and(year),
        _ => false,
    };
    if all[..n].iter().all(title) { n } else { 0 }
}

/// The parts, with a text over a table's head as text before the table: »Note 3. Securities and Investments (Continued)«,
/// »This is a summary of options information:« and »Table 61. Select Field in Record Format« stood as the table's first
/// row, one filled cell with empty ones beside it, where the table begins close under them. The row stands over the head
/// (head_rows), which passes it over because it names no column: its one cell begins in the first column, or covers them
/// all. It is the table's own where the table is drawn around it - a rule from the table's left to its right over it, or
/// a band of colour it stands on and the head does not - and where it is the head's first cell written over two lines,
/// »(in millions, except per share amounts)« over »For the years ended December 31,«: over a cell of the head that
/// begins where it begins or is centred as it is, »Twelve Months« over »Ended December 31,«, no further from it than a
/// line from the next (HALFWAY). It is a head where the rule under it covers some of the columns, »Options Outstanding«
/// beside »Options Exercisable«. And it stands clear over the head: a text level with one of the head's cells is in the
/// head's row, »December 31, 2014« beside »Domestic / Offices«.
pub fn titles_apart(parts: Vec<Part>, verticals: &[Rule], horizontals: &[Rule], fills: &[FillBox]) -> Vec<Part> {
    let mut out: Vec<Part> = vec![];
    for d in parts {
        let Part::Table(t) = &d else {
            out.push(d);
            continue;
        };
        if t.r().slots.as_ref().is_some_and(|s| !s.is_empty()) {
            out.push(d);
            continue;
        }
        let edged = over_edge(t, horizontals, fills);
        if edged > 0 {
            let all: Vec<Rw> = t.r().rows.clone();
            out.extend(all[..edged].iter().map(|r| match &r.r().cells[..] { [c] => Part::Block(c.clone()), _ => Part::Row(r.clone()) }));
            let tb = Table::of(all[edged].clone(), false);
            for r in &all[edged + 1..] {
                tb.w().add(r.clone());
            }
            out.push(Part::Table(tb));
            continue;
        }
        let rows: Vec<(Rw, Vec<Field>)> = t.r().rows.iter().zip(table_rows(t, verticals, horizontals, fills)).filter_map(|(r, f)| f.map(|f| (r.clone(), f))).collect();
        let all: Vec<Rw> = t.r().rows.clone();
        let head = crate::heads::head_rows(&rows, horizontals).first().copied().unwrap_or(0);
        if head == 0 || rows.len() != all.len() {
            out.push(d);
            continue;
        }
        let under: Vec<Blk> = all[head..].iter().flat_map(|r| r.r().cells.clone()).collect();
        let (x0, x1) = (py::min_of(under.iter().map(|c| c.x())), py::max_of(under.iter().map(|c| c.rt())));
        let top = py::max_of(all[head].r().cells.iter().map(|c| c.top()));
        // the rows over the head that are text over the table, from the first
        let mut n = 0;
        while n < head {
            let cells = all[n].r().cells.clone();
            let [c] = &cells[..] else { break };
            if !c.has_boxes() || turned(&c.r()) {
                break;
            }
            let (first, last) = { let r = c.r(); (r.boxes[0].clone(), r.boxes[r.boxes.len() - 1].clone()) };
            let lh = first.lh();
            let ruled = horizontals.iter().any(|&(y, a, b)| y > first.baseline() && y <= c.top() + lh && a <= x0 + lh && b >= x1 - lh);
            let banded = fills.iter().any(|f| on_fill(f, c) && !all[head].r().cells.iter().any(|h| on_fill(f, h)));
            // the first line of a cell of the head: the next row's cell begins where it begins, or is centred as it is
            let goes_on = all[n + 1].r().cells.iter().any(|h| {
                let begins = (h.x() - c.x()).abs() <= lh;
                let centred = (h.x() + h.rt() - c.x() - c.rt()).abs() / 2.0 <= SET_IN * lh;
                h.has_boxes() && (begins || centred) && last.baseline() - h.r().boxes[0].baseline() <= HALFWAY * lh
            });
            // a head over some of the columns: the rule under it covers those and not the table, wider than the text
            let under_row = py::max_of(all[n + 1].r().cells.iter().map(|h| h.top()));
            let over_some = horizontals.iter().any(|&(y, a, b)| {
                y < last.baseline() && y >= under_row - lh && a <= c.x() + lh && b >= c.rt() - lh && b - a > c.rt() - c.x() + lh
                    && (a > x0 + lh || b < x1 - lh)
            });
            if ruled || banded || goes_on || over_some || c.bottom() < top {
                break;
            }
            n += 1;
        }
        if n == 0 {
            out.push(d);
            continue;
        }
        out.extend(all[..n].iter().map(|r| Part::Block(r.r().cells[0].clone())));
        let tb = Table::of(all[n].clone(), false);
        for r in &all[n + 1..] {
            tb.w().add(r.clone());
        }
        out.push(Part::Table(tb));
    }
    out
}

/// A part's extent (l, b, r, t): a block, a row or a table.
pub fn span_of(d: &Part) -> (f64, f64, f64, f64) {
    let bl: Vec<Blk> = match d {
        Part::Block(b) => vec![b.clone()],
        Part::Row(r) => r.r().cells.clone(),
        Part::Table(t) => t.r().rows.iter().flat_map(|r| r.r().cells.clone()).collect(),
    };
    (py::min_of(bl.iter().map(|b| b.x())), py::min_of(bl.iter().map(|b| b.bottom())), py::max_of(bl.iter().map(|b| b.rt())), py::max_of(bl.iter().map(|b| b.top())))
}

/// A row that is not part of a table is a row when at most one of its cells stands over several lines, and - when all
/// the cells are one line - they stand on the same visual line and follow each other in stream, so no other block
/// stands between two neighbouring cells in stream: »1.    Formålet med ejerskabet«, a list item, a large number beside
/// its heading (the poster). If several of the cells stand over several lines, they are columns side by side; if they
/// stand on a line each, they are two blocks that happen to stand at the same height: the heading »Beam Properties« and
/// the title over a beam diagram, »Egenlast, tag«; and if something else stands between them in stream, they are two
/// things side by side: the footer »Vejnavn 1, 1234 By« in the middle of the gutter of the printout's own footer,
/// »PolyBeam | Raadgivende.dk License«.
///
/// A cell of turned text stands on none of the page's lines (turned_blocks), and in a row that is not part of a table
/// it stands on its own, beside the row's other cells, which are judged as a row of their own: the title »Contents«
/// standing up the page reached down beside »5 | Foreword«, and the row fell apart, and the name of a group of rows
/// standing up beside »Anzahl der Schutzgebiete | 5 | 2 | 3 | 3 | 4« made a cell over two lines of it. Nor does it
/// stand between two cells in stream: its place in stream does not count (counted) - the years standing under a chart
/// came between the legend's names in stream.
pub fn singles(parts: Vec<Part>, blocks: &[Blk]) -> Vec<Part> {
    let span = |bl: &Blk| {
        let s: Vec<usize> = bl.r().boxes.iter().map(|b| b.soi()).collect();
        (*s.iter().min().unwrap(), *s.iter().max().unwrap())
    };
    let mut stream: Vec<(usize, usize)> = blocks.iter().filter(|bl| bl.has_boxes() && !turned(&bl.r())).map(span).collect();
    stream.sort();
    let consecutive = |r: &Rw| {
        let mut soi_spans: Vec<(usize, usize)> = r.r().cells.iter().map(span).collect();
        soi_spans.sort();
        let own: HashSet<(usize, usize)> = soi_spans.iter().copied().collect();
        !soi_spans.windows(2).any(|w| {
            let (lo, hi_) = (w[0].1, w[1].0);
            stream.iter().any(|&(a, b)| lo < a && a < hi_ && !own.contains(&(a, b)))
        })
    };
    let single = |d: Rw| -> Vec<Part> {
        let cells = d.r().cells.clone();
        let several = cells.iter().filter(|c| c.r().boxes.len() > 1).count();
        let shared = || {
            let mut sets = cells.iter().map(|c| c.r().boxes.iter().map(|b| b.line_id()).collect::<HashSet<u64>>());
            let first = sets.next().unwrap();
            sets.fold(first, |a, s| a.intersection(&s).copied().collect())
        };
        if several > 1 || several == 0 && (shared().is_empty() || !consecutive(&d)) {
            return cells.into_iter().map(Part::Block).collect();
        }
        vec![Part::Row(d)]
    };
    let mut out: Vec<Part> = vec![];
    for d in parts {
        let Part::Row(row) = &d else {
            out.push(d);
            continue;
        };
        // the row's cells from the left: a turned cell alone, the others together
        let mut pieces: Vec<Vec<Blk>> = vec![];
        for c in py::sorted_by_key(row.r().cells.clone(), |c| c.x()) {
            if turned(&c.r()) || pieces.is_empty() || turned(&pieces.last().unwrap().last().unwrap().r()) {
                pieces.push(vec![c]);
            } else {
                pieces.last_mut().unwrap().push(c);
            }
        }
        for p in pieces {
            if p.len() > 1 {
                out.extend(single(Row::new(p)));
            } else {
                out.extend(p.into_iter().map(Part::Block));
            }
        }
    }
    out
}

/// The parts in reading order, with each grid's table (grid_tables) in place of what the distances read of it: at the
/// first part that holds its text. The reading order is the one all the blocks give, the grid's among them; what else
/// those parts hold stands as it stood, before or after the table by its place among them - the title row the distances
/// read as the table's first row stands before it (»Bilag 1: Mål«), and so does a title that stands in a row with the
/// table's first cells, before them (»Arkiv«).
///
/// Grids side by side, each around some of the columns of one table, are no tables of their own: the distances read
/// rows across two of them or more, two rows at least, each with a cell outside them all that names it - »June 2010 |
/// 8.1 | 38.2 | 6.9 | 37.1 | 1.9 | 33.7«, whose three pairs of columns are framed each on its own.
///
/// A grid that only the cuts of its rules draw (cut_rules) is read where the distances do not read its table: one table
/// of theirs that holds all its text, in no more rows than the grid has, and no
/// other grid's, stays - it knows a cell over several columns
/// by where it stands, »Nicht wesentlich« centred over two years under rules cut between them. So does a table whose head
/// over the grid does not go on in the grid's columns: »% capital shareholdings« ends past the cut after its column.
pub fn in_grids(parts: Vec<Part>, grids: &[(Tb, HashSet<u64>, bool)]) -> Vec<Part> {
    // a cell stands between two neighbouring column lines
    let within = |c: &Blk, x_: &[f64]| {
        let k: Vec<(f64, f64, f64, f64)> = c.r().boxes.iter().map(glyph_box).collect();
        let (l, r) = (py::min_of(k.iter().map(|b| b.0)), py::max_of(k.iter().map(|b| b.2)));
        let tol = py::min_of(c.r().boxes.iter().map(|x| x.lh())) / 10.0;
        (0..x_.len().saturating_sub(1)).any(|i| x_[i] - tol <= l && r <= x_[i + 1] + tol)
    };
    let read = |t: &Tb, ids: &HashSet<u64>| parts.iter().any(|d| {
        let Part::Table(d) = d else { return false };
        let rows: Vec<Vec<u64>> = d.r().rows.iter().map(|r| r.r().cells.iter().flat_map(|c| c.r().boxes.iter().map(|x| x.id()).collect::<Vec<_>>()).filter(|i| ids.contains(i)).collect()).collect();
        // the row right over the grid's rows, a head of several cells
        let first = rows.iter().position(|r| !r.is_empty()).unwrap_or(0);
        let head = first > 0 && {
            let r = d.r().rows[first - 1].clone();
            let cs = r.r().cells.clone();
            cs.len() > 1 && !cs.iter().all(|c| c.has_boxes() && within(c, &t.r().columns.clone().unwrap()))
        };
        // a table of theirs that holds another grid's text too is several tables read as one
        let several = d.r().rows.iter().any(|r| r.r().cells.iter().any(|c| c.r().boxes.iter().any(|x| {
            !ids.contains(&x.id()) && grids.iter().any(|(_, other, cut)| *cut && other.contains(&x.id()))
        })));
        head || !several && rows.iter().map(|r| r.len()).sum::<usize>() == ids.len() && rows.iter().filter(|r| !r.is_empty()).count() <= t.r().slots.as_ref().map_or(0, |s| s.len())
    });
    let grids: Vec<(Tb, HashSet<u64>)> = grids.iter().filter(|(t, ids, cut)| !(*cut && read(t, ids))).map(|(t, ids, _)| (t.clone(), ids.clone())).collect();
    let mut framed: HashSet<usize> = HashSet::default();
    for d in &parts {
        let Part::Table(d) = d else { continue };
        let of = |c: &Blk| c.r().boxes.iter().find_map(|x| (0..grids.len()).find(|&n| grids[n].1.contains(&x.id())));
        let across: Vec<HashSet<usize>> = d.r().rows.iter().filter_map(|r| {
            let r = r.r();
            let ns: HashSet<usize> = r.cells.iter().filter_map(of).collect();
            // the row's name stands outside them, and none between two: a name there is another table's
            let cells = py::sorted_by_key(r.cells.iter().filter(|c| c.has_boxes()).cloned(), |c| c.x());
            let held: Vec<bool> = cells.iter().map(|c| of(c).is_some()).collect();
            let first = held.iter().position(|h| *h)?;
            let last = held.iter().rposition(|h| *h)?;
            (ns.len() > 1 && held.len() > last + 1 - first && held[first..=last].iter().all(|h| *h)).then_some(ns)
        }).collect();
        if across.len() > 1 {
            framed.extend(across.into_iter().flatten());
        }
    }
    let grids: Vec<(Tb, HashSet<u64>)> = grids.iter().enumerate().filter(|(n, _)| !framed.contains(n)).map(|(_, g)| g.clone()).collect();
    let grids = &grids[..];
    // rows that the distances read in one table with the grid's text, outside the grid, whose cells each stand between
    // two of the grid's column lines, go on in the grid's columns: the grid is the head of a table whose body has no
    // rules. A title is one cell, and a page header stands across the grid's column lines (»Oversigt over meddelelser
    // ...«)
    let mut held: IndexMap<u64, usize> = IndexMap::default();
    for (n, (_, ids)) in grids.iter().enumerate() {
        let mut v: Vec<u64> = ids.iter().copied().collect();
        v.sort();
        for i in v {
            held.insert(i, n);
        }
    }
    let row_boxes = |r: &Rw| -> Vec<Bx> { r.r().cells.iter().flat_map(|c| c.r().boxes.clone()).collect() };
    // grid -> the tables the distances read whose rows go on in its columns
    let mut heads: IndexMap<usize, Vec<Tb>> = IndexMap::default();
    for d in &parts {
        let Part::Table(d) = d else { continue };
        let rows = d.r().rows.clone();
        let ns: IndexSet<usize> = rows.iter().flat_map(row_boxes).filter_map(|x| held.get(&x.id()).copied()).collect();
        for n in ns {
            let x_ = grids[n].0.r().columns.clone().unwrap();
            if rows.iter().filter(|r| !row_boxes(r).iter().any(|x| held.contains_key(&x.id())))
                .any(|r| r.r().cells.len() > 1 && r.r().cells.iter().all(|c| c.has_boxes() && within(c, &x_))) {
                heads.entry(n).or_default().push(d.clone());
            }
        }
    }
    // and the rows stand under the grid's rows, in its table: the head's rules say which column is which, and the
    // distances read a head over several levels in pieces - »Unemployment«, »By age«, »Adult«, »Millions« over the
    // columns of table 2.4, the heads of »Industrial production« and »Retail sales« of table 2.5. Each cell stands in
    // the column that holds the middle of its glyphs, and a cell across the column lines where it begins - but a row of
    // one cell across them, centred over the table, is a title in the first column over all of them, as in a table read
    // by the distances (table_rows). Only where the table goes on under the grid - all its rows after the grid's, and
    // none of the grid's after one of them - and each of them has one cell a column; otherwise the distances read the
    // table
    #[allow(clippy::type_complexity)]
    let body = |n: usize, d: &Tb, held: &IndexMap<u64, usize>| -> Option<(Vec<usize>, Vec<Vec<Slot>>, Vec<Vec<Slot>>)> {
        let t = &grids[n].0;
        let (x_, u_) = (t.r().columns.clone().unwrap(), t.r().used.clone().unwrap());
        let drows = d.r().rows.clone();
        let mine: Vec<usize> = (0..drows.len()).filter(|&k| row_boxes(&drows[k]).iter().any(|x| held.get(&x.id()) == Some(&n))).collect();
        let rows = &drows[mine[mine.len() - 1] + 1..];
        if drows[mine[0]..].iter().flat_map(row_boxes).any(|x| held.get(&x.id()).copied().unwrap_or(n) != n)
            || (mine[0]..mine[mine.len() - 1] + 1).any(|k| !mine.contains(&k)) {
            return None;
        }
        // and the rows right over the grid that go on in its columns, a cell between each two of its column lines, are
        // its head: the heads over the top rule of a table drawn as a grid, which the distances read with its rows -
        // the grid gave way to the distances, and the two units of a grid row with cells over both stood glued in one.
        // A row over them that does not go on in them stands before the table
        let place = |r: &Rw| -> Option<IndexMap<usize, Blk>> {
            let mut slots: IndexMap<usize, Blk> = IndexMap::default();
            for c in r.r().cells.iter() {
                let k: Vec<(f64, f64, f64, f64)> = c.r().boxes.iter().map(glyph_box).collect();
                let m = (py::min_of(k.iter().map(|b| b.0)) + py::max_of(k.iter().map(|b| b.2))) / 2.0;
                let i = (0..x_.len() - 1).filter(|&u| x_[u] <= m).fold(0, |a, u| a.max(u));
                if slots.contains_key(&i) {
                    return None;
                }
                slots.insert(i, c.clone());
            }
            Some(slots)
        };
        let mut over: Vec<IndexMap<usize, Blk>> = vec![];
        for r in drows[..mine[0]].iter().rev() {
            let ok = r.r().cells.len() > 1 && r.r().cells.iter().all(|c| c.has_boxes() && within(c, &x_)) && !row_boxes(r).iter().any(|x| held.contains_key(&x.id()));
            let Some(s) = (if ok { place(r) } else { None }) else { break };
            over.insert(0, s);
        }
        if rows.is_empty() && over.is_empty() {
            return None;
        }
        // each in the grid's column, also one the head leaves empty: the column of the rows' names under the empty
        // corner of the head
        let mut out: Vec<IndexMap<usize, Blk>> = vec![];
        let mut titles: HashSet<usize> = HashSet::default();
        for (n_, r) in rows.iter().enumerate() {
            let mut slots: IndexMap<usize, Blk> = IndexMap::default();
            let cells = r.r().cells.clone();
            for c in &cells {
                let k: Vec<(f64, f64, f64, f64)> = c.r().boxes.iter().map(glyph_box).collect();
                let (l, rr) = (py::min_of(k.iter().map(|b| b.0)), py::max_of(k.iter().map(|b| b.2)));
                let m = if within(c, &x_) { (l + rr) / 2.0 } else { l };
                let i = (0..x_.len() - 1).filter(|&u| x_[u] <= m).fold(0, |a, u| a.max(u));
                if slots.contains_key(&i) {
                    return None;
                }
                slots.insert(i, c.clone());
                // a row of one cell across the column lines, centred over the table within its glyph height, is a
                // title: it stands in the first column and reaches over all of them (table_rows) - »as percentage of
                // GDP« under the rows of current prices
                if cells.len() == 1 && !within(c, &x_)
                    && ((l + rr) / 2.0 - (x_[0] + x_[x_.len() - 1]) / 2.0).abs() <= py::min_of(c.r().boxes.iter().map(|x| x.lh())) {
                    titles.insert(n_);
                }
            }
            out.push(slots);
        }
        let mut used: Vec<usize> = u_.clone();
        for (n_, s) in out.iter().enumerate() {
            if !titles.contains(&n_) {
                used.extend(s.keys().copied());
            }
        }
        for s in &over {
            used.extend(s.keys().copied());
        }
        used.sort();
        used.dedup();
        if used.is_empty() {
            return None;
        }
        let get = |s: &IndexMap<usize, Blk>, i: usize| s.get(&i).map(|b| Slot::Cell(b.clone())).unwrap_or(Slot::Empty);
        let over_slots: Vec<Vec<Slot>> = over.iter().map(|s| used.iter().map(|&i| get(s, i)).collect()).collect();
        let row_slots: Vec<Vec<Slot>> = out.iter().enumerate().map(|(n_, s)| {
            if titles.contains(&n_) {
                let mut v = vec![Slot::Cell(s.values().next().unwrap().clone())];
                v.extend(std::iter::repeat_n(Slot::Left, used.len() - 1));
                v
            } else {
                used.iter().map(|&i| get(s, i)).collect()
            }
        }).collect();
        Some((used, over_slots, row_slots))
    };
    let mut head: HashSet<usize> = HashSet::default();
    let heads_list: Vec<(usize, Vec<Tb>)> = heads.into_iter().collect();
    for (n, ds) in heads_list {
        let found = if ds.len() == 1 { body(n, &ds[0], &held) } else { None };
        let Some((used, over, rows)) = found else {
            head.insert(n);
            continue;
        };
        let t = &grids[n].0;
        let t_used = t.r().used.clone().unwrap();
        // a column the head leaves empty, under a cell of it over several columns, is the cell's
        let widened = |s: &[Slot]| -> Vec<Slot> {
            let mut out: Vec<Slot> = used.iter().map(|i| match t_used.iter().position(|u| u == i) { Some(p) => s[p].clone(), None => Slot::Empty }).collect();
            for p in (0..out.len().saturating_sub(1)).rev() {
                if !t_used.contains(&used[p]) && matches!(out[p + 1], Slot::Left) {
                    out[p] = Slot::Left;
                }
            }
            out
        };
        let old_slots = t.r().slots.clone().unwrap();
        let mut slots: Vec<Vec<Slot>> = over.clone();
        slots.extend(old_slots.iter().map(|s| widened(s)));
        slots.extend(rows.iter().cloned());
        let row_of = |s: &Vec<Slot>| Row::new(s.iter().filter_map(|c| c.cell().cloned()).collect());
        let mut new_rows: Vec<Rw> = over.iter().map(row_of).collect();
        new_rows.extend(t.r().rows.iter().cloned());
        new_rows.extend(rows.iter().map(row_of));
        {
            let mut tw = t.w();
            tw.slots = Some(slots);
            tw.used = Some(used);
            tw.rows = new_rows;
        }
        for s in over.iter().chain(&rows) {
            for c in s.iter().filter_map(|c| c.cell()) {
                for x in c.r().boxes.iter() {
                    held.insert(x.id(), n);
                }
            }
        }
    }
    // a grid drawn around groups of columns, »2024« around »Property | Plant | Leasehold | Total«, says nothing of the
    // columns in them: where the distances read two numbers or more side by side in one of its cells that holds nothing
    // but numbers, in most of the rows they read of it, two at least, the distances read the table. A currency sign
    // beside its amount is no number, nor is the number in a cell of words. And a number whose decimal mark has air after
    // it, »55. 64«, is one number read in two pieces: the first of them ends in the mark, which the file can write as a
    // private-use character (category Co)
    let number = |x: &Bx| {
        let t = x.r().text();
        t.chars().any(unicode::isdigit) && !t.chars().any(unicode::isalpha)
    };
    let cut = |c: &Blk| c.r().boxes.last().is_some_and(|x| x.r().text().trim_end().chars().last().is_some_and(|c| ".,．，·".contains(c) || unicode::category(c) == "Co"));
    for n in 0..grids.len() {
        let cell_of: HashMap<u64, u64> = grids[n].0.r().slots.iter().flatten().flatten().filter_map(|c| c.cell())
            .flat_map(|c| {
                let only = c.r().boxes.iter().all(|x| number(x) || currency(&x.r().text()) || marks_only(&x.r().text()));
                c.r().boxes.iter().map(|x| (x.id(), if only { c.id() } else { u64::MAX })).collect::<Vec<_>>()
            }).collect();
        let (mut rows, mut glued) = (0, 0);
        for d in &parts {
            let Part::Table(d) = d else { continue };
            for r in d.r().rows.iter() {
                let cells: Vec<(Option<u64>, bool, bool)> = r.r().cells.iter().filter(|c| c.has_boxes()).map(|b| {
                    let c = b.r();
                    (cell_of.get(&c.boxes[0].id()).copied(), c.boxes.iter().all(&number), cut(b))
                }).filter(|(g, _, _)| g.is_some()).collect();
                rows += (cells.len() > 1) as usize;
                glued += cells.windows(2).any(|w| w[0].0 == w[1].0 && w[0].0 != Some(u64::MAX) && w[0].1 && w[1].1 && !w[0].2) as usize;
            }
        }
        if glued > 1 && 2 * glued > rows {
            head.insert(n);
        }
    }
    // a column the distances read beside a grid, in the rows they read with the grid's text, one cell a row and each
    // row in one of the grid's rows, is the grid's column too: the names of its rows, set beside the drawn part of the
    // table - the states on their grey bands beside the drawn approvals, which stood as a table of their own after the
    // grid's. A cell of the column with nothing of the grid beside it, over a row of the grid and under another, is a
    // row of its own there: »Current:« and »Deferred:« over the taxes they head, »Current:« in a table the distances
    // read apart from the head
    #[allow(clippy::type_complexity)]
    let mut sides: IndexMap<usize, Option<(bool, Vec<(usize, Blk)>, Vec<(usize, Blk)>)>> = IndexMap::default();
    for d in &parts {
        let Part::Table(d) = d else { continue };
        let rows = d.r().rows.clone();
        let ns: IndexSet<usize> = rows.iter().flat_map(row_boxes).filter_map(|x| held.get(&x.id()).copied()).collect();
        let Some(&n) = ns.first().filter(|_| ns.len() == 1 && !head.contains(ns.first().unwrap())) else { continue };
        let t = &grids[n].0;
        let x_ = t.r().columns.clone().unwrap();
        let (gl, gr) = (x_[0], x_[x_.len() - 1]);
        let row_at: HashMap<u64, usize> = t.r().slots.clone().unwrap().iter().enumerate()
            .flat_map(|(g, s)| s.iter().filter_map(|c| c.cell()).flat_map(|c| c.r().boxes.iter().map(|x| (x.id(), g)).collect::<Vec<_>>()).collect::<Vec<_>>())
            .collect();
        let mut found: Vec<(usize, Blk)> = vec![];
        // the cells with nothing of the grid beside them, by their side: those waiting for the grid's next row, and
        // those standing right over grid row usize
        let mut pending: Vec<(bool, Blk)> = vec![];
        let mut between: Vec<(usize, bool, Blk)> = vec![];
        let mut stray = false; // a row of several cells outside the grid, since its last row the column stands in
        let mut side: Option<bool> = None;
        let mut ok = true;
        let mut last: Option<usize> = None; // the last of the grid's rows the distances read so far
        // cells of the column over grid row g stand under another of its rows where g is not its first
        let over = |g: usize, pending: &mut Vec<(bool, Blk)>, between: &mut Vec<(usize, bool, Blk)>| {
            if g > 0 {
                between.extend(pending.drain(..).map(|(s, p)| (g, s, p)));
            }
            pending.clear();
        };
        for r in &rows {
            let cells = r.r().cells.clone();
            let gs: IndexSet<usize> = cells.iter().flat_map(|c| c.r().boxes.iter().filter_map(|x| row_at.get(&x.id()).copied()).collect::<Vec<_>>()).collect();
            let out: Vec<&Blk> = cells.iter().filter(|c| c.has_boxes() && !c.r().boxes.iter().any(|x| held.contains_key(&x.id()))).collect();
            if let Some(&g) = gs.last() {
                if last.is_some_and(|h| h >= g) && !out.is_empty() {
                    ok = false;
                    break;
                }
                last = Some(last.map_or(g, |h| h.max(g)));
            }
            if out.is_empty() {
                // a row of the grid with nothing beside it, after cells of the column: they stand over it
                if let Some(&g) = gs.first() {
                    over(g, &mut pending, &mut between);
                    stray = false;
                }
                continue;
            }
            if gs.len() > 1 || out.len() != 1 {
                if gs.is_empty() {
                    stray = true;
                    continue;
                }
                ok = false;
                break;
            }
            let c = out[0];
            let k: Vec<(f64, f64, f64, f64)> = c.r().boxes.iter().map(glyph_box).collect();
            let (l, rr) = (py::min_of(k.iter().map(|b| b.0)), py::max_of(k.iter().map(|b| b.2)));
            let tol = py::min_of(c.r().boxes.iter().map(|x| x.lh())) / 10.0;
            let s = if rr <= gl + tol {
                Some(false)
            } else if l >= gr - tol {
                Some(true)
            } else {
                None
            };
            // the side is the one of the cells beside the grid's rows
            let Some(&g) = gs.first() else {
                match s {
                    Some(s) => pending.push((s, c.clone())),
                    None => stray = true,
                }
                continue;
            };
            let Some(s) = s.filter(|s| side.is_none_or(|v| v == *s)) else {
                ok = false;
                break;
            };
            side = Some(s);
            if stray && pending.iter().any(|(p, _)| *p == s) {
                ok = false;
                break;
            }
            over(g, &mut pending, &mut between);
            stray = false;
            found.push((g, c.clone()));
        }
        let between: Vec<(usize, Blk)> = between.into_iter().filter(|(_, s, _)| side == Some(*s)).map(|(g, _, c)| (g, c)).collect();
        // one table the distances read beside a grid; where two are, neither says the grid's rows go on beside it
        if !ok || found.len() >= 2 {
            let claim = if ok { Some((side.unwrap(), found, between)) } else { None };
            match sides.get_mut(&n) {
                Some(e) => *e = None,
                None => {
                    sides.insert(n, claim);
                }
            }
        }
    }
    for (n, s) in sides {
        let Some((right, found, between)) = s else { continue };
        let t = &grids[n].0;
        let (mut x_, mut used, slots, rows) = { let t = t.r(); (t.columns.clone().unwrap(), t.used.clone().unwrap(), t.slots.clone().unwrap(), t.rows.clone()) };
        // a row of its own does not go between a cell over two rows and the row it reaches into
        if rows.len() != slots.len() || between.iter().any(|(g, _)| slots[*g].iter().any(|c| matches!(c, Slot::Up))) {
            continue;
        }
        let at: HashMap<usize, Blk> = found.iter().cloned().collect();
        let boxes: Vec<(f64, f64, f64, f64)> = found.iter().chain(&between).flat_map(|(_, c)| c.r().boxes.iter().map(glyph_box).collect::<Vec<_>>()).collect();
        let width = slots.first().map_or(0, |s| s.len());
        // a row of the grid, or of the column alone, with the column's slot on its side
        let with = |s: Vec<Slot>, c: Option<&Blk>| -> Vec<Slot> {
            let c = c.map(|c| Slot::Cell(c.clone())).unwrap_or(Slot::Empty);
            if right { s.into_iter().chain(std::iter::once(c)).collect() } else { std::iter::once(c).chain(s).collect() }
        };
        if right {
            used.push(x_.len() - 1);
            x_.push(py::max_of(boxes.iter().map(|b| b.2)));
        } else {
            x_.insert(0, py::min_of(boxes.iter().map(|b| b.0)));
            used = std::iter::once(0).chain(used.iter().map(|u| u + 1)).collect();
        }
        let row_of = |s: &[Slot]| Row::new(s.iter().filter_map(|c| c.cell().cloned()).collect());
        let (mut new_slots, mut new_rows): (Vec<Vec<Slot>>, Vec<Rw>) = (vec![], vec![]);
        for (g, (s, r)) in slots.into_iter().zip(rows).enumerate() {
            for (_, c) in between.iter().filter(|(h, _)| *h == g) {
                let s = with(vec![Slot::Empty; width], Some(c));
                new_rows.push(row_of(&s));
                new_slots.push(s);
            }
            let s = with(s, at.get(&g));
            new_rows.push(if at.contains_key(&g) { row_of(&s) } else { r });
            new_slots.push(s);
        }
        {
            let mut tw = t.w();
            tw.columns = Some(x_);
            tw.used = Some(used);
            tw.slots = Some(new_slots);
            tw.rows = new_rows;
        }
        for (_, c) in found.iter().chain(&between) {
            for x in c.r().boxes.iter() {
                held.insert(x.id(), n);
            }
        }
    }
    let grid_of: HashMap<u64, usize> = held.iter().filter(|(_, n)| !head.contains(n)).map(|(i, n)| (*i, *n)).collect();
    if grid_of.is_empty() {
        return parts;
    }
    let mut out: Vec<Part> = vec![];
    let mut written: HashSet<usize> = HashSet::default();
    // Rows of a part outside the grids: a block, a row, or a table.
    let rest = |rows: Vec<Rw>, gutters: &[G2], out: &mut Vec<Part>| {
        if rows.is_empty() {
            return;
        }
        if rows.len() > 1 {
            out.push(Part::Table(Rec::new(Table { rows, gutters: gutters.to_vec(), ..Default::default() })));
            return;
        }
        let cells = rows[0].r().cells.clone();
        out.push(if cells.len() > 1 { Part::Row(rows[0].clone()) } else { Part::Block(cells[0].clone()) });
    };
    let outside = |cells: &[Blk]| -> Vec<Blk> {
        cells.iter().map(|c| block_of(c.r().boxes.iter().filter(|x| !grid_of.contains_key(&x.id())).cloned().collect())).filter(|b| b.has_boxes()).collect()
    };
    for d in parts {
        let rows: Vec<Rw> = match &d {
            Part::Table(t) => t.r().rows.clone(),
            Part::Row(r) => vec![r.clone()],
            Part::Block(b) => vec![Row::new(vec![b.clone()])],
        };
        // a figure told by an axis alone whose text a grid holds (grid_tables) is that grid's table, written where
        // the first of its parts stands
        if let Some(b) = d.block().filter(|b| b.r().frame.is_some() && b.r().unplotted) {
            let mut ns: Vec<usize> = b.r().boxes.iter().filter_map(|x| grid_of.get(&x.id()).copied()).collect();
            if ns.len() == b.r().boxes.len() && !ns.is_empty() {
                ns.sort();
                ns.dedup();
                for n in ns {
                    if written.insert(n) {
                        out.push(Part::Table(grids[n].0.clone()));
                    }
                }
                continue;
            }
        }
        if !rows.iter().flat_map(row_boxes).any(|x| grid_of.contains_key(&x.id())) || d.block().is_some_and(|b| b.r().frame.is_some()) {
            out.push(d);
            continue;
        }
        let gutters: Vec<G2> = match &d { Part::Table(t) => t.r().gutters.clone(), _ => rows[0].r().gutters() };
        let mut free: Vec<Rw> = vec![];
        for r in &rows {
            let mut new: Vec<usize> = row_boxes(r).iter().filter_map(|x| grid_of.get(&x.id()).copied()).filter(|n| !written.contains(n)).collect();
            new.sort();
            new.dedup();
            let cells = r.r().cells.clone();
            let first = cells.iter().position(|c| c.r().boxes.iter().any(|x| grid_of.get(&x.id()).is_some_and(|n| new.contains(n)))).unwrap_or(cells.len());
            let (before, after) = (outside(&cells[..first]), outside(&cells[first..]));
            if !before.is_empty() {
                free.push(Row::new(before));
            }
            if !new.is_empty() {
                rest(std::mem::take(&mut free), &gutters, &mut out);
                for n in new {
                    out.push(Part::Table(grids[n].0.clone()));
                    written.insert(n);
                }
            }
            if !after.is_empty() {
                free.push(Row::new(after));
            }
        }
        rest(free, &gutters, &mut out);
    }
    out
}

/// The parts, with a table cut where its head comes again: a row of its head (heads) that stands again, cell for cell -
/// or its texts, two or more, in their order, where the table under stands in other columns: »2005 | 2004 | 2003« over
/// the taxes and again over what they were allocated to - two rows or more under itself: the head »€ | %« over the pay
/// of each board member, »April 25, 2025 | April 26, 2024« over cash, over inventories and over property, »(en millions
/// de dollars) | 2025 | 2024 | 2023«. Between the two stands a table's end: the row with the most air over it begins a
/// table of its own, where that air is more than over any row over it, from the head on, by half a line of its text -
/// halfway to an empty line, as a block ends (blocks_of) - with what stands over its head again: the next board
/// member's name and »2025«; and so does a title right over it, alone in its first column and as far apart,
/// »Inventories (in millions):«. A table's own air between its parts is less: »Erfolgswirksam erfasste Ergebnisse«
/// after a blank line under »Stand am 31.12.2025«, over the table of 2024. A row that repeats another inside a table -
/// a subtotal written again as the total - has no such air between: the table's rows stand at its row spacing; and a
/// row of values the same in two groups of one table is no head: »chacha20 | 4 | 4 | 495 | 1,907 | 0.004« under »5 µF«
/// and under »10 µF«, which share the head »Bench. | Blocks | …«. A head says something - letters, digits or a
/// currency: the soft hyphens and dashes of a ledger's empty rows are none. A table is cut as well where the names of
/// its rows come again in their order under a head of their own: the stops of a timetable »Halesworth Durban Close«,
/// »Halesworth Saxons Way/Co-Op« … under the routes »41 | 41A | 41 …« and again under the later routes »40A | 40 | 41
/// …«, »Rentederivaten | Valutaderivaten | Totaal« under the balance of 2024 and again under that of 2023. That head is
/// the rows right over the names again with nothing in their first column that say something beyond it, and the row
/// over those that says something beyond its first column too, where they are a head as a table's head is told
/// (head_rows): set apart by a look, or words over numbers - not the ages and rates »81+ | 3.00%« of a column of
/// commissions whose first cells stand once over several rows. The table ends right over that head, where the air over
/// it is as above, and not higher up: the net asset values under the classes B stay under them, and do not go to the
/// classes E of the head below them, where more air stands over them than over that head. A table in a grid is cut by
/// its rules.
pub fn head_again(parts: Vec<Part>, verticals: &[Rule], horizontals: &[Rule], fills: &[FillBox]) -> Vec<Part> {
    let mut out: Vec<Part> = vec![];
    for d in parts {
        let t = match &d {
            Part::Table(t) if !t.r().slots.as_ref().is_some_and(|s| !s.is_empty()) && t.r().rows.len() >= 5 => t.clone(),
            _ => {
                out.push(d);
                continue;
            }
        };
        let fields = table_rows(&t, verticals, horizontals, fills);
        let rows: Vec<(Rw, Vec<String>, Vec<Field>)> = t.r().rows.iter().zip(fields).filter_map(|(r, f)| {
            f.map(|f| (r.clone(), f.iter().map(|c| c.mark()).collect(), f))
        }).collect();
        let gap = |k: usize| py::min_of(rows[k - 1].0.r().cells.iter().map(|c| c.bottom())) - py::max_of(rows[k].0.r().cells.iter().map(|c| c.top()));
        let lh = |k: usize| py::median(rows[k].0.r().cells.iter().flat_map(|c| c.r().boxes.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().lh).collect::<Vec<_>>()).collect::<Vec<_>>()));
        let says = |c: &str| c.chars().any(|ch| unicode::isalnum(ch) || unicode::category(ch) == "Sc");
        // The rows of the head of the rows from base: the first with something beyond its first column, and the rows
        // under it up to the first that names its row in its first cell. A first cell that a cell over it covers names
        // nothing: the head »Actif | Passif« under »Au 31 décembre 2025 … Éléments couverts«.
        let heads = |base: usize| -> Vec<usize> {
            let mut out = vec![];
            let mut first = true;
            for i in base..rows.len() {
                let f = &rows[i].1;
                let name = !matches!(rows[i].2[0], Field::Left | Field::Up) && !f[0].is_empty();
                if !f[1..].iter().any(|c| says(c)) {
                    continue;
                }
                if name && !first {
                    return out;
                }
                out.push(i);
                first = false;
            }
            out
        };
        // The table's end between the rows lo to hi, the air counted from the row from on: the row with the most air
        // over it, where that is more than over any row over it by half a line, with a title right over it as far
        // apart.
        let end_in = |from: usize, lo: usize, hi: usize| -> Option<usize> {
            let k = py::max_by_key(lo..hi + 1, |&x| gap(x)).unwrap();
            let mut t = k;
            // the air between the rows over m
            let over = |m: usize| if m <= from { 0.0 } else { py::max_of((from..m).map(&gap)) };
            while t - 1 > from && !rows[t - 1].1[1..].iter().any(|c| says(c)) && gap(t - 1) > over(t - 1) + lh(t - 1) / 2.0 {
                t -= 1;
            }
            (gap(k) > over(t) + lh(k) / 2.0).then_some(t)
        };
        // a row that names itself in its first cell, and one with nothing there that says something beyond it
        let named = |i: usize| !matches!(rows[i].2[0], Field::Left | Field::Up) && says(&rows[i].1[0]);
        let heading = |i: usize| rows[i].2[0].empty() && rows[i].1[1..].iter().any(|c| says(c));
        // a row with the texts of another, two or more beyond the first cell, in their order: the head of a table
        // under a table, whose columns stand at other places
        let texts = |i: usize| -> Vec<&String> { rows[i].1[1..].iter().zip(&rows[i].2[1..]).filter(|(_, f)| f.truthy()).map(|(c, _)| c).collect() };
        let again = |i: usize, j: usize| rows[i].1[0] == rows[j].1[0] && texts(i).len() >= 2 && texts(i) == texts(j);
        let mut starts: Vec<usize> = vec![0];
        loop {
            let base = starts[starts.len() - 1];
            let hs = heads(base);
            let mut cut = hs.iter().find_map(|&i| {
                let j = (i + 2..rows.len()).find(|&j| rows[j].1 == rows[i].1 || again(i, j))?;
                end_in(i + 1, i + 2, j)
            });
            // the names of the rows under the head again, the first two in their order, under a head of their own
            if let Some(b) = hs.last().map(|&i| i + 1).filter(|&b| cut.is_none() && b + 1 < rows.len() && named(b) && named(b + 1)) {
                if let Some(j) = (b + 2..rows.len() - 1).find(|&j| rows[j].1[0] == rows[b].1[0] && rows[j + 1].1[0] == rows[b + 1].1[0]) {
                    let mut h = j;
                    while h > b + 1 && heading(h - 1) {
                        h -= 1;
                    }
                    // the names again, as far as they go on in their order
                    let m = (0..).take_while(|&x| b + x < h && j + x < rows.len() && named(b + x) && rows[j + x].1[0] == rows[b + x].1[0]).count();
                    // a head as a table's head is told (head_rows), over the names again, from its row top on
                    let head_from = |top: usize| -> bool {
                        let part: Vec<(Rw, Vec<Field>)> = rows[top..j + m].iter().map(|(r, _, f)| (r.clone(), f.clone())).collect();
                        let said = crate::heads::head_rows(&part, horizontals);
                        said.first() == Some(&0) && said.contains(&(h - top))
                    };
                    let top = if h - 1 > b && rows[h - 1].1[1..].iter().any(|c| says(c)) && head_from(h - 1) {
                        Some(h - 1)
                    } else {
                        (h < j && head_from(h)).then_some(h)
                    };
                    if let Some(top) = top {
                        cut = end_in(b, top, top);
                    }
                }
            }
            let Some(c) = cut else { break };
            starts.push(c);
        }
        if starts.len() == 1 {
            out.push(d);
            continue;
        }
        let mut ends: Vec<usize> = starts[1..].to_vec();
        ends.push(rows.len());
        for (&a, &z) in starts.iter().zip(&ends) {
            let tb = Table::of(rows[a].0.clone(), false);
            for (r, _, _) in &rows[a + 1..z] {
                tb.w().add(r.clone());
            }
            out.push(Part::Table(tb));
        }
    }
    out
}
