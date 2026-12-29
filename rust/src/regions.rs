//! The reading order (step 9): the blocks split into bands and layout columns, and stream deciding between
//! them (regions_of); the rows a band is read in (passes), values read on their lines (on_their_lines,
//! with_values), the bands grouped where they share a gutter (band_groups, trimmed_groups, layout_runs) and read
//! one after the other (read_groups); a table with one row read as layout columns (one_row), a row in a grid
//! (grid_row) and rows that the rules join (rule_rows).
use crate::bands::{bands_of, columns_of, counted, height_of, in_stream, inverted, out_of_place, turned, turned_in_stream};
use crate::blocks::{ground, same_ground, Blk};
use crate::boundaries::{is_bullet, numeric};
use crate::charts::{text_box, value_box};
use crate::drawing::{Rule, BASE_TOL};
use crate::geometry::{overlaps, EDGE_NOISE};
use crate::glyphs::NOISE;
use crate::grids::grid_cells;
use crate::hidden::WIDE;
use crate::layout::{Bx, Ln};
use crate::parts::{block_of, merge, replaced, style_key, BoxEdges, Edges, Part, Row, Rw, Table, Tb};
use crate::py;
use crate::records::{identical, one_of, yes, Value, F};
use crate::unicode;
use crate::words::HALFWAY;
use crate::maps::IndexMap;
use std::collections::BTreeSet;
use crate::maps::{HashMap, HashSet};

pub type G2 = (f64, f64);
/// A style letters are set in, as letters counts them: (face, size, looks, colour).
pub type StyleOf = (String, Option<F>, i64, Option<(u32, u32, u32)>);

/// The boxes of the blocks, in order.
fn boxes_in(bd: &[Blk]) -> Vec<Bx> {
    bd.iter().flat_map(|b| b.r().boxes.clone()).collect()
}

fn min_x(bd: &[Blk]) -> f64 {
    py::min_of(bd.iter().map(|b| b.x()))
}

fn max_r(bd: &[Blk]) -> f64 {
    py::max_of(bd.iter().map(|b| b.rt()))
}

fn max_lh(bd: &[Blk]) -> f64 {
    py::max_of(boxes_in(bd).iter().map(|x| x.lh()))
}

/// The blocks of the bands, in order.
pub fn flat(d: &[Vec<Blk>]) -> Vec<Blk> {
    d.iter().flat_map(|bd| bd.iter().cloned()).collect()
}

/// The gutters between the columns K: (the right edge of one, the left edge of the next).
pub fn gutters_of(k_: &[Vec<Blk>]) -> Vec<G2> {
    k_.windows(2).map(|p| (max_r(&p[0]), min_x(&p[1]))).collect()
}

/// gutters_of(columns_of(bd))
pub fn gut(bd: &[Blk]) -> Vec<G2> {
    gutters_of(&columns_of(bd, false))
}

fn has_alpha(bd: &[Blk]) -> bool {
    boxes_in(bd).iter().any(|x| x.r().words.iter().any(|w| w.r().text.chars().any(unicode::isalpha)))
}

/// The rows stream writes across the columns: the blocks in stream order, and a new row where stream jumps back to a
/// column before the one the block before stands in. Each row's cells are its own columns (columns_of): what the row
/// writes in one of them is one cell, its boxes in stream order. They are rows only when stream crosses a gutter in at
/// least two of them: a pass that stays in one column is that column read on its own, and where stream crosses the
/// gutter only once, it is layout columns - but values on the lines of the text beside them, which are read with their
/// lines (on_their_lines, with_values): the titles of a table of contents and then its page numbers - and that holds
/// for every gutter: one that stream crosses in only one of the rows is a layout column's gutter, and the columns are
/// split there first (a paragraph in the left layout column beside a table, whose header stream writes right after the
/// paragraph). And only when each row stands lower than the rows before it in every column they share, baseline under
/// baseline: a panel's large number that stream writes after the panels beside it stands level with the panel's
/// heading. Otherwise [].
///
/// In a band of a table (table: the gutters of each of the table's other rows - the bands it reads as rows), layout or
/// table is decided for the table and not for the band alone: a gutter that stream crosses in one of the rows is the
/// table's where the table's other rows agree - two of them have it - and each of the rows stands in the table's
/// columns: each of its gutters is one of the table's in that way. A cell over several rows stands beside them, and
/// stream crosses the gutter after it only in the first - »Marie-Christine Coisne-Roquette (b)« over two lines beside
/// »Actions TotalEnergies« and »Parts de FCPE …«, which each have their values. A gutter that stream crosses in none of
/// them is no row's: a paragraph and the address beside it, each in a pass of its own. One row is no evidence, nor is
/// one gutter that the rows share: the tabs of a page's navigation have gutters across all of it, the two layout
/// columns under them have their gutter in every band, and a paragraph beside a chart's title and values is no row of a
/// table - the chart's gutters are its own. Nor are bands that are no rows: the labels of a chart, each read on its
/// own, share gutters by chance. And the rows stand one under the other, each beginning under the row before: a cell
/// over several rows stands in the first of them, and a column that stream writes after the rows it stands beside is no
/// cell of the last - the marks of frost »+ + + (+) (+)« beside the layers 5 to 9 of a borehole, written after the
/// layers. A cell's lines are written from the top: blocks above each other that stream writes from the bottom up are
/// no cell over several lines, but rows that stream writes column by column - »Mål:« before »Versions dato:« over it in
/// a drawing's title block, and »Godk.:« before »Kont.:« - but an item that stands beside the dash written before it,
/// on the dash's line, is not over it (»– | Transition risks: …« in a cell). And a line that stands across the table's
/// gutters - a title over its columns - is no line of the cell under it: »Nombre de salariés (effectifs) au 31
/// décembre« over the years, which took »2024« under it as its second line.
///
/// The page can draw the evidence itself (horizontals): a gutter is the table's where the rules drawn between the rows
/// stop in it - between each two rows, on a side of the gutter where both have cells (a cell that ends in the gutter is
/// on its left side, one that begins in it on its right), a rule from baseline to baseline ends in the gutter, and no
/// rule between them goes across it. And drawn rows agree among themselves: a gutter that three of the band's rows
/// have, with a rule from baseline to baseline across it between each two of them, is the table's - the five rows
/// beside »Conditions de performance«, which is the table's whole body, under its head, but not two: a chart's axis
/// between its values and its labels. The rows are drawn, and so is the edge of the column: »Total number of full-time
/// employees« beside »Male«, »Female« and »Other«, whose rules begin at the gutter, where the head is the table's only
/// other row.
pub fn passes(blocks: &[Blk], columns: &[Vec<Blk>], table: &[Vec<G2>], horizontals: &[Rule]) -> Vec<Rw> {
    let column: HashMap<u64, usize> = columns.iter().enumerate().flat_map(|(i, k)| k.iter().map(move |b| (b.id(), i))).collect();
    let mut out: Vec<Vec<Blk>> = vec![];
    for b in py::sorted_by_key(blocks.iter().filter(|b| b.has_boxes()).cloned(), |b| b.soi()) {
        if out.last().is_none_or(|p| column[&b.id()] < column[&p.last().unwrap().id()]) {
            out.push(vec![]);
        }
        out.last_mut().unwrap().push(b);
    }
    let mut crossed: HashMap<usize, usize> = HashMap::default();
    for p in &out {
        for w in p.windows(2) {
            for g in column[&w[0].id()]..column[&w[1].id()] {
                *crossed.entry(g).or_default() += 1;
            }
        }
    }
    let gutters = |p: &[Blk]| gutters_of(&columns_of(p, true));
    let base_lo = |bs: &[&Blk]| py::min_of(bs.iter().flat_map(|b| b.r().boxes.iter().map(|x| x.baseline()).collect::<Vec<_>>()));
    let base_hi = |bs: &[&Blk]| py::max_of(bs.iter().flat_map(|b| b.r().boxes.iter().map(|x| x.baseline()).collect::<Vec<_>>()));
    let drawn = |lo: f64, hi: f64| -> bool {
        if out.len() < 2 {
            return false;
        }
        for w in out.windows(2) {
            let (p, q) = (&w[0], &w[1]);
            let mut found = false;
            for side in 0..2 {
                let on = |b: &&Blk| if side == 0 { b.rt() <= hi } else { b.x() >= lo };
                let pp: Vec<&Blk> = p.iter().filter(on).collect();
                let qq: Vec<&Blk> = q.iter().filter(on).collect();
                if pp.is_empty() || qq.is_empty() {
                    continue;
                }
                let (y1, y0) = (base_lo(&pp), base_hi(&qq));
                let between: Vec<(f64, f64)> = horizontals.iter().filter(|r| y0 < r.0 && r.0 < y1).map(|r| (r.1, r.2)).collect();
                if between.iter().any(|&(a, b)| a < lo && b > hi) {
                    return false;
                }
                if between.iter().any(|&(a, b)| lo <= a && a <= hi || lo <= b && b <= hi) {
                    found = true;
                }
            }
            if !found {
                return false;
            }
        }
        true
    };
    let drawn_rows = |lo: f64, hi: f64| -> bool {
        if out.len() < 2 {
            return false;
        }
        let near = |p: &[Blk]| -> Vec<Blk> {
            let l: Vec<&Blk> = p.iter().filter(|b| b.rt() <= hi).collect();
            let r: Vec<&Blk> = p.iter().filter(|b| b.x() >= lo).collect();
            let mut v = vec![];
            if let Some(b) = py::max_by_key(l, |b| b.rt()) {
                v.push(b.clone());
            }
            if let Some(b) = py::min_by_key(r, |b| b.x()) {
                v.push(b.clone());
            }
            v
        };
        for w in out.windows(2) {
            let (pp, qq) = (near(&w[0]), near(&w[1]));
            if pp.is_empty() || qq.is_empty() {
                return false;
            }
            let (y1, y0) = (base_lo(&pp.iter().collect::<Vec<_>>()), base_hi(&qq.iter().collect::<Vec<_>>()));
            if !horizontals.iter().any(|r| y0 < r.0 && r.0 < y1 && r.1 < lo && r.2 > hi) {
                return false;
            }
        }
        out.iter().filter(|p| gutters(p).iter().any(|&(a, b)| overlaps(lo, hi, a, b))).count() >= 3
    };
    let ours = |lo: f64, hi: f64| {
        table.iter().filter(|g| g.iter().any(|&(a, b)| overlaps(lo, hi, a, b))).count() >= 2 || drawn(lo, hi) || drawn_rows(lo, hi)
    };
    let n_cols = columns.len();
    if (0..n_cols.saturating_sub(1)).any(|g| {
        let c = crossed.get(&g).copied().unwrap_or(0);
        c < 2 && !(c == 1 && ours(max_r(&columns[g]), min_x(&columns[g + 1])))
    }) {
        return vec![];
    }
    let top = |p: &[Blk]| py::max_of(boxes_in(p).iter().map(|x| x.baseline()));
    let across = |b: &Blk| table.iter().filter(|g| g.iter().any(|&(lo, hi)| b.x() < lo && b.rt() > hi)).count() >= 2;
    // b stands over a's last line: on a line above it, not beside it on that line
    let above = |b: &Blk, a: &Blk| {
        let hb = py::max_by_key(b.r().boxes.iter(), |x| x.baseline()).unwrap().clone();
        let la = py::min_by_key(a.r().boxes.iter(), |x| x.baseline()).unwrap().clone();
        hb.line_id() != la.line_id() && hb.baseline() >= la.baseline()
    };
    if !table.is_empty()
        && (out.windows(2).any(|w| top(&w[1]) >= top(&w[0]))
            || !out.iter().all(|p| gutters(p).iter().all(|&(lo, hi)| ours(lo, hi)))
            || out.iter().any(|p| columns_of(p, false).iter().any(|k| k.len() > 1 && k.iter().any(across)))
            || out.iter().any(|p| (0..p.len()).any(|i| p[i + 1..].iter().any(|b| overlaps(p[i].x(), p[i].rt(), b.x(), b.rt()) && above(b, &p[i])))))
    {
        return vec![];
    }
    // column -> the lowest baseline the rows before have in it
    let mut lowest: HashMap<usize, f64> = HashMap::default();
    for p in &out {
        if p.iter().any(|b| {
            lowest.get(&column[&b.id()]).is_some_and(|&l| py::max_of(b.r().boxes.iter().map(|x| x.baseline())) >= l)
        }) {
            return vec![];
        }
        for b in p {
            let c = column[&b.id()];
            let mut v: Vec<f64> = b.r().boxes.iter().map(|x| x.baseline()).collect();
            if let Some(&l) = lowest.get(&c) {
                v.push(l);
            }
            lowest.insert(c, py::min_of(v));
        }
    }
    out.iter().map(|p| {
        let cells: Vec<Blk> = columns_of(p, false).iter().map(|k| block_of(py::sorted_by_key(boxes_in(k), |x| x.soi()))).collect();
        Row::new(cells)
    }).collect()
}

/// The box is an amount in brackets, a loss, as no running number is written: »(4,143)«, »(0.2)«.
fn amount(x: &Bx) -> bool {
    let x = x.r();
    let t: Vec<char> = if x.words.len() == 1 { x.words[0].r().text.chars().collect() } else { vec![] };
    t.len() > 4 && t[0] == '(' && t[t.len() - 1] == ')' && t[1..t.len() - 1].windows(3).any(|w| unicode::isdigit(w[0]) && ",.".contains(w[1]) && unicode::isdigit(w[2]))
        && t[1..t.len() - 1].iter().all(|c| unicode::isdigit(*c) || ",.".contains(*c))
}

/// The column k when it is a column of values: its values (value_box) on two lines at least, with numbers among them,
/// and its heads - the lines of text in it, on fewer lines than the values. A sign alone, »=« before a fraction, is no
/// such column, nor is a column of bullets, »« before the items of a list. Else None.
///
/// The heads are words or have numbers in them, »F- 1«, and are no letters of a formula. They stand over the values
/// they name: »Page« over the page numbers of a table of contents, »Leased« under »2011« over a column of amounts, a
/// year alone over them, and the same again over the next table under it. What stands in a value's place is a value.
pub fn value_column(k: &[Blk]) -> Option<(Vec<Bx>, Vec<Bx>)> {
    if k.is_empty() || !k.iter().all(|b| { let b = b.r(); b.frame.is_none() && !b.boxes.is_empty() }) {
        return None;
    }
    let (mut values, others): (Vec<Bx>, Vec<Bx>) = boxes_in(k).into_iter().partition(|x| value_box(&x.r()) || amount(x));
    let (heads, numbers): (Vec<Bx>, Vec<Bx>) = others.into_iter().partition(|x| text_box(&x.r()));
    let count = |xs: &[Bx]| xs.iter().map(|x| x.line_id()).collect::<HashSet<u64>>().len();
    // a number in brackets alone, »(3)«, is a loss among amounts and a running number among no others
    if !numbers.is_empty() && (count(&numbers) >= count(&values)
        || !numbers.iter().all(|x| x.r().words.len() == 1 && x.r().words[0].r().text.starts_with('('))) {
        return None;
    }
    values.extend(numbers);
    if values.is_empty() {
        return None;
    }
    let named = |x: &Bx| x.r().words.iter().any(|w| {
        let w = w.r();
        w.text.chars().filter(|&c| unicode::isalpha(c)).count() > 1 || w.text.chars().any(unicode::isdigit)
    });
    // a text under a number and no wider than a number stands for one, »n/a« under »5.25%« - but not where it is the
    // first of several on its line of the column: that names those after it
    let all = boxes_in(k);
    let names = |x: &Bx| {
        let on: Vec<&Bx> = all.iter().filter(|y| y.line_id() == x.line_id()).collect();
        on.len() > 1 && on.iter().all(|y| y.x() >= x.x())
    };
    let first = py::max_of(values.iter().map(|x| x.baseline()));
    let widest = py::max_of(values.iter().filter(|x| x.r().words.len() == 1).map(|x| x.rt() - x.x()).chain([0.0]));
    let (none, mut heads): (Vec<Bx>, Vec<Bx>) = heads.into_iter().partition(|x| x.baseline() < first && x.rt() - x.x() <= widest && !names(x));
    // the column is one of numbers: a list of names under »2004 (326)« is none. What is written over again counts once, and
    // a number with its unit or its mark, »38.1 a«, is one. And a letter alone is one of a formula's, but among numbers on
    // twice as many lines or more
    let begins = |t: &str| t.chars().find(|c| unicode::isalnum(*c)).is_some_and(unicode::isdigit);
    let words: HashSet<String> = none.iter().map(|x| x.r().text()).filter(|t| !begins(t)).collect();
    if count(&values) < words.len() || !none.iter().all(named) && count(&values) < 2 * count(&none) {
        return None;
    }
    values.extend(none);
    // years over the amounts name them, as words do: »2003« over »6.00%« and »4.50%«
    let year = |x: &Bx| crate::tables::year(&x.r().text());
    if py::max_by_key(values.iter(), |x| x.baseline()).is_some_and(year) {
        let (years, amounts): (Vec<Bx>, Vec<Bx>) = values.iter().cloned().partition(year);
        if count(&amounts) > count(&years) + count(&heads) {
            heads.extend(years);
            values = amounts;
        }
    }
    let number = |c: char| unicode::isdigit(c) || unicode::category(c) == "Sc";
    if count(&values) < 2 || count(&heads) >= count(&values)
        || !values.iter().any(|x| x.r().words.iter().any(|w| w.r().text.chars().any(number)))
        || !heads.iter().all(named)
        || !values.iter().chain(&heads).all(|x| { let x = x.r(); x.turned == 0.0 && !x.formula_box && !x.garbled && !x.built() }) {
        return None;
    }
    Some((values, heads))
}

/// Where each of the boxes stands: its baseline, its height, its left edge and its right.
fn places(xs: &[Bx]) -> Vec<(f64, f64, f64, f64)> {
    xs.iter().map(|x| (x.baseline(), x.lh(), x.x(), x.rt())).collect()
}

/// The text of texts (places) that the value box x stands beside on its line, or None: the nearest of those on its
/// line. A value is set on the line it belongs to, sharing its baseline (BASE_TOL, in the smaller of the two heights), and the
/// slice of a line (lines_of) reaches further: »2« set larger than the layers of a borehole reached up into the slice
/// of the first layer's second line, and shares its own layer's baseline, while »10«, the second chapter of »Rapports
/// des contrôleurs légaux des comptes sur les comptes sociaux et les comptes consolidés«, is set half a line under the
/// item's last line, in the column's own spacing. A bold number set a point off the item it names shares its baseline
/// (»464 | Bilanz«). And the value belongs to the text it is set beside: the numbers of a list of explanations
/// stand beside them, far from the title across the page whose baseline two of them share.
fn stands_on(x: &Bx, texts: &[(f64, f64, f64, f64)]) -> Option<usize> {
    let (y0, h, x0, x1) = (x.baseline(), x.lh(), x.x(), x.rt());
    let on = (0..texts.len()).filter(|&k| (texts[k].0 - y0).abs() <= BASE_TOL * py::min(h, texts[k].1));
    py::min_by_key(on, |&k| py::max(x0 - texts[k].3, texts[k].2 - x1))
}

/// Each of the blocks with a value on its lines (lines: the ids of the lines the values stand on) has one on its first
/// line or its last: an item's number is set at its beginning, or at its end after the leader - »09« on the first line
/// of »Der Vorstand der Volkswagen | Aktiengesellschaft«, the pages on the last line of each article, its authors'. A
/// number set in the middle of a block numbers a line, not an item: the line numbers in the gutter of a patent's two
/// columns, »15« beside the second line from the end of a paragraph. A block with several values is several items that
/// stream gives as one, each beginning at its number: the last item of a list, »Område: …«, the explanations »4« to
/// »18« and the bullet of the next list in one block.
pub fn at_items(lines: &HashSet<u64>, blocks: &[Blk]) -> bool {
    for b in blocks {
        let own: HashSet<u64> = b.r().boxes.iter().map(|x| x.line_id()).collect();
        if own.intersection(lines).count() != 1 {
            continue;
        }
        let top = py::max_by_key(b.r().boxes.iter(), |x| x.top()).unwrap().clone();
        let low = py::min_by_key(b.r().boxes.iter(), |x| x.baseline()).unwrap().clone();
        if !lines.contains(&top.line_id()) && !lines.contains(&low.line_id()) {
            return false;
        }
    }
    true
}

/// Stream writes the values apart from the lines they stand on (line: a value's line): of the blocks' words in
/// stream order, none of the values comes right before or right after a word of text on its own line - the page numbers
/// of a table of contents that stream writes in a block of their own, all before the items or all after them - or
/// stream writes them in one go, no line of text between two of them but their own columns' heads (heads), beside
/// several blocks of text: from the last label of a table it may go straight on to the value beside it, the last of
/// its column. The two lines of an item's number beside one paragraph, »3-« over »2«, are one cell.
pub fn written_apart(values: &[Bx], heads: &[Bx], blocks: &[Blk], line: &dyn Fn(&Bx) -> u64) -> bool {
    let mut order: Vec<(usize, Bx)> = vec![];
    for b in blocks {
        if b.r().frame.is_some() {
            continue;
        }
        for x in &b.r().boxes {
            for w in &x.r().words {
                order.push((w.r().soi, x.clone()));
            }
        }
    }
    order.sort_by_key(|o| o.0);
    let place: HashMap<usize, usize> = order.iter().enumerate().map(|(i, (s, _))| (*s, i)).collect();
    let ends = |x: &Bx| {
        let sois: Vec<usize> = x.r().words.iter().map(|w| w.r().soi).collect();
        (place[sois.iter().min().unwrap()], place[sois.iter().max().unwrap()])
    };
    // the numbers say it: a text in a number's place (value_column) stands beside texts of its own row
    let apart = values.iter().filter(|x| !text_box(&x.r())).all(|x| {
        let (lo, hi) = ends(x);
        [lo.checked_sub(1), Some(hi + 1)].into_iter().flatten().filter_map(|k| order.get(k))
            .all(|(_, y)| y.line_id() != line(x) || !text_box(&y.r()))
    });
    let (lo, hi) = (values.iter().map(|x| ends(x).0).min(), values.iter().map(|x| ends(x).1).max());
    let own: HashSet<u64> = heads.iter().chain(values).map(|x| x.id()).collect();
    let lines: HashSet<u64> = values.iter().map(line).collect();
    let several = blocks.iter().filter(|b| b.r().boxes.iter().any(|x| lines.contains(&x.line_id()) && text_box(&x.r()) && !own.contains(&x.id()))).count() > 1;
    apart || several && lo.zip(hi).is_some_and(|(lo, hi)| order[lo..=hi].iter().all(|(_, y)| own.contains(&y.id()) || !text_box(&y.r())))
}

/// The layout columns K, where a column of values stands on the lines of the text beside it: a column of values
/// (value_column), each value beside the text of the same column next to it on its line (stands_on), at that column's
/// items (at_items), and which stream writes apart from those lines (written_apart). It is no layout column of its own:
/// each value is read with the line it stands on, in a row - the page numbers of a table of contents, which stream
/// writes all before or all after the items, each on its item's line: »05 | Brief an unsere Aktionärinnen und
/// Aktionäre«, »79 | Principal exchange rates«, »3 | Forord«. Where stream writes them so, the geometry alone says
/// which line a value belongs to, and read as a column of their own, an agent cannot see which page an item is on. A
/// side that is only numbers: a column with text in it is the page's text, and stream decides it. The page's footer and
/// running head stand apart (read_page). The column joins the one beside it whose text its values stand beside: the
/// page numbers between the two columns of a contents, »212 | Allgemeine Informationen«, stand nearer to the right
/// column's items than to the left column's on the lines they share.
///
/// So is a table read that stream writes column by column: first all the labels, then the amounts of 2011, then those
/// of 2010. Each column of amounts stands under its heads (value_column), on the lines of the labels (labelled) - the
/// nearest column of text past the other columns of values - and the columns between the two stand in the same rows.
/// Two columns are a table's as well where the page draws its rows across them (striped), and a column of text beside
/// one that is read in rows is the table's where its cells stand in those rows (in_rows): »Location« and »Fuel« beside
/// the names and the numbers of a list of power plants. Two columns of running text are none of this.
///
/// The first of the two, numbers alone beside the text next to them, is what stream is held against where it chooses
/// between the bands and the columns; a table's columns (tabular) are joined after it. That a column belongs to another
/// is no reason to read the rest in columns. Gives the columns after the first and after both.
pub fn on_their_lines(k_: &[Vec<Blk>], blocks: &[Blk]) -> (Vec<Vec<Blk>>, Vec<Vec<Blk>>) {
    let mut k_: Vec<Vec<Blk>> = k_.to_vec();
    let own = |k: &[Blk]| -> Vec<Blk> { k.iter().filter(|b| !(b.r().footer || b.r().header)).cloned().collect() };
    let texts = |k: &[Blk]| -> Vec<Bx> {
        // the lines of a block of text, most of its lines, are text, also one that holds a year or a number alone: »… in
        // the period ended December 31, | 2017«
        let text = |b: &Blk| 2 * b.r().boxes.iter().filter(|x| text_box(&x.r())).count() > b.r().boxes.len();
        own(k).iter().filter(|b| b.r().frame.is_none()).flat_map(|b| { let all = text(b); b.r().boxes.iter().filter(|x| text_box(&x.r()) || all && !x.r().words.is_empty()).cloned().collect::<Vec<_>>() }).collect()
    };
    // a column with no text of its own to stand beside: values, or signs, or marks alone - »(b)«, the note to a number in
    // the column before it, names no row
    let mark = |x: &Bx| { let x = x.r(); x.words.len() == 1 && crate::write::list_marker(&x.words[0]) };
    let mut bare: Vec<bool> = k_.iter().map(|k| texts(k).iter().all(mark) || value_column(&own(k)).is_some()).collect();
    // the columns read as the rows of a table
    let mut rows: Vec<bool> = vec![false; k_.len()];
    let mut beside_text: Vec<Vec<Blk>> = vec![];
    let (mut tabular, mut i) = (false, 0);
    loop {
        if i >= k_.len() || k_.len() < 2 {
            if tabular {
                break;
            }
            beside_text = k_.clone();
            (tabular, i) = (true, 0);
            continue;
        }
        let (values, column_heads) = if rows[i] { (vec![], vec![]) } else { value_column(&own(&k_[i])).unwrap_or_default() };
        if !tabular && !column_heads.is_empty() {
            i += 1;
            continue;
        }
        // the nearest column of text on each side, past the other columns of values
        let named_by = (0..i).rev().find(|&j| !bare[j]);
        let left = named_by.filter(|&j| tabular || j + 1 == i);
        let right = (i + 1..k_.len()).find(|&j| !bare[j]).filter(|&j| tabular || j == i + 1);
        // a value's text is the nearest on its line, on either side - but a block of text after the values, with several
        // of them on its lines, is no list of what they number: the text before them names them, »Basic | 50,789 | …«
        // beside a paragraph in the next layout column
        let beside_of = |sides: &[Option<usize>]| {
            let ts: Vec<(usize, Bx)> = sides.iter().flatten().flat_map(|&j| texts(&k_[j]).into_iter().map(move |y| (j, y))).collect();
            let at = places(&ts.iter().map(|(_, y)| y.clone()).collect::<Vec<Bx>>());
            let found: Vec<Option<usize>> = values.iter().map(|x| stands_on(x, &at)).collect();
            let js: HashSet<usize> = found.iter().flatten().map(|&k| ts[k].0).collect();
            let beside: IndexMap<u64, Option<Bx>> = values.iter().zip(&found).map(|(x, k)| (x.id(), k.map(|k| ts[k].1.clone()))).collect();
            (beside, js)
        };
        let (mut beside, mut js) = beside_of(&[left, right]);
        let several = |beside: &IndexMap<u64, Option<Bx>>, j: usize| {
            let on: HashSet<u64> = beside.values().flatten().map(|y| y.line_id()).collect();
            k_[j].iter().any(|b| b.r().boxes.iter().filter(|x| on.contains(&x.line_id())).count() > 1)
        };
        if named_by.is_some() && right.is_some_and(|r| js.contains(&r) && several(&beside, r)) {
            let before = beside_of(&[named_by]);
            if !before.1.is_empty() && labelled(&values, &before.0, !column_heads.is_empty(), true) {
                if !tabular {
                    i += 1;
                    continue;
                }
                (beside, js) = before;
            }
        }
        // a row's name may stand in the column before, that of the items' numbers: »SIGNATURES« under »ITEM 16.«
        if let (Some(j), 1) = (named_by, js.len()) {
            let before: Vec<Bx> = (0..j).rev().find(|&c| !bare[c]).map(|c| texts(&k_[c])).unwrap_or_default();
            let at = places(&before);
            if js.contains(&j) {
                for x in &values {
                    if beside[&x.id()].is_none() {
                        beside.insert(x.id(), stands_on(x, &at).map(|k| before[k].clone()));
                    }
                }
            }
        }
        if values.is_empty() || js.len() != 1 || !labelled(&values, &beside, !column_heads.is_empty(), tabular) {
            i += 1;
            continue;
        }
        let j = *js.iter().next().unwrap();
        let lines: HashSet<u64> = beside.values().flatten().map(|y| y.line_id()).collect();
        // past other columns, the text after the values is what they number, item by item: the years before the first
        // column of a table are no numbers of the paragraph in the next layout column
        if j > i + 1 && several(&beside, j) {
            i += 1;
            continue;
        }
        // one block of values beside one block of text with about twice its lines or more: a cell over several lines
        // beside another, »685 04« over »-059« beside the three lines of its title, and no lines of their own - unless
        // they are running numbers, »1« over »2«, which begin an item each
        let among = |k: &[Blk], xs: &dyn Fn(&Bx) -> bool| own(k).into_iter().filter(|b| b.r().boxes.iter().any(xs)).collect::<Vec<Blk>>();
        let (vs, ls) = (among(&k_[i], &|x| beside.contains_key(&x.id())), among(&k_[j], &|x| lines.contains(&x.line_id()) && text_box(&x.r())));
        let running = |b: &Blk| {
            let ns: Vec<Option<u32>> = b.r().boxes.iter().map(|x| x.r().text().parse().ok()).collect();
            ns.windows(2).all(|w| w[0].is_some() && w[1] == w[0].map(|n| n + 1))
        };
        if vs.len() == 1 && ls.len() == 1 && !running(&vs[0]) && ls[0].r().boxes.len() + 1 >= 2 * vs[0].r().boxes.len()
            && ls[0].r().boxes.len() > vs[0].r().boxes.len() {
            i += 1;
            continue;
        }
        let items: Vec<Blk> = own(&k_[j]).into_iter().filter(|b| b.r().frame.is_none()).collect();
        if !at_items(&lines, &items) || !written_apart(&values, &column_heads, blocks, &|x: &Bx| beside[&x.id()].as_ref().map_or(x.line_id(), |y| y.line_id())) {
            i += 1;
            continue;
        }
        // the columns between the two stand in the same rows
        let (a, b) = (i.min(j), i.max(j));
        let joined: Vec<Blk> = flat(&k_[a..=b]);
        k_.splice(a..=b, [joined]);
        bare.splice(a..=b, [false]);
        rows.splice(a..=b, [true]);
        i = a + 1;
    }
    let mut i = 0;
    while i + 1 < k_.len() {
        let (a, b) = (own(&k_[i]), own(&k_[i + 1]));
        if striped(&a, &b) || rows[i] != rows[i + 1] && (rows[i] && in_rows(&b, &a) || rows[i + 1] && in_rows(&a, &b)) {
            let next = k_.remove(i + 1);
            k_[i].extend(next);
            rows.remove(i + 1);
            rows[i] = true;
            i = i.saturating_sub(1);
        } else {
            i += 1;
        }
    }
    (beside_text, k_)
}

/// x the glyphs' height: how far the baselines of one row stand apart from cell to cell, by the font and the size each
/// is set in - three times the noise of an edge
const SET_ON: f64 = 3.0 * EDGE_NOISE;

/// The values stand on the lines of the texts that name them (beside: a value's text, stands_on). Under heads, a value
/// may stand on a line of its own - a year among the heads, a sum with no label - but no two such lines follow each
/// other under the first text: the text beside them has ended, or runs on in lines of its own.
///
/// And in a table (tabular) they are set on those lines: from one value to the next, a value stands as far over or under its text's line,
/// within SET_ON of the glyphs' height. The lines of a paragraph and the rows of a table in the layout column beside it
/// have spacings of their own, and drift against each other from line to line: »percent of the institutions; however,
/// …« 0.15 of the height over »14-17 | 231,000 | 1.3«, the next line level with »18-19«, and the third under it 0.33
/// under »22-24«. And numbers set on a picture stand level with the lines of the list beside it only by chance.
fn labelled(values: &[Bx], beside: &IndexMap<u64, Option<Bx>>, headed: bool, tabular: bool) -> bool {
    let at = |x: &Bx| beside.get(&x.id()).and_then(|y| y.clone());
    // the values' lines from the top, each with its text
    let mut lines: Vec<(Bx, Option<Bx>)> = vec![];
    for x in py::sorted_by_key(values.iter().cloned(), |x| -x.baseline()) {
        match lines.last_mut().filter(|l| (l.0.baseline() - x.baseline()).abs() <= BASE_TOL * py::min(l.0.lh(), x.lh())) {
            Some(l) => l.1 = l.1.take().or(at(&x)),
            None => { let y = at(&x); lines.push((x, y)) }
        }
    }
    let Some(first) = lines.iter().position(|l| l.1.is_some()) else { return false };
    let off: Vec<f64> = lines.iter().filter_map(|(x, y)| y.as_ref().map(|y| (x.baseline() - y.baseline()) / py::min(x.lh(), y.lh()))).collect();
    let drifts = tabular && off.windows(2).any(|w| (w[0] - w[1]).abs() > SET_ON);
    !drifts && (headed || lines.iter().all(|l| l.1.is_some())) && !lines[first..].windows(2).any(|w| w[0].1.is_none() && w[1].1.is_none())
}

/// The column k stands in the rows of the table t beside it: its blocks are cells - most of them one line, or values
/// one under the other - and each begins on a line of the table's, but the heads over the table's own: set on it, as
/// far over or under it as the others within SET_ON to each side, not beside it by chance - the numbers on a
/// picture, beside the list that explains them.
fn in_rows(k: &[Blk], t: &[Blk]) -> bool {
    if !k.iter().chain(t).all(|b| { let b = b.r(); b.frame.is_none() && !b.boxes.is_empty() && !turned(&b) })
        || 2 * k.iter().filter(|b| { let b = b.r(); b.boxes.len() == 1 || b.boxes.iter().all(|x| value_box(&x.r()) || amount(x)) }).count() <= k.len() {
        return false;
    }
    let lines = places(&boxes_in(t));
    let top = py::max_of(lines.iter().map(|l| l.0));
    let off: Vec<Option<f64>> = k.iter().map(|b| {
        let x = top_box(b);
        stands_on(&x, &lines).map(|n| (x.baseline() - lines[n].0) / py::min(x.lh(), lines[n].1))
    }).collect();
    let set: Vec<f64> = off.iter().flatten().copied().collect();
    !set.is_empty() && py::max_of(set.iter().copied()) - py::min_of(set.iter().copied()) <= WIDE * SET_ON
        && k.iter().zip(&off).all(|(b, o)| o.is_some() || top_box(b).baseline() > top)
}

/// The page draws the rows of a table across the two columns: the lines that hold a cell of each stand on one ground on
/// both sides, and it changes from a stripe to the paper and back to the same stripe. One of the columns at least is one
/// of cells: most of its blocks are one line.
fn striped(a: &[Blk], b: &[Blk]) -> bool {
    let plain = |k: &[Blk]| k.iter().all(|b| { let b = b.r(); b.frame.is_none() && !b.boxes.is_empty() && !turned(&b) });
    let short = |k: &[Blk]| 2 * k.iter().filter(|b| b.r().boxes.len() == 1).count() > k.len();
    if !plain(a) || !plain(b) || !(short(a) || short(b)) {
        return false;
    }
    let (xs, ys) = (boxes_in(a), boxes_in(b));
    let at = places(&ys);
    let mut grounds: Vec<Value> = vec![];
    for x in py::sorted_by_key(xs, |x| -x.baseline()) {
        let (y0, h) = (x.baseline(), x.lh());
        for (_, y) in at.iter().zip(&ys).filter(|(p, _)| (p.0 - y0).abs() <= BASE_TOL * py::min(h, p.1)) {
            match (ground(&x), ground(y)) {
                (Some(p), Some(q)) if same_ground(p.clone(), q.clone()) => grounds.push(p),
                _ => return false,
            }
        }
    }
    grounds.dedup_by(|p, q| same_ground(p.clone(), q.clone()));
    let paper = |g: &Value| same_ground(g.clone(), Value::None);
    grounds.windows(3).any(|w| !paper(&w[0]) && paper(&w[1]) && same_ground(w[0].clone(), w[2].clone()))
}

