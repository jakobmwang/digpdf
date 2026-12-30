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

/// The rule drawn between the cell and the row under it (under), that stands under no other cell of its row and is wider
/// than the cell, or None.
pub fn rule_under(c: &Blk, others: &[Blk], horizontals: &[Rule], under: &[Blk]) -> Option<G2> {
    let (a, b) = rule_between(c, under, horizontals)?;
    if a < c.x() && c.rt() < b && !others.iter().any(|d| overlaps(a, b, d.x(), d.rt())) { Some((a, b)) } else { None }
}

/// The rule between a cell and the row under it (under) that the cell stands over, the highest of several, or None. A
/// rule that stands under a cell of that row as well is not between the two: the rule under "Reported" and "Constant /
/// Currency", where "Reported" stands beside "Currency" and is a cell of the row under "Constant / Currency".
fn rule_between(c: &Blk, under: &[Blk], horizontals: &[Rule]) -> Option<G2> {
    let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
    let low = under.iter().map(|d| d.top()).fold(c.bottom() - lh, f64::min);
    let between = |&&(y, a, b): &&Rule| low < y && y < c.bottom() && overlaps(a, b, c.x(), c.rt()) && !under.iter().any(|d| d.bottom() > y && overlaps(a, b, d.x(), d.rt()));
    py::max_by_key(horizontals.iter().filter(between).copied(), |r| *r).map(|(_, a, b)| (a, b))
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
/// head beside others, no value: that is its own column's, wherever on the rule it is set -, or, when the rule begins at
/// a column after the first, the rule under a cell alone in its row that stands over the rule's middle, or the rule under
/// a cell beside others that is no value, wherever on the rule it is set, where the rule goes under several columns and
/// no cell over it begins between the end of the first and the end of the last (»Thousands of U.S. dollars« beside
/// »Millions of yen«, the row of the columns' names under them), or, for a cell alone in its row, a head over the table
/// whose rule begins at a column after the first, the rule that ties it to the row under it
/// (head_rules: right under it, across it, over two cells of that row or more and cutting none, the head written by
/// stream with that row). A rule from the table's edge is the border of the row, under a head set right (»2025«), while
/// one that begins at a column of numbers is the head's: »Effectifs au 31 décembre«, set off the middle of its rule
/// over the columns of »Europe«, »dont France« and »Afrique«; »December 31,« set right over its rule over 2006, 2005
/// and 2004; »Year Ended December 31,« over a rule further down than a glyph height, over 2003, 2002 and 2001. A value
/// beside others in its row stands over the rule of a group of columns (»-38%« under the band of 2025), and an hour
/// alone in its row stands at one end of the row's border, written with the hours over and under it (»0« in a
/// timetable). under: the cells of the row under the cell, table: the table's cells. Or None.
pub fn own_rule(c: &Blk, others: &[Blk], horizontals: &[Rule], g_: &[G2], body: &[G2], under: &[Blk], table: &[Blk]) -> Option<G2> {
    let after_first = |a: f64| column_begins_at(a, g_, body).unwrap_or(0) > 0;
    if let Some(rule) = rule_under(c, others, horizontals, under) {
        let mid = (rule.0 + rule.1) / 2.0;
        let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
        let off = |(a, b): G2| ((a + b) / 2.0 - (c.x() + c.rt()) / 2.0).abs();
        let columns = column_begins_at(rule.0, g_, body).zip(column_ends_at(rule.1, g_, body)).filter(|(f, l)| f < l);
        let several = columns.is_some();
        if off(rule) > lh && several && !others.is_empty() && !valued(&cell_text(c)) {
            if let Some(whole) = rules_beside(rule, c, others, horizontals).into_iter().filter(|&r| off(r) <= lh).min_by(|p, q| off(*p).total_cmp(&off(*q))) {
                return Some(whole);
            }
        }
        // no cell over this one begins between the end of the rule's first column and the end of its last: one that
        // does can be the name of a column after the first, the head of a wider group, or a value
        let first = || columns.is_some_and(|(f, l)| {
            let top = py::max_of(c.r().boxes.iter().map(|b| b.baseline()));
            !table.iter().any(|d| d.has_boxes() && d.x() > body[f].1 && d.x() < body[l].1 && py::min_of(d.r().boxes.iter().map(|b| b.baseline())) > top)
        });
        if off(rule) <= lh
            || after_first(rule.0) && if others.is_empty() { c.x() <= mid && mid <= c.rt() } else { !valued(&cell_text(c)) && first() } {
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
pub fn lines_up(c: &Blk, f: usize, l: usize, others: &[Blk], g_: &[G2], body: &[G2], horizontals: &[Rule], under: &[Blk]) -> bool {
    if centred_on(c.x(), c.rt(), f, l, g_, body) {
        return true;
    }
    rule_under(c, others, horizontals, under).is_some_and(|rule| column_begins_at(rule.0, g_, body) == Some(f) && column_ends_at(rule.1, g_, body) == Some(l))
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
///
/// One case is examined before these: a rule is under this cell alone, and the cell is centred on the rule, within one
/// glyph height. The run is then all cells that have their centres within the extent of the rule. There must be at
/// least two, the rule must cover them within one glyph height, no vertical rule may divide them, and they may not be
/// numbers below a number. »Options Outstanding« is the heading of the three columns that its rule covers, although its
/// right edge is also the right edge of the second column's heading.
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
    // a heading centred on a rule that is under it alone spans all the columns that the rule covers
    if let Some((a, b)) = rule.filter(|&(a, b)| ((c.x() + c.rt()) / 2.0 - (a + b) / 2.0).abs() <= lh && !others.iter().any(|d| overlaps(d.x(), d.rt(), a, b))) {
        let covered: Vec<usize> = (0..under.len()).filter(|&q| ruled(q)).collect();
        if let (Some(&f), Some(&l)) = (covered.first(), covered.last()) {
            let whole = a - lh <= under[f].x() && under[l].rt() <= b + lh;
            if f < l && whole && !walled(f, l) && !(number(c) && under[f..=l].iter().any(number)) {
                return Some((f, l));
            }
        }
    }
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

/// The cell of the row under a line (under) that the line is the upper line of (upper_line) and is centred on, within
/// half a glyph height, as the lines of one name set in the middle of its column are - »North« over »America«,
/// »Accumulated« over »Amortization« - or None.
fn line_of<'a>(c: &Blk, under: &'a [Blk], horizontals: &[Rule]) -> Option<&'a Blk> {
    let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
    let d = under.iter().find(|d| overlaps(c.x(), c.rt(), d.x(), d.rt()))?;
    let words = !crate::heads::number(&crate::heads::plain(&cell_text(c))) && !marks_only(&cell_text(c));
    (words && ((c.x() + c.rt()) - (d.x() + d.rt())).abs() <= lh && upper_line(c, under, horizontals, HALFWAY)).then_some(d)
}

/// The columns (first, last) a line alone in its row stands under: those of what it is centred under in the rows over
/// it (over: the nearest cells over the columns, by x, each with its column and its box; ends: the column each one's
/// box ends in). A unit line under a head, »(In thousands)«, is set in the middle of the columns it speaks of, and it
/// begins in one of them: it stood in that one alone, »(in thousands)« in the column of »Building and Improvements«
/// under »As of December 31, 2016«, which covers the six columns. Under a cell that covers several columns, centred on
/// it as its lines are on each other - within a glyph height - and no wider, it covers the same; else under the longest
/// run of two cells or more side by side, right of the labels' column, that it is centred on, with no rule drawn down
/// between them (walls: per divider) - on the cells' boxes, their rules or their text, or on the place of their columns
/// (body), from where the first one's text begins to where the last one's ends: »Millions of yen« under »North
/// America«, »Europe«, »countries« and the short »Total«, off the middle of the names' text. The place can begin at the
/// column of currency signs (signs: per column) before the first one's column as well: a unit is also set in the middle
/// of signs and amounts. But where the one cell it stands under is the only one of the run over values (measured: by
/// columns, first and last), it is that one's: »(In thousands)« under »Income«, between the columns of states and of
/// dates, is the unit of the incomes alone. A line centred on a run stands under the run's middle cell as well: the
/// line under one cell of the run alone is that cell's next line - »(per share)« under »Price« - unless a rule is drawn
/// between them or the last line of the cell over it is underlined, either of which ends that cell: »(In thousands)«
/// under the rule of »2006«, the middle one of three years. Nor is it taken for the next line of a cell whose words
/// another cell of the run has as well: »(In thousands)« under »As Restated«, which stands under »2005« and under
/// »2004«. A number under numbers is a value under values. And the one cell it stands under is the run's middle one, as
/// many cells before it as after it: »(in thousands)« under »Square Footage (i)«, the second of the four names right of
/// the labels', is set under that name. The line is none of these where it is the upper line of the one cell it stands
/// over in the row under it (under), words over words with no rule between, a line apart at most - »Other foreign« over
/// »countries«, in the middle of the seven columns under »Fiscal year 2002« - or written right before it in stream, as
/// the lines of one name are: »Weighted Average« under »Options Outstanding«, an empty line over »Contractual Life /
/// (in years)«. Nor where it is set at an edge of the words it stands under, its edge theirs (EDGE_NOISE): a label
/// under a label, with a rule between them as between all the table's rows. A line that begins or ends where the cells
/// of its column do (at_edge) is that column's, unless it stands under the middle cell of a run it is centred on, as
/// above: »(in thousands)« ends where the amounts under »2012« end by chance. A turned line and a formula's are placed
/// as they stand.
fn lone_under(c: &Blk, over: &[(Blk, usize, G2)], under: &[Blk], ends: &[usize], body: &[G2], (walls, signs): (&[bool], &[bool]), horizontals: &[Rule], measured: &dyn Fn(usize, usize) -> bool, at_edge: bool) -> Option<(usize, usize)> {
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
    let ruled = |q: usize| ruled_off(std::slice::from_ref(&over[q].0), std::slice::from_ref(c), horizontals) || over[q].0.r().boxes.last().is_some_and(crate::blocks::underlined);
    // the name over the line is whole without it: another cell of the run has the same words
    let whole = |q: usize, f: usize, l: usize| (f..=l).any(|p| p != q && cell_text(&over[p].0) == cell_text(&over[q].0));
    // the columns' place begins at the currency signs before the first one's amounts
    let begins = |k: usize| if k > 1 && signs[k - 1] { body[k - 1].0 } else { body[k].0 };
    let above = |f: usize, l: usize| -> Vec<usize> { (f..=l).filter(|&q| overlaps(c.x(), c.rt(), over[q].2.0, over[q].2.1)).collect() };
    let mut best: Option<(usize, usize)> = None;
    for f in 0..over.len() {
        for l in f + 1..over.len() {
            if over[f].1 == 0 || (f..l).any(|q| over[q].2.1 > over[q + 1].2.0 || (ends[q]..over[q + 1].1.max(ends[q])).any(|k| walls[k]))
                || !(centred(over[f].2.0, py::max_of(over[f..=l].iter().map(|d| d.2.1))) || centred(over[f].0.x(), over[l].0.rt()) || centred(body[over[f].1].0, body[ends[l]].1)
                    || centred(begins(over[f].1), body[ends[l]].1))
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
    if at_edge && !best.is_some_and(|(f, l)| { let a = above(f, l); a.len() == 1 && (ruled(a[0]) || whole(a[0], f, l)) && a[0] - f == l - a[0] }) {
        return None;
    }
    if let Some(q) = own.filter(|&q| !best.is_some_and(|(f, l)| above(f, l) == [q] && (ruled(q) || whole(q, f, l)) && q - f == l - q)) {
        return Some((over[q].1, ends[q]));
    }
    let (f, l) = best?;
    let above = above(f, l);
    if above.len() == 1 && (!ruled(above[0]) && !whole(above[0], f, l) || above[0] - f != l - above[0])
        || above.iter().any(|&q| !number(&over[q].0) && set(over[q].0.x(), over[q].0.rt())) {
        return None;
    }
    // where the last of the columns is one of currency signs, the line stands over the column of the amounts after it
    // too, unless a rule is drawn between them
    let last = ends[l];
    Some((over[f].1, if signs[last] && last + 1 < body.len() && !walls[last] { last + 1 } else { last }))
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
    // a cell that can be a heading: words or years, not an amount and not a currency sign
    let head_like = |d: &Blk| {
        let t = cell_text(d);
        !bare(&t).is_empty() && (!amount(&t) && !currency(&t) || years(&t))
    };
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
                // A rule that begins inside a column covers the columns whose first cell under the heading has its middle
                // over the rule, if there are two or more, and the columns up to the one the rule ends at: a wide amount or
                // label in another row can reach past the place where the rule begins. A line alone in its row, such as
                // "(In thousands)", is no cell of one column. The first column has the row labels and is left out
                let mut first: Vec<Option<bool>> = vec![None; ng + 1];
                for d in rows[n + 1..].iter().map(|r| r.r().cells.clone()).filter(|cs| cs.len() > 1).flatten().filter(|d| !marks_only(&cell_text(d))) {
                    let mid = (d.x() + d.rt()) / 2.0;
                    first[col(&d)].get_or_insert(rule.0 <= mid && mid <= rule.1);
                }
                let over: Vec<usize> = if column_begins_at(rule.0, &g_, &body).is_some() || !head_like(c) { vec![] } else { (1..ng + 1).filter(|&m| first[m] == Some(true)).collect() };
                let place = if over.iter().filter(|&&m| !signs[m] && !marks[m]).count() >= 2 {
                    let last = column_ends_at(rule.1, &g_, &body).unwrap_or(0).max(over[over.len() - 1]);
                    // with the column of currency signs before the first column, if the rule is under the signs too
                    let m = over[0];
                    let from = if m > 1 && signs[m - 1] && rule.0 <= (body[m - 1].0 + body[m - 1].1) / 2.0 { m - 1 } else { m };
                    Some((from, (body[from].0, body[last].1)))
                } else {
                    // a rule that ends in the gutter before the column, on the near side of its divider, does not move the
                    // cell: the line under the words »ASSETS«, in the middle of the names of the rows and their leaders
                    column_begins_at(rule.0, &g_, &body).filter(|&m| m == 0 || rule.1 > dividers[m - 1]).map(|m| (m, rule))
                };
                if let Some((m, bx)) = place {
                    if !to_rule(i, m, bx, &mut ks, &mut boxes) {
                        blocked.push((i, m, bx));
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
    let placed_cells: Vec<Vec<Blk>> = placed.iter().map(|p| p.cells.iter().filter(|c| c.has_boxes() && !cell_text(c).is_empty()).cloned().collect()).collect();
    // the groups set from a row further down, over rows of upper lines: [(row of the heads, first, last), ...]. A row
    // between the two that repeats over fewer of the same columns does not set their heads again
    let mut headed: Vec<(usize, usize, usize)> = vec![];
    for i in (1..placed.len()).rev() {
        // the words the page shows, not the hidden text nor how they look or link
        let shown: Vec<String> = texts[i].iter().map(|t| TAG.replace_all(&HIDDEN_MARK.replace_all(t, ""), "").into_owned()).collect();
        // A column of currency signs and the column of its amounts have one heading, which can stand in either, and so do a
        // column of amounts and the marks after them: "2015 | 2014 | 2013" repeats over the amounts of two groups. For each
        // heading: the column it stands in, the last column it is over, and its text.
        let mut headed_columns: Vec<(usize, usize, String)> = vec![];
        for (m, t) in shown.iter().enumerate() {
            match headed_columns.last_mut() {
                Some((_, l, _)) if t.is_empty() && (marks[m] && !signs[m] || signs[*l]) => *l = m,
                Some((f, l, text)) if signs[*l] && text.is_empty() => (*f, *l, *text) = (m, m, t.clone()),
                _ => headed_columns.push((m, m, t.clone())),
            }
        }
        // a heading that reaches over the next column, itself or its box, where its row has nothing, is over that column
        // too, and the column has no entry of its own (free: the first column after the heading before). Not a cell in the
        // column of the row labels
        for (k, l, _) in headed_columns.iter_mut().filter(|c| c.0 > 0) {
            let end = (0..placed[i].cells.len()).filter(|&q| placed[i].ks[q] == *k).fold(0.0, |a, q| py::max(a, py::max(placed[i].cells[q].rt(), placed[i].boxes[q].1)));
            while *l < ng && shown[*l + 1].is_empty() && (body[*l + 1].0 + body[*l + 1].1) / 2.0 <= end {
                *l += 1;
            }
        }
        let mut free = 0;
        headed_columns.retain(|c| {
            let own = c.0 >= free;
            if own { free = c.1 + 1 }
            own
        });
        let groups: Vec<(usize, usize)> = groups_of(&headed_columns.iter().map(|c| c.2.clone()).collect::<Vec<_>>())
            .into_iter().map(|(f, l)| (headed_columns[f].0, headed_columns[l].1)).collect();
        // equal amounts beside each other are no headings
        let values = |&(f, l): &(usize, usize)| shown[f..=l].iter().any(|t| amount(t) && !years(t));
        if groups.iter().any(values) {
            continue;
        }
        if groups.is_empty() {
            continue;
        }
        // headings under a row of years that repeats, one for each group and centred on it: "Net sales" and "Segment income"
        // under "2015 | 2014 | 2013 | 2015 | 2014 | 2013"
        let of_years = headed_columns.iter().filter(|c| groups.iter().any(|&(f, l)| f <= c.0 && c.0 <= l)).all(|c| years(&c.2));
        if of_years && i + 1 < placed.len() {
            let p = &placed[i + 1];
            let own: Vec<(usize, usize, usize)> = groups.iter().filter_map(|&(f, l)| {
                let over = |c: &Blk, (f, l): (usize, usize)| c.x() < body[l].1 && c.rt() > body[f].0;
                let mut cs = (0..p.cells.len()).filter(|&j| over(&p.cells[j], (f, l)));
                let j = cs.next().filter(|_| cs.next().is_none())?;
                let (c, t) = (&p.cells[j], cell_text(&p.cells[j]));
                let row: Vec<&Blk> = placed_cells[i].iter().filter(|d| over(d, (f, l))).collect();
                if row.is_empty() {
                    return None;
                }
                let mid = (py::min_of(row.iter().map(|d| d.x())) + py::max_of(row.iter().map(|d| d.rt()))) / 2.0;
                (!p.titles[j] && c.has_boxes() && head_like(c) && !years(&t) && groups.iter().filter(|&&g| over(c, g)).count() == 1
                    && ((c.x() + c.rt()) / 2.0 - mid).abs() <= py::max_of(c.r().boxes.iter().map(|b| b.lh()))).then_some((j, f, l))
            }).collect();
            if own.len() == groups.len() {
                let p = &mut placed[i + 1];
                for (j, f, l) in own {
                    (p.ks[j], p.boxes[j]) = (f, (body[f].0, body[l].1));
                }
                texts[i + 1] = fields_of(&p.cells, &p.ks, &g_);
            }
        }
        // the cell of row n that heads the group from column f to column l: it lines up with the group, and stands over
        // no other group and beside no other cell over this one
        let head_of = |n: usize, (f, l): (usize, usize)| -> Option<usize> {
            let p = &placed[n];
            let over = |c: &Blk, (f, l): (usize, usize)| c.x() < body[l].1 && c.rt() > body[f].0;
            let own: Vec<usize> = (0..p.cells.len()).filter(|&j| over(&p.cells[j], (f, l))).collect();
            let [j] = own[..] else { return None };
            let c = &p.cells[j];
            let others: Vec<Blk> = p.cells.iter().filter(|d| !identical(Some(*d), Some(c))).cloned().collect();
            (!p.titles[j] && c.has_boxes() && groups.iter().filter(|&&g| over(c, g)).count() == 1 && lines_up(c, f, l, &others, &g_, &body, horizontals, &placed_cells[n + 1])).then_some(j)
        };
        // the cell of row n that is the heading of the group from column f to column l although it does not line up with it,
        // if row n has one such cell for each group (one_each): "2017 Quarters" to the left of the middle of its four
        // columns, "Training, step one" at the left of its two. A cell centred on one heading of the group, or set at its
        // edge, is the heading of that column alone, unless a rule under it covers the group. Half a line height between two
        // edges is allowed, because the last letter of one can reach further right: "Net of" over "Accumulated". A cell
        // under a heading that lines up with the group and has a rule under it is not the heading of the group: "Rating
        // Tier" under "Life Insurance Subsidiary"
        let beside = |n: usize, (f, l): (usize, usize)| -> Option<usize> {
            let p = &placed[n];
            let over = |c: &Blk, (f, l): (usize, usize)| c.x() < body[l].1 && c.rt() > body[f].0;
            let own: Vec<usize> = (0..p.cells.len()).filter(|&j| over(&p.cells[j], (f, l))).collect();
            let [j] = own[..] else { return None };
            let c = &p.cells[j];
            if p.titles[j] || !c.has_boxes() || !head_like(c) || groups.iter().filter(|&&g| over(c, g)).count() != 1 {
                return None;
            }
            let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
            let near = |a: f64, b: f64| (a - b).abs() <= lh / 2.0;
            let ruled = rule_between(c, &placed_cells[n + 1], horizontals)
                .is_some_and(|(a, b)| a <= (body[f].0 + body[f].1) / 2.0 && (body[l].0 + body[l].1) / 2.0 <= b);
            let headed_above = n > 0 && placed_cells[n - 1].iter().any(|d| over(d, (f, l)) && centred_on(d.x(), d.rt(), f, l, &g_, &body)
                && rule_between(d, &placed_cells[n], horizontals).is_some());
            let of_one = placed_cells[n + 1].iter().filter(|d| over(d, (f, l)))
                .any(|d| near(c.x(), d.x()) || near(c.rt(), d.rt()) || ((c.x() + c.rt()) - (d.x() + d.rt())).abs() <= lh);
            (!headed_above && (ruled || !of_one)).then_some(j)
        };
        // whether the cells of row n over the groups are all upper lines of the names under them (line_of)
        let lines = |n: usize| {
            let own: Vec<&Blk> = placed_cells[n].iter().filter(|c| groups.iter().any(|&(f, l)| c.x() < body[l].1 && c.rt() > body[f].0)).collect();
            !own.is_empty() && own.iter().all(|c| line_of(c, &placed_cells[n + 1], horizontals).is_some())
        };
        // the row of the groups' heads: the one over the row that repeats, or, over rows of upper lines alone, one that
        // has a head for each group, none of them an upper line itself (»2013« over »Weighted-Average« over »Exercise
        // Price«, beside »Shares«)
        let whole = |n: usize, g: (usize, usize)| head_of(n, g).is_some_and(|j| line_of(&placed[n].cells[j], &placed_cells[n + 1], horizontals).is_none());
        let r = (0..i - 1).rev().take_while(|&n| lines(n + 1)).find(|&n| groups.iter().all(|&g| whole(n, g))).unwrap_or(i - 1);
        let one_each = r == i - 1 && groups.iter().all(|&g| head_of(r, g).or_else(|| beside(r, g)).is_some());
        let heads: Vec<(usize, usize, usize)> = groups.iter().filter_map(|&(f, l)| {
            head_of(r, (f, l)).or_else(|| if one_each { beside(r, (f, l)) } else { None }).map(|j| (j, f, l))
        }).filter(|&(j, f, l)| {
            let c = &placed[r].cells[j];
            // the upper line of a heading in the row under it, not the heading of the group: it is centred on that heading,
            // which is not the middle one of the group, and not on the group, "United" over "States" beside "Int'l", or a
            // cell in the row over it lines up with the group already
            let lh = py::max_of(c.r().boxes.iter().map(|b| b.lh()));
            let off = |a: f64, b: f64| ((c.x() + c.rt()) / 2.0 - (a + b) / 2.0).abs();
            let row: Vec<&Blk> = placed_cells[r + 1].iter().filter(|e| e.x() < body[l].1 && e.rt() > body[f].0).collect();
            let of_group = if row.is_empty() { 0.0 } else { off(py::min_of(row.iter().map(|e| e.x())), py::max_of(row.iter().map(|e| e.rt()))) };
            let words = !years(&cell_text(c)) && !dated(&cell_text(c)) && rule_between(c, &placed_cells[r + 1], horizontals).is_none();
            let line = r == i - 1 && (words && row.iter().enumerate().any(|(q, d)| 2 * q + 1 != row.len() && off(d.x(), d.rt()) <= lh / 2.0 && off(d.x(), d.rt()) + EDGE_NOISE * lh < of_group)
                || line_of(c, &placed_cells[i], horizontals).is_some() && r > 0 && placed_cells[r - 1].iter().any(|d| {
                    let rest: Vec<Blk> = placed_cells[r - 1].iter().filter(|e| !identical(Some(*e), Some(d))).cloned().collect();
                    d.x() < body[l].1 && d.rt() > body[f].0 && lines_up(d, f, l, &rest, &g_, &body, horizontals, &placed_cells[r])
                }));
            // the heading has a rule or a fill of its own that covers a column beside the group as well: "December 31, 2010"
            // over the period, the cost and the amortization, where the cost and the amortization of 2009 follow
            let own = placed[r].boxes[j];
            let wider = own != (c.x(), c.rt()) && (0..ng + 1).any(|m| {
                let mid = (body[m].0 + body[m].1) / 2.0;
                (m < f || m > l) && !signs[m] && !marks[m] && own.0 <= mid && mid <= own.1
            });
            // a rule between the cell and the row under it covers fewer columns than the group: the cell is the heading of
            // those, "Unrealized" over "Gains | Losses" between "Amortized Cost" and "Fair Value"
            let short = rule_between(c, &placed_cells[r + 1], horizontals).is_some_and(|(a, b)| a > (body[f].0 + body[f].1) / 2.0 || b < (body[l].0 + body[l].1) / 2.0);
            !line && !short && !wider && !headed.iter().any(|&(n, a, b)| n == r && a <= f && l <= b)
        }).collect();
        if r < i - 1 {
            headed.extend(heads.iter().map(|&(_, f, l)| (r, f, l)));
        }
        for (j, f, l) in heads {
            // the heading, and the lines of the same heading in the rows over it: "Year Ended" over "December 31,"
            let (mut n, mut j) = (r, j);
            loop {
                let p = &mut placed[n];
                (p.ks[j], p.boxes[j]) = (f, (body[f].0, body[l].1));
                texts[n] = fields_of(&p.cells, &p.ks, &g_);
                let own = p.cells[j].clone();
                let Some(up) = n.checked_sub(1).and_then(|m| {
                    let line = |c: &Blk| line_of(c, &placed_cells[n], horizontals).is_some_and(|d| identical(Some(d), Some(&own)));
                    placed[m].cells.iter().position(|c| c.has_boxes() && !cell_text(c).is_empty() && line(c)).filter(|&q| !placed[m].titles[q])
                }) else { break };
                (n, j) = (n - 1, up);
            }
        }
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
            // the rule between the heading and the row under it, also where the rule goes on under the headings beside it
            let bound = rule_between(&c, &cells_under, horizontals);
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
                let centred = |a: f64, b: f64| ((c.x() + c.rt()) / 2.0 - (a + b) / 2.0).abs() <= lh;
                // the headings under it, if each column has one
                let row: Vec<&(Blk, usize, G2)> = under.iter().filter(|u| u.1 > labels).collect();
                let every = (labels + 1..ng + 1).filter(|&m| !signs[m] && !marks[m]).all(|m| row.iter().any(|u| u.1 == m || u.1 + 1 == m && signs[u.1]));
                let on_row = row.len() >= 2 && every && centred(row[0].0.x(), row[row.len() - 1].0.rt());
                top && others.is_empty() && labels < ng && (centred(a, b) || on_row)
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
        // a box over the line's one column, or over it and columns of currency signs (run_headed), says no more than the
        // line does
        let bx = placed[n].boxes[j];
        let one = bx == (body[k].0, bx.1) && (k..ng + 1).any(|m| bx.1 == body[m].1 && (k..m + 1).filter(|&i| !signs[i]).count() == 1);
        if placed[n].titles[j] || k == 0 || c.r().set_in.is_some() || marks_only(&cell_text(&c)) || bx != (c.x(), c.rt()) && !one {
            continue;
        }
        let at_edge = edges[k].is_some_and(|e| set_at(std::slice::from_ref(&c), e, lh))
            || starts[k].is_some_and(|s| c.r().boxes.iter().all(|b| (b.x() - s).abs() <= EDGE_NOISE * lh));
        // a rule that ends in the gutter does not reach the column after it
        let end = |kq: usize, b: G2| (kq..=dividers.iter().filter(|&&x| x < b.1).count().max(kq)).rev().find(|&k| k == kq || body[k].0 < b.1).unwrap_or(kq);
        let cells_in = |i: usize| -> Vec<(Blk, usize, G2)> { texted(&placed[i]).into_iter().map(|q| (placed[i].cells[q].clone(), placed[i].ks[q], placed[i].boxes[q])).collect() };
        // what stands over each column: the cells of the row over the line and, over the columns it has no cell in, those
        // of the rows over that one, as long as no row has an amount: »2006« beside »As Restated« under »2005« and under
        // »2004«. A cell over a column that has one already is left out
        let no_values = |cs: &[(Blk, usize, G2)]| cs.iter().all(|(d, _, _)| { let t = cell_text(d); !amount(&t) || years(&t) });
        let mut over = cells_in(o);
        if no_values(&over) {
            for i in (0..o).rev() {
                let upper = cells_in(i);
                if !no_values(&upper) {
                    break;
                }
                let free: Vec<(Blk, usize, G2)> = upper.into_iter().filter(|(_, ku, bu)| over.iter().all(|(_, kq, bq)| end(*ku, *bu) < *kq || end(*kq, *bq) < *ku)).collect();
                over.extend(free);
            }
        }
        over.sort_by(|a, b| a.0.x().partial_cmp(&b.0.x()).unwrap_or(std::cmp::Ordering::Equal));
        let ends: Vec<usize> = over.iter().map(|(_, kq, b)| end(*kq, *b)).collect();
        let under: Vec<Blk> = (n + 1..placed.len()).map(|i| texted(&placed[i]).into_iter().map(|q| placed[i].cells[q].clone()).collect::<Vec<_>>())
            .find(|r| !r.is_empty()).unwrap_or_default();
        // under the line, the columns have a value a unit can be of: no date, no years and no percentage
        let measured = |a: usize, b: usize| {
            let texts: Vec<String> = placed[n + 1..].iter().flat_map(|p| texted(p).into_iter().filter(|&q| a <= p.ks[q] && p.ks[q] <= b).map(|q| cell_text(&p.cells[q])).collect::<Vec<_>>()).collect();
            texts.iter().any(|t| valued(t) && !t.contains('%') && !years(&without_note(t)) && !dated(&without_note(t)))
        };
        // the rules drawn down a gutter at the height of the line or of the cells over it
        let (h, ho) = (cells_height(std::slice::from_ref(&c)), cells_height(&over.iter().map(|d| d.0.clone()).collect::<Vec<_>>()));
        let (low, high) = (py::min(h.0, ho.0), py::max(h.1, ho.1));
        let walls: Vec<bool> = g_.iter().map(|&(lo, hi)| verticals.iter().any(|&(x, a, b)| lo <= x && x <= hi && overlaps(a, b, low, high))).collect();
        if let Some((kf, kl)) = lone_under(&c, &over, &under, &ends, &body, (&walls, &signs), horizontals, &measured, at_edge) {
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
    // the upper line of the name of one column (line_of) heads that column alone, as the line under it does: »North«
    // over »America«, beside »International«, »exercise« over »price«, which were centred on two columns of the body as
    // well. The rows over the first row with an amount are read so from the bottom up, for a column with an amount in it.
    // A line keeps the columns it has where the line under it covers several (»Pension« over »Plan Benefits«), and where
    // it is centred on a run of the heads under it
    let holds = |at: &IndexMap<usize, (Vec<Blk>, G2)>| at.values().any(|(cs, _)| cs.iter().any(value));
    let first_amount = cells_at.iter().position(holds).unwrap_or(0);
    for n in (0..first_amount).rev() {
        let Some(r) = (n + 1..first_amount).find(|&r| !cells_at[r].is_empty()) else { continue };
        let under_row: Vec<(Blk, usize)> = cells_at[r].iter().flat_map(|(&k, (cs, _))| cs.iter().map(move |c| (c.clone(), k))).collect();
        let under_row = py::sorted_by_key(under_row, |u| u.0.x());
        let cells: Vec<Blk> = under_row.iter().map(|u| u.0.clone()).collect();
        for (&k, (cs, bx)) in &cells_at[n] {
            let own_box = *bx == (py::min_of(cs.iter().map(|c| c.x())), py::max_of(cs.iter().map(|c| c.rt())));
            if k <= labels || k >= ng || cs.len() != 1 || !own_box || !texts[n][k].truthy() || texts[n][k + 1] != Field::Left || texts[r][k] == Field::Up {
                continue;
            }
            let m = (k + 1..ng + 1).take_while(|&j| texts[n][j] == Field::Left).last().unwrap_or(k);
            let Some(d) = line_of(&cs[0], &cells, horizontals) else { continue };
            let Some(kd) = under_row.iter().find(|u| identical(Some(&u.0), Some(d))).map(|u| u.1) else { continue };
            // the columns the line under it covers: one column, and columns of currency signs. Each end of the upper line
            // stands within their dividers or over the text of the lower one
            let md = (kd + 1..ng + 1).take_while(|&j| texts[r][j] == Field::Left).last().unwrap_or(kd);
            let one = texts[r][kd].truthy() && (kd..=md).filter(|&j| !signs[j]).count() == 1;
            let within = (kd == 0 || py::min(dividers[kd - 1], d.x()) <= bx.0) && (md == ng || bx.1 <= py::max(dividers[md], d.rt()));
            let valued = cells_at[r + 1..].iter().any(|at| (kd..=md).any(|j| at.get(&j).is_some_and(|(cs, _)| cs.iter().any(value))));
            if (kd, md) == (k, m) || kd < k || m < md || !one || !within || !valued || !centred_runs(&cs[0], &cells).is_empty() {
                continue;
            }
            let name = std::mem::replace(&mut texts[n][k], Field::Text(String::new()));
            for j in k + 1..m + 1 {
                texts[n][j] = if kd < j && j <= md { Field::Left } else { Field::Text(String::new()) };
            }
            texts[n][kd] = name;
        }
    }
    // a row without text is only the tail of a hyphenation
    (texts.into_iter().map(|fields| if fields.iter().any(|f| f.truthy()) { Some(fields) } else { None }).collect(), used_things)
}

/// Line distances, in line heights, are told apart at a tenth: the page's line spacing is measured so (spacing_of)
const SPACING_STEP: f64 = 0.1;

/// A number with no dash after it: »2015 –« over »2016« is the first line of a range.
fn number_alone(t: &str) -> bool {
    let t = crate::heads::plain(t);
    crate::heads::number(&t) && !t.trim_end().ends_with(|c| unicode::category(c) == "Pd")
}

/// The position of one piece of text of a table row: its left and right edge, its baseline and its line height.
struct TextPosition {
    left: f64,
    right: f64,
    baseline: f64,
    line_height: f64,
}

/// The positions of the texts of a table row, by column. Where the row has as many blocks as texts, both are in the
/// same order from left to right, and a text has the positions of its block. Otherwise one block can hold the text of
/// several columns (»2018 2017« over two columns), or several blocks the text of one. The words of the blocks are then
/// assigned to the texts from left to right. Returns None where the blocks and the texts do not have the same words.
fn text_positions(row: &Rw, fields: &[Field]) -> Option<HashMap<usize, Vec<TextPosition>>> {
    let blocks: Vec<Blk> = row.r().cells.iter().filter(|c| c.has_boxes() && !cell_text(c).is_empty()).cloned().collect();
    let texts: Vec<(usize, &String)> = fields.iter().enumerate().filter_map(|(m, f)| match f { Field::Text(t) if !t.is_empty() => Some((m, t)), _ => None }).collect();
    if blocks.len() == texts.len() {
        let at = |c: &Blk| c.r().boxes.iter().map(|b| TextPosition { left: b.x(), right: b.rt(), baseline: b.baseline(), line_height: b.lh() }).collect();
        return Some(texts.iter().map(|t| t.0).zip(py::sorted_by_key(blocks, |c| c.x()).iter().map(at)).collect());
    }
    let mut words: Vec<(String, TextPosition)> = blocks.iter().flat_map(|c| c.r().boxes.iter().flat_map(|b| b.r().words.clone()).collect::<Vec<_>>())
        .map(|w| { let w = w.r(); (w.text.trim().to_string(), TextPosition { left: w.x, right: w.r, baseline: w.y, line_height: w.lh }) }).filter(|w| !w.0.is_empty()).collect();
    words.sort_by(|a, b| a.1.left.total_cmp(&b.1.left));
    let mut out = HashMap::default();
    for (m, t) in texts {
        let mut own = vec![];
        for word in crate::heads::plain(t).split_whitespace() {
            own.push(words.remove(words.iter().position(|w| w.0 == word)?).1);
        }
        out.insert(m, own);
    }
    words.is_empty().then_some(out)
}

/// Joins the lines of a column heading into one cell where another cell of their rows covers several columns. head_lines
/// leaves such rows as they are: »Thousands of« over »U.S. dollars« beside »Millions of yen« over three columns, and
/// »Valuation« over »gains (losses)« beside »Contract amount« over two. Two cells are lines of one column heading where
///
///   - their rows are header rows (head_rows) next to each other, and one of the rows has a cell over several columns,
///   - they cover the same columns, and not the first column,
///   - one stands over the other on the page, and the lower one is at most WIDE line heights under the upper one, and
///   - no rule that shows on the page lies between them.
///
/// The upper one is a heading of its own, over the cells under it, where
///
///   - it is a number, as a year over a unit is,
///   - it is underlined and the lower one is not,
///   - it is centred on several cells of the lower row, with no other cell of its line over them, or
///   - the lower one is a number beside another one that no cell stands over: »Stock Options« over the middle one of
///     three years.
///
/// Where each cell of the upper row is the first line of such a heading, the two rows become one. Otherwise, where the
/// upper row has a cell over several columns with several cells under it, the column heading is one cell over both rows.
pub fn column_headings_joined(rows: Vec<(Rw, Vec<Field>)>, joinable: &[bool], horizontals: &[Rule], shown_across: &[Rule]) -> Vec<(Rw, Vec<Field>)> {
    let width = rows.first().map_or(0, |r| r.1.len());
    let covers = |f: &[Field], m: usize| (m + 1..f.len()).take_while(|&j| f[j] == Field::Left).last().unwrap_or(m);
    let filled = |f: &[Field]| -> Vec<usize> { (0..f.len()).filter(|&m| f[m].truthy()).collect() };
    if width < 3 || rows.iter().any(|r| r.1.len() != width) || !rows.iter().any(|r| r.1.contains(&Field::Left)) {
        return rows;
    }
    let heads: HashSet<usize> = crate::heads::head_rows(&rows, horizontals).into_iter().collect();
    let mut positions: Vec<HashMap<usize, Vec<TextPosition>>> = rows.iter().enumerate().map(|(k, (row, f))| {
        let of_row = if heads.contains(&k) { text_positions(row, f) } else { None };
        of_row.unwrap_or_default()
    }).collect();
    let mut rows: Vec<Option<(Rw, Vec<Field>)>> = rows.into_iter().map(Some).collect();
    let extent = |b: &[TextPosition]| (py::min_of(b.iter().map(|x| x.left)), py::max_of(b.iter().map(|x| x.right)));
    for k in (1..rows.len()).rev() {
        let j = k - 1;
        if !heads.contains(&j) || !heads.contains(&k) || joinable.get(j) != Some(&true) || joinable.get(k) != Some(&true) {
            continue;
        }
        let (Some((over, fj)), Some((under, fk))) = (rows[j].clone(), rows[k].clone()) else { continue };
        if !fj.contains(&Field::Left) && !fk.contains(&Field::Left) || fj.contains(&Field::Up) || positions[j].is_empty() || positions[k].is_empty() {
            continue;
        }
        let lines = |m: usize| -> bool {
            let (Some(a), Some(b)) = (positions[j].get(&m), positions[k].get(&m)) else { return false };
            let ((a0, a1), (b0, b1)) = (extent(a), extent(b));
            let lh = py::median(a.iter().map(|x| x.line_height));
            let (foot, top) = (py::min_of(a.iter().map(|x| x.baseline)), py::max_of(b.iter().map(|x| x.baseline)));
            let run = || {
                let mut cells: Vec<(f64, f64)> = positions[k].values().map(|b| extent(b)).collect();
                cells.sort_by(|p, q| p.0.total_cmp(&q.0));
                // a cell whose lowest baseline is half a line height or more over this one's top line is of another row
                // on the page
                let level = |c: &[TextPosition]| py::min_of(c.iter().map(|x| x.baseline)) < py::max_of(a.iter().map(|x| x.baseline)) + lh / 2.0;
                let clear = |x0: f64, x1: f64| !positions[j].iter().any(|(&i, c)| i != m && level(c) && overlaps(extent(c).0, extent(c).1, x0, x1));
                (0..cells.len()).any(|f| (f + 1..cells.len()).any(|l| {
                    let (x0, x1) = (cells[f].0, py::max_of(cells[f..=l].iter().map(|c| c.1)));
                    ((x0 + x1 - a0 - a1) / 2.0).abs() <= lh / 2.0 && clear(x0, x1)
                }))
            };
            let (Field::Text(first), Field::Text(second)) = (&fj[m], &fk[m]) else { return false };
            // a heading over one of several numbers, such as years, with nothing over the number before or after it
            let several = || {
                let next = [(1..m).rev().find(|&i| fk[i].truthy()), (m + 1..width).find(|&i| fk[i].truthy())];
                number_alone(second) && !crate::heads::plain(first).trim_end().ends_with(|c| unicode::category(c) == "Pd") && next.into_iter().flatten().any(|i| {
                    matches!(&fk[i], Field::Text(t) if number_alone(t)) && !filled(&fj).iter().any(|&u| u <= i && i <= covers(&fj, u))
                })
            };
            // the whole of the text is underlined
            let underlined = |t: &str| {
                let mut of_line = false;
                let mut parts = t.split_inclusive('>').flat_map(|p| p.split_once('<').map_or(vec![p.to_string()], |(a, b)| vec![a.to_string(), format!("<{b}")]));
                !t.is_empty() && parts.all(|p| match p.as_str() {
                    "<u>" => { of_line = true; true }
                    "</u>" => { of_line = false; true }
                    p => p.starts_with('<') || p.trim().is_empty() || of_line,
                })
            };
            m > 0 && !(underlined(first) && !underlined(second)) && !several() && covers(&fj, m) == covers(&fk, m) && overlaps(a0, a1, b0, b1) && top < foot && foot - top <= WIDE * lh
                && !number_alone(first)
                && !shown_across.iter().any(|r| top < r.0 && r.0 < foot && overlaps(r.1, r.2, py::min(a0, b0), py::max(a1, b1)))
                && !run()
        };
        let upper = filled(&fj);
        let joined: Vec<usize> = upper.iter().copied().filter(|&m| lines(m)).collect();
        // a cell over several columns with cells of the lower row under it
        let group = upper.iter().any(|&m| covers(&fj, m) > m && filled(&fk).iter().filter(|&&i| m <= i && i <= covers(&fj, m)).count() > 1);
        let whole = joined.len() == upper.len();
        if joined.is_empty() || !whole && !group {
            continue;
        }
        let (mut fj, mut fk) = (fj, fk);
        for &m in &joined {
            let (Field::Text(a), Field::Text(b)) = (&fj[m], &fk[m]) else { continue };
            let heading = Field::Text(format!("{a}<br>{b}"));
            // the boxes of the lines are one cell's, for a line over them
            let (from, to) = if whole { (j, k) } else { (k, j) };
            let more = positions[from].remove(&m).unwrap_or_default();
            positions[to].entry(m).or_default().extend(more);
            if whole {
                fk[m] = heading;
            } else {
                fj[m] = heading;
                fk[m] = Field::Up;
            }
        }
        if whole {
            // an empty cell of the upper row that goes on in the lower one is the lower one's now
            for m in (0..width).filter(|&m| fk[m] == Field::Up).collect::<Vec<_>>() {
                fk[m] = fj[m].clone();
            }
            // the row over takes its place, for the rows over it in their turn
            let cells: Vec<Blk> = over.r().cells.iter().chain(under.r().cells.iter()).cloned().collect();
            rows[j] = Some((Row::new(cells), fk));
            positions[j] = std::mem::take(&mut positions[k]);
            rows[k] = None;
        } else {
            rows[j] = Some((over, fj));
            rows[k] = Some((under, fk));
        }
    }
    rows.into_iter().flatten().collect()
}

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
        rows[k].1.iter().map(|f| matches!(f, Field::Text(t) if number_alone(t))).collect()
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
    let value = |t: &str| amount(t.trim_start_matches(|c: char| c.is_whitespace() || unicode::category(c) == "Sc"));
    value(&bare(t)) || value(&without_note(t))
}

/// A cell's text (bare) without the mark of a note after it, one or two characters in parentheses: »9,540« of
/// »9,540 (a)«, »2023« of »2023 (b)«. Parentheses with nothing before them, a negative number's, stay: »(12)«.
fn without_note(t: &str) -> String {
    let b = bare(t);
    let note = b.strip_suffix(')').and_then(|b| b.rfind('(').map(|at| (&b[..at], &b[at + 1..])));
    note.filter(|(text, mark)| !text.trim().is_empty() && (1..=2).contains(&mark.chars().count())).map_or(b.as_str(), |(text, _)| text.trim_end()).to_string()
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

/// x glyph height: the greatest distance from a table up to a line that has a heading over each of its value columns.
/// In the test documents such lines belong to the table at distances up to 3.1. From 3.6 they are page headers.
const HEADER_GAP: f64 = 3.5;

/// The gutters the rows have in common, from the left. Each row's gutters are merged with those of the rows that have
/// more cells.
pub fn common_gutters(rows: &[Rw]) -> Vec<G2> {
    let mut gutters: Vec<G2> = vec![];
    for r in py::sorted_by_key(rows.iter().cloned(), |r| -(r.r().cells.len() as i64)) {
        let gs: Vec<G2> = r.r().gutters().into_iter().filter(|&(lo, hi)| lo < hi).collect();
        gutters = merge(&gutters, &gs);
    }
    gutters.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    gutters
}

/// Returns whether a row of cells above a table is a line of running text with wide spaces, for example in a justified
/// paragraph, and not a row of column headings. It has more words than the table has columns, and the gaps between its
/// cells are at most EDGE_NOISE glyph heights wider than the median gap between the words inside the cells. The number
/// of words is needed because several headings can be in one cell with equal gaps: »2008 2007 2006« in a row of years.
fn evenly_spaced(cells: &[Blk], columns: usize) -> bool {
    let lines: Vec<Bx> = cells.iter().flat_map(|c| c.r().boxes.clone()).collect();
    if lines.iter().map(|x| x.r().words.len()).sum::<usize>() <= columns {
        return false;
    }
    let inside: Vec<f64> = lines.iter().flat_map(|x| {
        let words = x.r().words.clone();
        words.windows(2).map(|w| w[1].r().x - w[0].r().r).collect::<Vec<_>>()
    }).collect();
    let height = py::max_of(lines.iter().map(|x| x.lh()));
    !inside.is_empty() && cells.windows(2).all(|c| c[1].x() - c[0].rt() <= py::median(inside.iter().copied()) + EDGE_NOISE * height)
}

/// Returns the rows as a part: a block, a row or a table. `passes` is the field of that name of a table.
fn part_of(rows: &[Rw], passes: bool) -> Part {
    match rows {
        [r] if r.r().cells.len() == 1 => Part::Block(r.r().cells[0].clone()),
        [r] => Part::Row(r.clone()),
        _ => {
            let t = Table::of(rows[0].clone(), passes);
            for r in &rows[1..] {
                t.w().add(r.clone());
            }
            Part::Table(t)
        }
    }
}

/// Returns the blocks of a row or a table that are to the right of the first column of the table below it, when the two
/// have the same columns. Returns no blocks otherwise. `values` holds the horizontal extents of the lower table's value
/// columns, and `edge` is the gutter after its first column. The columns are the same when there are equally many to
/// the right of `edge` and each is nearer to the value column with the same number than to any other.
///
/// The columns are compared, and not the single blocks, because a block of a header does not always overlap the values
/// it belongs to: »2011« over four columns is in the gap between the second and the third, and »Gross«, the first line
/// of »Gross / Amounts / Offset in the«, is beside the narrow values below it.
fn blocks_over_same_columns(part: &Part, values: &[G2], edge: G2) -> Vec<Blk> {
    let rows: Vec<Rw> = match part {
        Part::Row(r) => vec![r.clone()],
        Part::Table(t) if !t.r().slots.as_ref().is_some_and(|s| !s.is_empty()) => t.r().rows.clone(),
        _ => vec![],
    };
    let blocks: Vec<Blk> = rows.iter().flat_map(|r| r.r().cells.clone()).collect();
    if values.len() < 2 || blocks.is_empty() || !blocks.iter().all(|b| b.has_boxes()) {
        return vec![];
    }
    let gutters = common_gutters(&rows);
    // the horizontal extent of each column's blocks, without the blocks that span a gutter
    let columns: Vec<G2> = (0..gutters.len() + 1).filter_map(|m| {
        let (lo, hi) = (if m > 0 { gutters[m - 1].1 } else { f64::NEG_INFINITY }, gutters.get(m).map_or(f64::INFINITY, |g| g.0));
        let own: Vec<&Blk> = blocks.iter().filter(|b| lo <= b.x() && b.rt() <= hi).collect();
        (!own.is_empty()).then(|| (py::min_of(own.iter().map(|b| b.x())), py::max_of(own.iter().map(|b| b.rt()))))
    }).filter(|c| c.0 > edge.0).collect();
    let gap = |c: &G2, v: &G2| py::max(py::max(v.0 - c.1, c.0 - v.1), 0.0);
    // a column to the right of the lower table is not one of its columns: »Retiree Medical« over the years of a header
    // whose other years were read as a table of three columns
    let right = values[values.len() - 1].1;
    let same = columns.len() == values.len() && columns.iter().all(|c| c.0 < right) && columns.iter().enumerate().all(|(i, c)| {
        values.iter().enumerate().all(|(j, v)| i == j || gap(c, &values[i]) < gap(c, v))
    });
    if same { blocks.into_iter().filter(|b| b.x() > edge.0).collect() } else { vec![] }
}

/// The parts with each table's head in it. A table's columns are known when its rows are read, and not before, so
/// its head is found from the table, upwards: the lines right over it that stand over its columns and name them.
///
/// Such a line is plain text read right before the table. It begins right of the first column's end - a column of
/// currency signs set apart is its values', and no first column - and ends within the table; it stands over a column
/// right of the first, and over several it stands centred on them, within WIDE times its height, or centred on all the
/// columns right of the first, within its height. Or it stands in the
/// first column, with a line over the other columns over it, or beside it where those are words: it names that
/// column or the rows under it - numbers beside a line in the first column are a row of values. Or, in a table of
/// figures, it is a heading of the first rows, one line alone at its height with a line over the other columns over it:
/// »ASSETS« between »2009 2008« and the first row of a balance sheet.
///
/// It is no line of values - digits and no letter, years apart, which name columns; it is set no larger than the
/// table's largest line; it is no paragraph, whose lines begin at the same place and are not centred on one another;
/// and no cell's text, which over one column begins where the column's cells begin and is set as they are. Nothing
/// that is not taken with it stands beside it at its height within the table's width: a line with other text beside
/// it is that text's. It stands no further over what is under it - a row of the table, a line of the head - than
/// HALFWAY times the height of the table's lines, or HEADER_GAP times when it is in or below the lowest line that has a
/// heading over each value column. For this, the lowest line of a block, »2018 2017«, is split at the
/// column gaps of the table if it can be. If several headings are side by side over the same column, the lowest line of
/// them and all lines above it are not part of the header. The exception is two columns that were detected as one, as
/// they can be if no row has a value in both: »Filed Herewith« with »X« in some rows, and »Form« with »10-Q« in others.
/// The two headings are used if there is a position between them that no cell crosses. And from the top, a line alone at its height in the table's
/// middle is the table's title or its caption.
///
/// A list has no head: its markers stand alone in its first column; and a marker alone - a bullet, »a)«, »1.« - is
/// no cell of a head, unless it is the mark of a note, which stands in the cell of the text it follows. A block whose lines stand over columns of their
/// own - their middles in different columns, or one of them cut at a gutter - is a row a line, each line judged as a
/// line of its own; the rows of the head are its levels, each block as many rows up as blocks stand under it. The
/// table's columns are its rows': where a row would be written otherwise with the head over it than without, the
/// lines are not its head. If the header divides a column in two, each row must have more cells than before and the
/// same cell contents.
///
/// The header can also have been read as the last rows of the table above: »December 31, | 2015 | 2014« below the rows
/// of another table. This is examined for a numeric table with two value columns or more and no header of its own. If
/// the last rows of the table above hold only headings, and have one over each value column, the rows of the header
/// move to this table. Rows with several cells directly below the last value of the table above that are not in the
/// header stay in that table. The lines between these and the header, as the title »Note 3—PROPERTY AND EQUIPMENT«,
/// become text between the two tables.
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
        let g_ = common_gutters(&rows);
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
            own.is_empty() || !own.iter().all(|c| marks_only(&crate::heads::plain(&cell_text(c))))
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
        // a line over several columns, in the middle of these or of all the columns right of the first, within its height
        let over_group = |b: &Blk| {
            let ms = run_of(b.x(), b.rt());
            let middle = |e: G2| ((b.x() + b.rt()) / 2.0 - (e.0 + e.1) / 2.0).abs() <= lh(b);
            ms.len() > 1 && (middle((ext[ms[0]].unwrap().0, ext[ms[ms.len() - 1]].unwrap().1)) || whole.is_some_and(middle))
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
        // a line in the gap between two value columns and centred on the two is a heading over both, unless one of them has
        // other text over it at the height of the line: »2018« over »Units« and »Average price«
        let between_two = |b: &Blk| {
            let columns: Vec<usize> = (s + 1..ng + 1).filter(|&m| vals[m].is_some()).collect();
            let headed = |m: usize| texts.iter().any(|o| !identical(Some(o), Some(b)) && level_with(o, b) && vals[m].is_some_and(|e| overlaps(o.x(), o.rt(), e.0, e.1)));
            run_of(b.x(), b.rt()).is_empty() && columns.windows(2).any(|w| {
                let (l, r) = (vals[w[0]].unwrap(), vals[w[1]].unwrap());
                l.1 <= b.x() && b.rt() <= r.0 && ((b.x() + b.rt()) / 2.0 - (l.0 + r.1) / 2.0).abs() <= lh(b)
                    && !headed(w[0]) && !headed(w[1])
            })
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
            rule_under(b, &beside, horizontals, &[]).filter(|&(lo, hi)| lo > edge.0 && hi <= drawn_right + lh(b) && !run_of(lo, hi).is_empty())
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
        // a line of it is cut at the table's gutters (split_cell): heads of columns of their own on one line
        let cut_apart = |b: &Blk| b.r().boxes.iter().any(|x| split_cell(&block_of(vec![x.clone()]), &g_, &vals).len() > 1);
        // a line of it stands in the middle over the values of several columns, and a line under it over one of these, with
        // a text beside that one over each of the others: »As of December 31,« over 2008 and 2007, in one block with
        // »2008«. Not where the two lines have one middle: they are a name of one column, wider than its values
        let over_several = |b: &Blk| {
            let boxes = &b.r().boxes;
            let of = |x: f64, r: f64| -> Vec<usize> { (s + 1..ng + 1).filter(|&m| vals[m].is_some_and(|e| overlaps(x, r, e.0, e.1))).collect() };
            let mid = |x: &Bx| (x.x() + x.rt()) / 2.0;
            boxes.iter().any(|x| {
                let ms = of(x.x(), x.rt());
                let (Some(&f), Some(&l)) = (ms.first(), ms.last()) else { return false };
                // a column of currency signs right before the first of them is a part of it
                let begins = if f > s + 1 && vals[f - 1].is_none() { ext[f - 1] } else { None }.or(vals[f]).unwrap().0;
                f < l && (mid(x) - (begins + vals[l].unwrap().1) / 2.0).abs() <= x.lh() && boxes.iter().any(|y| {
                    let line = block_of(vec![y.clone()]);
                    let own = of(y.x(), y.rt());
                    let named = y.r().words.iter().any(|w| w.r().text.chars().any(unicode::isalnum));
                    named && y.top() < x.top() && own.len() == 1 && (mid(x) - mid(y)).abs() > x.lh() / 2.0
                        && ms.iter().all(|m| own.contains(m) || texts.iter().any(|o| o.id() != b.id() && level_with(o, &line) && of(o.x(), o.rt()).contains(m)))
                })
            })
        };
        // its lines stand over columns of their own: one is cut at a gutter, or their middles stand in different columns -
        // not where they are set right-aligned: the middle of »Unrealized«, longer than »Gross« and »Losses«, stands
        // over the currency signs before the values
        let lines_apart = |b: &Blk| {
            let boxes = &b.r().boxes;
            over_several(b) || boxes.iter().any(|x| !set_right(b) && slot_at((x.x() + x.rt()) / 2.0) != slot_at((boxes[0].x() + boxes[0].rt()) / 2.0)
                || split_cell(&block_of(vec![x.clone()]), &g_, &vals).len() > 1)
        };
        // names side by side: a line that ends past the table, its words apart by wide air that no gutter of the table
        // cuts it at, has a name over no column of the table - »Target Actual Status« over two columns of numbers and a
        // column of drawn squares
        let apart = |b: &Blk| split_cell(b, &g_, &vals).iter().any(|p| p.r().boxes.iter().any(|x| {
            let x = x.r();
            let pairs: HashSet<(u64, u64)> = x.words.windows(2).map(|w| (w[0].id(), w[1].id())).collect();
            x.line().r().gaps.iter().any(|g| g.r().wide && !g.r().group && pairs.contains(&(g.r().left.id(), g.r().right.id())))
        }));
        // the value columns, also those with only dashes
        let dashes = |m: usize| all.iter().any(|c| slots[m].0 <= c.x() && c.rt() <= slots[m].1 && bare(&cell_text(c)).chars().all(|h| unicode::category(h) == "Pd"));
        let value_columns: Vec<G2> = (s + 1..ng + 1).filter_map(|m| if dashes(m) { ext[m] } else { vals[m] }).collect();
        // a numeric table: most cells after the first column have no letter
        let after: Vec<String> = all.iter().filter(|c| c.x() > edge.0).map(cell_text).collect();
        let figures = 2 * after.iter().filter(|t| !crate::heads::plain(t).chars().any(unicode::isalpha)).count() > after.len();
        // a unit alone: »$«, »$’000«
        let unit = |b: &Blk| b.r().boxes.iter().all(|x| x.r().words.iter().all(|w| currency(&w.r().text) || thousands(&w.r().text)));
        // a cell with a value: a cell of dashes is one, and so is a cell with a line that begins with a decimal number, also
        // when letters follow it: »3.2x«, »0.45 to«. A cell without text counts as one, because it is no column heading
        let decimal = |b: &Blk| b.r().boxes.iter().any(|x| x.r().words.first().is_some_and(|w| {
            let c: Vec<char> = w.r().text.chars().skip_while(|&c| !unicode::isalnum(c)).collect();
            let n = c.iter().take_while(|c| unicode::isdigit(**c)).count();
            n > 0 && c.len() > n + 1 && matches!(c[n], '.' | ',') && unicode::isdigit(c[n + 1])
        }));
        let is_value = |c: &Blk| !c.has_boxes() || values(c) || decimal(c) || bare(&cell_text(c)).chars().all(|h| unicode::category(h) == "Pd");
        // the rows before the first value right of the first column already have text over each value column. One cell
        // can be over several columns
        let headed = {
            let own: Vec<Blk> = rows.iter().map(|r| r.r().cells.iter().filter(|c| c.x() > edge.0).cloned().collect::<Vec<Blk>>())
                .take_while(|cs| !cs.iter().any(&is_value)).flatten().filter(|c| !unit(c)).collect();
            value_columns.iter().all(|e| own.iter().any(|c| overlaps(c.x(), c.rt(), e.0, e.1)))
        };
        // the table directly above, with only blocks between: its index, the rows up to its last row with a value, and the
        // rows after that, which can be the header of this table. Only for a numeric table with two value columns or
        // more that has no header of its own: in a text table, a row without values is as often a row of data
        let last_rows: Option<(usize, Vec<Rw>, Vec<Rw>)> = out.iter().rposition(|p| !matches!(p, Part::Block(_))).filter(|_| figures && value_columns.len() > 1 && !headed).and_then(|i| match &out[i] {
            Part::Table(a) if !a.r().slots.as_ref().is_some_and(|s| !s.is_empty()) => {
                let a = a.r().rows.clone();
                let n = a.iter().rposition(|r| r.r().cells.iter().any(is_value)).map_or(0, |n| n + 1);
                (n < a.len()).then(|| (i, a[..n].to_vec(), a[n..].to_vec()))
            }
            _ => None,
        });
        // the cells of these rows that are not alone in their row: they can be column headings in a larger font than the
        // table, while a larger line that is alone is a title
        let side_by_side: HashSet<u64> = last_rows.iter().flat_map(|(_, _, rs)| rs).filter(|r| r.r().cells.len() > 1)
            .flat_map(|r| r.r().cells.clone()).map(|b| b.id()).collect();
        let stands_over = |b: &Blk| {
            if !above(b) || values(b) || b.rt() > x1 + lh(b) && apart(b) {
                return false;
            }
            let boxes = &b.r().boxes;
            // a head is set no larger than the table's largest line: a larger line over a table is its title
            if lh(b) > largest * (1.0 + EDGE_NOISE) && !side_by_side.contains(&b.id()) {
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
            names(b.x(), b.rt(), lh(b)) || ruled(b) || in_gutter(b) || between_two(b)
        };
        // the blocks of a header that was read as a row or a table of its own directly above this one
        let mut same = match &last_rows {
            Some((i, upper, _)) if i + 1 == out.len() && !upper.is_empty() => vec![],
            _ => out.last().map(|p| blocks_over_same_columns(p, &value_columns, edge)).unwrap_or_default(),
        };
        if let Some((i, _, lower)) = &last_rows {
            if same.is_empty() && i + 1 == out.len() {
                same = blocks_over_same_columns(&part_of(&lower[lower.len() - 1..], false), &value_columns, edge);
            }
        }
        let over_same_columns: HashSet<u64> = same.into_iter().filter(|b| above(b) && !values(b) && lh(b) <= largest * (1.0 + EDGE_NOISE)).map(|b| b.id()).collect();
        // a note's mark stands over the columns with its text
        let is_over = |b: &Blk| if over_same_columns.contains(&b.id()) { true } else if note(b) { texts.iter().any(|o| follows(o, b) && stands_over(o)) } else { stands_over(b) };
        // the results by block, because the conditions below ask for them many times
        let known: std::cell::RefCell<HashMap<u64, bool>> = Default::default();
        let over = |b: &Blk| {
            let found = known.borrow().get(&b.id()).copied();
            found.unwrap_or_else(|| { let r = is_over(b); known.borrow_mut().insert(b.id(), r); r })
        };
        // in the first column: words that begin in it, or as far left of it as its rows are set in under them (WIDE), and
        // end before the next begins
        // words, or a year, which names its rows
        let lettered = |b: &Blk| b.r().boxes.iter().any(|x| x.r().words.iter().any(|w| w.r().text.chars().any(unicode::isalpha) || year(&w.r().text)));
        // text to the left of the headings on a line that has a heading over each value column: »As of« before »Mar. 31,
        // 2005 | Mar. 31, 2004«. It belongs to the first column also when it begins to the right of the row labels
        let before_headings = |b: &Blk| {
            if value_columns.len() < 2 || b.rt() > value_columns[0].0 {
                return false;
            }
            let line: Vec<&Blk> = texts.iter().filter(|o| level_with(o, b) && over(o)).collect();
            line.iter().all(|o| b.rt() <= o.x())
                && value_columns.iter().all(|e| line.iter().any(|o| overlaps(o.x(), o.rt(), e.0, e.1)))
        };
        let in_first = |b: &Blk| above(b) && lettered(b) && !over(b) && b.x() >= x0 - WIDE * lh(b) && (b.rt() <= edge.1 && b.x() <= edge.0 || before_headings(b));
        // a heading of the table's first rows, between them and the names of the columns: one line within the table that
        // ends before the other columns, »ASSETS« in the middle of the names of the rows and their leaders, begins where
        // the first column does and reaches past it, »Senior unsecured notes:«, or stands centred on the table, each
        // within its height. The table is numeric: over columns of text such a line was a sentence or a title on
        // the pages it was tried on
        let heading = |b: &Blk| figures && above(b) && lettered(b) && !over(b) && !in_first(b) && b.r().boxes.len() == 1 && lh(b) <= largest * (1.0 + EDGE_NOISE)
            && b.x() >= x0 - lh(b) && b.rt() <= x1 + lh(b)
            && (b.rt() <= edge.1 || (b.x() - x0).abs() <= lh(b) || ((b.x() + b.rt()) / 2.0 - (x0 + x1) / 2.0).abs() <= lh(b));
        let first = |b: &Blk| in_first(b) || heading(b);
        // what stands over the columns, part by part back from the table: a block, or a row or a table whose cells
        // all do - the head read as rows of its own
        let cells_of = |p: &Part| -> Option<Vec<Blk>> {
            match p {
                Part::Block(b) if over(b) || first(b) => Some(vec![b.clone()]),
                Part::Row(r) if !evenly_spaced(&r.r().cells, ng + 1) && r.r().cells.iter().all(|c| over(c) || first(c)) => Some(r.r().cells.clone()),
                Part::Table(h) if !h.r().slots.as_ref().is_some_and(|s| !s.is_empty()) => {
                    let cs: Vec<Blk> = h.r().rows.iter().flat_map(|r| r.r().cells.clone()).collect();
                    cs.iter().all(|c| over(c) || first(c)).then_some(cs)
                }
                _ => None,
            }
        };
        // the last rows of the table above that hold only headings of this table. If they together have a heading over
        // each value column, also when not all of them are taken into the header in the end, the rows after the last
        // value are examined each as a part of its own. A table of nothing but such rows is taken as it is. `divided`
        // holds the index of the table, the index of the first of these parts and their count, and the whole table,
        // which is put back when none of them is in the header
        let mut divided: Option<(usize, usize, usize, Part)> = None;
        if let Some((i, upper, lower)) = last_rows.filter(|(i, ..)| cells_of(&out[*i]).is_none()) {
            let headings: Vec<Blk> = lower.iter().rev().map_while(|r| cells_of(&part_of(std::slice::from_ref(r), false))).flatten().filter(|b| over(b)).collect();
            let all_headed = value_columns.iter().all(|e| headings.iter().any(|b| overlaps(b.x(), b.rt(), e.0, e.1)
                || own_ruled(b).is_some_and(|(lo, hi)| overlaps(lo, hi, e.0, e.1))));
            if all_headed && out[i + 1..].iter().all(|p| cells_of(p).is_some()) {
                let passes = matches!(&out[i], Part::Table(a) if a.r().passes);
                let rest = (!upper.is_empty()).then(|| part_of(&upper, passes));
                let (from, n) = (i + rest.is_some() as usize, lower.len());
                let whole = out.splice(i..=i, rest.into_iter().chain(lower.iter().map(|r| part_of(std::slice::from_ref(r), false)))).next().unwrap();
                divided = Some((i, from, n, whole));
            }
        }
        // the rows with values of a divided table are not a part of the header
        let start = divided.as_ref().filter(|d| d.1 > d.0).map_or(0, |d| d.1);
        // with nothing else beside it at its height within the table's width - nothing of the parts that are not
        // taken with it: a line with other text beside it is that text's
        let mut k = out.len();
        while k > start && cells_of(&out[k - 1]).is_some() {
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
        // the height of the lowest line that has a heading over each value column. It can be further from the table
        let headings = left.iter().map(&bottom).find(|&y| {
            // the lowest line of a block is split at the column gaps of the table if it can be: "2018 2017"
            let line: Vec<Blk> = left.iter().flat_map(|u| &u.1).filter(|b| over(b) && (b.bottom() - y).abs() <= tall / 2.0).flat_map(|b| {
                let last = b.r().boxes.iter().filter(|x| !x.r().words.is_empty()).min_by(|p, q| p.baseline().total_cmp(&q.baseline())).cloned();
                let cut = last.map(|x| split_cell(&block_of(vec![x]), &g_, &vals)).unwrap_or_default();
                if cut.len() > 1 { cut } else { vec![b.clone()] }
            }).collect();
            value_columns.len() > 1 && line.len() > 1 && value_columns.iter().all(|e| line.iter().any(|b| overlaps(b.x(), b.rt(), e.0, e.1)))
        });
        // one over the other up from the table's first row
        let mut chain: Vec<(usize, Blk)> = vec![];
        for u in left {
            let under = all.iter().chain(chain.iter().map(|(_, b)| b)).map(|c| c.top()).filter(|&y| y <= bottom(&u) + tall / 2.0);
            let air = bottom(&u) - py::max_of(under);
            if air > if headings.is_some_and(|y| bottom(&u) <= y + tall / 2.0) { HEADER_GAP } else { HALFWAY } * tall {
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
            // Where the lines of a block stand over columns of their own, each is a line for itself: »Year Ended December
            // 31,« over 2013 and 2012 with »2013« under it, in one block, and »2012« beside that
            let lines_of = |a: &Blk| -> Vec<Blk> {
                if lines_apart(a) { a.r().boxes.iter().map(|x| block_of(vec![x.clone()])).collect() } else { vec![a.clone()] }
            };
            // whether two headings side by side, to the right of the row labels, can be over two columns: there is a
            // position between them that no cell crosses. Rows of one cell are not included. The rows can show one column
            // there if no row has a value in both: "Filed Herewith" and "Form"
            let two_columns = |a: &Blk, b: &Blk| {
                let (l, r) = if a.x() < b.x() { (a.rt(), b.x()) } else { (b.rt(), a.x()) };
                let cells: Vec<Blk> = rows.iter().filter(|w| w.r().cells.len() > 1).flat_map(|w| w.r().cells.clone()).collect();
                l < r && l > edge.0 && std::iter::once(l).chain(cells.iter().map(|c| c.rt())).filter(|&x| l <= x && x < r)
                    .any(|x| !cells.iter().any(|c| c.x() <= x && x < c.rt()))
            };
            let beside = |a: &Blk, b: &Blk| level_with(a, b) && !two_columns(a, b) && !before_headings(a) && !before_headings(b) && !cut_apart(a) && !cut_apart(b) && !note(a) && !note(b)
                && lines_of(a).iter().any(|x| lines_of(b).iter().any(|y| slot(x) == slot(y) && level_with(x, y)));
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
                // a row of values - or none stands beside it and one stands over it. A heading of the first rows has no
                // line of any kind beside it. From the lowest line that is not the head's up, nothing is
                let named = |b: &Blk| {
                    let side: Vec<&Blk> = taken.iter().map(|(_, v)| v).filter(|v| over(v) && !note(v) && level_with(v, b)).collect();
                    if heading(b) && taken.iter().any(|(_, v)| !identical(Some(v), Some(b)) && level_with(v, b)) {
                        return false;
                    }
                    if side.is_empty() { taken.iter().any(|(_, v)| over(v) && v.bottom() > b.bottom()) } else { side.iter().all(|v| lettered(v) || unit(v)) }
                };
                let cut = py::min_of(taken.iter().filter(|(_, b)| !over(b) && !named(b)).map(|(_, b)| b.bottom()).chain([f64::INFINITY]));
                // a line in the middle over several columns whose foot is lower stands beside that line and not over it:
                // »(in thousands):«, the end of a paragraph, a little higher than »As of December 31,« over »2012«
                let lost: HashSet<usize> = taken.iter().filter(|(_, b)| b.top() > cut && (b.bottom() >= cut || !over_group(b))).map(|(i, _)| *i).collect();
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
            // whether the header divides a column of the table in two
            let divides = taken.iter().enumerate().any(|(i, (_, a))| taken[i + 1..].iter().any(|(_, b)| level_with(a, b) && slot(a) == slot(b) && two_columns(a, b)));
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
            // if the header divides a column in two, each row must have more cells than before and the same cell contents
            let texts_of = |r: &Option<Vec<Field>>| -> Option<Vec<String>> { r.as_ref().map(|r| r.iter().filter(|f| f.truthy()).map(|f| f.mark()).collect()) };
            let divided = |a: &Option<Vec<Field>>, b: &Option<Vec<Field>>| a.as_ref().map(|r| r.len()) > b.as_ref().map(|r| r.len()) && texts_of(a) == texts_of(b);
            let more = divides && after.len() > lines && after[lines..].iter().zip(before.iter()).all(|(a, b)| divided(a, b));
            if after.len() != before.len() + lines || !more && after[lines..].iter().zip(before.iter()).any(|(a, b)| a != b && !wider(a, b)) {
                continue;
            }
            found = Some((gone, tb));
            break;
        }
        if let Some((i, from, n, whole)) = divided {
            let taken = |m: usize| found.as_ref().is_some_and(|(gone, _)| gone.contains(&m));
            // the rows that stay in the table above: all of them when none is taken. Otherwise the rows with several cells
            // directly below its last value, »Rating | AAA | AA«. In a table without values, all rows up to the last one of
            // several cells before the header, if there are two of these or more: one row alone is no table
            let first = (from..from + n).find(|&m| taken(m)).unwrap_or(from + n);
            let kept = if first == from + n {
                n
            } else if from > i {
                (from..first).take_while(|&m| out[m].is_row()).count()
            } else {
                let several: Vec<usize> = (from..first).filter(|&m| out[m].is_row()).collect();
                if several.len() > 1 { several[several.len() - 1] + 1 - from } else { 0 }
            };
            if kept > 0 {
                let Part::Table(t) = &whole else { unreachable!() };
                let rows = t.r().rows.clone();
                let part = if kept == n { whole.clone() } else { part_of(&rows[..rows.len() - n + kept], t.r().passes) };
                out.splice(i..from + kept, [part]);
                let fewer = from + kept - i - 1;
                found = found.map(|(gone, tb)| (gone.into_iter().map(|m| if m >= from + kept { m - fewer } else { m }).collect(), tb));
            }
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
/// Two lines further apart than the closest rows of their table times this are not lines of one label.
const ROW_GAP: f64 = 1.2;

/// The parts of a section's number, from the left: "6.1" is 6 and 1, "1." is 1, "B.1" is B and 1, "II.13." is II and 13. "8.00"
/// is a time of day and has none, and 2013 is a year.
pub fn section_number(t: &str) -> Option<Vec<String>> {
    let ns: Vec<String> = t.trim().trim_end_matches('.').split('.').map(String::from).collect();
    let digits = |n: &String| (1..=3).contains(&n.len()) && n != "00" && n.chars().all(unicode::isdigit);
    let letter = |n: &String| n.len() == 1 && n.chars().all(|c| c.is_ascii_uppercase());
    let roman = |n: &String| !n.is_empty() && n.chars().all(|c| "IVX".contains(c));
    ((digits(&ns[0]) || letter(&ns[0]) || roman(&ns[0])) && ns[1..].iter().all(|n| digits(n) || roman(n))).then_some(ns)
}

/// Numbered headings that were read as rows of a table become separate parts, as a numbered heading outside a table is:
///
/// - A table of nothing but headings, each one level below the one above it: "6 | Results" above "6.1 | Machine Translation".
///   A heading has at most heads::SHORT lines. The first part of the number can be a capital letter: "B | Method" above
///   "B.1 | Training data". A table with numbers of one level, "1 | 2 | 3", is a table of numbered rows and stays one.
/// - A numbered heading in bold below the items of a list, each with a marker of its own (write::list_marker), ends the list:
///   "2.2 | Excluded models" below two bullets.
/// - A numbered heading in bold among numbered paragraphs divides their table: "II.13. | FORCE MAJEURE" above "II.13.1 | If a
///   party is affected ...".
/// - Numbered headings in bold in the last rows of a table without other bold text are removed from it.
/// - A list in which each item begins with a line in bold, with text that is not bold below it in at least one item, is a
///   sequence of headings with their text: "30. | Office of President" with "There shall be a President ..." below it.
/// - A list of items in bold in which each item begins a new numbering below the item before it is a sequence of headings:
///   "IV. | FITTING RESULTS" and "A. | Model I".
pub fn numbered_heads(parts: Vec<Part>) -> Vec<Part> {
    // a cell's section number (section_number)
    let words = |c: &Blk| -> String { c.r().boxes.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().text.clone()).collect::<Vec<_>>()).collect::<Vec<_>>().join(" ") };
    let number = |c: &Blk| section_number(&words(c));
    let heads = |t: &Table| -> bool {
        if t.slots.is_some() || t.rows.len() < 2 {
            return false;
        }
        let mut above: Option<Vec<String>> = None;
        for r in &t.rows {
            let cells = py::sorted_by_key(r.r().cells.clone(), |c| c.x());
            let [n, text] = &cells[..] else { return false };
            let Some(ns) = number(n) else { return false };
            if !(1..=crate::heads::SHORT).contains(&text.r().boxes.len()) || words(text).trim().is_empty() {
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
    let bold = |ws: &[crate::layout::Wd]| crate::write::in_bold(ws);
    // a title has letters: "12.7" beside "2013" is a value
    let lettered = |c: &Blk| words(c).chars().any(char::is_alphabetic);
    // the row is a numbered heading: a section number, and one line of text in bold
    let head_row = |r: &Rw| -> bool {
        let cells = py::sorted_by_key(r.r().cells.clone(), |c| c.x());
        let [n, text] = &cells[..] else { return false };
        // a letter alone can be the next item of the list
        number(n).is_some_and(|ns| ns.len() > 1 || ns[0].chars().all(unicode::isdigit)) && text.r().boxes.len() == 1 && bold(&text_words(r)) && lettered(text)
    };
    // the row is an item of a list: its first cell is a marker alone
    let item = |r: &Rw| -> bool {
        let cells = py::sorted_by_key(r.r().cells.clone(), |c| c.x());
        let ws: Vec<crate::layout::Wd> = cells.first().map(|c| c.r().boxes.iter().flat_map(|x| x.r().words.clone()).collect()).unwrap_or_default();
        cells.len() == 2 && ws.len() == 1 && crate::write::list_marker(&ws[0])
    };
    let cells = |r: &Rw| -> Vec<Blk> { py::sorted_by_key(r.r().cells.iter().filter(|c| c.has_boxes()).cloned().collect::<Vec<_>>(), |c| c.x()) };
    // the number a row begins with: its first cell of two, or the first word of a row that is one line in bold and has a number
    // of two parts or more, "II.7. CONFLICT OF INTEREST"
    let line_number = |r: &Rw| -> Option<Vec<String>> {
        let row = cells(r);
        let [c] = &row[..] else { return None };
        let ws: Vec<crate::layout::Wd> = c.r().boxes.iter().flat_map(|x| x.r().words.clone()).collect();
        (c.r().boxes.len() == 1 && ws.len() > 1 && bold(&ws)).then(|| section_number(&ws[0].r().text)).flatten().filter(|ns| ns.len() > 1)
    };
    let row_number = |r: &Rw| -> Option<Vec<String>> { if cells(r).len() == 1 { line_number(r) } else { cells(r).first().and_then(&number) } };
    let heading_row = |r: &Rw| head_row(r) || line_number(r).is_some();
    // a number that follows the one of the row above it, »2.« after »1.«, is the next paragraph's. A number of several parts is not:
    // "II.26.2 Médiation" is a heading below the paragraph II.26.1
    let next = |rows: &[Rw], k: usize| k > 0 && row_number(&rows[k - 1]).zip(row_number(&rows[k])).is_some_and(|(a, b)| {
        a.len() == 1 && b.len() == 1 && a.last().unwrap().parse::<u64>().ok().zip(b.last().unwrap().parse::<u64>().ok()).is_some_and(|(x, y)| y == x + 1)
    });
    let last_words = |r: &Rw| -> Vec<crate::layout::Wd> { cells(r).last().map(|c| c.r().boxes.iter().flat_map(|x| x.r().words.clone()).collect()).unwrap_or_default() };
    // the rows are numbered paragraphs with numbered headings in bold among them: which rows are the headings. Half of the
    // paragraphs or more have several lines or end as a sentence does
    let among = |t: &Table| -> Option<Vec<bool>> {
        if t.slots.is_some() || t.rows.len() < 2 || t.rows.iter().any(|r| cells(r).len() > 2) {
            return None;
        }
        // "1." is the first of the paragraphs if "2." below it is one of them
        let first_of = |k: usize| (k + 1..t.rows.len()).find(|&j| row_number(&t.rows[j]).is_some())
            .is_some_and(|j| !heading_row(&t.rows[j]) && next(&[t.rows[k].clone(), t.rows[j].clone()], 1));
        let headings: Vec<bool> = (0..t.rows.len()).map(|k| heading_row(&t.rows[k]) && !next(&t.rows, k) && !first_of(k)).collect();
        let paragraphs: Vec<&Rw> = t.rows.iter().zip(&headings).filter(|(_, h)| !**h).map(|(r, _)| r).collect();
        let prose = |r: &Rw| cells(r).last().is_some_and(|c| c.r().boxes.len() > 1 || words(c).trim_end().ends_with(['.', ';', ':']));
        let half = |n: usize| 2 * n >= paragraphs.len();
        (paragraphs.len() < t.rows.len() && !paragraphs.is_empty() && half(paragraphs.iter().filter(|r| prose(r)).count())
            && half(paragraphs.iter().filter(|r| row_number(r).is_some() || item(r)).count())
            && !paragraphs.iter().any(|r| bold(&last_words(r)))).then_some(headings)
    };
    // numbered headings in bold in the last rows of a table whose other rows end in text that is not bold: the first of them.
    // Their numbers have a full stop, or the rows above are the items of a list. A list of references can have its last
    // item in bold, and an agenda its current item: a number that follows the one of the row above is the next item
    let ending = |t: &Table| -> Option<usize> {
        let stop = |r: &Rw| cells(r).first().is_some_and(|c| words(c).contains('.'));
        let marker = |r: &Rw| cells(r).first().map(|c| words(c).chars().filter(|c| c.is_alphanumeric()).collect::<String>()).unwrap_or_default();
        let letter = |r: &Rw| marker(r).chars().count() == 1 && marker(r).chars().all(char::is_alphabetic);
        // a letter alone is a heading's number if no item above it has a letter: "A | Proofs" below the references "[16]" and "[17]"
        let lettered_row = |r: &Rw| {
            let row = cells(r);
            let [n, text] = &row[..] else { return false };
            number(n).is_some() && letter(r) && text.r().boxes.len() == 1 && bold(&text_words(r)) && lettered(text)
        };
        let first = (0..t.rows.len()).rev().take_while(|&k| head_row(&t.rows[k]) || lettered_row(&t.rows[k])).last()?;
        let next_letter = t.rows[first..].iter().any(|r| letter(r)) && t.rows[..first].iter().any(|r| letter(r));
        (t.slots.is_none() && first > 0 && !next_letter && !next(&t.rows, first) && (t.rows[first..].iter().all(stop) || t.rows[..first].iter().all(item)) && !t.rows[..first].iter().any(|r| bold(&last_words(r)))).then_some(first)
    };
    // rows as a table, and a single row as a cell or a line of cells
    let rows_part = |rows: &[Rw], passes: bool| -> Part {
        if let [r] = rows {
            return match &cells(r)[..] {
                [c] => Part::Block(c.clone()),
                _ => Part::Row(r.clone()),
            };
        }
        let part = Table::of(rows[0].clone(), passes);
        for r in &rows[1..] {
            part.w().add(r.clone());
        }
        Part::Table(part)
    };
    // the parts of a list whose items are headings with their text: the rows above the first heading, and then for each item its
    // number and title - the lines in bold that it begins with - and the lines below them. A row that is one cell in bold is a
    // heading without a number, "CHAPTER I", above the first item or among them
    let titled_items = |t: &Table| -> Option<Vec<Part>> {
        if t.slots.is_some() {
            return None;
        }
        let bold_line = |b: &crate::layout::Bx| bold(&b.r().words);
        let counted = |n: &Blk| words(n).chars().any(char::is_alphanumeric);
        // the row's number and its title, and the lines below the title in the same cell
        let title = |r: &Rw| -> Option<(Rw, Vec<crate::layout::Bx>)> {
            let row = cells(r);
            let [n, text] = &row[..] else { return None };
            let lines = text.r().boxes.clone();
            let k = lines.iter().take_while(|b| bold_line(b)).count();
            // a letter without a full stop, "A" in a circle beside a question and its answers, is the label of a row
            let label = words(n).trim().chars().count() == 1 && lettered(n);
            ((number(n).is_some() || item(r)) && !label && counted(n) && lettered(text) && (1..=crate::heads::SHORT).contains(&k) && !lines[k..].iter().any(bold_line))
                .then(|| (crate::parts::Row::new(vec![n.clone(), crate::parts::block_of(lines[..k].to_vec())]), lines[k..].to_vec()))
        };
        let alone = |r: &Rw| cells(r).len() == 1;
        let bold_row = |r: &Rw| alone(r) && bold(&last_words(r)) || cells(r).len() == 2 && item(r) && !counted(&cells(r)[0]) && bold(&last_words(r));
        let first = t.rows.iter().position(|r| title(r).is_some())?;
        // the headings directly above the first item
        let from = (0..first).rev().take_while(|&k| bold_row(&t.rows[k])).last().unwrap_or(first);
        if next(&t.rows, first) || t.rows[..from].iter().any(|r| cells(r).len() > 2 || bold(&last_words(r))) {
            return None;
        }
        let mut out: Vec<Part> = vec![];
        if from > 0 {
            out.push(rows_part(&t.rows[..from], t.passes));
        }
        out.extend(t.rows[from..first].iter().map(|r| rows_part(std::slice::from_ref(r), t.passes)));
        let mut markers: Vec<Blk> = vec![];
        let mut below: Vec<crate::layout::Bx> = vec![];
        let mut texts = false;
        for r in &t.rows[first..] {
            let head = title(r);
            if head.is_some() || bold_row(r) {
                if !below.is_empty() {
                    out.push(Part::Block(crate::parts::block_of(std::mem::take(&mut below))));
                }
                match head {
                    Some((row, text)) => {
                        markers.push(row.r().cells[0].clone());
                        out.push(Part::Row(row));
                        below = text;
                    }
                    None => out.push(rows_part(std::slice::from_ref(r), t.passes)),
                }
            } else if alone(r) && !cells(r)[0].r().boxes.iter().any(bold_line) {
                below.extend(cells(r)[0].r().boxes.iter().cloned());
            } else {
                return None;
            }
            texts |= !below.is_empty();
        }
        if !below.is_empty() {
            out.push(Part::Block(crate::parts::block_of(below)));
        }
        let told = match &markers[..] {
            [n] => number(n).is_some() && words(n).contains('.') && (texts || first > 0),
            _ => texts || markers[1..].iter().all(|n| crate::heads::begins_numbering(words(n).trim())),
        };
        told.then_some(out)
    };
    // the parts of a table of numbered paragraphs, or of one that ends in numbered headings
    let divided = |t: &Table| -> Option<Vec<Part>> {
        let rows = &t.rows;
        // an item in bold with the text below it in the same cell is a title and a paragraph too
        let one = |r: &Rw| -> Vec<Part> {
            let alone = Table::of(r.clone(), t.passes);
            let parts = titled_items(&alone.r());
            parts.unwrap_or_else(|| vec![rows_part(std::slice::from_ref(r), t.passes)])
        };
        if let Some(headings) = among(t) {
            let mut out = vec![];
            let mut i = 0;
            while i < rows.len() {
                let end = if headings[i] { i + 1 } else { (i..rows.len()).find(|&k| headings[k]).unwrap_or(rows.len()) };
                if end == i + 1 {
                    out.extend(one(&rows[i]));
                } else {
                    out.push(rows_part(&rows[i..end], t.passes));
                }
                i = end;
            }
            return Some(out);
        }
        let first = ending(t)?;
        let mut out = vec![rows_part(&rows[..first], t.passes)];
        out.extend(rows[first..].iter().map(|r| rows_part(std::slice::from_ref(r), t.passes)));
        Some(out)
    };
    parts.into_iter().flat_map(|d| {
        let Part::Table(t) = &d else { return vec![d] };
        let t = t.r();
        if heads(&t) {
            return t.rows.iter().cloned().map(Part::Row).collect();
        }
        titled_items(&t).or_else(|| divided(&t)).unwrap_or_else(|| vec![d.clone()])
    }).collect()
}

/// The parts, with a label that goes on in the next row of its table as one cell of that row: a row's label too long
/// for its column is broken, and its values stand by its last line - »Net cash provided by (used in) operating« alone
/// in its row, over »activities | $ (716,556) | $ 918,628 …«. The two were two rows, the values under a label that
/// names nothing. Where a table's rows stand further apart than the lines of a cell, the air tells them
/// (regions::row_lines); in a table set close it is the label's indentation: the next line is set in under the label's
/// first line (SET_IN, and no further than HANG), and the row after it stands back at the first line's place or further
/// out - nearer it than the line set in - or has no label, or the table ends. A heading over its rows has them all set
/// in alike: the second of them stands where the first does, and nothing is joined (»Current:« over »Federal« and
/// »State«). A heading over one row alone looks the same as a label over its next line; the label's line is full: a
/// space and the first word of the next line would not have stood on it within the labels' column, which ends where the
/// first gutter of the table begins. And it ends with no colon (»Freight cars:« over »NS Rail«), is set as the next line is (size,
/// weight, slant: a heading over its row is often bold), stands no further from it than a line from the next (HALFWAY),
/// with no rule between them, and on the band the next line stands on, where bands are drawn under the rows. And stream
/// gives the lines together: it writes the next line right after the line, no word of the table between them (6 of
/// 4,086 pairs it does not; where the next line is a row of its own). The label's line is the last line of the cell
/// alone in its row; lines of that cell that stand as far in as the next row's label are next lines already - »Net
/// borrowings (repayments) under bank / credit facilities - maturities of 90 days or« over »less« - and the line they
/// are set in under is the label's first; where the cell has none, the row over it is asked, a label alone in its row
/// too. Each of the label's lines is full, except where the
/// line and the next one are already in the same cell. The cell is taken whole, also with a heading over the label in it (»Changes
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
        let Some(&(right, far)) = common_gutters(&rows).first() else { return d };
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
            let cs: Vec<Blk> = (from..n).map(|i| label(&rows[i]).unwrap()).chain([d.clone()]).collect();
            // the first word of b, after a space as wide as the smallest one in a, would end to the right of the labels
            let full = |a: &Bx, b: &Bx| b.r().words.first().is_some_and(|w| {
                let space = a.r().words.windows(2).map(|p| p[1].r().x - p[0].r().r).filter(|&s| s > 0.0).fold(f64::INFINITY, f64::min);
                a.rt() + if space.is_finite() { space } else { 0.0 } + (w.r().r - w.r().x) > right
            });
            let one_cell = |a: &Bx, b: &Bx| cs.iter().any(|c| [a, b].iter().all(|x| c.r().boxes.iter().any(|o| identical(Some(o), Some(x)))));
            let after = rows.get(n + 1).and_then(&label).map(|e| lines(&e)[0].x());
            if !(SET_IN * lh < hang && hang <= HANG * lh)
                || after.is_some_and(|x| x >= first.x() - hang / 2.0)
                || chain.windows(2).any(|p| !full(&p[0], &p[1]) && !one_cell(&p[0], &p[1]) || !goes_on(&p[0], &p[1]) || ends(&p[0], ':') || p[0].baseline() - p[1].baseline() > HALFWAY * lh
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

/// A row's label: its cell, the lines of the cell from the top, and the index of the line that all the row's values are
/// level with. The index is None for a row without values.
type RowLabel = (Blk, Vec<Bx>, Option<usize>);

/// The row's cells that hold text.
fn cells_with_text(r: &Rw) -> Vec<Blk> {
    r.r().cells.iter().filter(|c| c.has_boxes() && !cell_text(c).is_empty()).cloned().collect()
}

/// Whether the line ends with a colon.
fn ends_with_colon(x: &Bx) -> bool {
    x.r().words.last().is_some_and(|w| w.r().text.trim_end().ends_with([':', '：']))
}

/// Whether the first letter or digit of the line is a small letter.
fn begins_small(x: &Bx) -> bool {
    x.r().words.first().is_some_and(|w| w.r().text.chars().find(|&c| unicode::isalnum(c)).is_some_and(char::is_lowercase))
}

/// Whether the line has a letter.
fn has_letter(x: &Bx) -> bool {
    x.r().words.iter().any(|w| w.r().text.chars().any(unicode::isalpha))
}

/// The font size, weight and colour of a line. Italics are not compared, because a label is often repeated in italics in
/// a second language.
fn line_style(x: &Bx) -> (Option<i64>, bool, Option<(u32, u32, u32)>) {
    let (size, set) = crate::parts::style_key(&x.r());
    (size, set & 0b1100 != 0 && set & 0b0011 == 0, x.r().words.first().and_then(|w| w.r().colour))
}

/// The row with a label of several lines in one cell. Where the first line of the label and the next were read as two
/// cells, one below the other, the two overlap in x, and the next line begins within HANG of the first.
fn label_in_one_cell(r: &Rw) -> Rw {
    let cells = cells_with_text(r);
    let under = |a: &Blk, b: &Blk| b.x() < a.rt() && (b.x() - a.x()).abs() <= HANG * a.r().boxes[0].lh()
        && b.r().boxes.iter().all(|x| x.baseline() < a.r().boxes.last().unwrap().baseline() - x.lh() / 4.0);
    let m = cells.windows(2).take_while(|p| under(&p[0], &p[1])).count();
    if m == 0 || cells[..=m].iter().any(|c| c.r().frame.is_some() || c.r().formula.is_some()) {
        return r.clone();
    }
    let one = crate::parts::replaced(&cells[0], cells[..=m].iter().flat_map(|c| c.r().boxes.clone()).collect());
    let is = |c: &Blk, o: &Blk| identical(Some(c), Some(o));
    Row::new(r.r().cells.iter().filter(|c| !cells[1..=m].iter().any(|o| is(c, o)))
        .map(|c| if is(c, &cells[0]) { one.clone() } else { c.clone() }).collect())
}

/// The row labels of a table, and what they show about the column of labels.
struct RowLabels {
    /// the label of each row, None where the row has no cell of text in the column of labels
    labels: Vec<Option<RowLabel>>,
    /// the index of the first row with several cells; the rows above it are the title of the table and text before it
    header: usize,
    /// the right edge of the widest label of a row with values that ends before the values begin
    right: f64,
    /// the right edge of the leader dots after the labels, None without dots or where the labels are wrapped before it
    dots: Option<f64>,
    /// the shortest distance between the baselines of a row and the next
    step: f64,
    /// whether a rule or the edge of a fill lies between nearly every row and the next
    drawn: bool,
    /// the indentations of the lines that begin with a small letter under another line of their label, in glyph heights
    wraps: Vec<f64>,
}

impl RowLabels {
    fn read(rows: &[Rw], drawn_apart: &dyn Fn(&Bx, &Bx) -> bool) -> RowLabels {
        let first = py::min_of(rows.iter().flat_map(|r| r.r().cells.iter().map(|c| c.x()).collect::<Vec<_>>()));
        let label = |r: &Rw| -> Option<RowLabel> {
            let cells = cells_with_text(r);
            let near = |c: &Blk| c.x() <= first + HANG * c.r().boxes[0].lh();
            let marked = cells.len() > 2 && is_marker(&cells[0]) && near(&cells[0]);
            let (d, values) = cells[marked as usize..].split_first()?;
            let b = d.r();
            if !marked && !near(d) || b.frame.is_some() || b.formula.is_some()
                || b.boxes.iter().any(|x| x.r().turned != 0.0 || x.r().garbled || x.r().words.is_empty()) {
                return None;
            }
            let lines = py::sorted_by_key(b.boxes.iter().cloned(), |x| -x.baseline());
            if values.is_empty() {
                return Some((d.clone(), lines, None));
            }
            let k = lines.iter().position(|x| values.iter().all(|v| v.r().boxes.len() == 1 && (v.r().boxes[0].baseline() - x.baseline()).abs() <= x.lh() / 4.0))?;
            Some((d.clone(), lines, Some(k)))
        };
        let labels: Vec<Option<RowLabel>> = rows.iter().map(&label).collect();
        let header = rows.iter().position(|r| cells_with_text(r).len() > 1).unwrap_or(rows.len());
        // the labels of the rows with values
        let valued: Vec<Option<(&Blk, &[Bx], usize)>> = labels.iter().map(|l| l.as_ref().and_then(|(d, ls, k)| Some((d, &ls[..], (*k)?)))).collect();
        // where the values begin
        let values = py::min_of(rows.iter().zip(&valued).skip(header + 1).filter_map(|(r, l)| {
            let d = l.as_ref()?.0;
            Some(cells_with_text(r).iter().filter(|c| c.x() >= d.rt()).map(|c| c.x()).fold(f64::INFINITY, f64::min))
        }).chain([f64::INFINITY]));
        let right = py::max_of(valued.iter().flatten().map(|l| l.0.rt()).filter(|&r| r <= values).chain([first]));
        let step = valued.windows(2).filter_map(|p| Some(p[0].as_ref()?.1.last()?.baseline() - p[1].as_ref()?.1[0].baseline()))
            .filter(|&s| s > 0.0).fold(f64::INFINITY, f64::min);
        let apart: Vec<bool> = valued.windows(2).filter_map(|p| Some(drawn_apart(p[0].as_ref()?.1.last()?, &p[1].as_ref()?.1[0]))).collect();
        let drawn = apart.len() > 2 && 10 * apart.iter().filter(|&&p| p).count() >= 9 * apart.len();
        // each pair of lines of one label where the second begins with a small letter
        let small = labels.iter().flatten().flat_map(|(_, ls, _)| ls.windows(2)).filter(|p| begins_small(&p[1]));
        let wraps: Vec<f64> = small.clone().map(|p| (p[1].x() - p[0].x()) / p[1].lh()).collect();
        // the end of the dots after a line
        let end = |x: &Bx| {
            let line = x.r().line();
            let line = line.r();
            py::max_of(line.runs.iter().flat_map(|r| r.words.iter()).filter(|w| w.r().text.chars().all(|c| c == '.')).map(|w| w.r().r).chain([x.rt()]))
        };
        let dots = valued.iter().flatten().map(|l| &l.1[l.2]).filter(|x| crate::layout::leads(&x.r())).map(end).fold(f64::NEG_INFINITY, f64::max);
        // a label with values whose next line is not indented is also one label of several lines
        let level = valued.iter().flatten().flat_map(|l| l.1[..=l.2].windows(2)).filter(|p| (p[1].x() - p[0].x()).abs() <= SET_IN * p[1].lh());
        let wrapped = small.chain(level).any(|p| first_word_fits(&p[0], &p[1], dots));
        RowLabels { labels, header, right, dots: (dots.is_finite() && !wrapped).then_some(dots), step, drawn, wraps }
    }

    /// The indices of the lines in the label of row n that begin a row of their own because the line above was not
    /// wrapped. `heading` is the number of lines that are a heading over the row's own label, and `next` is where the
    /// next row begins.
    fn rows_within(&self, n: usize, heading: Option<usize>, next: Option<f64>, drawn_apart: &dyn Fn(&Bx, &Bx) -> bool) -> Vec<usize> {
        let Some((_, lines, k)) = self.labels[n].as_ref().filter(|_| n > self.header) else { return vec![] };
        let last = heading.or(*k).unwrap_or(lines.len() - 1);
        let right = f64::max(self.right, py::max_of(lines.iter().map(|x| x.rt())));
        // the line has no values
        let empty = k.is_none() || heading.is_some();
        let mut from = 0;
        let mut begins = vec![];
        for j in 1..=last {
            let (a, b) = (&lines[j - 1], &lines[j]);
            if begins_small(b) || !has_letter(b) || !has_letter(a) && !year(a.r().text().trim()) {
                continue;
            }
            let (lh, gap, indent) = (b.lh(), a.baseline() - b.baseline(), b.x() - a.x());
            let next = lines.get(j + 1).filter(|_| empty).map(|x| x.x()).or(next);
            // how far the next line or row is indented under this one
            let deeper = next.map_or(f64::NEG_INFINITY, |x| (x - b.x()) / lh);
            let further = SET_IN < deeper && deeper <= HANG;
            let (colon, colon_below) = (ends_with_colon(a), ends_with_colon(b));
            let indented = indent > SET_IN * lh && if empty { further || colon && deeper.abs() <= SET_IN } else { deeper.abs() <= SET_IN };
            let level = empty && !lines[from..j].iter().any(|x| b.x() - x.x() > SET_IN * lh) && self.step <= HALFWAY * gap
                && (colon || !self.drawn || drawn_apart(a, b) || line_style(a) != line_style(b));
            // another row begins where this line does
            let row_there = || self.labels.iter().enumerate().any(|(m, l)| m != n && l.as_ref().is_some_and(|(_, ls, _)| (ls[0].x() - b.x()).abs() <= SET_IN * lh));
            let fits = first_word_fits(a, b, right) || (colon || !colon_below || !indented || row_there()) && self.dots.is_some_and(|r| first_word_fits(a, b, r));
            let apart = gap > ROW_GAP * self.step
                || indented && (line_style(a) != line_style(b)
                    || empty && further && (colon || !colon_below && row_there())
                    || (colon || !empty) && !self.wraps.is_empty() && !self.wraps.iter().any(|w| (w - indent / lh).abs() <= SET_IN));
            if (fits || apart) && (indented || level) {
                from = j;
                begins.push(j);
            }
        }
        begins
    }
}

/// Whether the first word of line b would have fitted after line a in a column with this right edge.
fn first_word_fits(a: &Bx, b: &Bx, right: f64) -> bool {
    let space = a.r().words.windows(2).map(|p| p[1].r().x - p[0].r().r).filter(|&s| s > 0.0).fold(f64::INFINITY, f64::min);
    b.r().words.first().is_some_and(|w| a.rt() + if space.is_finite() { space } else { 0.0 } + (w.r().r - w.r().x) <= right)
}

/// Whether the cell is a list marker only.
pub fn is_marker(c: &Blk) -> bool {
    c.r().boxes.len() == 1 && c.r().boxes[0].r().words.len() == 1 && crate::write::list_marker(&c.r().boxes[0].r().words[0])
}

/// The parts, with each heading over a group of rows in a row of its own. A heading that is no further from the first row
/// of its group than two lines of one label is read as one cell with that row's label, and then the values of the row
/// look like the heading's: »Non-current / Restricted cash | 5,474«.
///
/// In a cell with values, the lines above the line that is level with the values are a heading in these two cases:
///
/// - They end with a colon, »Deferred: / Federal«. The next line must not begin with a small letter and a word that had
///   no room after the colon in the column of labels.
/// - They differ from the label in font size, weight or colour, the label looks like the whole label of another row with
///   values, and the distance to the label is about the distance between two rows (HALFWAY). A table where each row has a
///   name above a description has no row with a description only. The two lines of an entry in an index, »Consolidated
///   Statements of Cash Flows / Years ended December 31, 2018«, are much closer than the entries.
///
/// A list marker before the label, »c)«, goes with the heading.
///
/// A line in the label of any row below the header also begins a row of its own when it does not begin with a small
/// letter and the line above it was not wrapped. Its position must be that of a row:
///
/// - It is indented, and the next row is indented further, or as far when the line above ends with a colon. With values,
///   the next row must be indented as far: »Operating activities / Income before income taxes« is a heading over its
///   first row, »Hotel Room / Occupancy« is one label.
/// - Or it is not indented and has no values, and its distance to the line above is about the distance between two rows:
///   »Liabilities and net assets / Liabilities«. Where the rows of the table are separated by rules or fills and these two
///   lines are not, they are one label, unless they look different or the first ends with a colon.
///
/// The line above was not wrapped when one of these conditions holds:
///
/// - The first word of the line would have fitted after it. The column of labels is as wide as the widest label of a row
///   with values, the widest line of the cell itself, or the leader dots after the labels. The dots do not count when
///   other labels of the table are wrapped earlier, or when this can be one heading of two lines: the line is indented,
///   it ends with a colon and the line above does not, and no other row begins where it begins, »Loss per share
///   attributable to / Example Company:«.
/// - The two lines are further apart than the rows of the table (ROW_GAP).
/// - The line is indented and looks different.
/// - The line is indented, the next row is indented further, and the line above ends with a colon or another row begins
///   where the line begins, unless the line ends with a colon: »Income taxes / Current / Federal«.
/// - The line is indented, but no wrapped label of the table is indented as far. It has values, or the line above ends
///   with a colon.
pub fn headings_apart(parts: Vec<Part>, horizontals: &[Rule], fills: &[FillBox]) -> Vec<Part> {
    // a rule or the edge of a fill lies between the two lines, one below the other, where the two overlap in x
    let drawn_apart = |a: &Bx, b: &Bx| {
        let (x0, x1) = (f64::max(a.x(), b.x()), f64::min(a.rt(), b.rt()));
        let between = |y: f64| b.baseline() < y && y < a.baseline();
        horizontals.iter().any(|&(y, l, r)| between(y) && overlaps(l, r, x0, x1))
            || fills.iter().any(|f| (between(f.1) || between(f.3)) && overlaps(f.0, f.2, x0, x1))
    };
    parts.into_iter().map(|d| {
        let t = match &d {
            Part::Table(t) if !t.r().slots.as_ref().is_some_and(|s| !s.is_empty()) && t.r().rows.len() >= 2 => t.clone(),
            _ => return d,
        };
        let rows: Vec<Rw> = t.r().rows.iter().map(label_in_one_cell).collect();
        let table = RowLabels::read(&rows, &drawn_apart);
        let mut tb: Option<Tb> = None;
        let mut add = |r: Rw| match &tb {
            None => tb = Some(Table::of(r, t.r().passes)),
            Some(x) => x.w().add(r),
        };
        let mut cut = false;
        for (n, r) in rows.iter().enumerate() {
            // the number of lines of the label that are a heading over it
            let heading = table.labels[n].as_ref().and_then(|(_, lines, k)| {
                let k = (*k)?;
                let full = |a: &Bx, b: &Bx| b.r().words.first().is_some_and(|w| a.rt() + (w.r().r - w.r().x) > table.right);
                if let Some(j) = (0..k).rev().find(|&j| ends_with_colon(&lines[j]) && !(begins_small(&lines[j + 1]) && full(&lines[j], &lines[j + 1]))) {
                    return lines[..j + 1].iter().any(has_letter).then_some(j + 1);
                }
                let own = line_style(&lines[k]);
                (k > 0 && lines[..k].iter().any(has_letter) && table.step <= HALFWAY * (lines[k - 1].baseline() - lines[k].baseline())
                    && lines[..k].iter().all(|x| line_style(x) != own) && lines[k..].iter().all(|x| line_style(x) == own)
                    && table.labels.iter().enumerate().any(|(m, l)| m != n && l.as_ref().is_some_and(|(_, ls, k)| k.is_some() && ls.iter().all(|x| line_style(x) == own))))
                    .then_some(k)
            });
            let next = rows.get(n + 1).and_then(|r| cells_with_text(r).first().map(|c| c.x()));
            // the first line of each row after the first; the last of them has the values
            let mut starts = table.rows_within(n, heading, next, &drawn_apart);
            if let Some(h) = heading {
                starts.retain(|&j| j < h);
                starts.push(h);
            }
            match table.labels[n].as_ref().filter(|_| !starts.is_empty()) {
                Some((d, lines, _)) => {
                    cut = true;
                    let h = *starts.last().unwrap();
                    let (mut over, mut row) = (vec![], vec![]);
                    for c in r.r().cells.iter() {
                        if identical(Some(c), Some(d)) {
                            over.push(crate::parts::replaced(d, lines[..starts[0]].to_vec()));
                            row.push(crate::parts::replaced(d, lines[h..].to_vec()));
                        } else if c.x() < d.x() && c.has_boxes() && is_marker(c) {
                            over.push(c.clone());
                        } else {
                            row.push(c.clone());
                        }
                    }
                    add(Row::new(over));
                    for p in starts.windows(2) {
                        add(Row::new(vec![crate::parts::replaced(d, lines[p[0]..p[1]].to_vec())]));
                    }
                    add(Row::new(row));
                }
                None => add(r.clone()),
            }
        }
        if cut { Part::Table(tb.unwrap()) } else { d }
    }).collect()
}

/// Removes numbered headings, such as "Item 1B.   Unresolved Staff Comments", "Note 7.   Income Taxes" or
/// "Appendix A   Definitions", from a table. The space after the number can be as wide as a column gap. The number and
/// the title are then read as two cells, and a short paragraph between two of these headings, such as "None.", as a row
/// between them.
///
/// A row is a numbered heading if:
///
/// - It has two cells with text: a word followed by a number or a letter, on one line, and a title (numbered_heading).
/// - All its words are bold.
/// - No cell of another row is completely between the two cells.
///
/// The function removes:
///
/// - The first numbered heading, if it is the first row or if each row above it is one bold cell, such as "PART II".
///   The rows above it are removed too.
/// - The rows at the end of the table, from the first numbered heading that has only numbered headings and rows with one
///   cell below it. Rows of one bold cell directly above that heading are removed too.
///
/// A table with two consecutive numbered headings is not changed. They are taken as rows with numbered labels.
pub fn item_headings(parts: Vec<Part>) -> Vec<Part> {
    let cells = |r: &Rw| -> Vec<Blk> { py::sorted_by_key(r.r().cells.iter().filter(|c| c.has_boxes()).cloned().collect::<Vec<_>>(), |c| c.x()) };
    let bold = |c: &Blk| c.r().boxes.iter().all(|b| crate::write::in_bold(&b.r().words));
    let words = |c: &Blk| -> Vec<String> { c.r().boxes.iter().flat_map(|b| b.r().words.iter().map(|w| w.r().text.clone()).collect::<Vec<_>>()).collect() };
    let is_heading = |r: &Rw, rows: &[Rw]| -> bool {
        let row = cells(r);
        let [number, title] = &row[..] else { return false };
        number.r().boxes.len() == 1 && numbered_heading(&words(number), &words(title)) && bold(number) && bold(title)
            && !rows.iter().flat_map(cells).any(|c| c.x() > number.rt() && c.rt() < title.x())
    };
    let part = |r: &Rw| match &cells(r)[..] {
        [c] => Part::Block(c.clone()),
        _ => Part::Row(r.clone()),
    };
    parts.into_iter().flat_map(|d| {
        let Part::Table(t) = &d else { return vec![d] };
        let rows: Vec<Rw> = t.r().rows.clone();
        if t.r().slots.is_some() || rows.len() < 2 {
            return vec![d];
        }
        let headings: Vec<bool> = rows.iter().map(|r| is_heading(r, &rows)).collect();
        if !headings.contains(&true) || headings.windows(2).any(|h| h[0] && h[1]) {
            return vec![d];
        }
        let single = |n: usize| cells(&rows[n]).len() == 1;
        let title = |n: usize| single(n) && bold(&cells(&rows[n])[0]);
        // the rows before `first` and from `last` onward are removed
        let first = headings.iter().position(|h| *h).filter(|&n| (0..n).all(title)).map_or(0, |n| n + 1);
        let end = (0..rows.len()).rev().take_while(|&n| headings[n] || single(n)).last().unwrap_or(rows.len());
        let last = (end.max(first)..rows.len()).find(|&n| headings[n])
            .map_or(rows.len(), |n| (first..n).rev().take_while(|&m| title(m)).last().unwrap_or(n));
        if first == 0 && last == rows.len() {
            return vec![d];
        }
        let mut out: Vec<Part> = rows[..first].iter().map(part).collect();
        match &rows[first..last] {
            [] => {}
            [r] => out.push(part(r)),
            [r, rest @ ..] => {
                let table = Table::of(r.clone(), t.r().passes);
                for r in rest {
                    table.w().add(r.clone());
                }
                out.push(Part::Table(table));
            }
        }
        out.extend(rows[last..].iter().map(part));
        out
    }).collect()
}

/// Whether the two parts of a line are the number and the title of a heading. The number is a word followed by a number or
/// a letter (heading_number): "Item 1B.", "Appendix A". The title begins with a letter, an opening bracket or a quotation
/// mark, has a word of at least two letters, and does not begin with a word and a number itself.
pub fn numbered_heading(number: &[String], title: &[String]) -> bool {
    heading_number(number) && !heading_number(&title[..title.len().min(2)])
        && title.first().is_some_and(|w| w.chars().next().is_some_and(|c| c.is_alphabetic() || "([\"“«".contains(c)))
        && title.iter().any(|w| w.chars().filter(|c| c.is_alphabetic()).count() > 1)
}

/// The words are a word followed by a number of at most three digits, with or without a letter after it, a Roman numeral
/// or a capital letter: "Item 1B.", "NOTE 7:", "Part II", "Appendix A". Four digits are often a year, as in the page
/// header "Acme 2008<tab>Notes".
fn heading_number(words: &[String]) -> bool {
    let [word, number] = words else { return false };
    let number = number.trim_end_matches(['.', ':', ')']);
    let digits = number.trim_end_matches(|c: char| c.is_alphabetic());
    let counted = matches!(digits.chars().count(), 1..=3) && digits.chars().all(unicode::isdigit) && number.chars().count() <= digits.chars().count() + 1
        || !number.is_empty() && number.chars().all(|c| "IVXLC".contains(c))
        || number.chars().count() == 1 && number.chars().all(char::is_uppercase);
    word.trim_end_matches('.').chars().count() > 1 && word.trim_end_matches('.').chars().all(char::is_alphabetic) && counted
}

/// Moves the last row of a table, or a single row, to the paragraph below it if the row is the first line of that
/// paragraph, and returns the parts. A wide space in the line, after an inline heading or in a justified paragraph, can
/// be aligned with a column gap of the table above: »Hedging activities. | The oil and gas prices that the Company
/// reports …«. The rows above it are then examined in the same way, because a paragraph can have several such lines.
///
/// The row is the first line of the paragraph if all of these conditions hold:
///
/// - Each cell is one box, all of them are on the same line of the page, and no vertical rule is between them. No cell
///   and no line of the paragraph is a formula, is rotated or has a frame.
/// - It has more than two words per cell on average, and more than half of its words have letters. The first cell is
///   not a bullet, and the last cell is not a single number without punctuation after it, as the page number in a table
///   of contents is.
/// - It is not a list item of two cells, a marker and its text, below another item. Not all of its words are in a
///   monospace font: the spaces in the output of a program are its columns.
/// - The paragraph has at least two lines. The distance from the row to its first line is equal to the median distance
///   between its lines, within EDGE_NOISE line heights, and no rule is between them.
/// - The row begins at the left edge of the paragraph, or is indented by at most HANG line heights. It is full: the
///   first word of the next line would not fit after it. It can be longer than the lines of the paragraph if each of
///   those, except the last, was full at that width too. EDGE_NOISE line heights are allowed at both edges.
/// - The last cell and the first line of the paragraph have the same style. The paragraph is after the row in the
///   extraction order, and no words of the rows above are between the two.
pub fn first_lines(parts: Vec<Part>, verticals: &[Rule], horizontals: &[Rule]) -> Vec<Part> {
    let is_first_line = |row: &Rw, rest: &[Rw], paragraph: &Blk| -> bool {
        let cells = row.r().cells.clone();
        let lines = py::sorted_by_key(paragraph.r().boxes.iter().cloned(), |x| -x.baseline());
        if cells.len() < 2 || lines.len() < 2 || cells.iter().any(|c| c.r().boxes.len() != 1) || lines.iter().any(|x| x.r().words.is_empty()) {
            return false;
        }
        let plain = |b: &Blk| {
            let b = b.r();
            b.frame.is_none() && b.formula.is_none() && b.reach.is_none() && b.boxes.iter().all(|x| x.r().turned == 0.0 && !x.r().formula_box && !x.r().words.is_empty())
        };
        if !cells.iter().all(&plain) || !plain(paragraph) {
            return false;
        }
        let boxes: Vec<Bx> = cells.iter().map(|c| c.r().boxes[0].clone()).collect();
        let words: Vec<crate::layout::Wd> = boxes.iter().flat_map(|x| x.r().words.clone()).collect();
        // the word of a cell that has only one
        let one_word = |b: &Blk| -> Option<crate::layout::Wd> {
            let ws: Vec<crate::layout::Wd> = b.r().boxes.iter().flat_map(|x| x.r().words.clone()).collect();
            (ws.len() == 1).then(|| ws[0].clone())
        };
        let drawn = |w: &crate::layout::Wd| w.r().raw.as_ref().is_some_and(|c| crate::records::yes(c.r().drawn));
        let bullet = |w: &crate::layout::Wd| drawn(w) || !w.r().text.chars().any(char::is_alphanumeric);
        // »120«, and not »2013,« within a sentence
        let whole_number = |w: &crate::layout::Wd| crate::heads::number(&w.r().text) && !w.r().text.ends_with([',', '.', ';']);
        // »(2)«, »b.« or, in any script, one word in parentheses
        let item_marker = |b: &Blk| one_word(b).is_some_and(|w| crate::write::list_marker(&w) || w.r().text.starts_with('(') && w.r().text.ends_with(')'));
        if one_word(&cells[0]).is_some_and(|w| bullet(&w)) || one_word(&cells[cells.len() - 1]).is_some_and(|w| whole_number(&w)) {
            return false;
        }
        if cells.len() == 2 && item_marker(&cells[0]) && rest.last().is_some_and(|r| r.r().cells.first().is_some_and(&item_marker)) {
            return false;
        }
        if words.iter().all(|w| w.r().raw.as_ref().is_some_and(|c| c.r().mono == Some(true))) {
            return false;
        }
        let lettered = words.iter().filter(|w| w.r().text.chars().any(char::is_alphabetic)).count();
        if boxes.iter().any(|x| x.r().line().id() != boxes[0].r().line().id()) || words.len() <= 2 * cells.len() || 2 * lettered <= words.len() {
            return false;
        }
        let (first, last) = (&lines[0], &boxes[boxes.len() - 1]);
        let lh = first.lh();
        let pitch = py::median(lines.windows(2).map(|p| p[0].baseline() - p[1].baseline()).collect::<Vec<_>>());
        if (last.baseline() - first.baseline() - pitch).abs() > EDGE_NOISE * lh || crate::parts::style_key(&last.r()) != crate::parts::style_key(&first.r()) {
            return false;
        }
        let (left, right) = (py::min_of(lines.iter().map(|x| x.x())), py::max_of(lines.iter().map(|x| x.rt())));
        let indent = cells[0].x() - left;
        let space = words.windows(2).map(|w| w[1].r().x - w[0].r().r).filter(|&s| s > 0.0).fold(f64::INFINITY, f64::min);
        let next = first.r().words[0].clone();
        // where a line would end with the first word of the line below it
        let with_next = |end: f64, below: &Bx| end + if space.is_finite() { space } else { 0.0 } + below.r().words[0].r().r - below.r().words[0].r().x;
        let full = with_next(last.rt(), first) > right;
        let limit = py::min_of(lines.windows(2).map(|p| with_next(p[0].rt(), &p[1])));
        if indent < -EDGE_NOISE * lh || indent > HANG * lh || last.rt() > py::max(right, limit) + EDGE_NOISE * lh || !full {
            return false;
        }
        let ruled = boxes.windows(2).any(|p| verticals.iter().any(|&(v, b, t)| p[0].rt() <= v && v <= p[1].x() && b < last.top() && t > last.baseline()));
        let (end, begin) = (words[words.len() - 1].r().soi, next.r().soi);
        let written = rest.iter().flat_map(|r| r.r().cells.clone()).flat_map(|c| c.r().boxes.clone()).flat_map(|x| x.r().words.clone()).any(|w| end < w.r().soi && w.r().soi < begin);
        !ruled && end < begin && !written && !ruled_off(&cells, std::slice::from_ref(paragraph), horizontals)
    };
    let mut out: Vec<Part> = vec![];
    for d in parts {
        let Some(mut paragraph) = d.block().cloned() else {
            out.push(d);
            continue;
        };
        loop {
            let rows: Vec<Rw> = match out.last() {
                Some(Part::Row(r)) => vec![r.clone()],
                Some(Part::Table(t)) if t.r().slots.is_none() && !t.r().passes && !t.r().cut => t.r().rows.clone(),
                _ => break,
            };
            let Some((row, rest)) = rows.split_last() else { break };
            if !is_first_line(row, rest, &paragraph) {
                break;
            }
            let boxes: Vec<Bx> = row.r().cells.iter().map(|c| c.r().boxes[0].clone()).collect();
            let words = boxes.iter().flat_map(|x| x.r().words.clone()).collect();
            // the line keeps the id of the box of its first cell, because a line number refers to its line by that id
            let line = Rec::new(Box_ { words, ..boxes[0].r().clone() });
            let lines = std::iter::once(line).chain(paragraph.r().boxes.iter().cloned()).collect();
            paragraph = crate::parts::replaced(&paragraph, lines);
            out.pop();
            if !rest.is_empty() {
                out.push(part_of(rest, false));
            }
        }
        out.push(Part::Block(paragraph));
    }
    out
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
/// classes E of the head below them, where more air stands over them than over that head.
///
/// Where a row of the head is repeated, the rows from the cut up to the repeated row have no amounts other than years, and
/// the row has a cell after the first that is not a number, or is a year or a date.
///
/// A table is also divided above a row that repeats the column headings of its first rows, at least two rows below them and
/// with a row below it that has text after its first cell. Their styles and first cells can be different: "December 31, 2008
/// | Gross | Net" in bold and "December 31, 2007 | Gross | Net" in regular type, each above the same row labels. No larger
/// gap above the row is needed. At least two of the headings are names, dates or years and not other numbers: "1
/// [Reference] | NA" is a row of values. One of these conditions has to be met:
///
///   - More than half of the rows with these headings are header rows (head_rows), and the first matching row is one, or is
///     the first row with text after its first cell.
///   - The first matching row is the first row with text after its first cell, with at least two rows between it and the
///     repeated row, and it has at least three different headings, all with letters and without digits: "December 31, 2014 |
///     Valuation Technique | Unobservable Input | Range".
///   - All the headings are years, and the nearest rows above and below with text after their first cells are not. The same
///     years are in another row of the table, at least two rows away, which does not have to be one of its first rows: "As of
///     December 31, | 2007 | 2006" below the values of "2007 | 2006 | 2005" starts a new table at each occurrence.
///
/// In the first two cases no other row has one of the headings as a value: "Open | High | Pending" can be repeated in a list
/// of tasks. Header rows and titles immediately above the repeated row are included in the new table: "Options Outstanding |
/// Options Exercisable", "(in millions)". If there are none, but there is a header row above the first column headings, that
/// row is taken to apply to both parts, and they stay one table: "Quarter" above "2013 | 1st | 2nd" and "2012 | 1st | 2nd".
///
/// A table in a grid is cut by its rules.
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
        // the header rows (head_rows) of the rows from a up to b
        let told = |a: usize, b: usize| -> Vec<usize> {
            let part: Vec<(Rw, Vec<Field>)> = rows[a..b].iter().map(|(r, _, f)| (r.clone(), f.clone())).collect();
            crate::heads::head_rows(&part, horizontals).into_iter().map(|k| a + k).collect()
        };
        // the text of each row's cells after the first, without styles, and without cells that have no letter, digit or
        // currency symbol: the column headings of 2014 can be bold and those of 2013 in regular type
        let columns: Vec<Vec<String>> = (0..rows.len()).map(|i| {
            texts(i).iter().map(|c| crate::heads::plain(c).split_whitespace().collect::<Vec<_>>().join(" ")).filter(|c| says(c)).collect()
        }).collect();
        // each row from k up to the column headings in row j is a header row or has no text after its first cell
        let belongs = |k: usize, j: usize, end: usize| (k..j).all(|x| columns[x].is_empty() || told(x, end).contains(&x));
        // row k, above the column headings in row j, is part of the same table as they are: a header row, or a title in the
        // first cell only, but not a note that follows its marker, "(a) | Restated"
        let above_headings = |k: usize, j: usize, end: usize| {
            let cells = &rows[k].0.r().cells;
            if columns[k].is_empty() { says(&rows[k].1[0]) && !cells.first().is_some_and(is_marker) } else { [k, j].iter().all(|x| told(k, end).contains(x)) }
        };
        // the number of the row's cells after the first that have a name, a date or a year and not another number, without
        // the text in brackets: "1 [Reference] | NA" has one name
        let names = |i: usize| -> usize {
            let name = |t: &str| {
                let (mut depth, mut own) = (0, String::new());
                for c in t.chars() {
                    match c {
                        '(' | '[' => depth += 1,
                        ')' | ']' => depth = (depth - 1).max(0),
                        _ if depth == 0 => own.push(c),
                        _ => {}
                    }
                }
                crate::heads::yeared(&own) || dated(&own) || says(&own) && !crate::heads::number(&own)
            };
            columns[i].iter().filter(|t| name(t)).count()
        };
        // each of the row's cells after the first is a number other than a year or a date
        let numbers = |i: usize| columns[i].iter().all(|t| crate::heads::number(t) && !crate::heads::yeared(t) && !dated(t));
        // a row of values: one of its cells after the first is an amount other than a year
        let values = |i: usize| columns[i].iter().any(|t| valued(t) && !year(t));
        // the rows with the same column headings, at least two
        let mut alike: HashMap<&Vec<String>, Vec<usize>> = HashMap::default();
        for (i, c) in columns.iter().enumerate().filter(|(i, c)| c.len() >= 2 && names(*i) >= 2) {
            alike.entry(c).or_default().push(i);
        }
        let years = |i: usize| columns[i].iter().all(|t| year(t));
        // The first row of the new table, row j or one above it, if row j repeats column headings (see above). The rows from
        // base are one table so far, and hs are its first rows with text after their first cells (heads).
        let headings_again = |base: usize, j: usize, hs: &[usize]| -> Option<usize> {
            let same = alike.get(&columns[j]).filter(|s| s.iter().any(|&i| i.abs_diff(j) >= 2))?;
            let (&top, &last) = (hs.first()?, hs.last()?);
            let below = (j + 1..rows.len()).find(|&k| !columns[k].is_empty())?;
            let above = (base..j).rev().find(|&k| !columns[k].is_empty())?;
            let next = |i: usize| same.iter().copied().find(|&k| k > i).unwrap_or(rows.len());
            let end = next(j);
            // whether row i, which row j repeats, has the column headings of the rows below it
            let is_header = |i: usize| {
                let headings = &columns[i];
                let used = (base..rows.len()).filter(|k| same.binary_search(k).is_err()).any(|k| columns[k].iter().any(|c| headings.contains(c)));
                let words = i == top && j > i + 2 && headings.iter().collect::<HashSet<_>>().len() >= 3
                    && headings.iter().all(|t| t.chars().any(unicode::isalpha) && !t.chars().any(|c| c.is_ascii_digit()));
                let rows_alike: Vec<usize> = same.iter().copied().filter(|&k| k == i || k >= j).collect();
                let headers = rows_alike.iter().filter(|&&k| if k == i { told(base, j).contains(&k) } else { told(k, next(k)).contains(&k) }).count();
                !used && (words || (i == top || told(base, j).contains(&i)) && 2 * headers > rows_alike.len())
            };
            let i = same.iter().copied().find(|&i| i >= base)
                .filter(|&i| same.iter().find(|&&k| k > i + 1) == Some(&j) && i <= last + 1 && is_header(i))
                .or((years(j) && !years(below) && !years(above)).then_some(top)).filter(|&i| i + 1 < j)?;
            let mut start = j;
            while start - 1 > i + 1 && above_headings(start - 1, j, end) {
                start -= 1;
            }
            // a header row above the first column headings, and none above the repeated ones: it applies to both parts, and
            // this is one table
            if start == j && told(base, j).iter().any(|&h| h < i && !columns[h].is_empty()) {
                return None;
            }
            Some(end_in(i + 1, i + 2, j).filter(|&k| belongs(k, j, end)).unwrap_or(start))
        };
        let mut starts: Vec<usize> = vec![0];
        loop {
            let base = starts[starts.len() - 1];
            let hs = heads(base);
            let mut cut = hs.iter().filter(|&&i| !numbers(i)).find_map(|&i| {
                let j = (i + 2..rows.len()).find(|&j| rows[j].1 == rows[i].1 || again(i, j))?;
                end_in(i + 1, i + 2, j).filter(|&k| !(k..j).any(&values))
            });
            // repeated column headings with a different first cell, in another style, or with no larger gap above them than
            // above other rows
            if cut.is_none() {
                cut = (base + 2..rows.len()).find_map(|j| headings_again(base, j, &hs));
            }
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
                        let said = told(top, j + m);
                        said.first() == Some(&top) && said.contains(&h)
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
