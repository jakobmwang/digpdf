//! The boundaries (step 6): which gaps separate two boxes - text on a grid, the page's word gaps, wide gaps and
//! their stripes, numbers in columns, gutters spread through their stripes, gaps that stand out, list items, the
//! edges of cells stream writes cell by cell, the heads over columns of numbers - and the gaps that are none:
//! operators, running text, spaces on a grid, a number's groups (boundaries_of).
use crate::drawing::Rule;
use crate::glyphs::{face, NOISE};
use crate::hidden::WIDE;
use crate::layout::{built_piece, largest, math_letters, math_word, raised_on, set_in_square, set_on, square_gap_em, squared, word_gap_em, Gap, Gp,
                    Line, Ln, Run, Wd, Word, DASHES};
use crate::paint::Box4;
use crate::py;
use crate::records::{next_id, Value, F};
use crate::unicode;
use crate::geometry::{overlaps, EDGE_NOISE};
use crate::maps::IndexMap;
use crate::maps::{HashMap, HashSet};
use crate::words::HALFWAY;

/// lines: numbers in a column - the stripe between two numbers must stand through at least this many lines
pub const NUMBER_DEPTH: i64 = 3;
/// x a head's word gap: over a gutter at least this wide the words beside the gap are one head (header_of)
const FAR: f64 = 5.0;
/// x the grid's cell: a word that starts this far off a whole number of cells from the word before still stands on
/// the grid - the file's rounding of positions
pub const GRID_NOISE: f64 = 0.03;
/// x the square: air beside a glyph set in a square is wide only where it stands nearer a whole square than a half
/// (square_em)
pub const SQUARE_WIDE: f64 = 0.75;
/// glyphs that separate two parts of a text: »Én indgang · Jane Doe«
pub const SEPARATORS: &str = "·•|–—-/";
/// a value's sign, where it stands apart from its digits: »- 10,3«, »+ 12,0«
pub const SIGNS: [&str; 4] = ["-", "–", "−", "+"];
/// glyphs that say something about two sides: a formula, not an expression in a cell
pub const RELATION: &str = "=≔≤≥<>≠≈∈";
/// glyphs a rule is typed in: »---------- Campus ----------«
pub const RULE_GLYPHS: &str = "-–—=_~";

fn one_of_chars(t: &str, set: &str) -> bool {
    py::len(t) == 1 && set.contains(t)
}

/// `w.text[-1:] in s`: the last character in s - or an empty text, which is in every str.
fn last_in(t: &str, s: &str) -> bool {
    match t.chars().last() { None => true, Some(c) => s.contains(c) }
}

/// `w.text[:1] in s` (a str): the first character in s - or an empty text.
fn first_in(t: &str, s: &str) -> bool {
    match t.chars().next() { None => true, Some(c) => s.contains(c) }
}

/// The word's record (raw).
fn raw_of(w: &Word) -> std::cell::Ref<'_, crate::records::RawWord> {
    w.raw.as_ref().unwrap().r()
}

/// A word without letters: a number, a decimal, a dash for an empty value.
pub fn numeric(w: &Word) -> bool {
    !w.text.chars().any(unicode::isalpha)
}

pub fn has_digits(w: &Word) -> bool {
    w.text.chars().any(unicode::isdigit)
}

/// t is a sign that says how the things on its two sides go together: one of Unicode's math symbols (Sm) - a product,
/// an arrow from one value to the next (»0.487 → 0.914« in table S5), a range with a tilde (»50 ～ 99«) - but none of
/// the pieces a tall bracket is built of (⎛ ⎜ ⎝, U+239B-U+23B3), which are Sm too, and no sign a value can begin with
/// (SIGNS: »−«, »+«), which the sign of a value decides: taken as operators, the minus and plus signs of a formula's
/// two lines joined the tail of the second, after its radical, to the first, which lost its region. Between two numbers
/// it makes them one value, as »±« does (operator).
pub fn operator_sign(t: &str) -> bool {
    let mut cs = t.chars();
    let (Some(c), None) = (cs.next(), cs.next()) else { return false };
    unicode::category(c) == "Sm" && !(0x239B..=0x23B3).contains(&(c as u32)) && !SIGNS.contains(&t)
}

/// The signs that say what kind of number comes after them: a section of a law (»§ 36.«), a paragraph (»¶ 4«), a
/// number (»№ 12«).
pub const NUMBER_SIGNS: [char; 3] = ['§', '¶', '№'];

/// A bullet: a glyph without letters and digits (»•«, »–«), a number in brackets (»[32]«, »(3)«) or a number that ends
/// with a full stop or parenthesis (»1.«, »3.1.«, »2)«). A plain number - »15« in »15 mm. Spartel«, the postcode in
/// »1234 By« - and a decimal number - »305.79« in »305.79 ms«, »9.5,« - are values, not bullets. Nor is a sign of the
/// kind of the number after it (NUMBER_SIGNS), which is a part of that number: taken for a bullet, »§« before the
/// number of each section of a law stood in a column of its own, and the end of a section's text with it, and so did
/// »§« before the sections listed in the contents of a German regulation, »§ | 1 | Geltungsbereich«
pub fn is_bullet(w: &Word) -> bool {
    let t = &w.text;
    if t.is_empty() || t.chars().any(unicode::isalpha) || t.chars().all(|c| NUMBER_SIGNS.contains(&c)) {
        return false;
    }
    if !t.chars().any(unicode::isdigit) {
        return true;
    }
    let (f, l) = (t.chars().next().unwrap(), t.chars().last().unwrap());
    "[(".contains(f) && "])".contains(l) || ".)".contains(l)
}

/// The gaps the stripe through the gap g on line i stands in, from the top down, g included.
///
/// The stripe is followed up and down, and at each step it is narrowed to the intersection with the free piece it hits
/// best - so it goes in a straight line. A gap counts when `counts` says yes; when it says no, the stripe stops -
/// unless the gap holds the whole stripe: then it is empty air, like the layout column gutter beside an item's
/// continuation lines, and the stripe goes through without counting. `counts` gets the gap and the stripe's edges as
/// they stand before the step; `tol` is how far the edges may stand outside (the glyphs' own edges: an item's text at
/// 330,4, the continuation's at 330,3). The line's margin - to the left of the first word and to the right of the
/// last - is an empty cell: the stripe goes through without counting. If it hits a word, it stops.
pub fn stripe(lines: &[Ln], i: usize, g: &Gp, counts: &dyn Fn(&Gp, f64, f64) -> bool, tol: f64) -> Vec<Gp> {
    stripe_air(lines, i, g, counts, tol).into_iter().filter(|(_, counted)| *counted).map(|(x, _)| x).collect()
}

/// stripe, with the gaps it goes through as empty air among those it counts, from the top down: each gap, and
/// whether it counts.
pub fn stripe_air(lines: &[Ln], i: usize, g: &Gp, counts: &dyn Fn(&Gp, f64, f64) -> bool, tol: f64) -> Vec<(Gp, bool)> {
    let mut up: Vec<(Gp, bool)> = vec![];
    let mut down: Vec<(Gp, bool)> = vec![];
    for step in [1i64, -1] {
        let (mut lo, mut hi) = (g.r().lo, g.r().hi);
        let mut k = i as i64 + step;
        let mut push = |x: Gp, counted: bool| if step == 1 { down.push((x, counted)) } else { up.push((x, counted)) };
        while 0 <= k && (k as usize) < lines.len() {
            let l = lines[k as usize].r();
            let mut free: Vec<(f64, f64, Option<Gp>)> = l.gaps.iter().map(|x| (x.r().lo, x.r().hi, Some(x.clone()))).collect();
            free.push((f64::NEG_INFINITY, l.words[0].r().x, None));
            free.push((py::max_of(l.words.iter().map(|w| w.r().r)), f64::INFINITY, None));
            drop(l);
            let cand: Vec<(f64, f64, f64, Option<Gp>)> = free.into_iter().filter(|(a, b, _)| overlaps(lo, hi, *a, *b))
                .map(|(a, b, x)| (py::min(hi, b) - py::max(lo, a), a, b, x)).collect();
            let Some((_, a, b, x)) = py::max_by_key(cand.into_iter(), |t| t.0) else { break };
            if let Some(x) = &x {
                if !counts(x, lo, hi) {
                    if a <= lo + tol && hi <= b + tol {
                        // a gap that holds the stripe is empty air
                        push(x.clone(), false);
                        k += step;
                        continue;
                    }
                    break;
                }
            }
            (lo, hi) = (py::max(lo, a), py::min(hi, b));
            if let Some(x) = x {
                push(x, true);
            }
            k += step;
        }
    }
    up.reverse();
    up.push((g.clone(), true));
    up.extend(down);
    up
}

/// How many lines the stripe through the gap g stands through, g's own included (stripe).
pub fn depth(lines: &[Ln], i: usize, g: &Gp, counts: &dyn Fn(&Gp, f64, f64) -> bool, tol: f64) -> i64 {
    stripe(lines, i, g, counts, tol).len() as i64
}

/// The gap stands inside a word that step 1 cut where its baseline shifts by a rounding (NOISE) - or, between two
/// pieces set in one size, by less than EDGE_NOISE of that size: the file's own noise. A script is set smaller than the
/// word it stands on, and one size a twentieth off its line is no script: »No« »tes« and »Debentur« »es«, »Gene« »ral«.
/// Measured over the test documents: 4,209 cuts between pieces of one size stand less than 0.02 of the size apart and
/// 5,800 less than 0.05, on 623 pages; the scripts begin at 0.025, and they are smaller than their base.
pub fn cut_word(g: &Gap) -> bool {
    let (l, r) = (g.left.r(), g.right.r());
    let raw = raw_of(&r);
    let em = py::max(l.em(), r.em());
    let noise = if (l.em() - r.em()).abs() <= NOISE * em { EDGE_NOISE * em } else { NOISE * py::max(l.lh, r.lh) };
    raw.piece.as_deref().is_some_and(|p| !p.is_empty()) && raw.brk.is_none() && (l.y - r.y).abs() <= noise
}

/// The gap is aligned with the stripe: its left or right edge stands within half a word gap of the stripe's.
/// A column's edge stands within 1 pt (the glyphs' own edges), a word gap is 3-5 pt.
pub fn aligned(x: &Gap, lo: f64, hi: f64) -> bool {
    py::min((x.lo - lo).abs(), (x.hi - hi).abs()) <= x.ws * x.em() / WIDE
}

pub fn square_pair(g: &Gap) -> bool {
    let (l, r) = (g.left.r(), g.right.r());
    r.soi == l.soi + 1 && py::len(&l.text) == 1 && py::len(&r.text) == 1 && set_in_square(&l, -1) && set_in_square(&r, 0)
}

pub fn sign_beside(g: &Gap) -> bool {
    let (l, r) = (g.left.r(), g.right.r());
    !g.wide && !g.grid && r.soi == l.soi + 1 && l.y == r.y
}

pub fn dash_between(g: &Gap) -> bool {
    let a = g.hi - g.lo;
    let Some(b) = raw_of(&g.right.r()).lead else { return false };
    py::min(a, b) > 0.0 && py::max(a, b) <= WIDE * py::min(a, b)
}

/// A number that ends a value: not one the text goes on after - »1×1,« before »64« in a table cell, where the number
/// rule cut every line of the cell in two (a number with punctuation after it is text, as in a stretched line,
/// in_text). A relation is no number: »=« before »(1« in the lines of »E[Z] = (1 + o(1))ω ∑ …« under each other, set
/// where the formula aligns them, stood as a column of numbers, and the formula as a table.
pub fn ends_value(w: &Word) -> bool {
    numeric(w) && !last_in(&w.text, ",;:") && !w.text.chars().all(|c| RELATION.contains(c))
}

pub fn built_air(x: &Gap) -> bool {
    built_piece(&x.left.r()) || built_piece(&x.right.r())
}

/// a word with letters, or a number with punctuation after it: »2018),« in a citation
pub fn in_text(w: &Word) -> bool {
    w.text.chars().any(unicode::isalpha) || last_in(&w.text, ",;:)")
}

pub fn stretched(g: &Gap) -> bool {
    g.wide && g.right.r().soi == g.left.r().soi + 1 && in_text(&g.left.r()) && in_text(&g.right.r())
}

pub fn body_word(w: &Word, body: &str) -> bool {
    face(Some(&w.font)) == body && w.text.chars().filter(|&c| unicode::isalpha(c)).count() >= 2
}

/// A row that is mostly numbers: at least two boundaries between numbers in a column, and at least half of its
/// pieces between boundaries are without letters - »-« for an empty value is a number - or of the kind given.
pub fn number_row(l: &Line, kind: fn(&Word) -> bool) -> bool {
    if l.gaps.iter().filter(|g| { let g = g.r(); g.boundary && g.number_depth >= NUMBER_DEPTH }).count() < 2 {
        return false;
    }
    let mut pieces: Vec<Vec<Wd>> = vec![vec![l.words[0].clone()]];
    for g in &l.gaps {
        let g = g.r();
        if g.boundary {
            pieces.push(vec![]);
        }
        pieces.last_mut().unwrap().push(g.right.clone());
    }
    2 * pieces.iter().filter(|st| st.iter().all(|w| kind(&w.r()))).count() >= pieces.len()
}

/// with digits: not »&« in »Marketing & Services«
pub fn number_value(w: &Word) -> bool {
    ends_value(w) && w.text.chars().any(unicode::isdigit)
}

/// The size most of a word's letters and digits are set in, in whole points: its style's most common font-size.
fn common_size(w: &Word) -> Option<i64> {
    let raw = raw_of(w);
    let s = raw.style.as_ref()?.get("font-size")?;
    let (v, _) = py::max_by_key(s.iter(), |(_, n)| **n)?;
    match v {
        Value::Float(f) => Some(py::round(f.0)),
        _ => None,
    }
}

/// A word's style: its colour, its font and its size in whole points (as Box.style); None without a size.
pub fn word_look(w: &Word) -> Option<(Option<(u32, u32, u32)>, String, i64)> {
    let size = common_size(w)?;
    Some((w.colour, face(Some(&w.font)), size))
}

pub fn point_size(w: &Word) -> Option<i64> {
    common_size(w)
}

pub fn is_bold(w: &Word) -> bool {
    raw_of(w).weight.unwrap_or(0) >= 600 || crate::words::bold_name().is_match(&face(Some(&w.font)))
}

/// The words of a line set into a rule (set_in_rules), with letters and no math: the rule's beginning and end, or
/// None.
pub fn rule_around(words: &[Wd], baseline: f64, lh: f64, horizontals: &[Rule]) -> Option<(f64, f64)> {
    if words.iter().any(|w| math_word(&w.r())) || !words.iter().any(|w| w.r().text.chars().filter(|&c| unicode::isalpha(c)).count() >= 2) {
        return None;
    }
    let (x0, x1) = (words[0].r().x, py::max_of(words.iter().map(|w| w.r().r)));
    let (first, last) = (words[0].r().text.clone(), words.last().unwrap().r().text.clone());
    let led = first.chars().take_while(|c| RULE_GLYPHS.contains(*c)).count();
    let trailed = last.chars().rev().take_while(|c| RULE_GLYPHS.contains(*c)).count();
    if led >= 2 && trailed >= 2 {
        return Some((x0, x1));
    }
    let at: Vec<&Rule> = horizontals.iter().filter(|(y, _, _)| baseline < *y && *y < baseline + lh / 2.0).collect();
    let left: Vec<f64> = at.iter().filter(|(_, _, e)| x0 - lh <= *e && *e <= x0).map(|(_, a, _)| *a).collect();
    let right: Vec<f64> = at.iter().filter(|(_, a, _)| x1 <= *a && *a <= x1 + lh).map(|(_, _, e)| *e).collect();
    if left.is_empty() || right.is_empty() { None } else { Some((py::min_of(left), py::max_of(right))) }
}