/// The rows of one band where values stand on the lines of the text beside them (on_their_lines), or None: the columns
/// of values (value_column), which stream writes apart from their lines (stands_on), each line of them with text of the
/// band on it. Each value line is a row. A block of the text is a cell in the row of the value on its lines, where it
/// has one - »90 | 2. | Scope of consolidation, acquisitions<br>of businesses …« - and where it has several, the lines
/// it holds between them are not shown, and each of its lines stands in a row of its own, by the line it stands on: »09
/// | Der Vorstand der Volkswagen« over »Aktiengesellschaft«, where stream gives four items as one block. A block with
/// no value on its lines is a row of its own.
///
/// Where the text has rows of its own (rowed: stream reads it as rows across its columns, passes), each of its blocks
/// is a row's cell, and the values stand in its rows only one to a block of each column: two numbers on the lines of
/// one layer of a borehole, »11« and »14«, where »14« stands beside the layer's second line and the page draws it to
/// the layer under it with a leader line, are no rows of the layer's. But a block with a value on each of its lines is
/// several items that stream gives as one: »Business« over »Risk Factors« over »Properties«, each with its page.
///
/// Where the band's layout columns were joined (joined: on_their_lines), that stream writes the values apart is known.
pub fn with_values(blocks: &[Blk], columns: &[Vec<Blk>], rowed: bool, joined: bool) -> Option<Vec<Rw>> {
    let cols: Vec<&Vec<Blk>> = columns.iter().filter(|k| value_column(k).is_some()).collect();
    // the columns' heads are cells of their own, a line each
    let mut heads: Vec<Blk> = vec![];
    let mut values: Vec<Bx> = vec![];
    for k in &cols {
        let (v, h) = value_column(k).unwrap();
        values.extend(v);
        heads.extend(h.into_iter().map(|x| block_of(vec![x])));
    }
    let mut rest: Vec<Blk> = blocks.iter().filter(|b| !cols.iter().any(|k| one_of(b, k))).cloned().collect();
    if cols.is_empty() || rest.iter().any(|b| b.r().frame.is_some() || turned(&b.r())) {
        return None;
    }
    let texts: Vec<Bx> = boxes_in(&rest).into_iter().filter(|x| text_box(&x.r())).collect();
    let at = places(&texts);
    let beside: HashMap<u64, Option<Bx>> = values.iter().map(|x| (x.id(), stands_on(x, &at).map(|k| texts[k].clone()))).collect();
    let alone = beside.values().filter(|y| y.is_none()).count();
    if if heads.is_empty() { alone > 0 } else { 2 * alone >= values.len() } {
        return None;
    }
    let on = |x: &Bx| -> Ln { beside[&x.id()].as_ref().map_or_else(|| x.r().line(), |y| y.r().line()) };
    let mut lines: IndexMap<u64, Ln> = IndexMap::default();
    for x in &values {
        let l = on(x);
        lines.insert(l.id(), l);
    }
    let keys: HashSet<u64> = lines.keys().copied().collect();
    if lines.len() < 2 || !joined && !written_apart(&values, &boxes_in(&heads), blocks, &|x: &Bx| on(x).id()) || !at_items(&keys, &rest) {
        return None;
    }
    if rowed && cols.iter().any(|k| {
        let vs: HashSet<u64> = value_column(k).unwrap().0.iter().map(|x| on(x).id()).collect();
        rest.iter().any(|b| {
            let own: HashSet<u64> = b.r().boxes.iter().map(|x| x.line_id()).collect();
            let on = vs.intersection(&own).count();
            on > 1 && on < own.len()
        })
    }) {
        return None;
    }
    rest.extend(heads);
    // line.id -> the row's cells
    let mut rows: IndexMap<u64, Vec<Blk>> = IndexMap::default();
    for x in &values {
        rows.entry(on(x).id()).or_default().push(block_of(vec![x.clone()]));
    }
    for b in &rest {
        // the lines the block stands on that have a row (lines grows as blocks without one add theirs)
        let mut at: Vec<u64> = vec![];
        for x in &b.r().boxes {
            let l = x.line_id();
            if lines.contains_key(&l) && !at.contains(&l) {
                at.push(l);
            }
        }
        if at.len() == 1 {
            rows.entry(at[0]).or_default().push(b.clone());
            continue;
        }
        if at.is_empty() {
            let top = py::max_by_key(b.r().boxes.iter(), |x| x.top()).unwrap().clone();
            let l = top.r().line();
            lines.entry(l.id()).or_insert(l.clone());
            rows.entry(l.id()).or_default().push(b.clone());
            continue;
        }
        for x in b.r().boxes.clone() {
            let l = x.r().line();
            lines.entry(l.id()).or_insert(l.clone());
            rows.entry(l.id()).or_default().push(block_of(vec![x.clone()]));
        }
    }
    let order = py::sorted_by_key(rows.keys().copied(), |k| -lines[k].r().baseline());
    Some(order.iter().map(|k| Row::new(py::sorted_by_key(rows[k].iter().cloned(), |c| c.x()))).collect())
}

/// Each block of the band stands centred in height between the band above it and the band below it: the middle of its
/// lines halfway between the lowest line above and the highest line below, within EDGE_NOISE of its glyphs' height -
/// the file's placement. A cell over two rows of a table set centred on them: »2015« and »2024« halfway between
/// »2025  2026  2030« and »Objectifs  Réalisations  Objectifs« in the head, while the values of a chart in the right
/// layout column stand nearer the pie charts' totals over them than their labels under them.
pub fn centred_between(band: &[Blk], above: &[Blk], below: &[Blk]) -> bool {
    let lo = py::min_of(boxes_in(above).iter().map(|x| x.baseline()));
    let hi = py::max_of(boxes_in(below).iter().map(|x| x.baseline()));
    band.iter().filter(|b| b.has_boxes()).all(|b| {
        let bs = b.r().boxes.clone();
        let mid = (py::max_of(bs.iter().map(|x| x.baseline())) + py::min_of(bs.iter().map(|x| x.baseline()))) / 2.0;
        (mid - (lo + hi) / 2.0).abs() <= EDGE_NOISE * py::max_of(bs.iter().map(|x| x.lh()))
    })
}

pub fn stream_gap(k: &[Blk], n: &[Blk]) -> f64 {
    if k.is_empty() || n.is_empty() {
        return f64::INFINITY;
    }
    let gaps = k.iter().filter_map(|a| a.soi()).flat_map(|a| n.iter().filter_map(|b| b.soi()).map(move |b| (a as i64 - b as i64).abs() as f64)).collect::<Vec<_>>();
    py::min_of(gaps)
}

pub fn first_baseline(b: &Blk) -> Option<f64> {
    if b.has_boxes() { Some(top_box(b).baseline()) } else { None }
}

pub fn rows_on_baseline(b_: &[Vec<Blk>]) -> bool {
    for bd in b_ {
        let baseline: Vec<f64> = bd.iter().filter(|b| b.has_boxes() && b.r().frame.is_none()).map(|b| first_baseline(b).unwrap()).collect();
        if baseline.len() < 2
            || py::max_of(baseline.iter().copied()) - py::min_of(baseline.iter().copied()) > NOISE * py::min_of(boxes_in(bd).iter().map(|x| x.lh())) {
            return false;
        }
    }
    true
}

pub fn joined_by(edge: &[Blk], blocks: &[Blk]) -> bool {
    if !edge.iter().all(|b| b.r().boxes.len() == 1) {
        return false;
    }
    let rest: Vec<Blk> = blocks.iter().filter(|b| !one_of(b, edge)).cloned().collect();
    rest.len() > 1 && columns_of(&rest, true).len() > columns_of(blocks, true).len()
}

pub fn top_box(b: &Blk) -> Bx {
    py::max_by_key(b.r().boxes.iter(), |x| x.top()).unwrap().clone()
}

pub fn level(b: &Blk, blocks: &[Blk]) -> f64 {
    if !b.has_boxes() {
        return b.top();
    }
    let h = top_box(b);
    py::max_of(blocks.iter().filter(|c| {
        c.has_boxes() && {
            let t = top_box(c);
            (t.baseline() - h.baseline()).abs() <= NOISE * py::max(t.lh(), h.lh())
        }
    }).map(|c| c.top()))
}

pub fn right_aligned(k: &[Blk]) -> bool {
    let tol = py::min_of(boxes_in(k).iter().map(|x| x.lh())) / WIDE;
    let rs: Vec<f64> = k.iter().map(|b| b.rt()).collect();
    let xs: Vec<f64> = k.iter().map(|b| b.x()).collect();
    py::max_of(rs.iter().copied()) - py::min_of(rs.iter().copied()) <= tol && tol < py::max_of(xs.iter().copied()) - py::min_of(xs.iter().copied())
}

pub fn in_middle(b: &Blk, baseline: &[f64]) -> bool {
    let y = b.r().boxes[0].baseline();
    py::min_of(baseline.iter().copied()) < y && y < py::max_of(baseline.iter().copied())
}

/// The sizes the bands' boxes are set in (Box.style), None left out.
pub fn sizes(bands: &[Vec<Blk>]) -> BTreeSet<i64> {
    bands.iter().flat_map(|bd| boxes_in(bd)).filter_map(|x| x.r().style().0).collect()
}

pub fn distance(a: &[Blk], b: &[Blk]) -> f64 {
    py::min_of(a.iter().map(|bl| bl.bottom())) - py::max_of(b.iter().map(|bl| {
        let bs: Vec<f64> = bl.r().boxes.iter().map(|x| x.baseline()).collect();
        if bs.is_empty() { bl.top() } else { py::max_of(bs) }
    }))
}

pub fn crosses(band: &[Blk], g: &[G2]) -> bool {
    band.iter().any(|b| g.iter().any(|&(lo, hi)| b.x() < lo && b.rt() > hi))
}

/// The rule at height y reaches across from x0 to x1, from the left edge to the right within a glyph height lh, broken
/// at most by gaps narrower than lh: its breaks, or None. A rule can be drawn in pieces, one under each column with a
/// gap at each gutter: the rule under the totals of a table, which reached its right edge only in the piece under its
/// last column, and the rules under the tabs at the head of the page. by_y: the horizontal rules sorted by their
/// height.
pub fn rule_across(y: f64, x0: f64, x1: f64, lh: f64, by_y: &[Rule]) -> Option<Vec<G2>> {
    let t = EDGE_NOISE * lh;
    let (lo, hi) = (y - 2.0 * t, y + 2.0 * t);
    // bisect_left(by_y, (lo,)) and bisect_right(by_y, (hi, inf))
    let a = by_y.partition_point(|r| r.0 < lo);
    let e = by_y.partition_point(|r| r.0 < hi || r.0 == hi && r.1 < f64::INFINITY);
    let near = if a < e { &by_y[a..e] } else { &by_y[0..0] };
    let mut s: Vec<(f64, f64)> = near.iter().filter(|r| (r.0 - y).abs() <= t && r.2 >= x0 - lh).map(|r| (r.1, r.2)).collect();
    s.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    if s.is_empty() || s[0].0 > x0 + lh {
        return None;
    }
    let (mut breaks, mut reach) = (vec![], s[0].1);
    for &(a, e) in &s[1..] {
        if a - reach > lh {
            break;
        }
        if a > reach {
            breaks.push((reach, a));
        }
        reach = py::max(reach, e);
    }
    if reach >= x1 - lh { Some(breaks) } else { None }
}

/// One line, centred over the bands beside it: »Selfweight« over its table.
pub fn centred(band: &[Blk], others: &[Vec<Blk>]) -> bool {
    let b = &band[0];
    let all = flat(others);
    let (x0, x1) = (min_x(&all), max_r(&all));
    b.r().boxes.len() == 1 && ((b.x() + b.rt()) / 2.0 - (x0 + x1) / 2.0).abs() <= b.r().boxes[0].lh()
}

/// A title row over (or under) the table - or a cell on one line alone in one of the table's columns after the first,
/// whatever its size: »Side 3 af 10« over the footer's right column. A heading over a table stands in the first column
/// or over all of it and is not larger than the table.
pub fn title(band: &[Blk], g: &[G2], others: &[Vec<Blk>]) -> bool {
    if band.len() == 1 && band[0].r().boxes.len() == 1 && !crosses(band, g) && !g.is_empty()
        && band[0].x() > py::min_of(g.iter().map(|t| t.0)) {
        return true;
    }
    band.len() == 1 && (!crosses(band, g) || centred(band, others)) && sizes(&[band.to_vec()]).is_subset(&sizes(others))
}

/// The rules that tie a head to a run of the columns of the band under it: rules drawn right under the head - reaching
/// across it, over two cells of the band or more, over their baselines (a bold year's box reaches a little above the
/// rule over it), cutting none of the band's cells - where the head is one block, set no larger than the band (the 22
/// pt title »Index of exhibits filed with Form 10-K …« over its table of exhibits in 8.5 pt), that stream writes with
/// the band, no other words between them: right before it, right after it or among its cells. »December 31,« set right
/// over »2006 | 2005«, with the rule under it from the gutter after »Useful Life (Years)« to the table's edge, written
/// between »(Years)« and »2006«; »Percentage of Plan Assets / at Measurement Date« over »2010 | 2009«, written after
/// them. On such a rule the head joins the band's group (band_groups); whether it heads a run of the table's columns,
/// the table's rows say (group_head).
pub fn head_rules(band: &[Blk], head: &[Blk], blocks: &[Blk], horizontals: &[Rule]) -> Vec<Rule> {
    if !written_with(band, head, blocks) {
        return vec![];
    }
    let h = &head[0];
    let tol = max_lh(band) / 2.0;
    let low = py::min_of(boxes_in(head).iter().map(|x| x.baseline()));
    let mid = |c: &Blk| (c.x() + c.rt()) / 2.0;
    horizontals.iter().copied().filter(|&(y, x0, x1)| {
        let under: Vec<&Blk> = band.iter().filter(|c| x0 <= mid(c) && mid(c) <= x1).collect();
        y < low && x0 <= h.x() + tol && h.rt() - tol <= x1 && under.len() >= 2 && under.iter().all(|c| c.bottom() < y)
            && band.iter().all(|c| c.rt() <= x0 + tol || c.x() >= x1 - tol || (x0 - tol <= c.x() && c.rt() <= x1 + tol))
    }).collect()
}

/// The head is one block, set no larger than the band under it, that stream writes with the band, no other words
/// between them: right before it, right after it or among its cells (head_rules).
pub fn written_with(band: &[Blk], head: &[Blk], blocks: &[Blk]) -> bool {
    if head.len() != 1 || !head[0].has_boxes() || band.len() < 2 || sizes(&[head.to_vec()]).iter().max() > sizes(&[band.to_vec()]).iter().max() {
        return false;
    }
    let written = |bs: &[Blk]| -> Vec<usize> {
        bs.iter().flat_map(|b| b.r().boxes.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().soi).collect::<Vec<_>>()).collect::<Vec<_>>()).collect()
    };
    let ours: HashSet<usize> = written(head).into_iter().chain(written(band)).collect();
    let (lo, hi) = (ours.iter().min().copied().unwrap_or(0), ours.iter().max().copied().unwrap_or(0));
    written(blocks).iter().all(|s| *s < lo || *s > hi || ours.contains(s))
}

/// The table's first band is the head of a run of its columns: tied to a run of the columns of the band under it
/// (head_rules) - or set centred within a glyph height over all of the band under it and within its ends, written with
/// it (written_with), with or without a rule: »Year ended December 31,« over »2012 | 2011 | 2010«, a little farther
/// over them than the rows stand apart, under the rule over the whole table; a paragraph over a table, wider than the
/// years under it, centred on them by chance, is none - that is not the table's first column - down the table's rows,
/// headings between them skipped, and rows with cells in the run and after it but none before it, the run ending in a
/// gutter of theirs, the first row with a cell outside the run, its middle beyond an end of the rule as the middles of
/// the cells under it are not, has one left of it, and cells in the run too: »Location« under the two lines of the
/// heads under »Square Footage«. A title over all of a table, with a rule under it across all of it, heads no run of
/// its columns: the dash at the rule's beginning, before each name of a list under »16«, is the run's, as the dash
/// before each row label under »Fair value changes on equity instruments« is. The table is the group's bands, as
/// band_groups gathered them (trimmed_groups): what stands under it, apart from it, says nothing of its columns - the
/// page number in its footer, the source lines under two charts under it.
pub fn group_head(bands: &[Vec<Blk>], blocks: &[Blk], horizontals: &[Rule]) -> bool {
    if bands.len() < 2 {
        return false;
    }
    let mid = |c: &Blk| (c.x() + c.rt()) / 2.0;
    let mut runs: Vec<G2> = head_rules(&bands[1], &bands[0], blocks, horizontals).iter().map(|&(_, x0, x1)| (x0, x1)).collect();
    if written_with(&bands[1], &bands[0], blocks) {
        let (h, (x0, x1), lh) = (&bands[0][0], (min_x(&bands[1]), max_r(&bands[1])), max_lh(&bands[0]));
        if (mid(h) - (x0 + x1) / 2.0).abs() <= lh && x0 - lh <= h.x() && h.rt() <= x1 + lh {
            runs.push((x0, x1));
        }
    }
    runs.iter().any(|&(x0, x1)| {
        for bd in &bands[1..] {
            if gut(bd).is_empty() {
                continue;
            }
            let outside: Vec<&Blk> = bd.iter().filter(|c| mid(c) < x0 || x1 < mid(c)).collect();
            let left = outside.iter().any(|c| mid(c) < x0);
            // a row with cells in the run and after it, none before it, and the run ending in a gutter of it, says
            // nothing of the table's first column: the years under »Year Ended December 31,« and its rule, »2008 … 2012
            // | Thereafter | Total«, with no stub of their own, over »Scheduled vesting—restricted stock units«. A
            // title's underline ends where its words end, across a head: »Stock options and stock appreciation rights
            // (“SARs“)« over »Weighted Average Remaining Contractual Term«
            let tol = EDGE_NOISE * max_lh(bd);
            if !outside.is_empty() && !left && outside.len() < bd.len() && !bd.iter().any(|c| c.x() < x1 - tol && x1 + tol < c.rt()) {
                continue;
            }
            if !outside.is_empty() {
                return left && outside.len() < bd.len();
            }
        }
        false
    })
}

/// One line set into a rule (set_in_rules) over a run of the table's columns after its first, cutting none of them, as
/// a rule across the table between two of its rows does: the rule begins in one of the table's gutters and ends in one
/// or at the table's right edge or after it, and the line stands centred between them - its middle between the middles
/// of the two gutters' near sides and of their far sides (as centred_on in table_rows). The table is the bands over it
/// and the row under it. The unit of the numbers between a table's head and its rows, »karaktergennemsnit« over the
/// five groups of tabel 3.15, »indeks, mænd i alt = 100«. A line from the table's left edge is no line over a run, and
/// text alone shows no run: a heading centred over the table under it lines up with the gutters of the table over it by
/// chance (»Balance Sheet as at March 31, 2026«), as do the heads of a table's groups of columns with the table over it
/// (»Sociétés mises en équivalence (a)« and »Huile«).
pub fn over_run(band: &[Blk], g: &[G2], bands: &[Vec<Blk>]) -> bool {
    if band.len() != 1 || band[0].r().set_in.is_none() {
        return false;
    }
    let b = &band[0];
    let (l, r) = b.r().set_in.unwrap();
    let tol = EDGE_NOISE * b.r().boxes[0].lh();
    let x1 = max_r(&flat(bands));
    let a = g.iter().find(|&&(lo, hi)| lo <= l && l <= hi).copied();
    let e = if r >= x1 - tol { Some((x1, x1)) } else { g.iter().find(|&&(lo, hi)| lo <= r && r <= hi).copied() };
    match (a, e) {
        (Some(a), Some(e)) => a.1 < e.0 && (a.0 + e.0) / 2.0 <= (l + r) / 2.0 && (l + r) / 2.0 <= (a.1 + e.1) / 2.0,
        _ => false,
    }
}

/// Two bands share a gutter: a gutter in each overlaps, and the cell to the left of the one stands in one of the slots
/// to the left of the other, the cell to the right in one of the slots to the right. A slot goes from the middle of one
/// gutter to the middle of the next, and a cell stands in the slot its middle stands in - numbers that are centred
/// stand in their column without overlapping each other (»-« under »2020«). »Navn: | Jane Doe« shares with »E-mail: |
/// jane@example.com | john@example.com«, because the empty cell under the seller is skipped; »Beam Properties |
/// Egenlast, tag« does not share with »Section | Material«, for both of the table's cells stand in the slot to the left
/// of the title over the beam diagram.
pub fn shares(k1: &[Vec<Blk>], k2: &[Vec<Blk>]) -> bool {
    let span = |k: &[Blk]| (min_x(k), max_r(k));
    let g1: Vec<G2> = k1.windows(2).map(|p| (span(&p[0]).1, span(&p[1]).0)).collect();
    let slot = |k: &[Blk]| {
        let (a, b) = span(k);
        let m = py::sum([a, b]) / 2.0;
        g1.iter().filter(|&&(lo, hi)| (lo + hi) / 2.0 < m).count()
    };
    for j in 0..k2.len().saturating_sub(1) {
        let b = (span(&k2[j]).1, span(&k2[j + 1]).0);
        if g1.iter().enumerate().any(|(i, &(lo, hi))| overlaps(lo, hi, b.0, b.1) && slot(&k2[j]) <= i && i < slot(&k2[j + 1])) {
            return true;
        }
    }
    false
}

pub fn in_grid(band: &[Blk], x0: f64, x1: f64, verticals: &[Rule]) -> bool {
    verticals.iter().any(|&(x, y0, y1)| {
        x0 <= x && x <= x1 && overlaps(y0, y1, py::min_of(band.iter().map(|b| b.bottom())), py::max_of(band.iter().map(|b| b.top())))
    })
}

/// Two bands, at least one of them with vertical rules, with no vertical rule going between them, and with two
/// horizontal rules between them - the one's bottom and the other's top: each its own frame, or the table's closing
/// rule drawn double and the heading under it. Pieces at the same x that touch each other are one rule. An empty row in
/// the grid has vertical rules through it, and between a subheading without vertical rules and the row below there is
/// only one horizontal.
pub fn separated(a: &[Blk], b: &[Blk], verticals: &[Rule], horizontals: &[Rule]) -> bool {
    // baseline to baseline
    let lo = py::max_of(b.iter().map(|bl| {
        let bs: Vec<f64> = bl.r().boxes.iter().map(|x| x.baseline()).collect();
        if bs.is_empty() { bl.top() } else { py::max_of(bs) }
    }));
    let hi = py::min_of(a.iter().map(|bl| bl.bottom()));
    let ab: Vec<Blk> = a.iter().chain(b).cloned().collect();
    let (x0, x1) = (min_x(&ab), max_r(&ab));
    if hi <= lo || !(in_grid(a, x0, x1, verticals) || in_grid(b, x0, x1, verticals)) {
        return false;
    }
    let lhs: Vec<f64> = boxes_in(&ab).iter().map(|x| x.lh()).collect();
    let tol = 0.1 * if lhs.is_empty() { 0.0 } else { py::min_of(lhs) };
    // two rules nearer than tol are one: Word draws an edge between two cells as two thin boxes on top of each other
    let mut ys: Vec<f64> = horizontals.iter().filter(|r| lo <= r.0 && r.0 <= hi && overlaps(r.1, r.2, x0, x1)).map(|r| r.0).collect();
    py::sort_floats(&mut ys);
    let apart = (0..ys.len()).filter(|&i| i == 0 || ys[i] - ys[i - 1] > tol).count();
    if apart < 2 {
        return false;
    }
    let mut pieces: IndexMap<F, Vec<(f64, f64)>> = IndexMap::default();
    for &(x, y0, y1) in verticals {
        if x0 <= x && x <= x1 {
            pieces.entry(F(py::round_to(x, 1))).or_default().push((y0, y1));
        }
    }
    for st in pieces.values_mut() {
        st.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
        let (mut from_, mut to_): (Option<f64>, Option<f64>) = (None, None);
        for &(y0, y1) in st.iter() {
            if to_.is_some_and(|t| y0 <= t + tol) {
                to_ = Some(py::max(to_.unwrap(), y1));
            } else {
                from_ = Some(y0);
                to_ = Some(y1);
            }
            if from_.unwrap() <= lo + tol && to_.unwrap() >= hi - tol {
                return false;
            }
        }
    }
    true
}

pub fn slot_of(b: &Blk, row: &[Blk]) -> Option<usize> {
    let k_ = columns_of(row, false);
    let mids: Vec<f64> = gutters_of(&k_).iter().map(|&(lo, hi)| (lo + hi) / 2.0).collect();
    let s = mids.iter().filter(|&&m| m <= b.x()).count();
    if (s == mids.len() || b.rt() <= mids[s]) && overlaps(b.x(), b.rt(), min_x(&k_[s]), max_r(&k_[s])) { Some(s) } else { None }
}

pub fn plain(b: &Blk) -> bool {
    let b = b.r();
    b.frame.is_none() && !b.boxes.is_empty() && !b.footer && !b.header
}

pub fn value(b: &Blk) -> bool {
    let b = b.r();
    b.boxes.len() == 1 && b.boxes[0].r().words.iter().all(|w| {
        let t = &w.r().text;
        t.chars().any(unicode::isdigit) && !t.chars().any(unicode::isalpha)
    })
}

/// The columns are the cells of one row the page draws: the nearest rules over and under the text of each stand at the
/// same two heights, no rule is drawn between them, and the first column has one line, the row's name - »S1-7« beside
/// »Merkmale der Fremdarbeitskräfte des Unternehmens« and two lines of titles with their page numbers. A whole table
/// between the rule under its head and the rule under its last row has a name for each row. The rules have to be drawn
/// between rows, not only over and under a table: a third one stands over or under the two, over every column as they do,
/// no further from them than they stand apart.
fn drawn_row(columns: &[Vec<Blk>], horizontals: &[Rule]) -> bool {
    if columns.len() < 2 || !columns.iter().flatten().all(plain) {
        return false;
    }
    let level = |a: &Bx, c: &Bx| (a.r().baseline() - c.r().baseline()).abs() < a.r().lh() / 2.0;
    let name = boxes_in(&columns[0]);
    if name.is_empty() || !name.iter().all(|x| level(&name[0], x)) {
        return false;
    }
    // a line that goes over the air between two texts on another line of its column makes the column a table of its own,
    // with a cell over two columns: »Geschäftsmodell, Wertschöpfungskette und ...« over »↗ | Ziele und Strategien«
    let spans = |k: &[Blk]| {
        let b = boxes_in(k);
        b.iter().any(|a| b.iter().any(|c| a.rt() < c.x() && level(a, c) && b.iter().any(|o| !level(a, o) && o.x() < a.rt() && c.x() < o.rt())))
    };
    if columns.iter().any(|k| spans(k)) {
        return false;
    }
    let tol = EDGE_NOISE * py::max_of(columns.iter().flat_map(|k| boxes_in(k)).map(|x| x.lh()));
    // the heights of the rules drawn over or under a column
    let own: Vec<Vec<f64>> = columns.iter()
        .map(|k| horizontals.iter().filter(|h| overlaps(h.1, h.2, min_x(k), max_r(k))).map(|h| h.0).collect()).collect();
    let edges = |k: &[Blk], own: &[f64]| -> Option<(f64, f64)> {
        let ys: Vec<f64> = boxes_in(k).iter().map(|x| x.baseline()).collect();
        let (lo, hi) = (py::min_of(ys.iter().copied()), py::max_of(ys.iter().copied()));
        let over = own.iter().copied().filter(|&y| y > hi).fold(f64::INFINITY, f64::min);
        let under = own.iter().copied().filter(|&y| y < lo).fold(f64::NEG_INFINITY, f64::max);
        (over.is_finite() && under.is_finite() && !own.iter().any(|&y| lo <= y && y <= hi)).then_some((under, over))
    };
    let all: Option<Vec<(f64, f64)>> = columns.iter().zip(&own).map(|(k, o)| edges(k, o)).collect();
    let Some(e) = all else { return false };
    let (under, over) = e[0];
    if !e.iter().all(|x| (x.0 - under).abs() <= tol && (x.1 - over).abs() <= tol) {
        return false;
    }
    let apart = over - under + tol;
    own[0].iter().any(|&y| (over + tol < y && y <= over + apart || under - apart <= y && y < under - tol)
        && own.iter().all(|o| o.iter().any(|&z| (z - y).abs() <= tol)))
}

/// The cell the rules draw around the block over several rows of a table, as (bottom, top, left, right), or None: the
/// nearest rule over its first line and under its last that reach under its middle, which each go on beside it at the
/// same height - row borders of the table, broken where the cell is - with a rule beside it between them, and none
/// across it: the rows beside it are drawn, and its column has no rule between them. The block stands within the cell:
/// a line of a paragraph under the underline of »2011« in one formula's box and over the same underline in the next has
/// no cell there. And what stands within the cell is one column: its text, the bullets apart, stands over one piece of
/// width - the line through the title »indeks, 2025 = 100« between the two halves of a table drew no cell around the
/// years and two columns of numbers.
pub fn drawn_cell(b: &Blk, blocks: &[Blk], horizontals: &[Rule]) -> Option<(f64, f64, f64, f64)> {
    if !b.has_boxes() || b.r().frame.is_some() {
        return None;
    }
    let bs = b.r().boxes.clone();
    let mid = (b.x() + b.rt()) / 2.0;
    let tol = EDGE_NOISE * py::max_of(bs.iter().map(|x| x.lh()));
    let hi_base = py::max_of(bs.iter().map(|x| x.baseline()));
    let lo_base = py::min_of(bs.iter().map(|x| x.baseline()));
    let over: Vec<Rule> = horizontals.iter().filter(|r| r.1 <= mid && mid <= r.2 && r.0 > hi_base).copied().collect();
    let under: Vec<Rule> = horizontals.iter().filter(|r| r.1 <= mid && mid <= r.2 && r.0 < lo_base).copied().collect();
    if over.is_empty() || under.is_empty() {
        return None;
    }
    let o = py::min_by_key(over.iter().copied(), |r| *r).unwrap();
    let u = py::max_by_key(under.iter().copied(), |r| *r).unwrap();
    let (mut left, mut right) = (py::max(o.1, u.1), py::min(o.2, u.2));
    if b.x() < left - tol || b.rt() > right + tol {
        return None;
    }
    let between: Vec<Rule> = horizontals.iter().filter(|r| u.0 + tol < r.0 && r.0 < o.0 - tol).copied().collect();
    // what stands within the cell is one column: its text stands over one piece of width, bullets apart
    let one = |l: f64, r: f64| {
        let inside: Vec<&Blk> = blocks.iter().filter(|c| {
            c.has_boxes() && c.r().frame.is_none() && l - tol <= c.x() && c.rt() <= r + tol
                && c.r().boxes.iter().all(|x| u.0 < x.baseline() && x.baseline() < o.0)
        }).collect();
        let text: Vec<&&Blk> = inside.iter().filter(|c| {
            !c.r().boxes.iter().all(|x| x.r().words.iter().all(|w| {
                let w = w.r();
                is_bullet(&w) || yes(w.raw.as_ref().unwrap().r().drawn)
            }))
        }).collect();
        !text.is_empty() && py::max_of(text.iter().map(|c| c.x())) < py::min_of(text.iter().map(|c| c.rt()))
    };
    let beside = |y: f64| horizontals.iter().any(|r| (r.0 - y).abs() <= tol && (r.2 <= left || r.1 >= right));
    if beside(o.0) && beside(u.0) && between.iter().any(|r| r.2 <= left || r.1 >= right) {
        return if one(left, right) { Some((u.0, o.0, left, right)) } else { None };
    }
    // the cell's rules go on through the table, and the rules between the rows beside it reach from the table's edge to
    // the cell: »Conditions de performance« beside five rows, whose rules end at its column, under the rule under the
    // head and over the rule over »Total«. One such rule is no evidence: the rule under »Non-energy commodity prices
    // (EUR)« in the head of the next table drew a cell from the years of the table over it down into that head, and
    // took its note »Sources: …« into it the rows agree: two rules or more, which all end where the cell begins (or
    // begin where it ends)
    let near = py::max_of(bs.iter().map(|x| x.lh())) / 10.0;     // two rule ends nearer than this meet (grid_cells)
    let lefts: Vec<Rule> = between.iter().filter(|r| (r.1 - left).abs() <= near && r.2 <= b.x() + tol).copied().collect();
    let rights: Vec<Rule> = between.iter().filter(|r| (r.2 - right).abs() <= near && r.1 >= b.rt() - tol).copied().collect();
    let agree = |rs: &[Rule], i: usize| {
        let v = |r: &Rule| if i == 1 { r.1 } else { r.2 };
        rs.len() > 1 && py::max_of(rs.iter().map(v)) - py::min_of(rs.iter().map(v)) <= near
    };
    let rs: Vec<Rule>;
    if agree(&lefts, 2) {
        left = py::max_of(lefts.iter().map(|r| r.2));
        rs = lefts;
    } else if agree(&rights, 1) {
        right = py::min_of(rights.iter().map(|r| r.1));
        rs = rights;
    } else {
        return None;
    }
    // and the rows beside it begin right under the rule over it, which is the table's: the head of a table whose first
    // column's cell has no rule over it took the rule under the table over it, and with it its note »(a)« and the
    // heading between them
    let y = py::max_of(rs.iter().map(|r| r.0));
    let tops: Vec<f64> = blocks.iter().filter(|c| c.has_boxes() && (c.rt() <= left || c.x() >= right))
        .flat_map(|c| c.r().boxes.clone()).filter(|x| y < x.baseline() && x.baseline() < o.0).map(|x| x.top()).collect();
    if tops.is_empty() || o.0 - py::max_of(tops) > py::max_of(bs.iter().map(|x| x.lh())) {
        return None;
    }
    if one(left, right) { Some((u.0, o.0, left, right)) } else { None }
}

/// Every block of the band stands within the cell drawn around a block of the bands (drawn_cell).
pub fn in_drawn(band: &[Blk], bands: &[Vec<Blk>], blocks: &[Blk], horizontals: &[Rule]) -> bool {
    for c in flat(bands) {
        if let Some(k) = drawn_cell(&c, blocks, horizontals) {
            if band.iter().all(|b| b.r().boxes.iter().all(|x| k.0 < x.baseline() && x.baseline() < k.1 && k.2 <= b.x() && b.rt() <= k.3)) {
                return true;
            }
        }
    }
    false
}

/// The band a stands in the columns of the band b (as »between« in band_groups has it). signs: a is a table's head -
/// the group's only band with gutters - and b the rows under it: a currency sign set apart beside its value is no
/// column of the rows, for the head names the value, sign and all; the sign stands in the column of the value after it,
/// or of the one before it where none follows (as signs_joined writes it). »2014 | 2013« over »Cash and cash
/// equivalents | $ | 158 | $ | 175«, whose gutter stood over the two around the second »$«, with »ASSETS« between, and
/// »2020« centred over »$« and »4,027« together, with »Deferred tax assets:« between. Between two rows of one table the
/// signs stand where they stand in both; and a head that is a band of a group with rows over it is no head of that
/// group's table: the head of the next table, joined to the balance over it, over »Cash flows from (used in):«.
pub fn in_columns_of(a: &[Blk], b: &[Blk], signs: bool) -> bool {
    let ka = columns_of(a, false);
    let kb = if signs { signed_columns(b) } else { columns_of(b, false) };
    let (ga, gb) = (gutters_of(&ka), gutters_of(&kb));
    shares(&ka, &kb) && ga.iter().any(|x| gb.iter().filter(|h| overlaps(x.0, x.1, h.0, h.1)).count() == 1)
        && !crosses(a, &gb) && !crosses(b, &ga)
        && kb.iter().any(|j| ka.iter().any(|k| overlaps(min_x(k), max_r(k), min_x(j), max_r(j))))
}

/// The columns of the band, a currency sign set apart beside its value in the column of the value after it, or of the
/// one before it where none follows (in_columns_of).
pub fn signed_columns(b: &[Blk]) -> Vec<Vec<Blk>> {
    let mut kb: Vec<Vec<Blk>> = vec![];
    let mut sign: Vec<Blk> = vec![];
    for k in columns_of(b, false) {
        if k.iter().all(|c| crate::tables::currency(&crate::tables::cell_text(c))) {
            sign.extend(k);
        } else {
            let mut k = k;
            k.splice(0..0, sign.drain(..));
            kb.push(k);
        }
    }
    if !sign.is_empty() {
        match kb.last_mut() {
            Some(last) => last.extend(sign.drain(..)),
            None => kb.push(sign),
        }
    }
    kb
}

/// A group of consecutive bands that share a gutter (band_groups): its bands, their gutters, the last band's
/// columns, and whether its first band is a head that joined the band under it on a rule under it alone
/// (head_rules), not as a title over it.
#[derive(Clone, Debug)]
pub struct Group {
    pub bands: Vec<Vec<Blk>>,
    pub gutters: Vec<G2>,
    pub cols: Vec<Vec<Blk>>,
    pub ruled: bool,
}

// a row that stands in the table's columns, also where the row over it does not reach: each of its gutters is one of
// the table's - one only: a gutter over two of them is a cell across a column, »2025« over three of the columns of note
// 3.3 - with the cell to its left in one of the table's columns left of that gutter and the cell to its right in one
// right of it (as shares), and none of its cells stands across one: the second part of a row under the drawn rule
// between its parts, »Non opérés : Johan Sverdrup … | Non opéré : Snøhvit«, under »Norvège | Opérés : Skirne …«, which
// has nothing in the last column. A list under a line whose gutter is wider than its items is not in its columns: »• |
// Bilag 1: …« under »Bilag | 15. marts 2022«. The row stands right under a row of the table: under a line without
// gutters, a heading or an introduction, the columns that match the table's above are another table's - »Bank account
// name: | Yes Logic Pty Ltd« under »Please transfer amount to:« under the invoice's »Total | USD $950.00«, and the head
// »2025 | 2024« of note 12 under its heading, below the table of note 11. And it goes on in a column of that row: a
// label of the ring chart beside a bar chart, »Europe | 9 111«, stands under nothing of the bars' row »1 005 | 1 026 |
// 1 077«
pub fn in_table(band: &[Blk], g: &Group, gg: &[G2], kb: &[Vec<Blk>]) -> bool {
    let above = g.bands.last().unwrap();
    if gut(above).is_empty() || !band.iter().any(|b| above.iter().any(|c| overlaps(b.x(), b.rt(), c.x(), c.rt()))) {
        return false;
    }
    // and the gutter after the head's first column, where the head has a cell there on a line of its own and none of
    // its bands has a gutter that far left: »Model« in the first column, centred in height on the head's two lines,
    // »BLEU  Training Cost (FLOPs)« and »EN-DE  EN-FR  EN-DE  EN-FR« over the other columns only, and »ByteNet
    // [18]  23.75« under them
    let first = py::min_of(g.gutters.iter().map(|t| t.0));
    let mut t: Vec<G2> = g.gutters.clone();
    t.extend(gut(&flat(&g.bands)).into_iter().filter(|h| h.1 <= first));
    t.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    let slot = |k: &[Blk]| {
        let m = (min_x(k) + max_r(k)) / 2.0;
        t.iter().filter(|&&(lo, hi)| (lo + hi) / 2.0 < m).count()
    };
    let hits: Vec<Vec<usize>> = gg.iter().map(|x| (0..t.len()).filter(|&i| overlaps(t[i].0, t[i].1, x.0, x.1)).collect()).collect();
    hits.iter().enumerate().all(|(j, h)| h.len() == 1 && slot(&kb[j]) <= h[0] && h[0] < slot(&kb[j + 1])) && !crosses(band, &g.gutters)
}

