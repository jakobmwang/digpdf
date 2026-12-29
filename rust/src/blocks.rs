//! Blocks (step 8): boxes glued under each other into blocks - a paragraph, a cell over several lines
//! (Block, stacked, line_distance, spacing_of, blocks_of), a hyphenation whose tail does not go on the head's text
//! taken apart (hyphenations_in) - and a line set into a rule (set_in_rules, rule_around).
use crate::boundaries::RULE_GLYPHS;
use crate::drawing::Rule;
use crate::geometry::overlaps;
use crate::glyphs::NOISE;
use crate::hidden::WIDE;
use crate::layout::{built_piece, math_word, Bx, Wd};
use crate::layout::Ln;
use crate::parts::BoxEdges;
use crate::py;
use crate::records::{identical, next_id, one_of, truthy, Id, Rec, Value, F};
use crate::unicode;
use crate::words::HALFWAY;
use crate::maps::IndexMap;
use crate::maps::{HashMap, HashSet};

/// Boxes above one another that follow one another in the stream: a paragraph or a cell. A figure is a block with
/// a frame: the drawing's extent, and the boxes are its labels. A formula is a block with its text on one line.
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub boxes: Vec<Bx>,
    /// (l, b, r, t) for a figure
    pub frame: Option<(f64, f64, f64, f64)>,
    /// the formula's line
    pub formula: Option<String>,
    /// a formula's number, the box after its \t
    pub number: Option<Bx>,
    /// a figure where nothing is drawn but images: written as its images and its text
    pub picture: bool,
    /// a figure told by an axis alone, nothing drawn beside it to be measured (figures_of): numbers in a series
    /// between rules, which a grid of rules reads as its table's (grid_tables)
    pub unplotted: bool,
    /// a figure drawn in bars (charts_of): its text read as text, in its region
    pub chart: bool,
    /// a chart's: the box of its bars and their axis, (l, b, r, t)
    pub plot: Option<(f64, f64, f64, f64)>,
    /// a chart's: the ids of its axes' words
    pub axis: Option<HashSet<u64>>,
    /// a chart's: the ids of the blocks of the notes set in it
    pub notes: Option<HashSet<u64>>,
    /// a figure's: the blocks it was made of, for a picture's or a chart's text to be read as text
    pub blocks: Option<Vec<Blk>>,
    /// in the page's footer: its lowest band, which stream writes first (read_page)
    pub footer: bool,
    /// in the page's running head: its highest band, which stream writes last (read_page)
    pub header: bool,
    /// the block this one continues in stream and at the line spacing, but in another style
    pub shifted: Option<Blk>,
    /// shifted, and in another size
    pub resized: bool,
    /// a bar chart's: per row, its label's boxes and its values' boxes (bar_charts)
    pub bars: Option<Vec<(Vec<Bx>, Vec<Bx>)>>,
    /// the height the page gives the block beyond its lines (height_of): turned text on a fill of its own, the fill's
    /// bottom and top (read_page); a cell over several rows, the rows it is drawn over or centred on (drawn_spans,
    /// continued)
    pub reach: Option<(f64, f64)>,
    /// the rule its one line is set into, (l, r): the line stands over what it is drawn over (set_in_rules)
    pub set_in: Option<(f64, f64)>,
    /// the record's own (identical)
    pub id: u64,
}

impl Id for Block {
    fn id(&self) -> u64 {
        self.id
    }
}

pub type Blk = Rec<Block>;

impl Block {
    /// A block of these boxes, every other field not set, and its own id - write `Block { ..Block::new(boxes) }`.
    pub fn new(boxes: Vec<Bx>) -> Block {
        Block { boxes, id: next_id(), ..Default::default() }
    }
    pub fn x(&self) -> f64 {
        py::min_of(self.boxes.iter().map(|b| b.r().x()).chain(self.frame.map(|f| f.0)))
    }
    pub fn r(&self) -> f64 {
        py::max_of(self.boxes.iter().map(|b| b.r().r()).chain(self.frame.map(|f| f.2)))
    }
    pub fn top(&self) -> f64 {
        py::max_of(self.boxes.iter().map(|b| b.r().top()).chain(self.frame.map(|f| f.3)))
    }
    pub fn bottom(&self) -> f64 {
        py::min_of(self.boxes.iter().map(|b| b.r().baseline()).chain(self.frame.map(|f| f.1)))
    }
    pub fn soi(&self) -> Option<usize> {
        self.boxes.iter().map(|b| b.r().soi()).min()
    }
}