/// The square at the gap in em: the advance of the glyph set in a square on either side of it, over the gap's em. A
/// script set in squares leaves its air in parts of a square - a quarter where it takes in a number or a word of Latin,
/// half a square where it sets a space between its own words, a whole square or more where it sets two things apart -
/// and its air is read as the part it stands nearest: wide only nearer a whole square than a half (SQUARE_WIDE). Read
/// by its ink where that is more: a mark of punctuation that ends a line is hung half its square out into the margin,
/// and the eye sees the air from its ink - »上涨，« at the top of a newspaper's column, 0.50 of the square from the next
/// column by its advance and 1.21 by its ink, where the column's other lines stand 1.00 from it; inside a line »。«
/// leaves the rest of its square empty, 0.58 of it, and the next square follows at once. The space of half a square in
/// a book's title, »物語和歌総覧 本文編«, 0.59 of the square, stood out of the last line of a page as air, and the title's end
/// stood before the line it ends; the gutter of a page's two columns of Chinese stands 0.87 of the square apart, a
/// newspaper's one square. Measured over the test documents, the air between two squares that stream writes in a row:
/// between a half and three quarters of a square, names after »本报记者«, a chapter's title after »第四章«, sentences in a
/// line; from three quarters to a square, a date and its weekday, the columns of a list of names and places.
pub fn square_em(g: &Gap) -> f64 {
    let mut sides = vec![];
    for (w, k) in [(&g.left, -1), (&g.right, 0)] {
        let w = w.r();
        let adv = raw_of(&w).advance;
        if set_in_square(&w, k) && adv.is_some_and(|a| a != 0.0) {
            sides.push(adv.unwrap());
        }
    }
    if sides.is_empty() { 0.0 } else { py::median(sides) / g.em() }
}

/// `GROUP_FIRST.fullmatch(t)`: »[(+−–-]?\d{1,3}« - the first group of a number written with spaces: »89«, »(48«.
fn group_first(t: &str) -> bool {
    let mut cs: Vec<char> = t.chars().collect();
    if cs.first().is_some_and(|c| "(+−–-".contains(*c)) {
        cs.remove(0);
    }
    (1..=3).contains(&cs.len()) && cs.iter().all(|&c| unicode::isdecimal(c))
}

/// `GROUP_NEXT.fullmatch(t)`: »\d{3}([.,]\d+)?[)%]?« - each group after it: »490«, »694)«, »294,5«.
fn group_next(t: &str) -> bool {
    let mut cs: Vec<char> = t.chars().collect();
    if cs.last().is_some_and(|c| ")%".contains(*c)) {
        cs.pop();
    }
    if cs.len() < 3 || !cs[..3].iter().all(|&c| unicode::isdecimal(c)) {
        return false;
    }
    let rest = &cs[3..];
    rest.is_empty() || rest.len() >= 2 && ".,".contains(rest[0]) && rest[1..].iter().all(|&c| unicode::isdecimal(c))
}

/// `int(t)` of a text of digits, as Python reads Unicode's decimal digits; Python raises where a character is no
/// decimal digit (a superscript »²« is a digit, but no decimal): here a panic.
fn int_of(t: &str) -> i128 {
    let mut v: i128 = 0;
    for c in t.chars() {
        let d = unicode::decimal(c).expect("invalid literal for int()") as i128;
        v = v.saturating_mul(10).saturating_add(d);
    }
    v
}

/// (6a) Text set on a grid: a run (step 3) written in one size in monospace (step 1), where each glyph takes one cell
/// and each word starts a whole number of cells after the one before. Its gaps are spaces, counted in cells - however
/// wide, and whatever they line up with: the comments in a listing (»v0 := ld state[748]   // load primes from …«) made
/// a table's gutters of them, and the indentation of a Python listing became empty cells. A run is on the grid as a
/// whole or not at all: two cells of a table in typewriter type can stand a whole number of cells apart by chance,
/// 0.029-0.036 of a cell off, but the row has its numbers in the text's font beside them (»TIMEOUT  TIMEOUT«). A number
/// first in the run is the line's number, and a listing can set its numbers off the grid or in another font: the run
/// after it is judged, and the gap after the number is spaces where the number stands on the grid too, or where the
/// numbers run from line to line (below).
///
/// The cell is measured for each font size, on the runs that are all monospace. Mostly it is the glyph's advance: the
/// glyphs fill their cells, one after the other inside a word. A listing in fixed columns spreads a word's glyphs over
/// cells wider than the glyphs, and that shows in the words: their glyphs stand further apart than their advance -
/// Inconsolata's advance is 3.985 pt in one listing, its glyphs 4.5-4.7 apart. Then the cell is the width on which the
/// words' starts line up best, from the advance up to WIDE times it (4.764 there), and a glyph may stand anywhere in
/// the room its cell leaves it: half of that room, besides the rounding (GRID_NOISE), is how far a start may stand off
/// the grid (0.075 of a cell at most there, the room 0.082). Not where the glyphs stand at their advance: two e-mail
/// addresses under the authors stand 26.93 cells apart, and a cell fitted to that one pair would have held them. A word
/// starts where its first glyph's advance begins (the loose box).
///
/// A glyph with a ring or a box drawn around it (marks: the drawing's shapes, at most WIDE times its height) is a
/// callout on its line, not a cell: »A« to »D« in circles after the lines of a listing, in the sans serif of the
/// figure. It does not break the line's grid, and is written in the cell nearest its start (raw.mark).
///
/// The gaps on the grid are marked (Gap.grid), and the words of a run on the grid carry their cell (raw.cell); the
/// line's number carries it too, marked as the number (raw.line_number). A drawn rule through a gap still cuts it
/// (boundaries_of).
pub fn on_grid(lines: &[Ln], marks: &[Box4]) {
    let number = |w: &Word| unicode::str_isdigit(&w.text);
    let callout = |w: &Word| {
        let Some(k) = raw_of(w).box_ else { return false };
        py::len(&w.text) == 1 && marks.iter().any(|m| m.0 <= k.0 && k.2 <= m.2 && m.1 <= k.1 && k.3 <= m.3
            && py::max(m.2 - m.0, m.3 - m.1) <= WIDE * w.lh)
    };
    let body = |r: &Run| -> Vec<Wd> {
        let ws: Vec<Wd> = if r.words.len() > 1 && number(&r.words[0].r()) { r.words[1..].to_vec() } else { r.words.clone() };
        let kept: Vec<Wd> = ws.iter().filter(|w| !callout(&w.r())).cloned().collect();
        if kept.is_empty() { ws } else { kept }
    };
    let gap_of: HashMap<(u64, u64), Gp> = lines.iter().flat_map(|l| l.r().gaps.iter().map(|g| ((g.r().left.id(), g.r().right.id()), g.clone())).collect::<Vec<_>>()).collect();
    let mut groups: IndexMap<F, Vec<Run>> = IndexMap::default();
    // the numbered lines on the grid, each its number, its first word, and its grid's cell and room
    let mut numbered: Vec<(Wd, Wd, f64, f64)> = vec![];
    // the numbers of the numbered lines in monospace set justified, off the grid (below)
    let mut off_grid: Vec<Wd> = vec![];
    for l in lines {
        for r in &l.r().runs {
            let ws = body(r);
            let sizes: Vec<Option<f64>> = ws.iter().map(|w| raw_of(&w.r()).size).collect();
            let mut distinct: Vec<Option<f64>> = vec![];
            for s in &sizes {
                if !distinct.contains(s) {
                    distinct.push(*s);
                }
            }
            if ws.iter().all(|w| raw_of(&w.r()).mono == Some(true)) && distinct.len() == 1 {
                groups.entry(F(raw_of(&ws[0].r()).size.unwrap())).or_default().push(r.clone());
            }
        }
    }
    let start = |w: &Wd| raw_of(&w.r()).start.unwrap();
    for runs in groups.values() {
        let advance = py::median(runs.iter().flat_map(|r| body(r).into_iter().map(|w| raw_of(&w.r()).advance.unwrap()).collect::<Vec<_>>()));
        if advance <= 0.0 {
            continue;
        }
        let ds: Vec<f64> = runs.iter().flat_map(|r| {
            let b = body(r);
            b.iter().zip(b.iter().skip(1)).filter(|(a, c)| start(c) > start(a)).map(|(a, c)| start(c) - start(a)).collect::<Vec<_>>()
        }).collect();
        let off = |p: f64| py::mean(ds.iter().map(|d| (d / p - py::roundf(d / p)).abs()));
        let spread: Vec<f64> = runs.iter().flat_map(|r| body(r).into_iter().filter_map(|w| raw_of(&w.r()).step.filter(|s| *s != 0.0)).collect::<Vec<_>>()).collect();
        let mut cell = advance;
        if !spread.is_empty() && py::median(spread.iter().copied()) > (1.0 + GRID_NOISE) * advance
            && ds.iter().any(|d| (d / advance - py::roundf(d / advance)).abs() > GRID_NOISE) {
            let mut candidates: Vec<f64> = vec![];
            for d in &ds {
                for k in 1..=(d / advance) as i64 {
                    let c = d / k as f64;
                    if advance < c && c < WIDE * advance && !candidates.contains(&c) {
                        candidates.push(c);
                    }
                }
            }
            py::sort_floats(&mut candidates);
            let pool: Vec<f64> = std::iter::once(advance).chain(candidates).collect();
            cell = py::min_by_key(pool.into_iter(), |p| off(*p)).unwrap();
        }
        let room = (cell - advance) / (2.0 * cell) + GRID_NOISE;
        for r in runs {
            let ws = body(r);
            let steps: Vec<(Wd, Wd, f64)> = ws.iter().zip(ws.iter().skip(1)).map(|(a, b)| (a.clone(), b.clone(), (start(b) - start(a)) / cell)).collect();
            if !steps.iter().all(|(a, _, q)| (q - py::roundf(*q)).abs() <= room && py::round(*q) >= py::len(&a.r().text) as i64) {
                // a line set justified: each of its spaces stretched, one cell wide or more and less than WIDE cells,
                // as a typewriter's justification spreads the air of a line over its spaces - not the columns of a
                // screen, many cells apart (»L      1      19      5  END ACROSS=«)
                let end = |w: &Wd| raw_of(&w.r()).end.unwrap();
                let justified = ws.windows(2).all(|p| {
                    let q = (start(&p[1]) - end(&p[0])) / cell;
                    1.0 - GRID_NOISE <= q && q < WIDE
                });
                if r.words.len() > 1 && number(&r.words[0].r()) && justified {
                    off_grid.push(r.words[0].clone());
                }
                continue;
            }
            for w in &ws {
                w.r().raw.as_ref().unwrap().w().cell = Some(cell);
            }
            for (a, b, _) in &steps {
                if let Some(g) = gap_of.get(&(a.id(), b.id())) {
                    g.w().grid = true;
                }
            }
            // the callouts on the line, and the gaps on each side of them
            for (a, b) in r.words.iter().zip(r.words.iter().skip(1)) {
                for w in [a, b] {
                    let raw = w.r().raw.clone().unwrap();
                    if callout(&w.r()) && !raw.r().cell.is_some_and(|c| c != 0.0) {
                        raw.w().cell = Some(cell);
                        raw.w().mark = Some(true);
                    }
                }
                let marked = |w: &Wd| raw_of(&w.r()).mark == Some(true);
                if marked(a) || marked(b) {
                    if let Some(g) = gap_of.get(&(a.id(), b.id())) {
                        g.w().grid = true;
                    }
                }
            }
            if r.words.len() > 1 && number(&r.words[0].r()) {
                numbered.push((r.words[0].clone(), r.words[1].clone(), cell, room));
            }
        }
    }
    // A column of numbers that runs over numbered lines set justified too - typewriter type whose spaces are stretched
    // out of the cells - numbers the lines of a text, not a listing's: a bill typed in Letter Gothic, its lines
    // numbered in a column of their own. Its numbers stand apart from their lines, also where a line stands on the
    // grid - the short last line of a paragraph - and are read as the page's line numbers (blocks::line_numbers): glued
    // to »contributions to the plan unless …« and to »of water to be diverted …«, »2« and »6« broke their run, and none
    // of the page's numbers was read as a line number. A listing's numbered lines stand on the grid, and so do a
    // screen's numbered records, or off it in columns, many cells apart (above). A run is the numbers each one more
    // than the nearest number over them in their column, as below
    let all: Vec<(Wd, bool)> = numbered.iter().map(|(n, ..)| (n.clone(), true)).chain(off_grid.iter().map(|n| (n.clone(), false))).collect();
    let nearest_of = |i: usize, side: f64| -> Option<usize> {
        let nr = all[i].0.r();
        py::min_by_key((0..all.len()).filter(|&j| {
            let m = all[j].0.r();
            (m.y - nr.y) * side > 0.0 && overlaps(m.x, m.r, nr.x, nr.r)
        }), |&j| (all[j].0.r().y - nr.y).abs())
    };
    let over: Vec<Option<usize>> = (0..all.len()).map(|i| nearest_of(i, 1.0).filter(|&j| int_of(&all[j].0.r().text) + 1 == int_of(&all[i].0.r().text))).collect();
    // each number's run, by the run's topmost number, and the runs that number lines off the grid
    let top = |mut i: usize| -> usize {
        let mut seen = 0;
        while let Some(j) = over[i] {
            i = j;
            seen += 1;
            if seen > all.len() {
                break;
            }
        }
        i
    };
    let tops: Vec<usize> = (0..all.len()).map(top).collect();
    let texts: HashSet<usize> = (0..all.len()).filter(|&i| !all[i].1).map(|i| tops[i]).collect();
    let numbered: Vec<(Wd, Wd)> = numbered.iter().enumerate().filter(|(i, _)| !texts.contains(&tops[*i])).map(|(_, (n, w, cell, room))| {
        {
            let raw = n.r().raw.clone().unwrap();
            raw.w().cell = Some(*cell);
            raw.w().line_number = Some(true);
        }
        let q = (start(w) - start(n)) / cell;
        let (nr, wr) = (raw_of(&n.r()).mono, (raw_of(&n.r()).size, raw_of(&w.r()).size));
        if nr == Some(true) && wr.0 == wr.1 && (q - py::roundf(q)).abs() <= *room && py::round(q) >= py::len(&n.r().text) as i64 {
            if let Some(g) = gap_of.get(&(n.id(), w.id())) {
                g.w().grid = true;
            }
        }
        (n.clone(), w.clone())
    }).collect();
    // the line's number belongs to its line where the numbers run: the nearest line above with a number in the same
    // column has the number before it, or the nearest below the number after it (»9  b36 = ''«, »10  while i != 0:«).
    // Then the gap after it is spaces too, also off the grid: the listing's lines are each one box, and the listing is
    // read as one block beside the layout column next to it, not row by row across the number column. A table's cells
    // with a number before them do not run like that: the rows before and after have the text's font beside them
    for (n, w) in &numbered {
        let nearest = |side: f64| -> Option<Wd> {
            let nr = n.r();
            py::min_by_key(numbered.iter().map(|(m, _)| m).filter(|m| {
                let m = m.r();
                (m.y - nr.y) * side > 0.0 && overlaps(m.x, m.r, nr.x, nr.r)
            }), |m| (m.r().y - nr.y).abs()).cloned()
        };
        let (up, down) = (nearest(1.0), nearest(-1.0));
        let k = int_of(&n.r().text);
        let runs = up.is_some_and(|u| int_of(&u.r().text) == k - 1) || down.is_some_and(|d| int_of(&d.r().text) == k + 1);
        if runs {
            if let Some(g) = gap_of.get(&(n.id(), w.id())) {
                g.w().grid = true;
            }
        }
    }
    // a space in typewriter type is one cell: a gap of one cell, from the end of the word before to the start of the
    // word after (their glyphs' advances), beside a word in monospace, is a word gap and never wide - also where the
    // line sets words of another font into the typewriter type: the nonterminals of the grammar in a sans serif,
    // »{  runtime-decl  }«, each a cell from the braces, which made a table of the grammar, its braces in columns.
    // Between two words in monospace in one size it is evidence from both sides, and the gap is spaces, never a
    // boundary (»{  {  construct-item«, where the first brace stood as a list item's bullet). Beside one, it is only no
    // wider than a word gap: a table's gutter can be one cell by chance, and its stripe still goes through it -
    // »smd20/social-engineering-qa-english  General question answering in English«, the widest cell of a column in
    // typewriter type before a column in the text's font
    for l in lines {
        for g in &l.r().gaps {
            let mut g = g.w();
            let (left, right) = (g.left.clone(), g.right.clone());
            let (lr, rr) = (left.r(), right.r());
            let (la, ra) = (raw_of(&lr), raw_of(&rr));
            let air = ra.start.unwrap() - la.end.unwrap();
            let one = |raw: &crate::records::RawWord| raw.mono == Some(true) && raw.advance.unwrap() > 0.0
                && (air / raw.advance.unwrap() - 1.0).abs() <= GRID_NOISE;
            if one(&la) || one(&ra) {
                g.space = true;
                if la.mono == Some(true) && ra.mono == Some(true) && la.size == ra.size {
                    g.grid = true;
                }
            }
        }
    }
}