// where the head is the group's only band with gutters, it is measured against the table under it - the first band with
// gutters from band k on, through headings, and the bands with gutters that go on sharing a gutter with the one
// before - not against its first row alone: a row has no gutter where it leaves a column empty. The head stands in the
// table's columns where each of its gutters is one of the table's (merge), and the rows agree: it stands in the columns
// (in_columns_of) of every row of the table with a gutter under one of its own, and there is one - »Investment Trust
// Funds | County of San Diego … Trust Fund« over the two columns of amounts, whose first row, »Contributions to
// investments | $ | 5,729,257«, leaves the second empty. The page's running head »298 | Accountancy«, its one gap over
// a list's gutter and most of its text, stands in the columns of the list's wide items, but not of its first, which
// ends before the middle of the gap. And the first row leaves the head's column empty, but does not stand against it:
// no cell of the one stands across a gutter of the other - the two paragraphs side by side over the table of actuarial
// assumptions, the right one across the gap between its head's »2025« and »2024«, and the last item of a panel's list,
// »● | neutraliser les absences …«, over the next panel's heads, »Nos engagements monde« across the gap after the
// bullet
pub fn heads_table(k: usize, b_: &[Vec<Blk>], g: &Group, head: &[Blk]) -> bool {
    if g.bands.iter().filter(|bd| !gut(bd).is_empty()).count() != 1 {
        return false;
    }
    let (mut rows, mut t): (Vec<&Vec<Blk>>, Vec<G2>) = (vec![], vec![]);
    for bd in &b_[k..] {
        if gut(bd).is_empty() {
            continue;
        }
        if let Some(last) = rows.last() {
            if !shares(&columns_of(last, false), &columns_of(bd, false)) {
                break;
            }
        }
        rows.push(bd);
        t = merge(&t, &gut(bd));
    }
    let gh = gut(head);
    let under_it: Vec<&&Vec<Blk>> = rows.iter().filter(|bd| gh.iter().any(|x| gut(bd).iter().any(|y| overlaps(x.0, x.1, y.0, y.1)))).collect();
    !under_it.is_empty() && gh.iter().all(|x| t.iter().filter(|y| overlaps(x.0, x.1, y.0, y.1)).count() == 1)
        && under_it.iter().all(|bd| in_columns_of(head, bd, true))
        && !crosses(head, &gut(rows[0])) && !crosses(rows[0], &gh)
}

/// centred over a row of values, inside its edges
pub fn title_over(bd: &[Vec<Blk>], band: &[Blk]) -> bool {
    let lh = max_lh(band);
    let values = bd[0].iter().filter(|c| c.r().boxes.iter().all(|x| x.r().words.iter().all(|w| numeric(&w.r())))).count();
    let all = flat(bd);
    centred(band, bd) && min_x(band) > min_x(&all) + lh && max_r(band) < max_r(&all) - lh
        && values >= 2 && 2 * values >= bd[0].len()
        && boxes_in(&bd[0]).iter().any(|x| x.r().words.iter().any(|w| w.r().text.chars().any(unicode::isdigit)))
}

// a heading in the table's own style apart, at the left edge of the rows' first column, may reach past that column's
// text through the gutter, up to the second cell's edge in the head and in the rows, within a glyph height: »Foundation
// Courses« in bold between »Code | Title | Credits« and »BIOL 1460 | Exercise and Health | 3«, reaching under the »T«
// of »Title«. One that reaches over the second cell's text is a heading over the rows, as between two lists
// (»Pollution« over »4 | Water pollution«), and a sentence over a table with a wide first column reaches past the
// second cell of the line over it (»Le tableau suivant présente …« under »2.6.2 | Ventes de produits pétroliers«). And
// a heading over rows drawn in a frame whose vertical rules begin under it stands outside it: »Bevilling uden fast
// timetal:« over its framed table, under the frame of the one before
pub fn first_heading(bd: &[Vec<Blk>], band: &[Blk], head: &[Blk], verticals: &[Rule]) -> bool {
    let row = py::sorted_by_key(bd[0].iter().cloned(), |c| c.x());
    let over = py::sorted_by_key(head.iter().cloned(), |c| c.x());
    if band.len() != 1 || band[0].r().boxes.len() != 1 || row.len() < 2 || over.len() < 2 {
        return false;
    }
    let b = &band[0];
    let bx = b.r().boxes[0].clone();
    let lh = bx.lh();
    let top = py::max_of(boxes_in(&row).iter().map(|x| x.top()));
    let framed = verticals.iter().any(|&(x, y0, y1)| {
        y0 <= top && top <= y1 && y1 < bx.baseline() && row[0].x() - lh <= x && x <= max_r(&row) + lh
    });
    let theirs: HashSet<(Option<i64>, u8)> = boxes_in(&row).iter().map(|x| style_key(&x.r())).collect();
    (b.x() - row[0].x()).abs() <= lh && b.rt() <= py::min(row[1].x(), over[1].x()) + lh && !framed
        && !b.r().boxes.iter().any(|x| theirs.contains(&style_key(&x.r())))
}

/// A line between two rows of the table, under a rule drawn across the table right over it, is the heading of the rows
/// under it however far it reaches, as a rule right under a table's head draws the head as the table's (lone_head):
/// »Our reimplementation (without NSP loss):« in italics, under the rule after the rows of the first group and over the
/// rows of its own in the same five columns, began a table of its own, without the head. The rule runs from the table's
/// left edge to its right between the band over the line and the line (rule_across).
///
/// The rows it heads stand right under it, in the table's columns (shares, as each row of the table), and in the
/// columns of the row over it, as many as it has, a currency sign in the column of its value (in_columns_of,
/// signed_columns): the rows on both sides of a heading in a table are rows of one table. »Cash from operating
/// activities - continuing operations« stands between two tables, »Total | $2,219 | $1,358« over it and »($ in
/// millions, except percentages) | % Change« under it; a paragraph under a table's closing rule has its next line under
/// it (»There were no loans to Directors …«); the note under a table has the next heading under it, »3.6 | Karakterer i
/// grundskolen«, whose title stands over the table's first gutter and second column, or a label and its paragraph,
/// »Segment Overview | This reportable business segment …«. A line that begins with a note's mark is a note to the
/// table over it (heads::note), whatever stands under it: »(a) Cet indicateur n'inclut pas les actifs intégrés GNL …«
/// over the head of the next table, »Autres indicateurs | 2025 | 2024 | …«. And rows drawn in a frame whose vertical
/// rules begin under it stand under a heading outside the frame, as in first_heading: »Bevilling med fast ugentligt
/// timetal der svarer til fuld sædvanlig arbejdstid:« between two framed tables.
///
/// It begins in the table's first column, as a heading in the first column (first_heading), and is set in a style that
/// none of the rows around it is set in - the row over it and the one or two rows under it: a sentence in the rows' own
/// style is no heading of theirs, also under a table's closing rule over the head of the next table (»Les principales
/// hypothèses retenues …« under »Total | 585 | 556 | 291«). Nor is a sentence set as the running text around the
/// tables - text, the style most letters of the region's paragraphs are set in, each a block of two lines or more alone
/// in its band: »The following table illustrates the components of our effective tax rate:« in 10 pt, like the
/// paragraphs under it, between the closing rule of one table in 9 pt and the head of the next, »Deferred tax assets
/// and liabilities are comprised of the following:« in 9 pt, like »A reconciliation of the U.S. federal statutory rate
/// …« over the table above it.
///
/// And it stands at the table's row spacing: at most WIDE times as far from the row over it as that row stands from the
/// band over it, and from the row under it as that row stands from the row under it, where one stands there - the
/// heading under the frame drawn around a table of bullets stands far under its last bullet (»الرعاية الوقائية
/// الروتينية«).
#[allow(clippy::too_many_arguments)]
pub fn ruled_heading(b_: &[Vec<Blk>], n: usize, band: &[Blk], g: &Group, gg: &[G2], text: Option<&StyleOf>, verticals: &[Rule], horizontals: &[Rule], by_y: &[Rule]) -> bool {
    if !(gg.is_empty() && !g.gutters.is_empty() && band.len() == 1 && band[0].r().boxes.len() == 1 && n + 1 < b_.len()) {
        return false;
    }
    if text.is_some_and(|t| most_letters(band).as_ref() == Some(t)) || crate::heads::note(&band[0].r().boxes[0].r().text()) {
        return false;
    }
    let (over, next) = (g.bands.last().unwrap(), &b_[n + 1]);
    let kn = columns_of(next, false);
    if gutters_of(&kn).is_empty() || !shares(&g.cols, &kn) || !in_columns_of(over, next, false)
        || signed_columns(over).len() != signed_columns(next).len() {
        return false;
    }
    let b = &band[0];
    let bx = b.r().boxes[0].clone();
    let lh = bx.lh();
    // the rows under it drawn in a frame whose vertical rules begin under it (first_heading)
    let top = py::max_of(boxes_in(next).iter().map(|x| x.top()));
    if verticals.iter().any(|&(x, y0, y1)| y0 <= top && top <= y1 && y1 < bx.baseline() && min_x(next) - lh <= x && x <= max_r(next) + lh) {
        return false;
    }
    let row = py::sorted_by_key(next.iter().cloned(), |c| c.x());
    let after: Option<&Vec<Blk>> = b_.get(n + 2).filter(|bd| !gut(bd).is_empty());
    let mut rows: Vec<Blk> = over.iter().chain(next.iter()).cloned().collect();
    rows.extend(after.into_iter().flatten().cloned());
    let theirs: HashSet<(Option<i64>, u8)> = boxes_in(&rows).iter().map(|x| style_key(&x.r())).collect();
    if (b.x() - row[0].x()).abs() > lh || b.r().boxes.iter().any(|x| theirs.contains(&style_key(&x.r()))) {
        return false;
    }
    let Some(above) = g.bands.len().checked_sub(2).map(|k| &g.bands[k]) else { return false };
    if distance(over, band) > WIDE * distance(above, over) || after.is_some_and(|a| distance(band, next) > WIDE * distance(next, a)) {
        return false;
    }
    let both: Vec<Blk> = over.iter().chain(next.iter()).cloned().collect();
    let (x0, x1) = (min_x(&both), max_r(&both));
    let low = py::min_of(over.iter().map(|c| c.bottom()));
    horizontals.iter().any(|r| bx.top() < r.0 && r.0 < low && rule_across(r.0, x0, x1, lh, by_y).is_some())
}

/// The styles the letters of the blocks are set in (face, size, looks, colour), each with its count of letters.
pub fn letters(d: &[Blk]) -> crate::records::Styles {
    let mut out = crate::records::Styles::default();
    for w in boxes_in(d).iter().flat_map(|x| x.r().words.clone()) {
        for (k, n) in w.r().raw.as_ref().and_then(|r| r.r().styles.clone()).unwrap_or_default() {
            *out.entry(k).or_default() += n;
        }
    }
    out
}

/// The style most of the blocks' letters are set in (letters).
pub fn most_letters(d: &[Blk]) -> Option<StyleOf> {
    py::max_by_key(letters(d).into_iter(), |(_, n)| *n).map(|(most, _)| most)
}

/// The places in stream of the band's blocks that count (in_stream).
pub fn band_written(bd: &[Blk]) -> Vec<usize> {
    bd.iter().flat_map(|b| in_stream(b)).map(|c| c.soi().unwrap()).collect()
}

pub fn written_after(head: &[Blk], under: &[Vec<Blk>]) -> bool {
    let (s, t) = (band_written(head), band_written(&under[0]));
    !s.is_empty() && !t.is_empty() && s.iter().min() > t.iter().max()
}

// and a head that is the group's only band with gutters is no table with one row either where stream writes it first:
// where it heads the table under the lines between them - two rows or more, each cell of the head over the text of a
// column of its own of theirs - and each of those lines is a heading of the rows, set apart from the first row in its
// style, it stands in that table whatever its size and wherever it reaches: »Actif« in 12 pt and »Actifs non courants«
// in bold between »Au 31 décembre (en millions de dollars) | 2025 | 2024 | 2023« and the assets, whose notes have no
// head, »Our reimplementation (with NSP loss):« across the columns under »Model | SQuAD 1.1/2.0 | MNLI-m | SST-2 |
// RACE«, whose second head reaches into the third column. The page draws the head as the table's: a rule right under it
// reaches across the table's columns - where it does not, two paragraphs side by side are no head over the table under
// the heading after them, nor the years of a panel of figures over the next panel. And the head and the lines stand at
// the table's row spacing, each at most WIDE times as far from the next as the rows stand apart: the page's running
// head »Konzernabschluss | Anhang« stands far over the title of the table under it. A sentence in the rows' own style
// is no heading of theirs: »Er handlen omfattet … | Ja | Nej« over »Der er udfærdiget et selvstændigt dokument herom …«
// and »7. Energimærkning«; and the page's head »Ejendommen: … | Dato: …« has its date over nothing of the buyers under
// »Køber«. The rule under the head may be broken at the table's gutters, and where it is broken at the same places as
// the rules under two of the rows or more, the page draws the table's columns - also those the rows leave empty - and
// the head stands in them, each cell in a column of its own and every cell of the rows within one, at whatever
// distance: »Indicator | Unit | Baseline value (2018) | 2022 | … | SASB index« over »Biodiversity and ecosystems« in
// bold and the rows under it, which have no value under »Baseline value (2018)« and »SASB index«, and »6.8« stood under
// »Baseline value« in the head's tab line over them
#[allow(clippy::too_many_arguments)]
pub fn lone_head(b_: &[Vec<Blk>], n: usize, band: &[Blk], g: Option<&Group>, gg: &[G2], head: Option<&Vec<Blk>>, horizontals: &[Rule], by_y: &[Rule]) -> bool {
    let (Some(g), Some(head)) = (g, head) else { return false };
    if !(gg.is_empty() && !g.gutters.is_empty() && band.len() == 1 && band[0].r().boxes.len() == 1
        && g.bands.iter().filter(|bd| !gut(bd).is_empty()).count() == 1) {
        return false;
    }
    let (mut lines, mut rows, mut k): (Vec<Vec<Blk>>, Vec<Vec<Blk>>, usize) = (vec![band.to_vec()], vec![], n + 1);
    while k < b_.len() && gut(&b_[k]).is_empty() && b_[k].len() == 1 && b_[k][0].r().boxes.len() == 1 {
        lines.push(b_[k].clone());
        k += 1;
    }
    while k < b_.len() && !gut(&b_[k]).is_empty() && (rows.is_empty() || shares(&columns_of(rows.last().unwrap(), false), &columns_of(&b_[k], false))) {
        rows.push(b_[k].clone());
        k += 1;
    }
    if rows.len() < 2 {
        return false;
    }
    let all_rows = flat(&rows);
    let (x0, x1) = (min_x(&all_rows), max_r(&all_rows));
    let lh = max_lh(head);
    let low = py::min_of(boxes_in(head).iter().map(|x| x.baseline()));
    let top = py::max_of(boxes_in(&lines[0]).iter().map(|x| x.top()));
    let mut ys: Vec<f64> = vec![];
    for r in horizontals {
        if top < r.0 && r.0 < low && !ys.contains(&r.0) {
            ys.push(r.0);
        }
    }
    let ruled: Vec<Vec<G2>> = ys.iter().filter_map(|&y| rule_across(y, x0, x1, lh, by_y)).collect();
    if ruled.is_empty() {
        return false;
    }
    let first: HashSet<(Option<i64>, u8)> = boxes_in(&rows[0]).iter().map(|x| style_key(&x.r())).collect();
    if lines.iter().any(|bd| boxes_in(bd).iter().any(|x| first.contains(&style_key(&x.r())))) {
        return false;
    }
    let breaks = ruled.iter().find(|b| !b.is_empty()).cloned();
    let bottom = py::min_of(boxes_in(rows.last().unwrap()).iter().map(|x| x.baseline())) - lh;
    let same = |p: &[G2], q: &[G2]| p.len() == q.len() && p.iter().zip(q).all(|(&(a, e), &(c, d))| (a - c).abs() <= lh / 2.0 && (e - d).abs() <= lh / 2.0);
    if let Some(breaks) = breaks {
        let mut set: Vec<f64> = vec![];
        for r in horizontals {
            if bottom < r.0 && r.0 < top && !set.contains(&r.0) {
                set.push(r.0);
            }
        }
        if set.iter().filter(|&&y| same(&rule_across(y, x0, x1, lh, by_y).unwrap_or_default(), &breaks)).count() >= 2 {
            let mut edges = vec![f64::NEG_INFINITY];
            for b in &breaks {
                edges.push(b.0);
                edges.push(b.1);
            }
            edges.push(f64::INFINITY);
            let drawn: Vec<G2> = edges.chunks(2).map(|c| (c[0], c[1])).collect();
            let column = |c: &Blk| (0..drawn.len()).find(|&k| drawn[k].0 - lh / 2.0 <= c.x() && c.rt() <= drawn[k].1 + lh / 2.0);
            let over: Vec<Option<usize>> = head.iter().map(column).collect();
            let distinct: HashSet<Option<usize>> = over.iter().copied().collect();
            if !over.contains(&None) && distinct.len() == over.len() && rows.iter().all(|bd| bd.iter().all(|d| column(d).is_some())) {
                return true;
            }
        }
    }
    let mut seq: Vec<Vec<Blk>> = vec![head.clone()];
    seq.extend(lines.iter().cloned());
    let mut nxt: Vec<Vec<Blk>> = lines.clone();
    nxt.push(rows[0].clone());
    let steps: Vec<f64> = seq.iter().zip(&nxt).map(|(a, b)| distance(a, b)).collect();
    if py::max_of(steps) > WIDE * py::max_of(rows.windows(2).map(|w| distance(&w[0], &w[1]))) {
        return false;
    }
    let mut t: Vec<G2> = vec![];
    for bd in &rows {
        t = merge(&t, &gut(bd));
    }
    let slot = |m: f64| t.iter().filter(|&&(lo, hi)| (lo + hi) / 2.0 < m).count();
    // per column of the rows, the box around its text
    let mut text: HashMap<usize, (f64, f64)> = HashMap::default();
    for bd in &rows {
        for d in bd {
            let s_ = slot((d.x() + d.rt()) / 2.0);
            let (a, e) = text.get(&s_).copied().unwrap_or((d.x(), d.rt()));
            text.insert(s_, (py::min(a, d.x()), py::max(e, d.rt())));
        }
    }
    let over: Vec<usize> = head.iter().map(|c| slot((c.x() + c.rt()) / 2.0)).collect();
    let distinct: HashSet<usize> = over.iter().copied().collect();
    distinct.len() == over.len() && over.iter().zip(head).all(|(s_, c)| {
        text.get(s_).is_some_and(|t| t.0 <= (c.x() + c.rt()) / 2.0 && (c.x() + c.rt()) / 2.0 <= t.1)
    })
}

// a line under a cell of the band above, that stream writes right after it at the line spacing in its own style
// (Block.shifted), is that cell's next line, whatever its size, and stands in the cell - »Chairman« in 8 pt under
// »Christian Kettel Thomsen« in 9 pt, beside »Per Callesen« and »Signe Krogstrup«, and the type of an IRO in italics
// under its name in bold, beside its description. Under that cell and within the row: the paragraph under »3. |
// ØKONOMISK ANSVARLIGHED« runs on far past the heading. And stream gives the cell's lines together and goes back up to
// the row for a cell after it: »Per Callesen« comes after »Chairman«, while the heading »II. RELATED WORK« under the
// last item of a list comes after all of it. A row of cells on the page's lines: turned text beside a line does not
// make it one - the label »Maintenance Gaz« slanted along a ring chart, level with »2026« under »~15 G$«, took »14-16
// G$« under it as the next line of »2026«
pub fn next_line(band: &[Blk], g: &Group) -> bool {
    let last = g.bands.last().unwrap();
    let under_cell = |b: &Blk| {
        let shifted = b.r().shifted.clone();
        let Some(c) = last.iter().find(|c| identical(shifted.as_ref(), Some(c))) else { return false };
        let s = b.soi();
        b.rt() <= max_r(last)
            && !last.iter().any(|d| !identical(Some(d), Some(c)) && overlaps(b.x(), b.rt(), d.x(), d.rt()))
            && last.iter().any(|d| d.has_boxes() && d.soi() > s)
    };
    let upright: Vec<Blk> = last.iter().filter(|c| !turned(&c.r())).cloned().collect();
    !gut(&upright).is_empty() && band.iter().all(under_cell)
}

/// stream writes the band in the first of the rows, with the band over it
pub fn in_first_row(rows: &[Rw], band: &[Blk]) -> bool {
    let first: HashSet<u64> = rows[0].r().cells.iter().flat_map(|c| c.r().boxes.iter().map(|x| x.id()).collect::<Vec<_>>()).collect();
    boxes_in(band).iter().all(|x| first.contains(&x.id()))
}

// a band between two bands of a table, beside both - no cell of it over or under one of theirs - and centred in height
// between them (centred_between) stands in their table, where the two share a gutter: the cells centred in height on a
// head's two lines, »2015 | 2024« beside »2025 | 2026 | 2030« over them and »Objectifs | Réalisations | Objectifs«
// under them. The band under it is measured against the band over it. Only where the three are then rows of the table
// that stream crosses back over (passes), with the gutters of the rows under them as the table's - the table goes on
// under them, bands that are read as rows: »Compagnie | Secteurs d'activité et Sites industriels« centred beside two
// IROs is no row of theirs, whose columns it does not stand in, where no row of the table under them has its gutter.
// And it stands in the table's columns, each of its cells over a cell of those rows: the values of a chart in the right
// layout column, »4 896 | 4 130 | …«, stand level with nothing of the charts in the left one, whose rows stand beside
// them. And stream writes it in the first row it stands in, with the band over it: a cell over several rows stands in
// the first, and the chart's values came with the pie charts' labels under them
pub fn between_rows(b_: &[Vec<Blk>], n: usize, band: &[Blk], g: &Group, verticals: &[Rule], horizontals: &[Rule]) -> bool {
    if n + 1 >= b_.len() {
        return false;
    }
    let nxt = &b_[n + 1];
    let kn = columns_of(nxt, false);
    let last = g.bands.last().unwrap();
    let around: Vec<Blk> = last.iter().chain(nxt).cloned().collect();
    if !(!gutters_of(&kn).is_empty() && !band.iter().any(|b| around.iter().any(|c| overlaps(b.x(), b.rt(), c.x(), c.rt())))
        && shares(&g.cols, &kn) && centred_between(band, last, nxt)) {
        return false;
    }
    // the table under them: the bands with gutters that go on sharing
    let (mut body, mut k, mut last_one): (Vec<Vec<Blk>>, usize, Vec<Blk>) = (vec![], n + 2, nxt.clone());
    while k < b_.len() {
        if !gut(&b_[k]).is_empty() {
            if !shares(&columns_of(&last_one, false), &columns_of(&b_[k], false)) {
                break;
            }
            body.push(b_[k].clone());
            last_one = b_[k].clone();
        }
        k += 1;
    }
    let joined: Vec<Blk> = last.iter().chain(band).chain(nxt).cloned().collect();
    let all_body = flat(&body);
    if !(!body.is_empty() && band.iter().all(|b| all_body.iter().any(|c| overlaps(b.x(), b.rt(), c.x(), c.rt())))) {
        return false;
    }
    // the band is read as rows on its own
    let is_rows = |bd: &[Blk]| {
        let part = regions_of(bd, verticals, horizontals, false);
        !part.is_empty() && (part.iter().all(|d| d.is_row()) || part.len() == 1 && part[0].table().is_some_and(|t| t.r().passes))
    };
    let others: Vec<Vec<G2>> = body.iter().filter(|bd| is_rows(bd)).map(|bd| gut(bd)).collect();
    let found = passes(&joined, &columns_of(&joined, true), &others, &[]);
    found.len() > 1 && in_first_row(&found, band)
}

// a line between two runs of rows - a heading, a title, a sentence: bands without gutters, set apart from the rows over
// them - ends the table over it, where the table has rows under its head: the rows under the line go on in it only
// where they stand in its columns. Sharing a gutter is no evidence there: tables stacked on a page end at the same
// margin, and the rows under the heading »Résultats« stood in the columns of the table of capacities over it, »2025«
// under »Stockage et hydroélectricité«, a column of the capacities split in two and »Quote-part du résultat net ajusté
// des sociétés mises en équivalence« across four of them. Set apart: the first line stands more than HALFWAY farther
// below the table's last row than that row stands below the band over it, as a paragraph stands from the one before - a
// cell's next line stands at the line spacing, »的人數計算）« under »研發人員數目（以相當於全日制«, and so does the last box of a flow
// chart's column, »事後措置« under »面接指導«. Or the table's closing rule stands between: a rule drawn across the table, from
// its left edge to its right, between its last row and the line - no rule is drawn through a cell - and none across
// under the line before the next line: the source line »doi:10.1371/journal.pgen.1003594.t006« under the closing rule
// of table 6, 1.4 row spacings under its last row, with the paragraphs of two layout columns under it. A rule across
// under the line is the table's frame going on round the rows under a heading of its own, and the rule over the heading
// one of its inner rules: »Single models on test (as of July 25, 2019)« in table 6, the test rows under SQuAD 2.0,
// »Specific activity (U/mg)« between the rules of tables 2-4. A line between: it begins at the table's left edge,
// within a glyph height, as a heading or an introduction over the table under it does, or it stands centred over the
// rows under it, as a title does - »LIA-Arrays« over its matrix, under the matrices of »BV« and »LIA« side by side. A
// line inside one of the panels side by side that the group reaches over is the panel's, »What is included in:« in the
// middle one of three. Nor does a line end the table where a vertical rule between two of its columns goes from its last
// row down through the line and the row under it: »Per share data—assuming dilution:« under a thick rule. And a heading, a title or a sentence has words: a line of numbers is a value, »60%« on the axis
// of a chart between the values of its two curves
pub fn after_line(b_: &[Vec<Blk>], n: usize, band: &[Blk], g: &Group, verticals: &[Rule], horizontals: &[Rule]) -> bool {
    let gb = &g.bands;
    let mut k = gb.len();
    while k > 0 && gut(&gb[k - 1]).is_empty() {
        k -= 1;
    }
    if k == gb.len() || k < 2 || gb[..k].iter().filter(|bd| !gut(bd).is_empty()).count() < 2 {
        return false;
    }
    let (last, line) = (&gb[k - 1], &gb[k]);
    if !has_alpha(line) {
        return false;
    }
    let through = |bd: &[Blk]| rules_in(bd, &g.gutters, verticals);
    if through(last).iter().any(|x| through(line).contains(x) && through(band).contains(x)) {
        return false;
    }
    // a row of names over a row of numbers is no table's last row but the head of the rows under the line, and the rule
    // under it is the head's: »December 31, 2012 | US $ notional | Exchange rate | …« over »Debt Derivatives accounted
    // for as cash flow hedges:« over »As assets | $ 1,600 | 1.0252 | …«
    let beside_first = |bd: &[Blk]| -> Vec<String> {
        let x = min_x(bd);
        bd.iter().filter(|b| b.x() > x).flat_map(|b| b.r().boxes.iter().map(|x| x.r().text()).collect::<Vec<_>>()).collect()
    };
    let (names, numbers) = (beside_first(last), beside_first(band));
    if names.len() >= 2 && names.iter().all(|t| t.chars().any(unicode::isalpha) && !t.chars().any(unicode::isdigit))
        && numbers.len() >= 2 && numbers.iter().all(|t| !t.chars().any(unicode::isalpha)) && numbers.iter().any(|t| t.chars().any(unicode::isdigit)) {
        return false;
    }
    let step = distance(&gb[k - 2], last);
    let ruled: Vec<Blk> = gb[..k].iter().filter(|bd| !gut(bd).is_empty()).flat_map(|bd| bd.iter().cloned()).collect();
    let left = min_x(&ruled);
    if !line.iter().any(|b| b.has_boxes()) || !band.iter().any(|b| b.has_boxes()) {
        return false;
    }
    // the table under the line: its bands with gutters, up to the next band without
    let mut table: Vec<Vec<Blk>> = vec![];
    for bd in &b_[n..] {
        if gut(bd).is_empty() {
            break;
        }
        table.push(bd.clone());
    }
    if (min_x(line) - left).abs() > max_lh(line) && !(line.len() == 1 && centred(line, &table)) {
        return false;
    }
    // rows that reach farther left than all of it, a column of their own before its first, are its body, and it is
    // their head over the values: »Indvandrere | Efterkommere | Dansk oprindelse« over »16-64 år | 74 | 71 | …« under
    // the unit »pct.«
    if min_x(band) < left - max_lh(band) {
        return false;
    }
    let (right, lh) = (max_r(&ruled), max_lh(line));
    let across = |lo: f64, hi: f64| horizontals.iter().any(|&(y, x0, x1)| lo < y && y < hi && x0 <= left + lh && x1 >= right - lh);
    let nxt = b_[n..].iter().find(|bd| gut(bd).is_empty());
    let closed = across(py::max_of(line.iter().map(|b| b.top())), py::min_of(last.iter().map(|b| b.bottom())))
        && !across(nxt.map(|bd| py::max_of(bd.iter().map(|b| b.top()))).unwrap_or(f64::NEG_INFINITY), py::min_of(line.iter().map(|b| b.bottom())));
    (distance(last, line) > HALFWAY * step || closed) && !in_its_columns(k, step, b_, n, g)
}

// the rows under the line - the bands with gutters from this one on that go on sharing a gutter with the one before, up
// to the next band without or set apart from the one before as the line is from the table (step, the table's row
// spacing): the paragraphs under table II after its rows »Ours«, »HazardAuditor-SFT« and »HazardAuditor« - stand in the
// table's columns: no cell across a gap that the rows over the line leave between their columns. A line in the table's
// first column, which ends within a glyph height of where that column's text ends, names the rows under it, and they
// may fill a column that the rows over it leave empty: »Nestlé Equatorial African Region Ltd | ° | Nairobi | 100% |
// 100%« under »Kenya«, the share held by Nestlé S.A. that the companies of Ghana over it do not have. A line that
// reaches past the first column - a sentence, a title - introduces what is under it, and the rows go on only without
// two cells in one column of the table as far apart as its columns stand: »(1 195) | 21« under »Valeur brute« under
// »Les variations des dépréciations sur les stocks sont les suivantes :«, »42 | 29« in the gap before »Total«. Two
// cells nearer each other than the narrowest of those gaps are a cell in pieces, a mark beside its text, »° | Baku«. A
// row may leave columns empty: the shares under »רווח (הפסד) לתקופה מיוחס ל:« leave the column of the notes empty. The
// rows over the line are the bands with gutters up to it at the table's row spacing, and the gaps between their columns
// are those they all leave free. The table's columns are those its gutters mark where its last row leaves them free:
// the gaps of a head over groups of columns narrow the table's gutters to slivers inside the columns of its rows, and
// to slivers of the gaps between them - »Current account« over »Total | Goods | …« over »Credit | Debit | Balance | …«
// over the numbers of the columns, where »1,378.1« and »2,507.1« under »12-month cumulated transactions« stood across
// them. A head over groups of columns is no row that leaves the gutters inside a group: its cells reach over them -
// over the heads of the columns, »Informations personnelles | Expérience | Position au sein du Conseil«, the line
// »Patrick Pouyanné« is the first cell of the rows. And the head's columns that those rows leave empty are the table's
// still: »% capital shareholdings by Nestlé S.A.« over nothing of the companies in Austria, and »<0.1%« under
// »Azerbaijan«. The rows of a table under a heading of its own stand in its columns: the year »2024« between the two
// halves of a table, the companies' columns over both
pub fn rows_under(step: f64, b_: &[Vec<Blk>], n: usize) -> Vec<Vec<Blk>> {
    let mut rows: Vec<Vec<Blk>> = vec![];
    for bd in &b_[n..] {
        if gut(bd).is_empty() || rows.last().is_some_and(|last| !shares(&columns_of(last, false), &columns_of(bd, false))
            || distance(last, bd) > HALFWAY * step) {
            break;
        }
        rows.push(bd.clone());
    }
    rows
}

pub fn in_its_columns(k: usize, step: f64, b_: &[Vec<Blk>], n: usize, g: &Group) -> bool {
    let mut above: Vec<Vec<Blk>> = vec![g.bands[k - 1].clone()];
    for bd in g.bands[..k - 1].iter().rev() {
        if gut(bd).is_empty() || distance(bd, &above[0]) > HALFWAY * step {
            break;
        }
        above.insert(0, bd.clone());
    }
    let mut free: Vec<G2> = vec![];
    for bd in &above {
        free = merge(&free, &gut(bd));
    }
    let mut free: Vec<G2> = free.into_iter().filter(|t| !above.iter().any(|bd| crosses(bd, &[*t]))).collect();
    free.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    let mut t: Vec<G2> = g.gutters.iter().copied().filter(|t| !crosses(above.last().unwrap(), &[*t])).collect();
    t.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    let slot = |c: &[Blk]| {
        let m = (min_x(c) + max_r(c)) / 2.0;
        t.iter().filter(|&&(lo, hi)| (lo + hi) / 2.0 < m).count()
    };
    let narrowest = if free.is_empty() { 0.0 } else { py::min_of(free.iter().map(|&(lo, hi)| hi - lo)) };
    let named = !free.is_empty() && max_r(&g.bands[k]) <= free[0].0 + max_lh(&g.bands[k]);
    for bd in rows_under(step, b_, n) {
        let kk = columns_of(&bd, false);
        if crosses(&bd, &free) {
            return false;
        }
        for w in kk.windows(2) {
            if !named && slot(&w[0]) == slot(&w[1]) && min_x(&w[1]) - max_r(&w[0]) >= narrowest {
                return false;
            }
        }
    }
    true
}

pub fn rules_in(band: &[Blk], gg: &[G2], verticals: &[Rule]) -> HashSet<F> {
    let mut baseline: Vec<f64> = boxes_in(band).iter().map(|x| x.baseline()).collect();
    if baseline.is_empty() {
        baseline = band.iter().map(|b| b.bottom()).collect();
    }
    let (lo, hi) = (py::min_of(baseline.iter().copied()), py::max_of(baseline.iter().copied()));
    verticals.iter().filter(|&&(x, y0, y1)| y0 <= lo && y1 >= hi && gg.iter().any(|&(a, b)| a <= x && x <= b))
        .map(|&(x, _, _)| F(py::round_to(x, 1))).collect()
}

pub fn stands_into(b: &Blk, bands: &[Vec<Blk>], row: usize) -> bool {
    let tol = if b.has_boxes() { py::max_of(b.r().boxes.iter().map(|x| x.lh())) } else { 0.0 };
    gut(&bands[row]).iter().any(|&(lo, hi)| overlaps(b.x() + tol, b.rt() - tol, lo, hi))
}

pub fn count_rows(d: &[Vec<Blk>]) -> usize {
    d.iter().filter(|bd| !gut(bd).is_empty()).count()
}

/// Two parts of a group with a line between them are two tables (trimmed_groups): the part under the line stands in
/// columns of its own - a cell of a row of each part stands across a gutter of the other's rows - and opens with a head
/// over them, a row with nothing in the first column of the part over it; and the line stands apart from both, farther
/// from each than their bands stand from each other: a paragraph between two tables.
pub fn tables_apart(a: &[Vec<Blk>], line: &[Vec<Blk>], b: &[Vec<Blk>]) -> bool {
    if line.is_empty() || a.len() < 2 || b.len() < 2 {
        return false;
    }
    let rows = |d: &[Vec<Blk>]| d.iter().filter(|bd| !gut(bd).is_empty()).cloned().collect::<Vec<_>>();
    let (ra, rb) = (rows(a), rows(b));
    let (ga, gb) = (merged_gutters(&ra), merged_gutters(&rb));
    let first = ga.iter().map(|g| g.0).fold(f64::INFINITY, f64::min);
    let spacing = |d: &[Vec<Blk>]| py::median((0..d.len() - 1).map(|i| distance(&d[i], &d[i + 1])));
    ra.iter().any(|bd| crosses(bd, &gb)) && rb.iter().any(|bd| crosses(bd, &ga))
        && rb.first().is_some_and(|r| min_x(r) >= first)
        && distance(&a[a.len() - 1], &line[0]) > spacing(a) && distance(&line[line.len() - 1], &b[0]) > spacing(b)
}

/// The part a of a table is read as it is with the part b also without it: each of its bands that stream writes as
/// several rows, seen by the gutters of the table's other rows (passes), is seen so by the rows of a alone. A head of
/// several levels, »Nominale waarde« over »Aangekocht | Verkocht« beside »Hedge-ineffectiviteit …«, over two rows, fell
/// into layout columns when the table under it, with the same columns, was taken away. Nor is it read in layout columns
/// on its own (in_columns), where stream writes its last column after the rest.
fn stands_alone(a: &[Vec<Blk>], b: &[Vec<Blk>], verticals: &[Rule], horizontals: &[Rule]) -> bool {
    if in_columns(a, verticals, horizontals, false).is_some() {
        return false;
    }
    let theirs: Vec<Vec<G2>> = b.iter().map(|bd| gut(bd)).filter(|g| !g.is_empty()).collect();
    (0..a.len()).filter(|&k| a[k].iter().all(|x| x.has_boxes() && x.r().frame.is_none())).all(|k| {
        let own: Vec<Vec<G2>> = (0..a.len()).filter(|&j| j != k).map(|j| gut(&a[j])).filter(|g| !g.is_empty()).collect();
        let all: Vec<Vec<G2>> = own.iter().chain(&theirs).cloned().collect();
        let columns = columns_of(&a[k], true);
        passes(&a[k], &columns, &all, horizontals).len() <= 1 || passes(&a[k], &columns, &own, horizontals).len() > 1
    })
}

/// The band i, a line with no gutter between two rows, opens a table of its own (trimmed_groups): the rows under it
/// begin with a head of their own - a row of texts and years, no amounts, over amounts in the same columns, where the
/// rows over the line hold amounts too - and there is more air over the line than the rows over it have between them. It
/// may stand nearer to them than to its head: »The provisions … consisted of the following:«, a sentence between two
/// tables with air on both sides. »Uden gitter:« over »Budget | Forbrug | Budget | Forbrug«, under a
/// table with the same heads, and »Anden tabel:« over »By | Indbyggere | Areal«, whose columns share gutters with those
/// of »Navn | Budget | Forbrug« by chance. A heading between the rows of one table has rows under it, not a head.
fn opens_table(bands: &[Vec<Blk>], i: usize) -> bool {
    if i < 2 || !gut(&bands[i]).is_empty() || gut(&bands[i - 1]).is_empty() {
        return false;
    }
    let Some(h) = (i + 1..bands.len()).find(|&k| !gut(&bands[k]).is_empty()) else { return false };
    let year = |x: &Bx| x.r().words.iter().all(|w| crate::tables::year(&w.r().text));
    // numbers, also in brackets, and the dash for none
    let amounts = |bd: &[Blk]| -> Vec<Bx> { boxes_in(bd).into_iter().filter(|x| !text_box(&x.r()) && !year(x)).collect() };
    let rows = |d: &[Vec<Blk>]| -> Vec<Vec<Blk>> { d.iter().filter(|bd| !gut(bd).is_empty()).cloned().collect() };
    let (over, under) = (rows(&bands[..i]), rows(&bands[h + 1..]));
    if over.len() < 2 || under.is_empty() || !amounts(&bands[h]).is_empty() || amounts(over.last().unwrap()).is_empty() {
        return false;
    }
    // the head's cells that stand over an amount: two at least, and all of them but the first
    let values: Vec<Bx> = under.iter().flat_map(|bd| amounts(bd)).collect();
    let cells = columns_of(&bands[h], false);
    let heading = cells.iter().filter(|c| values.iter().any(|v| overlaps(min_x(c), max_r(c), v.x(), v.rt()))).count();
    let first = !values.iter().any(|v| overlaps(min_x(&cells[0]), max_r(&cells[0]), v.x(), v.rt()));
    if heading < 2 || heading + (first as usize) < cells.len() {
        return false;
    }
    let apart = py::median((0..i - 1).map(|k| distance(&bands[k], &bands[k + 1])));
    let air = distance(&bands[i - 1], &bands[i]);
    air > (1.0 + EDGE_NOISE) * apart
}