/// (8) The boxes in stream order, and for each box the box it is glued under, when it stands under it on a line
/// below and follows it in stream (blocks_of): (ordered, {B.id: A}).
///
/// A box at the page's edge whose words all stand on other pages too, at the same place (repeats::mark) - it begins
/// higher than every box whose words do not repeat, or ends lower than every one - is the page's own, a running head or
/// a footer, and stands apart from the text's flow. Where stream goes from a box of the text to one of the edge, or the
/// other way, and the two do not glue, the box glues to the next box of its own side. A letter's running head that
/// stream writes into the text - »19. november 2025«, then the text's first line, then »Side 2 af 6« beside it, then
/// the text's second line - broke the paragraph after its first line. A chapter's number in a tab at the page's side,
/// beside the text's first two lines and no higher than the first, is no running head (»2«).
pub fn stacked(lines: &[Ln], horizontals: &[Rule], between: &[Vec<Bx>]) -> (Vec<Bx>, HashMap<u64, Bx>) {
    let idx: HashMap<u64, usize> = lines.iter().enumerate().map(|(i, l)| (l.id(), i)).collect();
    let mut ordered: Vec<Bx> = lines.iter().flat_map(|l| l.r().boxes.clone()).collect();
    ordered.sort_by_key(|b| b.r().soi());
    let repeated = |x: &Bx| {
        let x = x.r();
        !x.words.is_empty() && x.words.iter().all(|w| w.r().raw.as_ref().is_some_and(|r| r.r().repeats.is_some()))
    };
    let text: Vec<(f64, f64)> = ordered.iter().filter(|x| !repeated(x)).map(|x| (x.r().baseline(), x.r().top())).collect();
    let edge = |x: &Bx| {
        let (low, high) = (x.r().baseline(), x.r().top());
        repeated(x) && (text.iter().all(|&(_, t)| t < high) || text.iter().all(|&(b, _)| b > low))
    };
    let apart: Vec<bool> = ordered.iter().map(edge).collect();
    let after: HashMap<u64, Bx> = ordered.iter().zip(ordered.iter().skip(1)).map(|(a, b)| (a.id(), b.clone())).collect();
    let under = |a_: &Bx, b_: &Bx| -> bool {
        let (a, b) = (a_.r(), b_.r());
        let (i, j) = (idx[&a.line().id()], idx[&b.line().id()]);
        if j <= i || !overlaps(a.x(), a.r(), b.x(), b.r()) {
            return false;
        }
        let (lo, hi) = (py::max(a.x(), b.x()), py::min(a.r(), b.r()));
        if (i + 1..j).any(|k| lines[k].r().boxes.iter().any(|c| overlaps(lo, hi, c.r().x(), c.r().r()))) {
            return false;
        }
        // nor where A's line is the running head: the top line, which stream writes before everything under it, and
        // which stands farther above B than WIDE times its height - the running head as page_blocks reads it, which
        // stands apart from what is under it by its air. The body's first line, run out to the right margin under the
        // page number »18« of »SAMPLE APA-7 PAPER FOR GRADUATE STUDENTS  18«, which stream writes right before it,
        // stood with the number as its first line, and the running head was no running head
        if i == 0 {
            let head = lines[0].r();
            let written = head.boxes.iter().flat_map(|c| c.r().words.iter().map(|w| w.r().soi).collect::<Vec<_>>()).max();
            let first = written.is_some_and(|w| ordered.iter().all(|c| identical(Some(&c.r().line()), Some(&lines[0])) || c.r().soi() > w));
            let low = py::min_of(head.boxes.iter().map(|c| c.r().baseline()));
            let tall = py::max_of(head.boxes.iter().map(|c| c.r().lh()));
            if first && low - b.top() > WIDE * tall {
                return false;
            }
        }
        // nor where B's line is the page's footer, as A's line is no running head above: the bottom line, which stream
        // writes after everything over it, and which stands farther under A than WIDE times its height and farther than
        // A's text steps on - LONE times the step from the line over A, as a paragraph is set apart
        // (write::apart_by_air). The footer of a slide, »Minikursus 11-12-2024: Registrering af barsel og andet
        // familiemæssigt fravær«, stood as the last line of its last item, »Sociale forældres orlov«, and the page's
        // number as a cell of a row; the last item of an agenda set in wide steps, »Spørgsmål«, is no footer
        if j + 1 == lines.len() {
            let foot = lines[j].r();
            let written = foot.boxes.iter().flat_map(|c| c.r().words.iter().map(|w| w.r().soi).collect::<Vec<_>>()).min();
            let last = written.is_some_and(|w| ordered.iter().all(|c| identical(Some(&c.r().line()), Some(&lines[j])) || c.r().soi() < w));
            let high = py::max_of(foot.boxes.iter().map(|c| c.r().top()));
            let tall = py::max_of(foot.boxes.iter().map(|c| c.r().lh()));
            let over = (0..i).rev().find(|&k| lines[k].r().boxes.iter().any(|c| overlaps(a.x(), a.r(), c.r().x(), c.r().r())));
            let step = over.map(|k| py::min_of(lines[k].r().boxes.iter().map(|c| c.r().baseline())) - a.baseline());
            let apart = step.is_none_or(|s| a.baseline() - b.baseline() > crate::write::LONE * s);
            if last && apart && a.baseline() - high > WIDE * tall {
                return false;
            }
        }
        // nor a display formula, taken out of the lines (formulas_of): the lines over and under it are no lines of one
        // paragraph - »19, the following integral needs to be calculated« and »where θ 0 = arctan(…), …« around formula
        // 37, whose distance made the page's line spacing 5.9 em - all its words between them, on neither line: a piece
        // of B's own line taken as a formula, »2 , i ∈ M r ≜« after »antenna and define d t,0 = 0, …, d r,i = λ«,
        // stands on its baseline a rounding off, and the paragraph broke over it; the bars »| |« of »|R ′ (0)|«, set
        // apart in a font of their own between the two lines of a theorem and taken with its third line as a formula,
        // broke the theorem after its first
        let inside = |cs: &[Bx]| -> bool {
            let ys: Vec<f64> = cs
                .iter()
                .flat_map(|c| c.r().words.clone())
                .filter(|w| !w.r().raw.as_ref().is_some_and(|r| r.r().hangs == Some(true)))
                .map(|w| w.r().y)
                .collect();
            !ys.is_empty()
                && ys.iter().all(|&y| b.baseline() + NOISE * b.lh() < y && y < a.baseline() - NOISE * a.lh())
        };
        if between.iter().any(|cs| {
            inside(cs)
                && overlaps(lo, hi, py::min_of(cs.iter().map(|c| c.r().x())), py::max_of(cs.iter().map(|c| c.r().r())))
        }) {
            return false;
        }
        // a drawn rule between the two lines, under the stretch they share and reaching beyond A's text, is the border
        // between two rows: the subheading »Impacts on the extent and condition of ecosystem …« and the name under it,
        // »Soil erosion«, with the table's rule between them. An underline stays under its words. The rule reaches as
        // far as it goes on through breaks narrower than a glyph height (joined_rule): the rule under each stop's name
        // on a timetable's panel ends at the panel's edge, under the end of the longer names, and goes on across the
        // stop's times after a break of 5.8 pt - it took two and three names as one paragraph
        if horizontals.iter().any(|&(y, x0, x1)| {
            b.baseline() + b.lh() / 2.0 < y && y < a.baseline() && overlaps(lo, hi, x0, x1) && {
                let (x0, x1) = joined_rule((y, x0, x1), horizontals, a.lh());
                x0 < a.x() - a.lh() || x1 > a.r() + a.lh()
            }
        }) {
            return false;
        }
        // nor are two amounts one text where a rule is drawn between them, however short: the sum under the rule is a row
        // of its own, »289,980« under »(1,708,063)«. A sum stands right under its amounts, their right edges
        // closer than their middles; the two parts of a fraction stand centred, »2,782« over »365«. Two bare whole
        // numbers of one width may be either, »1« over »6«: one of the two has a sign, a point or a bracket
        let amount = |x: &Bx| x.r().words.iter().all(|w| {
            let t = &w.r().text;
            crate::tables::currency(t) || t.chars().any(unicode::isdigit) && !t.chars().any(unicode::isalpha)
        });
        let bare = |x: &Bx| x.r().words.iter().all(|w| w.r().text.chars().all(unicode::isdigit));
        if amount(a_) && amount(b_) && !(bare(a_) && bare(b_))
            && horizontals.iter().any(|&(y, x0, x1)| b.baseline() + b.lh() / 2.0 < y && y < a.baseline() && overlaps(lo, hi, x0, x1)) {
            // of two amounts in one text, »(54,884) (38,124)« over »$913,406«, the one over the sum
            let part = |x: &Bx, y: &Bx| {
                let (x, y) = (x.r(), y.r());
                let ws: Vec<(f64, f64)> = x.words.iter().map(|w| (w.r().x, w.r().r)).filter(|w| overlaps(w.0, w.1, y.x(), y.r())).collect();
                let amounts = x.words.iter().filter(|w| w.r().text.chars().any(unicode::isdigit)).count();
                if ws.is_empty() || amounts < 2 { (x.x(), x.r()) } else { (py::min_of(ws.iter().map(|w| w.0)), py::max_of(ws.iter().map(|w| w.1))) }
            };
            let (pa, pb) = (part(a_, b_), part(b_, a_));
            if (pa.1 - pb.1).abs() <= ((pa.0 + pa.1) / 2.0 - (pb.0 + pb.1) / 2.0).abs() + NOISE * a.lh() {
                return false;
            }
        }
        // nor where the two stand on different grounds: a fill behind the one line and not behind the other is the
        // border between two rows, as a drawn rule is - the rows of »District Totals«, light blue and white by turns,
        // which stream writes column by column, so that the twelve lines of the names and the ten values of each year
        // stood as one cell each
        if let (Some(ga), Some(gb)) = (ground(a_), ground(b_)) {
            if !same_ground(ga, gb) {
                return false;
            }
        }
        // if A has a cell to its left on its line (a bullet), A does not continue on a line that begins under that
        // cell - unless it is aligned with the cell's left edge (»• og meget, meget mere.« over »Du finder os …«)
        let a_line = a.line();
        let neighbours: Vec<Bx> = a_line.r().boxes.iter().filter(|d| d.r().r() <= a.x()).cloned().collect();
        if !neighbours.is_empty() {
            let d = py::max_by_key(neighbours.iter(), |d| d.r().r()).unwrap();
            if b.x() < d.r().r() && (b.x() - d.r().x()).abs() > a.lh() / 2.0 {
                return false;
            }
        }
        let c = after.get(&b_.id());
        let b_line = b.line();
        let before = b_line.r().boxes.iter().any(|d| d.r().r() <= b.x() && d.r().soi() < b.soi()); // a cell to the left, written before B
        // the next cell of B's row stands after B on its line as the line reads - to its right, as a page read from the
        // right is mirrored -, or behind B but under A as well, a piece of the line that stream writes after its end,
        // or a list's marker written after its item. A box that stream writes after B behind it on its line and out
        // from under A is no next cell, but the next block: B is the second line of a letter's running head, »Side 2 af
        // 3« under »10. marts 2020« in the margin, and stream goes on to the body's first line beside it, »4.2.
        // Praksis«; the running head's two lines stood as two rows of a table with the heading and its paragraph. The
        // start of a line in a footnote in Arabic, written after the line's end, stands under the line over it; the
        // dash of an item, »–«, written after the item's first line, stands in the list's hanging indent, out from
        // under the item over it, and begins its item all the same
        let marker = |c: &Bx| c.r().words.len() == 1 && crate::write::list_marker(&c.r().words[0]);
        let next_cell = c.is_some_and(|c| {
            identical(Some(&c.r().line()), Some(&b_line))
                && (c.r().x() >= b.r() || overlaps(c.r().x(), c.r().r(), a.x(), a.r()) || marker(c))
        });
        // a list's marker alone, first on its line, with its item's text after it, begins the item: it is no line of
        // the text over it - the first »o« of a sub-list under the one line of »b. Hvis der står en restsaldo, …, skal
        // du afklare om« stood as its second line, and its item as a paragraph of its own. A piece of a cell in a row
        // is no marker that begins an item, whatever it reads: »77-82)« under »SNI (68,«, beside the row's label and
        // before its values. A word whose letters the font does not tell is no sign that begins an item: it reads as a
        // sign only because its letters are lost
        let first_on_line = !b_line.r().boxes.iter().any(|d| d.r().r() <= b.x());
        if next_cell && first_on_line && marker(b_) && !b_.r().garbled && c.is_some_and(|c| c.r().x() >= b.r()) {
            return false;
        }
        !next_cell
            || before
            || a.x() > py::min_of(a_line.r().boxes.iter().map(|d| d.r().x()))
            || row_of_cells(a_, b_, &after)
            || ruled_together(a_, b_, horizontals)
    };
    let mut pairs: HashMap<u64, Bx> = HashMap::default();
    let glue = |a: &Bx, b: &Bx| under(a, b) && py::min(a.r().lh(), b.r().lh()) > 0.0;
    for (a, b) in ordered.iter().zip(ordered.iter().skip(1)) {
        if glue(a, b) {
            pairs.insert(b.id(), a.clone());
        }
    }
    // a box that stream follows with one of the other side that it does not glue to glues to the next box of its own
    // side, where that box glues to none yet: a box of the text past an edge's box beside it on its line, »Side 2 af 6«
    // after the text's first line, and a box of the edge past text that is not beside it, the text's first line under
    // »19. november 2025«. Not a label of a table that repeats past its value beside it, nor the value past the next
    // label under it: they are the table's rows (»Udskrivningsprocent | 20,8 %«)
    let direct: Vec<bool> = ordered.iter().skip(1).map(|b| pairs.contains_key(&b.id())).collect();
    // x stands beside a on its line: their heights overlap, their stretches do not
    let beside = |a: &Bx, x: &Bx| {
        let (a, x) = (a.r(), x.r());
        overlaps(a.baseline(), a.top(), x.baseline(), x.top()) && !overlaps(a.x(), a.r(), x.x(), x.r())
    };
    for i in 0..ordered.len().saturating_sub(1) {
        let a = &ordered[i];
        if apart[i] == apart[i + 1] || direct[i] || beside(a, &ordered[i + 1]) == apart[i] {
            continue;
        }
        if let Some(j) = (i + 2..ordered.len()).find(|&j| apart[j] == apart[i]) {
            let c = &ordered[j];
            if !pairs.contains_key(&c.id()) && glue(a, c) {
                pairs.insert(c.id(), a.clone());
            }
        }
    }
    (ordered, pairs)
}

