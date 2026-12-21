//! Tables in a grid: the cells a table's rules draw (grid_cells and its tests), and a table found from its
//! grid (grid_tables); a rule across cells (ruled_off) and the runs of columns a box stands centred over
//! (centred_over).
use crate::bands::height_of;
use crate::blocks::Blk;
use crate::boundaries::NUMBER_DEPTH;
use crate::drawing::{rule_key, FillBox, Rule, RuleKey, BASE_TOL, RULE_THICK};
use crate::geometry::overlaps;
use crate::layout::Bx;
use crate::parts::{block_of, BoxEdges, Edges, Part, Row, Slot, Table, Tb};
use crate::py;
use crate::regions::regions_of;
use crate::records::identical;
use crate::maps::{IndexMap, IndexSet};
use crate::maps::{HashMap, HashSet};

type K4 = (f64, f64, f64, f64);
type S = (usize, usize);

/// The box around a box's glyphs - its words' tight boxes from step 1 - as (l, b, r, t).
pub fn glyph_box(x: &Bx) -> K4 {
    let mut ks: Vec<K4> = x.r().words.iter().filter_map(|w| w.r().raw.as_ref().and_then(|r| r.r().box_)).collect();
    if ks.is_empty() {
        ks = vec![(x.x(), x.baseline(), x.rt(), x.top())];
    }
    (py::min_of(ks.iter().map(|k| k.0)), py::min_of(ks.iter().map(|k| k.1)), py::max_of(ks.iter().map(|k| k.2)), py::max_of(ks.iter().map(|k| k.3)))
}

/// The values grouped where they stand within tol of each other: one line per group, at its first value.
pub fn lines_at(values: Vec<f64>, tol: f64) -> Vec<f64> {
    let mut v = values;
    py::sort_floats(&mut v);
    let mut out: Vec<Vec<f64>> = vec![];
    for x in v {
        if out.last().is_none_or(|g| x - g[g.len() - 1] > tol) {
            out.push(vec![x]);
        } else {
            out.last_mut().unwrap().push(x);
        }
    }
    out.iter().map(|g| g[0]).collect()
}

pub fn nearest_line(lines: &[f64], v: f64) -> usize {
    py::min_by_key(0..lines.len(), |&i| (lines[i] - v).abs()).unwrap()
}

/// a vertical rule between column i - 1 and i through row j
pub fn wall_at(i: usize, j: usize, y: &[f64], tol: f64, vx: &[(usize, f64, f64)]) -> bool {
    vx.iter().any(|&(k, a, b)| k == i && a <= y[j + 1] + tol && b >= y[j] - tol)
}

/// a horizontal rule between row j - 1 and j through column i
#[allow(clippy::too_many_arguments)]
pub fn floor_at(i: usize, j: usize, x: &[f64], in_slot: &IndexMap<S, Vec<K4>>, nc: usize, tol: f64, hy: &[(usize, f64, f64)], y: &[f64], stops: &[(f64, f64)]) -> bool {
    let (mut lo, mut hi) = (x[i], x[i + 1]);
    if i == 0 {
        let v: Vec<f64> = in_slot.iter().filter(|((m, _), _)| *m == 0).flat_map(|(_, ks)| ks.iter().map(|k| k.0)).collect();
        lo = py::max(lo, if v.is_empty() { lo } else { py::min_of(v) });
    }
    if i == nc - 1 {
        let v: Vec<f64> = in_slot.iter().filter(|((m, _), _)| *m == nc - 1).flat_map(|(_, ks)| ks.iter().map(|k| k.2)).collect();
        hi = py::min(hi, if v.is_empty() { hi } else { py::max_of(v) });
    }
    // or the edge of the column on either side of it stops there (stops)
    hy.iter().any(|&(k, a, b)| k == j && a <= lo + tol && b >= hi - tol)
        || stops.iter().any(|&(yy, xx)| nearest_line(y, yy) == j && x[i] - tol <= xx && xx <= x[i + 1] + tol)
}

/// Between the drawn rules on each side of the line between column i - 1 and i in row j, text stands on both sides of
/// the line, and none across it at the height of either: the column is there, where its rule is not drawn. A fill over
/// the cells hides Excel's gridlines, and between two drawn rules stand several rows: a heading across the line in a
/// row of its own (»E1 | Fremtidens grønne fjernvarme« under »Indsatsområde: ENERGI«), and values in two columns in two
/// rows (»2.312.062« under R2025 and »89.960« under B2026 a row below). A cell over several columns stands alone
/// between its rules, and so does a value across the line in the row it stands in (»0,8 kN/m^2« between »Sne« and »V«).
#[allow(clippy::too_many_arguments)]
pub fn cells_apart(i: usize, j: usize, y: &[f64], tol: f64, vx: &[(usize, f64, f64)], nc: usize, in_slot: &IndexMap<S, Vec<K4>>, x: &[f64]) -> bool {
    let lo = (0..i).filter(|&m| m == 0 || wall_at(m, j, y, tol, vx)).max().unwrap();
    let hi = (i + 1..nc + 1).filter(|&m| m == nc || wall_at(m, j, y, tol, vx)).min().unwrap();
    let inside: Vec<K4> = (lo..hi).flat_map(|m| in_slot.get(&(m, j)).cloned().unwrap_or_default()).collect();
    let across: Vec<K4> = inside.iter().copied().filter(|k| k.0 < x[i] && x[i] < k.2).collect();
    let clear = |k: &K4| !across.iter().any(|a| overlaps(a.1, a.3, k.1, k.3));
    inside.iter().any(|k| k.2 <= x[i] && clear(k)) && inside.iter().any(|n| x[i] <= n.0 && clear(n))
}

pub fn slot_root(s: S, parent: &mut HashMap<S, S>) -> S {
    let mut s = s;
    while parent[&s] != s {
        let up = parent[&parent[&s]];
        parent.insert(s, up);
        s = up;
    }
    s
}

/// a gutter goes down through the lines between the two boxes, not a gap of one line alone
pub fn gutter_between(a: &Bx, b: &Bx, tol: f64) -> bool {
    if a.line_id() != b.line_id() {
        return true;
    }
    let (lo, hi) = (py::min(a.rt(), b.rt()), py::max(a.x(), b.x()));
    let line = a.r().line();
    let gaps = line.r().gaps.clone();
    gaps.iter().any(|g| {
        let g = g.r();
        lo - tol <= g.lo && g.hi <= hi + tol && (g.depth >= 2 || g.number_depth >= NUMBER_DEPTH)
    })
}