pub fn merged_gutters(d: &[Vec<Blk>]) -> Vec<G2> {
    let mut out = vec![];
    for bd in d {
        out = merge(&out, &gut(bd));
    }
    out
}

pub fn rows_written(d: &[Vec<Blk>]) -> Vec<usize> {
    d.iter().filter(|bd| !gut(bd).is_empty()).flat_map(|bd| bd.iter().filter(|b| counted(&b.r())).flat_map(|b| boxes_in(&[b.clone()])).collect::<Vec<_>>())
        .map(|x| x.soi()).collect()
}

pub fn rows_apart(a: &[Vec<Blk>], b: &[Vec<Blk>]) -> bool {
    let (ra, rb) = (rows_written(a), rows_written(b));
    !ra.is_empty() && !rb.is_empty() && rb.iter().max() < ra.iter().min()
}

/// The vertical rule is the outer edge of a table with another table beside it: horizontal rules at its height end at it
/// from the one side, none goes on or begins at it to the other, and there others stand apart from it, and so does the
/// text: farther than a line is high (air: the text's distance from the rule on its left and on its right). The right
/// edge of a table's head in the left column of the page, beside the rules of a table in the right one, is no grid
/// between the two; the line between the two halves of a form, whose text begins right beside it, is.
fn outer_edge((x, y0, y1): Rule, horizontals: &[Rule], tol: f64, air: (f64, f64), lh: f64) -> bool {
    // the edges of a tick box, about as wide as a line is high, are no rules of a table
    let level: Vec<&Rule> = horizontals.iter().filter(|r| y0 - tol <= r.0 && r.0 <= y1 + tol && r.2 - r.1 > HALFWAY * lh).collect();
    let ends = |side: f64| level.iter().any(|r| (if side < 0.0 { r.2 } else { r.1 } - x).abs() <= tol);
    let apart = |side: f64| level.iter().any(|r| if side < 0.0 { r.2 < x - tol } else { r.1 > x + tol });
    !level.iter().any(|r| r.1 < x - tol && x + tol < r.2) && (ends(-1.0) && !ends(1.0) && apart(1.0) && air.1 > lh || ends(1.0) && !ends(-1.0) && apart(-1.0) && air.0 > lh)
}

/// The parts the bands are read in, one after the other - their columns, column by column - or None. For a part of a
/// group (part) the columns must also be seen: at least two of them stand in more than one of the bands, and no drawn
/// vertical rule stands between two of them at the bands' height. If only one column stands over several bands, stream
/// fits a table row with a cell over two blocks just as well (»Omsætningsmål:« over »Mål for nettoomsætning« by the
/// amounts), and on a tie the bands stand; a rule between them is a grid, and the columns are a table's cells.
///
/// The columns are all the group's columns, or the two sides of one of its gutters: a layout gutter with a chart's or a
/// table's columns on either side, which stream does not read one at a time. Two charts side by side, each under its
/// title: stream writes both titles, then the left chart's labels, then the right chart's. Over all their columns -
/// each bar of the left chart is one, and so is its legend - stream jumps back more often than over the bands, over the
/// two charts once. Layout columns trump table columns, and the gutter is a layout gutter where stream reads the two
/// sides one after the other - it goes back to the first side at most once, for the titles of both that it writes
/// first, or because it writes the right side first; a chart whose labels stream writes from one side of a gap between
/// two bars to the other and back, again and again, is no two layout columns, nor are parts above each other that
/// stream reads one at a time, each on both sides of the gutter (paragraphs_of): the panels of the page's first two
/// rows, »Des expertises reconnues« beside »Collaborateurs« and »Une innovation responsable« beside »Clients«, which
/// stream reads row by row, each row panel by panel - and where the bands hold together only across it: a band's part
/// on one side of the gutter falls apart into bands of its own, which only the other side chains - the left chart's
/// values over its bars stand at their own heights, and the axis of the right chart reaches over all of them. Such a
/// band is no row. Rows hold together on each side: the percentages of the KPI table, which stream writes after all the
/// texts, each stand at the height of their row, and the table stands.
///
/// A band that is a row across the gutter - its part on each side holds together, and stream goes from the one part
/// straight on to the other - is not cut by it. The group's first band over the columns, or its last band under them,
/// stands on its own before or after them: the tabs of the page's navigation over two layout columns, whose gap in the
/// middle is the layout columns' gutter, and the top row of boxes of a process, from »17(a): Impacts« to »SBTN Step 2«,
/// over the rows »17(b)« and »17(c)« beside the legend. Anywhere else, the gutter is no layout gutter: rows across it
/// are a table's - »Nr. | 22 | 23 | …«, »Standort | Volkswagen Werk Martin | …« and the rows under them, over the lists
/// of the next rows. Of the gutters that are, the one stream jumps back over fewest times, read with its rows across on
/// their own and its two sides one after the other: the gap between the labels and the values of a ring chart's legend,
/// »Deutschland | 20 %«, has the legend's rows across it, and the panels beside each other, each under its title, are
/// read over the gutter between them.
pub fn in_columns(bands: &[Vec<Blk>], verticals: &[Rule], horizontals: &[Rule], part: bool) -> Option<Vec<Vec<Blk>>> {
    let everything = flat(bands);
    // values stand in the rows of their lines
    // and a table's columns are one
    let (beside, k_) = on_their_lines(&columns_of(&everything, false), &everything);
    let back = inverted(&beside);
    let nr: HashMap<u64, usize> = bands.iter().enumerate().flat_map(|(i, bd)| bd.iter().map(move |b| (b.id(), i))).collect();
    let seen = |c: &[Vec<Blk>], d: &[Vec<Blk>], strict: bool| -> bool {
        if !(part || strict) {
            return true;
        }
        if c.iter().filter(|k| k.iter().map(|b| nr[&b.id()]).collect::<HashSet<_>>().len() > 1).count() < 2 {
            return false;
        }
        let all = flat(d);
        let (lo, hi) = (py::min_of(all.iter().map(|b| b.bottom())), py::max_of(all.iter().map(|b| b.top())));
        let lh = py::min_of(boxes_in(&all).iter().map(|x| x.lh()));
        !c.windows(2).any(|w| verticals.iter().any(|&(x, y0, y1)| max_r(&w[0]) <= x && x <= min_x(&w[1]) && overlaps(y0, y1, lo, hi)
            && !outer_edge((x, y0, y1), horizontals, 0.1 * lh, (x - max_r(&w[0]), min_x(&w[1]) - x), lh)))
    };
    if k_.len() > 1 && back < inverted(bands) {
        return if seen(&k_, bands, false) { Some(k_) } else { None };
    }
    // on a tie - stream jumps back as often against the columns as against the bands, once at least - the columns stand
    // where they are seen, stream writes each of them in one go, and the two sides do not stand row by row (in_turn,
    // row_by_row): a table and its caption in the right layout column, which stream writes before the paragraphs beside
    // them, jump back up once against the columns and once against the bands, and on that tie the bands stood - the
    // table between two paragraphs of the left column and its caption between »… quantizes only the residual:« and the
    // formula it introduces. Where stream never jumps back, it reads the bands in the columns' order, and a band keeps
    // its line whole: »3.6 | 按地區劃分的人口密度 (1)« over »Population density (1) by area«
    if k_.len() > 1 && 0 < back && back == inverted(bands) && in_turn(&k_) && !row_by_row(&k_, true)
        && seen(&k_, bands, true) {
        return Some(k_);
    }
    let order = py::sorted_by_key(everything.iter().filter(|b| counted(&b.r())).cloned(), |b| b.soi());
    let mut best: Option<Vec<Vec<Blk>>> = None;
    for i in 1..k_.len() {
        let left: HashSet<u64> = k_[..i].iter().flat_map(|k| k.iter().map(|b| b.id())).collect();
        let sides: Vec<(Vec<Blk>, Vec<Blk>)> = bands.iter().map(|bd| {
            (bd.iter().filter(|b| left.contains(&b.id())).cloned().collect(), bd.iter().filter(|b| !left.contains(&b.id())).cloned().collect())
        }).collect();
        // a row across the gutter
        let across = |n: usize| {
            let (l, r) = &sides[n];
            !l.is_empty() && !r.is_empty() && bands_of(l).len() == 1 && bands_of(r).len() == 1
                && order.windows(2).any(|w| nr[&w[0].id()] == n && nr[&w[1].id()] == n && left.contains(&w[0].id()) != left.contains(&w[1].id()))
        };
        let a = if across(0) { 1 } else { 0 };
        let z = if bands.len() - 1 > a && across(bands.len() - 1) { bands.len() - 1 } else { bands.len() };
        if (a..z).any(across) {
            continue;
        }
        if !sides[a..z].iter().any(|(l, r)| !l.is_empty() && !r.is_empty() && (bands_of(l).len() > 1 || bands_of(r).len() > 1)) {
            continue;
        }
        if paragraphs_of(&bands[a..z]).iter().filter(|d| {
            d.iter().any(|bd| bd.iter().any(|b| left.contains(&b.id()))) && d.iter().any(|bd| bd.iter().any(|b| !left.contains(&b.id())))
        }).count() > 1 {
            continue;
        }
        let c: Vec<Vec<Blk>> = vec![sides[a..z].iter().flat_map(|(l, _)| l.iter().cloned()).collect(),
                                    sides[a..z].iter().flat_map(|(_, r)| r.iter().cloned()).collect()];
        if !(inverted(&c) <= 1 && inverted(&c) < inverted(&bands[a..z]) && seen(&c, &bands[a..z], false)) {
            continue;
        }
        let mut parts: Vec<Vec<Blk>> = bands[..a].to_vec();
        parts.extend(c);
        parts.extend(bands[z..].iter().cloned());
        if best.as_ref().is_none_or(|b| inverted(&parts) < inverted(b)) {
            best = Some(parts);
        }
    }
    best
}

/// Stream writes each of the columns in one go, one after the other, in any order: it crosses each gutter once (where
/// stream switches across the gutter only once, it is layout columns). Fewer jumps back against the columns than
/// against the bands is not that: a panel's title, the paragraph beside it and the labels of the map under the title,
/// which stream writes after the paragraph, cross the gutter twice (»Répartition de l’actionnariat par zone
/// géographique«).
pub fn in_turn(k_: &[Vec<Blk>]) -> bool {
    let column: HashMap<u64, usize> = k_.iter().enumerate().flat_map(|(i, k)| k.iter().map(move |b| (b.id(), i))).collect();
    let pairs: Vec<(usize, usize)> = k_.iter().flat_map(|k| k.iter().flat_map(|b| in_stream(b).into_iter().map(|c| (column[&b.id()], c.soi().unwrap())).collect::<Vec<_>>())).collect();
    let order: Vec<usize> = py::sorted_by_key(pairs, |p| p.1).into_iter().map(|p| p.0).collect();
    order.windows(2).filter(|w| w[0] != w[1]).count() == k_.len() - 1
}

/// The blocks on the two sides of a gutter stand row by row: each block of the side with fewer of them begins on the
/// line a block of the other side begins on (lines_of: the page's visual line, across its layout columns), two of them
/// at least - one row is no evidence. The notes in the margin beside the paragraphs they head, each set on its
/// paragraph's first line, »Markant flere 30-årige efterkommere i 2025 end i 2015« beside »Inden for de seneste ti år
/// …«, which stream writes after all the paragraphs: each note is read with its paragraph, as a row. The paragraphs of
/// two layout columns begin on lines of their own.
///
/// Where stream does not tell the columns from the bands, less shows the rows (lines): each block of the side with
/// fewer of them begins on the line a block of the other side begins on, or stands beside one block of the other side,
/// its first and its last line on lines of that block - a note beside two paragraphs that stream gives as one block,
/// its second, »Stigende andel indvandrere og efterkommere i fremtiden«. On a line the other side has text on is no
/// row: two layout columns of references set on the same lines, which stream writes the right one first, have each of
/// their blocks on lines of the other side's, and stood as a table of two rows over stretches of the two columns read
/// in turn, »32. Väyrynen …« cut from its second line; there a reference begins beside the middle of one of the other
/// column's and ends beside the next.
pub fn row_by_row(k_: &[Vec<Blk>], lines: bool) -> bool {
    let first = |b: &Blk| top_box(b);
    let last = |b: &Blk| py::min_by_key(b.r().boxes.iter(), |x| x.baseline()).unwrap().clone();
    for w in k_.windows(2) {
        let mut a: Vec<Blk> = w[0].iter().flat_map(in_stream).collect();
        let mut e: Vec<Blk> = w[1].iter().flat_map(in_stream).collect();
        if a.len() > e.len() {
            std::mem::swap(&mut a, &mut e);
        }
        let begin: HashSet<u64> = e.iter().map(|c| first(c).line_id()).collect();
        let beside = |b: &Blk| {
            if begin.contains(&first(b).line_id()) {
                return true;
            }
            lines && e.iter().any(|c| {
                let own: HashSet<u64> = c.r().boxes.iter().map(|x| x.line_id()).collect();
                own.contains(&first(b).line_id()) && own.contains(&last(b).line_id())
            })
        };
        if a.len() > 1 && a.iter().all(beside) {
            return true;
        }
    }
    false
}

/// The bands split where stream has read everything above before anything below: the parts that stand above
/// each other in stream.
pub fn paragraphs_of(bands: &[Vec<Blk>]) -> Vec<Vec<Vec<Blk>>> {
    let soi: Vec<Vec<usize>> = bands.iter().map(|bd| band_written(bd)).collect();
    let mut out: Vec<Vec<Vec<Blk>>> = vec![vec![bands[0].clone()]];
    for i in 1..bands.len() {
        let over: Vec<usize> = soi[..i].iter().flatten().copied().collect();
        let under: Vec<usize> = soi[i..].iter().flatten().copied().collect();
        if !over.is_empty() && !under.is_empty() && over.iter().max() < under.iter().min() {
            out.push(vec![bands[i].clone()]);
        } else {
            out.last_mut().unwrap().push(bands[i].clone());
        }
    }
    out
}

/// The longest stretch of two bands or more, bands[i:j] as (i, j), that stream writes in one go - nothing of the other
/// bands is written between its first block and its last - and reads column by column, or None. The three panels of a
/// guide, each a screenshot with its steps: stream writes the title »MainManager«, then the panels column by column,
/// »1.MainManager« to »6.Scroller nedad til Ansvarlige«, then the subtitle, which reaches across the panels' gutters,
/// and the running head. The bands are not above each other in stream (paragraphs_of), but the panels are read on their
/// own.
///
/// Column by column is each column in one go, to its end before stream goes on to another, and back up to an earlier
/// band (in_columns). Fewer jumps back by the columns than by the bands is not enough: rows whose cells stand over
/// several bands jump back up in the bands too (»2025« and »2024« under the head of their table, two rows of the IRO
/// table).
///
/// And the stretch's columns begin and end with it: the band right above it and the band right below it, where there is
/// one, stand across one of its gutters - the subtitle over the panels. A stretch whose columns go on in the band next
/// to it belongs to the table above or below it, as a row does: the values of the stacked bars in a chart, which stream
/// writes bar by bar, between the totals over them and the years under them.
pub fn in_one_go(bands: &[Vec<Blk>], verticals: &[Rule], horizontals: &[Rule]) -> Option<(usize, usize)> {
    let mut order: Vec<(usize, usize)> = bands.iter().enumerate().flat_map(|(n, bd)| band_written(bd).into_iter().map(move |s| (s, n))).collect();
    order.sort();
    let soi: Vec<usize> = order.iter().map(|o| o.0).collect();
    // back[p]: how many times stream goes back up to an earlier band up to position p
    let mut back: Vec<usize> = vec![0];
    for p in 1..order.len() {
        let v = back[back.len() - 1] + (order[p].1 < order[p - 1].1) as usize;
        back.push(v);
    }
    let mut best: Option<(usize, usize)> = None;
    for i in 0..bands.len() {
        let (mut lo, mut hi, mut n) = (f64::INFINITY, f64::NEG_INFINITY, 0usize);
        for j in i + 1..=bands.len() {
            let s = band_written(&bands[j - 1]);
            for &v in &s {
                lo = py::min(lo, v as f64);
                hi = py::max(hi, v as f64);
            }
            n += s.len();
            if j - i < 2 || n == 0 || (i, j) == (0, bands.len()) || best.is_some_and(|b| j - i <= b.1 - b.0) {
                continue;
            }
            let a = soi.partition_point(|&s| (s as f64) < lo);
            let z = soi.partition_point(|&s| (s as f64) <= hi);
            if !(z - a == n && back[z - 1] > back[a] && in_columns(&bands[i..j], verticals, horizontals, true).is_some()) {
                continue;
            }
            let k_ = columns_of(&flat(&bands[i..j]), false);
            let g = gutters_of(&k_);
            let pairs: Vec<(usize, usize)> = k_.iter().enumerate().flat_map(|(k, c)| c.iter().flat_map(|b| in_stream(b).into_iter().map(|x| (x.soi().unwrap(), k)).collect::<Vec<_>>()).collect::<Vec<_>>()).collect();
            let mut pairs = pairs;
            pairs.sort();
            let column: Vec<usize> = pairs.iter().map(|p| p.1).collect();
            let edges: Vec<&Vec<Blk>> = py::slice(bands, i as i64 - 1, i as i64).iter().chain(py::slice(bands, j as i64, j as i64 + 1)).collect();
            if column.windows(2).filter(|w| w[0] != w[1]).count() == k_.len() - 1 && edges.iter().all(|bd| crosses(bd, &g)) {
                best = Some((i, j));
            }
        }
    }
    best
}

/// The vertical rules, pieces at the same x that touch each other joined, as (x, y0, y1), the x by its tenth.
fn joined_rules(verticals: &[Rule], tol: f64) -> Vec<Rule> {
    let mut pieces: IndexMap<F, Vec<(f64, f64)>> = IndexMap::default();
    for &(x, y0, y1) in verticals {
        pieces.entry(F(py::round_to(x, 1))).or_default().push((y0, y1));
    }
    let mut rules: Vec<Rule> = vec![];
    for (x, st) in pieces.iter_mut() {
        st.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
        for &(y0, y1) in st.iter() {
            match rules.last_mut() {
                Some(last) if last.0 == x.0 && y0 <= last.2 + tol => last.2 = py::max(last.2, y1),
                _ => rules.push((x.0, y0, y1)),
            }
        }
    }
    rules
}

/// Two tables side by side, each in its own layout column, as bands that share gutters: the group's columns split at
/// one place where each side has at least two columns of its own, stream reads one side completely before the other,
/// and no drawn vertical rule stands in the divider through two of the bands or more (where table 4 has rules between
/// its own columns) - the edge of the box around one table's header row stands beside that row alone. Pieces at the
/// same x that touch each other are one rule: a grid drawn one row at a time. A table that stream writes column by
/// column has columns that are each one, and is not split here.
pub fn side_by_side(bands: &[Vec<Blk>], verticals: &[Rule]) -> Option<(Vec<Blk>, Vec<Blk>)> {
    let all = flat(bands);
    let k_ = columns_of(&all, false);
    let lhs: Vec<f64> = boxes_in(&all).iter().map(|x| x.lh()).collect();
    let tol = 0.1 * if lhs.is_empty() { 0.0 } else { py::min_of(lhs) };
    // the pieces at the same x that touch each other, joined
    let rules = joined_rules(verticals, tol);
    // a side whose values stand on the lines of the other side's text (on_their_lines) is no table of its own, but where
    // each side begins with a column of text and has values after it, and stream writes it row by row, each is
    let rows = if k_.len() > 3 { on_their_lines(&k_, &all).1 } else { vec![] };
    let own = |side: &[Vec<Blk>]| {
        value_column(&side[0]).is_none() && boxes_in(&side[0]).iter().any(|x| text_box(&x.r())) && side[1..].iter().any(|k| value_column(k).is_some())
            && inverted(side) > 1
    };
    for i in 2..k_.len().saturating_sub(1) {
        if rows.iter().any(|r| one_of(&k_[i - 1][0], r) && one_of(&k_[i][0], r)) && !(own(&k_[..i]) && own(&k_[i..])) {
            continue;
        }
        let v = flat(&k_[..i]);
        let hh = flat(&k_[i..]);
        let (sv, sh) = (band_written(&v), band_written(&hh));
        if sv.is_empty() || sh.is_empty() || !(sv.iter().max() < sh.iter().min() || sh.iter().max() < sv.iter().min()) {
            continue;
        }
        let (x0, x1) = (max_r(&k_[i - 1]), min_x(&k_[i]));
        if rules.iter().any(|&(x, y0, y1)| {
            x0 <= x && x <= x1 && bands.iter().filter(|bd| overlaps(y0, y1, py::min_of(bd.iter().map(|b| b.bottom())), py::max_of(bd.iter().map(|b| b.top())))).count() >= 2
        }) {
            continue;
        }
        return Some((v, hh));
    }
    None
}

/// A rule is drawn across the band a, from its left edge to its right within a glyph height (rule_across), between
/// its glyphs' ink and the ink of the band b under it.
pub fn ruled_under(a: &[Blk], b: &[Blk], by_y: &[Rule], horizontals: &[Rule]) -> bool {
    let ink = |d: &[Blk], i: usize| -> Vec<f64> {
        boxes_in(d).iter().flat_map(|x| x.r().words.iter().filter_map(|w| {
            let w = w.r();
            let k = w.raw.as_ref()?.r().box_?;
            Some([k.0, k.1, k.2, k.3][i])
        }).collect::<Vec<_>>()).collect()
    };
    let (x0, x1, lh) = (min_x(a), max_r(a), max_lh(a));
    let lo = { let v = ink(b, 3); if v.is_empty() { py::max_of(b.iter().map(|c| c.top())) } else { py::max_of(v) } };
    let hi = { let v = ink(a, 1); if v.is_empty() { py::min_of(a.iter().map(|c| c.bottom())) } else { py::min_of(v) } };
    let mut ys: Vec<f64> = vec![];
    for r in horizontals {
        if lo < r.0 && r.0 < hi && !ys.contains(&r.0) {
            ys.push(r.0);
        }
    }
    ys.iter().any(|&y| rule_across(y, x0, x1, lh, by_y).is_some())
}

/// The columns of two bands nest: not each of them has a cell across a gutter of the other, or else they still have a
/// column boundary in common that neither crosses - a gutter in each, the two overlapping, and no cell of the other
/// across either. A head over two columns stands across the gutter between them, and the columns under it stand inside
/// it; values centred with an interval beside them stand across each other's gap between value and interval (»0.648
/// [0.635, 0.662]« over »4.30% [3.78, 4.85]«), but the gutters between their cells are the same. Where each band stands
/// across a gutter of the other and no column boundary is left that both have, their gutters do not match, and they are
/// not one table: the two layout columns at the top of a page, whose right column stands across the gutter of the two
/// layout columns in the box under them, and whose gutter the box's left column stands across. And under a rule drawn
/// across the band over it, between the two (ruled_under), a band whose blocks each run across that band's gutters on
/// more lines than one is running text, read in columns of its own: the paragraphs of the two layout columns under a
/// table's closing rule, which stood in its last rows. Without the rule such blocks can be a table's cells over several
/// lines: the descriptions under the names and prices of a catalogue's cards.
pub fn nest(a: &[Blk], b: &[Blk], by_y: &[Rule], horizontals: &[Rule]) -> bool {
    let (ga, gb) = (gut(a), gut(b));
    if !ga.is_empty() && b.iter().filter(|c| c.has_boxes()).all(|c| c.r().boxes.iter().filter(|x| ga.iter().any(|&(lo, hi)| x.x() < lo && x.rt() > hi)).count() > 1)
        && ruled_under(a, b, by_y, horizontals) {
        return false;
    }
    if !(crosses(a, &gb) && crosses(b, &ga)) {
        return true;
    }
    let free_a: Vec<G2> = ga.iter().copied().filter(|g| !crosses(b, &[*g])).collect();
    let free_b: Vec<G2> = gb.iter().copied().filter(|g| !crosses(a, &[*g])).collect();
    free_a.iter().any(|g| free_b.iter().any(|h| overlaps(g.0, g.1, h.0, h.1)))
}

/// The rule that ends the table t stands between its last row and the band under it: a rule drawn across both, from
/// their left edge to their right within a glyph height (rule_across), between them, where their columns cross each
/// other - each has a cell across a gutter of the other. The rule ends the table, and the columns under it are another
/// table's: the lower part of TABLE III, »TREVIS c | CART c | TREVIS d | … | FLOW« over the times of all the methods,
/// under the rule that closes the times of TREVIS's own parts, »std | 123.354 | 32.918 | …«, whose cells stand across
/// its gutters - »123.354« over »TREVIS c« and »CART c« - while »TREVIS c« stands across the gutter after »std«; a
/// gutter that the two have in common by a sliver, after »123.354« and after »CART c«, held them in one table of
/// thirteen columns. So does the head »Mean (Zloty) | (Euros) | SE | …« of the costs, under the rule that closes the
/// probabilities and utilities, and the note »(a) | Dans les cas où TotalEnergies …« under the rule under »Total | 1
/// 493 | 1 443 | 1 403«, whose text stood across the columns of the years. A rule right under the table's head is no
/// end of it: the head is its first band, and its cells, set wider or more to the side than the columns under them,
/// stand across their gutters - »Variables | Mean | Median. | …« over »PCREDIT | 24.86871 | …«. The table has two rows
/// or more over the rule. The rule stands right between the two: a rule between a row further up and the band is one of
/// the table's own - the rule under the head of table 6 over »XLNet + SG-Net Verifier«, whose name reaches into the
/// empty columns of SQuAD 1.1, under »SQuAD 2.0« over two of the rows' columns.
pub fn band_ruled_off(t: &[Vec<Blk>], band: &[Blk], by_y: &[Rule], horizontals: &[Rule]) -> bool {
    if t.is_empty() || count_rows(t) < 2 {
        return false;
    }
    let a = t.last().unwrap();
    let (ga, gb) = (gut(a), gut(band));
    if !(!ga.is_empty() && !gb.is_empty() && crosses(a, &gb) && crosses(band, &ga)) {
        return false;
    }
    let both: Vec<Blk> = a.iter().chain(band).cloned().collect();
    let (x0, x1) = (min_x(&both), max_r(&both));
    let lhs: Vec<f64> = boxes_in(&both).iter().map(|x| x.lh()).collect();
    let lh = if lhs.is_empty() { 0.0 } else { py::max_of(lhs) };
    let (lo, hi) = (py::max_of(band.iter().map(|c| c.top())), py::min_of(a.iter().map(|c| c.bottom())));
    let mut ys: Vec<f64> = vec![];
    for r in horizontals {
        if lo < r.0 && r.0 < hi && !ys.contains(&r.0) {
            ys.push(r.0);
        }
    }
    ys.iter().any(|&y| rule_across(y, x0, x1, lh, by_y).is_some())
}

/// The table's bands, where a cell drawn over several rows (drawn_cell) joins the bands it is drawn over into one: the
/// bands whose lines all stand within its rules. Only where stream then reads the joined band as rows of the table
/// (passes, with the gutters of the table's other rows: rows, the gutters of each band that is read as rows, or None),
/// and writes the cell in the first of them - a cell over several rows stands in the first: »Nestlé's Net Zero Roadmap
/// with intermediate targets …« in the column »Related target«, drawn from the rule under the head to the rule under
/// the tenth row and centred on them, which stream writes after the first row - all that stands within the cell, which
/// is one content: the rule under the head of the last group of columns, which ends at the table's edge, drew no cell
/// around »Heraf:« over the rows under it; the bands at its own height, »Total GHG emissions« and »Primary supply
/// chains …«, were a table of their own without the column. Returns the bands, for each joined band (by its place) the
/// rows stream reads it in, and for each band its place in the bands it came from, None for a joined one. The cell's
/// column is its own: what else the bands hold stands beside it. And what stands within the cell is one cell, as in a
/// grid (grid_cells): the dashes of the conditions and their items.
#[allow(clippy::type_complexity)]
pub fn drawn_spans(bands: &[Vec<Blk>], rows: &[Option<Vec<G2>>], blocks: &[Blk], horizontals: &[Rule])
                   -> (Vec<Vec<Blk>>, HashMap<usize, Vec<Rw>>, Vec<Option<usize>>) {
    let mut spans: Vec<(usize, usize, Blk)> = vec![];
    for (n, bd) in bands.iter().enumerate() {
        for b in bd {
            let Some(k) = drawn_cell(b, blocks, horizontals) else { continue };
            let cover: Vec<usize> = (0..bands.len()).filter(|&j| {
                !bands[j].is_empty() && boxes_in(&bands[j]).iter().all(|x| k.0 < x.baseline() && x.baseline() < k.1)
            }).collect();
            if !(cover.contains(&n) && cover.len() > 1 && cover == (cover[0]..=cover[cover.len() - 1]).collect::<Vec<_>>()) {
                continue;
            }
            let tol = EDGE_NOISE * py::max_of(b.r().boxes.iter().map(|x| x.lh()));
            if flat(&bands[cover[0]..=cover[cover.len() - 1]]).iter().all(|c| {
                c.rt() <= k.2 + tol || c.x() >= k.3 - tol || k.2 - tol <= c.x() && c.rt() <= k.3 + tol
            }) {
                spans.push((cover[0], cover[cover.len() - 1], b.clone()));
            }
        }
    }
    let (mut out, mut rowed, mut n): (Vec<Vec<Blk>>, HashMap<usize, Vec<Rw>>, usize) = (vec![], HashMap::default(), 0);
    // for each band out, its place in bands; None for a joined one
    let mut came: Vec<Option<usize>> = vec![];
    for (first, last, b) in py::sorted_by_key(spans, |s| (s.0, -(s.1 as i64))) {
        if first < n {
            continue;
        }
        let joined = flat(&bands[first..=last]);
        let others: Vec<Vec<G2>> = rows.iter().enumerate().filter(|(j, g)| g.is_some() && !(first <= *j && *j <= last)).map(|(_, g)| g.clone().unwrap()).collect();
        let mut found = passes(&joined, &columns_of(&joined, true), &others, horizontals);
        let k = drawn_cell(&b, blocks, horizontals).unwrap();
        let tol = EDGE_NOISE * py::max_of(b.r().boxes.iter().map(|x| x.lh()));
        let inside: HashSet<u64> = joined.iter().filter(|c| k.2 - tol <= c.x() && c.rt() <= k.3 + tol).flat_map(|c| boxes_in(&[c.clone()])).map(|x| x.id()).collect();
        if found.len() > 1 && inside.iter().all(|i| found[0].r().cells.iter().any(|c| c.r().boxes.iter().any(|x| x.id() == *i))) {
            // what stands within the cell is one cell, its boxes in stream order: a dash and its item. It stands in
            // the height of the rows it is drawn over (Block.reach)
            let mine: Vec<Blk> = found[0].r().cells.iter().filter(|c| c.r().boxes.iter().all(|x| inside.contains(&x.id()))).cloned().collect();
            if !mine.is_empty() {
                let one_cell = block_of(py::sorted_by_key(boxes_in(&mine), |x| x.soi()));
                let hs: Vec<(f64, f64)> = joined.iter().map(|c| height_of(&c.r())).collect();
                one_cell.w().reach = Some((py::min_of(hs.iter().map(|h| h.0)), py::max_of(hs.iter().map(|h| h.1))));
                let mut cells: Vec<Blk> = found[0].r().cells.iter().filter(|c| !one_of(c, &mine)).cloned().collect();
                cells.push(one_cell);
                found[0] = Row::new(py::sorted_by_key(cells, |c| c.x()));
            }
            out.extend(bands[n..first].iter().cloned());
            came.extend((n..first).map(Some));
            rowed.insert(out.len(), found);
            out.push(joined);
            came.push(None);
            n = last + 1;
        }
    }
    out.extend(bands[n..].iter().cloned());
    came.extend((n..bands.len()).map(Some));
    (out, rowed, came)
}

/// The table's bands, where a cell over several rows joins the bands it stands in into one: a cell's next line in its
/// own style (Block.shifted), which stream writes right after it and before the row goes on to its next cell, is the
/// cell's, also where it stands level with the next row - the name of a group of rows in three styles, »Scope 1+2« in
/// bold, »Émissions opérées (100%)« and »(Mt CO2e)« in italics, beside the rows »Installations Pétrole et Gaz«, »CCGT«
/// and »Émissions Scope 1+2«. It stands under the cell, under no other cell of the row (as next_line). And a band
/// beside the bands over and under it - cells centred in height on them - is one with them. Only where the bands joined
/// are then rows of the table that stream crosses back over (passes, with the gutters of the table's other rows: rows,
/// the gutters of each band that is read as rows, or None): a heading over a paragraph in a panel, which stream writes
/// before the panel beside it, is no cell over the rows (»Efter 14 dage:« over »Hvis ansøger igen ikke besvarer …«).
#[allow(clippy::type_complexity)]
pub fn continued(bands: &[Vec<Blk>], rows: &[Option<Vec<G2>>]) -> (Vec<Vec<Blk>>, HashMap<usize, Vec<Rw>>, Vec<Option<usize>>) {
    // the bands joined, and for each the bands of the group it is made of
    let (mut out, mut made): (Vec<Vec<Blk>>, Vec<HashSet<usize>>) = (vec![], vec![]);
    // the place of a joined band in out -> the rows stream reads it in
    let mut rowed: HashMap<usize, Vec<Rw>> = HashMap::default();
    // for each band out, its place in bands; None for a joined one
    let mut came: Vec<Option<usize>> = vec![];
    let mut n = 0;
    while n < bands.len() {
        let band = &bands[n];
        let last = out.last().cloned();
        let mut moved: Option<Vec<Blk>> = None;
        let mut moved_rows: Vec<Rw> = vec![];
        let mut used: HashSet<usize> = [n].into_iter().collect();
        if let Some(last) = last.as_ref().filter(|_| band.len() > 1) {
            for b in band {
                let Some(shifted) = b.r().shifted.clone() else { continue };
                if !b.has_boxes() {
                    continue;
                }
                let sb = shifted.r().boxes.clone();
                let Some(c) = last.iter().find(|c| c.r().boxes.iter().any(|x| one_of(x, &sb))).cloned() else { continue };
                if last.iter().any(|d| !identical(Some(d), Some(&c)) && overlaps(b.x(), b.rt(), d.x(), d.rt())) {
                    continue;
                }
                let (s0, s1) = (c.r().boxes.iter().map(|x| x.soi()).max().unwrap(), b.soi().unwrap());
                if s1 <= s0 || last.iter().chain(band).filter(|d| !identical(Some(*d), Some(&c)) && !identical(Some(*d), Some(b)))
                    .any(|d| d.r().boxes.iter().any(|x| s0 < x.soi() && x.soi() < s1)) {
                    continue;
                }
                if !last.iter().any(|d| !identical(Some(d), Some(&c)) && d.has_boxes() && d.soi().unwrap() > s1) {
                    continue;
                }
                let mut joined: Vec<Blk> = last.iter().map(|d| {
                    if identical(Some(d), Some(&c)) {
                        let mut bs = c.r().boxes.clone();
                        bs.extend(b.r().boxes.iter().cloned());
                        replaced(&c, bs)
                    } else {
                        d.clone()
                    }
                }).collect();
                joined.extend(band.iter().filter(|d| !identical(Some(*d), Some(b))).cloned());
                let mine = made.last().unwrap();
                let others: Vec<Vec<G2>> = rows.iter().enumerate().filter(|(k, g)| g.is_some() && *k != n && !mine.contains(k)).map(|(_, g)| g.clone().unwrap()).collect();
                let found = if others.is_empty() { vec![] } else { passes(&joined, &columns_of(&joined, true), &others, &[]) };
                if found.len() > 1 {
                    moved = Some(joined);
                    moved_rows = found;
                    break;
                }
            }
        }
        // a band beside the band over it and the band under it, no cell over or under one of theirs, centred in height
        // between them (centred_between), is cells over both, and the three are one where stream reads them as rows:
        // »2015« and »2024« stand in the first, with »2025 | 2026 | 2030«. Its cells stand in the table's columns, each
        // over a cell of another of its bands, and stream writes them in the first row, with the band over them
        if moved.is_none() && last.is_some() && n + 1 < bands.len() && !gut(band).is_empty() {
            let last = last.as_ref().unwrap();
            let nxt = &bands[n + 1];
            let mut taken = made.last().unwrap().clone();
            taken.insert(n);
            taken.insert(n + 1);
            let rest: Vec<Blk> = bands.iter().enumerate().filter(|(k, _)| !taken.contains(k)).flat_map(|(_, bd)| bd.iter().cloned()).collect();
            let around: Vec<Blk> = last.iter().chain(nxt).cloned().collect();
            if !band.iter().any(|b| around.iter().any(|c| overlaps(b.x(), b.rt(), c.x(), c.rt()))) && centred_between(band, last, nxt)
                && band.iter().all(|b| rest.iter().any(|c| overlaps(b.x(), b.rt(), c.x(), c.rt()))) {
                let joined: Vec<Blk> = last.iter().chain(band).chain(nxt).cloned().collect();
                let others: Vec<Vec<G2>> = rows.iter().enumerate().filter(|(k, g)| g.is_some() && !taken.contains(k)).map(|(_, g)| g.clone().unwrap()).collect();
                let mut found = if others.is_empty() { vec![] } else { passes(&joined, &columns_of(&joined, true), &others, &[]) };
                let mine: HashSet<u64> = boxes_in(band).iter().map(|x| x.id()).collect();
                let first: HashSet<u64> = found.first().map(|r| r.r().cells.iter().flat_map(|c| boxes_in(&[c.clone()])).map(|x| x.id()).collect()).unwrap_or_default();
                if found.len() > 1 && mine.is_subset(&first) {
                    // the band's cells stand in the height of the rows they are centred on (Block.reach)
                    let hs: Vec<(f64, f64)> = joined.iter().map(|c| height_of(&c.r())).collect();
                    let reach = (py::min_of(hs.iter().map(|h| h.0)), py::max_of(hs.iter().map(|h| h.1)));
                    let cells: Vec<Blk> = found[0].r().cells.iter().map(|c| {
                        if c.r().boxes.iter().any(|x| mine.contains(&x.id())) {
                            let bs = c.r().boxes.clone();
                            let r = replaced(c, bs);
                            r.w().reach = Some(reach);
                            r
                        } else {
                            c.clone()
                        }
                    }).collect();
                    found[0] = Row::new(cells);
                    moved = Some(joined);
                    used = [n, n + 1].into_iter().collect();
                    moved_rows = found;
                }
            }
        }
        if let Some(m) = moved.filter(|m| !m.is_empty()) {
            let k = out.len() - 1;
            out[k] = m;
            made[k].extend(used.iter().copied());
            rowed.insert(k, moved_rows);
            came[k] = None;
        } else {
            out.push(band.clone());
            made.push([n].into_iter().collect());
            came.push(Some(n));
        }
        n += used.len();
    }
    (out, rowed, came)
}