/// How far the rule r reaches, at its height, where it goes on through breaks narrower than a glyph height (lh): the
/// rules at its height that begin within lh of where it ends, as rule_across reads a rule broken where a cell stands.
pub fn joined_rule(r: Rule, horizontals: &[Rule], lh: f64) -> (f64, f64) {
    let t = crate::geometry::EDGE_NOISE * lh;
    let same: Vec<(f64, f64)> = horizontals.iter().filter(|h| (h.0 - r.0).abs() <= t).map(|h| (h.1, h.2)).collect();
    let (mut lo, mut hi) = (r.1, r.2);
    loop {
        let mut grew = false;
        for &(x0, x1) in &same {
            if x0 <= hi + lh && x1 >= lo - lh && (x0 < lo || x1 > hi) {
                lo = py::min(lo, x0);
                hi = py::max(hi, x1);
                grew = true;
            }
        }
        if !grew {
            return (lo, hi);
        }
    }
}

/// The ground all of a box's letters stand on (word_fills): the paper (Value::None) or a fill's colour - None where
/// they stand on several, on a ground of no one colour (an image, a shading, a fill seen through) or on none measured.
pub fn ground(x: &Bx) -> Option<Value> {
    let mut seen: Option<Value> = None;
    for w in x.r().words.iter() {
        let raw = w.r().raw.clone()?;
        let raw = raw.r();
        let st = raw.style.as_ref()?;
        let g = st.get("background-color")?;
        for (v, n) in g.iter() {
            if *n == 0 {
                continue;
            }
            if matches!(v, Value::Bool(_)) || seen.as_ref().is_some_and(|s| s != v) {
                return None;
            }
            seen = Some(v.clone());
        }
    }
    seen
}

/// Two grounds look the same: the paper, or colours alike within rounding, 5 of 255 in each channel (like_colour) - the
/// stripes a gradient behind a paragraph is drawn in, a few units apart from line to line, are one ground: the keywords
/// beside the abstract, each line on a stripe of its own pink. White within rounding is the paper.
pub fn same_ground(a: Value, b: Value) -> bool {
    let rgb = |v: &Value| if let Value::Colour(c) = v { *c } else { (255, 255, 255) };
    let (c, d) = (rgb(&a), rgb(&b));
    (c.0 as i64 - d.0 as i64).abs() <= 5 && (c.1 as i64 - d.1 as i64).abs() <= 5 && (c.2 as i64 - d.2 as i64).abs() <= 5
}

/// A stands alone in the width of B's line, over none of its other boxes, and a drawn rule right over A and one right
/// under B reach over both, with none between them: the table draws its rows, and A and B are one row's cell. A head
/// line read as one box stands over the cells under it (»Boring Terrænkote …« over »Nr. | [m] | …«).
fn ruled_together(a_: &Bx, b_: &Bx, horizontals: &[Rule]) -> bool {
    let (a, b) = (a_.r(), b_.r());
    let (a_line, b_line) = (a.line(), b.line());
    let right = py::max_of(b_line.r().boxes.iter().map(|d| d.r().r()));
    if a_line.r().boxes.iter().any(|d| !identical(Some(d), Some(a_)) && a.r() <= d.r().x() && d.r().x() <= right) {
        return false;
    }
    if b_line.r().boxes.iter().any(|d| !identical(Some(d), Some(b_)) && overlaps(a.x(), a.r(), d.r().x(), d.r().r())) {
        return false;
    }
    let (lo, hi) = (py::max(a.x(), b.x()), py::min(a.r(), b.r()));
    let reach = |y0: f64, y1: f64| horizontals.iter().any(|&(y, x0, x1)| y0 < y && y < y1 && x0 <= lo + a.lh() && x1 >= hi - a.lh());
    reach(a.baseline() + a.lh() / 2.0, a.baseline() + 1.5 * a.lh()) && reach(b.baseline() - b.lh(), b.baseline())
}

/// B is a line of words - one of at least two letters or digits - that lines up with A, as the lines of a cell do - at
/// the left, at the right or in the middle, within half a glyph height - and stream goes on from B on A's line and B's
/// line only, and writes a box on B's line right after one on A's line that it stands under: B's line is the next line
/// of a row of cells over several lines. A glyph under the end of a line is a fraction's denominator (»&« under »…
/// 对称中心为 $ + !«).
fn row_of_cells(a_: &Bx, b_: &Bx, after: &HashMap<u64, Bx>) -> bool {
    let (a, b) = (a_.r(), b_.r());
    let tol = py::min(a.lh(), b.lh()) / 2.0;
    if !b.words.iter().any(|w| w.r().text.chars().filter(|&c| unicode::isalnum(c)).count() >= 2) {
        return false;
    }
    if !((a.x() - b.x()).abs() <= tol || (a.r() - b.r()).abs() <= tol || (a.x() + a.r() - b.x() - b.r()).abs() <= 2.0 * tol) {
        return false;
    }
    let lines = [a.line(), b.line()];
    let (mut e, mut d) = (b_.clone(), after.get(&b_.id()).cloned());
    while let Some(dd) = d.clone() {
        if !one_of(&dd.r().line(), &lines) {
            break;
        }
        if identical(Some(&dd.r().line()), Some(&lines[1]))
            && identical(Some(&e.r().line()), Some(&lines[0]))
            && overlaps(e.r().x(), e.r().r(), dd.r().x(), dd.r().r())
        {
            return true;
        }
        d = after.get(&dd.id()).cloned();
        e = dd;
    }
    false
}