/// Each gap's word gap (ws): the page's own - ws, or measured on its lines (word_gap_em) - or beside a glyph
/// set in a square the squares' own (square_gap_em).
pub fn own_word_gaps(lines: &[Ln], ws: Option<f64>) {
    // the page's own, measured on its lines (word_gap_em)
    let ws = ws.unwrap_or_else(|| word_gap_em(lines));
    // and its squares' own: the air beside a glyph set in a square is held against it (squared)
    let sq = square_gap_em(lines);
    for l in lines {
        for g in &l.r().gaps {
            let v = match sq { Some(sq) if squared(&g.r()) => sq, _ => ws };
            g.w().ws = v;
        }
    }
}

/// The words of each line that stand glued to the word before them (glued): no gap to weigh between.
pub fn glued_words(lines: &[Ln]) {
    for l in lines {
        // the text layer has broken a word with a line break (same baseline, same size) or with a space beside an
        // accent that has left the stream (same baseline: »Fl« »öge«, whose glyphs' loose boxes are 9.99 and 9.93 pt
        // high, marks_on_letters), or punctuation stands right after a filled-in field in another font (same baseline:
        // »29-10-2025.«), or step 1 has cut a word where the baseline shifts by rounding (NOISE: »(« 0.0002 pt under
        // »Devlin«) - under half a word gap between. A bullet in one word with the text has air to it (»•Indberet«)
        let mut glued: HashSet<u64> = HashSet::default();
        for g in &l.r().gaps {
            let g = g.r();
            let (left, right) = (g.left.r(), g.right.r());
            let (la, ra) = (raw_of(&left), raw_of(&right));
            if g.width() < g.ws / WIDE && la.image.is_none() && (cut_word(&g) || left.y == right.y
                && (ra.brk.as_deref() == Some("line") && left.lh == right.lh || ra.brk.as_deref() == Some("accent")
                    || !right.text.is_empty() && right.text.chars().all(|c| ".,;:!?".contains(c)))) {
                glued.insert(right.id);
            }
        }
        // and where the two stand on each other, there is no gap to weigh: the letters of a word of Arabic run into
        // each other on both sides of the points a file draws apart (»المُتصوِّرة«)
        let mut hi: Option<Wd> = None;
        for w in &l.r().words {
            let wr = w.r();
            if let Some(h) = &hi {
                let h = h.r();
                if raw_of(&wr).brk.as_deref() == Some("accent") && wr.x <= h.r && wr.y == h.y {
                    glued.insert(wr.id);
                }
            }
            if hi.as_ref().is_none_or(|h| wr.r > h.r().r) {
                hi = Some(w.clone());
            }
        }
        l.w().glued = glued;
    }
}

/// Which gaps are wide: at least WIDE times their word gap - not air on a grid nor a monospace cell
/// (on_grid), nor beside a glyph set in a square a typed space or air under SQUARE_WIDE squares.
pub fn gaps_wide(lines: &[Ln]) {
    for l in lines {
        for g in &l.r().gaps {
            let wide = {
                let g = g.r();
                g.width() >= WIDE * g.ws && !g.grid && !g.space
                    && !(squared(&g) && (g.typed() || py::max(g.width(), (g.hi - g.lo) / g.em()) < SQUARE_WIDE * square_em(&g)))
            };
            g.w().wide = wide;
        }
    }
}

/// Squares set evenly apart along a line are no wide gaps: their air is the line's letter spacing.
pub fn even_squares(lines: &[Ln]) {
    // squares set evenly apart: where a margin spreads a line of a script set in squares glyph by glyph, the text
    // layer's words are its single glyphs, written in a row, each the same air from the next - within EDGE_NOISE of the
    // glyph height. That air is the line's letter spacing, as a letter-spaced heading's is (words_in_stream), not air
    // between two things: »註釋： 有 關 國 籍 ／ 地 區 …« under a table, 0.57 em glyph from glyph, stood each glyph in a column
    // of its own. Two such gaps at least - one alone is any gap
    for l in lines {
        let gaps: Vec<Option<Gp>> = l.r().gaps.iter().cloned().map(Some).chain(std::iter::once(None)).collect();
        let mut chain: Vec<Gp> = vec![];
        for g in gaps {
            if let Some(g) = &g {
                let joins = {
                    let gr = g.r();
                    square_pair(&gr) && chain.last().is_none_or(|c| {
                        let c = c.r();
                        c.right.id() == gr.left.id() && (gr.width() - c.width()).abs() <= EDGE_NOISE
                    })
                };
                if joins {
                    chain.push(g.clone());
                    continue;
                }
            }
            if chain.len() > 1 {
                for x in &chain {
                    x.w().wide = false;
                }
            }
            chain = match &g { Some(g) if square_pair(&g.r()) => vec![g.clone()], _ => vec![] };
        }
    }
}

/// Which gaps stand inside one value (group): between the groups of a number, a mark of full stops, a sign
/// and its number, a range, a number and its brackets.
pub fn number_groups(lines: &[Ln]) {
    // a number written with a space between its groups of thousands is one value: »89 490«, »(48 694)«, where the
    // number rule below cut every such space in a column of numbers, and »(651)« stood under »89«. A gap is between two
    // groups of one number when it is no wider than a word gap may be (not wide), stream writes the two words in a row
    // on one baseline, the left one is one to three digits - after a sign or an opening bracket - and the right one
    // three digits - before decimals, a closing bracket or a percent. Measured over the test documents: such gaps are
    // 0.2-0.5 em, the gutter between two such words in two columns 1.6 em or more, and the narrow ones outside the
    // annual reports are numbers too (»1 000«, »3 904 422«)
    for l in lines {
        let gaps = l.r().gaps.clone();
        for g in &gaps {
            let group = {
                let gr = g.r();
                let (left, right) = (gr.left.r(), gr.right.r());
                let mut group = !gr.wide && !gr.grid && right.soi == left.soi + 1 && left.y == right.y
                    && group_first(&left.text) && group_next(&right.text);
                // and so is a mark of full stops: two of them that stream writes one after the other within an em, as
                // leader dots stand (without_dots) - ». .« for a figure not shown stood as ».« in two columns, the
                // second in a column of its own
                if !left.text.is_empty() && !right.text.is_empty() && left.text.chars().chain(right.text.chars()).all(|c| c == '.')
                    && right.soi == left.soi + 1 && gr.hi - gr.lo <= py::max(left.em(), right.em()) {
                    group = true;
                }
                group
            };
            g.w().group = group;
        }
        // and so are a value's signs where they stand apart from its digits, at such a gap: the percent after a
        // number - »100 %« in a title over a table, whose »%« read as a number of its own cut the title into the
        // table's columns - and the minus or plus that opens a value: first on the line or after air that is wide, the
        // first word of its cell, before a number that ends the value - the next word on the line after the number, its
        // groups and its percent has no letters, however wide the air before it. »- 10,3« under »Veränderung (%)« stood
        // in the gutter before its column, and the gutter's stripe cut the sign off into a column of its own; »+ 12,0«
        // and »+ 10,4« made three such columns. A dash before a number that the text goes on after opens an item, not a
        // value - also on a justified line, whose word gaps are stretched wide (»– 10% dans la concession …«, »– 3 306
        // millions de dollars …«) - and one after a word or a number at a word gap joins a range (»2022 – 2024«).
        // Measured over the test documents (the multilingual ones left out): a sign alone before a number, at a gap
        // that is not wide, 1786 times, most of them in formulas and ranges; a percent alone after a number 601 times,
        // one value each time
        let last_digit = |t: &str| t.chars().last().is_some_and(unicode::isdigit);
        let first_digit = |t: &str| t.chars().next().is_some_and(unicode::isdigit);
        for g in &gaps {
            let hit = {
                let gr = g.r();
                sign_beside(&gr) && gr.right.r().text == "%" && numeric(&gr.left.r()) && last_digit(&gr.left.r().text)
            };
            if hit {
                g.w().group = true;
            }
        }
        for k in 0..gaps.len() {
            let skip = {
                let g = gaps[k].r();
                !sign_beside(&g) || !SIGNS.contains(&g.left.r().text.as_str()) || !numeric(&g.right.r()) || !first_digit(&g.right.r().text)
                    || k > 0 && !gaps[k - 1].r().wide
            };
            if skip {
                continue;
            }
            let mut j = k + 1;
            while j < gaps.len() && gaps[j].r().group {
                j += 1;
            }
            if j < gaps.len() && gaps[j].r().right.r().text.chars().any(unicode::isalpha) {
                continue;
            }
            gaps[k].w().group = true;
        }
        // and so is a range whose dash the text layer glues to its far end: a dash that opens a number right after a
        // number at such a gap, and stands as far from its digits as from the number before it - between the two, as
        // the dash of »2022 – 2024« stands (operator), not on its digits as a sign stands. »12 –13« under
        // »Ursprüngliche Prognose für 2025«, set as »12 – 13« on the page: the number rule's stripe through »12 –13«,
        // »2,0 –5,0« and »34 –37« cut the column in two, and the rows over them stood across both halves. The minus of
        // a value in the column after it stands on its digits, whatever the air before it
        for g in &gaps {
            let hit = {
                let gr = g.r();
                let (left, right) = (gr.left.r(), gr.right.r());
                let mut rc = right.text.chars();
                let (r0, r1) = (rc.next(), rc.next());
                sign_beside(&gr) && numeric(&left) && last_digit(&left.text) && r0.is_some_and(|c| DASHES.contains(c))
                    && r1.is_some_and(unicode::isdigit) && dash_between(&gr)
            };
            if hit {
                g.w().group = true;
            }
        }
        // and so is a number with what it opens in brackets right after it - its interval, its value the year before,
        // its unit: stream writes the bracket after the number at a gap no wider than a word gap may be (not wide), and
        // the bracket closes on the line at such gaps. »1.62% [0.55, 4.66]« under »Flip rate«, where the stripe of the
        // gutter before the column's values set right ran through the gap after »1.62%«, and the value stood apart from
        // its interval under no head; »824,00 (812,01)« under »2024«; »X: 570722 (m)«. A number: a prime before »(𝑣)«
        // is no value, nor a dash before an item, nor the number of an item, »2.« before »(ℵ ω+1 , ℵ ω ) …«, »[0]«
        // before »[A 11 ]« in a block matrix
        for k in 0..gaps.len() {
            let close = {
                let g = gaps[k].r();
                let (left, right) = (g.left.r(), g.right.r());
                if g.wide || g.grid || right.soi != left.soi + 1 || !numeric(&left) || is_bullet(&left)
                    || !left.text.chars().any(unicode::isdigit) || !first_in(&right.text, "[(") {
                    continue;
                }
                if right.text.starts_with('[') { "]" } else { ")" }
            };
            let mut run: Vec<Gp> = vec![gaps[k].clone()];
            for x in &gaps[k + 1..] {
                let stop = {
                    let xr = x.r();
                    run.last().unwrap().r().right.r().text.ends_with(close) || xr.wide || xr.grid || xr.right.r().soi != xr.left.r().soi + 1
                };
                if stop {
                    break;
                }
                run.push(x.clone());
            }
            if run.last().unwrap().r().right.r().text.ends_with(close) {
                for x in &run {
                    x.w().group = true;
                }
            }
        }
        // the groups of one number are set apart in one way: where the text layer writes a space between the groups on
        // both sides of a gap and none in the gap itself, the gap is the edge between two numbers - »80 054  177 250«
        // in the totals row of tabel 3.2, whose columns stand closer than a word gap apart. One side is no evidence: »1
        // 820 552« has no space in its first gap and one in its second
        let typed: Vec<bool> = gaps.iter().map(|g| { let g = g.r(); g.group && raw_of(&g.right.r()).brk.as_deref() == Some("typed") }).collect();
        for k in 1..gaps.len().saturating_sub(1) {
            let off = {
                let (a, g, c) = (gaps[k - 1].r(), gaps[k].r(), gaps[k + 1].r());
                g.group && typed[k - 1] && typed[k + 1] && !typed[k] && a.right.id() == g.left.id() && g.right.id() == c.left.id()
            };
            if off {
                gaps[k].w().group = false;
            }
        }
    }
}

/// `depth` of the wide gaps' stripe, as stripe_depths and incidental_stripes count it.
fn wide_depth(lines: &[Ln], i: usize, g: &Gp, incidental: Option<&HashSet<u64>>) -> i64 {
    depth(lines, i, g, &|x, lo, hi| {
        let x = x.r();
        x.wide && aligned(&x, lo, hi) && incidental.is_none_or(|s| !s.contains(&x.id)) && !built_air(&x)
    }, 0.0)
}

/// The air of a gap counts in a column of numbers' stripe (stripe_depths).
fn number_air(x: &Gap) -> bool {
    let (left, right) = (x.left.r(), x.right.r());
    ends_value(&left) && numeric(&right) && !set_on(&right, &left, x.ws * x.em()) && x.width() >= x.ws / WIDE && !x.grid && !x.group
        && !built_air(x)
}

/// The lines each wide gap's stripe stands in as a wide gap (depth), and the lines a gap before a number's
/// stripe stands between numbers in (number_depth).
pub fn stripe_depths(lines: &[Ln]) {
    // the air beside the numerator or the denominator of a fraction set in its line (built_of) is the math's own - math
    // sets air around a fraction - and no gutter's: the stripe through »>  2/3p« in the three rows of a case carried
    // one up into the paragraph over it, through »( 2/3 ,  1/3 )«, and two of its lines stood as a table's two columns.
    // Nor a column of numbers': »−  3/4« in formula 13 over »0 = 2Ḣ« in formula 14 stood as the rows of a table
    for (i, l) in lines.iter().enumerate() {
        let gaps = l.r().gaps.clone();
        for g in &gaps {
            if g.r().wide {
                let d = if built_air(&g.r()) { 1 } else { wide_depth(lines, i, g, None) };
                g.w().depth = d;
            }
            if number_air(&g.r()) {
                let d = depth(lines, i, g, &|x, _, _| number_air(&x.r()), 0.0);
                g.w().number_depth = d;
            }
        }
    }
}