/// the lines on which two of the boxes stand side by side
pub fn stand_side_by_side(xs: &[Bx], span: &HashMap<u64, K4>, across: &dyn Fn(&Bx, &Bx) -> bool) -> HashSet<u64> {
    let mut out = HashSet::default();
    for a in xs {
        for b in xs {
            let (sa, sb) = (span[&a.id()], span[&b.id()]);
            if !identical(Some(a), Some(b)) && overlaps(sa.1, sa.3, sb.1, sb.3) && !overlaps(sa.0, sa.2, sb.0, sb.2) && across(a, b) {
                out.insert(a.line_id());
            }
        }
    }
    out
}

/// two of the boxes stand side by side on a line in columns: no other box of theirs runs across the air between them,
/// from over or under the one into over or under the other (grid_cells)
pub fn in_columns(xs: &[Bx], span: &HashMap<u64, K4>) -> bool {
    xs.iter().any(|a| xs.iter().any(|b| {
        let (sa, sb) = (span[&a.id()], span[&b.id()]);
        sa.2 < sb.0 && overlaps(sa.1, sa.3, sb.1, sb.3) && !xs.iter().any(|c| {
            let sc = span[&c.id()];
            sc.0 < sa.2 && sb.0 < sc.2
        })
    }))
}

pub fn cell_rows(c: S, cells: &IndexMap<S, Vec<S>>) -> HashSet<usize> {
    cells[&c].iter().map(|s| s.1).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn drawn_column(i: usize, x: &[f64], lh: f64, parent: &mut HashMap<S, S>, held: &IndexMap<S, Vec<Bx>>, cells: &IndexMap<S, Vec<S>>, nr: usize) -> bool {
    x[i + 1] - x[i] >= lh && (0..nr).all(|j| {
        let r = slot_root((i, j), parent);
        !held.contains_key(&r) && cells[&r].iter().map(|s| s.0).collect::<HashSet<_>>() == [i].into_iter().collect()
    })
}

/// b stands under or over a, with no more than a blank line between them: less air than two lines are high
pub fn adjacent_lines(a: &Bx, b: &Bx, span: &HashMap<u64, K4>) -> bool {
    let (sa, sb) = (span[&a.id()], span[&b.id()]);
    let air = py::max(sa.1, sb.1) - py::min(sa.3, sb.3);
    0.0 <= air && air < 2.0 * py::min(a.lh(), b.lh())
}

pub fn line_by_line(c: S, d: S, held: &IndexMap<S, Vec<Bx>>, rows_with: &IndexMap<(S, S), Vec<(Bx, Bx)>>, span: &HashMap<u64, K4>) -> bool {
    let ss: Vec<usize> = held[&c].iter().map(|x| x.soi()).collect();
    let (lo, hi) = (*ss.iter().min().unwrap(), *ss.iter().max().unwrap());
    let ps = &rows_with[&(c, d)];
    held[&d].iter().any(|x| lo < x.soi() && x.soi() < hi)
        && (0..ps.len()).any(|p| (p + 1..ps.len()).any(|q| {
            let ((x, y), (u, v)) = (&ps[p], &ps[q]);
            adjacent_lines(x, u, span) && adjacent_lines(y, v, span)
        }))
}

pub fn in_grid_row(x: &Bx, j: usize, root_of: &HashMap<u64, S>, slot: &HashMap<u64, S>, split: &HashSet<S>, cells: &IndexMap<S, Vec<S>>) -> bool {
    let c = root_of[&x.id()];
    if split.contains(&c) { slot[&x.id()].1 == j } else { cell_rows(c, cells) == [j].into_iter().collect() }
}

pub fn row_height(row: &[Slot]) -> Option<(f64, f64)> {
    let hs: Vec<(f64, f64)> = row.iter().filter_map(|b| b.cell()).map(|b| height_of(&b.r())).collect();
    if hs.is_empty() { None } else { Some((py::min_of(hs.iter().map(|h| h.0)), py::max_of(hs.iter().map(|h| h.1)))) }
}

/// A rule is drawn across the cells between them and the row under them - under their lowest line, over the row's
/// highest line, where the cells stand: a rule between two rows is the border of a cell over it, which reaches no
/// further down. »Notes«, »2025« and »2024«, each over a rule of its own, centred in height between »In millions of
/// CHF« over them and »Assets« under them, cover no row under their rules.
pub fn ruled_off(cells: &[Blk], row: &[Blk], horizontals: &[Rule]) -> bool {
    let low = py::min_of(cells.iter().flat_map(|c| c.r().boxes.iter().map(|x| x.baseline()).collect::<Vec<_>>()));
    let top = py::max_of(row.iter().flat_map(|c| c.r().boxes.iter().map(|x| x.baseline()).collect::<Vec<_>>()));
    let (x0, x1) = (py::min_of(cells.iter().map(|c| c.x())), py::max_of(cells.iter().map(|c| c.rt())));
    horizontals.iter().any(|&(y, a, b)| top < y && y < low && overlaps(a, b, x0, x1))
}

/// The runs of columns (first, last) around column k that a box (l, r) stands centred over, nearest first: the
/// runs of columns in free (first, end) that hold column k - the columns around it that it can cover - and that it is
/// centred on (centred), by how near the middle of their slots (extent(f, m), from the divider before column f to the
/// divider after column m, as a cell stands in the column whose slot holds its left edge) stands to the box's
/// middle.
pub fn centred_over(bx: (f64, f64), k: usize, extent: &dyn Fn(usize, usize) -> (f64, f64), free: (usize, usize), centred: &dyn Fn(usize, usize) -> bool) -> Vec<(usize, usize)> {
    let mid = (bx.0 + bx.1) / 2.0;
    let mut runs: Vec<(usize, usize)> = vec![];
    for f in free.0..k + 1 {
        for m in k..free.1 + 1 {
            if centred(f, m) {
                runs.push((f, m));
            }
        }
    }
    py::sorted_by_key(runs, |&(f, m)| {
        let (a, b) = extent(f, m);
        (py::sum([a, b]) / 2.0 - mid).abs()
    })
}

/// A table in a grid: the cells are what stands between the rules (they weigh more than the distances). The grid is the
/// table's horizontal rules, from the one over its first line to the one under its last, and the vertical rules between
/// them; the table's edges are the ends of its top and bottom rules. A slot stands between two neighbouring rules each
/// way, and two neighbouring slots are one cell where no rule stands between them: a rule that stops is a span - »7×7,
/// 64, stride 2« over the five columns whose vertical rules go through every other row, and »conv2 x« over the max pool
/// row and the row of brackets, whose horizontal rule begins at the third column. In a grid that found its table, a
/// vertical rule that stops in the open ends the slots beside it, and the cell over them spans them: the title over the
/// columns of a table (fills: the page's fills, which a rule goes under). A cell stands in the first slot it covers,
/// the leftmost and the top one, and the slots it covers besides are empty. Everything that stands in a cell is the
/// cell, its boxes in stream order, a space between two that stand side by side on a line and <br> between lines: the
/// bracket, the lines in it, the bracket and »×2«, which by their distances are four columns. A box stands in the slot
/// that holds the middle of its glyphs.
///
/// The grid holds the table only when the table is drawn as a grid of cells: there are vertical rules, every cell is a
/// rectangle of slots, all the table's text stands inside the grid, and the head of each column, the first cell that
/// covers that column alone, has nothing side by side: a head with several things side by side names columns that the
/// rules only separate in groups (»N  d model  d ff …« between two vertical rules in table 3) - where those columns go
/// on under it, in columns in a cell of the column under the head. A head of one thing can head the drawn column as a
/// whole, and a cell under it name its columns: names side by side on each of its lines, no value and no currency sign
/// among them - »01« over »B.I.  P.D.« over the territory's two columns of rates, ruled only between the territories,
/// whose rates stood two in a cell, »$729 $568« - where the cells under it hold numbers in those columns, two side by
/// side: a project's name with its year beside it, »新疆生产建设兵团山洪灾害防治项目实施方案 （2015 年度）«, is one thing. A cell of values
/// names no columns: »$  1,500« over the column's other fees, »153.254« over »Z  996«; nor does a mark before the text
/// of each row, over rows of text: »(a)  Transaction volume« over »(b)  Volatility of transaction volumes«, »>  8 jours
/// ouvrables …«. Elsewhere the columns are drawn, and the rules decide (they weigh more than the distances). The cells
/// under a head say what its column holds: over cells that each hold one thing, a head is one cell however its own
/// lines stand - »Number      of« over »companies      on« over »FTSE      Eurotop«, set justified over the numbers of
/// a table. Only a head with no cell under it, whose own lines are the column's rows, names columns of its own: in
/// columns on more of its lines than one, across a gutter that goes down through the lines (boundaries_of) - the rows
/// of a table whose rules draw only the column of their names. Things side by side stand in columns where no other line
/// of their cell runs across the air between them (in_columns); in a cell set justified, the words of a line stand
/// apart and a line under them runs across: »Number      of« over »the option for« in the names of the rows of the
/// third table there. Side by side on one line only is a gap in a line set justified in a narrow cell: »%      of« over
/// »labour force«; and so are gaps that each stand out on their line alone, as each line set justified in a narrow cell
/// has one: »price      trends« over »over      past« over »12      months« in the head »Consumer price trends over
/// past 12 months«. Otherwise the table stays as the distances read it. A table the distances found takes the rules
/// that stand within a line height of its text; a table that its grid found (grid_tables, grid) takes the grid's own
/// rules, all of them, also the one under a last row whose text stands at the top of a tall cell.
pub fn grid_cells(t: &Tb, horizontals: &[Rule], verticals: &[Rule], grid: bool, fills: &[FillBox], fields: &[K4], pictures: &[K4]) {
    let rows: Vec<crate::parts::Rw> = t.r().rows.clone();
    let blocks: Vec<Blk> = rows.iter().flat_map(|r| r.r().cells.clone()).collect();
    if blocks.is_empty() || blocks.iter().any(|b| b.r().frame.is_some()) {
        return;
    }
    let boxes: Vec<Bx> = blocks.iter().flat_map(|b| b.r().boxes.clone()).collect();
    if boxes.is_empty() {
        return;
    }
    let span: HashMap<u64, K4> = boxes.iter().map(|x| (x.id(), glyph_box(x))).collect();
    let spans: Vec<K4> = boxes.iter().map(|x| span[&x.id()]).collect();
    let lh = py::median(boxes.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().lh).collect::<Vec<_>>()));
    // two rules nearer than this are one: Word draws an edge as two thin boxes 0.4 pt apart
    let tol = lh / 10.0;
    let (x0, x1) = (py::min_of(spans.iter().map(|k| k.0)), py::max_of(spans.iter().map(|k| k.2)));
    let (y0, y1) = (py::min_of(spans.iter().map(|k| k.1)), py::max_of(spans.iter().map(|k| k.3)));
    let h_: Vec<Rule> = if grid {
        horizontals.to_vec()
    } else {
        horizontals.iter().filter(|&&(y, a, b)| y0 - lh <= y && y <= y1 + lh && overlaps(a, b, x0, x1)).copied().collect()
    };
    if h_.is_empty() {
        return;
    }
    let (mut top, mut bottom) = (py::max_of(h_.iter().map(|r| r.0)), py::min_of(h_.iter().map(|r| r.0)));
    // the table's edges are the ends of its top and bottom rules: a rule inside that reaches beyond them does not widen
    // the table (the rule under »Range« in a table)
    let frame: Vec<(f64, f64)> = h_.iter().filter(|&&(y, _, _)| (y - top).abs() <= tol || (y - bottom).abs() <= tol).map(|&(_, a, b)| (a, b)).collect();
    let (left, right) = (py::min_of(frame.iter().map(|f| f.0)), py::max_of(frame.iter().map(|f| f.1)));
    let v_: Vec<Rule> = verticals.iter().filter(|&&(x, a, b)| left - tol <= x && x <= right + tol && overlaps(a, b, bottom, top)).copied().collect();
    // a grid that found its table (grid) has its edges at the ends of its rules: the vertical rules go up through the
    // top row of the head, which has no rule over it (»Total | Total (s.a.; …) | Administered prices«); the frame's own
    // rules, which reach half a rule's thickness beyond the rule across, do not move the edge
    if grid {
        let t2 = v_.iter().filter(|r| r.2 > top + tol).fold(top, |m, r| py::max(m, r.2));
        let b2 = v_.iter().filter(|r| r.1 < bottom - tol).fold(bottom, |m, r| py::min(m, r.1));
        top = t2;
        bottom = b2;
    }
    // in a grid that found its table (grid), where a vertical rule stops inside it in the open, the cells on both sides
    // of it end there, and the cell beyond spans them: the edges of the columns stop under the title »8. Informationen
    // in Bezug auf den Mitteilungspflichtigen«, which goes over all of them. In the open is neither at a rule across -
    // the end meets it within a rule's thickness, for the edge of a column goes on to the far side of the rule it stops
    // at (»Total | Private consumption« under »Domestic demand«) - nor at the edge of a fill, which the rule goes
    // under: Excel draws no gridline in a filled cell, also where the line does not go on at the fill's other edge, for
    // a heading runs across it there (the edge between »AV1« and »Internationalt samarbejde og funding:« under
    // »Indsatsområde: …«). Only in a grid: the side of a box with round corners ends where the corner begins, and boxes
    // side by side are no grid (the panels under »Production 2025«) (y, x): a column's edge stops at y
    let mut stops: Vec<(f64, f64)> = vec![];
    for &(x, a, b) in &v_ {
        for end in [a, b] {
            // a fill is a box, not a thin piece of a rule
            if grid && bottom + tol < end && end < top - tol
                && !h_.iter().any(|&(y, c, d)| (y - end).abs() <= RULE_THICK && c - tol <= x && x <= d + tol)
                && !fills.iter().any(|f| {
                    let (l, b2, r, t2) = (f.0, f.1, f.2, f.3);
                    py::min(r - l, t2 - b2) > RULE_THICK && l < x && x < r && py::min((b2 - end).abs(), (t2 - end).abs()) <= RULE_THICK
                }) {
                stops.push((end, x));
            }
        }
    }
    let mut xs = vec![left, right];
    xs.extend(v_.iter().map(|r| r.0));
    let x_ = lines_at(xs, tol);
    let mut ys: Vec<f64> = h_.iter().map(|r| r.0).collect();
    ys.push(top);
    ys.push(bottom);
    ys.extend(stops.iter().map(|s| s.0));
    let mut y_ = lines_at(ys, tol);
    y_.reverse();       // from the top
    // no vertical rule inside the table: the distances read it
    if x_.len() < 3 || y_.len() < 2 {
        return;
    }
    let vx: Vec<(usize, f64, f64)> = v_.iter().map(|&(x, a, b)| (nearest_line(&x_, x), a, b)).collect();
    let hy: Vec<(usize, f64, f64)> = h_.iter().map(|&(y, a, b)| (nearest_line(&y_, y), a, b)).collect();
    let (nc, nr) = (x_.len() - 1, y_.len() - 1);
    // a rule closes a slot when it reaches across the slot from one of its lines to the other: the underline of a link
    // in a cell, from the cell's left rule to the end of the text, is no rule between two rows (»Planlægningsværktøj
    // for dagtilbud -« over »Intra«) at the table's edge a rule closes the slot as far as the column's text reaches:
    // the rule under the column heads goes on beyond the rule over them box -> the slot that holds the middle of its
    // glyphs
    let mut slot: HashMap<u64, S> = HashMap::default();
    for x in &boxes {
        let (l, b, r, tp) = span[&x.id()];
        let (cx, cy) = ((l + r) / 2.0, (b + tp) / 2.0);
        if !(x_[0] <= cx && cx <= x_[nc] && y_[nr] <= cy && cy <= y_[0]) {
            return;
        }
        let i = (0..nc).filter(|&k| x_[k] <= cx).max().unwrap().min(nc - 1);
        let j = (0..nr).filter(|&k| y_[k] >= cy).max().unwrap().min(nr - 1);
        slot.insert(x.id(), (i, j));
    }
    let mut in_slot: IndexMap<S, Vec<K4>> = IndexMap::default();
    for x in &boxes {
        in_slot.entry(slot[&x.id()]).or_default().push(span[&x.id()]);
    }
    let mut parent: HashMap<S, S> = HashMap::default();
    let mut order: Vec<S> = vec![];
    for i in 0..nc {
        for j in 0..nr {
            parent.insert((i, j), (i, j));
            order.push((i, j));
        }
    }
    for i in 0..nc {
        for j in 0..nr {
            if i + 1 < nc && !wall_at(i + 1, j, &y_, tol, &vx) && !cells_apart(i + 1, j, &y_, tol, &vx, nc, &in_slot, &x_) {
                let r = slot_root((i, j), &mut parent);
                let l = slot_root((i + 1, j), &mut parent);
                parent.insert(l, r);
            }
            if j + 1 < nr && !floor_at(i, j + 1, &x_, &in_slot, nc, tol, &hy, &y_, &stops) {
                let r = slot_root((i, j), &mut parent);
                let l = slot_root((i, j + 1), &mut parent);
                parent.insert(l, r);
            }
        }
    }
    let mut cells: IndexMap<S, Vec<S>> = IndexMap::default();
    for s in &order {
        let r = slot_root(*s, &mut parent);
        cells.entry(r).or_default().push(*s);
    }
    // every cell is a rectangle of slots
    for c in cells.values() {
        let (i0, i1) = (c.iter().map(|s| s.0).min().unwrap(), c.iter().map(|s| s.0).max().unwrap());
        let (j0, j1) = (c.iter().map(|s| s.1).min().unwrap(), c.iter().map(|s| s.1).max().unwrap());
        if c.len() != (i1 - i0 + 1) * (j1 - j0 + 1) {
            return;
        }
    }
    // cell -> its boxes, box -> its cell
    let mut held: IndexMap<S, Vec<Bx>> = IndexMap::default();
    let mut root_of: HashMap<u64, S> = HashMap::default();
    for x in &boxes {
        let c = slot_root(slot[&x.id()], &mut parent);
        held.entry(c).or_default().push(x.clone());
        root_of.insert(x.id(), c);
    }
    let anything = |_: &Bx, _: &Bx| true;
    // a list's marker alone before its item's text - a word - is no thing beside the text, as »(a)« before »Transaction
    // volume« is none: the cells are told without such markers. A grid that goes on from the page before without its
    // head has bullets before the kinds of documents at the top of its third column, »•  Orlovsskrivelser«, and they
    // named columns, so that the table fell apart into paragraphs and small tables of its bullets; so did the dashes
    // before the kinds of confidential information beside their name in »Hvad er fortrolige oplysninger?«. A sign
    // before a value is no marker: »$« before »914« stands in a column of its own
    let marker = |x: &Bx, xs: &[Bx]| {
        let r = x.r();
        let next = py::min_by_key(xs.iter().filter(|y| y.line_id() == x.line_id() && span[&y.id()].0 >= span[&x.id()].2), |y| span[&y.id()].0);
        r.words.len() == 1 && crate::write::list_marker(&r.words[0])
            && next.is_some_and(|y| y.r().words.first().and_then(|w| w.r().text.chars().next()).is_some_and(crate::unicode::isalpha))
    };
    let told: IndexMap<S, Vec<Bx>> = held.iter().map(|(c, xs)| (*c, xs.iter().filter(|x| !marker(x, xs)).cloned().collect())).collect();
    for i in 0..nc {
        let mut alone: Vec<(usize, S)> = held.keys().filter(|c| cells[*c].iter().all(|s| s.0 == i)).map(|c| (cells[c].iter().map(|s| s.1).min().unwrap(), *c)).collect();
        alone.sort();
        let lines_of = |c: &S| told[c].iter().map(|x| x.line_id()).collect::<HashSet<_>>().len();
        let text = |x: &Bx| x.r().words.iter().map(|w| w.r().text.clone()).collect::<Vec<_>>().join(" ");
        let names = |c: &S| told[c].iter().all(|x| !crate::heads::number(&text(x)) && !crate::tables::currency(&text(x)));
        let Some(k) = alone.iter().enumerate().position(|(n, (_, c))| {
            let side = stand_side_by_side(&told[c], &span, &anything);
            !side.is_empty() && (n == 0 || side.len() == lines_of(c) && names(c))
        }) else {
            continue;
        };
        let head = &told[&alone[k].1];
        let under = &alone[k + 1..];
        let values = |a: &Bx, b: &Bx| crate::heads::number(&text(a)) && crate::heads::number(&text(b));
        if under.iter().any(|(_, c)| in_columns(&told[c], &span) && (k == 0 || !stand_side_by_side(&told[c], &span, &values).is_empty()))
            || k == 0 && under.is_empty() && in_columns(head, &span) && stand_side_by_side(head, &span, &|a: &Bx, b: &Bx| gutter_between(a, b, tol)).len() > 1 {
            return;
        }
    }
    // the rows between two horizontal rules: one per pass of stream across the cells that stand in that row alone -
    // where stream comes back to a cell it has already written in the row after another one, the next row begins (a
    // cell over several lines is one cell when stream gives its lines together, otherwise each line stands in its own
    // row: »global average pool« over »1000-d fc, softmax« in both columns, written line by line across them). In which
    // order stream writes the cells does not matter: the crosses before the row's name. Where stream writes the row in
    // several passes, it is rows of the table that no rule separates, and the rows the table has without its rules
    // divide a pass as well: »Memo: Projected appropriate policy path« over »Federal funds rate« and its values. A cell
    // over several rows stands in the first row, whenever stream writes it: »setting« level with »top-1« under the row
    // of »5K-way classification«
    let mut row_of: HashMap<u64, usize> = HashMap::default();
    for (k, r) in rows.iter().enumerate() {
        for c in r.r().cells.iter() {
            for x in c.r().boxes.iter() {
                row_of.insert(x.id(), k);
            }
        }
    }
    let mut first: HashMap<S, S> = held.keys().map(|c| (*c, (cells[c].iter().map(|s| s.0).min().unwrap(), cells[c].iter().map(|s| s.1).min().unwrap()))).collect();
    // a cell over several columns that a rule closes on both sides spans them, and stands in the first; one that text
    // closes on a side (apart), where no rule is drawn, has its extent from the text beside it, and stands where its
    // text begins: under the rule that ends the head, only the row's name has its rule, and »100.0« under »Millions« of
    // the unemployed came first in a cell over the empty columns after the rule, under »Labour force« (spans) and it
    // covers the columns from there that its text stands over (centred_over): a cell that rules close is the slots
    // between them, one that text closes is its text
    let mut last: HashMap<S, usize> = HashMap::default();
    for c in held.keys() {
        let (i0, i1) = (cells[c].iter().map(|s| s.0).min().unwrap(), cells[c].iter().map(|s| s.0).max().unwrap());
        last.insert(*c, i1);
        let rows_c = cell_rows(*c, &cells);
        if i1 > i0 && (i0 > 0 && !rows_c.iter().all(|&j| wall_at(i0, j, &y_, tol, &vx)) || i1 < nc - 1 && !rows_c.iter().all(|&j| wall_at(i1 + 1, j, &y_, tol, &vx))) {
            let l = py::min_of(held[c].iter().map(|x| span[&x.id()].0));
            let r = py::max_of(held[c].iter().map(|x| span[&x.id()].2));
            let f0 = (i0..i1 + 1).filter(|&k| x_[k] <= l + tol).fold(i0, |m, k| m.max(k));
            first.insert(*c, (f0, first[c].1));
            let reach = (f0..i1 + 1).filter(|&k| x_[k] + tol < r).fold(f0, |m, k| m.max(k));
            let run = centred_over((l, r), f0, &|k, m| (x_[k], x_[m + 1]), (i0, reach), &|_, _| true)[0];
            last.insert(*c, if run.0 == f0 { run.1 } else { f0 });
        }
    }
    // a column the rules draw is the table's, also where nothing is written in it: its cells lie in it alone, all the
    // way down. The empty first column of a table that goes on from the page before, whose rows there have their
    // numbers in it. A column that a cell over several columns covers in some row is not drawn of its own: the slivers
    // between the edges of cells that do not line up; nor is one narrower than a line of the table's text, the air
    // between the two lines of a double rule. A row the rules draw empty is no row: a row holds cells a cell the rules
    // draw over several rows is one cell where stream gives its lines together (a cell over several lines is one cell
    // when stream gives its lines together). Where stream writes it line by line with a cell beside it that holds
    // several lines between two rules - a line of the one, the line of the other on its baseline, and the next line of
    // each under it, with a blank line between at most: rows that no rule separates -, each of its lines stands in the
    // row it is written in: in a ledger only the amount columns have a rule over the total, and stream writes each item
    // with its amount: »Opening stock | 3,00,000 | Sales | 20,00,000«, »Less Returns (4,000) | 2,52,000« and, a blank
    // line under it, »Closing stock | 25,400«. A cell whose lines stream writes apart, but not so, is one cell over its
    // rows: the way a drug is given, over the rows of three diagnoses, whose first line stream writes with the first of
    // them; the head over two rows of heads, half a line apart from the head beside it; the heads beside a group head,
    // which stream writes line by line across the head, half a line apart from the lines of the heads under the group
    // head (»Memo item: euro area« beside »excluding food and energy«), and whose last line and column number stand on
    // the baselines of a head and its number beside them, far apart (»Central government holdings 2)« and »1« beside
    // »Total« and »2«)
    let order_: Vec<Bx> = py::sorted_by_key(boxes.iter().cloned(), |x| x.soi());
    // (cell, cell beside it) -> the pairs of their boxes stream writes next to each other on a baseline
    let mut rows_with: IndexMap<(S, S), Vec<(Bx, Bx)>> = IndexMap::default();
    for (n, x) in order_.iter().enumerate() {
        let mut near: Vec<&Bx> = vec![];
        if n > 0 {
            near.push(&order_[n - 1]);
        }
        if n + 1 < order_.len() {
            near.push(&order_[n + 1]);
        }
        for y in near {
            if root_of[&y.id()] != root_of[&x.id()] && (y.baseline() - x.baseline()).abs() <= BASE_TOL * py::min(x.lh(), y.lh()) {
                rows_with.entry((root_of[&x.id()], root_of[&y.id()])).or_default().push((x.clone(), y.clone()));
            }
        }
    }
    // and a cell split so is rows that no rule separates for the cells beside it: the amounts of the assets beside
    // their names, which stream writes line by line with the amounts of the liabilities
    let mut split: HashSet<S> = HashSet::default();
    let mut grown = true;
    while grown {
        grown = false;
        let keys: Vec<(S, S)> = rows_with.keys().copied().collect();
        for (c, d) in keys {
            if !split.contains(&c) && cell_rows(c, &cells).len() > 1 && (cell_rows(d, &cells).len() == 1 || split.contains(&d))
                && line_by_line(c, d, &held, &rows_with, &span) {
                split.insert(c);
                grown = true;
            }
        }
    }
    // the rows, and for each the row of slots it is read from
    let (mut slots, mut origin): (Vec<Vec<Slot>>, Vec<usize>) = (vec![], vec![]);
    for j in 0..nr {
        let xs: Vec<Bx> = py::sorted_by_key(held.values().flat_map(|ys| ys.iter().cloned()).filter(|x| in_grid_row(x, j, &root_of, &slot, &split, &cells)), |x| x.soi());
        let col: Vec<usize> = xs.iter().map(|x| first[&root_of[&x.id()]].0).collect();
        // where each pass begins; the last place stream jumped back to an earlier column
        let (mut starts, mut jump): (Vec<usize>, Option<usize>) = (vec![0], None);
        for n in 1..xs.len() {
            if col[n] < col[n - 1] {
                jump = Some(n);
            }
            let s = starts[starts.len() - 1];
            if col[n] != col[n - 1] && col[s..n].contains(&col[n]) {
                // the next row begins where stream last jumped back: the column numbers »1 2« after the heads of the
                // columns to the right, before stream comes back to »3« under »Total«
                starts.push(match jump { Some(jj) if jj > s => jj, _ => n });
                jump = None;
            }
        }
        let pass_of: HashMap<u64, usize> = xs.iter().enumerate().map(|(n, x)| (x.id(), starts.partition_point(|&s| s <= n) - 1)).collect();
        let several = starts.len() > 1;
        // the rows the distances read divide a pass where they stand one under the other, not where they stand side by
        // side at one height: the heads »Manu-facturing«, »Retail trade«, … in the bottom row of the head of table 3.4,
        // each a part of its own to the distances
        let mut level: HashMap<(usize, usize), usize> = HashMap::default();
        let passes: IndexSet<usize> = xs.iter().map(|x| pass_of[&x.id()]).collect();
        for p in passes {
            let mut ks: IndexMap<usize, (f64, f64)> = IndexMap::default();
            for x in &xs {
                if pass_of[&x.id()] != p {
                    continue;
                }
                let k = row_of[&x.id()];
                let (lo, hi) = ks.get(&k).copied().unwrap_or((f64::INFINITY, f64::NEG_INFINITY));
                ks.insert(k, (py::min(lo, span[&x.id()].1), py::max(hi, span[&x.id()].3)));
            }
            let mut top_: Option<(f64, usize)> = None;
            for (k, (lo, hi)) in py::sorted_by_key(ks.into_iter(), |kv| -kv.1.1) {
                match top_.as_mut() {
                    Some(t) if !(hi <= t.0) => t.0 = py::min(t.0, lo),
                    _ => top_ = Some((lo, k)),
                }
                level.insert((p, k), top_.unwrap().1);
            }
        }
        let mut rws: IndexMap<(usize, usize), IndexMap<usize, Vec<Bx>>> = IndexMap::default();
        for x in &xs {
            let p = pass_of[&x.id()];
            let key = (p, if several { level[&(p, row_of[&x.id()])] } else { 0 });
            rws.entry(key).or_default().entry(first[&root_of[&x.id()]].0).or_default().push(x.clone());
        }
        let mut keys: Vec<(usize, usize)> = rws.keys().copied().collect();
        keys.sort();
        let mut rws: Vec<IndexMap<usize, Vec<Bx>>> = keys.iter().map(|k| rws[k].clone()).collect();
        let over: Vec<S> = held.keys().filter(|c| first[*c].1 == j && cell_rows(**c, &cells).len() > 1 && !split.contains(*c)).copied().collect();
        if !over.is_empty() && rws.is_empty() {
            rws.push(IndexMap::default());
        }
        for c in &over {
            rws[0].insert(first[c].0, py::sorted_by_key(held[c].iter().cloned(), |x| x.soi()));
        }
        for r in &rws {
            slots.push((0..nc).map(|i| match r.get(&i) {
                Some(v) if !v.is_empty() => Slot::Cell(block_of(v.clone())),
                _ => Slot::Empty,
            }).collect());
        }
        origin.extend(std::iter::repeat_n(j, rws.len()));
    }
    // what each cell covers (a cell over several columns or rows says so): its columns (last), and the rows under it -
    // all the rows read from the rows of slots it is drawn over, where it is drawn over several (»conv2 x« beside the
    // max pool row and the row of brackets), and within its own row of slots the rows that stand beside it, in its
    // height as bands are measured (height_of, as table_rows), down to a rule drawn across it (ruled_off)
    for n in 0..slots.len() {
        for i in 0..nc {
            let Some(b) = slots[n][i].cell().cloned() else { continue };
            let c = root_of[&b.r().boxes[0].id()];
            let mut m = i;
            // a line of a split cell is a cell of its row
            let ys: HashSet<usize> = if split.contains(&c) { [origin[n]].into_iter().collect() } else { cell_rows(c, &cells) };
            while m < last[&c] && slots[n][m + 1].is_none() {
                m += 1;
                slots[n][m] = Slot::Left;
            }
            let ymax = *ys.iter().max().unwrap();
            for z in n + 1..slots.len() {
                if origin[z] > ymax || (i..m + 1).any(|k| !slots[z][k].is_none()) {
                    break;
                }
                if ys.len() == 1 {
                    let (a, e) = height_of(&b.r());
                    let (c0, c1) = row_height(&slots[z]).unwrap_or((0.0, 0.0));
                    if !overlaps(a, e, c0, c1) {
                        break;
                    }
                    let row: Vec<Blk> = slots[z].iter().filter_map(|d| d.cell().cloned()).collect();
                    if ruled_off(&[b.clone()], &row, &h_) {
                        break;
                    }
                }
                slots[z][i] = Slot::Up;
                for k in i + 1..m + 1 {
                    slots[z][k] = Slot::Left;
                }
            }
        }
    }
    // a field of a form that nothing is typed in, drawn in a cell, is what the cell holds, as its text is: the column of
    // empty fields beside the labels of »1. Stamdata« is the table's (field_column); so is a column of images
    // (held_columns)
    let fielded = held_columns(fields, pictures, &x_, (y_[nr], y_[0]));
    let used: Vec<usize> = (0..nc).filter(|&i| slots.iter().any(|row| row[i].is_cell()) || fielded.contains(&i) || drawn_column(i, &x_, lh, &mut parent, &held, &cells, nr)).collect();
    let kept: Vec<Vec<Slot>> = slots.iter().map(|row| used.iter().map(|&i| row[i].clone()).collect()).collect();
    let new_rows: Vec<crate::parts::Rw> = kept.iter().map(|row| Row::new(row.iter().filter_map(|c| c.cell().cloned()).collect())).collect();
    let mut tw = t.w();
    tw.slots = Some(kept);
    tw.columns = Some(x_);
    tw.used = Some(used);
    tw.rows = new_rows;
}