/// Baseline to baseline from box A down to box B, in the smaller of their heights - from the baselines of the fractions
/// set in them (built_of): the denominator under A's line and the numerator over B's push the lines apart, and measured
/// from them, the lines of a paragraph stand at its line spacing: »are in the case (iii) from which we can write that:
/// |∇w 1 (x)| / w 1 (x) = …« over »λ(x) = w 2 (x) / w 1 (x). So the claim is proved, …« stood 2.5 em apart, 1.1 em from
/// the denominators to the numerators. Only the pieces that reach more than a quarter of an em past the ink of the
/// line's own words push it: a small fraction set in the line's height pushes nothing, and »t ∈ [−½, 0].« went on into
/// the next paragraph over the air between them.
pub fn line_distance(a: &Bx, b: &Bx) -> f64 {
    fn ys(b: &Bx, low: bool) -> Vec<f64> {
        let b = b.r();
        let raw_box = |w: &Wd| w.r().raw.as_ref().and_then(|r| r.r().box_);
        let own: Vec<(f64, f64, f64, f64)> = b.words.iter().filter(|w| !built_piece(&w.r())).filter_map(raw_box).collect();
        let mut out = vec![b.baseline()];
        if own.is_empty() {
            return out;
        }
        let edge = if low { py::min_of(own.iter().map(|k| k.1)) } else { py::max_of(own.iter().map(|k| k.3)) };
        for w in &b.words {
            let hangs = w.r().raw.as_ref().is_some_and(|r| r.r().hangs == Some(true));
            if !built_piece(&w.r()) || hangs {
                continue;
            }
            let Some(k) = raw_box(w) else { continue };
            if (if low { edge - k.1 } else { k.3 - edge }) > b.lh() / 4.0 {
                out.push(w.r().y);
            }
        }
        out
    }
    (py::min_of(ys(a, true).into_iter()) - py::max_of(ys(b, false).into_iter())) / py::min(a.r().lh(), b.r().lh())
}

/// (8) The page's line spacing, measured on the boxes glued under each other (stacked, blocks_of).
pub fn spacing_of(ordered: &[Bx], pairs: &HashMap<u64, Bx>) -> f64 {
    let distance = line_distance;
    // measured on the text: the lines of text set on a grid (Box.cell) are written as they stand, and a listing's own
    // spacing is no paragraph's - the 55 lines of a listing outnumbered the text beside it, and its line spacing (1.5
    // em at 8 pt) bridged the paragraphs of the text (2.1 em at 10 pt, against 1.3 between its lines)
    let mut text: Vec<&Bx> =
        ordered.iter().filter(|b| pairs.contains_key(&b.id()) && !(truthy(b.r().cell()) && truthy(pairs[&b.id()].r().cell()))).collect();
    if text.is_empty() {
        text = ordered.iter().filter(|b| pairs.contains_key(&b.id())).collect();
    }
    let mut distances: IndexMap<F, i64> = IndexMap::default();
    for b in text {
        *distances.entry(F(py::round_to(distance(&pairs[&b.id()], b), 1))).or_default() += 1;
    }
    py::max_by_key(distances.iter(), |(k, n)| (**n, -k.0)).map(|(k, _)| k.0).unwrap_or(0.0)
}

/// (8) Boxes glued into blocks - a paragraph, a cell over several lines.
///
/// Box B is glued under box A when B comes right after A in stream (a box's place is its first word's), and:
///
///   under       B stands on a line under A's, they overlap in x, and no box stands between them on the stretch of x
///               they share.
///   distance    baseline to baseline is under HALFWAY times the page's line spacing, measured in the smaller of the
///               two heights - a heading over body text stands far from the text measured in the text's height, close
///               measured in its own (1.0). The page's line spacing is the one that recurs most often between pairs of
///               that kind, and at a tie the smallest (1.2 em in one document; paragraphs stand at 2.4) - among the
///               pairs of text, not of text set on a grid, where there is text. The air between the lines (the distance
///               minus a line height) is too small to measure on: small swings in the line spacing double it and split
///               paragraphs in the middle.
///   style       B has the same size as A - or stands at the page's line spacing measured in the larger of the two
///               heights, so a line that is mostly a URL in a smaller font stays in its reference - and at least one
///               word in a weight and font (italic or not) that a word in A also has. A bold heading at the same line
///               spacing as the paragraph under it is not its first line (weight 804 over 440), but a line with bold
///               words in a paragraph is (»mismatch with Guard Policy Optimization (GuardPO),«). Nor is a line that
///               does not begin with an underlined word the next line of a block whose lines are all underlined, wholly
///               and not as a link, when both hold words: the underline sets a heading apart as a weight does - »4.1.3.
///               SEKRETARIATET FOR« over »SELSKABER«, both underlined, over »Ejerrollen bliver administrativt« in the
///               same font and size, »Ordinære byrådsmøder« over »På grund af sygdom kan der ved det enkelte
///               byrådsmøde«, its »kan« underlined; an underlined phrase that runs on into the next line begins it
///               underlined. A line under numbers is a sum's rule or a fraction's bar, and no heading: »38« over the
///               total »743«, »16« over »y⁶«, and »Number of Times Renewed« over the numbers it heads, »0« … »5«.
///   item        where A's block is a list item's text, its marker alone before it on its first line, B does not stand
///               apart from A by air - farther under it than LONE times the item's own line spacing (where it has one
///               line, the step from the line over it in the list, where that step is no air itself: an item of one
///               line under a heading set apart shows no spacing of its own, »En konkret beskrivelse af projektet (sæt
///               kryds):« over its note at 15 pt where the page's other items step 11.5) - nor begin out of the edge
///               its text begins at on the marker's line, toward the marker, by more than a word gap where the item's
///               lines hang at that edge: »Vejledning om forebyggelse …« under item 8's text, out at the marker's edge
///               and with air over it, begins the paragraph after the list, as »Note: See “Page Segment” …« does under
///               »2. Press the Enter key.«; glued to the item's text, each made a block across the list's gutter, and
///               the item was no row of the list. A line of an item of one line that goes back under its marker at the
///               item's spacing is its next line: »further computer-executable instructions …« under »[00117]
///               Clause 16. …«, »plejetilladelse« under »- En udtalelse …«. Nor do the item's lines hang where one of
///               them stands out of the edge: »Our revenue sources …«, a paragraph's first line set in under »• Flow
///               Control Division …«, and its next line at the margin. A line that begins with a marker of its own at
///               the item's text or in from it begins an item under it, where the list places it: »(i) any building,
///               works, plant …« under item (c), set apart by the air that sets items apart, and »(viii) paragraph 30
///               …«, its marker set flush right with those of the items over it and so out of item (c)'s text, its text
///               where theirs begins. A marker after the text on its line begins an item only where it comes before the
///               text in the stream: »NO POSTAGE« before a rule's »_« on its line is no item, and the item's text is no
///               lone sign: »√« after another »√« on a line set over two formulas. Set apart by air, B is still the
///               item's where it begins a paragraph at the item's text edge or in from it that goes on there, less than
///               an empty line under the item and with no marker before it at its height: the later paragraphs of »–
///               Pour les autres secteurs …« - while »Excludes …« after »(1)« and the text after »⁽⁸⁾«, set over its
///               line, begin items, and the page's foot under the last item is none of its paragraphs. An index set
///               under a line is no line of the item, and the lines step in points: »• Letting one of {c, −c, …}«, a
///               line set higher than the next, and »the previous case.« goes on, as »one side (either from …« goes on
///               under »[43] Since the divergence …« over the »0« set under its lines.
///   not a row   the box after B in stream does not stand on B's line, there is a cell to the left of B on the line
///               that stream wrote before B, or A does not stand first on its line. Otherwise B begins a row: »Litra,
///               nr.« under »Damplokomotiver« is the first cell in a row and not the second line of a cell, while »og
///               opmærkning« under »Dokumentforståelse - parsing« is followed by the cell to the right a line higher
///               up, »værdi;« under »Karakteristisk« has »Laster;« to its left, and »6 hverdage efter …« has »13.1« in
///               front of it, so »købsaftalen deponeres …« under it is the cell's second line, even though »kr.« and
///               the amount stand on it - while »Adresse:« under »Navn:« begins a row. Nor where B's line is the next
///               line of a row of cells over several lines: stream goes on from B on the two lines only and writes a
///               box on B's line right after one on A's line that it stands under - »du Nord)« under »(hors Afrique«,
///               then »Amériques«, then »Pacifique« under »Asie-«, in the head of the tables of production prices, set
///               at the foot and written cell by cell. A line of a paragraph is followed in stream by the paragraph's
///               next line. Nor where the table draws its rows and A, alone on its line, and B stand between the same
///               two rules: »Neu ausgereichte/erworbene finanzielle Vermögenswerte« over »(Zugänge) | 728 | …«, ruled
///               over the one and under the other.
pub fn blocks_of(lines: &[Ln], horizontals: &[Rule], between: &[Vec<Bx>]) -> Vec<Blk> {
    let out = glued(lines, horizontals, between);
    hyphenations_in(&out);
    out
}