/// The ids of the gaps of a stretched line whose stripes are incidental, and each wide gap's depth measured
/// again without them.
pub fn incidental_stripes(lines: &[Ln]) -> HashSet<u64> {
    // a stretched line: wide gaps in a row between words with letters that follow each other in stream, each at most
    // WIDE times as wide as its neighbour - a justified margin that stretches all the line's word gaps equally
    // (»Stanford    Sentiment    Treebank    (SST)«). If some of them recur on the lines above and below, and others do
    // not, the stripes are incidental and no gutter: in a table all the row's gutters recur. The stripes are then
    // measured again without them. A layout column's gutter stands between two words stream did not write in a row, and
    // numbers are not text
    let mut incidental: HashSet<u64> = HashSet::default();
    for l in lines {
        let gaps: Vec<Option<Gp>> = l.r().gaps.iter().cloned().map(Some).chain(std::iter::once(None)).collect();
        let mut chain: Vec<Gp> = vec![];
        for g in gaps {
            if let Some(g) = &g {
                let joins = {
                    let gr = g.r();
                    stretched(&gr) && chain.last().is_none_or(|c| {
                        let c = c.r();
                        py::max(gr.width(), c.width()) <= WIDE * py::min(gr.width(), c.width())
                    })
                };
                if joins {
                    chain.push(g.clone());
                    continue;
                }
            }
            if chain.iter().any(|x| x.r().depth < 2) && chain.iter().any(|x| x.r().depth >= 2) {
                incidental.extend(chain.iter().map(|x| x.id()));
            }
            chain = match &g { Some(g) if stretched(&g.r()) => vec![g.clone()], _ => vec![] };
        }
    }
    if !incidental.is_empty() {
        for (i, l) in lines.iter().enumerate() {
            let gaps = l.r().gaps.clone();
            for g in &gaps {
                if g.r().wide {
                    let d = if incidental.contains(&g.id()) || built_air(&g.r()) { 1 } else { wide_depth(lines, i, g, Some(&incidental)) };
                    g.w().depth = d;
                }
            }
        }
    }
    incidental
}

/// Which wide gaps' stripes go through a gap between two words in the page's own font (text_stripe).
pub fn text_stripes(lines: &[Ln], incidental: &HashSet<u64>) {
    // if a stripe between two words stream wrote in a row goes through a gap between two words in the page's own font,
    // it is a table's gutter and not the air inside a formula: »Sequential  Maximum Path Length« over »O(1)  O(1)« - a
    // fraction and a sum with limits have only math in their lines (formulas_of), and a layout column's gutter stands
    // between two words stream did not write in a row
    let mut n: IndexMap<String, i64> = IndexMap::default();
    for l in lines {
        for w in &l.r().words {
            let w = w.r();
            for _ in w.text.chars() {
                *n.entry(face(Some(&w.font))).or_default() += 1;
            }
        }
    }
    let body = py::max_by_key(n.iter(), |(_, c)| **c).map(|(f, _)| f.clone()).unwrap_or_default();
    for (i, l) in lines.iter().enumerate() {
        let gaps = l.r().gaps.clone();
        for g in &gaps {
            let go = {
                let gr = g.r();
                gr.wide && gr.depth >= 2 && !incidental.contains(&gr.id) && gr.right.r().soi == gr.left.r().soi + 1
            };
            if go {
                let st = stripe(lines, i, g, &|x, lo, hi| { let x = x.r(); x.wide && aligned(&x, lo, hi) && !incidental.contains(&x.id) }, 0.0);
                let t = st.iter().any(|x| x.id() != g.id() && { let x = x.r(); body_word(&x.left.r(), &body) && body_word(&x.right.r(), &body) });
                g.w().text_stripe = t;
            }
        }
    }
}

/// The gap is wide air between two values, and so is a gap over or under it that its stripe goes through. The two are
/// taken for the air between two columns of values, whether they are aligned or not: a row with currency signs and a row
/// with percents are not, »$149,101  $121,761« over »10.9%  10.1%«. A value here is a word with a digit, or one of
/// currency signs and dashes only.
fn value_columns(lines: &[Ln], i: usize, g: &Gp) -> bool {
    let value = |w: &Word| has_digits(w) || !w.text.is_empty() && w.text.chars().all(|c| unicode::category(c) == "Sc" || DASHES.contains(c));
    let values = |x: &Gp| {
        let x = x.r();
        x.wide && number_air(&x) && value(&x.left.r()) && value(&x.right.r())
    };
    values(g) && depth(lines, i, g, &|x, _, _| values(x), 0.0) >= 2
}

/// The gaps taken for the air between two columns of values (value_columns) are boundaries. Cut once the gaps that
/// stand out are read (standing_out), which reads a line's gaps against the gaps of its piece.
fn values_apart(lines: &[Ln]) {
    for (i, l) in lines.iter().enumerate() {
        for g in &l.r().gaps {
            if value_columns(lines, i, g) {
                g.w().boundary = true;
            }
        }
    }
}

/// The first boundaries: a wide gap whose stripe stands in two lines or more, a gap in a column of numbers, a
/// gap between a large word and a small one.
pub fn first_boundaries(lines: &[Ln]) {
    let all: Vec<f64> = lines.iter().flat_map(|l| l.r().words.iter().map(|w| w.r().lh).collect::<Vec<_>>()).collect();
    let body_lh = py::median(if all.is_empty() { vec![0.0] } else { all });
    for l in lines {
        let lr = l.r();
        let numbers = lr.gaps.iter().filter(|g| g.r().number_depth >= NUMBER_DEPTH).count();
        // a line of numbers alone
        let years = lr.words.iter().all(|w| w.r().text.chars().any(unicode::isdigit));
        for g in &lr.gaps {
            // a big sign set in its line (built_of) is no large word: it is as tall as the math it encloses - the
            // brackets of »dΦ p −1 ( ∇ ˆ N Φ ∗ X Φ ∗ Y ) Φ(p)«, 21.5 pt beside 10.6, cut their line into boxes in the
            // middle of its paragraph - also where it is set on the line, as OpenType math sets its brackets: the
            // three-em brackets of »例如 𝐴 = (1 0; 0 0), 𝐵 = …« cut the matrices built in its line into an entry a box. A
            // tall bracket around several lines is on none of them, and sets the entries of a matrix apart from it
            let b = {
                let gr = g.r();
                let (left, right) = (gr.left.r(), gr.right.r());
                let large = py::max(left.lh, right.lh);
                let size = large > WIDE * py::min(left.lh, right.lh) && large >= WIDE * body_lh
                    && !(left.lh == large && built_piece(&left)) && !(right.lh == large && built_piece(&right));
                gr.wide && gr.depth >= 2 || gr.number_depth >= NUMBER_DEPTH && (numbers >= 2 || gr.wide && years) || size
            };
            g.w().boundary = b;
        }
    }
}

/// The line of the narrow gap st[k] is set apart from the rows the gutter is wide in, the stripe's wide gaps: at least
/// two of six things say so - one alone is no evidence, for each of them also stands in a row of a table. The gap is a
/// word gap in a subheading, a caption or a paragraph that crosses the table, and the gutter does not spread into it.
///
///   narrow      the gutter is at least WIDE times as wide as the gap on every one of the rows
///   ruled       a drawn rule goes across the gutter right above the line and right below it, and none between the
///               stripe's other lines
///   styled      the rows have one style (colour, font, size), and the two words beside the gap another
///   spans       the line's text stands across another of the table's gutters, one that goes past the line in
///               the lines right above and below it in the stripe: its words, with no gap of its own there
///   set in      the line stands set into a rule (rule_around): the unit »indeks, kvinder i alt = 100« in the
///               rule between the rows of men and of women in tabel 6.7, whose »= 100« the gutter before the column of
///               »253« went through, and the line stood apart from the head over it as a table of its own
///   plain       the gap is a word gap of a line of text that crosses the table: none of the line's other gaps is a
///               gutter of the page, the gap is no wider than one of them, and its words stand across another gutter of
///               the rows, with no gap of its own there (as in spans). The caption »Figure 2. Mean reaction times wth
///               standard error bars as a function  of Posture and«, whose »of« lines up with the gutter before »η̂²_G«
///               of the ANOVA table under it - the air of the chart above it, between its axis and its legend, goes on
///               there - was the table's first row, and »Table 2« and the table's title rows under it. A row has its
///               other cells' gutters: the first row under the head of the capital operations, whose »(25 405
///               361)  Réduction« stands narrow in the gutter between the head's lines and the row under it, ruled over
///               and under. And a line of a clause whose number stands narrow before it, in a list of clauses with
///               their numbers in a column, crosses no other gutter: »4.1.1 Avant le début de travaux …«, justified,
///               its word gaps wider than the gap after its number
///
/// »Volume indices (2000 = 100;  annual percentage changes for columns 1 and 2)« in blue between two rules across table
/// 2.9, where »100;  annual« lines up with the gutter at the left of »223.9«; »Current prices (EUR  billions)« between
/// two rules under the head of table 2.2; the paragraph »Conformément à … des  paiements en espèces« between two
/// tables, whose rows are all ruled. A row with a long label is narrow and nothing else:
/// »BraveGuard-Qwen3-Guard-8B  81.50«.
pub fn set_apart(st: &[Gp], k: usize, line_of_gap: &HashMap<u64, Ln>, gutters: &HashSet<u64>, horizontals: &[Rule]) -> bool {
    let x = st[k].clone();
    let n = line_of_gap[&x.id()].clone();
    let rows: Vec<Gp> = st.iter().filter(|y| y.r().wide).cloned().collect();
    let narrow = x.r().width() * WIDE <= py::min_of(rows.iter().map(|y| y.r().width()));
    let ruled = |a: &Gp, b: &Gp| {
        let (ba, bb) = (line_of_gap[&a.id()].r().baseline(), line_of_gap[&b.id()].r().baseline());
        let (lo, hi) = if bb < ba { (bb, ba) } else { (ba, bb) };
        let (x0, x1) = (py::max(a.r().lo, b.r().lo), py::min(a.r().hi, b.r().hi));
        horizontals.iter().any(|&(y, r0, r1)| lo < y && y < hi && r0 <= x0 && r1 >= x1)
    };
    let others: Vec<bool> = st.iter().zip(st.iter().skip(1)).filter(|(a, b)| a.id() != x.id() && b.id() != x.id()).map(|(a, b)| ruled(a, b)).collect();
    let apart = ruled(&st[k - 1], &x) && ruled(&x, &st[k + 1]) && !others.iter().any(|o| *o);
    let mut styles: Vec<(Option<(u32, u32, u32)>, String, i64)> = vec![];
    for y in &rows {
        for w in [&y.r().left, &y.r().right] {
            if let Some(s) = word_look(&w.r()) {
                if !styles.contains(&s) {
                    styles.push(s);
                }
            }
        }
    }
    let mut own: Vec<Option<(Option<(u32, u32, u32)>, String, i64)>> = vec![];
    for w in [&x.r().left, &x.r().right] {
        let s = word_look(&w.r());
        if !own.contains(&s) {
            own.push(s);
        }
    }
    let styled = styles.len() == 1 && own.len() == 1 && own[0].is_some() && own[0].as_ref() != Some(&styles[0]);
    let (up, down) = (line_of_gap[&st[k - 1].id()].clone(), line_of_gap[&st[k + 1].id()].clone());
    // The line's text stands across the gutter from lo to hi: its words reach past both sides, and none of its own gaps
    // stands there as the gutter's would - wide, or aligned with it and at least a word gap wide. Its words, not one
    // word: when the groups of thousands became one value, the numbers' columns were left with only their wide gutters,
    // and no word of »Conformément à … et des  paiements« covers a whole one.
    let across = |lo: f64, hi: f64| {
        let n = n.r();
        py::min_of(n.words.iter().map(|w| w.r().x)) < lo && py::max_of(n.words.iter().map(|w| w.r().r)) > hi
            && !n.gaps.iter().any(|y| { let y = y.r(); overlaps(lo, hi, y.lo, y.hi) && (y.wide || aligned(&y, lo, hi) && y.width() >= y.ws) })
    };
    // the other gutter's air on the lines above and below: a gutter, or a gap as wide - the head of the next table,
    // whose gaps are not yet its gutters, under the note »* La variation … Integrated  LNG …«
    let air = |y: &Gp| gutters.contains(&y.id()) || y.r().wide;
    let spans = up.r().gaps.iter().filter(|a| air(a) && a.id() != st[k - 1].id()).any(|a| {
        down.r().gaps.iter().filter(|b| air(b) && b.id() != st[k + 1].id()).any(|b| {
            let (a, b) = (a.r(), b.r());
            overlaps(a.lo, a.hi, b.lo, b.hi) && across(py::max(a.lo, b.lo), py::min(a.hi, b.hi))
        })
    });
    let set_in = {
        let n = n.r();
        rule_around(&n.words, n.baseline(), py::median(n.words.iter().map(|w| w.r().lh)), horizontals).is_some()
    };
    // the rows' other gutters, which a line of text crosses
    let theirs: Vec<(f64, f64)> = rows.iter().flat_map(|y| {
        line_of_gap[&y.id()].r().gaps.iter().filter(|z| z.id() != y.id() && gutters.contains(&z.id())).map(|z| (z.r().lo, z.r().hi)).collect::<Vec<_>>()
    }).collect();
    let plain = {
        let own: Vec<Gp> = n.r().gaps.iter().filter(|y| y.id() != x.id()).cloned().collect();
        !own.is_empty() && !own.iter().any(|y| gutters.contains(&y.id())) && own.iter().any(|y| y.r().width() >= x.r().width())
            && theirs.iter().any(|&(lo, hi)| !overlaps(lo, hi, x.r().lo, x.r().hi) && across(lo, hi))
    };
    (narrow as i32 + apart as i32 + styled as i32 + spans as i32 + set_in as i32 + plain as i32) >= 2
}

pub fn in_number_column(x: &Gp, g: &Gp, line_of_gap: &HashMap<u64, Ln>) -> bool {
    let xr = x.r();
    let gr = g.r();
    number_value(&xr.right.r()) && xr.width() >= xr.ws / WIDE && number_row(&line_of_gap[&xr.id].r(), number_value)
        && py::min((xr.right.r().x - gr.right.r().x).abs(), (xr.right.r().r - gr.right.r().r).abs()) <= xr.ws * xr.em() / WIDE
}