/// The column of a grid - its column lines x_, from the left - that holds the middle of a field's box within the grid's
/// height (y0, y1), or None. A form's field nothing is typed in is no text, and it is written in its cell after the
/// table is read (in_cells); but its cell is the table's as a cell with text is: the labels of »1. Stamdata« in the
/// left column of a grid and the empty fields beside them in the right, »Virksomhedens navn* | « … »CVR-nr./SE-nr.* |
/// «, stood as nine paragraphs and nine fields after them, which field is which label's only in their order. The
/// columns of a grid - its column lines x_ - whose cells hold what is no text: a form's field (field_column), or
/// images, two or more: a column of screenshots, one beside each step. One image alone makes no column of its own - an
/// icon after a cell's text (»eSubmission Quick Guide.«).
fn held_columns(fields: &[K4], pictures: &[K4], x_: &[f64], ys: (f64, f64)) -> HashSet<usize> {
    let mut held: HashSet<usize> = fields.iter().filter_map(|f| field_column(f, x_, ys)).collect();
    let mut counts: HashMap<usize, usize> = HashMap::default();
    for k in pictures.iter().filter_map(|f| field_column(f, x_, ys)) {
        *counts.entry(k).or_default() += 1;
    }
    held.extend(counts.into_iter().filter(|&(_, n)| n >= 2).map(|(k, _)| k));
    held
}