/// Whether box x holds a word of two letters or more.
fn lettered(x: &Bx) -> bool {
    x.r().words.iter().any(|w| w.r().text.chars().filter(|&c| unicode::isalpha(c)).count() >= 2)
}

/// The word gap of an item's lines (out_of_item); where they have none, a script set in squares, a quarter of a square.
fn gap_of(boxes: &[Bx], first: &Bx) -> f64 {
    let mut gaps: Vec<f64> = vec![];
    for x in boxes {
        let ws = py::sorted_by_key(x.r().words.clone(), |w| w.r().x);
        for p in ws.windows(2) {
            let (u, v) = (p[0].r(), p[1].r());
            if v.x > u.r {
                gaps.push(v.x - u.r);
            }
        }
    }
    if gaps.is_empty() { crate::layout::SQUARE_GAP * first.r().lh() } else { py::median(gaps.iter().copied()) }
}

/// Line b is no line of the list item whose text block blk is, under blk's last line a: blk's first box stands right
/// after a marker on its line, the marker alone in its box and first on the line (write::list_marker) - or last, where it
/// comes before the text in the stream - and b stands apart from a by air, farther under it than LONE times the item's own line
/// spacing (where it has one line, the step from the line over it, where that is no air), or b begins out of the edge
/// the item's text begins at on the marker's line, toward the marker, by more than a word gap where the item's lines
/// after its first hang at that edge. Set apart by air, b is still the item's where it begins a paragraph at the
/// edge or in from it that goes on there - its next line begins no farther out - with no marker before it, less than
/// an empty line under the item. A line that begins
/// with a marker of its own at the item's text or in from it, or whose text after its marker begins where the text
/// after the marker of a line of the item begins, is none of these. A box whose baseline stands within half a line's
/// height of the line before it, an index set under or over it, is no line of the item.
fn out_of_item(lines: &[Ln], blk: &Blk, a: &Bx, b: &Bx, p: f64) -> bool {
    let boxes = blk.r().boxes.clone();
    let Some(first) = boxes.first() else { return false };
    let on = py::sorted_by_key(first.r().line().r().boxes.clone(), |x| x.x());
    let Some(k) = on.iter().position(|x| x.id() == first.id()) else { return false };
    let marker = |x: &Bx| x.r().words.len() == 1 && crate::write::list_marker(&x.r().words[0]);
    // the marker stands where the item's text begins: left of it, or right of it where it comes before the text in
    // the stream - a line that runs right to left on a page the reader did not mirror - and the item's text is no
    // lone sign: two radical signs set over their formulas' lines are no marker and its item
    let rtl = if marker(first) {
        return false;
    } else if k == 1 && marker(&on[0]) {
        false
    } else if k + 2 == on.len() && marker(&on[k + 1]) && on[k + 1].r().soi() < first.r().soi() {
        true
    } else {
        return false;
    };
    // a word gap, no wider than half a line's height: the gaps of a justified line stretch
    let gap = py::min(gap_of(&boxes, first), first.r().lh() / 2.0);
    // a line that begins with a marker of its own begins an item under this one, whose place the list decides
    // (write::list_of), where the marker stands at the item's text or in from it, or, in from the item's own marker,
    // the text after it begins where the text after the marker of a line of the item begins - a column of markers set
    // flush right, »(viii)« left of the text »(i)« stands in from; a marker under the item's own begins the next item
    let read = |x: &Bx| py::sorted_by_key(x.r().words.clone(), |w| if rtl { -w.r().r } else { w.r().x });
    let after = |x: &Bx| -> Option<f64> {
        let ws = read(x);
        (ws.len() > 1 && crate::write::list_marker(&ws[0])).then(|| if rtl { ws[1].r().r } else { ws[1].r().x })
    };
    let mark = &on[if rtl { k + 1 } else { 0 }];
    let nested = read(b).first().is_some_and(crate::write::list_marker)
        && ((if rtl { b.rt() <= first.rt() + gap } else { b.x() >= first.x() - gap })
            || (if rtl { b.rt() < mark.rt() - gap } else { b.x() > mark.x() + gap })
                && after(b).is_some_and(|t| boxes[1..].iter().filter_map(after).any(|u| (u - t).abs() <= gap)));
    if nested {
        return false;
    }
    // the item's lines: a box whose baseline stands within half a line's height of the line before it - an index set
    // under it or over it - is none (heights, not tops: a formula's glyphs may reach far over the line's)
    let mut rows: Vec<Bx> = vec![];
    for x in &boxes {
        match rows.last_mut() {
            Some(l) if (l.baseline() - x.baseline()).abs() < py::max(l.lh(), x.lh()) / 2.0 => {
                if x.lh() > l.lh() {
                    *l = x.clone();
                }
            }
            _ => rows.push(x.clone()),
        }
    }
    let a = rows.last().unwrap_or(a);
    // the item's own line spacing: between its lines, or where it has one, from the line over it in the list - the
    // nearest line over its first that stands over its text - where that is no farther than a block's lines stand
    // - in points, as the lines of one item may be set in heights of their own: »{c, −c, 1 − c, c − 1}« sets a line
    // higher than the next
    let step = |u: &Bx, v: &Bx| line_distance(u, v) * py::min(u.r().lh(), v.r().lh());
    let steps: Vec<f64> = rows.windows(2).map(|w| step(&w[0], &w[1])).collect();
    let over = || {
        let at = lines.iter().position(|l| l.id() == first.r().line().id())?;
        let o = (0..at).rev().find_map(|k| lines[k].r().boxes.iter().find(|c| overlaps(c.x(), c.rt(), first.x(), first.rt())).cloned())?;
        let d = line_distance(&o, first);
        (d > 0.0 && d <= HALFWAY * p).then(|| step(&o, first))
    };
    let spacing = if steps.is_empty() { over() } else { Some(py::min_of(steps.iter().copied())) };
    // the edge is where the item's text begins on the marker's line; how far a line begins out of it, toward the
    // marker (in from it where that is less than nothing)
    let out = |x: &Bx| if rtl { x.rt() - first.rt() } else { first.x() - x.x() };
    if let Some(s) = spacing.filter(|&s| step(a, b) > crate::write::LONE * s) {
        // set apart by air, b is still the item's where it begins a paragraph at the edge or in from it that goes on
        // there - its next line, at no more than LONE times the spacing, begins no farther out than the edge - no
        // marker stands before it, as one does before another item's text (at its height: »⁽⁸⁾« is set over the
        // line), and the air is less than an empty line; a paragraph whose next line goes back out of the edge is set
        // in at its first line only
        let Some(at) = lines.iter().position(|l| l.id() == b.r().line().id()) else { return true };
        let item = lines[at.saturating_sub(2)..(at + 3).min(lines.len())].iter().any(|l| {
            l.r().boxes.iter().any(|c| {
                c.id() != b.id()
                    && marker(c)
                    && overlaps(c.baseline(), c.top(), b.baseline(), b.top())
                    && if rtl { c.x() >= b.rt() - gap && c.rt() <= mark.rt() + gap } else { c.rt() <= b.x() + gap && c.x() >= mark.x() - gap }
            })
        });
        let next = lines[at + 1..].iter().find_map(|l| {
            l.r().boxes.iter().find(|c| {
                overlaps(c.x(), c.rt(), b.x(), b.rt()) && b.baseline() - c.baseline() >= py::max(b.lh(), c.lh()) / 2.0
            }).cloned()
        });
        let goes_on = next.as_ref().is_some_and(|c| step(b, c) <= crate::write::LONE * s && out(c) <= gap);
        return !(out(b) <= gap && !item && goes_on && step(a, b) < 2.0 * s);
    }
    rows.len() > 1 && rows[1..].iter().all(|x| out(x).abs() <= gap) && out(b) > gap
}