/// The lines of one row: where a table's rows stand apart by more air than the lines of a cell, a line that stands at a
/// cell's line spacing beside a row is that row's, though stream writes it apart from the row - a label over two or
/// three lines, its value level with its first line or its last: »Glomerulonephritis, tubulointerstitial nephritis |
/// 30« over »(incl. vasculitis, anti-GBM disease, SLE)«, and »Acute kidney injury, acute renal replacement / therapy,
/// disorders of fluid, electrolytes and« over »acid base | 26«, each row 2.4 line heights from the next and its lines
/// 1.2 apart.
///
/// The rows stand apart as two bands of the row's table stand apart - two bands of two cells or more with the row's
/// gutters, the nearest two; lines stand closer, less than that by HALFWAY, as the lines of a paragraph stand at its
/// line spacing and the next paragraph beyond it. A run of bands each that close to the next holds one row and lines of
/// its cells: one band of two cells or more, and bands of one block each, which stands in the column of one of the
/// row's cells and under none of its others, lines up with it as the lines of a cell do (left, right or middle, within
/// half a line height) and is set as it is (the same size, a weight and slant it has). And the row's other cells stand
/// level with the cell's first line, its last or its middle, as a row's cells stand by a cell over several lines: the
/// paragraph a page begins with, over the bullet and the next item, is no line of the item - its bullet stands by the
/// item's first line, in the middle of the two. In a table set close, where the rows stand at the line spacing, no line
/// stands closer than the rows, and nothing is joined: there the page does not show which row a line belongs to.
///
/// And lines in two or more of a row's cells at once: a band right under a band read as one row, at a cell's line
/// spacing, with a line in two or more of the row's cells and not in all of them - each line in the column of one cell,
/// under none of its others - goes on with those cells, and so do the bands under it in turn that stand at the same
/// line spacing and have lines in the row's cells only, where the run ends in air - farther from the band under it than
/// HALFWAY times the run's widest line spacing - or with the table, and where the table's rows stand apart so: each
/// band with a line in each of the row's cells stands that far under the band over it, but the first row under the
/// table's head, twice at least. In a table set close a band with lines in some of the cells is a row with empty cells
/// as well (»BFBayesFactor* | lm | summary.Anova.mlm |« under »aovlist | list | summary_emm | summary.ref.grid«). The
/// lines are lines of text, in cells that hold text, and none in the row's first cell as the row reads: a line there is
/// the next row's label - »Total | USD $950.00« under the item's row, the second of two rows with labels over two
/// lines - and figures under the row's figures, each change under its count, »(-40.2) | (-44.5) | (+100.3)« under
/// »Residential | 474 | 395 | 791«, are a row of their own as they stand. Nor is a band with a line in each of the
/// row's cells but its first a row's lines: it is the next row under a label that stands for both, »中性 |
/// 相对基准指数涨幅-5%～5%之间« under »公司评级 | 谨慎推荐 | 相对基准指数涨幅 5%～15%之间«. Each line lines up with its cell and is set as it is, and
/// the row's other cells stand level with the grown cells' first line, as in a run of one-line bands. The cells go on
/// side by side, line by line, and the air under them closes the row; a band with a line in each of the row's cells is
/// the next row, as a table's head over its first row is. The lines of such a cell need not wrap (each a new part of
/// its text: »Selskab: …« over »Ejer: …«): two cells that go on together show the row as a cell's wrapping does. The
/// annual calendar of a company's owner strategy, whose grid is drawn in the page's image, and whose text the file
/// writes line by line across the table: »Selskab: Bestyrelsesformand, | Orientering og drøftelser med« over
/// »bestyrelse og daglig ledelse. | Magistraten ift. fx mål i«, under »Marts | Dialogmøde med Magistraten«, its head
/// »Måned | Møde | Deltagere | Formål« at the line spacing over it, each month's lines a row of their own.
///
/// The bands, the reading of each (read: a joined band is its row), and for each band out its place in bands, None
/// for a joined one.
#[allow(clippy::type_complexity)]
pub fn row_lines(bands: &[Vec<Blk>], read: &HashMap<usize, Vec<Part>>) -> (Vec<Vec<Blk>>, HashMap<usize, Vec<Part>>, Vec<Option<usize>>) {
    let plain = |b: &Blk| {
        let r = b.r();
        b.has_boxes() && r.frame.is_none() && r.formula.is_none() && r.reach.is_none() && !turned(&r)
    };
    let top = |bs: &[Bx]| py::max_of(bs.iter().map(|x| x.baseline()));
    let low = |bs: &[Bx]| py::min_of(bs.iter().map(|x| x.baseline()));
    let height = |bs: &[Bx]| py::min_of(bs.iter().map(|x| x.lh()));
    let ok: Vec<bool> = bands.iter().map(|bd| !bd.is_empty() && bd.iter().all(plain)).collect();
    // the distance from each band down to the next, in the smaller line height of the two
    let gap: Vec<Option<f64>> = (0..bands.len().saturating_sub(1)).map(|i| {
        if !(ok[i] && ok[i + 1]) {
            return None;
        }
        let (a, b) = (boxes_in(&bands[i]), boxes_in(&bands[i + 1]));
        let h = py::min(height(&a), height(&b));
        if h > 0.0 { Some((low(&a) - top(&b)) / h) } else { None }
    }).collect();
    let row_of = |k: usize| read.get(&k).filter(|v| v.len() == 1).and_then(|v| v[0].row().cloned());
    // the pairs of bands of two cells or more, one right under the other, and the distance between them
    let pairs: Vec<(usize, f64)> = (0..gap.len()).filter(|&k| bands[k].len() > 1 && bands[k + 1].len() > 1)
        .filter_map(|k| gap[k].map(|g| (k, g))).collect();
    let mut apart_of: HashMap<usize, Option<(f64, Vec<G2>)>> = HashMap::default();
    let (mut out, mut new_read, mut came): (Vec<Vec<Blk>>, HashMap<usize, Vec<Part>>, Vec<Option<usize>>) = (vec![], HashMap::default(), vec![]);
    let mut i = 0;
    while i < bands.len() {
        let mut j = i;
        let mut joined: Option<(usize, Rw)> = None;
        // the band of two cells or more, read as one row, that a run of close bands from i holds
        let f = (i..bands.len()).take_while(|&k| k == i || gap[k - 1].is_some_and(|g| g > 0.0)).find(|&k| bands[k].len() > 1);
        let beside = f.is_some_and(|f| f > i || f + 1 < bands.len() && bands[f + 1].len() == 1 && gap[f].is_some_and(|g| g > 0.0));
        if let (Some(f), true) = (f, beside) {
            // how far the rows of f's table stand apart, and the table's gutters: where all its rows have air
            let table = apart_of.entry(f).or_insert_with(|| {
                let rows: Vec<f64> = pairs.iter().filter(|(k, _)| same_gutters(&bands[*k], &bands[f]) && same_gutters(&bands[*k + 1], &bands[f]))
                    .map(|(_, g)| *g).collect();
                if rows.is_empty() {
                    return None;
                }
                let gutters = (0..bands.len()).filter(|&k| bands[k].len() > 1 && same_gutters(&bands[k], &bands[f]))
                    .fold(gut(&bands[f]), |g, k| merge(&g, &gut(&bands[k])));
                Some((py::min_of(rows.into_iter()), gutters.into_iter().filter(|g| g.0 < g.1).collect()))
            }).clone();
            if let (Some(row), Some((apart, gutters))) = (row_of(f), table) {
                let close = |k: usize| gap[k].is_some_and(|g| g > 0.0 && HALFWAY * g <= apart);
                let mut a = f;
                while a > i && close(a - 1) && bands[a - 1].len() == 1 {
                    a -= 1;
                }
                let mut b = f;
                while b + 1 < bands.len() && close(b) && bands[b + 1].len() == 1 {
                    b += 1;
                }
                // and the run stands apart from the rows over and under it, as rows stand apart: a line as close to
                // the row on its other side belongs to neither by what the page shows
                let open_above = a > 0 && close(a - 1);
                let open_below = b + 1 < bands.len() && close(b);
                if a == i && b > a && !open_above && !open_below {
                    joined = lines_of_row(&row, &(a..=b).filter(|&k| k != f).map(|k| bands[k][0].clone()).collect::<Vec<_>>(), &gutters, true)
                        .map(|r| (b, r));
                }
            }
        }
        // lines in two or more of the row's cells at once, under the row
        if let (None, Some(row)) = (joined.as_ref(), row_of(i).filter(|_| bands[i].len() > 1)) {
            let cells: Vec<Blk> = row.r().cells.iter().filter(|c| c.has_boxes()).cloned().collect();
            let words = |b: &Blk| b.r().boxes.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().text.clone()).collect::<Vec<_>>()).collect::<Vec<_>>();
            let lettered = |b: &Blk| words(b).iter().any(|t| t.chars().filter(|&c| crate::unicode::isalpha(c)).count() >= 2);
            // the cells band k has its lines in: one text cell each, each another, not the row's first nor all the
            // others, and each line a line of text
            let lines_in = |k: usize| -> Option<usize> {
                let mut taken: Vec<usize> = vec![];
                for b in &bands[k] {
                    let under: Vec<usize> = (0..cells.len()).filter(|&m| overlaps(b.x(), b.rt(), cells[m].x(), cells[m].rt())).collect();
                    let [m] = under[..] else { return None };
                    if m == 0 || taken.contains(&m) || !lettered(b) {
                        return None;
                    }
                    taken.push(m);
                }
                (taken.len() + 1 < cells.len()).then_some(taken.len())
            };
            if let Some(spacing) = gap.get(i).copied().flatten().filter(|&g| g > 0.0 && lines_in(i + 1).is_some_and(|n| n > 1)) {
                let at_spacing = |g: f64| g > 0.0 && g < HALFWAY * spacing && spacing < HALFWAY * g;
                let mut b = i + 1;
                let mut widest = spacing;
                while b + 1 < bands.len() && gap[b].is_some_and(at_spacing) && lines_in(b + 1).is_some() {
                    widest = py::max(widest, gap[b].unwrap());
                    b += 1;
                }
                let closed = b + 1 == bands.len() || gap[b].is_some_and(|g| g > HALFWAY * widest);
                // the table's rows stand apart by air: the band over each band with a line in each of the row's cells
                // stands farther from it than HALFWAY times the run's line spacing - but the head over the first row
                let full = |k: usize| same_gutters(&bands[k], &bands[i]);
                let head = (0..bands.len()).find(|&k| full(k));
                let rows: Vec<f64> = (0..gap.len()).filter(|&k| full(k + 1) && Some(k) != head).filter_map(|k| gap[k]).collect();
                let apart = rows.len() > 1 && rows.iter().all(|&g| g > HALFWAY * widest);
                if closed && apart {
                    let lines: Vec<Blk> = (i + 1..=b).flat_map(|k| bands[k].iter().cloned()).collect();
                    joined = lines_of_row(&row, &lines, &gut(&bands[i]), false).map(|r| (b, r));
                }
            }
        }
        match joined {
            Some((b, r)) => {
                new_read.insert(out.len(), vec![Part::Row(r.clone())]);
                out.push(r.r().cells.clone());
                came.push(None);
                j = b;
            }
            None => {
                if let Some(v) = read.get(&i) {
                    new_read.insert(out.len(), v.clone());
                }
                out.push(bands[i].clone());
                came.push(Some(i));
            }
        }
        i = j + 1;
    }
    (out, new_read, came)
}

/// The row with the lines (row_lines) in its cells, each in the cell it stands in the column of, or None where a
/// line stands so in no cell, or the row's other cells do not stand by the cell as by a cell over several lines.
/// The gutters are the table's, where all its rows have air. With wrap, the lines of each grown cell must be one text
/// that wraps; lines that go on in two cells at once need not.
fn lines_of_row(row: &Rw, lines: &[Blk], gutters: &[G2], wrap: bool) -> Option<Rw> {
    let cells = row.r().cells.clone();
    let mut boxes: Vec<Vec<Bx>> = cells.iter().map(|c| c.r().boxes.clone()).collect();
    let height = |bs: &[Bx]| py::min_of(bs.iter().map(|x| x.lh()));
    for b in lines {
        let under: Vec<usize> = (0..cells.len()).filter(|&m| overlaps(b.x(), b.rt(), cells[m].x(), cells[m].rt())).collect();
        if under.len() != 1 {
            return None;
        }
        let c = &cells[under[0]];
        // and it stands within its column: a line that reaches across a gutter of the table, into the next column, is
        // no line of a cell - the sentence over the whole width under two columns of text read as a table, »Les
        // variations des provisions pour restitution des sites s’analysent comme suit :«. Into the air of a gutter it
        // may reach, as the label's other lines do: »Governmental funds accrue property tax revenue … However, for the
        // statement« over »of activities the total amount … is accrued. | (3,460)«, which reaches into the air before
        // the column of amounts
        if gutters.iter().any(|g| b.x() < g.0 && b.rt() > g.1) {
            return None;
        }
        let tol = py::min(height(&b.r().boxes), height(&c.r().boxes)) / 2.0;
        let lined = (b.x() - c.x()).abs() <= tol || (b.rt() - c.rt()).abs() <= tol || (b.x() + b.rt() - c.x() - c.rt()).abs() <= 2.0 * tol;
        let looks = |bl: &Blk| -> (Option<i64>, u8) {
            let st: Vec<(Option<i64>, u8)> = bl.r().boxes.iter().map(|x| style_key(&x.r())).collect();
            (st[0].0, st.iter().fold(0u8, |m, s| m | s.1))
        };
        let ((sb, lb), (sc, lc)) = (looks(b), looks(c));
        if !(lined && sb == sc && lb & lc != 0) {
            return None;
        }
        boxes[under[0]].extend(b.r().boxes.iter().cloned());
    }
    let grown: Vec<usize> = (0..cells.len()).filter(|&m| boxes[m].len() > cells[m].r().boxes.len()).collect();
    // the lines of a grown cell are one text that wraps: each line ends where the next line's first word would not fit
    // in the cell's width, its widest line - a line that ends short of that ends its text, and the line under it is the
    // next row's or a paragraph of its own: the names of a key, each by a drawn mark, »Poretal« over »Glødetab« over
    // »Reduceret Glødetab«, stood at the line spacing over the key's row »-/(+)/+/++ | Kalkprøve«, and an item with its
    // value, »Accounting estimate for pollution remediation | (7,904)«, over the first lines of the next item. The
    // first word either way, the left or the right one, the narrower: in a line written from the right the first word
    // stands right
    for &m in grown.iter().filter(|_| wrap) {
        let mut lines: Vec<(f64, f64, f64, f64)> = vec![]; // baseline, left, right, first word's width
        for x in &boxes[m] {
            let xr = x.r();
            let ws = &xr.words;
            if ws.is_empty() {
                continue;
            }
            let fw = py::min(ws[0].r().r - ws[0].r().x, ws[ws.len() - 1].r().r - ws[ws.len() - 1].r().x);
            match lines.iter_mut().find(|l| (l.0 - xr.baseline()).abs() <= xr.lh() / 2.0) {
                Some(l) => {
                    if xr.x() < l.1 {
                        l.3 = fw;
                    }
                    l.1 = py::min(l.1, xr.x());
                    l.2 = py::max(l.2, xr.r());
                }
                None => lines.push((xr.baseline(), xr.x(), xr.r(), fw)),
            }
        }
        lines.sort_by(|p, q| q.0.partial_cmp(&p.0).unwrap_or(std::cmp::Ordering::Equal));
        let width = py::max_of(lines.iter().map(|l| l.2 - l.1));
        if lines.windows(2).any(|w| (w[0].2 - w[0].1) + w[1].3 <= width) {
            return None;
        }
    }
    // the other cells stand by each grown cell's first line, its last or its middle
    for &m in &grown {
        let bs = &boxes[m];
        let (first, last) = (py::max_of(bs.iter().map(|x| x.baseline())), py::min_of(bs.iter().map(|x| x.baseline())));
        for (n, c) in cells.iter().enumerate() {
            if grown.contains(&n) {
                continue;
            }
            let cb = &c.r().boxes;
            let (cf, cl) = (py::max_of(cb.iter().map(|x| x.baseline())), py::min_of(cb.iter().map(|x| x.baseline())));
            let tol = py::min(height(bs), height(cb)) / 2.0;
            if !((cf - first).abs() <= tol || (cl - last).abs() <= tol || (cf + cl - first - last).abs() <= 2.0 * tol) {
                return None;
            }
        }
    }
    let out: Vec<Blk> = cells.iter().enumerate().map(|(m, c)| {
        if !grown.contains(&m) {
            return c.clone();
        }
        let mut bs = boxes[m].clone();
        bs.sort_by(|p, q| q.baseline().partial_cmp(&p.baseline()).unwrap_or(std::cmp::Ordering::Equal));
        replaced(c, bs)
    }).collect();
    Some(Row::new(out))
}

/// The bands split into tables whose bands nest two by two (nest). A band that does not nest with one of the bands
/// before it begins a new table. The bands between the last one it does not nest with and itself nest with both, and
/// the table is not chained together through them: they go with the side they stand nearer to, and the table ends where
/// the air between two of the bands is widest - »§ 1 | § 3«, whose gutter reaches over both gutters, stands close over
/// the box's columns and far under the layout columns above it, and the body of the upper of two tables stacked under
/// one another stands at its row spacing under its head »Total | Total excluding food and energy«, far over the head of
/// the lower one, whose cells stand across the upper head's gutters.
///
/// And a band right under the table's last row begins a new table where a rule drawn across both stands between
/// them (band_ruled_off), also where the two still have a column boundary in common.
pub fn tables_of(bands: &[Vec<Blk>], by_y: &[Rule], horizontals: &[Rule]) -> Vec<Vec<Vec<Blk>>> {
    let mut out: Vec<Vec<Vec<Blk>>> = vec![vec![]];
    for band in bands {
        let t = out.last().unwrap().clone();
        let mut foreign: Vec<usize> = (0..t.len()).filter(|&i| !nest(&t[i], band, by_y, horizontals)).collect();
        if foreign.is_empty() && band_ruled_off(&t, band, by_y, horizontals) {
            foreign = vec![t.len() - 1];
        }
        if let Some(&f) = foreign.last() {
            let k = py::max_by_key(f + 1..t.len() + 1, |&i| distance(&t[i - 1], if i < t.len() { &t[i] } else { band })).unwrap();
            out.pop();
            out.push(t[..k].to_vec());
            out.push(t[k..].to_vec());
        }
        out.last_mut().unwrap().push(band.clone());
    }
    out
}

pub fn stands_apart(k: usize, groups: &[Group], chart_of: &HashMap<usize, Vec<Blk>>) -> bool {
    chart_of.contains_key(&k) || groups[k].bands.iter().any(|bd| bd.iter().any(|b| b.r().footer || b.r().header))
}

/// What is left of the gutter (lo, hi) beside the bands d, or None where a block of them stands across it or in it -
/// between the columns, in neither: the page number under the gutter.
pub fn clear(d: &[Vec<Blk>], lo: f64, hi: f64) -> Option<G2> {
    let own = flat(d);
    let left: Vec<&Blk> = own.iter().filter(|b| b.x() < lo && b.rt() <= hi).collect();
    let right: Vec<&Blk> = own.iter().filter(|b| b.rt() > hi && b.x() >= lo).collect();
    if left.len() + right.len() < own.len() {
        return None;
    }
    let lo = left.iter().fold(lo, |m, b| py::max(m, b.rt()));
    let hi = right.iter().fold(hi, |m, b| py::min(m, b.x()));
    if lo < hi { Some((lo, hi)) } else { None }
}

/// How many of the groups of the run stand in their place, from the first on: a group that stands on one side of the
/// gutter (lo, hi) is written in its place in that column - after the column's blocks over it in the run, before those
/// under it. A column's head that stream writes after the table under it is out of place, and so is the table: »2025«
/// over »Male | 51.8«, which stood apart from its table, read before the right column and the table after it.
pub fn in_place(run: &[Group], lo: f64, _hi: f64) -> usize {
    let side = |b: &Blk| b.x() >= lo;
    for k in 0..run.len() {
        let sides: HashSet<bool> = run[k].bands.iter().flat_map(|bd| bd.iter().map(side)).collect();
        if sides.len() != 1 {
            continue;
        }
        let s = *sides.iter().next().unwrap();
        let written = |gs: &[Group]| -> Vec<usize> {
            gs.iter().flat_map(|x| x.bands.iter().flat_map(|bd| bd.iter().filter(|b| side(b) == s).flat_map(in_stream).map(|c| c.soi().unwrap()).collect::<Vec<_>>()).collect::<Vec<_>>()).collect()
        };
        let (mine, above, below) = (written(&run[k..k + 1]), written(&run[..k]), written(&run[k + 1..]));
        if !mine.is_empty() && (!above.is_empty() && mine.iter().min() < above.iter().max() || !below.is_empty() && mine.iter().max() > below.iter().min()) {
            return k;
        }
    }
    run.len()
}

/// The run's last group heads the group under the run, and the columns do not end with it: it stands nearer to the
/// group under it than to the group over it, as a heading does (one_row), and stream goes on from it into the group
/// under it in one of the columns - it writes a block of that group on one side of the gutter (lo, hi) right after the
/// run's lowest block on that side. »Mandats échus au cours des cinq dernières années« at the foot of the left column,
/// over its item, which stands with the page's footnote in a group across the gutter, stood apart from its item, read
/// before the right column, and so did »提前完成« from its items, which reach into the gutter between a chart's boxes and
/// its axis. A line under both columns, the page number in the gutter, goes on in neither, and a paragraph at the foot
/// of a column heads no footer far under it.
pub fn heads(run: &[Group], nxt: &[Vec<Blk>], lo: f64, hi: f64) -> bool {
    let k = run.len();
    let (prev, last) = (&run[k - 2], &run[k - 1]);
    if distance(prev.bands.last().unwrap(), &last.bands[0]) <= distance(last.bands.last().unwrap(), &nxt[0]) {
        return false;
    }
    let mut written: Vec<usize> = run.iter().flat_map(|x| x.bands.iter().flat_map(|bd| band_written(bd)).collect::<Vec<_>>()).collect();
    written.sort();
    let mine: Vec<Blk> = run.iter().flat_map(|x| flat(&x.bands)).filter(|c| counted(&c.r())).collect();
    let after: Vec<Blk> = flat(nxt).into_iter().filter(|c| counted(&c.r())).collect();
    let goes_on = |side: Vec<Blk>, on: &dyn Fn(&Blk) -> bool| {
        if side.is_empty() {
            return false;
        }
        let low = py::min_by_key(side.iter(), |c| c.bottom()).unwrap().soi().unwrap();
        after.iter().any(|c| {
            let s = c.soi().unwrap();
            on(c) && s > low && !written.iter().any(|&w| low < w && w < s)
        })
    };
    // in one of the columns, or across both from the run's lowest block, where the last group stands at the left edge
    // of what it heads: »Euphorbia L. spurges« under the left column, over the paragraph across the page that begins
    // where it begins - a formula centred in its column is no heading of the sentence that goes on under it (»µ j =
    // …  (4)« over »and the residual goes …«)
    let lasts = flat(&last.bands);
    let flush = |c: &Blk| lasts.iter().any(|b| (b.x() - c.x()).abs() <= EDGE_NOISE * py::max_of(c.r().boxes.iter().map(|x| x.lh())));
    goes_on(mine.iter().filter(|c| c.x() < lo).cloned().collect(), &|c: &Blk| c.x() < lo && c.rt() <= hi)
        || goes_on(mine.iter().filter(|c| c.x() >= lo).cloned().collect(), &|c: &Blk| c.rt() > hi && c.x() >= lo)
        || goes_on(mine.clone(), &|c: &Blk| c.x() < lo && c.rt() > hi && flush(c))
}

/// The two sides of the gutter (lo, hi) over the run, where one column runs longer than the one beside it and what it
/// holds under the other's end is its own - or None. Every group after the run's first stands on one side, and stream
/// reads the two sides with fewer jumps back than the bands, as a group is read in its columns (in_columns). Stream
/// need not write each column in one go, nor need the two sides stand apart from row to row (in_turn, row_by_row):
/// those tell columns from a table where both sides go on, and here one side ends. The boxes C under Produkt 1, which
/// stream writes after its boxes A and B and before Produkt 2's, were read after both columns (the heads PRODUKT 1 and
/// PRODUKT 2 are written row by row, and the boxes stand level), and so was the left column's last paragraph, »En 2024,
/// … à partir d’ammoniac«, which goes on at the top of the right column, »vert, permettant …« (only the left column
/// stands in more than one band, in_columns' seen). That holds only where the page shows a column that runs on:
/// - the first group is more than one line, and where it has more than one band, stream reads it in the two sides on
///   its own: a line whose parts stand apart is no two columns - a form's »2、本组织于 （« and the year filled in after it,
///   »2019«, had the labels under the first part go on in it and the year after them - and two lines that stream writes
///   line by line are rows: »担当＝…« beside a photo's caption and »問 Felice di Ai …« beside »区HP 2840«, with the next
///   panel's heading under the left one;
/// - each side over the first group is one column: four tiles side by side are none, and the row of tiles under them
///   went on in them, the indicators' fifth tile, »19 Mt Capacité de regazéification …«, after the ambitions; the gap
///   between a ring chart's count, »Environ 2 000 000«, and its labels had the labels and the whole panel beside them
///   on its other side, and that panel's title, »Par zone géographique«, stood before the first panel's labels. The
///   side beside the one that goes on may hold several columns where stream writes the side that goes on in one go,
///   over the other's end and under it, before or after all of the side beside it: the left of a folder's three
///   columns, whose sections begin on the lines the middle column's begin on, went on under the other two, and its last
///   three paragraphs, from »Ansøgningen sendes digitalt via« to the end of »Hvis du får afslag«, stood after the right
///   column;
/// - what goes on keeps to the column's width, each block within the column's blocks over it, give or take a line
///   height of its own: the line »問 Felice di Ai ☎︎5761-8820 FAX 5761-8821 区HP 2840« reaches far past »担当＝障害者地域生活課«
///   over it;
/// - it stands nearer to the column over it than to the group under it (nxt), measured from the column, not the band,
///   and from box to box, not down to a baseline - as a heading does not (heads): »区民の«, over »ひろば«, went on in the
///   left column, »Allocation of profit/cover of loss for the year:«, close over its table and level with the balance
///   sheet's last rows beside it, went on away from its table, and the line over a headline set large,
///   »国家主席胡锦涛发表2011年新年贺词« over »共同增进各国人民福祉«, stood nearer to the masthead by the headline's height;
/// - it does not end in a row of cells - a bullet and its item are one (columns_of, layout) - for the table may go on
///   under it: the head of Table 1, »Contrast | Area | x | y | z | T«, at the foot of the left column, went on in it
///   apart from its rows, which stand in a band with the right column's figure caption;
/// - both sides, and what goes on, hold blocks whose place in stream counts (in_stream), or stream says nothing of
///   them: the name of a group of rows set on its side, »Biodiversitätssensible Gebiete«, stood as a column beside the
///   rows it names, and the first of four pictures in a row under both columns, »Space Frequency Grid«, went on in the
///   left column, away from the other three;
/// - each group under the first counts as one piece against the bands: how stream writes the cells of a table under the
///   column is no evidence of the columns over it - the table under a list, whose bullets were drawn and written right
///   before their items, jumped back over its rows more often than the list's two sides did, and the bullets stood
///   apart from their items.
pub fn overhang(run: &[Group], nxt: Option<&Vec<Vec<Blk>>>, lo: f64, _hi: f64) -> Option<Vec<Vec<Blk>>> {
    let side = |b: &Blk| b.x() >= lo;
    let first = &run[0].bands;
    let later: Vec<Blk> = run[1..].iter().flat_map(|x| flat(&x.bands)).collect();
    if later.iter().map(side).collect::<HashSet<bool>>().len() != 1 {
        return None;
    }
    let sides = |d: &[Vec<Blk>]| -> Vec<Vec<Blk>> {
        let all = flat(d);
        vec![all.iter().filter(|b| !side(b)).cloned().collect(), all.iter().filter(|b| side(b)).cloned().collect()]
    };
    if boxes_in(&flat(first)).iter().map(|x| x.line_id()).collect::<HashSet<_>>().len() < 2 {
        return None;
    }
    if first.len() > 1 && !(inverted(&sides(first)) < inverted(first)) {
        return None;
    }
    let s0 = side(&later[0]);
    let above: Vec<Blk> = flat(first).into_iter().filter(|b| side(b) == s0).collect();
    let beside: Vec<Blk> = flat(first).into_iter().filter(|b| side(b) != s0).collect();
    // the run's blocks in stream (in_stream), each as whether it stands on the side that goes on
    let mut written: Vec<(usize, bool)> = run.iter().flat_map(|x| flat(&x.bands))
        .flat_map(|b| { let on = side(&b) == s0; in_stream(&b).into_iter().map(move |c| (c.soi().unwrap(), on)) }).collect();
    written.sort();
    let on: Vec<usize> = (0..written.len()).filter(|&k| written[k].1).collect();
    let in_one_go = !on.is_empty() && on[on.len() - 1] - on[0] + 1 == on.len();
    if above.is_empty() || columns_of(&above, false).len() > 1 || columns_of(&beside, false).len() > 1 && !in_one_go {
        return None;
    }
    let (x0, x1) = (min_x(&above), max_r(&above));
    let within = |b: &Blk| {
        let tol = if b.has_boxes() { py::max_of(b.r().boxes.iter().map(|x| x.lh())) } else { 0.0 };
        x0 - tol <= b.x() && b.rt() <= x1 + tol
    };
    if !later.iter().all(within) {
        return None;
    }
    let column: Vec<Blk> = flat(&run[run.len() - 2].bands).into_iter().filter(|b| side(b) == s0).collect();
    let gap = |a: &[Blk], b: &[Blk]| py::min_of(a.iter().map(|x| x.bottom())) - py::max_of(b.iter().map(|x| x.top()));
    let last = &run[run.len() - 1].bands;
    if let Some(nxt) = nxt.filter(|n| !n.is_empty()) {
        if gap(&column, &last[0]) > gap(last.last().unwrap(), &nxt[0]) {
            return None;
        }
    }
    if !gutters_of(&columns_of(last.last().unwrap(), true)).is_empty() {
        return None;
    }
    let d: Vec<Vec<Blk>> = run.iter().flat_map(|x| x.bands.iter().cloned()).collect();
    let c = sides(&d);
    if !c.iter().all(|k| k.iter().any(|b| !in_stream(b).is_empty())) || !later.iter().any(|b| !in_stream(b).is_empty()) {
        return None;
    }
    let mut pieces: Vec<Vec<Blk>> = first.clone();
    pieces.extend(run[1..].iter().map(|x| flat(&x.bands)));
    if inverted(&c) < inverted(&pieces) { Some(c) } else { None }
}

pub fn bands_region(d: &[Vec<Blk>], verticals: &[Rule], horizontals: &[Rule]) -> Vec<Part> {
    if d.is_empty() { vec![] } else { regions_of(&flat(d), verticals, horizontals, false) }
}

pub fn reading(k: usize, bands: &[Vec<Blk>], read: &mut HashMap<usize, Vec<Part>>, several: bool, verticals: &[Rule], horizontals: &[Rule]) -> Vec<Part> {
    if !read.contains_key(&k) {
        let part = if several { grid_row(&bands[k], verticals, horizontals) } else { None };
        let v = match part {
            Some(p) => p,
            None => regions_of(&bands[k], verticals, horizontals, false),
        };
        read.insert(k, v);
    }
    read[&k].clone()
}

/// the gutters of bands[k], where it is read as rows of the table
pub fn rows_of(k: usize, bands: &[Vec<Blk>], read: &mut HashMap<usize, Vec<Part>>, several: bool, verticals: &[Rule], horizontals: &[Rule]) -> Option<Vec<G2>> {
    let part = reading(k, bands, read, several, verticals, horizontals);
    if !part.is_empty() && (part.iter().all(|d| d.is_row()) || part.len() == 1 && part[0].table().is_some_and(|t| t.r().passes)) {
        Some(gut(&bands[k]))
    } else {
        None
    }
}

pub fn same_gutters(a: &[Blk], b: &[Blk]) -> bool {
    let (ga, gb) = (gut(a), gut(b));
    ga.len() == gb.len() && ga.iter().all(|x| gb.iter().filter(|h| overlaps(x.0, x.1, h.0, h.1)).count() == 1)
}

/// The table of these rows, the first with its gutters, the others added (Table, add).
fn table_of_rows(rows: Vec<Rw>, passes: bool) -> Tb {
    let mut it = rows.into_iter();
    let t = Table::of(it.next().unwrap(), passes);
    for r in it {
        t.w().add(r);
    }
    t
}

fn blocks_parts(bs: Vec<Blk>) -> Vec<Part> {
    bs.into_iter().map(Part::Block).collect()
}

/// The region read where it splits into columns and not into bands (regions_of): B its bands, K its layout
/// columns, and K0 the layout columns before the values in them were read with their lines (on_their_lines).
pub fn columns_region(blocks: &[Blk], b_: &[Vec<Blk>], k_: &[Vec<Blk>], k0: &[Vec<Blk>], verticals: &[Rule], horizontals: &[Rule]) -> Vec<Part> {
    let r_ = columns_of(blocks, false);
    // one band whose columns are one layout column with the values standing on its lines: the values are read with
    // their lines, a row each (with_values) - and so is a band whose text stream reads as rows across its columns
    // (passes), a table whose values stream writes apart: the numbers of a borehole's layers, written before the
    // layers, whose descriptions stream writes row by row with their deposit and age, »Fy | Re«. Where the values do
    // not stand in that table's rows, the band is read as it was, with the values in a column of their own
    let valued: Vec<&Vec<Blk>> = r_.iter().filter(|k| value_column(k).is_some()).collect();
    let unvalued: Vec<Blk> = blocks.iter().filter(|b| !valued.iter().any(|k| one_of(b, k))).cloned().collect();
    let rowed = b_.len() == 1 && unvalued.len() < blocks.len() && passes(&unvalued, &columns_of(&unvalued, true), &[], &[]).len() > 1;
    let mut k_: &[Vec<Blk>] = k_;
    if b_.len() == 1 && r_.len() > 1 && (k_.len() == 1 || rowed) {
        if let Some(rows) = with_values(blocks, &r_, rowed, k_.len() == 1 && k0.len() > 1).filter(|r| !r.is_empty()) {
            return vec![Part::Table(table_of_rows(rows, true))];
        }
    }
    if rowed || k_.len() == 1 {
        k_ = k0;
    }
    // a block over several lines and beside it a right-aligned column - blocks on one line that end at the same x and
    // begin staggered - where each stands on one of the block's lines: the left- and the right-aligned part of a
    // footer, rows, one per visual line - the printout's »PolyBeam | License« over »Version 2.3.49.0« over
    // »www.example.com | Page 2 of 2«, where stream writes the left block to the end first. A table row with a cell
    // over several lines has one value per column, and a layout column of references beside a paragraph is
    // left-aligned. What stream writes somewhere else stands on its own: the page's own footer »Vejnavn 1, 1234 By« in
    // between. The right-aligned part stands to the right of the left one: the labels of a ring chart, each over its
    // leader line, to the left of a paragraph are no footer
    if b_.len() == 1 && r_.len() > 1 {
        let ms: Vec<Blk> = r_.iter().filter(|k| k.len() == 1 && k[0].r().boxes.len() > 1).map(|k| k[0].clone()).collect();
        for m in ms {
            let lines_m: HashSet<u64> = m.r().boxes.iter().map(|x| x.line_id()).collect();
            let Some(c) = r_.iter().find(|k| {
                k.len() > 1 && k.iter().all(|b| b.r().boxes.len() == 1 && lines_m.contains(&b.r().boxes[0].line_id()))
                    && right_aligned(k) && min_x(k) > m.rt()
            }) else { continue };
            let mut g: Vec<Blk> = vec![m.clone()];
            g.extend(c.iter().cloned());
            let lo = g.iter().map(|b| b.soi().unwrap()).min().unwrap();
            let hi = g.iter().map(|b| b.r().boxes.iter().map(|x| x.soi()).max().unwrap()).max().unwrap();
            let rest: Vec<Blk> = blocks.iter().filter(|b| !one_of(b, &g)).cloned().collect();
            if rest.iter().any(|b| b.has_boxes() && lo < b.soi().unwrap() && b.soi().unwrap() < hi) {
                continue;
            }
            let mut rows: IndexMap<u64, Vec<Blk>> = IndexMap::default();
            for b in &g {
                for x in b.r().boxes.iter() {
                    rows.entry(x.line_id()).or_default().push(block_of(vec![x.clone()]));
                }
            }
            let ordered = py::sorted_by_key(rows.values().cloned(), |r| -r[0].r().boxes[0].r().line().r().baseline());
            let mut table: Option<Tb> = None;
            for r in ordered {
                let row_ = Row::new(py::sorted_by_key(r, |c| c.x()));
                match &table {
                    None => table = Some(Table::of(row_, false)),
                    Some(t) => t.w().add(row_),
                }
            }
            let mut out = vec![Part::Table(table.unwrap())];
            if !rest.is_empty() {
                out.extend(regions_of(&rest, verticals, horizontals, false));
            }
            return out;
        }
    }
    if b_.len() == 1 && r_.iter().all(|k| k.len() == 1) {
        // a drawing without text is not a cell
        let cells: Vec<Blk> = r_.iter().filter(|k| k[0].has_boxes()).map(|k| k[0].clone()).collect();
        // a figure is not a cell: figures side by side are each their own region (three graphs in one row)
        return if cells.len() > 1 && !cells.iter().any(|c| c.r().frame.is_some()) { vec![Part::Row(Row::new(cells))] } else { blocks_parts(cells) };
    }
    // a band that stream crosses back over more than once is several rows: stream writes a row across the band's
    // columns from the left, and where it jumps back to an earlier column, the next row begins - whatever the heights:
    // a cell centred in height, a cell over several rows, lines that stand staggered from cell to cell, a bracket set
    // in tall glyphs that reaches up into the row above. What a pass writes in one of its own columns is one cell. A
    // figure is never a cell. The passes are counted over the layout columns, where bullets belong to the text beside
    // them: a list in the middle one of three layout columns has stream cross from bullet to text in every item
    if b_.len() == 1 && r_.len() > 1 && !blocks.iter().any(|b| b.r().frame.is_some()) {
        let rows = passes(blocks, k_, &[], &[]);
        if rows.len() > 1 {
            return vec![Part::Table(table_of_rows(rows, true))];
        }
    }
    // a row with cells over several lines, which stream writes line by line across the row, and cells on one line that
    // stand centred in height between them: »train« over »steps« and »N« in between (the head of table 3) - each column
    // is one cell, read from the top. Numbers above each other are each their own row, and what stands in between them
    // is a group's name (»(B)« level with »16« and »32«)
    if b_.len() == 1 && r_.len() > 1 && r_.iter().all(|k| k.iter().all(|b| b.r().frame.is_none() && b.r().boxes.len() == 1)) {
        let stacks: Vec<&Vec<Blk>> = r_.iter().filter(|k| k.len() > 1).collect();
        let simple: Vec<Blk> = r_.iter().filter(|k| k.len() == 1).map(|k| k[0].clone()).collect();
        let baseline: Vec<f64> = stacks.iter().flat_map(|k| k.iter().map(|b| b.r().boxes[0].baseline())).collect();
        let first_line = |b: &Blk| b.r().boxes[0].baseline();
        // one block per line
        if !stacks.is_empty() && !simple.is_empty()
            && simple.iter().all(|b| py::min_of(baseline.iter().copied()) <= first_line(b) && first_line(b) <= py::max_of(baseline.iter().copied()))
            && simple.iter().any(|b| in_middle(b, &baseline))
            && stacks.iter().all(|k| k.iter().map(|b| b.r().boxes[0].line_id()).collect::<HashSet<_>>().len() == k.len()) {
            if !stacks.iter().any(|k| k.iter().all(|b| b.r().boxes[0].r().words.iter().all(|w| numeric(&w.r())))) {
                let cells: Vec<Blk> = r_.iter().map(|k| block_of(turned_in_stream(py::sorted_by_key(boxes_in(k), |x| -x.baseline())))).collect();
                return vec![Part::Row(Row::new(cells))];
            }
            // numbers above each other are each their own row, and what stands in between them stands in the
            // first of them (»(D)« level with four rows, where »0.2« and »0.0« stand on one each)
            let mut members: Vec<Blk> = stacks.iter().flat_map(|k| k.iter().cloned()).collect();
            members.extend(simple.iter().filter(|b| !in_middle(b, &baseline)).cloned());
            let mut rows = bands_of(&members);
            rows[0].extend(simple.iter().filter(|b| in_middle(b, &baseline)).cloned());
            return rows.into_iter().map(|r| Part::Row(Row::new(py::sorted_by_key(r, |b| b.x())))).collect();
        }
    }
    // one cut at a time, where stream writes the fewest pairs against: a figure beside a table is separated from the
    // table before the table's own columns are split
    let c: &[Vec<Blk>] = if k_.len() > 1 { k_ } else { &r_ };
    let cuts = py::min_by_key(1..c.len(), |&i| inverted(&[flat(&c[..i]), flat(&c[i..])])).expect("min() arg is an empty sequence");
    let mut out = regions_of(&flat(&c[..cuts]), verticals, horizontals, false);
    out.extend(regions_of(&flat(&c[cuts..]), verticals, horizontals, false));
    out
}