fn field_column(f: &K4, x_: &[f64], (y0, y1): (f64, f64)) -> Option<usize> {
    let (cx, cy) = ((f.0 + f.2) / 2.0, (f.1 + f.3) / 2.0);
    let nc = x_.len().checked_sub(1)?;
    (nc > 0 && x_[0] < cx && cx < x_[nc] && y0 < cy && cy < y1).then(|| (0..nc).filter(|&k| x_[k] <= cx).max().unwrap().min(nc - 1))
}

/// A table drawn as a grid is found from its rules, not from the distances (where borders are drawn, they weigh more
/// than the distances). Rules that cross or touch each other are one grid, and a grid with a vertical rule inside it
/// holds the blocks that stand inside its outer rules. They are read on their own (regions_of) as one table whose cells
/// its rules decide (grid_cells): a title above the grid's top rule and a page header above it are not part of the
/// table (»Bilag 1: Mål«, »Senest redigeret 30-10-2025«), and a heading in a row of its own does not split the table in
/// several (»Indsatsområde: ENERGI«).
///
/// A grid holds a table only when it reads one: grid_cells reads its cells, and there are at least two rows and two
/// columns - a table with one row is layout columns; a column whose cells hold a form's empty fields or two or more of
/// the page's images counts as one with text (held_columns; fields, pictures: their boxes). A grid with a figure in it,
/// or with a block that stands both inside and outside it, holds none. Two rules touch when the end of one reaches the
/// other's ink, within its own thickness: the rules between the rows end at the inner edge of a thick frame, 0.6 pt
/// from its middle. The tables, each with the ids of the boxes it holds.
pub fn grid_tables(blocks: &[Blk], horizontals: &[Rule], verticals: &[Rule], h: f64, thickness: &IndexMap<(bool, RuleKey), f64>, fills: &[FillBox], fields: &[K4], pictures: &[K4]) -> Vec<(Tb, HashSet<u64>)> {
    let tol = h / 10.0;
    let rules: Vec<(bool, Rule)> = horizontals.iter().map(|r| (true, *r)).chain(verticals.iter().map(|r| (false, *r))).collect();
    let mut parent: Vec<usize> = (0..rules.len()).collect();
    fn root(parent: &mut [usize], i: usize) -> usize {
        let mut i = i;
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    // the vertical rules by their x, and the thickest of them: a horizontal rule is sought among those within its reach
    // (an x that is no number, NaN, touches nothing)
    let mut downs: Vec<(f64, usize)> = rules.iter().enumerate().filter(|(_, (across, r))| !across && r.0 == r.0).map(|(j, (_, r))| (r.0, j)).collect();
    downs.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    let width_of = |j: usize| thickness.get(&(false, rule_key(rules[j].1))).copied().unwrap_or(0.0);
    let widths: HashMap<usize, f64> = downs.iter().map(|&(_, j)| (j, width_of(j))).collect();
    let thickest = if downs.is_empty() { 0.0 } else { py::max_of(downs.iter().map(|&(_, j)| widths[&j])) };
    for i in 0..rules.len() {
        let (across, (y, a, b)) = rules[i];
        if !across {
            continue;
        }
        let u = thickness.get(&(true, rule_key((y, a, b)))).copied().unwrap_or(0.0);
        // a point more, for rounding
        let start = downs.partition_point(|d| d.0 < a - thickest / 2.0 - u - 1.0);
        for &(x, j) in &downs[start..] {
            if x > b + thickest / 2.0 + u + 1.0 {
                break;
            }
            let (_, c, d) = rules[j].1;
            let w = widths[&j];
            if a - w / 2.0 - u <= x && x <= b + w / 2.0 + u && c - u / 2.0 - w <= y && y <= d + u / 2.0 + w {
                let rj = root(&mut parent, j);
                let ri = root(&mut parent, i);
                parent[ri] = rj;
            }
        }
    }
    let mut grids: IndexMap<usize, (Vec<Rule>, Vec<Rule>)> = IndexMap::default();
    for i in 0..rules.len() {
        let (across, r) = rules[i];
        let g = grids.entry(root(&mut parent, i)).or_default();
        if across { g.0.push(r) } else { g.1.push(r) }
    }
    let centre = |x: &Bx| {
        let k = glyph_box(x);
        ((k.0 + k.2) / 2.0, (k.1 + k.3) / 2.0)
    };
    let extent = |hh: &[Rule]| (py::min_of(hh.iter().map(|r| r.1)), py::min_of(hh.iter().map(|r| r.0)), py::max_of(hh.iter().map(|r| r.2)), py::max_of(hh.iter().map(|r| r.0)));
    let area = |hh: &[Rule]| {
        let (l, b, r, t) = extent(hh);
        (r - l) * (t - b)
    };
    let mut taken: HashSet<u64> = HashSet::default();
    let mut out: Vec<(Tb, HashSet<u64>)> = vec![];
    // a grid in a grid: the outer one
    let gs = py::sorted_by_key(grids.values().filter(|g| g.0.len() > 1).cloned(), |g| -area(&g.0));
    for (hh, vv) in gs {
        let (left, bottom, right, top) = extent(&hh);
        if !vv.iter().any(|r| left + tol < r.0 && r.0 < right - tol) {
            continue;
        }
        // the ends of all its rules
        let bottom = vv.iter().fold(bottom, |m, r| py::min(m, r.1));
        let top = vv.iter().fold(top, |m, r| py::max(m, r.2));
        let inside = |p: (f64, f64)| left - tol <= p.0 && p.0 <= right + tol && bottom - tol <= p.1 && p.1 <= top + tol;
        let mut held: Vec<Blk> = vec![];
        let mut broke = false;
        for b in blocks {
            if let Some(f) = b.r().frame {
                if overlaps(f.0, f.2, left, right) && overlaps(f.1, f.3, bottom, top) {
                    // a figure told by an axis alone whose text stands inside the grid is the table's numbers between
                    // its rules, its blocks the table's: a column of policy amounts with a rule under each row, a row
                    // of sizes between the columns' rules - a figure, the table fell apart into its cells, read column
                    // by column
                    let r = b.r();
                    if r.unplotted && !r.boxes.is_empty() && r.boxes.iter().all(|x| inside(centre(x))) {
                        held.extend(r.blocks.clone().unwrap_or_default());
                        continue;
                    }
                    broke = true;
                    break;
                }
                continue;
            }
            let ins: Vec<bool> = b.r().boxes.iter().map(|x| inside(centre(x))).collect();
            if !ins.is_empty() && ins.iter().all(|&v| v) {
                held.push(b.clone());
            } else if ins.iter().any(|&v| v) {
                broke = true;
                break;
            }
        }
        if broke || held.is_empty() || held.iter().any(|b| taken.contains(&b.id())) {
            continue;
        }
        let mut rows: Vec<crate::parts::Rw> = vec![];
        for d in regions_of(&held, verticals, horizontals, false) {
            match d {
                Part::Table(t) => rows.extend(t.r().rows.iter().cloned()),
                Part::Row(r) => rows.push(r),
                Part::Block(b) => rows.push(Row::new(vec![b])),
            }
        }
        let mut it = rows.into_iter();
        let t = Table::of(it.next().unwrap(), false);
        for r in it {
            t.w().add(r);
        }
        grid_cells(&t, &hh, &vv, true, fills, fields, pictures);
        // two columns with text: an empty column the rules draw stands in a table, it does not make one - the box and
        // the line of a diagram around »integer seq.« are no table. A column of a form's empty fields is no empty
        // column: its cells hold the fields, nor is a column of images (held_columns)
        let ok = t.r().slots.as_ref().is_some_and(|s| {
            let (x_, used) = (t.r().columns.clone().unwrap_or_default(), t.r().used.clone().unwrap_or_default());
            let fielded = held_columns(fields, pictures, &x_, (bottom, top));
            s.len() >= 2 && (0..s[0].len()).filter(|&i| s.iter().any(|row| row[i].is_cell()) || used.get(i).is_some_and(|u| fielded.contains(u))).count() >= 2
        });
        if !ok {
            continue;
        }
        taken.extend(held.iter().map(|b| b.id()));
        let ids: HashSet<u64> = held.iter().flat_map(|b| b.r().boxes.iter().map(|x| x.id()).collect::<Vec<_>>()).collect();
        out.push((t, ids));
    }
    out
}