/// All letters of box x are underlined, and none of its words is a link's.
pub fn underlined(x: &Bx) -> bool {
    matches!(underline_of(x), (on, 0, false) if on > 0)
}

/// The first word of box x has underlined letters.
fn begins_underlined(x: &Bx) -> bool {
    x.r().words.first().and_then(|w| w.r().raw.clone()).is_some_and(|raw| {
        raw.r().style.as_ref().and_then(|st| st.get("underline")).is_some_and(|u| u.get(&Value::Bool(true)).copied().unwrap_or(0) > 0)
    })
}

/// The letters of box x that are underlined and those that are not, and whether a word of it is a link's.
fn underline_of(x: &Bx) -> (i64, i64, bool) {
    let (mut on, mut off, mut link) = (0, 0, false);
    for w in &x.r().words {
        let Some(raw) = w.r().raw.clone() else { continue };
        let raw = raw.r();
        if let Some(u) = raw.style.as_ref().and_then(|st| st.get("underline")) {
            on += u.get(&Value::Bool(true)).copied().unwrap_or(0);
            off += u.get(&Value::Bool(false)).copied().unwrap_or(0);
        }
        link |= raw.inline.iter().flatten().any(|run| run.2.is_some());
    }
    (on, off, link)
}

/// blocks_of's blocks, before a hyphenation's tail is asked again where it stands (hyphenations_in).
fn glued(lines: &[Ln], horizontals: &[Rule], between: &[Vec<Bx>]) -> Vec<Blk> {
    let (ordered, pairs) = stacked(lines, horizontals, between);
    let distance = line_distance;
    let p = spacing_of(&ordered, &pairs);
    let mut out: Vec<Blk> = vec![];
    let mut block: HashMap<u64, Blk> = HashMap::default();
    for b in &ordered {
        let a = pairs.get(&b.id());
        let ((sa, va), (sb, vb)) = match a {
            Some(a) => (a.r().style(), b.r().style()),
            None => ((None, vec![]), (None, vec![])),
        };
        let shift = (sa.is_some() && sb.is_some() && sa != sb && {
            let (a, b) = (a.unwrap().r(), b.r());
            (a.baseline() - b.baseline()) / py::max(a.lh(), b.lh()) > p
        }) || (!va.is_empty() && !vb.is_empty() && !va.iter().any(|x| vb.contains(x)))
            || a.is_some_and(|a| {
                let boxes = &block[&a.id()].r().boxes;
                boxes.iter().all(underlined)
                    && boxes.iter().any(lettered)
                    && !begins_underlined(b)
                    && lettered(b)
            })
            || a.is_some_and(|a| out_of_item(lines, &block[&a.id()], a, b, p));
        if let Some(a) = a.filter(|a| distance(a, b) <= HALFWAY * p && !shift) {
            let blk = block[&a.id()].clone();
            blk.w().boxes.push(b.clone());
            block.insert(b.id(), blk);
        } else {
            // in another weight or font, B may be a cell's next line in its own style - in another size too: a
            // head cell's unit under its title (regions_of)
            let near = a.is_some_and(|a| distance(a, b) <= HALFWAY * p);
            let shifted = if near { Some(block[&a.unwrap().id()].clone()) } else { None };
            out.push(Rec::new(Block { shifted, resized: near && sa != sb, ..Block::new(vec![b.clone()]) }));
            block.insert(b.id(), out.last().unwrap().clone());
        }
    }
    out
}

/// Where a line number stands to the line it numbers (line_numbers): in the line, before its text or after it, or
/// alone on an empty line, as a line of its own before or after the line of the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Before,
    After,
    LineBefore,
    LineAfter,
}