/// A gutter spread through its stripe: to the narrower gaps aligned with it, and to the gaps before the
/// numbers that stand in the column of the number after it. And the wide gaps it runs through as empty air, between
/// its first and last wide gap: they are returned, to be cut once the gaps that stand out are read (through_air).
pub fn spread_gutters(lines: &[Ln], line_of_gap: &HashMap<u64, Ln>, horizontals: &[Rule]) -> Vec<Gp> {
    // the table's gutters before any spreads
    let gutters: HashSet<u64> = lines.iter().flat_map(|l| l.r().gaps.iter().filter(|g| g.r().boundary).map(|g| g.id()).collect::<Vec<_>>()).collect();
    let mut air: Vec<Gp> = vec![];
    for (i, l) in lines.iter().enumerate() {
        let gaps = l.r().gaps.clone();
        // a gutter spreads through its stripe: between the stripe's first and last wide gap, a narrower gap aligned
        // with it is the same gutter (»0,06  kN/m^2« at 0.6 em under »værdi;  [Enhed]«) - unless its line is set apart
        // from the rows (set_apart). The whole stripe was too much: »Fig. 1. Overview of our pipeline utilizing the«
        for g in &gaps {
            if !(g.r().wide && g.r().depth >= 2) {
                continue;
            }
            let walk = stripe_air(lines, i, g, &|x, lo, hi| { let x = x.r(); aligned(&x, lo, hi) && x.width() >= x.ws }, 0.0);
            let st: Vec<Gp> = walk.iter().filter(|(_, counted)| *counted).map(|(x, _)| x.clone()).collect();
            let wide_gaps: Vec<usize> = (0..st.len()).filter(|&k| st[k].r().wide).collect();
            for k in wide_gaps[0]..=*wide_gaps.last().unwrap() {
                if st[k].r().wide || !set_apart(&st, k, line_of_gap, &gutters, horizontals) {
                    st[k].w().boundary = true;
                }
            }
            // and the wide gaps it runs through as empty air (through_air)
            let counted: Vec<usize> = (0..walk.len()).filter(|&k| walk[k].1 && walk[k].0.r().wide).collect();
            air.extend(walk[counted[0]..=*counted.last().unwrap()].iter().filter(|(x, counted)| !counted && x.r().wide).map(|(x, _)| x.clone()));
            // in a condensed table the gutter before a column of numbers can be as narrow as a word gap, or narrower,
            // and between a column aligned left and numbers aligned right its edges move from row to row: it goes
            // through the gap before each number that stands in the column of the number after the wide gap, at its
            // left or its right edge, in a row of numbers (number_row) - at least half a word gap, as between numbers.
            // »KOMPETENCER  1,334« under »Test Split  9,653« (table 1) and the last row »TECHWOLF  0.29« under »HOUSE
            // 0.26«. A stripe of its own, which goes through nothing else: in the gutter's stripe these gaps carried it
            // on up to a subheading, where a word gap aligned with it was cut (»Current prices (EUR billions)«). A
            // number that ends a value, in a row of such numbers: the last words of a justified paragraph's lines end
            // at one edge too, »6000,« in the subheading »Workstation GPUs: NVIDIA RTX PRO 6000, 4-bit« stands where
            // »4/8« begins, the line of »Single models on dev, w/o data augmentation« is a row of numbers only in table
            // 7 beside it, and »=« and »100;« in »Volume indices (2000 = 100; annual percentage changes for columns 1
            // and 2)« are no values
            if !number_value(&g.r().right.r()) {
                continue;
            }
            for x in stripe(lines, i, g, &|x, _, _| in_number_column(x, g, line_of_gap), 0.0) {
                x.w().boundary = true;
            }
        }
    }
    air
}

pub fn paragraph_line(l: &Run, at_soi: &HashMap<usize, Wd>) -> bool {
    !paragraph_neighbours(l, at_soi).is_empty()
}

/// The words stream reads the run's line in a paragraph with (paragraph_line, page_stretch): the end of the line right
/// above that it comes from, the start of the line right below that it goes on to.
///
/// The next line normally starts no further right than the run does. But if the run's last word is hyphenated and
/// continues at the start of the next line (the hyphenation glued in step 1, RawWord.tail), the two lines are running
/// text with a hanging indent, so the next line may start up to WIDE em to the right: a heading, »GENERAL DEFINITIONS
/// AND STRUC-« over »TURAL REQUIREMENTS«, and a reference, »MOLENBERGH'S P., CUNNINGTON R., MATTING-« over »LEY J. B.
/// (2012)«. A continuation further right belongs to the last word alone, not to the line: the chart label »First-« over
/// »professional« at the end of a row of labels, and the table head »Non-« over »Aboriginal« beside the head
/// »Aboriginal«.
pub fn paragraph_neighbours(l: &Run, at_soi: &HashMap<usize, Wd>) -> Vec<Wd> {
    let (first, last) = (l.words[0].r(), l.words.last().unwrap().r());
    let em = largest(&l.words).r().lh;
    let before = first.soi.checked_sub(1).and_then(|s| at_soi.get(&s));
    let after = at_soi.get(&(last.soi + 1));
    let start = if l.words.len() > 1 && is_bullet(&first) { l.words[1].r().x } else { first.x };
    let tail = last.raw.as_ref().and_then(|r| r.r().tail.clone());
    let continued = |a: &Word| crate::records::identical(tail.as_ref(), a.raw.as_ref()) && tail.is_some();
    let mut out = vec![];
    if let Some(b) = before.filter(|b| { let b = b.r(); 0.0 < b.y - first.y && b.y - first.y <= WIDE * em && b.r >= last.r - em / 2.0 }) {
        out.push(b.clone());
    }
    if let Some(a) = after.filter(|a| { let a = a.r(); 0.0 < last.y - a.y && last.y - a.y <= WIDE * em && (a.x <= start + em / 2.0 || continued(&a) && a.x <= start + WIDE * em) }) {
        out.push(a.clone());
    }
    out
}

/// How far the page stretches a word gap: the median gap of its most stretched line of a paragraph, in the
/// line's own em, or None.
pub fn page_stretch(lines: &[Ln], at_soi: &HashMap<usize, Wd>) -> Option<f64> {
    // a line of a paragraph: stream comes to its run from the end of the line right above - a word at most WIDE em
    // higher that reaches as far right as the run - or goes on from the run to the start of the line right below, at
    // most WIDE em lower and no further right than the run begins, or than its text begins after a bullet (»(ii)  all
    // of which are attributed …« over »sentence 1 no. 1 of the WpHG.«). Only a line of a paragraph is stretched by a
    // justified margin, and the most stretched of them is how far the page stretches a word gap: its median gap, in the
    // line's own em. A row of a table is no line of a paragraph, though stream writes it in one go and goes on to the
    // next row's start as to a paragraph's next line: a gutter found in it says so - the gutters of
    // »Mænd  2  4  1  7  86  100« made the page's stretch 4.9 em, so the heads »Indvandrere  Efterkommere  Dansk« over
    // tabel 3.11, 5 em apart, stood out nowhere and stood glued in one line over the table. And a line of a paragraph
    // has its paragraph's text above and below its wide gaps: the lines stream reads it with run across each of them
    // (covered), as text runs across the air a justified margin stretches into a line of it. Table rows stream reads in
    // one go have their gutters in the same places: the head cells »Estimated  Hypothetical«, 4.2 em apart over the
    // columns of »Fair Value after« and »Percentage«, made the page's stretch 4.2 em, and the last three columns of the
    // next table, »1%  10%  20%« over »$748  $1,865  $3,230«, 1.7 em apart, whose stripes the head's centred cells do
    // not line up, stood out nowhere and stood in one cell
    let line_at: HashMap<u64, usize> = lines.iter().enumerate().flat_map(|(k, l)| l.r().words.iter().map(|w| (w.id(), k)).collect::<Vec<_>>()).collect();
    let mut stretch = vec![];
    for l in lines {
        let l = l.r();
        for run in &l.runs {
            let ids: HashSet<u64> = run.words.iter().map(|w| w.id()).collect();
            let run_gaps: Vec<&Gp> = l.gaps.iter().filter(|g| ids.contains(&g.r().left.id()) && ids.contains(&g.r().right.id())).collect();
            let wide: Vec<&Gp> = run_gaps.iter().filter(|g| g.r().wide).copied().collect();
            let neighbours = paragraph_neighbours(run, at_soi);
            let across = neighbours.iter().filter_map(|w| line_at.get(&w.id())).all(|&k| wide.iter().all(|g| covered(k, &g.r(), lines)));
            if !run_gaps.is_empty() && !neighbours.is_empty() && across && !run_gaps.iter().any(|g| g.r().boundary) {
                stretch.push(py::median(run_gaps.iter().map(|g| g.r().width())));
            }
        }
    }
    if stretch.is_empty() { None } else { Some(py::max_of(stretch)) }
}