/// The charts among the bands B: the first band of each -> (the index of its row of labels, the row).
pub fn chart_rows(b_: &[Vec<Blk>], horizontals: &[Rule], by_y: &[Rule]) -> IndexMap<usize, (usize, Vec<Blk>)> {
    // a chart's values stand each in a column of the row of labels under them, at heights that are the values, not
    // rows: the days of absence over the years, two bars to a year - »5.0« and »4.1« over »2018«, »6.8« and »4.3« over
    // »2019« - whose heights put »7.4« of 2022 first and »2.7« of 2020 last when the bands were read as rows. The bands
    // over the row of labels whose blocks are each a value - a number on one line - that stands over one of its labels,
    // within the middles of the gutters on either side, are rows only where a column holds them together: a column with
    // a block in every band, as a table's first column holds its rows. Where none does, the bands and the row under
    // them are read column by column, each column from the top: the values with their label. The row of labels is the
    // last of them: what stands under it is not in its columns. Values, not text: a list's items and a table's rows
    // have their text beside them (the bullets and their items). Over a label: the values of the panel beside three
    // ring charts stand to the right of their last label, not in its column. And the lowest row of labels first: the
    // bands of a stack of bars that stand on one height are values too, not the row of labels - »68.00 | 66.01« over
    // »0.24 | 0.22«, over the years. And where the page draws the bands as rows - a rule between each band and the
    // next, across it (ruled_under) - they are rows, also where no column holds them: a table's borders weigh more than
    // the distances. The times of a timetable stand in rows ruled under each stop, and where a bus passes a stop
    // without stopping its cell holds a drawn mark and no text, so that none of its columns has a time in every row:
    // the lower timetable stood as a chart's values over the times of its last row, read column by column, each time
    // tied to no stop. A chart's values stand at their own heights, not between rules drawn across the bands the first
    // band -> (the index of the row of labels, the row)
    let mut charts: IndexMap<usize, (usize, Vec<Blk>)> = IndexMap::default();
    let mut end = b_.len();
    for j in (0..b_.len()).rev() {
        let band = &b_[j];
        let n_ = columns_of(band, false).len();
        if n_ < 2 || j >= end || !band.iter().all(plain) {
            continue;
        }
        let mut i = j;
        while i > 0 && b_[i - 1].iter().all(|b| plain(b) && value(b) && slot_of(b, band).is_some()) {
            i -= 1;
        }
        if j - i < 2 || j + 1 < b_.len() && b_[j + 1].iter().all(|b| plain(b) && slot_of(b, band).is_some()) {
            continue;
        }
        if (0..n_).any(|s| b_[i..j].iter().all(|bd| bd.iter().any(|b| slot_of(b, band) == Some(s))))
            || (i..j).all(|k| ruled_under(&b_[k], &b_[k + 1], by_y, horizontals)) {
            continue;
        }
        charts.insert(i, (j, band.clone()));
        end = i;
    }
    charts
}

/// The band is the row of a table's totals: nothing but amounts and their currency signs, each within one of the
/// columns of the table over it (its bands and their gutters) and none in the first, with a rule right over it, under
/// the table's last row, and a rule right under it - »$ 16,300 | $ 16,326 | $ 4,156 | …« between two rules, with no name
/// beside it. Years between two rules are a head, »2014« and »2014/2013«. The table has two rows with gutters or more.
fn total_row(bands: &[Vec<Blk>], gutters: &[G2], band: &[Blk], horizontals: &[Rule]) -> bool {
    let years = |t: &str| t.split(['/', '-', '–']).all(crate::tables::year);
    let sum = |b: &Blk| {
        let r = b.r();
        r.frame.is_none() && !r.boxes.is_empty() && !r.footer && !r.header && r.boxes.iter().all(|x| x.r().words.iter().all(|w| {
            let t = &w.r().text;
            crate::tables::currency(t) || t.chars().any(unicode::isdigit) && !t.chars().any(unicode::isalpha) && !years(t)
        }))
    };
    if band.is_empty() || gutters.is_empty() || !band.iter().all(sum) || !band.iter().any(|b| b.r().boxes.iter().any(|x| x.r().words.iter().any(|w| w.r().text.chars().any(unicode::isdigit))))
        || bands.iter().filter(|bd| !gut(bd).is_empty()).count() < 2 || min_x(band) < py::min_of(gutters.iter().map(|g| g.0)) {
        return false;
    }
    // the gap between the currency signs of a column and its amounts is no gutter between columns: the total's sign
    // stands in one text with its amount, »$ 13,436« under »$ | 1,170«
    let sign = |g: &G2| {
        let from = py::max_of(gutters.iter().filter(|o| o.1 <= g.0).map(|o| o.1).chain([f64::NEG_INFINITY]));
        let mut column = bands.iter().flatten().filter(|b| b.x() >= from && b.rt() <= g.0).peekable();
        column.peek().is_some() && column.all(|b| b.r().boxes.iter().all(|x| x.r().words.iter().all(|w| crate::tables::currency(&w.r().text))))
    };
    if crosses(band, &gutters.iter().filter(|g| !sign(g)).cloned().collect::<Vec<_>>()) {
        return false;
    }
    let (x0, x1, lh) = (min_x(band), max_r(band), max_lh(band));
    let (top, bottom) = (py::max_of(band.iter().map(|b| b.top())), py::min_of(band.iter().map(|b| b.bottom())));
    let last = py::min_of(bands.last().unwrap().iter().map(|b| b.bottom()));
    // a rule drawn in pieces, one under each column, is each of them
    let ruled = |lo: f64, hi: f64| band.iter().all(|b| horizontals.iter().any(|&(y, a, c)| lo <= y && y <= hi && overlaps(a, c, b.x(), b.rt()))) && x0 < x1;
    ruled(top - lh / 2.0, last + lh / 2.0) && last - top <= HALFWAY * lh && ruled(bottom - lh, bottom + lh / 10.0)
}

/// The bands B in groups of consecutive bands that share a gutter, each [its bands, their gutters, the last
/// band's columns], with the bands of a chart (chart_rows) in a group of their own, and chart_of: the place of a
/// chart's group -> its row of labels.
pub fn band_groups(b_: &[Vec<Blk>], charts: &IndexMap<usize, (usize, Vec<Blk>)>, blocks: &[Blk], verticals: &[Rule], horizontals: &[Rule], by_y: &[Rule])
                   -> (Vec<Group>, HashMap<usize, Vec<Blk>>) {
    // the place of a chart's group in groups -> its row of labels
    let mut chart_of: HashMap<usize, Vec<Blk>> = HashMap::default();
    // consecutive bands sharing a gutter: [bands, their gutters, the last band's columns]
    let mut groups: Vec<Group> = vec![];
    // the style of the running text: the one most letters of the region's paragraphs are set in, each a block of two
    // lines or more alone in its band (ruled_heading)
    let paragraphs: Vec<Blk> = b_.iter().filter(|bd| bd.len() == 1 && bd[0].r().boxes.len() > 1).map(|bd| bd[0].clone()).collect();
    let text = most_letters(&paragraphs);
    for (n, band) in b_.iter().enumerate() {
        if charts.iter().any(|(&i, (j, _))| i < n && n <= *j) {
            groups.last_mut().unwrap().bands.push(band.clone());
            continue;
        }
        let kb = columns_of(band, false);
        let gg = gutters_of(&kb);
        if let Some((_, row)) = charts.get(&n) {
            groups.push(Group { bands: vec![band.clone()], gutters: gg, cols: kb, ruled: false });
            chart_of.insert(groups.len() - 1, row.clone());
            continue;
        }
        let mut has_g = !groups.is_empty();
        if has_g && (separated(groups.last().unwrap().bands.last().unwrap(), band, verticals, horizontals) || chart_of.contains_key(&(groups.len() - 1))) {
            has_g = false;
        }
        // a heading in the table's first column between the head of a table and its rows - the band over it stands in
        // the columns of the band under it: the two share a gutter, and a gutter of it is one of theirs, not several;
        // none of its cells stands across one of theirs nor theirs across one of its, and a cell of it stands over one
        // of theirs - is measured against the rows it heads too, not against the head alone: »Langfristige
        // Vermögenswerte« under the head »Mio. € | 31.12.2025 | Stufe 1 | …«, which is set smaller than the body, and
        // the first name of the qualification matrix, »Hessa Sultan«, under its head in 5.5 pt. Not each cell, nor each
        // gutter: a head has columns the row under it leaves empty - the matrix's last three under »Al Jaber« - and a
        // row has columns without a head - the unit under »Dividendenentwicklung | 2025 | 2024 | …«. A running head
        // over a table stands across its columns, its one gutter over several of theirs (»Konzernabschluss | Anhang«),
        // or its parts stand over none of them (over »absolut | in %«); the tabs of a page's navigation stand over a
        // row whose first cell reaches across three of their gutters. A title centred over the rows stands between the
        // head and them as well: »Current prices (EUR billions)« under the head of table 2.1 in its drawn grid, whose
        // rows stood as a table of their own with one column more than the head, the column of their names - inside
        // their edges: a heading at their left edge as wide as their first row is no title over them (»18.2
        // Transactions with associates and joint ventures« over its list, under the footnote of the table above) - and
        // over a row of values, most of its cells without letters: a figure's caption centred under it in a layout
        // column stands between paragraphs side by side and captions side by side. The rows it heads are the first band
        // with gutters under it, also under a second heading (»Aktiva« over »Langfristige Vermögenswerte«, with a rule
        // between them) through headings under it
        let under: Vec<Vec<Blk>> = b_[n + 1..].iter().find(|bd| !gut(bd).is_empty()).map(|bd| vec![bd.clone()]).unwrap_or_default();
        // the head is the group's last band with gutters, also over a heading already in the group: »Algeria« under
        // »Africa« under the head »Companies | City | % capital … | Capital«
        let g_snapshot: Option<Group> = if has_g { groups.last().cloned() } else { None };
        let g = g_snapshot.as_ref();
        let head: Option<Vec<Blk>> = g.and_then(|g| g.bands.iter().rev().find(|bd| !gut(bd).is_empty()).cloned());
        let between = match (g, &head) {
            (Some(g), Some(head)) => gg.is_empty() && !g.gutters.is_empty() && !under.is_empty() && !head.is_empty()
                && (!crosses(band, &g.gutters) || title_over(&under, band) || first_heading(&under, band, head, verticals))
                && in_columns_of(head, &under[0], g.bands.iter().filter(|bd| !gut(bd).is_empty()).count() == 1),
            _ => false,
        };
        // and where the head is the group's only band with gutters, a heading in the table's first column between it
        // and the rows stands in the table whatever its size: a table with one row is no table, and the head belongs to
        // the rows in its columns - »Africa« in 9.25 pt between the head in 7.5 pt and the rows of the African
        // companies. The first column is the rows' - »Americas« is wider than »Companies« over it. A title over the
        // table under the page's running head reaches past it: »VORSTANDSVERGÜTUNGSSYSTEM 2025« under »Corporate
        // Governance | Vergütungsbericht 2025«, over »Bestandteil | Ausgestaltung | …«. And stream writes the head
        // after the rows: the head of the company lists comes after their rows, with the page's running head, while
        // what stream writes before the heading over the rows ends what stands above it - »Ja | Nej«, the answer to the
        // question over it, over »6. Fortrydelsesret«, and the page's head »Ejendommen: … | Dato: …« over »Køber«
        let alone = between && g.unwrap().bands.iter().filter(|bd| !gut(bd).is_empty()).count() == 1
            && max_r(band) <= py::min_of(gut(&under[0]).iter().map(|t| t.0)) && written_after(head.as_ref().unwrap(), &under);
        // a band that stands within the cell drawn around a block of the group, over several rows (drawn_cell), is in
        // that cell, whatever its gutters: the items of a list in the summary drawn over the three rows of »Strategy«,
        // »– | Physical risks: …«, whose gutter after the dash is none of the table's, and the paragraph under them
        let gl = groups.len();
        if let Some(g) = g {
            if !g.gutters.is_empty() && !band.is_empty() && in_drawn(band, &g.bands, blocks, horizontals) {
                groups[gl - 1].bands.push(band.clone());
                continue;
            }
            if !gg.is_empty() && !g.gutters.is_empty()
                && (shares(&g.cols, &kb) && !after_line(b_, n, band, g, verticals, horizontals) || in_table(band, g, &gg, &kb)
                    || head.as_ref().is_some_and(|h| heads_table(n, b_, g, h))) {
                let last = &mut groups[gl - 1];
                last.bands.push(band.clone());
                last.gutters = merge(&last.gutters, &gg);
                last.cols = kb;
                continue;
            }
            if total_row(&g.bands, &g.gutters, band, horizontals) {
                let last = &mut groups[gl - 1];
                last.bands.push(band.clone());
                last.gutters = if gg.is_empty() { g.gutters.clone() } else { merge(&g.gutters, &gg) };
                continue;
            }
            if !gg.is_empty() && !g.gutters.is_empty() && between_rows(b_, n, band, g, verticals, horizontals) {
                let last = &mut groups[gl - 1];
                last.bands.push(band.clone());
                last.gutters = merge(&last.gutters, &gg);
                continue;
            }
            if gg.is_empty() && !g.gutters.is_empty() && next_line(band, g) {
                let lb = g.bands.len() - 1;
                let new: Vec<Blk> = g.bands[lb].iter().map(|c| {
                    if band.iter().any(|b| identical(b.r().shifted.as_ref(), Some(c))) {
                        let mut bs = c.r().boxes.clone();
                        for b in band {
                            if identical(b.r().shifted.as_ref(), Some(c)) {
                                bs.extend(b.r().boxes.iter().cloned());
                            }
                        }
                        replaced(c, bs)
                    } else {
                        c.clone()
                    }
                }).collect();
                groups[gl - 1].bands[lb] = new;
                continue;
            }
            if gg.is_empty() && !g.gutters.is_empty() && (alone || {
                let mut others: Vec<Vec<Blk>> = vec![g.bands.last().unwrap().clone()];
                if between {
                    others.extend(under.iter().cloned());
                }
                title(band, &g.gutters, &others)
            } || between && first_heading(&under, band, head.as_ref().unwrap(), verticals) && {
                let mut others: Vec<Vec<Blk>> = vec![g.bands.last().unwrap().clone()];
                others.extend(under.iter().cloned());
                sizes(&[band.to_vec()]).is_subset(&sizes(&others))
            } || !under.is_empty() && {
                let mut all: Vec<Vec<Blk>> = g.bands.clone();
                all.extend(under.iter().cloned());
                over_run(band, &merge(&g.gutters, &gut(&under[0])), &all)
            } || lone_head(b_, n, band, Some(g), &gg, head.as_ref(), horizontals, by_y)
                || ruled_heading(b_, n, band, g, &gg, text.as_ref(), verticals, horizontals, by_y)) {
                groups[gl - 1].bands.push(band.clone());
                continue;
            }
            // a line that ends before the table begins is no title row of it: »Første tabel:« at the page's margin over a
            // table set in its middle. The table is this band and the bands under it that go on sharing a gutter
            let titled = title(&g.bands[0], &gg, &[band.clone()]) && {
                let (mut x0, mut x1, mut last) = (min_x(band), max_r(band), kb.clone());
                for bd in b_[n + 1..].iter().take_while(|bd| !gut(bd).is_empty()) {
                    let cols = columns_of(bd, false);
                    if !shares(&last, &cols) {
                        break;
                    }
                    (x0, x1, last) = (py::min(x0, min_x(bd)), py::max(x1, max_r(bd)), cols);
                }
                overlaps(min_x(&g.bands[0]), max_r(&g.bands[0]), x0, x1)
            };
            if !gg.is_empty() && g.gutters.is_empty() && g.bands.len() == 1 && (titled || !head_rules(band, &g.bands[0], blocks, horizontals).is_empty()) {
                let last = &mut groups[gl - 1];
                last.bands.push(band.clone());
                last.gutters = gg.clone();
                last.cols = kb;
                last.ruled = !titled;
                continue;
            }
        }
        groups.push(Group { bands: vec![band.clone()], gutters: gg, cols: kb, ruled: false });
    }
    (groups, chart_of)
}

/// The groups (band_groups), each without the bands at its ends that are no rows of its table - the bands
/// after its last row, a title row over it, the page's footer and running head - which stand as groups of their
/// own, and split at a title between two of its parts that are each a table: the groups as [bands, gutters], and
/// chart_of by their new places.
pub fn trimmed_groups(groups: Vec<Group>, chart_of: &HashMap<usize, Vec<Blk>>, blocks: &[Blk], verticals: &[Rule], horizontals: &[Rule])
                      -> (Vec<Group>, HashMap<usize, Vec<Blk>>) {
    let mut new: Vec<Group> = vec![];
    // chart_of, by the place in new
    let mut charted: HashMap<usize, Vec<Blk>> = HashMap::default();
    let group = |bands: Vec<Vec<Blk>>, gutters: Vec<G2>| Group { bands, gutters, cols: vec![], ruled: false };
    for (k, grp) in groups.into_iter().enumerate() {
        let (mut bands, gg, ruled) = (grp.bands, grp.gutters, grp.ruled);
        if let Some(row) = chart_of.get(&k) {
            charted.insert(new.len(), row.clone());
            new.push(group(bands, gg));
            continue;
        }
        let (mut in_front, mut tail): (Vec<Vec<Blk>>, Vec<Vec<Blk>>) = (vec![], vec![]);
        if !gg.is_empty() {
            // a band without a gutter after the table's last row is not a title row - unless it stands in the table's
            // grid: a vertical rule in one of the table's gutters goes the band's whole height, and a rule at the same
            // x the whole height of the table's last row with gutters, and then it is a row with empty cells
            // (»Effektiviseringer: …«). A frame around a box under the table does not go through its rows
            let last_one = bands.iter().rev().find(|bd| !gut(bd).is_empty()).unwrap_or(&bands[0]).clone();
            while bands.len() > 1 && gut(bands.last().unwrap()).is_empty()
                && rules_in(bands.last().unwrap(), &gg, verticals).is_disjoint(&rules_in(&last_one, &gg, verticals))
                && !in_drawn(bands.last().unwrap(), &bands[..bands.len() - 1], blocks, horizontals)
                && !total_row(&bands[..bands.len() - 1], &gg, bands.last().unwrap(), horizontals) {
                tail.insert(0, bands.pop().unwrap());
            }
            // but the paragraphs of a list's last item go on in it: the bands under the list's last row - its marker
            // alone and its text - that begin at the edge the item's text begins at, no farther under the band over
            // them than the list's rows stand apart - down to an item, or to a band at the items' text, not to a
            // heading between two runs of items - where the page's text under them begins out of that edge, at a margin
            // the items' text does not reach: »Der skal være tale om en aftale …« under item »f.«, over »Ved tvivl om
            // …« at the margin. A list has two items, their markers of one kind (write::marker_kind) - a numbered
            // heading over a table is no list, and the table no paragraph of it (»15. Prioritetsgæld«). A head set over
            // a table's columns, in from the items' text, is none (»Years ended December 31« under the bullets), nor is
            // a schedule set apart under a contents list whose entries stand one to a line. Where nothing but the
            // page's footer stands under them, the text over the list shows where the page's text begins: the paragraph
            // over the steps begins out of the edge, and the note in italics under the last step is the step's; the
            // text over »5. Abonnementer« begins at the items' text, and the paragraphs under »6. Andet« stand apart
            if !tail.is_empty() {
                let lone = |b: &Blk| -> Option<u8> {
                    let r = b.r();
                    (r.boxes.len() == 1 && r.boxes[0].r().words.len() == 1 && crate::write::list_marker(&r.boxes[0].r().words[0]))
                        .then(|| crate::write::marker_kind(&r.boxes[0].r().words[0]))
                };
                let first = |bd: &[Blk]| py::min_by_key(bd.iter(), |b| b.x()).cloned();
                let mut row = last_one.clone();
                row.sort_by(|a, b| a.x().total_cmp(&b.x()));
                let kind = (row.len() == 2).then(|| lone(&row[0])).flatten();
                let items = bands.iter().filter(|bd| !gut(bd).is_empty() && first(bd).and_then(|b| lone(&b)).is_some_and(|k| Some(k) == kind)).count();
                if kind.is_some() && items >= 2 {
                    let (edge, tol) = (row[1].x(), max_lh(&row[1..]) / 2.0);
                    // how far the list's rows stand apart: the steps down to an item's row or to a band at the items'
                    // text, not to a heading set between two runs of items (»CHAPTER IX«)
                    let at_edge = |bd: &[Blk]| (min_x(bd) - edge).abs() <= tol;
                    let apart = py::max_of((0..bands.len() - 1)
                        .filter(|&i| !gut(&bands[i + 1]).is_empty() || at_edge(&bands[i + 1]))
                        .map(|i| distance(&bands[i], &bands[i + 1])));
                    let mut n = 0;
                    while n < tail.len() && at_edge(&tail[n])
                        && distance(if n == 0 { bands.last().unwrap() } else { &tail[n - 1] }, &tail[n]) <= apart + tol {
                        n += 1;
                    }
                    if n > 0 {
                        let low = py::min_of(tail[..n].iter().flat_map(|bd| bd.iter().map(|b| b.bottom())));
                        let (x0, x1) = (row[0].x(), max_r(&row));
                        let text = |b: &&Blk| !b.r().footer && !b.r().header && overlaps(b.x(), b.rt(), x0, x1);
                        let high = py::max_of(bands[0].iter().map(|b| b.top()));
                        let under = if n < tail.len() {
                            Some(min_x(&tail[n]))
                        } else {
                            blocks.iter().filter(text).filter(|b| b.top() < low)
                                .max_by(|a, b| a.top().total_cmp(&b.top()))
                                .or_else(|| blocks.iter().filter(text).filter(|b| b.bottom() > high)
                                    .min_by(|a, b| a.bottom().total_cmp(&b.bottom())))
                                .map(|b| b.x())
                        };
                        if under.is_some_and(|x| x < edge - tol) {
                            bands.extend(tail.drain(..n));
                        }
                    }
                }
            }
            // nor is a last band that stands farther below the band before it than any two of the group's bands stand
            // apart, and that stream writes before everything else in the group - the page's footer under a table,
            // which stream writes first and whose parts share a gutter with the table by chance. Geometry and stream
            // both say it: a totals row with more air above it is written after the rows. Nor is the page's footer,
            // wherever it stands from the band before it (read_page): a group of two bands has no other two to hold the
            // air up against - a paragraph in two layout columns and the page number with the running title under it -
            // and a heading in the table can have the most air above it (»Note 17 – Monetary policy lending«, where the
            // layout columns above it were read as rows)
            let before = tail.len();
            let nb = bands.len();
            if nb > 1 && bands[nb - 1].iter().all(|b| b.r().footer) {
                // a footer of several lines, each a band, is all of it no row: »香港統計數字一覽 2025 年版 | 13 | Hong Kong in
                // Figures 2025 Edition« over »香港特別行政區 政府統計處 | Census and Statistics Department, Hong Kong Special
                // Administrative Region«
                while bands.len() > 1 && bands[bands.len() - 1].iter().all(|b| b.r().footer) {
                    tail.insert(0, bands.pop().unwrap());
                }
            } else if nb > 2 && !band_written(&bands[nb - 1]).is_empty() && bands[..nb - 1].iter().any(|bd| !band_written(bd).is_empty())
                && distance(&bands[nb - 2], &bands[nb - 1]) > py::max_of((0..nb - 2).map(|i| distance(&bands[i], &bands[i + 1])))
                && band_written(&bands[nb - 1]).into_iter().max().unwrap() < bands[..nb - 1].iter().flat_map(|bd| band_written(bd)).min().unwrap() {
                tail.insert(0, bands.pop().unwrap());
            }
            // and without the footer, the bands without a gutter left between the table's last row and the footer are a
            // tail too, where the first of them stands into a gutter of that row - the table's note, which runs from
            // the first column into the gutter before the values, then the heading »17. Equity« and two paragraphs over
            // »156 | Consolidated Financial Statements of the Nestlé Group 2025«. What stands within the columns goes
            // on in them: the last lines of the last cell, »Nestlé Policy Against Discrimination …«, and the second
            // paragraph of note 33's left column under the two paragraphs side by side, and the last box of an org
            // chart under the box over it
            if tail.len() > before && bands.len() > 1 && gut(bands.last().unwrap()).is_empty() {
                let row = (0..bands.len()).rev().find(|&i| !gut(&bands[i]).is_empty());
                if let Some(row) = row {
                    if bands[row + 1].iter().any(|b| stands_into(b, &bands, row)) {
                        let moved: Vec<Vec<Blk>> = bands.drain(row + 1..).collect();
                        tail.splice(0..0, moved);
                    }
                }
            }
            // nor is the page's running head the table's first row (read_page): the date, the page number and the
            // number of the law over the two layout columns of its text
            if bands.len() > 1 && bands[0].iter().all(|b| b.r().header) {
                in_front.push(bands.remove(0));
            }
            // a title row over the table stands at the table's row spacing - if the table has only one row, at most
            // WIDE line heights above it (»Sagsnr.: 1234567890« over »Ejendommen: … | Dato: …«)
            else if bands.len() > 1 && gut(&bands[0]).is_empty() {
                // the air around the rule over a total alone, one value in the last row, is none of the row spacing:
                // »follows (in thousands):«, the end of the sentence over the years, stood as their first row
                let total = |i: usize| gut(&bands[i]).is_empty() && total_row(&bands[..i], &gg, &bands[i], horizontals);
                let dists: Vec<f64> = (1..bands.len() - 1).filter(|&i| !total(i + 1)).map(|i| distance(&bands[i], &bands[i + 1])).collect();
                let boundary = if dists.is_empty() { WIDE * max_lh(&bands[0]) } else { py::max_of(dists) };
                // a group head over a run of the table's columns is the table's (group_head), at whatever distance -
                // over rows: over one band and nothing else it is no table's, and one band is none. A head that joined
                // the band on its rule alone (band_groups) and heads no run of the table's columns stands in front of
                // it: the heads of »Valuation and Qualifying Accounts« under »Additions«, whose rows stand apart from
                // them under »December 31, 2006« and »Deferred Taxes«, were a table of heads cut off after their
                // fourth, and the years under »As of December 31, 2014 for the Years ending December 31,« a line cut in
                // two. A title stands as before.
                let trim = if bands.len() > 2 && group_head(&bands, blocks, horizontals) {
                    false
                } else {
                    ruled || distance(&bands[0], &bands[1]) > boundary
                };
                if trim {
                    in_front.push(bands.remove(0));
                }
            }
        }
        // a title centred over the table, across its gutters, between two of its parts that are each a table - two
        // bands with gutters or more - whose rows stream writes the one under the title before the one over it, ends
        // the table above it and stands over the one under it: »Absence due to illness« centred over the pairs of bars
        // of the absence, which stream writes before the bars of »Work satisfaction« over it, and whose values went
        // into the columns of the satisfaction. Each part is a group of its own, and the title stands between them.
        // Sections that stream writes from the top are sections of one table: the rows under »Single models on test«
        // stand in the columns of SQuAD 2.0, and a table of their own would lose them - unless the two parts are two
        // tables (tables_apart): »The following table compares domain names ending in .com and .net …«, centred over
        // the table by its width, with air over and under it, stood between the revenues' columns of years and changes
        // and the domain names' head and columns, set elsewhere, and the revenues stood in the domain names' table,
        // with empty slots between their values. The rows under »Single models on test« open with a model's name, no
        // head; the entry »4.4 Confidentiality of tenders: what information and under what« of a table of contents goes
        // on in the line under it, no farther from it than a line. A part with one row is a row of the table, not a
        // table with one row, and a heading over a list stands at the left, across the gutter after the dashes, and is
        // no title over the table (»Réduction/Restauration«) the places of the bands with gutters
        let gutters_at: Vec<usize> = (0..bands.len()).filter(|&k| !gut(&bands[k]).is_empty()).collect();
        let with_gutters: Vec<Vec<Blk>> = gutters_at.iter().map(|&k| bands[k].clone()).collect();
        // (the titles over a part, the part, whether the titles open a table of their own)
        let mut pieces: Vec<(Vec<Vec<Blk>>, Vec<Vec<Blk>>, bool)> = vec![(vec![], vec![], false)];
        for (i, bd) in bands.iter().enumerate() {
            if opens_table(&bands, i) {
                pieces.push((vec![bd.clone()], vec![], true));
            } else if pieces.last().unwrap().2 && pieces.last().unwrap().1.is_empty() && gut(bd).is_empty() {
                pieces.last_mut().unwrap().0.push(bd.clone());
            } else if !with_gutters.is_empty() && gutters_at[0] < i && i < gutters_at[gutters_at.len() - 1] && gut(bd).is_empty()
                && crosses(bd, &gg) && centred(bd, &with_gutters) {
                if !pieces.last().unwrap().1.is_empty() {
                    pieces.push((vec![], vec![], false));
                }
                pieces.last_mut().unwrap().0.push(bd.clone());
            } else {
                pieces.last_mut().unwrap().1.push(bd.clone());
            }
        }
        let mut middle: Vec<Vec<Vec<Blk>>> = vec![vec![]];
        for (k, (titles, d, opens)) in pieces.into_iter().enumerate() {
            let m = middle.last().unwrap();
            let opens = opens && stands_alone(m, &d, verticals, horizontals) && stands_alone(&d, m, verticals, horizontals);
            if k > 0 && count_rows(m) > 1 && count_rows(&d) > 1 && (opens || rows_apart(m, &d) || tables_apart(m, &titles, &d)) {
                for t in titles {
                    middle.push(vec![t]);
                }
                middle.push(d);
            } else {
                let m = middle.last_mut().unwrap();
                m.extend(titles);
                m.extend(d);
            }
        }
        let one = middle.len() == 1;
        let middle: Vec<Group> = middle.into_iter().filter(|d| !d.is_empty()).map(|d| {
            let gs = if one { gg.clone() } else { merged_gutters(&d) };
            group(d, gs)
        }).collect();
        new.extend(in_front.into_iter().map(|f| group(vec![f], vec![])));
        new.extend(middle);
        new.extend(tail.into_iter().map(|h| group(vec![h], vec![])));
    }
    (new, charted)
}

/// Returns the groups (trimmed_groups) after merging: a group that continues the table above it (is_table_continuation)
/// is merged with that table's group, together with the groups between the two, text lines without gutters. »Other
/// Data:«, »December 31, 2008« and »Net earnings per share of common stock:« are headings within a table. Without the
/// merge the rows below such a heading are a table without column headings. The heading can also be the first band of
/// the lower group.
///
/// They are not merged when tables_of would divide the combined group between the last row of the upper group and the
/// first row of the lower one, or when the combined group would not give fewer tables of two rows or more than the two
/// groups give separately. When tables_of would divide it immediately below the upper group, the lines between the two
/// are merged with the lower group: »Public schools« below the rule that ends a table header is the first row of the
/// table below the rule.
///
/// Also returns chart_of with the new indexes of the groups. A chart group is never merged with a table.
fn merge_table_continuations(groups: Vec<Group>, chart_of: &HashMap<usize, Vec<Blk>>, verticals: &[Rule], horizontals: &[Rule]) -> (Vec<Group>, HashMap<usize, Vec<Blk>>) {
    let mut by_y: Vec<Rule> = horizontals.to_vec();
    by_y.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    let bands = |gs: &[Group]| -> Vec<Vec<Blk>> { gs.iter().flat_map(|g| g.bands.clone()).collect() };
    let several = |ts: &[Vec<Vec<Blk>>]| ts.iter().filter(|t| count_rows(t) > 1).count().max(1);
    // the index of the first band after a division of the combined group between the last row of a and the first row of
    // b, if tables_of divides it there, and whether the combined group is fewer tables than a and b are separately
    let merged_tables = |a: &Group, lines: &[Group], b: &Group| -> (Option<usize>, bool) {
        let lower = [bands(lines), b.bands.clone()].concat();
        let last = a.bands.iter().rposition(|bd| !gut(bd).is_empty()).unwrap_or(0);
        let first = a.bands.len() + lower.iter().position(|bd| !gut(bd).is_empty()).unwrap_or(0);
        let merged = tables_of(&[a.bands.clone(), lower].concat(), &by_y, horizontals);
        let mut end = 0;
        let division = merged.iter().map(|t| { end += t.len(); end }).find(|&e| last < e && e <= first);
        (division, several(&merged) < several(&tables_of(&a.bands, &by_y, horizontals)) + several(&tables_of(&b.bands, &by_y, horizontals)))
    };
    let mut out: Vec<Group> = vec![];
    let mut charted: HashMap<usize, Vec<Blk>> = HashMap::default();
    for (k, mut g) in groups.into_iter().enumerate() {
        if let Some(row) = chart_of.get(&k) {
            charted.insert(out.len(), row.clone());
            out.push(g);
            continue;
        }
        let over = if g.gutters.is_empty() { None } else { (0..out.len()).rev().find(|&i| !out[i].gutters.is_empty()) };
        match over {
            Some(i) if !charted.contains_key(&i) && is_table_continuation(&out[i], &out[i + 1..], &g, verticals, horizontals, false) => {
                match merged_tables(&out[i], &out[i + 1..], &g) {
                    (None, true) => {
                        let lines: Vec<Group> = out.drain(i + 1..).collect();
                        let a = out.last_mut().unwrap();
                        a.bands.extend(bands(&lines));
                        a.gutters = merge(&a.gutters, &g.gutters);
                        a.bands.extend(g.bands);
                        a.cols = g.cols;
                    }
                    (Some(n), _) if n == out[i].bands.len() => {
                        let lines: Vec<Group> = out.drain(i + 1..).collect();
                        g.bands = [bands(&lines), g.bands].concat();
                        out.push(g);
                    }
                    _ => out.push(g),
                }
            }
            _ => out.push(g),
        }
    }
    (out, charted)
}