/// The page's line numbers, taken out of its lines, each with the box of the text it stands with and where it stands to
/// it: [(number, that box's id, place)]. A column of running numbers - each one more than the one over it, all of the
/// column's numbers, each alone at the beginning or the end of its line or on an empty line - that numbers the lines of
/// the text beside it is no column and no table: the text is read as its sections, paragraphs and headings, and each
/// number stands in its line. »388 | supplied by the National Institute on Drug Abuse (Research Tech-« and »255 |
/// Accessory dwelling unit (ADU): …« were each line a row of a table, the paragraphs and headings lost. They number
/// lines and not items where, read without them, the text beside them is sections - blocks, or the paragraphs a block
/// is written as - that go on over several of the numbered lines, with no line between the first number and the last
/// that has none: a list whose items stand one to a line reads as one block without its numbers, the lines of a
/// footnote or an item over several lines have one number, and a table's numbered rows are no block of two lines. A
/// number on an empty line stands as a line of its own after the line the number over it numbers - before the first
/// numbered line, where none stands over it (»245« between »244 EXHIBIT A« and »246 Chapter 23«).
pub fn line_numbers(lines: &[Ln], drawing: &crate::drawing::Drawing, between: &[Vec<Bx>]) -> Vec<(Bx, u64, Place)> {
    let horizontals = &drawing.horizontals;
    let value = |x: &Bx| -> Option<u64> {
        let r = x.r();
        if r.words.len() != 1 || r.formula_box || r.garbled {
            return None;
        }
        let t = r.words[0].r().text.clone();
        (!t.is_empty() && t.chars().all(|c| c.is_ascii_digit())).then(|| t.parse().ok()).flatten()
    };
    // the numbers alone in a box of their own, in columns (boxes over each other in x): at a line's beginning or end,
    // or in the gutter between two layout columns of text, with words on both sides of them - »5« … »40« between the
    // columns of a patent. A year between a paragraph and an amount beside it, »plans | 2009 | $ 23.5«, is a table's
    let lettered = |b: &Bx| b.r().words.iter().any(|w| w.r().text.chars().any(|c| c.is_alphabetic()));
    let mut found: Vec<(Bx, u64)> = vec![];
    for l in lines {
        let bs = py::sorted_by_key(l.r().boxes.iter().cloned(), |b| b.x());
        for (k, b) in bs.iter().enumerate() {
            if k == 0 || k + 1 == bs.len() || lettered(&bs[k - 1]) && lettered(&bs[k + 1]) {
                if let Some(v) = value(b) {
                    found.push((b.clone(), v));
                }
            }
        }
    }
    found.sort_by(|a, b| a.0.x().partial_cmp(&b.0.x()).unwrap_or(std::cmp::Ordering::Equal));
    // a column's numbers are set in one weight and slant: the page number »5« in bold under the line numbers of a
    // patent is none of them. Not in one size: an OCR layer sets each word in the size of its box
    let mut styles: Vec<Vec<(bool, bool)>> = vec![];
    for f in &found {
        let st = f.0.r().style().1;
        if !styles.contains(&st) {
            styles.push(st);
        }
    }
    let mut columns: Vec<Vec<(Bx, u64)>> = vec![];
    for st in &styles {
        let mut right = f64::NEG_INFINITY;
        let first = columns.len();
        for f in found.iter().filter(|f| f.0.r().style().1 == *st) {
            if columns.len() == first || f.0.x() > right {
                right = f.0.rt();
                columns.push(vec![f.clone()]);
            } else {
                right = py::max(right, f.0.rt());
                columns.last_mut().unwrap().push(f.clone());
            }
        }
    }
    // the columns that run, from the top: each number more than the one over it by the same step, all of the column's
    // numbers - the page numbers of a contents run only in stretches, »33«, »35«, »36«, »36«, »37« …. The step is one
    // where every line has its number, and more where only every fifth line has one, »5«, »10«, »15« …
    let mut runs: Vec<Vec<Bx>> = vec![];
    let mut steps: Vec<u64> = vec![];
    for mut c in columns {
        c.sort_by(|a, b| b.0.baseline().partial_cmp(&a.0.baseline()).unwrap_or(std::cmp::Ordering::Equal));
        let step = if c.len() >= 2 && c[1].1 > c[0].1 { c[1].1 - c[0].1 } else { 0 };
        if step >= 1 && c.windows(2).all(|w| w[0].1 + step == w[1].1) {
            runs.push(c.into_iter().map(|p| p.0).collect());
            steps.push(step);
        }
    }
    if runs.is_empty() {
        return vec![];
    }
    let kept: Vec<Vec<Bx>> = lines.iter().map(|l| l.r().boxes.clone()).collect();
    let take = |runs: &[Vec<Bx>]| {
        let out: std::collections::HashSet<u64> = runs.iter().flatten().map(|x| x.id()).collect();
        for (l, bs) in lines.iter().zip(&kept) {
            l.w().boxes = bs.iter().filter(|b| !out.contains(&b.id())).cloned().collect();
        }
    };
    take(&runs);
    let blocks = glued(lines, horizontals, between);
    // each box's section: its block, or the paragraph of it the block is written as (write::paragraphs) - a page of a
    // bill set without air between its paragraphs is one block, and the indent of their first lines sets them apart
    let mut section_of_box: HashMap<u64, usize> = HashMap::default();
    for b in &blocks {
        let texted: Vec<Bx> = b.r().boxes.iter().filter(|x| !x.r().text().is_empty()).cloned().collect();
        for p in crate::write::paragraphs(&texted) {
            let k = section_of_box.len();
            for x in &p {
                section_of_box.insert(x.id(), k);
            }
        }
    }
    // each number with the box of its line's text nearest to it; None on an empty line
    let anchor = |x: &Bx| -> Option<Bx> {
        let l = x.r().line();
        let bs = l.r().boxes.clone();
        py::min_by_key(bs.iter(), |b| py::max(x.x() - b.rt(), b.x() - x.rt())).cloned()
    };
    // what is drawn on the page, as boxes: images, fills, curves, shapes and rules
    let drawn: Vec<crate::geometry::Box4> = drawing.images.iter().copied()
        .chain(drawing.fill.iter().map(|f| (f.0, f.1, f.2, f.3)))
        .chain(drawing.curves.iter().map(|c| (c.0, c.1, c.2, c.3)))
        .chain(drawing.shapes.iter().copied())
        .chain(drawing.horizontals.iter().map(|&(y, a, e)| (a, y, e, y)))
        .chain(drawing.verticals.iter().map(|&(x, a, e)| (x, a, x, e)))
        .collect();
    let mut out: Vec<(Bx, u64, Place)> = vec![];
    let mut taken: Vec<Vec<Bx>> = vec![];
    for (run, step) in runs.into_iter().zip(steps) {
        // where only every step-th line has its number, the numbers count places on the page, also beside a figure, and
        // a figure's label is no line of text: »OH« in the structure across the page from the gutter's »35«. A label is
        // a box that stands in what is drawn, a curve or an image - the strokes of a drawing on a scan too
        // (scan_strokes) - or at its edge, a line's height from it: »OH« under the bond it ends
        let figures: Vec<crate::geometry::Box4> = drawing.images.iter().copied().chain(drawing.curves.iter().map(|c| (c.0, c.1, c.2, c.3))).collect();
        let in_figure = |b: &Bx| {
            let m = b.lh();
            figures.iter().any(|f| f.0 - m <= b.x() && b.rt() <= f.2 + m && f.1 - m <= b.baseline() && b.top() <= f.3 + m)
        };
        let at: Vec<Option<Bx>> = run.iter().map(&anchor).map(|a| a.filter(|b| step == 1 || !in_figure(b))).collect();
        // a line's text, not numbers: the years of a chart's axis beside the next column's are no lines of text, nor
        // are a table's years beside its amounts, »2019 …… $ 575,000«. A line is numbers where what stands on it has a
        // digit and no letter: a number's sign, currency, brackets and separators are no letters, and they may stand
        // apart from it (»$«); »***« between two paragraphs is no number
        let numbers = |bs: &[Bx]| {
            let t: String = bs.iter().flat_map(|b| b.r().words.iter().map(|w| w.r().text.clone()).collect::<Vec<_>>()).collect();
            t.chars().any(|c| c.is_numeric()) && !t.chars().any(|c| c.is_alphabetic())
        };
        if run.iter().any(|x| numbers(&x.r().line().r().boxes)) {
            continue;
        }
        let mut per: HashMap<usize, usize> = HashMap::default();
        for b in at.iter().flatten() {
            if let Some(k) = section_of_box.get(&b.id()) {
                *per.entry(*k).or_default() += 1;
            }
        }
        // the numbers number lines: a section has two of them at least, and they go on over two sections at least - the
        // entries of a contents, each on a line and »55« to »60« beside them, are one block without their numbers where
        // only every step-th line has its number, the numbers' even spacing tells that they count lines (below), and a
        // paragraph may hold one of them or all; but they stand beside text, two of them at least, or they count no
        // lines, and there are three of them at least, as two numbers are always evenly apart: a chapter's »1« in the
        // head and the page's »53« at the foot are no count of lines
        if step == 1 && (per.len() < 2 || !per.values().any(|&n| n >= 2)) || step > 1 && run.len() < 3 || at.iter().flatten().count() < 2 {
            continue;
        }
        // and every line of the text beside them between the first and the last has one, in the blocks between too: the
        // second line of a footnote has none (»1 | The key ingredients in scope for KPI #20 …«), nor have the headings
        // between the numbered labels of a legend, »Pollution« between »3 | Energy consumption and mix« and »4 | Water
        // pollution«. A line is numbered where a number stands on its baseline (BASE_TOL in the line's height): a piece
        // of the line read as a line of its own, its baseline off by the raised »◦«, too - »and rotations to 1.5 ◦«
        // before ») via a one-sample t-test«
        let numbered = |b: &Bx| run.iter().any(|x| (x.baseline() - b.baseline()).abs() <= crate::drawing::BASE_TOL * b.lh());
        let (lo, hi) = (py::min_of(run.iter().map(|x| x.baseline())), py::max_of(run.iter().map(|x| x.baseline())));
        let (x0, x1) = (py::min_of(at.iter().flatten().map(|b| b.x())), py::max_of(at.iter().flatten().map(|b| b.rt())));
        let beside = |b: &Bx| lo <= b.baseline() && b.baseline() <= hi && overlaps(x0, x1, b.x(), b.rt());
        // what floats between the numbered lines stands outside the numbering: a figure with its caption, a table with
        // its number and title, a box of code - a manuscript numbers the lines of its running text and skips them, »75«
        // over the figure and »76« under its caption. It is a section none of whose lines has a number, with something
        // drawn - an image, a rule, a fill - between the numbered line over it and the one under it. A heading between
        // the numbered labels of a legend floats in nothing drawn (»Pollution«), nor do the lines of footnotes under
        // their numbers
        let counted: std::collections::HashSet<usize> = blocks.iter()
            .flat_map(|k| k.r().boxes.iter().filter(|b| beside(b) && numbered(b)).filter_map(|b| section_of_box.get(&b.id()).copied()).collect::<Vec<_>>())
            .collect();
        let mut span: HashMap<usize, (f64, f64)> = HashMap::default();
        for k in &blocks {
            for b in &k.r().boxes {
                if let Some(&i) = section_of_box.get(&b.id()) {
                    let e = span.entry(i).or_insert((f64::INFINITY, f64::NEG_INFINITY));
                    *e = (e.0.min(b.baseline()), e.1.max(b.top()));
                }
            }
        }
        let floats = |i: usize| -> bool {
            let (bottom, top) = span[&i];
            let over = py::min_by_key(run.iter().filter(|x| x.baseline() > top), |x| x.baseline());
            let under = py::max_by_key(run.iter().filter(|x| x.baseline() < bottom), |x| x.baseline());
            let (Some(o), Some(u)) = (over, under) else { return false };
            let lo = u.r().line().r().boxes.iter().map(|b| b.top()).fold(u.top(), f64::max);
            let hi = o.r().line().r().boxes.iter().map(|b| b.baseline()).fold(o.baseline(), f64::min);
            drawn.iter().any(|d| lo <= d.1 && d.3 <= hi && overlaps(x0, x1, d.0, d.2))
        };
        let outside = |b: &Bx| section_of_box.get(&b.id()).is_some_and(|&k| !counted.contains(&k) && floats(k));
        if step == 1 {
            let every = blocks.iter().all(|k| k.r().boxes.iter().all(|b| !beside(b) || numbered(b) || outside(b)));
            if !every {
                continue;
            }
        } else {
            // where only every step-th line has its number, each number stands on the line it counts: the numbers count
            // the lines where they stand, blank lines between paragraphs included, so from the first number to the last
            // there are as many lines of the text beside them as the numbers grow, and each number is less than half a
            // line from where that count puts it (an OCR box sits a little off). A column of the amounts »10«, »20«,
            // »30« in a table's rows stands one row apart for each step of ten
            let tol = crate::drawing::BASE_TOL * py::median(run.iter().map(|x| x.lh()));
            // the line pitch of the text beside, measured in each block on its own: the lines of two layout columns
            // on a scan stand a little apart in height, and taken together they seem twice as close
            let mut steps_beside: Vec<f64> = vec![];
            for k in &blocks {
                let mut ys: Vec<f64> = k.r().boxes.iter().filter(|b| beside(b)).map(|b| b.baseline()).collect();
                ys.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
                ys.dedup_by(|a, b| (*b - *a).abs() <= tol);
                steps_beside.extend(ys.windows(2).map(|w| w[0] - w[1]));
            }
            if steps_beside.is_empty() {
                continue;
            }
            let pitch = py::median(steps_beside.iter().copied());
            let values: Vec<f64> = run.iter().map(|x| value(x).unwrap_or(0) as f64).collect();
            let (first, last) = (run[0].baseline(), run[run.len() - 1].baseline());
            let per_line = (first - last) / (values[values.len() - 1] - values[0]);
            let placed = run.iter().zip(&values).all(|(x, v)| (x.baseline() - (first - (v - values[0]) * per_line)).abs() < pitch / 2.0);
            if (per_line - pitch).abs() > tol || !placed {
                continue;
            }
        }
        // a number on an empty line of the text is a line of its own; but where only every step-th line has its number,
        // the numbers count places on the page, and one beside no text numbers nothing that is written: it stays where
        // it stands
        let first = at.iter().flatten().next().unwrap().clone();
        let mut last: Option<Bx> = None;
        let mut placed: Vec<Bx> = vec![];
        for (x, a) in run.iter().zip(&at) {
            match a {
                Some(b) => {
                    out.push((x.clone(), b.id(), if x.x() < b.x() { Place::Before } else { Place::After }));
                    last = Some(b.clone());
                }
                None if step > 1 => continue,
                None => match &last {
                    Some(b) => out.push((x.clone(), b.id(), Place::LineAfter)),
                    None => out.push((x.clone(), first.id(), Place::LineBefore)),
                },
            }
            placed.push(x.clone());
        }
        taken.push(placed);
    }
    take(&taken);
    out
}