/// The line's gaps divided at those that are boundaries: the pieces of the line.
pub fn pieces_of(line: &Line) -> Vec<Vec<Gp>> {
    let mut out: Vec<Vec<Gp>> = vec![vec![]];
    for g in &line.gaps {
        if g.r().boundary { out.push(vec![]) } else { out.last_mut().unwrap().push(g.clone()) }
    }
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

/// Line k spans the gap g without having a gap there itself. An ordinary word gap in the line is not a gap there: in a
/// stretched line the gap is wider than the neighbours' word gaps that stand within it (»language  modeling  (Dai and
/// Le,«).
pub fn covered(k: usize, g: &Gap, lines: &[Ln]) -> bool {
    let n = lines[k].r();
    n.words[0].r().x <= g.lo && py::max_of(n.words.iter().map(|w| w.r().r)) >= g.hi
        && !n.gaps.iter().any(|x| {
            let x = x.r();
            (x.wide || x.boundary) && py::min(x.hi, g.hi) - py::max(x.lo, g.lo) >= py::min(x.hi - x.lo, g.hi - g.lo) / 2.0
        })
}

/// The line has text right above and right below, at the same line spacing (at most a tenth of an em apart, as the
/// page's line spacing in step 8 is measured in tenths of an em), that spans the gap without having a gap there
/// itself - one that overlaps at least half of either of the two: it stands in the middle of a paragraph, and the gap
/// is a word gap, however wide it is. A justified margin stretches TeX's gap after a full stop to twice the line's
/// others (»the most. Training is«). Two layout columns without a justified right margin have the column gutter on the
/// neighbouring lines too, a table's column has its gutter there, also where it is narrow (»0,05  kN/m^2«), and a
/// heading has more air above it than below (»4.  Fravær i mere end en måned«).
pub fn in_paragraph(i: usize, g: &Gap, lines: &[Ln]) -> bool {
    if !(0 < i && i + 1 < lines.len()) {
        return false;
    }
    // the line spacing is measured at the gap, on the words right above and below it: two layout columns' lines can
    // stand on one visual line with each its own baseline (»may not cross document boundaries.  Inputs« beside the
    // heading »4.3 Training with large batches«)
    let (gl, gr) = (g.left.r().x, g.right.r().r);
    let baseline_at = |k: usize| {
        let l = lines[k].r();
        let b: Vec<f64> = l.words.iter().filter(|w| { let w = w.r(); overlaps(w.x, w.r, gl, gr) }).map(|w| w.r().y).collect();
        if b.is_empty() { l.baseline() } else { py::median(b) }
    };
    let here = py::median([g.left.r().y, g.right.r().y]);
    let (over, under) = (baseline_at(i - 1) - here, here - baseline_at(i + 1));
    (over - under).abs() <= g.em() / 10.0 && py::max(over, under) <= WIDE * g.em() && covered(i - 1, g, lines) && covered(i + 1, g, lines)
}

/// A heading inside the paragraph: the font shifts between bold and not bold across the gap, stream reads on across it,
/// and the paragraph continues on the next line, at line spacing, under the piece's start and in stream right after the
/// piece's last word, and the next line spans the gap (»Masked Language Model (MLM)  A random sample …«). And the first
/// line of a paragraph with a justified margin, where the gap after a full stop is stretched (»S. Gross and M.
/// Wilber.  Training and investi-«, 1.76 em against the line's 0.70-0.79): without a shift in the font, but after a
/// full stop, the same pattern is a sentence that ends and a new one that begins. The paragraph goes on in its own
/// size, in whole points as Box.style: under »Cumul  145 425«, the last row of a table in 7 pt, stands the note »(a) Le
/// chiffre d’affaires …« in 6 pt.
pub fn first_line(i: usize, g: &Gp, piece: &[Gp], lines: &[Ln]) -> bool {
    let gr = g.r();
    let (left, right) = (gr.left.clone(), gr.right.clone());
    let full_stop = last_in(&left.r().text, ".!?");
    if is_bold(&left.r()) == is_bold(&right.r()) && !full_stop {
        return false;
    }
    let at = piece.iter().position(|x| x.id() == g.id()).expect("StopIteration");
    let mut before: Vec<Wd> = vec![piece[0].r().left.clone()];
    before.extend(piece[..at].iter().map(|x| x.r().right.clone()));
    if right.r().soi != left.r().soi + 1 || i + 1 >= lines.len() || lines[i].r().baseline() - lines[i + 1].r().baseline() > WIDE * gr.em() {
        return false;
    }
    // a bullet in front (»[11]«) and a hanging indent: the paragraph continues under the text after it
    let mut x0 = vec![piece[0].r().left.r().x];
    if before.len() > 1 && is_bullet(&before[0].r()) {
        x0.push(before[1].r().x);
    }
    let last_one = py::max_by_key(piece.iter().map(|x| x.r().right.clone()), |w| w.r().soi).unwrap();
    let next_line = lines[i + 1].r();
    let nxt = next_line.words.iter().find(|w| w.r().soi == last_one.r().soi + 1).cloned();
    let Some(nxt) = nxt else { return false };
    if !x0.iter().any(|x| (nxt.r().x - x).abs() <= gr.em() / 2.0) || !covered(i + 1, &gr, lines) {
        return false;
    }
    // the size of the first word with letters or digits where the next line goes on in stream: »§« has none (»Co.  KG«)
    let mut ws: Vec<Wd> = next_line.words.clone();
    ws.sort_by_key(|w| w.r().soi);
    let on = ws.iter().filter(|w| w.r().soi >= nxt.r().soi).find_map(|w| point_size(&w.r()).filter(|s| *s != 0));
    match on {
        None => true,
        Some(on) => Some(on) == point_size(&left.r()) || Some(on) == point_size(&right.r()),
    }
}

/// The file types one space between the gap's two words, and the air is that space with the letters' tracking on both
/// sides of it: the spacing a file sets between its characters follows every glyph, the space too, and the air between
/// a word's letters is that tracking - the larger of the two words': a pair kerned in a short word stands closer, »AT«
/// in »AS  AT  30  JUNE  2000«. Two or more typed in a row, or air wider than that, set things apart as air does: a
/// file can type a space after a cell and set the next cell where it stands, »No.  Filer«, »$ 158  $ 145«.
fn one_space(g: &Gap) -> bool {
    let (left, right) = (g.left.r(), g.right.r());
    let (l, r) = (left.raw.as_ref().unwrap().r(), right.raw.as_ref().unwrap().r());
    let tracking = |w: &crate::records::RawWord| w.glyph_spans.as_ref().map_or(0.0, |s| {
        if s.len() < 2 { 0.0 } else { py::max(py::median(s.windows(2).map(|p| p[1].al - p[0].ar)), 0.0) }
    });
    r.brk.as_deref() == Some("typed") && r.space.as_deref().is_some_and(|s| py::len(s) == 1)
        && r.start.unwrap() - l.end.unwrap() <= r.space_w + 2.0 * py::max(tracking(&l), tracking(&r)) + EDGE_NOISE * g.em()
}

/// The wide gaps that stand out from their piece's ordinary gaps are boundaries, piece by piece until none
/// does.
pub fn standing_out(lines: &[Ln], at_soi: &HashMap<usize, Wd>, run_of: &HashMap<u64, Run>, stretch: Option<f64>) {
    // stands out: within the piece between the boundaries found - a layout column's gutter separates two columns' gaps,
    // so the right column's word gaps do not make the left column's stretched ones stand out. On a line on its own
    // (paragraph_line), a row of things, again within the pieces that the gaps that stand out cut, until none does:
    // »2024  2025« at 1.9 em, between »2020« and »2030« 5.6 em away, which stand out as air. A line of a paragraph is
    // not cut further: »Allan  H.« in a stretched reference stood alone between two gaps that stood out. The page's
    // stretch is the air between the words of its paragraphs; where the file types one space between two words
    // (one_space), the gap is the line's own word gap, set in its own font and tracking, and does not stand out against
    // the paragraphs' stretch: »(8)  Contracts  in Progress«, a heading in Helvetica Condensed whose spaces are 0.36
    // em, beside paragraphs in Bodoni stretched to 0.17, was cut at every word, and »NOTES  TO
    // CONSOLIDATED  FINANCIAL  STATEMENTS«, tracked 0.33 em a letter, in four pieces
    let mut again = false;
    loop {
        let mut out: Vec<Gp> = vec![];
        for (i, l) in lines.iter().enumerate() {
            let pieces = pieces_of(&l.r());
            for piece in &pieces {
                for g in piece {
                    let gr = g.r();
                    // the air between two pieces of math built in the line (built_of) is the math's own, as beside a
                    // fraction (above): the columns of »𝐵 = (2 1 3; −3 0 −1),« a matrix built in its line, 1 em apart
                    // beside word gaps of 0.3, cut it into boxes, its entries read »( 2 −3«, »1 0«, »3 −1 ),«
                    if in_paragraph(i, &gr, lines) || first_line(i, g, piece, lines) || built_piece(&gr.left.r()) && built_piece(&gr.right.r()) {
                        continue;
                    }
                    let run = run_of.get(&gr.left.id());
                    let alone = stretch.is_some() && !one_space(&gr) && run.is_some_and(|r| !paragraph_line(r, at_soi));
                    if again && !alone {
                        continue;
                    }
                    let others: Vec<f64> = piece.iter().filter(|x| x.id() != g.id()).map(|x| x.r().width()).collect();
                    // a word spaced out letter by letter has its letters' air for the line's ordinary gap: the heads »F
                    // Ä L L I G«, »F Ä L L I G«, »G E S A M T« over the columns of a table, each a word now, stand
                    // apart by the gaps between them as their letters did
                    let mut ordinary: Vec<f64> = piece.iter().filter(|x| x.id() != g.id() && { let x = x.r(); x.width() < WIDE * x.ws })
                        .map(|x| x.r().width()).collect();
                    for x in piece {
                        let x = x.r();
                        for w in [&x.left, &x.right] {
                            let w = w.r();
                            if let Some(s) = w.raw.as_ref().and_then(|r| r.r().spaced) {
                                ordinary.push(s);
                            }
                        }
                    }
                    let (left, right) = (gr.left.r(), gr.right.r());
                    let air = gr.hi - gr.lo >= WIDE * py::max(left.r - left.x, right.r - right.x);
                    // if all the piece's gaps are wide, one of them stands out when stream does not read across it: the
                    // words it separates are not written in a row (the e-mail addresses under the authors)
                    let jump = ordinary.is_empty() && right.soi != left.soi + 1;
                    // if all are wide, the piece has no word gap of its own, and its gaps are held up against each
                    // other: on a stretched line a justified margin has widened them all alike. But only a line of a
                    // paragraph is stretched (paragraph_line): a line on its own is set with the page's word gaps, and
                    // a gap more than WIDE times as wide as the page's most stretched paragraph line is air between two
                    // things - the names in the row of labels under a chart, each under its bar,
                    // »Brutto-Cashflow  Veränderung« at 3.5 em, where the page's paragraphs stretch to 0.8
                    let reference = if !ordinary.is_empty() {
                        py::max_of(ordinary.iter().copied())
                    } else if !others.is_empty() {
                        let mut pool = vec![py::median(others.iter().copied())];
                        if alone {
                            pool.push(stretch.unwrap());
                        }
                        py::min_of(pool)
                    } else {
                        0.0
                    };
                    if gr.wide && (others.is_empty() || air || jump || gr.width() >= WIDE * reference) {
                        out.push(g.clone());
                    }
                }
            }
        }
        let out: Vec<Gp> = out.into_iter().filter(|g| !g.r().boundary).collect();
        if out.is_empty() {
            break;
        }
        for g in &out {
            g.w().boundary = true;
        }
        again = true;
    }
}

/// The gap after a bullet that begins a piece is a boundary where its stripe stands in two lines or more after bullets:
/// a list item over a list item. Not where the word after it is glued to it (glued_words) and begins with a digit: the
/// bullet is then the first part of a number the text layer cut where it sets no air - »1.« and »275« of the factor
/// »1.275«, which stream writes as »(1.)Tj« and right after it »(275)Tj« at a baseline 0.02 pt off, stood in two cells
/// in each of the eight rows of such factors, a column of »1.« beside a column of decimals, and »$« set tight to »62.5«
/// in a total stood apart from it. A dash glued to the text of its item opens the item: the items of a list in Arabic,
/// »–« set against their first word.
pub fn item_gaps(lines: &[Ln], line_of_gap: &HashMap<u64, Ln>) {
    // line -> the gaps after a bullet that is the first word in a piece of the line
    let mut points: HashMap<u64, Vec<Gp>> = HashMap::default();
    // a glyph that stands smaller and higher than the word after it is a mark at the text and not a list item: »*
    // Yunhao Feng …« and »† Corresponding author« in the footnotes. Nor is a word with a mark set on it (set_on) a
    // bullet: the mark is the word's, not the start of an item - »(-11.5) #«, a change in brackets with the mark of a
    // break in the series
    for l in lines {
        let lr = l.r();
        for (j, g) in lr.gaps.iter().enumerate() {
            let gr = g.r();
            let (left, right) = (gr.left.r(), gr.right.r());
            if !gr.boundary && is_bullet(&left) && (j == 0 || lr.gaps[j - 1].r().boundary) && !raised_on(&left, &right)
                && !set_on(&right, &left, gr.ws * gr.em())
                && !(lr.glued.contains(&right.id) && right.text.chars().next().is_some_and(unicode::isdigit)) {
                points.entry(lr.id).or_default().push(g.clone());
            }
        }
    }
    for (i, l) in lines.iter().enumerate() {
        let ms = points.get(&l.id()).cloned().unwrap_or_default();
        for m in &ms {
            let gaps = l.r().gaps.clone();
            let j = gaps.iter().position(|x| x.id() == m.id()).expect("the record is not in the list");
            let mut piece: Vec<Gp> = vec![];
            for x in &gaps[j + 1..] {
                if x.r().boundary {
                    break;
                }
                piece.push(x.clone());
            }
            let t = m.r().left.r().text.clone();
            let glyphs = !t.chars().any(unicode::isdigit) || first_in(&t, "[(") && last_in(&t, "])");
            let (ws, em, width) = { let m = m.r(); (m.ws, m.em(), m.width()) };
            if (glyphs || piece.iter().all(|x| width > x.r().width()))
                && depth(lines, i, m, &|x, _, _| points.get(&line_of_gap[&x.id()].id()).is_some_and(|ps| ps.iter().any(|p| p.id() == x.id())), ws * em / WIDE) >= 2 {
                m.w().boundary = true;
            }
        }
    }
}

/// The piece of the line that stands between a and b: the words and gaps whose middle stands there, with the
/// line's baseline.
pub fn part_between(l: &Line, a: f64, b: f64) -> Line {
    let words: Vec<Wd> = l.words.iter().filter(|w| { let w = w.r(); let m = (w.x + w.r) / 2.0; a <= m && m < b }).cloned().collect();
    let gaps: Vec<Gp> = l.gaps.iter().filter(|g| {
        let g = g.r();
        let (gm, lm, rm) = ((g.lo + g.hi) / 2.0, (g.left.r().x + g.left.r().r) / 2.0, (g.right.r().x + g.right.r().r) / 2.0);
        a <= gm && gm < b && a <= lm && rm < b
    }).cloned().collect();
    Line { runs: l.runs.clone(), ref_: l.ref_.clone(), words, gaps, boxes: vec![], glued: HashSet::default(), id: next_id() }
}

/// The line divided at its layout column gutters - wide gaps whose stripe stands more than WIDE times as deep as the
/// deepest stripe between numbers on the line: a layout column's gutter goes down through the page, a table's gutter
/// only through the table (»92.7  BPE vocabulary of size 30K, …«, 34 lines against 3) - or a boundary that recurs down
/// through the lines, and that stream does not read across: two tables side by side, where stream writes one to the end
/// before the other (»91.2  OpenAI GPT«). Then the other layout column's text and a table beside it do not stand in the
/// number row and its header.
pub fn parts_of(l: &Line) -> Vec<(f64, f64, Line)> {
    let numbers: Vec<i64> = l.gaps.iter().filter(|g| { let g = g.r(); g.boundary && g.number_depth >= NUMBER_DEPTH }).map(|g| g.r().number_depth).collect();
    let cuts: Vec<&Gp> = l.gaps.iter().filter(|g| {
        let g = g.r();
        !numbers.is_empty() && (g.depth as f64 > WIDE * *numbers.iter().max().unwrap() as f64
            || g.boundary && g.depth >= 2 && (g.right.r().soi as i64 - g.left.r().soi as i64).abs() != 1)
    }).collect();
    let mut edges = vec![f64::NEG_INFINITY];
    edges.extend(cuts.iter().map(|g| (g.r().lo + g.r().hi) / 2.0));
    edges.push(f64::INFINITY);
    edges.iter().zip(edges.iter().skip(1)).map(|(a, b)| (*a, *b, part_between(l, *a, *b))).collect()
}

/// The word between the gaps g1 and g2 is a separator or an operator in a cell, with its two sides, not a cell
/// of its own (below).
pub fn operator(g1: &Gap, g2: &Gap) -> bool {
    let t = g1.right.r();
    let tt = t.text.as_str();
    t.id == g2.left.id() && (one_of_chars(tt, SEPARATORS) || one_of_chars(tt, RELATION) || "±∓".contains(tt)
        || operator_sign(tt) && has_digits(&g1.left.r()) && has_digits(&g2.right.r()))
        && raw_of(&t).drawn != Some(true)
        && g1.left.r().soi + 1 == t.soi && t.soi as i64 == g2.right.r().soi as i64 - 1
        && (g1.boundary && g2.boundary || (g1.boundary || g2.boundary) && numeric(&g1.left.r()) && numeric(&g2.right.r()))
        && ([g1.depth, g2.depth, g1.number_depth, g2.number_depth].into_iter().max().unwrap() < 2 || !g1.wide && !g2.wide)
        && py::max(g1.width(), g2.width()) <= WIDE * py::min(g1.width(), g2.width())
}

/// The number row l's gutters continue into the header row above it (and the line below) - here(k) is line k's
/// piece in the number row's layout column.
pub fn header_of(i: usize, l: &Line, here: &dyn Fn(i64) -> Line, lines: &[Ln], horizontals: &[Rule]) {
    // the number row's gutters: its boundaries, but not the two around an operator in a cell, which a later step takes
    // away - the header is measured against the row's cells, »2.3 · 10 19« one of them. Nor the air between a
    // currency's sign and its amount: they are one cell, »$      77.33« under »Fair Value«, whose words stand one over
    // the sign and one over the amount - also where the amount is none, »$      —«
    let mut inner: HashSet<u64> = HashSet::default();
    for (g1, g2) in l.gaps.iter().zip(l.gaps.iter().skip(1)) {
        if operator(&g1.r(), &g2.r()) {
            inner.insert(g1.id());
            inner.insert(g2.id());
        }
    }
    let gut: Vec<Gp> = l.gaps.iter().filter(|g| {
        let g = g.r();
        g.boundary && !inner.contains(&g.id) && !crate::tables::currency(&g.left.r().text)
    }).cloned().collect();
    if !gut.iter().any(|g| g.r().number_depth >= NUMBER_DEPTH) {
        return;
    }
    let mids: Vec<f64> = gut.iter().map(|g| (g.r().lo + g.r().hi) / 2.0).collect();
    // Line n is a row of the table with empty cells, in the number row's columns, not a header over them: a label
    // stands before the number row's first gutter, no word stands across the middle of one of its gutters, each gap
    // there is a boundary already, a number stands after one of them - and a column is empty: one of its gaps holds the
    // middles of two of the gutters, or it ends before the last. The header over the table is measured against each of
    // its rows, also where the first rows have empty cells, and their gutters stand over two of the columns: »ByteNet
    // [18]  23.75« and »Deep-Att + PosUnk [39]  39.2  1.0 · 10 20« between »EN-DE EN-FR EN-DE EN-FR« and the first full
    // row. A full row over the rows is their head - »Tsd. Fahrzeuge/Mio. €  2025  2024 …« under
    // »ABSATZ  UMSATZERLÖSE  OPERATIVES ERGEBNIS«, whose word gap stood over a gutter. The middle: a longer label
    // reaches into the gutter after the number row's own.
    let row = |n: &Line| -> bool {
        if n.words[0].r().r > mids[0] || n.words.iter().any(|w| { let w = w.r(); mids.iter().any(|m| w.x < *m && *m < w.r) }) {
            return false;
        }
        let over: Vec<&Gp> = n.gaps.iter().filter(|x| { let x = x.r(); mids.iter().any(|m| x.lo <= *m && *m <= x.hi) }).collect();
        let empty = n.gaps.iter().any(|x| { let x = x.r(); mids.iter().filter(|m| x.lo <= **m && **m <= x.hi).count() >= 2 })
            || py::max_of(n.words.iter().map(|w| w.r().r)) < *mids.last().unwrap();
        !over.is_empty() && empty && over.iter().all(|x| x.r().boundary) && over.iter().any(|x| number_value(&x.r().right.r()))
    };
    let nl = lines.len() as i64;
    let inside = |k: i64| 0 <= k && k < nl;
    let median_lh = |n: &Line| py::median(n.words.iter().map(|w| w.r().lh));
    for step in [-1i64, 1] {
        // the line right next to it - or, upward, past lines that do not span two of the gutters (a group heading over
        // the first column, »General-purpose guards«) and past the table's other rows (row), the next one, as long as
        // the lines stand close. Downward only the line right under the rows: past the notes under a table and a
        // paragraph, the gutters of the pension assets' nine columns cut the head of the next table, »Other | Debt«
        // over »Securities« - and a drawn rule between two lines that goes across the number row's gutters is the
        // table's own and holds them together, also with more air (the header over »Closed-Source Models« in table
        // III); then each of the header's gaps within the gutters must be one of them, for a subheading also stands
        // under a rule, and only some of its word gaps hit a gutter (»Single models on test (as of July 25, 2019)«) -
        // its word gaps: where step 1 cut a word of the text layer at a subscript, the cut is no gap between two words
        // (»TREVIS c  CART c«, each a word with its subscript, over the columns of TABLE II, whose head was one cell).
        // A line without words in the number row's layout column is skipped. Two rules between the lines are the bottom
        // of one frame and the top of the next, and hold nothing together (the table under »9. Bei Vollmacht gemäß § 34
        // Abs. 3 WpHG« below the table of holdings); rules nearer than a tenth of a line height are one (separated in
        // regions_of)
        let close = |n: &Line, m: &Line, em: f64| (n.baseline() - m.baseline()).abs() <= WIDE * em;
        let rule = |n: &Line, m: &Line| {
            let (a, b) = (n.baseline(), m.baseline());
            let (lo, hi) = if b < a { (b, a) } else { (a, b) };
            let tol = 0.1 * py::min_of(n.words.iter().chain(m.words.iter()).map(|w| w.r().lh));
            let (g0, g1) = (l.gaps[0].r().lo, l.gaps.last().unwrap().r().hi);
            let mut ys: Vec<f64> = horizontals.iter().filter(|(y, x0, x1)| lo < *y && *y < hi && *x0 <= g0 && *x1 >= g1).map(|(y, _, _)| *y).collect();
            py::sort_floats(&mut ys);
            !ys.is_empty() && ys.last().unwrap() - ys[0] <= tol
        };
        let mut k = i as i64 + step;
        let mut previous: Line = l.clone();
        let mut over_rule = false;
        while inside(k) && here(k).words.is_empty() {
            k += step;
        }
        while inside(k) && (!number_row(&here(k), numeric) || step < 0 && row(&here(k))) {
            let n = here(k);
            let em = median_lh(&n);
            if !close(&n, &previous, em) {
                if !rule(&n, &previous) {
                    break;
                }
                over_rule = true;
            }
            if step < 0 && row(&n) {
                previous = n;
                k += step;
                over_rule = false;
                while inside(k) && here(k).words.is_empty() {
                    k += step;
                }
                continue;
            }
            let (x0, x1) = (n.words[0].r().x, py::max_of(n.words.iter().map(|w| w.r().r)));
            // a subheading over the whole table also stands in between: within the number row's gutters between numbers
            // it has only ordinary word gaps, and it has more gaps than the row has gutters under it - it is text, not
            // a header with one cell per column
            let tg: Vec<&Gp> = gut.iter().filter(|g| g.r().number_depth >= NUMBER_DEPTH).collect();
            let t0 = py::max(x0, py::min_of(tg.iter().map(|g| g.r().lo)));
            let t1 = py::min(x1, py::max_of(tg.iter().map(|g| g.r().hi)));
            let heading = !n.gaps.iter().any(|x| { let x = x.r(); x.wide && t0 <= x.lo && x.hi <= t1 })
                && n.gaps.len() > gut.iter().filter(|g| { let g = g.r(); x0 <= g.lo && g.hi <= x1 }).count();
            if gut.iter().filter(|g| { let g = g.r(); x0 < g.lo && g.hi < x1 }).count() >= 2 && !heading {
                break;
            }
            if step > 0 {
                k = nl;
                break;
            }
            previous = n;
            k += step;
            while inside(k) && here(k).words.is_empty() {
                k += step;
            }
        }
        if !inside(k) || number_row(&here(k), numeric) {
            continue;
        }
        // a line between two rows of numbers is a row in the table, not its header (»(E) positional embedding instead
        // of sinusoids« between the »(D)« rows and »big«)
        if inside(k + step) && !here(k + step).words.is_empty() && number_row(&here(k + step), numeric) {
            continue;
        }
        let n = here(k);
        let em = median_lh(&n);
        if !close(&n, &previous, em) {
            if !rule(&n, &previous) {
                continue;
            }
            over_rule = true;
        }
        let (x0, x1) = (n.words[0].r().x, py::max_of(n.words.iter().map(|w| w.r().r)));
        let dividers: Vec<&Gp> = gut.iter().filter(|g| { let g = g.r(); x0 < g.lo && g.hi < x1 }).collect();
        // a head gap that is not wide is the gutter only with evidence from both sides: the word before it stands over
        // the number row's cell before the gutter, and the word after it over the cell after it. A head wider than its
        // column of numbers aligned right has a word gap over the gutter before the column: »Nombre d’actions annulées«
        // over »74 620 711«, »MITTELKURS AM 31.12.« over »2025« and »2024«
        let bounds = &gut;
        // The number row's cell on one side of its gutter g: the words between g and the next boundary.
        let cell = |g: &Gp, step: i64| -> Option<(f64, f64)> {
            let k = bounds.iter().position(|x| x.id() == g.id()).unwrap();
            let (lo, hi) = if step < 0 {
                (if k > 0 { bounds[k - 1].r().hi } else { f64::NEG_INFINITY }, g.r().lo)
            } else {
                (g.r().hi, if k + 1 < bounds.len() { bounds[k + 1].r().lo } else { f64::INFINITY })
            };
            let ws: Vec<Wd> = l.words.iter().filter(|w| { let w = w.r(); lo <= w.x && w.r <= hi }).cloned().collect();
            if ws.is_empty() { None } else { Some((py::min_of(ws.iter().map(|w| w.r().x)), py::max_of(ws.iter().map(|w| w.r().r)))) }
        };
        let over = |w: &Wd, c: Option<(f64, f64)>| c.is_some_and(|c| { let w = w.r(); overlaps(w.x, w.r, c.0, c.1) });
        let evidence = |x: &Gp, g: &Gp| x.r().wide || over(&x.r().left, cell(g, -1)) && over(&x.r().right, cell(g, 1));
        let found: Vec<Option<Gp>> = dividers.iter().map(|g| {
            let (lo, hi) = (g.r().lo, g.r().hi);
            py::max_by_key(n.gaps.iter().filter(|x| {
                let (xl, xh) = (x.r().lo, x.r().hi);
                overlaps(xl, xh, (3.0 * lo + hi) / 4.0, (lo + 3.0 * hi) / 4.0) && evidence(x, g)
            }), |x| py::min(x.r().hi, hi) - py::max(x.r().lo, lo)).cloned()
        }).collect();
        // a subheading over the columns
        let covers = n.words.iter().any(|w| { let w = w.r(); dividers.iter().any(|g| { let g = g.r(); w.x < g.lo && w.r > g.hi }) });
        let word_gap = |x: &Gp| { let raw = x.r().right.r().raw.clone().unwrap(); let raw = raw.r(); !(raw.piece.as_deref().is_some_and(|p| !p.is_empty()) && raw.brk.is_none()) };
        if over_rule && !dividers.is_empty() && n.gaps.iter().any(|x| {
            let xr = x.r();
            dividers[0].r().lo <= xr.lo && xr.hi <= dividers.last().unwrap().r().hi && !found.iter().any(|f| f.as_ref().is_some_and(|f| f.id() == x.id()))
                && word_gap(x)
        }) {
            continue;
        }
        // but a head's word gap is no gutter where the gutter under it is far wider (FAR): two heads over two columns that
        // far apart stand further apart than the words of one text, and the two words are one head over both columns.
        // »Pension Benefits  Other Benefits« over »2009  2008  2009  2008« was cut into a word a column. Where the
        // columns stand close, their heads do too: »Final Synth« over »0.92  0.81«
        let one_head = |x: &Gp, g: &Gp| { let x = x.r(); x.width() <= HALFWAY * x.ws && g.r().width() >= FAR * x.width() };
        if dividers.len() >= 2 && found.iter().all(|x| x.is_some()) && !covers {
            let found: Vec<Option<Gp>> = found.iter().zip(&dividers).map(|(x, g)| x.clone().filter(|x| !one_head(x, g))).collect();
            for x in found.iter().flatten() {
                x.w().boundary = true;
            }
            // a line with headings over several columns right above the header: each of its gaps is wide and stands
            // over one of the header's gutters (»Accuracy  Precision  Recall« over »Final  Synth  Final Synth«) - or
            // over one of the table's, where the header does not reach: »MASK  SAME  RND MNLI  NER« over the masking
            // rates and »Fine-tune  Fine-tune  Feature-based«, which heads only the results
            let m = if inside(k + step) { Some(here(k + step)) } else { None };
            if let Some(m) = m.filter(|m| !m.gaps.is_empty() && close(m, &n, em) && !number_row(m, numeric)) {
                let mx = py::max_of(m.words.iter().map(|w| w.r().r));
                let mut under: Vec<Gp> = found.iter().flatten().cloned().collect();
                under.extend(gut.iter().filter(|g| { let g = g.r(); m.words[0].r().x < g.lo && g.hi < mx }).cloned());
                let ulo = under.iter().map(|f| f.r().lo).fold(f64::INFINITY, f64::min);
                let uhi = under.iter().map(|f| f.r().hi).fold(f64::NEG_INFINITY, f64::max);
                let inner: Vec<&Gp> = m.gaps.iter().filter(|x| { let x = x.r(); x.lo >= ulo - x.em() && x.hi <= uhi + x.em() }).collect();
                if !inner.is_empty() && inner.iter().all(|x| { let x = x.r(); x.wide && under.iter().any(|f| { let f = f.r(); overlaps(x.lo, x.hi, f.lo, f.hi) }) }) {
                    for x in inner {
                        x.w().boundary = true;
                    }
                }
            }
        }
        // and the gutters go on up through the head, line by line, as long as its lines stand at their line spacing
        // over each other: a line of it is cut where it stands over a boundary of the line under it - a wide gap over
        // the middle of that boundary, at each boundary under it - and the head goes on over a line within one piece
        // (»Change in« over »Pension Value«, both over one column). An ordinary word gap is no gutter, though its words
        // stand over two columns: »STANDARD RATES« over the rate sheet's plans, »Policies Inforce« over its two
        // columns. A head over seven lines was cut only at its lowest two, and its upper lines, written left to right
        // with wide gaps, were read across the columns: »Incentive Deferred All« over »Plan | Compensation | Other«. A
        // line with a word across a boundary under it - a group head over a run of columns, a sentence over the table -
        // ends the head, and so does a line that misses a boundary under it. The head's lowest line is the one over the
        // rows that stands across their gutters and is cut at each of them, by whichever rule cut it: a head set left
        // over values set right has its word gaps beside the middle of the rows' gutters, and »Non-Hurr. Hurricane«
        // over »Cat. | Cat.« stood as one, over the column of one of them. A line of a formula over another is cut at
        // none of them
        if step < 0 && dividers.len() >= 2 && !covers
            && dividers.iter().all(|g| n.gaps.iter().any(|x| { let (x, g) = (x.r(), g.r()); x.boundary && overlaps(x.lo, x.hi, g.lo, g.hi) })) {
            let mut u = n.clone();
            let mut j = k + step;
            loop {
                while inside(j) && here(j).words.is_empty() {
                    j += step;
                }
                if !inside(j) {
                    break;
                }
                let o = here(j);
                if !close(&o, &u, median_lh(&o)) || number_row(&o, numeric) {
                    break;
                }
                let under: Vec<Gp> = u.gaps.iter().filter(|g| g.r().boundary).cloned().collect();
                if o.words.iter().any(|w| { let w = w.r(); under.iter().any(|g| { let g = g.r(); w.x < g.lo && w.r > g.hi }) }) {
                    break;
                }
                let (ox0, ox1) = (o.words[0].r().x, py::max_of(o.words.iter().map(|w| w.r().r)));
                let inner: Vec<&Gp> = under.iter().filter(|g| { let g = g.r(); ox0 < g.lo && g.hi < ox1 }).collect();
                let hits: Vec<Option<Gp>> = inner.iter().map(|g| {
                    let (lo, hi) = (g.r().lo, g.r().hi);
                    py::max_by_key(o.gaps.iter().filter(|x| {
                        let (xl, xh) = (x.r().lo, x.r().hi);
                        x.r().wide && overlaps(xl, xh, (3.0 * lo + hi) / 4.0, (lo + 3.0 * hi) / 4.0)
                    }), |x| py::min(x.r().hi, hi) - py::max(x.r().lo, lo)).cloned()
                }).collect();
                if !hits.iter().all(|x| x.is_some()) {
                    break;
                }
                for x in hits.iter().flatten() {
                    x.w().boundary = true;
                }
                u = o;
                j += step;
            }
        }
    }
}

/// A gap whose words stream does not write in a row, and between them writes the lines under the text before it and
/// then the lines over the text after it, is a cell's edge (cells_in_stream).
pub fn cells_in_stream(lines: &[Ln]) {
    // stream gives a cell's lines together and then goes back up for the next cell: where it writes, between the two
    // words of a gap, first lines under the text before the gap and then lines over the text after it, the cell of the
    // one goes on under it and the cell of the other begins over it - however narrow the gap is. The heads of a table
    // set column by column, a column's head over two to four lines beside the next one's at a word gap: »Share | Other
    // equity« over »premium | instruments«, »Number of Shares of | Market Value of | Unearned Shares,« under »Equity
    // Incentive Plan« over the next two columns.
    //
    // A word gap that stream writes in a row is never cut so: a title over the columns, »STANDARD RATES«. Nor two words
    // with less than half a word gap between, which stand joined (glued_words): »Bygge« and its hyphen, which stream
    // writes after »projekter« under it. Nor a word and a mark set smaller than it after it (as raised_on measures it,
    // and as set_on only where the two are drawn: an OCR layer's sizes are the engine's guesses), which is read with
    // it: »10:45 ●«, the sailings via Southworth in a ferry's timetable, whose dots stream writes after the column of
    // times. Every word between is one of the lines' own - none hidden, none dropped - and a line of a cell:
    //   - under or over the gap's line by half the line's height at least, its largest word's;
    //   - under the text before the gap (or over the text after it), its middle on its own side of the gap's middle,
    //     and under (over) no other cell's text: not past the gap into the text on its other side, nor past the
    //     boundary before (after) into the text there. A cell's lines are of unequal length: a name's second line may
    //     run on past the middle of the air before the next column, and the lines over a column's short line may run on
    //     past its end - the left column's last line of a two-column OCR layer and the right column's footnote line,
    //     read as one line »… which Napoleon had  daughter or nearest heiress …«, with the right column's longer lines
    //     over the footnote's. A line across the gap is no line of either cell (two lines of vertical Japanese that
    //     stream writes in the middle of the next);
    //   - set in the line's size: a word set smaller between them says nothing of where the lines stand - a note mark
    //     raised on a line of a cell, »Have not Vested (12)«, or the script of a symbol, »λ« with »−1« over »1«, which
    //     TeX writes after the symbol, under and over the line;
    //   - on a line with no piece of a formula in it, as the gap's own line: TeX writes the numerator and the
    //     denominator of a fraction (built_piece), a label over an arrow, an accent over a letter as the lines of two
    //     cells are written - »u = m−sv / 1−s .«, »X × V −→ π 1 X«, »1/2 d/dt ‖Γ Ω‖« with the fractions' digits in the
    //     text's font - a word in a math font or in Unicode's math letters (math_word, math_letters), or math built in
    //     two dimensions; not a math symbol alone, which plain text has too: »~ AUTHORITIES« in the left column of an
    //     encyclopedia's OCR layer.
    let formula = |w: &Word| built_piece(w) || math_word(w) || math_letters(&w.text) > 0;
    // the lines with a piece of a formula in them
    let in_formula: Vec<bool> = lines.iter().map(|l| l.r().words.iter().any(|w| formula(&w.r()))).collect();
    let at: HashMap<usize, (Wd, usize)> = lines.iter().enumerate().flat_map(|(i, l)| l.r().words.iter().map(|w| (w.r().soi, (w.clone(), i))).collect::<Vec<_>>()).collect();
    let mut cut: Vec<(usize, Gp)> = vec![];
    for (i, l) in lines.iter().enumerate() {
        let lr = l.r();
        let (base, lh) = (lr.baseline(), lr.ref_.r().lh);
        for (k, g) in lr.gaps.iter().enumerate() {
            let gr = g.r();
            let (left, right) = (gr.left.r(), gr.right.r());
            if gr.boundary || right.soi <= left.soi + 1 || gr.width() < gr.ws / WIDE || in_formula[i]
                || right.lh < (1.0 - NOISE) * left.lh && right.painted() && left.painted() {
                continue;
            }
            let mid = (gr.lo + gr.hi) / 2.0;
            // the text of the cells around: where the line's text before the boundary before the gap ends, and where
            // its text after the boundary after it begins
            let before = lr.gaps[..k].iter().rposition(|x| x.r().boundary).map_or(f64::NEG_INFINITY, |j| lr.gaps[j].r().left.r().r);
            let after = lr.gaps[k + 1..].iter().position(|x| x.r().boundary).map_or(f64::INFINITY, |j| lr.gaps[k + 1 + j].r().right.r().x);
            // each word between, set in the line's size: a line under the text before the gap (-1), over the text
            // after it (1), or neither (0)
            let side = |w: &Word, j: usize| {
                let m = (w.x + w.r) / 2.0;
                if in_formula[j] {
                    0
                } else if w.y < base - lh / 2.0 && m <= mid && before <= w.x && w.r <= gr.hi {
                    -1
                } else if w.y > base + lh / 2.0 && mid <= m && gr.lo <= w.x && w.r <= after {
                    1
                } else {
                    0
                }
            };
            let sides: Option<Vec<i64>> = (left.soi + 1..right.soi).filter_map(|s| match at.get(&s) {
                None => Some(None),
                Some((w, j)) if w.r().lh >= (1.0 - NOISE) * lh => Some(Some(side(&w.r(), *j))),
                Some(_) => None,
            }).collect();
            if sides.is_some_and(|v| !v.is_empty() && !v.contains(&0) && v.windows(2).all(|p| p[0] <= p[1])) {
                cut.push((i, g.clone()));
            }
        }
    }
    // and a gap in the middle of a paragraph stays a word gap (in_paragraph, as running_text_joined has it): the lines
    // over and under it span it without a gap there, »of the vanishing L 1 (r 1/2 ρ 1 ) = 0« with its fraction of plain
    // digits - asked when every cut is made, for the lines of the heads are cut at the same edges over and under
    for (_, g) in &cut {
        g.w().boundary = true;
    }
    let text: Vec<&Gp> = cut.iter().filter(|(i, g)| in_paragraph(*i, &g.r(), lines)).map(|(_, g)| g).collect();
    for g in text {
        g.w().boundary = false;
    }
}

/// A row of numbers' gutters continued into the line right above it and the line right below (header_of).
pub fn heads_over_numbers(lines: &[Ln], horizontals: &[Rule]) {
    // a table's gutters between numbers in a column continue into the header row above (and the line below): if the
    // neighbouring line stands at most WIDE em from a row that is mostly numbers, and it has a gap over the middle half
    // of each of the row's gutters within its width - at least two, and for each the one that overlaps most (»Organic
    // Items  Price/kg«) - those gaps are the same gutters, also where they are as narrow as a word gap
    // (»Final  Synth  Final  Synth« over the number columns) - only the line right at the number row: chained further
    // they hooked onto the prose's gaps (the footnotes of a law text). A caption over the table does not hit every
    // gutter, and in a subheading such as »Single-task single models on dev« a word covers one of the gutters
    for (i, whole) in lines.iter().enumerate() {
        let parts = parts_of(&whole.r());
        for (a, b, l) in parts {
            if l.words.is_empty() || !number_row(&l, numeric) {
                continue;
            }
            // line k's piece in the number row's layout column
            let here = |k: i64| part_between(&lines[k as usize].r(), a, b);
            header_of(i, &l, &here, lines, horizontals);
        }
    }
}

/// A separator or an operator with air on both sides is no boundary on either side.
pub fn operators_joined(lines: &[Ln]) {
    for l in lines {
        // a separator with equal air on both sides - »Én indgang  ·  Jane Doe« - is text, not two boundaries around a
        // cell that is only »·«; a dash for an empty value in a column (»0.79  -  -  0.98«) has gutters that recur down
        // through the rows, and a bullet after a layout column's gutter has far more air on one side, and they stay. If
        // there is only narrow air on both sides, it is an operator in a cell, also when it recurs down through the
        // rows (»3.3 · 10 18« in table 2). So is a glyph that says something about the two sides of it (RELATION):
        // »(2000  =  100;« in the subheading »Volume indices (2000 = 100; annual percentage changes …)« across table
        // 2.9 lines up with the gutters between its columns of numbers, and »=« stood as a cell of its own. Only a
        // glyph that stream writes between its two sides: a large »=« that stream writes after the label beside it,
        // whose second line it stands level with, is a part of its own between the label and the fraction
        // (»management  =  («). Between two numbers it is one value - a pair, a ratio, a range - also when the gutter
        // of a column of numbers runs through only one side of it: »119 / 421«, »8.98 / 12.48« in a column left
        // aligned, where the stripes cut »119 | / 421« in one row and »79 / | 125« in the next, and »2025 – 2027« - and
        // a value with its error, »0.4003 ± 0.0135« under »Qwen3-1.7B«, whose »±« stood as a column of its own. Not
        // between words: »plastic volume = (« would leave »Virgin«, the label's first line, after the »=«
        let gaps = l.r().gaps.clone();
        for (g1, g2) in gaps.iter().zip(gaps.iter().skip(1)) {
            let op = operator(&g1.r(), &g2.r());
            if op {
                g1.w().boundary = false;
                g2.w().boundary = false;
            }
        }
    }
}

/// A number's closing bracket is the number's: a word of nothing but closing brackets - a percent sign after them -
/// that stream writes right after a number whose bracket it closes, a word gap from it at most, stands in its box. A
/// negative amount whose closing bracket the file types after a space, »(49 )«, hangs the bracket out past the column's
/// digits, in air that no other row of the column has text in, and »)« stood as a column of its own, the year over it
/// spanning two. Only the bracket alone: joining the words between a lone opening bracket and a closing one took the
/// markers »( 1 )« of a regulation's notes out of their list and the two tall brackets around a cover's title into one
/// box across it. Stream order is the tie, and a drawn rule between them still cuts (ruled_gaps, after this).
pub fn brackets_closed(lines: &[Ln]) {
    let balance = |t: &str| t.chars().filter(|c| "([".contains(*c)).count() as i64 - t.chars().filter(|c| ")]".contains(*c)).count() as i64;
    for l in lines {
        for g in &l.r().gaps {
            let join = {
                let gr = g.r();
                let (a, b) = (gr.left.r(), gr.right.r());
                let closing = !b.text.is_empty() && b.text.trim_end_matches('%').chars().all(|c| ")]".contains(c)) && !b.text.starts_with('%');
                closing && !gr.wide && b.soi == a.soi + 1 && a.text.chars().any(|c| c.is_ascii_digit()) && balance(&a.text) >= -balance(&b.text)
                    && balance(&a.text) > 0
            };
            if join {
                g.w().boundary = false;
            }
        }
    }
}

/// The piece of the line that holds g, as if g were no boundary.
pub fn piece_of(l: &Line, g: &Gp) -> Vec<Gp> {
    let mut out: Vec<Gp> = vec![];
    for x in &l.gaps {
        if x.r().boundary && x.id() != g.id() {
            if out.iter().any(|y| y.id() == g.id()) {
                break;
            }
            out = vec![];
        } else {
            out.push(x.clone());
        }
    }
    out
}

pub fn running_text(i: usize, l: &Line, g: &Gp, lines: &[Ln]) -> bool {
    let piece = piece_of(l, g);
    let gr = g.r();
    if piece[0].id() == g.id() && is_bullet(&gr.left.r()) || gr.right.r().soi != gr.left.r().soi + 1 {
        return false;
    }
    in_paragraph(i, &gr, lines) || first_line(i, g, &piece, lines)
}

/// The words from the one that opens a bracket to the one that closes it are one text where only word gaps stand between
/// them: no gutter goes between two of them. »(in millions)«, centred over four columns of values, had its one space in
/// the gutter between the second and the third, and was cut into »(in« and »millions)«. The bracket opens on a word
/// without digits and closes on one with a letter: »( 1 )« is a marker, »[ ]« an empty check box, »(118)  (102)« two
/// amounts. Words stream writes in a row, and no wide gap between them: a cell's open bracket is closed on its own next
/// line, not by the cell beside it.
pub fn brackets_kept(lines: &[Ln]) {
    let mut kept: Vec<Gp> = vec![];
    for l in lines {
        // the gaps since the bracket opened
        let mut open: Option<Vec<Gp>> = None;
        for g in &l.r().gaps {
            let gr = g.r();
            let (a, b) = (gr.left.r(), gr.right.r());
            if a.text.starts_with(['(', '[']) && a.text.chars().count() > 1 && !a.text.contains([')', ']']) && !has_digits(&a) {
                open = Some(vec![]);
            }
            let Some(mut gaps) = open.take() else { continue };
            if gr.wide || b.soi != a.soi + 1 || b.text.contains(['(', '[']) {
                continue;
            }
            gaps.push(g.clone());
            if !b.text.contains([')', ']']) {
                open = Some(gaps);
            } else if b.text.chars().any(char::is_alphabetic) {
                kept.extend(gaps);
            }
        }
    }
    for g in kept {
        g.w().boundary = false;
    }
}

/// A wide gap in running text is no boundary.
pub fn running_text_joined(lines: &[Ln]) {
    // a wide gap in running text is a word gap, however wide it is and whatever it lines up with on other lines: the
    // line stands in the middle of a paragraph (in_paragraph), or it is the paragraph's first line, which the next line
    // goes on from in stream and spans (first_line). The stripe through »Left:  A block of ResNet« (TeX's air after a
    // colon in the first line of the caption) lined up with the edge of »256-d out« in the figure two lines above it,
    // and the caption was cut after »Left:«. Only a wide gap: a narrow one is a boundary by what stands on each side of
    // it (numbers in a column), and the numbers above and below span it as a paragraph's lines do (»2,0  –5,0« between
    // »12  –13« and »34  –37«). Only where stream writes the two words in a row: running text is written word after
    // word, and a layout column's gutter stands between two words stream did not write in a row - beside a short last
    // line, the lines around span it as far as the items' hanging indent (»2022.  [59]«). And not the gap after the
    // bullet that begins the piece: it is a list item's, and its item is no running text (»2.« before »Selskaberne
    // tager højde for de af«, whose next line begins under »2.«). Nor the air between two columns of values
    // (value_columns). Decided for all the lines before any is changed:
    // covered reads the boundaries on the lines around
    let mut text: Vec<Gp> = vec![];
    for (i, l) in lines.iter().enumerate() {
        let lr = l.r();
        for g in &lr.gaps {
            if g.r().boundary && g.r().wide && running_text(i, &lr, g, lines) && !value_columns(lines, i, g) {
                text.push(g.clone());
            }
        }
    }
    for g in text {
        g.w().boundary = false;
    }
}

/// A space of text set on a grid and a gap inside one value are no boundaries.
pub fn grid_and_groups_joined(lines: &[Ln]) {
    // text set on a grid has spaces, not gutters (on_grid), and a number its groups of thousands, whatever the gutters
    // around them spread into
    for l in lines {
        for g in &l.r().gaps {
            let off = { let g = g.r(); g.grid || g.group };
            if off {
                g.w().boundary = false;
            }
        }
    }
}

pub fn through(w: &Word, y0: f64, y1: f64) -> bool {
    let m = w.y + w.lh / 2.0;
    y0 <= m && m <= y1
}

/// A gap that a drawn vertical rule goes through at the height of both words is a boundary.
pub fn ruled_gaps(lines: &[Ln], verticals: &[Rule]) {
    // the rule goes through the middle of both words' height: a table's vertical rule that ends at the table's lower
    // edge touches the top of the loose box around the footnote under it (»mellem 1,9 og 2,7 m u.t.«). Between the
    // words: in the gap, or in the edge of a word's advance within a tenth of its height - the hyphen of »Construc-«
    // reaches 0.3 pt past the rule between the heads »Construction« and »Residential property prices«
    for l in lines {
        for g in &l.r().gaps {
            let hit = {
                let gr = g.r();
                let (left, right) = (gr.left.r(), gr.right.r());
                let tol = py::min(left.lh, right.lh) / 10.0;
                verticals.iter().any(|&(x, y0, y1)| gr.lo - tol <= x && x <= gr.hi + tol && through(&left, y0, y1) && through(&right, y0, y1))
            };
            if hit {
                g.w().boundary = true;
            }
        }
    }
}

/// A gutter goes on through the air of a line it runs through as empty air, between its first and last wide gap
/// (spread_gutters): a wide gap whose air holds the gutter's stripe is the gutter, also where neither of its edges is
/// aligned with it - the line on the left a paragraph's short last one, or ended by a glyph whose ink stops short of
/// the column's edge, and the line on the right a paragraph's first, indented. »…舞台上演绎了«, whose ink ends 1.6 pt before
/// its square (the column's other lines end theirs within 0.7), and »古语云：…«, begun two squares into the next column,
/// were read as one line across the gutter, one square wide, through which the gutter runs 40 lines deep. Cut once the
/// gaps that stand out are read (standing_out), which reads a line's gaps against the gaps of its piece: cut first, the
/// gutter left »80  4  3.5  94« a piece of its own, whose gaps of 1 em then stood out from nothing, and the sum was
/// read as one line apart from its signs.
pub fn through_air(air: &[Gp]) {
    for g in air {
        g.w().boundary = true;
    }
}

/// (6) Which gaps separate two boxes. First the stripes, the numbers and the size; then the gutters' stripes; then,
/// within the pieces between the boundaries found, the gaps that stand out; then the air the gutters run through
/// (through_air) and the air between two columns of values (values_apart); then the list items; then the edges of the
/// cells stream writes cell by cell.
///
/// (The rules for each are told at the functions below it: stripe, gutter, number, size, stands out, list item - a
/// separator with air on both sides, an ordinary word gap, a wide gap in running text, a gap a drawn vertical rule
/// goes through, as boundaries_of tells them.)
pub fn boundaries_of(lines: &[Ln], verticals: &[Rule], horizontals: &[Rule], marks: &[Box4], ws: Option<f64>) {
    own_word_gaps(lines, ws);
    on_grid(lines, marks);
    let line_of_gap: HashMap<u64, Ln> = lines.iter().flat_map(|l| l.r().gaps.iter().map(|g| (g.id(), l.clone())).collect::<Vec<_>>()).collect();
    glued_words(lines);
    gaps_wide(lines);
    even_squares(lines);
    number_groups(lines);
    stripe_depths(lines);
    let incidental = incidental_stripes(lines);
    text_stripes(lines, &incidental);
    first_boundaries(lines);
    let air = spread_gutters(lines, &line_of_gap, horizontals);
    let at_soi: HashMap<usize, Wd> = lines.iter().flat_map(|l| l.r().words.iter().map(|w| (w.r().soi, w.clone())).collect::<Vec<_>>()).collect();
    let run_of: HashMap<u64, Run> = lines.iter().flat_map(|l| l.r().runs.iter().flat_map(|r| r.words.iter().map(|w| (w.id(), r.clone())).collect::<Vec<_>>()).collect::<Vec<_>>()).collect();
    let stretch = page_stretch(lines, &at_soi);
    standing_out(lines, &at_soi, &run_of, stretch);
    through_air(&air);
    values_apart(lines);
    item_gaps(lines, &line_of_gap);
    cells_in_stream(lines);
    heads_over_numbers(lines, horizontals);
    operators_joined(lines);
    brackets_closed(lines);
    brackets_kept(lines);
    running_text_joined(lines);
    grid_and_groups_joined(lines);
    ruled_gaps(lines, verticals);
}