/// Returns whether the rows of b continue the table a. `lines` are the groups between the two, if any. A row is a band
/// with a gutter. `formed` is true after the rows and column headings of the page's tables are identified
/// (tables_continued); more cases qualify then, and they are listed last. Without `formed`, all of these conditions hold:
///
/// - a has at least two rows. Its last row has an amount, and so does the first row of b, which is then taken for a
///   row of data and not for a header row. An amount is a line of text in a cell that has a digit or a dash and no
///   letters, is not a year and does not end with a full stop, as an item number does (»118.«). A word with a currency
///   symbol is not checked for letters: »Cdn$ 13,315« is an amount.
/// - The amounts of a and b end at the same x positions, within the glyph height of b. A number at the left edge of its
///   row, in the label columns, is a label (»30-34«) and is not compared. Nor is the number of columns: a currency
///   symbol separated from its amount in some of the rows is a separate column there. Either the amounts of each part
///   end at two such positions or more, or all of these hold: the left edges of the label columns are equal within the
///   glyph height of b, each band between the parts is a single line that begins in the label columns of a or at most
///   one glyph height to the left of them, and in_columns finds no columns of text in the two parts together. The
///   reason is that separate tables with one column of amounts each often end at the same margin.
/// - The label columns (label_columns) of the two parts overlap horizontally, and those of each part have letters or
///   contain only years. Apart from the case above, their left edges are not compared: one part can have unindented
///   rows, and the other only indented ones.
/// - Each band between the parts is one block with letters, or with only years, and begins to the left of the right edge
///   of the label columns: »LIABILITIES AND STOCKHOLDERS' EQUITY« can be centred over them. A block of several lines
///   ends to the left of all amounts, because a paragraph between two tables is as wide as the tables. The block does
///   not begin with a list marker (list_marker), as the note »(a) …« below a table and the heading »19. …« above one
///   do. A band of b above its first row has the same position and no list marker either: a year above the amounts of b
///   is a column heading, and b is a separate table.
/// - The rules above or below the text between the parts do not close one frame and open another (separated). Only the
///   horizontal rules that overlap this text horizontally count, because the double rules below the totals of a table
///   are below its amounts alone. When there is no text between the parts, the extent of the label columns is used.
/// - The extraction order does not show two separate tables (rows_apart), and neither does the text between the parts
///   (tables_apart).
/// - Neither part is text in layout columns, which is read column by column (in_columns, in_turn), unless its rows are
///   read row by row (row_by_row).
///
/// With `formed`, horizontal rules can replace these conditions: rules divide the rows of a, the lines and b in the same
/// way (rows_between_rules), the last row of a and the first row of b both have amounts, or neither has, each line between
/// the parts is one block without a frame, and the extraction order does not show two separate tables (rows_apart).
///
/// Otherwise the conditions above hold with these exceptions:
///
/// - Some amounts of a can end at a position where no amount of b ends, »Organic growth | 5.8 % | 5.9 %« in the last two
///   columns. The label columns of b, or a line between the parts, then begin at the left edge of the label columns of
///   a, within the glyph height, and the first row of b with amounts has letters in its label. A table of maturities by
///   year, »2018 | $ 1,000«, can follow a table of debt without being a part of it.
/// - The first rows of b can be without amounts, if each has letters and the position of a line between the parts:
///   »BALANCE SHEET DATA« with wide spaces between the words.
/// - A line between the parts can be several blocks.
///
/// The first row of b then begins to the left of the right edge of the label columns, because column headings that are
/// numbers, »40A | 41 | X41«, begin above the values.
///
/// With `formed`, b is never merged when its first row repeats a row of a: the text of the first cell is the same, and
/// at least two and more than half of the remaining texts are also in the row of a. The row is then usually the header
/// of a separate table: »Year | 0 | 1 | 2 | 3«.
fn is_table_continuation(a: &Group, lines: &[Group], b: &Group, verticals: &[Rule], horizontals: &[Rule], formed: bool) -> bool {
    let rows = |g: &Group| -> Vec<Vec<Blk>> { g.bands.iter().filter(|bd| !gut(bd).is_empty()).cloned().collect() };
    let (ra, rb) = (rows(a), rows(b));
    if ra.len() < 2 || rb.is_empty() || !ra.iter().chain(&rb).flatten().all(|c| c.has_boxes()) {
        return false;
    }
    let year = |x: &Bx| x.r().words.iter().all(|w| crate::tables::year(&w.r().text));
    let value = |w: &crate::layout::Wd| w.r().text.chars().any(|c| c.is_numeric() || crate::unicode::category(c) == "Pd");
    // a word with a currency symbol is ignored when checking for letters: »Cdn$«
    let letters = |w: &crate::layout::Wd| w.r().text.chars().any(unicode::isalpha) && !w.r().text.chars().any(|c| crate::unicode::category(c) == "Sc");
    let amounts = |bd: &[Blk]| -> Vec<Bx> {
        let numbered = |x: &Bx| x.r().words.last().is_some_and(|w| w.r().text.trim_end().ends_with('.'));
        boxes_in(bd).into_iter().filter(|x| !x.r().words.iter().any(letters) && !year(x) && !numbered(x) && x.r().words.iter().any(value)).collect()
    };
    let last_has_amounts = !amounts(ra.last().unwrap()).is_empty();
    let titles: Vec<Vec<Blk>> = lines.iter().flat_map(|l| l.bands.clone()).collect();
    let cell_texts = |bd: &[Blk]| -> Vec<String> { bd.iter().map(crate::tables::cell_text).collect() };
    let header = cell_texts(&rb[0]);
    let repeated = |r: &Vec<Blk>| {
        let p = cell_texts(r);
        let same = header[1..].iter().filter(|t| p[1..].contains(t)).count();
        p[0] == header[0] && same >= 2 && 2 * same > header.len() - 1
    };
    if formed && ra.iter().any(repeated) {
        return false;
    }
    if formed && last_has_amounts != amounts(&rb[0]).is_empty() && rows_between_rules(&a.bands, &titles, &b.bands, horizontals)
        && titles.iter().all(|bd| bd.len() == 1 && bd[0].r().frame.is_none()) && !rows_apart(&ra, &rb) {
        return true;
    }
    // the first row of b with amounts
    let Some(first) = rb.iter().position(|bd| !amounts(bd).is_empty()).filter(|&i| last_has_amounts && (formed || i == 0)) else {
        return false;
    };
    // the columns with the row labels: the columns up to the first one that has letters or contains only years, which is
    // one of the first two after any columns of symbols alone: »% | Paid to Shareholders«, »28 | Long-term debt«. When
    // neither of the two is such a column, the first column of all
    let label_columns = |g: &[Vec<Blk>]| -> Vec<Blk> {
        let k = columns_of(&flat(g), false);
        let symbols = |c: &[Blk]| !boxes_in(c).iter().any(|x| x.r().words.iter().any(|w| w.r().text.chars().any(unicode::isalnum)));
        let labels = |c: &[Blk]| has_alpha(c) || boxes_in(c).iter().all(&year);
        let first = k.iter().take_while(|c| symbols(c)).count();
        let last = (first..k.len()).take(2).find(|&j| labels(&k[j])).unwrap_or(0);
        k[..=last].concat()
    };
    let (ka, kb) = (label_columns(&ra), label_columns(&rb));
    let lh = max_lh(&flat(&rb));
    let marked = |x: &Bx| x.r().words.first().is_some_and(crate::write::list_marker);
    // the amounts to the right of the row labels: a number that begins its row in the first column is a label (»30-34«)
    let beside = |r: &[Vec<Blk>], k: &[Blk]| -> Vec<Bx> {
        r.iter().flat_map(|bd| amounts(bd).into_iter().filter(|x| x.r().x() > min_x(bd) || x.r().x() >= max_r(k)).collect::<Vec<_>>()).collect()
    };
    let (va, vb) = (beside(&ra, &ka), beside(&rb, &kb));
    let left = va.iter().chain(&vb).map(|x| x.r().x()).fold(f64::INFINITY, f64::min);
    let right = max_r(&ka).max(max_r(&kb));
    let heading = |bd: &[Blk]| {
        let boxes = boxes_in(bd);
        boxes.iter().all(|x| !marked(x) && x.r().x() < right) && boxes.iter().any(|x| min_x(&ka) < x.r().r())
            && (boxes.len() == 1 || boxes.iter().all(|x| x.r().r() <= left))
    };
    let between: Vec<&Vec<Blk>> = a.bands.last().into_iter().chain(lines.iter().flat_map(|l| &l.bands)).chain(b.bands.first()).collect();
    let mut texts: Vec<Blk> = lines.iter().flat_map(|l| flat(&l.bands)).collect();
    if texts.is_empty() {
        texts = [ka.clone(), kb.clone()].concat();
    }
    let across: Vec<Rule> = horizontals.iter().filter(|r| overlaps(r.1, r.2, min_x(&texts), max_r(&texts))).cloned().collect();
    let framed = between.windows(2).any(|w| separated(w[0], w[1], verticals, &across));
    let layout = |r: &[Vec<Blk>]| in_columns(r, verticals, horizontals, true).is_some_and(|k| in_turn(&k) && !row_by_row(&k, false));
    let ends = |v: &[Bx]| -> Vec<f64> { v.iter().map(|x| x.r().r()).collect() };
    let (ea, eb) = (ends(&va), ends(&vb));
    let several = |p: &[f64]| p.iter().any(|e| (e - p[0]).abs() > lh);
    let merged: Vec<Vec<Blk>> = a.bands.iter().chain(lines.iter().flat_map(|l| &l.bands)).chain(&b.bands).cloned().collect();
    let flush = !ea.is_empty() && !eb.is_empty() && (min_x(&ka) - min_x(&kb)).abs() <= lh
        && lines.iter().flat_map(|l| &l.bands).all(|bd| boxes_in(bd).len() == 1 && min_x(&ka) - lh <= min_x(bd) && min_x(bd) < max_r(&ka))
        && in_columns(&merged, verticals, horizontals, false).is_none();
    let labels = |k: &[Blk]| has_alpha(k) || boxes_in(k).iter().all(&year);
    let within = |p: &[f64], q: &[f64]| p.iter().all(|e| q.iter().any(|f| (e - f).abs() <= lh));
    let aligned = |x: f64| (min_x(&ka) - x).abs() <= lh;
    let label: Vec<Blk> = rb[first].iter().filter(|c| c.x() < max_r(&kb)).cloned().collect();
    let fewer_columns = formed && has_alpha(&label) && (aligned(min_x(&kb)) || titles.iter().any(|bd| aligned(min_x(bd))));
    (several(&ea) && several(&eb) || flush) && (within(&ea, &eb) || fewer_columns) && within(&eb, &ea)
        && (!formed || rb[..first].iter().all(|bd| has_alpha(bd) && heading(bd)) && min_x(&rb[0]) < right)
        && labels(&ka) && labels(&kb) && overlaps(min_x(&ka), max_r(&ka), min_x(&kb), max_r(&kb))
        && titles.iter().all(|bd| (formed || bd.len() == 1) && bd.iter().all(|c| c.has_boxes()) && (has_alpha(bd) || boxes_in(bd).iter().all(&year)) && heading(bd))
        && b.bands.iter().take_while(|bd| gut(bd).is_empty()).all(|bd| !bd[0].has_boxes() || heading(bd))
        && !rows_apart(&ra, &rb) && !tables_apart(&ra, &titles, &rb) && !framed && !layout(&ra) && !layout(&rb)
}

/// Returns whether horizontal rules show that the bands of a, `lines` and b are rows of one table. The rules used are
/// those that cross all the text from its left edge to its right edge, within the glyph height (rule_across). There are at
/// least three, and each begins and ends at the same x positions as the first one, within the glyph height. All of these
/// conditions hold:
///
/// - Between two consecutive rules there is text, and at most one band with a gutter, because a table that has rules
///   only around its header and below its last row can be followed by another table of the same width.
/// - At least two rows of a are separated by a rule. There is a rule between a and b, and between consecutive lines: a
///   note and a paragraph between two tables have no rule between them.
/// - The space between a rule and the text below it is, from the last row of a to the first row of b, at most half a
///   glyph height more than the largest such space in a. There is more space above the title of a separate table.
/// - No line of text in the first row of b contains only years, which would be column headings.
fn rows_between_rules(a: &[Vec<Blk>], lines: &[Vec<Blk>], b: &[Vec<Blk>], horizontals: &[Rule]) -> bool {
    let mut by_y: Vec<Rule> = horizontals.to_vec();
    by_y.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    let with_text = |bands: &[Vec<Blk>]| -> Vec<Vec<Blk>> { bands.iter().filter(|bd| bd.iter().any(|c| c.has_boxes())).cloned().collect() };
    let (a, lines, b) = (with_text(a), with_text(lines), with_text(b));
    let all = [a.clone(), lines.clone(), b.clone()].concat();
    let text = flat(&all);
    let (x0, x1, lh) = (min_x(&text), max_r(&text), max_lh(&flat(&b)));
    let low = |bd: &[Blk]| py::min_of(boxes_in(bd).iter().map(|x| x.baseline()));
    let high = |bd: &[Blk]| py::max_of(boxes_in(bd).iter().map(|x| x.top()));
    let (Some(first), Some(last)) = (all.first(), all.last()) else { return false };
    let (top, bottom) = (high(first), low(last));
    // the vertical position of each rule, from top to bottom, with the x positions of its ends
    let mut rules: Vec<(f64, f64, f64)> = vec![];
    for r in by_y.iter().rev().filter(|r| bottom - 2.0 * lh < r.0 && r.0 < top) {
        if rules.last().is_some_and(|q| q.0 - r.0 <= lh / 4.0) || rule_across(r.0, x0, x1, lh, &by_y).is_none() {
            continue;
        }
        let near = || by_y.iter().filter(|q| (q.0 - r.0).abs() <= EDGE_NOISE * lh && overlaps(q.1, q.2, x0 - lh, x1 + lh));
        rules.push((r.0, py::min_of(near().map(|q| q.1)), py::max_of(near().map(|q| q.2))));
    }
    if rules.len() < 3 || rules.iter().any(|r| (r.1 - rules[0].1).abs() > lh || (r.2 - rules[0].2).abs() > lh) {
        return false;
    }
    // for each band, the number of rules above the middle of its height
    let place = |bd: &[Blk]| { let m = (low(bd) + high(bd)) / 2.0; rules.iter().take_while(|r| r.0 > m).count() };
    let places: Vec<usize> = all.iter().map(|bd| place(bd)).collect();
    let rows: Vec<usize> = (0..all.len()).filter(|&i| !gut(&all[i]).is_empty()).collect();
    let (n, m) = (places[rows.iter().copied().filter(|&i| i < a.len()).last().unwrap_or(0)], a.len() + lines.len());
    let Some(&next) = rows.iter().find(|&&i| i >= m) else { return false };
    let space = |k: usize| all.iter().zip(&places).filter(|(_, p)| **p == k).map(|(bd, _)| rules[k - 1].0 - high(bd)).fold(f64::INFINITY, f64::min);
    let own = (places[0].max(1)..=n).map(&space).filter(|s| s.is_finite()).fold(f64::NEG_INFINITY, f64::max);
    (1..rules.len()).all(|k| places.contains(&k))
        && rows.windows(2).all(|w| places[w[0]] < places[w[1]])
        && places[0] < n && n < places[next]
        && places[a.len()..m].windows(2).all(|w| w[0] < w[1])
        && (n + 1..=places[next]).all(|k| space(k) <= own + lh / 2.0)
        && !boxes_in(&all[next]).iter().any(|x| x.r().words.iter().all(|w| crate::tables::year(&w.r().text)))
}

/// Returns the parts after each table that continues the table above it (is_table_continuation) is merged with that
/// table. The parts between the two become rows: »Balance Sheet Data (at end of period)«. merge_table_continuations
/// merges groups before their rows are identified, and does not merge all of these. At most four parts are between the
/// two tables, because more parts are usually text between separate tables. Blocks directly before a row that are to the
/// left of it and at its height are the first cells of that row: the last line of a label of two lines, »occupancy
/// costs«, whose amounts were read as a row without a label.
///
/// A single row below a table that is not in a table of its own, »Total | $6,000.4 | …«, is merged in the same way under
/// these conditions:
///
/// - The distance between its baseline and that of the text above it is at most half a glyph height more than the largest
///   such distance between two rows of the table. A page footer, »Annual Report | 165«, is usually further away.
/// - Its first cell is not a list marker alone, »(1) | Includes $39.3 million …«.
/// - Its gutters together with those of the table are not more than the table has.
pub fn tables_continued(parts: Vec<Part>, verticals: &[Rule], horizontals: &[Rule], fills: &[crate::drawing::FillBox]) -> Vec<Part> {
    let group = |bands: Vec<Vec<Blk>>| Group { bands, gutters: vec![], cols: vec![], ruled: false };
    let cells = |rows: &[Rw]| -> Vec<Vec<Blk>> { rows.iter().map(|r| r.r().cells.clone()).collect() };
    let plain = |t: &Tb| t.r().slots.is_none() && !t.r().passes && !t.r().cut;
    // the distance between the lowest line of a band and the highest line of the next one
    let distance = |p: &[Blk], q: &[Blk]| {
        py::min_of(boxes_in(p).iter().map(|x| x.baseline())) - py::max_of(boxes_in(q).iter().map(|x| x.baseline()))
    };
    // the number of blocks last in `parts` that are the first cells of the row: each is to the left of the row's cells and
    // of the next block, and its last line is at the height of the row. »occupancy costs« is the last line of a label of
    // two lines, and the amounts are at its height
    let labels_of = |parts: &[Part], row: &[Blk]| -> usize {
        if row.is_empty() || !row.iter().all(|c| c.has_boxes()) {
            return 0;
        }
        let (mut left, lh) = (min_x(row), max_lh(row));
        let height = py::max_of(boxes_in(row).iter().map(|x| x.baseline()));
        parts.iter().rev().take_while(|p| match p {
            Part::Block(b) if b.has_boxes() && b.rt() <= left && (py::min_of(b.r().boxes.iter().map(|x| x.baseline())) - height).abs() <= lh / 2.0 => {
                left = b.x();
                true
            }
            _ => false,
        }).count()
    };
    let mut out: Vec<Part> = vec![];
    for p in parts {
        let mut below: Vec<Rw> = match &p {
            Part::Table(b) if plain(b) => b.r().rows.clone(),
            Part::Row(r) if r.r().cells.len() > 1 => vec![r.clone()],
            _ => vec![],
        };
        let mut labels = below.first().map_or(0, |r| labels_of(&out, &r.r().cells));
        if labels > 0 {
            let mut cells: Vec<Blk> = out[out.len() - labels..].iter().filter_map(|d| d.block().cloned()).collect();
            // the end of a word that was divided by a hyphen is in the line above, and its own line has no text left:
            // »integration-« and »related«. The first cell is then both blocks
            let above = out.len().checked_sub(labels + 1).and_then(|i| out[i].block().cloned());
            if let Some(a) = above.filter(|a| a.has_boxes() && crate::tables::cell_text(&cells[0]).is_empty() && overlaps(a.x(), a.rt(), cells[0].x(), cells[0].rt())) {
                if distance(std::slice::from_ref(&a), &cells[..1]) <= HALFWAY * max_lh(&cells[..1]) {
                    let boxes = a.r().boxes.iter().chain(cells[0].r().boxes.iter()).cloned().collect();
                    cells[0] = replaced(&a, boxes);
                    labels += 1;
                }
            }
            cells.extend(below[0].r().cells.clone());
            below[0] = Row::new(cells);
        }
        let above = if below.is_empty() { None } else { out.iter().rposition(|d| matches!(d, Part::Table(_))) };
        let merged = above.and_then(|i| {
            let Part::Table(a) = &out[i] else { return None };
            let between: Vec<Vec<Blk>> = out[i + 1..out.len() - labels].iter().map(|d| match d {
                Part::Block(b) => vec![b.clone()],
                Part::Row(r) => r.r().cells.clone(),
                Part::Table(_) => vec![],
            }).collect();
            let rows = cells(&a.r().rows);
            if !plain(a) || between.len() > 4 || !is_table_continuation(&group(rows.clone()), &[group(between.clone())], &group(cells(&below)), verticals, horizontals, true) {
                return None;
            }
            if p.is_row() {
                let (note, gutters) = (crate::tables::is_marker(&below[0].r().cells[0]), &a.r().gutters);
                if note || crate::parts::merge(gutters, &below[0].r().gutters()).len() > gutters.len() {
                    return None;
                }
                let step = rows.windows(2).map(|w| distance(&w[0], &w[1])).fold(f64::NEG_INFINITY, f64::max);
                let text = between.last().or(rows.last())?;
                if distance(text, &below[0].r().cells) > step + max_lh(&below[0].r().cells) / 2.0 {
                    return None;
                }
            }
            let t = crate::records::Rec::new(a.r().clone());
            // a line between the tables that is read as several blocks is one cell: »BALANCE SHEET DATA« with wide
            // spaces between the words
            let line = |bd: Vec<Blk>| {
                let words = bd.iter().all(|c| c.r().boxes.len() == 1 && (c.r().boxes[0].baseline() - bd[0].r().boxes[0].baseline()).abs() <= max_lh(&bd) / 2.0);
                Row::new(if words { vec![crate::parts::replaced(&bd[0], bd.iter().flat_map(|c| c.r().boxes.clone()).collect())] } else { bd })
            };
            for r in between.into_iter().map(line).chain(below.iter().cloned()) {
                t.w().add(r);
            }
            // not merged if head_again divides the merged table: the lower one repeats the column headings of the upper one
            if crate::tables::head_again(vec![Part::Table(t.clone())], verticals, horizontals, fills).len() > 1 {
                return None;
            }
            Some((i, t))
        });
        match merged {
            Some((i, t)) => { out.truncate(i); out.push(Part::Table(t)); }
            None => out.push(p),
        }
    }
    out
}

/// The groups (trimmed_groups) where runs of them are read in layout columns joined into one: the groups,
/// chart_of by their new places, and layout: the place of a joined group -> its columns, read one after the
/// other.
#[allow(clippy::type_complexity)]
pub fn layout_runs(groups: Vec<Group>, chart_of: &HashMap<usize, Vec<Blk>>, verticals: &[Rule], horizontals: &[Rule])
                   -> (Vec<Group>, HashMap<usize, Vec<Blk>>, HashMap<usize, Vec<Vec<Blk>>>) {
    // layout columns go on through a band that stands in one of them: a display formula or a heading in one layout
    // column, at a height where the other one has a gap between its paragraphs, is a band of its own, and it ended the
    // group of the bands over it - each group read its two columns on its own: the left column's top, the right
    // column's top, the formula »n(t) = …  (2)«, »II. STATISTICS OF BLOWUP TIME« in the right column, then the left
    // column's rest, and the paragraph that runs from the foot of the left column to the top of the right one, »… then
    // instead of Eq. (2)« and »they would have obtained«, after the whole right column. The groups after a group that
    // stands clear of one of its gutters - no block of it across the gutter or in it - are one with it as far as they
    // stand clear of it too, the gutter narrowed to what they leave of it (as merge), where stream reads them column by
    // column, each column in one go (in_columns, in_turn), and the two sides do not stand row by row (row_by_row);
    // otherwise each stands as it was. A group with a block in the gutter leaves of it what a gutter of its own there
    // leaves, the most of it where it has several: the circled »A« beside the date of a minute in the left column,
    // which runs wider than the heading over it, »1. DET, ET MENNESKE SER«, stood in the gutter between that heading
    // and »3. DET, SPROGMODELLEN SVARER«, and the two headings and the right column's legend were read across before
    // the columns. A group on one side of the gutter stands in that column where stream writes it in its place there
    // (in_place), and the columns end where nothing under them goes on from their last group (heads). The page's
    // running head and footer stand apart (read_page), and so does a chart's group layout: the place of a group read
    // column by column in joined -> its columns
    let (mut layout, mut joined, mut i): (HashMap<usize, Vec<Vec<Blk>>>, Vec<Group>, usize) = (HashMap::default(), vec![], 0);
    // chart_of, by the place in joined
    let mut charted: HashMap<usize, Vec<Blk>> = HashMap::default();
    while i < groups.len() {
        let mut found: Option<(usize, Vec<Vec<Blk>>, Vec<Vec<Blk>>)> = None;
        let gs: Vec<G2> = if stands_apart(i, &groups, chart_of) { vec![] } else { groups[i].gutters.clone() };
        for g in gs {
            let Some(g) = clear(&groups[i].bands, g.0, g.1) else { continue };
            // kept[k]: what is left of the gutter beside the groups i to i + k
            let (mut j, mut kept) = (i + 1, vec![g]);
            while j < groups.len() && !stands_apart(j, &groups, chart_of) {
                let (lo, hi) = kept[kept.len() - 1];
                // a group with a block in the gutter, which a gutter of its own in the gutter's place sets apart from
                // the other side, leaves that much of it - of its gutters there, the one that leaves the most
                let c = clear(&groups[j].bands, lo, hi).or_else(|| {
                    let left: Vec<G2> = groups[j].gutters.iter().filter_map(|g| clear(&groups[j].bands, py::max(lo, g.0), py::min(hi, g.1))).collect();
                    py::max_by_key(left, |g| g.1 - g.0)
                });
                let Some(c) = c else { break };
                kept.push(c);
                j += 1;
            }
            let last_kept = kept[kept.len() - 1];
            let j = i + in_place(&groups[i..j], last_kept.0, last_kept.1);
            let mut last = j as i64 - 1;
            while last > i as i64 {
                let l = last as usize;
                last -= 1;
                if found.as_ref().is_some_and(|f| l <= f.0) {
                    break;
                }
                let kk = kept[l - i];
                if l + 1 < groups.len() && heads(&groups[i..l + 1], &groups[l + 1].bands, kk.0, kk.1) {
                    continue;
                }
                let d: Vec<Vec<Blk>> = groups[i..l + 1].iter().flat_map(|x| x.bands.iter().cloned()).collect();
                if let Some(k_) = in_columns(&d, verticals, horizontals, true) {
                    if in_turn(&k_) && !row_by_row(&k_, false) {
                        found = Some((l, d, k_));
                        break;
                    }
                }
                if let Some(k_) = overhang(&groups[i..l + 1], groups.get(l + 1).map(|x| &x.bands), kk.0, kk.1) {
                    found = Some((l, d, k_));
                    break;
                }
            }
        }
        if let Some((last, d, k_)) = found {
            layout.insert(joined.len(), headed(k_, &d));
            let gs: Vec<G2> = groups[i..last + 1].iter().flat_map(|x| x.gutters.iter().copied()).collect();
            joined.push(Group { bands: d, gutters: gs, cols: vec![], ruled: false });
            i = last + 1;
        } else {
            if let Some(row) = chart_of.get(&i) {
                charted.insert(joined.len(), row.clone());
            }
            joined.push(groups[i].clone());
            i += 1;
        }
    }
    (joined, charted, layout)
}

fn regions_each(k_: &[Vec<Blk>], verticals: &[Rule], horizontals: &[Rule]) -> Vec<Part> {
    k_.iter().flat_map(|k| regions_of(k, verticals, horizontals, false)).collect()
}

/// The columns of the bands (in_columns), with the row across their gutter over them, which in_columns sets apart as a
/// part of its own, read as their heads where it is: each part of the row begins where the side under it begins, is set
/// apart from it by its style, and stream writes the row before anything of the two sides - a heading is written before
/// what it heads. Each part then stands apart from its side as the row stood apart from both, and is read right before
/// it. The heads of a slide's two panels, »1. DET, ET MENNESKE SER« and »2. DET, PARSEREN UDLEDER«, which stream writes
/// together before the left panel and the right one, stood as one line over both panels, and the right panel's code
/// block came after the left panel's list without its head; so did the titles of two statements side by side,
/// »Resultatopgørelse Koncern« and »Totalindkomstopgørelse Koncern«.
pub fn headed(k_: Vec<Vec<Blk>>, bands: &[Vec<Blk>]) -> Vec<Vec<Blk>> {
    if k_.len() < 3 || bands.len() < 2 {
        return k_;
    }
    let ids = |d: &[Blk]| -> HashSet<u64> { d.iter().map(|b| b.id()).collect() };
    let row = &k_[0];
    if ids(row) != ids(&bands[0]) {
        return k_;
    }
    let (left, right) = (&k_[1], &k_[2]);
    let (lo, hi) = (max_r(left), min_x(right));
    let over_left: Vec<Blk> = row.iter().filter(|b| b.rt() <= hi).cloned().collect();
    let over_right: Vec<Blk> = row.iter().filter(|b| b.x() >= lo).cloned().collect();
    if over_left.is_empty() || over_right.is_empty() || over_left.len() + over_right.len() != row.len() {
        return k_;
    }
    // its edge lines up with the side's as edges line up in right_aligned: within half its line height - a title and
    // the table under it are set in two fonts, »Resultatopgørelse Koncern« 0.8 pt right of »Mio. DKK«
    let begins = |part: &[Blk], side: &[Blk]| (min_x(part) - min_x(side)).abs() <= max_lh(part) / WIDE;
    if !begins(&over_left, left) || !begins(&over_right, right) {
        return k_;
    }
    // and it is set apart from the side under it, as a row of heads is from its paragraphs (one_row): the style most of
    // the side's letters are set in - the style a section's class says (font_of) - is none of the part's. Two
    // paragraphs side by side over the columns, in the columns' style, are their first paragraphs, not their heads:
    // »Les informations ci-après …« and »présentées dans les tableaux …« under »2.2.3 Activités par zone géographique«,
    // one sentence over the gutter
    let apart = |part: &[Blk], side: &[Blk]| {
        let own = letters(part);
        most_letters(side).is_some_and(|most| !own.contains_key(&most))
    };
    if !apart(&over_left, left) || !apart(&over_right, right) {
        return k_;
    }
    let written = |d: &[Blk]| -> Vec<usize> { d.iter().flat_map(in_stream).map(|c| c.soi().unwrap()).collect() };
    let (heads, under) = (written(row), written(&[left.clone(), right.clone()].concat()));
    if heads.is_empty() || under.is_empty() || heads.iter().max() > under.iter().min() {
        return k_;
    }
    let mut out: Vec<Vec<Blk>> = vec![over_left, left.clone(), over_right, right.clone()];
    out.extend(k_[3..].iter().cloned());
    out
}

/// The groups (layout_runs) read one after the other: a run in layout columns column by column, a chart
/// column by column, and the bands of a group each a region again, the rows among them joined in tables.
#[allow(clippy::too_many_arguments)]
pub fn read_groups(groups: &[Group], chart_of: &HashMap<usize, Vec<Blk>>, layout: &HashMap<usize, Vec<Vec<Blk>>>, blocks: &[Blk],
                   verticals: &[Rule], horizontals: &[Rule], by_y: &[Rule]) -> Vec<Part> {
    let mut out: Vec<Part> = vec![];
    for (group_no, grp) in groups.iter().enumerate() {
        let mut bands: Vec<Vec<Blk>> = grp.bands.clone();
        if let Some(k_) = layout.get(&group_no) {
            out.extend(regions_each(k_, verticals, horizontals));
            continue;
        }
        if let Some(row) = chart_of.get(&group_no) {
            let mut columns: IndexMap<Option<usize>, Vec<Blk>> = IndexMap::default();
            for b in flat(&bands) {
                columns.entry(slot_of(&b, row)).or_default().push(b);
            }
            let mut keys: Vec<Option<usize>> = columns.keys().copied().collect();
            keys.sort();
            for s in keys {
                out.extend(regions_of(&columns[&s], verticals, horizontals, false));
            }
            continue;
        }
        if bands.len() > 1 {
            if let Some((a, b)) = side_by_side(&bands, verticals) {
                out.extend(regions_of(&a, verticals, horizontals, false));
                out.extend(regions_of(&b, verticals, horizontals, false));
                continue;
            }
            // bands that share gutters but stand in parts above each other, which stream reads each on its own, and
            // where one of the parts is read column by column: tables side by side, each with its own caption below,
            // and under them again two others (then d and e). The captions under d and e reach across a's, b's and c's
            // columns, so the columns can only be seen part by part. Each part is a region again, and consecutive parts
            // that are not read column by column stand together
            if let Some(k_) = in_columns(&bands, verticals, horizontals, false) {
                out.extend(regions_each(&headed(k_, &bands), verticals, horizontals));
                continue;
            }
            let parts = paragraphs_of(&bands);
            if parts.len() > 1 && parts.iter().any(|d| d.len() > 1 && in_columns(d, verticals, horizontals, true).is_some()) {
                let mut combined: Vec<Vec<Blk>> = vec![];
                let mut all: Vec<Option<&Vec<Vec<Blk>>>> = parts.iter().map(Some).collect();
                all.push(None);
                for d in all {
                    if let Some(d) = d {
                        if !(d.len() > 1 && in_columns(d, verticals, horizontals, true).is_some()) {
                            combined.extend(d.iter().cloned());
                            continue;
                        }
                    }
                    if !combined.is_empty() {
                        out.extend(regions_of(&flat(&combined), verticals, horizontals, false));
                        combined = vec![];
                    }
                    if let Some(d) = d {
                        out.extend(regions_of(&flat(d), verticals, horizontals, false));
                    }
                }
                continue;
            }
            // a stretch of bands that stream writes in one go and reads column by column is layout columns and a part
            // of its own, also where stream writes the bands around it both before and after it (in_one_go): it is read
            // column by column, each column a region, as a group read column by column is. The bands above it and the
            // bands below it are each a region again
            if let Some((i, j)) = in_one_go(&bands, verticals, horizontals) {
                out.extend(bands_region(&bands[..i], verticals, horizontals));
                out.extend(regions_each(&columns_of(&flat(&bands[i..j]), false), verticals, horizontals));
                out.extend(bands_region(&bands[j..], verticals, horizontals));
                continue;
            }
            // bands that share gutters and are not read column by column are a table only where their columns nest
            // (tables_of): otherwise they are tables above each other, and each is a region again - the box under two
            // layout columns is two layout columns of its own, read column by column
            let parts = tables_of(&bands, by_y, horizontals);
            if parts.len() > 1 {
                for d in &parts {
                    out.extend(regions_of(&flat(d), verticals, horizontals, false));
                }
                continue;
            }
        }
        let several = bands.len() > 1;
        // the place of a band in bands -> the band read on its own
        let mut read: HashMap<usize, Vec<Part>> = HashMap::default();
        if several {
            // each band keeps its reading in its new place, and a joined band is the rows stream reads it in
            let rows: Vec<Option<Vec<G2>>> = (0..bands.len()).map(|k| rows_of(k, &bands, &mut read, several, verticals, horizontals)).collect();
            let (b2, spanned, came) = drawn_spans(&bands, &rows, blocks, horizontals);
            bands = b2;
            let mut new: HashMap<usize, Vec<Part>> = HashMap::default();
            for (j, c) in came.iter().enumerate() {
                if let Some(c) = c {
                    if let Some(v) = read.get(c) {
                        new.insert(j, v.clone());
                    }
                }
            }
            for (k, v) in &spanned {
                new.insert(*k, v.iter().cloned().map(Part::Row).collect());
            }
            read = new;
            let rows: Vec<Option<Vec<G2>>> = (0..bands.len()).map(|k| rows_of(k, &bands, &mut read, several, verticals, horizontals)).collect();
            let (b3, mut rowed, came) = continued(&bands, &rows);
            bands = b3;
            for (j, c) in came.iter().enumerate() {
                if let Some(c) = c {
                    if let Some(v) = spanned.get(c) {
                        rowed.insert(j, v.clone());
                    }
                }
            }
            let mut new: HashMap<usize, Vec<Part>> = HashMap::default();
            for (j, c) in came.iter().enumerate() {
                if let Some(c) = c {
                    if let Some(v) = read.get(c) {
                        new.insert(j, v.clone());
                    }
                }
            }
            for (k, v) in &rowed {
                new.insert(*k, v.iter().cloned().map(Part::Row).collect());
            }
            read = new;
            let (b4, r4, _) = row_lines(&bands, &read);
            bands = b4;
            read = r4;
        }
        let mut table: Option<Tb> = None;
        for kb in 0..bands.len() {
            let band = bands[kb].clone();
            let mut part = reading(kb, &bands, &mut read, several, verticals, horizontals);
            // a band that is several rows
            if part.len() == 1 && part[0].table().is_some_and(|t| t.r().passes) {
                let t = part[0].table().unwrap().clone();
                match &table {
                    None => {
                        table = Some(t.clone());
                        out.push(Part::Table(t));
                    }
                    Some(tt) => {
                        let rows = t.r().rows.clone();
                        for r in rows {
                            tt.w().add(r);
                        }
                    }
                }
                continue;
            }
            if part.len() == 1 && part[0].block().is_some_and(|b| b.r().frame.is_none()) && bands.len() > 1 {
                part = vec![Part::Row(Row::new(vec![part[0].block().unwrap().clone()]))];
            }
            // in a row of the table, a block that continues the block over it in stream and at the line spacing, in
            // another style, is the same cell (a cell over several lines is one cell when stream gives its lines
            // together): the name of an IRO in bold over its type in italics, beside its description. Only where the
            // band is then a row, in the columns of the nearest band with gutters over or under it: a heading over its
            // paragraph in a layout column stays a heading, also under the tabs of the page's navigation, whose columns
            // are not the two layout columns'. A cell whose lines stand in two sizes is a head cell, its title over its
            // unit - »Exercice 2025« over »(en millions de dollars)«: it heads the rows under it, so it is a row only
            // in the columns of the rows right under it, with at most a subheading between (»Exercice 2023«) - a
            // heading over its paragraph in a layout column under a table is no row of the table, nor is the address
            // over the contact lines on the back cover, in the columns of a line far below them - and, under a table of
            // other columns, it begins a table of its own: the head of the table of changes under the three tables of
            // balances above it
            if bands.len() > 1 && !part.iter().all(|d| d.is_row()) && band.iter().any(|b| b.r().shifted.is_some()) {
                let mut merged: Vec<Vec<Blk>> = vec![];
                for b in py::sorted_by_key(band.iter().cloned(), |b| if b.has_boxes() { b.soi().unwrap() as f64 } else { f64::INFINITY }) {
                    let shifted = b.r().shifted.clone();
                    let m = merged.iter().position(|m| shifted.as_ref().is_some_and(|s| one_of(s, m)));
                    match m {
                        None => merged.push(vec![b]),
                        Some(m) => merged[m].push(b),
                    }
                }
                let k = kb;
                let mut near: Vec<Vec<Blk>> = if k > 0 { bands[..k].iter().rev().filter(|bd| !gut(bd).is_empty()).take(1).cloned().collect() } else { vec![] };
                near.extend(bands[k + 1..].iter().filter(|bd| !gut(bd).is_empty()).take(1).cloned());
                let resized = merged.iter().any(|m| m[1..].iter().any(|b| b.r().resized));
                let below: Vec<Vec<Blk>> = py::slice(&bands, k as i64 + 1, k as i64 + 3).iter().filter(|bd| !gut(bd).is_empty()).take(1).cloned().collect();
                if merged.len() < band.len() && (if resized { &below } else { &near }).iter().any(|bd| same_gutters(&band, bd)) {
                    let joined: Vec<Blk> = merged.iter().map(|m| if m.len() == 1 { m[0].clone() } else { block_of(boxes_in(m)) }).collect();
                    let again = regions_of(&joined, verticals, horizontals, false);
                    if !again.is_empty() && again.iter().all(|d| d.is_row()) {
                        part = again;
                        let above: Vec<Vec<Blk>> = if k > 0 { bands[..k].iter().rev().filter(|bd| !gut(bd).is_empty()).take(1).cloned().collect() } else { vec![] };
                        if resized && !above.iter().any(|bd| same_gutters(&band, bd)) {
                            table = None;
                        }
                    }
                }
            }
            // a band of the table that is not rows on its own is the table's rows where stream crosses back over it in
            // the table's columns (passes): a cell over several rows stands in the first of them, and the table holds
            // together around it - »Marie-Christine Coisne-Roquette (b)« over the two rows of her shares, where the
            // name stood on its own and the table went on in two pieces without it
            if bands.len() > 1 && !(!part.is_empty() && part.iter().all(|d| d.is_row()))
                && band.iter().all(|b| b.has_boxes() && b.r().frame.is_none() && !b.r().formula.as_ref().is_some_and(|f| !f.is_empty())) {
                let others: Vec<Vec<G2>> = (0..bands.len()).filter(|&j| j != kb).filter_map(|j| rows_of(j, &bands, &mut read, several, verticals, horizontals)).collect();
                let rows = passes(&band, &columns_of(&band, true), &others, horizontals);
                if rows.len() > 1 {
                    part = rows.into_iter().map(Part::Row).collect();
                }
            }
            if !part.is_empty() && part.iter().all(|d| d.is_row()) {
                for r in part {
                    let r = r.row().unwrap().clone();
                    if let Some(t) = &table {
                        t.w().add(r);
                        continue;
                    }
                    let t = Table::of(r, false);
                    table = Some(t.clone());
                    out.push(Part::Table(t));
                }
            } else {
                table = None;
                out.extend(part);
            }
        }
    }
    out
}