/// A word hyphenated over a line break, joined to its tail where the words were read (joins: the next word in stream,
/// on the next line), is one word only where the tail stands where the head's text goes on. On the line under it, the
/// head's text goes on under the head's piece of its line (its box), where another piece of that line stands: the head
/// of a table set over several lines, which stream writes line by line across the columns, gave the last word of a
/// line, »Weighted-« over »average«, the first word of the next line, »shares« under »Number of«, a column to the left.
/// Where nothing stands under the head, its text goes on at the line's beginning, as a paragraph's does: »Mittei-« set
/// apart from »letzte« in a justified cell, »lung« under »letzte«. Higher up, the tail stands first in a block, where
/// the head ends its block (»com-« at the foot of a layout column, »puted« at the top of the next) - not on the head's
/// own line, a little higher: the raised minus of »Lac⁻« took »strain« after it. And the head's text goes on on one
/// ground: »A-« over »A« on the next stripe of a table are the ratings of two rows. Otherwise the head stands with its
/// hyphen and the tail on its own, where it stands (joins).
fn hyphenations_in(blocks: &[Blk]) {
    let mut at: HashMap<u64, (usize, usize, Bx)> = HashMap::default();
    for (i, b) in blocks.iter().enumerate() {
        for (j, x) in b.r().boxes.iter().enumerate() {
            for w in &x.r().words {
                if let Some(raw) = &w.r().raw {
                    at.insert(raw.id(), (i, j, x.clone()));
                }
            }
        }
    }
    for (i, b) in blocks.iter().enumerate() {
        let n = b.r().boxes.len();
        for (j, x) in b.r().boxes.iter().enumerate() {
            for w in &x.r().words {
                let Some(raw) = w.r().raw.clone() else { continue };
                let Some(tail) = raw.r().tail.clone() else { continue };
                let Some((k, l, y)) = at.get(&tail.id()).cloned() else { continue };
                let (h, t) = (x.r(), y.r());
                let under = |c: &Bx| overlaps(h.x(), h.r(), c.r().x(), c.r().r());
                let goes_on = if t.baseline() < h.baseline() {
                    under(&y) || !t.line().r().boxes.iter().any(|c| c.id() != y.id() && under(c))
                } else {
                    k != i && j + 1 == n && l == 0
                };
                let grounds = (ground(&x), ground(&y));
                let one_ground = !matches!(grounds, (Some(p), Some(q)) if !same_ground(p.clone(), q.clone()));
                if goes_on && one_ground {
                    continue;
                }
                raw.w().tail = None;
                tail.w().head = None;
            }
        }
    }
}

/// (8) A line set into a rule: a block of one line with a rule drawn on each side of it at the height of its lower
/// case, the one ending and the other beginning within a glyph height of its text - one rule, broken where the line's
/// text stands in it. The line stands over what the rule is drawn over, from its beginning to its end (Block.set_in):
/// the unit of the numbers under it, »karaktergennemsnit« in a rule over the five columns of numbers between the head
/// of tabel 3.14 and its rows, »antal« and »pct.« over the counts and the shares of tabel 3.11. And a line whose text
/// begins and ends in a rule typed in dashes stands in it as well - a typewriter's rule, »----Biomass (g/m²)----« over
/// the four rates of table 2, which the scan's text layer gives as »-==--~ass (g/m 2 )----==-«. A line of words: an
/// operator between two fractions stands between their bars, »=« and »+«, and so does a math word.
pub fn set_in_rules(blocks: &[Blk], horizontals: &[Rule]) {
    for b in blocks {
        let x = {
            let bl = b.r();
            if bl.boxes.len() != 1 || bl.frame.is_some() || bl.formula.is_some() {
                continue;
            }
            bl.boxes[0].clone()
        };
        let x = x.r();
        if !(x.turned != 0.0 || x.formula_box || x.garbled) {
            b.w().set_in = rule_around(&x.words, x.baseline(), x.lh(), horizontals);
        }
    }
}

/// The words of a line set into a rule (set_in_rules), with letters and no math: the rule's beginning and end, or
/// None.
pub fn rule_around(words: &[Wd], baseline: f64, lh: f64, horizontals: &[Rule]) -> Option<(f64, f64)> {
    if words.iter().any(|w| math_word(&w.r()))
        || !words.iter().any(|w| w.r().text.chars().filter(|&c| unicode::isalpha(c)).count() >= 2)
    {
        return None;
    }
    let (x0, x1) = (words[0].r().x, py::max_of(words.iter().map(|w| w.r().r)));
    let (first, last) = (words[0].r().text.clone(), words.last().unwrap().r().text.clone());
    let lead = first.chars().take_while(|&c| RULE_GLYPHS.contains(c)).count();
    let trail = last.chars().rev().take_while(|&c| RULE_GLYPHS.contains(c)).count();
    if lead >= 2 && trail >= 2 {
        return Some((x0, x1));
    }
    let at: Vec<&Rule> = horizontals.iter().filter(|&&(y, _, _)| baseline < y && y < baseline + lh / 2.0).collect();
    let left: Vec<f64> = at.iter().filter(|&&&(_, _, e)| x0 - lh <= e && e <= x0).map(|&&(_, a, _)| a).collect();
    let right: Vec<f64> = at.iter().filter(|&&&(_, a, _)| x1 <= a && a <= x1 + lh).map(|&&(_, _, e)| e).collect();
    if !left.is_empty() && !right.is_empty() {
        Some((py::min_of(left.into_iter()), py::max_of(right.into_iter())))
    } else {
        None
    }
}