/// The two fields of a layout on either side of a rule drawn down between them, and what stands over and under them:
/// (over, left, right, under), or None. lh is the median line height.
///
/// The rule is at least 3 lh long, and nothing shows it as a rule of a table: no horizontal rule touches it, or passes
/// an end of it within lh; no other vertical rule stands at its x; and no vertical rule with the same ends, within lh,
/// stands outside the text on its left or right, at most WIDE lh away. The same x is within 0.1 lh.
///
/// No block beside the rule crosses it. The baselines beside it stand between its ends, or at most lh under the lower
/// end. Stream writes the blocks on one side (those that count, counted) before the blocks on the other. Each field has
/// a line of text at least half as wide as the field, and one of them has a block with two such lines. This is to leave
/// out the names along a chart's axis and the labels on either side of a line in a drawing.
///
/// The bands over the rule's upper end belong to the fields too, as titles of theirs, from the lowest and up, until a
/// block or a horizontal rule crosses the rule's x, or stream no longer writes one field before the other. If anything
/// is left over the fields, it is one block of one line, as the page's number, or a block or a horizontal rule crosses
/// the rule's x there or within lh of it, as in a table over both fields. The same holds for what stands under the rule.
///
/// The fields end where the rule ends. They do not if a block of several lines under the rule begins at the same x as
/// the lowest block of a field, within half an lh, and at most WIDE lh under it, and no horizontal rule crosses the
/// rule's x between them. The rule then stands beside a part of a field: the line down a list of points in the right one
/// of two layout columns.
///
/// Without this the gutter between the fields was a gutter of the table over them, and their paragraphs were rows of it.
fn ruled_fields(blocks: &[Blk], verticals: &[Rule], horizontals: &[Rule]) -> Option<[Vec<Blk>; 4]> {
    if verticals.is_empty() || blocks.len() < 2 || !blocks.iter().all(|b| b.has_boxes()) {
        return None;
    }
    let lh = py::median(boxes_in(blocks).iter().map(|x| x.lh()));
    let baselines = |b: &Blk| (py::min_of(b.r().boxes.iter().map(|x| x.baseline())), py::max_of(b.r().boxes.iter().map(|x| x.baseline())));
    let written = |d: &[Blk]| -> Vec<usize> { d.iter().filter(|b| counted(&b.r())).flat_map(|b| boxes_in(&[b.clone()])).map(|x| x.soi()).collect() };
    let in_turn = |left: &[Blk], right: &[Blk]| {
        let (l, r) = (written(left), written(right));
        !l.is_empty() && !r.is_empty() && (l.iter().max() < r.iter().min() || r.iter().max() < l.iter().min())
    };
    let bottom = |d: &[Blk]| py::min_of(d.iter().map(|b| b.bottom()));
    let top = |d: &[Blk]| py::max_of(d.iter().map(|b| b.top()));
    // a rule across x between two heights
    let ruled = |x: f64, lo: f64, hi: f64| horizontals.iter().any(|r| lo <= r.0 && r.0 <= hi && r.1 < x && x < r.2);
    let mut rules = joined_rules(verticals, 0.1 * lh);
    rules.sort_by(|p, q| (q.2 - q.1).partial_cmp(&(p.2 - p.1)).unwrap_or(std::cmp::Ordering::Equal));
    for &(x, y0, y1) in &rules {
        if y1 - y0 < 3.0 * lh || rules.iter().filter(|r| (r.0 - x).abs() <= 0.1 * lh).count() > 1
            || horizontals.iter().any(|r| y0 - lh <= r.0 && r.0 <= y1 + lh && r.1 <= x + 0.1 * lh && x - 0.1 * lh <= r.2) {
            continue;
        }
        let across = |b: &Blk| b.x() < x && x < b.rt();
        let (mut over, mut left, mut right, mut under) = (vec![], vec![], vec![], vec![]);
        let mut cut = false;
        for b in blocks {
            let (lo, hi) = baselines(b);
            if lo > y1 {
                over.push(b.clone());
            } else if hi < y0 - lh {
                under.push(b.clone());
            } else if lo < y0 - lh || hi > y1 || across(b) {
                cut = true;
                break;
            } else if b.rt() <= x {
                left.push(b.clone());
            } else {
                right.push(b.clone());
            }
        }
        if cut || left.is_empty() || right.is_empty() || !in_turn(&left, &right) {
            continue;
        }
        let (x0, x1) = (min_x(&left), max_r(&right));
        let edge = |r: &Rule| r.0 <= x0 && x0 - r.0 <= WIDE * lh || x1 <= r.0 && r.0 - x1 <= WIDE * lh;
        if rules.iter().any(|r| (r.1 - y0).abs() <= lh && (r.2 - y1).abs() <= lh && edge(r)) {
            continue;
        }
        // the number of lines at least half as wide as the field, in the block that has the most of them
        let wide = |d: &[Blk]| {
            let width = max_r(d) - min_x(d);
            d.iter().map(|b| b.r().boxes.iter().filter(|x| text_box(&x.r()) && 2.0 * (x.rt() - x.x()) >= width).count()).max().unwrap_or(0)
        };
        let (l, r) = (wide(&left), wide(&right));
        if l.min(r) < 1 || l.max(r) < 2 {
            continue;
        }
        while !over.is_empty() {
            let band = bands_of(&over).pop().unwrap();
            let edge = py::max(top(&left), top(&right));
            let (mut l, mut r) = (left.clone(), right.clone());
            for b in &band {
                if b.rt() <= x { l.push(b.clone()) } else { r.push(b.clone()) }
            }
            if band.iter().any(across) || ruled(x, py::min(edge, bottom(&band)), py::max(edge, top(&band))) || !in_turn(&l, &r) {
                break;
            }
            let ids: HashSet<u64> = band.iter().map(|b| b.id()).collect();
            over.retain(|b| !ids.contains(&b.id()));
            (left, right) = (l, r);
        }
        let apart = |d: &[Blk]| d.is_empty() || d.len() == 1 && d[0].r().boxes.len() == 1 || d.iter().any(across) || ruled(x, bottom(d) - lh, top(d) + lh);
        // whether a block of several lines goes on under the rule in the column of a field's lowest block
        let goes_on = [&left, &right].into_iter().any(|field| {
            let last = field.iter().min_by(|p, q| p.bottom().total_cmp(&q.bottom())).unwrap();
            under.iter().any(|b| {
                b.r().boxes.len() > 1 && (b.x() - last.x()).abs() <= 0.5 * lh && last.bottom() - b.top() <= WIDE * lh && !ruled(x, b.top(), last.bottom())
            })
        });
        if apart(&over) && apart(&under) && !goes_on {
            return Some([over, left, right, under]);
        }
    }
    None
}

/// (9) The reading order: the blocks in the order they are to be read.
///
/// If the region can be split into bands from the top down, into columns from the left, or both, stream chooses: the
/// split stream writes the fewest blocks out of place against is the reading order, and on a tie the bands stand -
/// where stream crosses the gutters only once, it is layout columns, where it crosses them in every row, it is a table.
/// Counted in blocks, not in pairs of blocks: a header row that stream writes after the table's body stands against
/// every block in it, and the pairs against the bands outweighed a table read row by row; and not in jumps: a footer
/// written last under the left layout column is one jump, as much as the jump up to the right layout column. A band
/// that stream crosses back over more than once is several rows (passes). Layout columns are read column by column,
/// each a region again, and they are split one cut at a time, where stream writes the fewest pairs against. Bands are
/// read from the top, each a region again, and a band that is one row of blocks side by side is a row; consecutive rows
/// whose gutters recur (shares) are one table.
///
/// Consecutive bands that share a gutter are weighed together: if stream reads them column by column, they are layout
/// columns, each a region again. That is two panels side by side (heading over answer, stream reads the left panel to
/// the end), a figure beside the tables and a formula in the left layout column level with a line in the right one -
/// the bands are separated before the columns can be seen, because something above or below them goes across the
/// gutter.
///
/// If the region can be split into neither bands nor columns, the blocks stand from the top down.
///
/// A chart's text without its axis (bands, read_page) is read in bands from the top: its values over their labels, as
/// the page reads them - inside the chart, on its own, stream chose the columns, and the value of the dark bar of 2024
/// stood after the year.
pub fn regions_of(blocks: &[Blk], verticals: &[Rule], horizontals: &[Rule], bands: bool) -> Vec<Part> {
    if !bands {
        if let Some(fields) = ruled_fields(blocks, verticals, horizontals) {
            return fields.iter().filter(|d| !d.is_empty()).flat_map(|d| regions_of(d, verticals, horizontals, false)).collect();
        }
    }
    if blocks.len() == 1 {
        return blocks_parts(blocks.to_vec());
    }
    let b_ = bands_of(blocks);
    let mut k_ = columns_of(blocks, true);
    // a column that stands in only one band, and whose text only stands on lines that also carry text from another
    // column, is cells in the band's row and not a layout column: the page number beside the footer, which stream wrote
    // before the body text - but not a note beside a list (»OBS: Mødet bliver optaget«). Its lines on the page: turned
    // text stands on none (turned_blocks) - the head of the column of frost at the right edge of a borehole's table of
    // layers, turned on its side over the column in the band of the table's heads. It joins the column stream writes it
    // with - the one whose block stream writes nearest it, on a tie the one to its left: the number of an article in
    // the tier over a page of vertical text, in the gutter between two pages, which stream writes right before its
    // article on the right page, stood in the row of the left page's last article (»第二十六條«)
    let band_no: HashMap<u64, usize> = b_.iter().enumerate().flat_map(|(i, bd)| bd.iter().map(move |b| (b.id(), i))).collect();
    let mut i = 0;
    while b_.len() > 1 && k_.len() > 1 && i < k_.len() {
        let others: HashSet<u64> = k_.iter().enumerate().filter(|(j, _)| *j != i).flat_map(|(_, k)| boxes_in(k)).map(|x| x.line_id()).collect();
        let upright: Vec<&Blk> = k_[i].iter().filter(|b| !turned(&b.r())).collect();
        if upright.iter().map(|b| band_no[&b.id()]).collect::<HashSet<_>>().len() == 1 && k_[i].iter().all(|b| b.has_boxes())
            && upright.iter().all(|b| b.r().boxes.iter().all(|x| others.contains(&x.line_id()))) {
            let j = if i > 0 && (i + 1 == k_.len() || stream_gap(&k_[i - 1], &k_[i]) <= stream_gap(&k_[i], &k_[i + 1])) { i - 1 } else { i + 1 };
            let moved = k_[i].clone();
            k_[j].extend(moved);
            k_.remove(i);
        } else {
            i += 1;
        }
    }
    // a column of values that stream writes apart from the lines they stand on is no layout column: each value is read
    // with its line (on_their_lines)
    let k0 = k_.clone();
    // how many blocks stream writes out of place against the layout columns, before a table's columns are joined
    let mut misplaced = 0;
    if k_.len() > 1 {
        let (beside, joined) = on_their_lines(&k_, blocks);
        misplaced = out_of_place(&beside);
        k_ = if drawn_row(&beside, horizontals) { beside } else { joined };
    }
    // bands that each have at least two blocks whose first lines stand on the same baseline are rows, whatever stream
    // does: the layer table in a borehole profile, where stream writes all the numbers before the descriptions. Two
    // layout columns of text have paragraphs that begin at different heights a title over two of the layout columns, or
    // a footer under them, chains them into one column: without the band it stands in there are more columns. The
    // columns can then only be seen under or over it, so the bands stand, and the columns are found in the bands that
    // share a gutter (»6 myter« over two of three columns of panels, the footer under the last two of three layout
    // columns). A title and a footer are lines: a band of paragraphs is the body - the text of both layout columns
    // under a table in the left one, which without it leaves the table's own columns
    let horizontal;
    if b_.len() > 1 && k_.len() > 1 {
        horizontal = bands || rows_on_baseline(&b_) || joined_by(&b_[0], blocks) || joined_by(&b_[b_.len() - 1], blocks) || out_of_place(&b_) <= misplaced;
    } else if b_.len() > 1 {
        horizontal = true;
    } else if k_.len() > 1 || columns_of(blocks, false).len() > 1 {
        // only bullets beside the text: a row
        horizontal = false;
    } else {
        // from the top, and at the same height by where the block's top line begins: a list item whose text wraps back
        // under the mark begins to the left of it, but »d)« comes before »godtgørelse af …«. Blocks whose top boxes
        // stand on the same baseline stand at the same height, however high their glyphs reach, and are read from the
        // left: a bullet, whose glyph reaches less high than its item's text, was read after the whole item, often last
        // on the page, and a bold value after the rest of its row. The baseline, not the visual line: a bracket set in
        // tall glyphs has the lines of a formula beside it in its slice (»load [T]«, »=« and »Total output COD load
        // from« on one line). Turned text has no line at the page's heights to be read by: its blocks keep their places
        // in that order, and stand in them in stream order - the names slanted over a heatmap's columns, whose boxes
        // overlap, stood from the top down by their length and not in the order of the columns they name, as stream
        // writes them
        let sorted = py::sorted_by_key(blocks.iter().cloned(), |b| (-level(b, blocks), if b.has_boxes() { top_box(b).x() } else { b.x() }));
        return blocks_parts(turned_in_stream(sorted));
    }
    if !horizontal {
        return columns_region(blocks, &b_, &k_, &k0, verticals, horizontals);
    }
    // the rules by their height, sorted once (rule_across)
    let mut by_y: Vec<Rule> = horizontals.to_vec();
    by_y.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    let charts = chart_rows(&b_, horizontals, &by_y);
    let (groups, chart_of) = band_groups(&b_, &charts, blocks, verticals, horizontals, &by_y);
    let (groups, chart_of) = trimmed_groups(groups, &chart_of, blocks, verticals, horizontals);
    let (groups, chart_of) = merge_table_continuations(groups, &chart_of, verticals, horizontals);
    let (groups, chart_of, layout) = layout_runs(groups, &chart_of, verticals, horizontals);
    let out = read_groups(&groups, &chart_of, &layout, blocks, verticals, horizontals, &by_y);
    for x in &out {
        if let Part::Table(t) = x {
            rule_rows(t, horizontals, verticals);
            grid_cells(t, horizontals, verticals, false, &[], &[], &[]);
        }
    }
    out.into_iter().flat_map(|x| if let Part::Table(t) = x { one_row(&t) } else { vec![x] }).collect()
}

/// A table with one row is layout columns: [t], or what it holds as parts, in the table's order - a heading, a title or
/// a line under it as its cell, a row alone as a row, and rows under one heading column by column, a line of a cell
/// under that cell. A table in a grid is a table where its rules make two rows (grid_cells).
///
/// The rows counted are the ones that hold the table's columns together. A row of one cell in the first column - a
/// title over the table, a heading in it, a line of the first cell - holds none: »Sagsnr.: 1234567890« over
/// »Ejendommen: … | Dato: …« is a table with one row. A cell alone in a column after the first does: a column's head
/// over its values, which stream writes before it goes back across the gutter to the row under it. A row of values on
/// one line each between two subheadings holds the table's columns together, through the subheadings: the values under
/// »Stufe 2« in an annual report. But a row of paragraphs side by side, each cell over several lines, that stands alone
/// under a heading holds none: written one after the other, its paragraphs lose nothing, for no other row stands in
/// their columns - the two paragraphs under »Note 13 – Other expenses« and the two under »Note 14 – Gold«. Under the
/// table's head they hold: »IRO | Material IRO description« over each IRO and its description, one under each
/// subheading. They hold only with a row whose columns they stand in: a row that shares a column with them - a cell of
/// each, the one cell of its row over the other - a row of values or heads anywhere in the table, or a row of
/// paragraphs under the same heading. The tabs of the page's navigation over two layout columns share none with them,
/// each paragraph under four of the tabs, nor does the page's footer under the tabs or the years under a chart's legend
/// and axis; the description in a table's grid does, under the description of the row over it, whose number and name
/// stand apart in two cells.
///
/// A heading is a row of one cell within the first column, or a row of heads over the paragraphs under it - each
/// paragraph under one of them at most, by its middle, and one of them over two paragraphs or more - that stands first,
/// or nearer to the row under it than to the row over it: the heads of the articles in a grid of two by two,
/// »湖南：“五化”推进植保统防统治« over the two columns of its text and »广西：蔬菜产业呈现“五大亮点”« over the two of its own, are no row over
/// their texts. So is a row of heads, one or more, each over the text of its own run, where stream writes each head
/// together with that text, right before or right after it, and the head is set apart from it - the style most of the
/// text is set in is none of the head's: where stream switches across the gutter only once, it is layout columns.
/// »扎兰屯市劳务经济 / 3年总收入超过12亿元« over its article and »汝南县：挖沟修路兴水利« over the caption under its photo beside it, and »木林镇 /
/// 三项措施繁荣乡土文化« alone over its text beside the caption under a photo, stood as a table's head over the texts. A table's
/// head is written with the other heads, before stream goes back across the gutter to the row under it; and the notes
/// in the margin of a report, which stream writes one after the other after the paragraphs, are set as the notes under
/// them (»Stigning i beskæftigelsen …« over »Kvindelige indvandrere …«). Nearer to the row over it, it is a line of the
/// cell above, which stream writes after the row, and the rows around it are rows under one heading: the type of each
/// IRO under its name in the IRO table, »Negative impact (Downstream)« under »Access to products«. A row of one cell
/// last in the table has no row under it to be measured against, and stands after the rest: the title of the table
/// under a running head, the subheading of the next section under a row. A title that reaches across the first gutter
/// stands in no column, and stands apart: »Find kontaktinformationer (Smartphone browser) 2/2« centred under
/// »MainManager«.
///
/// A row of heads and the paragraphs under it are read run by run, each head before the paragraphs under it, the runs
/// cut at the gutters of the paragraphs that no head stands across, and rows that do not stand in each other's
/// columns - no cell of the one across a gutter of the other - are read one after the other: the tabs, then the
/// paragraphs under them. A paragraph of a run with no head over it that begins on the line a paragraph under a head
/// begins on stands beside it, as a note in the margin beside the first line of its paragraph, and is read in that
/// head's run, after the head: the heading »Uddannelse og beskæftigelse«, the note »Fokus på 25-64-årige indvandrere …«
/// and the paragraph »Personer, der har afsluttet …« beside it, where the note stood before the heading.
pub fn one_row(t: &Tb) -> Vec<Part> {
    let rows: Vec<Rw> = t.r().rows.clone();
    if rows.len() == 1 {
        let cells = rows[0].r().cells.clone();
        return vec![if cells.len() > 1 { Part::Row(rows[0].clone()) } else { Part::Block(cells[0].clone()) }];
    }
    if t.r().slots.as_ref().is_some_and(|s| !s.is_empty()) {
        return vec![Part::Table(t.clone())];
    }
    let cells_of = |i: usize| rows[i].r().cells.clone();
    let g = crate::tables::common_gutters(&rows);
    let mut middles: Vec<f64> = g.iter().map(|&(lo, hi)| (lo + hi) / 2.0).collect();
    py::sort_floats(&mut middles);
    let all: Vec<Blk> = rows.iter().flat_map(|r| r.r().cells.clone()).collect();
    let (x0, x1) = (min_x(&all), max_r(&all));
    // The column the cell begins in; a cell alone, centred over the table, is a title (table_rows).
    let column = |c: &Blk, r: &Rw| -> usize {
        let lh = if c.has_boxes() { py::max_of(c.r().boxes.iter().map(|b| b.lh())) } else { 0.0 };
        if r.r().cells.len() == 1 && ((c.x() + c.rt()) / 2.0 - (x0 + x1) / 2.0).abs() <= lh {
            return 0;
        }
        middles.iter().filter(|&&m| m < c.x()).count()
    };
    let k_: Vec<BTreeSet<usize>> = rows.iter().map(|r| r.r().cells.iter().map(|c| column(c, r)).collect()).collect();
    let n = rows.len();
    let baselines = |r: usize| -> Vec<f64> { boxes_in(&cells_of(r)).iter().map(|x| x.baseline()).collect() };
    // baseline to baseline, a over b
    let gap = |a: usize, b: usize| py::min_of(baselines(a)) - py::max_of(baselines(b));
    let single = |i: usize| k_[i].len() == 1 && k_[i].contains(&0);
    let m0 = middles.first().copied().unwrap_or(f64::INFINITY);
    // within the first column
    let inside = |i: usize| single(i) && cells_of(i).iter().all(|c| c.rt() <= m0);
    let paragraphs = |i: usize| k_[i].len() > 1 && cells_of(i).iter().all(|c| c.r().boxes.iter().map(|x| x.line_id()).collect::<HashSet<_>>().len() > 1);
    // the run of row j's paragraphs a block stands in: the paragraphs cut at their gutters that no cell of row i stands
    // across (as a row of heads and its paragraphs are read, below)
    let run_of = |i: usize, j: usize, c: &Blk| -> usize {
        rows[j].r().gutters().iter().filter(|&&(lo, hi)| !cells_of(i).iter().any(|h| h.x() < lo && h.rt() > hi))
            .filter(|&&(lo, hi)| (lo + hi) / 2.0 < (c.x() + c.rt()) / 2.0).count()
    };
    // stream writes each cell of row i together with the text of row i + 1 in its run, right before or right after
    // it and in one go, and the cell is set apart from that text: the style most of its letters are set in is none of
    // the cell's
    let written_with = |i: usize| -> bool {
        // the boxes of the two rows that count in stream (in_stream): (soi, row, run, cell)
        let mut items: Vec<(usize, usize, usize, u64)> = vec![];
        for r in [i, i + 1] {
            for c in cells_of(r) {
                for b in in_stream(&c).iter().flat_map(|b| b.r().boxes.clone()).collect::<Vec<_>>() {
                    items.push((b.soi(), r, run_of(i, i + 1, &c), c.id()));
                }
            }
        }
        items.sort();
        cells_of(i).iter().all(|h| {
            let at: Vec<usize> = (0..items.len()).filter(|&k| items[k].3 == h.id()).collect();
            if at.is_empty() || at[at.len() - 1] - at[0] + 1 != at.len() {
                return false;
            }
            let run = run_of(i, i + 1, h);
            let under = |k: usize| items[k].1 == i + 1 && items[k].2 == run;
            let mut letters: IndexMap<(Option<i64>, u8), usize> = IndexMap::default();
            for c in cells_of(i + 1).iter().filter(|c| run_of(i, i + 1, c) == run) {
                for x in c.r().boxes.iter() {
                    *letters.entry(style_key(&x.r())).or_default() += x.r().words.iter().map(|w| w.r().text.chars().count()).sum::<usize>();
                }
            }
            let most = letters.iter().max_by_key(|(_, n)| **n).map(|(k, _)| *k);
            let own: HashSet<(Option<i64>, u8)> = h.r().boxes.iter().map(|x| style_key(&x.r())).collect();
            most.is_some_and(|m| !own.contains(&m))
                && (at[0] > 0 && under(at[0] - 1) || at[at.len() - 1] + 1 < items.len() && under(at[at.len() - 1] + 1))
        })
    };
    // Row i is a row of heads over the paragraphs under it: each paragraph stands under one of them at most, by
    // its middle, and one of them stands over two paragraphs or more, or stream writes each of them with the text
    // under it (written_with).
    let heads = |i: usize| -> bool {
        if i + 1 >= n || cells_of(i).is_empty() || !paragraphs(i + 1) {
            return false;
        }
        let hs = cells_of(i);
        let over: Vec<Vec<Blk>> = cells_of(i + 1).iter().map(|d| {
            let m = (d.x() + d.rt()) / 2.0;
            hs.iter().filter(|c| c.x() <= m && m <= c.rt()).cloned().collect()
        }).collect();
        over.iter().all(|o| o.len() <= 1)
            && (hs.len() > 1 && hs.iter().any(|c| over.iter().filter(|o| !o.is_empty() && identical(Some(&o[0]), Some(c))).count() > 1)
                || written_with(i))
    };
    let heading = |i: usize| (inside(i) || heads(i)) && (i == 0 || i + 1 < n && gap(i, i + 1) < gap(i - 1, i));
    let apart = |i: usize| single(i) && !inside(i) || heading(i) || inside(i) && i == n - 1;
    let mut parts: Vec<Vec<usize>> = vec![];
    for i in 0..n {
        if apart(i) || parts.is_empty() {
            parts.push(vec![]);
        }
        parts.last_mut().unwrap().push(i);
    }
    // b alone of row j
    let alone = |a: &Blk, b: &Blk, j: usize| {
        let hit: Vec<u64> = cells_of(j).iter().filter(|c| overlaps(a.x(), a.rt(), c.x(), c.rt())).map(|c| c.id()).collect();
        hit == vec![b.id()]
    };
    let shares_ = |i: usize, j: usize| cells_of(i).iter().any(|a| cells_of(j).iter().any(|b| alone(a, b, j) && alone(b, a, i)));
    let holds = |i: usize, part: &[usize]| {
        if single(i) || heading(i) {
            return false;
        }
        // with a row of values or heads in the table, or of paragraphs in its part
        if paragraphs(i) {
            return (0..n).any(|j| j != i && !single(j) && !heading(j) && shares_(i, j) && (!paragraphs(j) || part.contains(&j)));
        }
        true
    };
    if parts.iter().map(|part| part.iter().filter(|&&i| holds(i, part)).count()).sum::<usize>() > 1 {
        return vec![Part::Table(t.clone())];
    }
    let across = |c: &Blk, j: usize| rows[j].r().gutters().iter().any(|&(lo, hi)| lo < hi && c.x() < lo && c.rt() > hi);
    let in_columns_ = |i: usize, j: usize| !cells_of(i).iter().any(|c| across(c, j)) && !cells_of(j).iter().any(|c| across(c, i));
    let mut out: Vec<Part> = vec![];
    for part in parts {
        let mut part: &[usize] = &part;
        if apart(part[0]) && !heads(part[0]) {
            out.extend(cells_of(part[0]).into_iter().map(Part::Block));
            part = &part[1..];
        }
        // (a row of heads over the row under it, the rows): rows in each other's columns together
        let (mut units, mut k): (Vec<(bool, Vec<usize>)>, usize) = (vec![], 0);
        while k < part.len() {
            let i = part[k];
            if heads(i) && k + 1 < part.len() {
                units.push((true, vec![i, i + 1]));
                k += 2;
                continue;
            }
            if units.last().is_some_and(|u| !u.0 && in_columns_(i, *u.1.last().unwrap())) {
                units.last_mut().unwrap().1.push(i);
            } else {
                units.push((false, vec![i]));
            }
            k += 1;
        }
        for (headed, unit) in units {
            if headed {
                // run by run, each head before the paragraphs under it
                let (i, j) = (unit[0], unit[1]);
                let cuts: Vec<f64> = rows[j].r().gutters().iter().filter(|&&(lo, hi)| !cells_of(i).iter().any(|c| c.x() < lo && c.rt() > hi))
                    .map(|&(lo, hi)| (lo + hi) / 2.0).collect();
                let cut = |c: &Blk| cuts.iter().filter(|&&m| m < (c.x() + c.rt()) / 2.0).count();
                let headed: HashSet<usize> = cells_of(i).iter().map(|c| cut(c)).collect();
                let first = |c: &Blk| if c.has_boxes() { Some(top_box(c).line_id()) } else { None };
                // a paragraph of a run with no head that begins on the line a paragraph under a head begins on is
                // read in that head's run
                let run = |c: &Blk| -> usize {
                    let r = cut(c);
                    if headed.contains(&r) || first(c).is_none() {
                        return r;
                    }
                    cells_of(j).iter().find(|d| headed.contains(&cut(d)) && first(d) == first(c)).map(|d| cut(d)).unwrap_or(r)
                };
                let items: Vec<(usize, usize, f64, Blk)> = unit.iter().flat_map(|&r| cells_of(r).into_iter().map(move |c| (r, c))).map(|(r, c)| (run(&c), r, c.x(), c)).collect();
                out.extend(py::sorted_by_key(items, |x| (x.0, x.1, x.2)).into_iter().map(|x| Part::Block(x.3)));
            } else if unit.len() == 1 && cells_of(unit[0]).len() > 1 {
                out.push(Part::Row(rows[unit[0]].clone()));
            } else {
                let items: Vec<(usize, usize, f64, Blk)> = unit.iter().flat_map(|&i| cells_of(i).into_iter().map(move |c| (i, c))).map(|(i, c)| (column(&c, &rows[i]), i, -c.top(), c)).collect();
                out.extend(py::sorted_by_key(items, |x| (x.0, x.1, x.2)).into_iter().map(|x| Part::Block(x.3)));
            }
        }
    }
    out
}

/// A row in a table in a grid: vertical rules that go the band's whole height and stand between its blocks split it
/// into cells, and the blocks between two rules are one cell, read as a region (»Opr. metode 64%« over »Ny EU-metode
/// 44%« in one cell). If no blocks stand above each other between two rules, or blocks stand side by side - several
/// columns between two rules, as in a table where the rules only separate groups of columns - the band is nothing but
/// what it was (None).
pub fn grid_row(band: &[Blk], verticals: &[Rule], horizontals: &[Rule]) -> Option<Vec<Part>> {
    // a figure whose text is read inside it - a chart, a pie with its values - is one thing, no cell's text: joined
    // into the cell between two rules, its values stood as the cell's lines and the figure lost its region - the two
    // panels of ring charts on either side of a rule, under their titles, stood as a table of two rows. Its text's
    // place in stream says nothing here (counted): stream writes the values of both rings mixed, as the tool drew them
    if band.iter().any(|b| { let r = b.r(); r.frame.is_some() && r.blocks.as_ref().is_some_and(|v| v.iter().any(|c| c.has_boxes())) }) {
        return None;
    }
    let (lo, hi) = (py::min_of(band.iter().map(|b| b.bottom())), py::max_of(band.iter().map(|b| b.top())));
    let lhs: Vec<f64> = boxes_in(band).iter().map(|x| x.lh()).collect();
    let tol = if lhs.is_empty() { 0.0 } else { py::min_of(lhs) } / 2.0;
    let mut xs: Vec<f64> = vec![];
    for &(x, y0, y1) in verticals {
        if y0 <= lo + tol && y1 >= hi - tol && !band.iter().any(|b| b.x() < x && x < b.rt()) {
            let v = py::round_to(x, 1);
            if !xs.contains(&v) {
                xs.push(v);
            }
        }
    }
    py::sort_floats(&mut xs);
    if xs.is_empty() {
        return None;
    }
    let mut cells: IndexMap<usize, Vec<Blk>> = IndexMap::default();
    for b in band {
        cells.entry(xs.iter().filter(|&&x| x < b.x()).count()).or_default().push(b.clone());
    }
    if cells.len() < 2 || cells.values().all(|c| c.len() == 1) || cells.values().any(|c| columns_of(c, false).len() > 1) {
        return None;
    }
    let mut keys: Vec<usize> = cells.keys().copied().collect();
    keys.sort();
    let mut out: Vec<Blk> = vec![];
    for k in keys {
        let part = regions_of(&cells[&k], verticals, horizontals, false);
        let mut boxes: Vec<Bx> = vec![];
        for d in &part {
            let cs: Vec<Blk> = match d {
                Part::Block(b) => vec![b.clone()],
                Part::Row(r) => r.r().cells.clone(),
                Part::Table(t) => t.r().rows.iter().flat_map(|r| r.r().cells.clone()).collect(),
            };
            boxes.extend(boxes_in(&cs));
        }
        if !boxes.is_empty() {
            out.push(block_of(boxes));
        }
    }
    if out.len() > 1 { Some(vec![Part::Row(Row::new(out))]) } else { None }
}

/// In a table in a grid - vertical rules in the gutters - where most of the rows are separated by a drawn horizontal
/// rule that goes across one of the table's gutters, two rows without a rule between them are one row: two paragraphs
/// in the same cell (»Fjernvarme: …« and »Andel af potentielle kunder …«). A table without vertical rules is left
/// alone: a LaTeX table with rules between groups of rows (»Accuracy« and »Macro-F1« under each model). And only rows
/// in the grid where a vertical rule stands between every two cells side by side: if a rule only separates the rows'
/// names from the numbers, »softmax« and »sigmoid« are two rows between two horizontal rules. The rule is looked for
/// from the lowest baseline in the row above to the highest in the row below.
///
/// And only where stream gives the lines of each cell the two rows join together (a cell over several lines is one cell
/// when stream order gives its lines together): in each column where both rows have a cell, stream writes the upper
/// cell, then the lower one, and nothing of the two rows in another column between them. Where the rules draw a box
/// around a group of rows and stream writes the group row by row, each line is a row with its values: »Net increase
/// (decrease) in fair value of investments | (929) | 17« over »Investment earnings | 18,140 | 13« in one box, and
/// »Administrative expenses« with »25« over »Distributions from investments« with »5,575,484« - joined, the values of
/// each column stood as a stack beside the stack of names, and »5,575,484« stood level with no name of its own.
pub fn rule_rows(t: &Tb, horizontals: &[Rule], verticals: &[Rule]) {
    let rows: Vec<Rw> = t.r().rows.clone();
    let gutters: Vec<G2> = t.r().gutters.clone();
    let all: Vec<Blk> = rows.iter().flat_map(|r| r.r().cells.clone()).collect();
    let y0 = py::min_of(all.iter().map(|c| c.bottom()));
    let y1 = py::max_of(all.iter().map(|c| c.top()));
    if !gutters.iter().any(|&(lo, hi)| verticals.iter().any(|&(x, a, b)| lo <= x && x <= hi && overlaps(a, b, y0, y1))) {
        return;
    }
    let rule = |a: &Rw, b: &Rw| {
        let lo = py::max_of(boxes_in(&b.r().cells).iter().map(|x| x.baseline()));
        let hi = py::min_of(boxes_in(&a.r().cells).iter().map(|x| x.baseline()));
        horizontals.iter().any(|&(y, x0, x1)| lo < y && y < hi && gutters.iter().any(|&(g0, g1)| x0 < (g0 + g1) / 2.0 && (g0 + g1) / 2.0 < x1))
    };
    let grid = |r: &Rw| {
        let cells = py::sorted_by_key(r.r().cells.clone(), |c| c.x());
        let middle = (py::min_of(cells.iter().map(|c| c.bottom())) + py::max_of(cells.iter().map(|c| c.top()))) / 2.0;
        // neighbours with one of the table's gutters between them - two blocks in the same slot (»Bestyrelsesmedlemmer«
        // and »i«) and cells above each other are not neighbours. The rule stands beside them, across the row's middle:
        // a rule that ends 0.4 pt inside the row's box, at the edge of its fill, does not separate its cells (»2.01 |
        // Opsparing efter 2025 (MTM)« under »Øvrigt«)
        cells.windows(2).filter(|w| w[0].rt() <= w[1].x() && gutters.iter().any(|&(g0, g1)| overlaps(g0, g1, w[0].rt(), w[1].x())))
            .all(|w| verticals.iter().any(|&(x, a, b)| w[0].rt() <= x && x <= w[1].x() && a <= middle && middle <= b))
    };
    // two rows that both have a cell in each of the table's columns are two rows, even without a rule between them:
    // »no« and »yes« with their four numbers each in table 5. In one grid one of the two stands only in the first
    // column, or a cell stands centred between them (»-« level with »13. plads« and »2.plads«)
    let mut midpoints: Vec<f64> = gutters.iter().map(|&(g0, g1)| (g0 + g1) / 2.0).collect();
    py::sort_floats(&mut midpoints);
    let column = |c: &Blk| midpoints.iter().filter(|&&m| m < c.x()).count();
    let full = |r: &Rw| r.r().cells.iter().map(column).collect::<HashSet<_>>().len() == midpoints.len() + 1;
    // Stream gives the lines of each cell that a over b join together.
    let together = |a: &Rw, b: &Rw| {
        let mut boxes: Vec<(usize, usize, bool)> = vec![];
        for r in [a, b] {
            let low = identical(Some(r), Some(b));
            for c in r.r().cells.iter() {
                for x in c.r().boxes.iter() {
                    boxes.push((x.soi(), column(c), low));
                }
            }
        }
        boxes.sort();
        let ca: HashSet<usize> = a.r().cells.iter().map(column).collect();
        let cb: HashSet<usize> = b.r().cells.iter().map(column).collect();
        for k in ca.intersection(&cb) {
            let i = (0..boxes.len()).filter(|&m| boxes[m].1 == *k && !boxes[m].2).max().unwrap();
            let m = (0..boxes.len()).filter(|&m| boxes[m].1 == *k && boxes[m].2).min().unwrap();
            if i > m || boxes[i..m].iter().any(|bx| bx.1 != *k) {
                return false;
            }
        }
        true
    };
    let pairs: Vec<bool> = rows.windows(2).map(|w| rule(&w[0], &w[1])).collect();
    let ruled = pairs.iter().filter(|&&p| p).count();
    if pairs.is_empty() || 2 * ruled <= pairs.len() || pairs.iter().all(|&p| p) {
        return;
    }
    let mut out: Vec<Rw> = vec![rows[0].clone()];
    for (r, apart) in rows[1..].iter().zip(&pairs) {
        let last = out.last().unwrap().clone();
        if *apart || !(grid(&last) && grid(r)) || full(&last) && full(r) || !together(&last, r) {
            out.push(r.clone());
        } else {
            let mut cells = last.r().cells.clone();
            cells.extend(r.r().cells.iter().cloned());
            let k = out.len() - 1;
            out[k] = Row::new(cells);
        }
    }
    t.w().rows = out;
}
