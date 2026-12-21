//! Formulas (step 7b): math boxes in a row in stream, taken out of their lines as one block each, their
//! words on one line in stream order (formulas_of, and the tests it asks of a box).
use crate::blocks::{Block, Blk};
use crate::boundaries::{aligned, NUMBER_DEPTH, RELATION};
use crate::drawing::Rule;
use crate::frame::{script, SPACELESS};
use crate::garbled::{built_boxes, han_letters};
use crate::geometry::overlaps;
use crate::glyphs::face;
use crate::hidden::WIDE;
use crate::layout::{built_piece, largest, math_letters, math_word, Box_, Bx, Gp, Ln, Wd, Word};
use crate::py;
use crate::records::{identical, next_id, place_in, Rec, Value};
use crate::stream::math_font;
use crate::unicode;
use crate::writer::{formula_line, numbered};
use crate::maps::IndexMap;
use crate::maps::HashSet;

/// A number where an int and a float meet in one sum: (value, an int). Whole numbers this small are
/// exact in a float, so only the sum (sum_num) needs to know which is which.
type Num = (f64, bool);

/// `sum(xs)` of ints and floats: CPython adds the ints exactly until the first float, adds that one plainly, and then
/// the floats with Neumaier's compensation and the ints plainly - the compensation added at the end.
fn sum_num(xs: impl IntoIterator<Item = Num>) -> f64 {
    let mut it = xs.into_iter();
    let mut f = 0.0;
    loop {
        match it.next() {
            None => return f,
            Some((x, true)) => f += x,
            Some((x, false)) => {
                f += x;
                break;
            }
        }
    }
    let mut c = 0.0f64;
    for (x, int) in it {
        if int {
            f += x;
            continue;
        }
        let t = f + x;
        if f.abs() >= x.abs() { c += (f - t) + x } else { c += (x - t) + f }
        f = t;
    }
    if c != 0.0 && c.is_finite() { f + c } else { f }
}

/// `max(a, b)`: a, unless b is greater.
fn max_num(a: Num, b: Num) -> Num {
    if b.0 > a.0 { b } else { a }
}

/// The word's raw record says it hangs under the point it is set at (`w.raw and w.raw.hangs`).
fn hangs(w: &Word) -> bool {
    w.raw.as_ref().is_some_and(|r| r.r().hangs == Some(true))
}

/// Its characters, counted as Python's len does.
fn len(t: &str) -> usize {
    t.chars().count()
}

/// Its letters, counted (`sum(c.isalpha() for c in t)`).
fn letters(t: &str) -> usize {
    t.chars().filter(|&c| unicode::isalpha(c)).count()
}

/// The word's style's »font-family«: {name: glyphs}, where it has one.
fn families(w: &Word) -> Option<IndexMap<String, i64>> {
    let raw = w.raw.as_ref()?.r();
    let fam = raw.style.as_ref()?.get("font-family")?;
    if fam.is_empty() {
        return None;
    }
    Some(fam.iter().map(|(v, n)| (if let Value::Str(s) = v { s.clone() } else { String::new() }, *n)).collect())
}

pub fn value_gap(g: &Gp) -> bool {
    let g = g.r();
    g.left.r().text.chars().chain(g.right.r().text.chars()).any(unicode::isdigit)
}

pub fn table_cell(b: &Box_, cells: &HashSet<u64>) -> bool {
    cells.contains(&b.words[0].r().id) || cells.contains(&b.words.last().unwrap().r().id)
}

pub fn text_word(w: &Word, body: &str) -> bool {
    face(Some(&w.font)) == body && letters(&w.text) >= 2
}

/// A word of the body text: two letters or more in the page's own font - its first glyph and all its letters and
/// digits. »2ΛN« is no word: TeX sets »2« and »Λ« in the body text's font and »N« in its math font.
pub fn body_text_word(w: &Word, body: &str) -> bool {
    let fam = families(w);
    text_word(w, body) && fam.is_none_or(|f| f.len() == 1 && f.contains_key(body))
}

/// Body text: at least half of the box's glyphs are words (two letters or more) in the page's own font. A text index in
/// the formula is not enough. Or a letter of Chinese, Japanese or Korean (han_letters), in any font - also on a page
/// where most glyphs stand in the math font, which is then the page's own: »(2) 此映射代表的下同调类为 A ∈ H 2 (|X a |;Z), …«.
pub fn prose_box(b: &Box_, body: &str, two: &HashSet<u64>) -> bool {
    let words: usize = b.words.iter().filter(|w| body_text_word(&w.r(), body)).map(|w| len(&w.r().text)).sum();
    let all: usize = b.words.iter().map(|w| len(&w.r().text)).sum();
    2 * words >= all || han_letters(b) && !two.contains(&b.id)
}

/// A sentence, which the math box beside it on its line stands in: body text (prose) - beside a big sign that hangs
/// under its line (words_in_stream) of two words or more: a word alone is the sign's name or stands in it, »cosh« and
/// »exp« before the big brackets they apply to, »minimize«, »log 2« under the fraction bar in »J := ⌈ log(diam Ω h /d 0
/// ) / log 2 ⌉«; elsewhere a word is enough, the heads of a table's columns, »d ff« before »h d k d v P drop ϵ ls«. Or
/// three words or more begun in the page's own font that hold half of its glyphs: a sentence full of math, »Then as
/// (λ(σ), x(σ)) ∈ (0; Λ) × R n is a …« - two are a formula's, »TA(S tr ) =«.
pub fn sentence_box(b: &Box_, beside: &Box_, body: &str, two: &HashSet<u64>) -> bool {
    let hung = beside.words.iter().any(|w| hangs(&w.r()));
    let begun: Vec<&Wd> = b.words.iter().filter(|w| text_word(&w.r(), body)).collect();
    (prose_box(b, body, two) && (!hung || b.words.iter().filter(|w| body_text_word(&w.r(), body)).count() >= 2))
        || begun.len() >= 3
            && 2 * begun.iter().map(|w| len(&w.r().text)).sum::<usize>() >= b.words.iter().map(|w| len(&w.r().text)).sum::<usize>()
}

/// The word's glyphs in a font that satisfies in_face(name): a word in several fonts is counted in the fonts of its
/// letters and digits (style), not in the first glyph's - »{« stands in CMSY10 before the e-mail addresses in
/// typewriter font. A word without letters and digits is counted in its font.
fn glyph_count(w: &Word, in_face: &dyn Fn(&str) -> bool) -> Num {
    if let Some(fam) = families(w) {
        let some: i64 = fam.iter().filter(|(name, _)| in_face(name)).map(|(_, n)| *n).sum();
        let all: i64 = fam.values().sum();
        return ((len(&w.text) as i64 * some) as f64 / all as f64, false);
    }
    (if in_face(&face(Some(&w.font))) { len(&w.text) as f64 } else { 0.0 }, true)
}

fn companion(name: &str, body: &str, cm_body: bool) -> bool {
    let up = name.to_uppercase();
    up.starts_with("CMR") && name != body || !cm_body && up.starts_with("CM") && !math_font().is_match(name) && !up.contains("TT")
}

fn math_box(b: &Box_, body: &str, two: &HashSet<u64>, rows: &HashSet<u64>, cells: &HashSet<u64>, cm_body: bool) -> bool {
    if prose_box(b, body, two) || rows.contains(&b.line().id()) || table_cell(b, cells) || b.formula_box || b.garbled {
        return false;
    }
    // a line that says a sentence (said) with math built in it stands in its paragraph, in any font: the second line of
    // definition 4.1, »((P S) β condition in-short ), if I s,t (u n ) → β and … in ( Ḣ s (R N ) ) ′ as n → ∞. The
    // functional I s,t«, in the theorem's italics with its brackets set in it, went out of the definition as a formula
    if b.built() && said_box(b) {
        return false;
    }
    // in a math font, or a letter of math (math_letters) in any: the subscript »1 (𝑡) =« set on the line of »𝛼(𝑡)∇𝑢 𝑛«
    // in formula 3 left it with too few glyphs in fonts that say so
    let math = |name: &str| math_font().is_match(name);
    let m = sum_num(b.words.iter().map(|w| {
        let w = w.r();
        let family = w.raw.as_ref().and_then(|r| r.r().family.clone()).unwrap_or_default();
        let c = if !math_font().is_match(&family) { glyph_count(&w, &math) } else { (len(&w.text) as f64, true) };
        max_num(c, (math_letters(&w.text) as f64, true))
    }));
    let f = sum_num(b.words.iter().map(|w| glyph_count(&w.r(), &|name| companion(name, body, cm_body))));
    let all = b.words.iter().map(|w| len(&w.r().text)).sum::<usize>() as f64;
    // the math font and the companion together, and more than WIDE times as many glyphs as the words in the page's own
    // font: »P E (pos,2i) = sin(pos/10000 2i/d model )« with »model« in the body text's font, but not the heading »AR m
    // 1k« in a table
    let body_words = b
        .words
        .iter()
        .filter(|w| face(Some(&w.r().font)) == body && letters(&w.r().text) >= 2)
        .map(|w| len(&w.r().text))
        .sum::<usize>() as f64;
    m > 0.0 && 2.0 * (m + f) >= all && m + f > WIDE * body_words || f == all
}

/// `re.fullmatch(r"\(\S+\)", b.text)`: a number in brackets, »(2.2)«.
pub fn formula_number(b: &Box_) -> bool {
    let t: Vec<char> = b.text().chars().collect();
    t.len() >= 3 && t[0] == '(' && t[t.len() - 1] == ')' && t[1..t.len() - 1].iter().all(|&c| !unicode::isspace(c))
}

/// A little math and not body text: »0 = safe,« (»safe« in typewriter font).
fn some_math(b: &Box_, body: &str, two: &HashSet<u64>, rows: &HashSet<u64>, cells: &HashSet<u64>) -> bool {
    b.words.iter().any(|w| {
        let w = w.r();
        let f = face(Some(&w.font));
        math_word(&w) || f.to_uppercase().starts_with("CMR") && f != body
    }) && !prose_box(b, body, two)
        && !rows.contains(&b.line().id())
        && !table_cell(b, cells)
        && !b.formula_box
        && !b.garbled
}

/// The box's baseline and top - but a big sign of TeX's, an integral or a tall bracket, hangs under the point it is set
/// at (words_in_stream) and stands from its ink's bottom to its top: measured up from that point by its line height, it
/// stood a glyph's height above its ink, level with the line of the sentence over the formula, »∫« beside »and«. The
/// pieces of a fraction set in the line (built_of) reach over and under it: the numerator of »|G| ≥ b 2 (k, g, s) ≥ 1/2
/// M(k, g).« stood level with »Then« over it, and the formula went into the proof under it.
pub fn box_height(b: &Box_) -> (f64, f64) {
    let plain: Vec<Wd> = b.words.iter().filter(|w| !hangs(&w.r())).cloned().collect();
    let own: Vec<Wd> = plain.iter().filter(|w| !built_piece(&w.r())).cloned().collect();
    let plain = if own.is_empty() { plain } else { own };
    let hung: Vec<(f64, f64, f64, f64)> =
        b.words.iter().filter(|w| hangs(&w.r())).map(|w| w.r().raw.as_ref().unwrap().r().box_.unwrap()).collect();
    let low = if !plain.is_empty() { largest(&plain).r().y } else { py::min_of(hung.iter().map(|k| k.1)) };
    (low, py::max_of(plain.iter().map(|w| w.r().y + w.r().lh).chain(hung.iter().map(|k| k.3))))
}

pub fn same_level(a: &Box_, b: &Box_) -> bool {
    let ((a0, a1), (b0, b1)) = (box_height(a), box_height(b));
    overlaps(a0, a1, b0, b1)
}

/// The boxes xs are pieces of math built around the formula f's lines, written where TeX builds them, as built() reads
/// them: a numerator and a denominator, the entries of a matrix, in any font. They are no words of the body text, they
/// stand within the formula's last box a and its next math box c, which stand on one line - the lines of a footnote
/// between two footnotes in a font the formulas share are no pieces - or centred over or under c, as a numerator wider
/// than its denominator stands: »C T = σ²(E(T)) / T²«, each at most WIDE line heights above or below one of the
/// formula's lines, and at least one of them above or below the line of a and of c - all on that line, they are the
/// cells of a row: »ρ .609 .629 … .640 ± .240« - and they fill the air between the two with no air wider than WIDE line
/// heights: the labels of two trees side by side, between two math labels in stream, are no pieces of one formula.
fn built_between(xs: &[Bx], f: &[Bx], c_: &Bx, lh: f64, body: &str) -> bool {
    let a_ = f.last().unwrap();
    let (a, c) = (a_.r(), c_.r());
    if xs.iter().any(|x| x.r().words.iter().any(|w| body_text_word(&w.r(), body))) {
        return false;
    }
    let inside = |x: &Box_| py::min(a.x(), c.x()) - lh <= x.x() && x.r() <= py::max(a.r(), c.r()) + lh;
    let centred = |x: &Box_| (x.x() + x.r() - c.x() - c.r()).abs() <= lh;
    if !same_level(&a, &c) || !xs.iter().all(|x| inside(&x.r()) || centred(&x.r())) {
        return false;
    }
    if !xs.iter().all(|x| f.iter().chain(std::iter::once(c_)).any(|y| (x.r().baseline() - y.r().line().r().baseline()).abs() < WIDE * lh)) {
        return false;
    }
    if xs.iter().all(|x| identical(Some(&x.r().line()), Some(&a.line())) || identical(Some(&x.r().line()), Some(&c.line()))) {
        return false;
    }
    let mut spans: Vec<(f64, f64)> = [a.x(), c.x()].into_iter().zip([a.r(), c.r()]).chain(xs.iter().map(|b| (b.r().x(), b.r().r()))).collect();
    spans.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap().then(p.1.partial_cmp(&q.1).unwrap()));
    let mut reach = spans[0].1;
    for &(x0, x1) in &spans[1..] {
        if x0 - reach > WIDE * lh {
            return false;
        }
        reach = py::max(reach, x1);
    }
    true
}

pub fn signed(b: &Box_) -> bool {
    b.text().chars().any(|c| unicode::category(c) == "Sm")
}

/// Mostly words: at least half of the box's glyphs in words of two letters or more, in any font - a sentence set in
/// italics, as a theorem is, is no body text in the page's own font, but no formula's either: »random hypergraph G ∼ G
/// (r) (n, p) contains w.h.p. a perfect matching with at least (1 − µ)«. The pieces of math built in its line
/// (built_of) are no words of a sentence: »cos γ« over »g √(2σ/g) (cos ψ m − cos γ)« in a formula, which then no longer
/// stood around its integrals.
pub fn worded(b: &Box_) -> bool {
    let words: usize = b.words.iter().filter(|w| letters(&w.r().text) >= 2 && !built_piece(&w.r())).map(|w| len(&w.r().text)).sum();
    2 * words >= b.words.iter().map(|w| len(&w.r().text)).sum::<usize>()
}

/// A big sign hangs under the point it is set at (words_in_stream): an integral, a sum, a tall bracket - math built in
/// two dimensions, in any font: the sums of formulas 1.10 to 1.15 in txfonts' txex, a name that says nothing of math.
fn hanging_box(b: &Box_, body: &str, two: &HashSet<u64>, rows: &HashSet<u64>, cells: &HashSet<u64>) -> bool {
    b.words.iter().any(|w| hangs(&w.r()))
        && !prose_box(b, body, two)
        && !said_box(b)
        && !rows.contains(&b.line().id())
        && !table_cell(b, cells)
        && !b.formula_box
        && !b.garbled
}

pub fn hung_in(f: &[Bx]) -> bool {
    f.iter().any(|c| c.r().words.iter().any(|w| hangs(&w.r())))
}

/// The box says a sentence with math in it: three words or more of two letters or more, in no math font - the line a
/// fraction or a big sign is set in stands in a paragraph, not apart: »λ(x) = w 2 (x) / w 1 (x). So the claim is
/// proved, since ∇w 2 (x) = …«. The words of a formula are fewer, »for … and …« beside a case. In any font of text: on
/// a page full of math the page's own font can be a math font, and »Proposition A.1. For fixed 0 < δ < 1/4, we have«
/// went on a formula with the running head over it. A word is letters together, with punctuation at its ends only:
/// letters on both sides of a bracket are a function applied, »exp(sim(z,« in formula 2, whose second line went into
/// the paragraph under it. Nor is a piece of math built in the line (built_of) a word of its sentence: »cos γ« over »g
/// √(2σ/g) (cos ψ m − cos γ)« before »dγ → +∞« went into the paragraph over it. Three different words: a formula says
/// the names of its functions again and again, »log L = N (α log λ − log Γ(α)) + (α − 1) ∑ log log P i /P 0 …« went
/// into the paragraph under it.
pub fn said_box(b: &Box_) -> bool {
    // - and a word is counted once, whatever punctuation stands at its ends: »sec« and »(sec« in »∫ tan 2k+1 θ sec 3
    // θdθ = ∫ (sec 2 θ − 1) k sec 2 θd sec θ.« are one word, said again
    let mark = |c: char| unicode::category(c).starts_with('M');
    let spoken = |t: &str| -> Option<String> {
        let t: Vec<char> = t.chars().collect();
        let (mut i, mut j) = (0, t.len());
        while i < j && !unicode::isalpha(t[i]) {
            i += 1;
        }
        while j > i && !(unicode::isalpha(t[j - 1]) || mark(t[j - 1])) {
            j -= 1;
        }
        let core = &t[i..j];
        if core.iter().filter(|&&c| unicode::isalpha(c)).count() >= 2
            && core.iter().all(|&c| unicode::isalpha(c) || mark(c) || "-'’‐‑–".contains(c))
        {
            Some(core.iter().collect::<String>().to_lowercase())
        } else {
            None
        }
    };
    // - and a sentence runs its words on, two different ones side by side, where a formula sets the names of its
    // functions each between its math: »| sinh (t g /2) cosh (t h /2) + cosh (t g /2) sinh (t h /2) cos θ P |« says
    // three names, none beside another, and went into the sentence over it. A script written without spaces runs its
    // words on in one: »是与其相邻的« between »𝑥 = − 𝜋/6« and its line's end is a sentence's words, and the two lines of
    // question 7 stood as one formula, its options torn apart under it - and an operator of math with its limit under
    // it is no word of a sentence (built_of): »prox γφ (x) := arg min« over »y∈R n«
    let said: Vec<Option<String>> = b
        .words
        .iter()
        .map(|w| {
            let w = w.r();
            let operator = w.raw.as_ref().is_some_and(|r| r.r().operator == Some(true));
            if math_word(&w) || built_piece(&w) || operator { None } else { spoken(&w.text) }
        })
        .collect();
    let different: HashSet<&String> = said.iter().flatten().collect();
    different.len() >= 3
        && (said.windows(2).any(|p| matches!((&p[0], &p[1]), (Some(t), Some(u)) if t != u))
            || said.iter().flatten().any(|t| SPACELESS.contains(&script(&t.chars().next().unwrap().to_string()).as_str())))
}

/// A fraction is set in the box (built_of): math built in two dimensions, in any font - the fractions of the cases in
/// »s̃ C,ϵ (p, q, r) = { −2/q + ϵ, …« in Times and txfonts, whose names say nothing of math.
fn fraction_box(b: &Box_, body: &str, two: &HashSet<u64>, rows: &HashSet<u64>, cells: &HashSet<u64>) -> bool {
    b.built()
        && !prose_box(b, body, two)
        && !said_box(b)
        && !rows.contains(&b.line().id())
        && !table_cell(b, cells)
        && !b.formula_box
        && !b.garbled
}

/// The box stands on one of the formula's lines, or level with one of its boxes: the line a big sign hangs on is
/// the line of the words beside it.
pub fn on_formula_line(x: &Box_, f: &[Bx]) -> bool {
    f.iter().any(|c| identical(Some(&x.line()), Some(&c.r().line())) || same_level(x, &c.r()))
}

/// `re.search(r"[^\W\d_]{3}", t)`: three letters in a row - a character of a word that is no decimal digit and no
/// underscore.
fn three_letters(t: &str) -> bool {
    let mut run = 0;
    for c in t.chars() {
        run = if unicode::isalnum(c) && !unicode::isdecimal(c) && c != '_' { run + 1 } else { 0 };
        if run >= 3 {
            return true;
        }
    }
    false
}

/// What stream writes beside the formula, not words, is its, when the formula is built around a big sign or the box has
/// a sign of math in it: »g · π 1 (g −1 · v).« after the sum of formula 1.10, in the text's own italic - not a value
/// after a letter in a math font that heads a table's row, »ρ .609 .629 …«, and no box with three letters in a row: the
/// sentence under formula 6.4 in a theorem's italics, »for almost every (x, y) ∈ R 2n , where K 0 = …«.
fn joins_formula(x: &Box_, f: &[Bx], rows: &HashSet<u64>, cells: &HashSet<u64>) -> bool {
    (signed(x) || hung_in(f))
        && !worded(x)
        && !x.words.iter().any(|w| three_letters(&w.r().text))
        && !formula_number(x)
        && !rows.contains(&x.line().id())
        && !table_cell(x, cells)
        && on_formula_line(x, f)
}

fn under_prose(k: usize, boxes: &[Bx], body: &str, two: &HashSet<u64>, h: f64) -> bool {
    k > 0 && prose_box(&boxes[k - 1].r(), body, two) && (boxes[k].r().x() - boxes[k - 1].r().x()).abs() <= h
}

pub fn formula_at(c: &Box_) -> f64 {
    if c.words.iter().any(|w| hangs(&w.r())) { c.baseline() } else { c.line().r().baseline() }
}

/// (7b) The formulas: a formula stands on one line, its words in stream order (formula_line).
///
/// A box is math when at least half of its glyphs stand in a math font (MATH_FONT: CMMI, CMSY, CMEX) or in a
/// companion - CMR, when it is not the page's own font, as for the numbers in a formula - and at least one glyph stands
/// in a math font; or when it stands wholly in a companion (the numerator »1« in 1/rank(n)). CMBX and CMTI are not
/// companions: in a document set in CMR they are headings and italics. A box that is body text (prose) is never math. A
/// line of body text with a little math in it is not (»job ad j with sentences s 1 , . . . , s n j«, 18 glyphs in SFRM
/// against 11).
///
/// TeX writes a formula's glyphs together in stream, so a formula is math boxes in a row in stream: »CAP =« is s5, the
/// fraction and the sums s7-s15 and the number s18, and the other layout column's text stands elsewhere in stream. The
/// formula is broken by body text and by its number, not by distance - the bracket in formula 10 stands 23.5 pt above
/// »R i =«. A box between two math boxes, or with a little math in it, on one of the formula's lines, is included
/// (»rank(n)«, »0 = safe,«) - but not one with a word in the page's own font; the box just before, on one of the
/// formula's lines, is the formula's label when it ends with »=« (»CAP =«, »RP@5 =«, not »Define«); and a box »(n)«
/// just after, on one of the formula's lines, is its number and stands after a \t.
///
/// A table's cells are not a formula, not even in a math font: a line with at least two boundaries between numbers in a
/// column is a row in a table (»µ d  0.867  0.864 …« and »δ VP 1B (%)  −0.45  −0.45 …« in table 2), and a box at a
/// gutter whose stripe goes through two words in the page's own font is a cell (»O(1)  O(1)« under »Sequential  Maximum
/// Path Length«). Wide gaps that recur on the lines above and below are not enough: a fraction and a sum with limits
/// have them too (»RP@5 = 1/N ∑ …«).
///
/// The formula's boxes are taken out of the lines and are one block.
pub fn formulas_of(lines: &[Ln], h: f64, bars: &[Rule]) -> Vec<Blk> {
    let mut n: IndexMap<String, i64> = IndexMap::default();
    for l in lines {
        for w in &l.r().words {
            let w = w.r();
            if !w.text.is_empty() {
                *n.entry(face(Some(&w.font))).or_default() += len(&w.text) as i64;
            }
        }
    }
    let body: String = py::max_by_key(n.iter(), |(_, k)| **k).map(|(f, _)| f.clone()).unwrap_or_default();
    let body = body.as_str();
    // a row of a table holds values: at least one of its gutters between numbers has a digit beside it. Signs and
    // brackets alone stand in columns in a formula too: the minus signs and the big brackets of formulas 13 to 15, set
    // under each other, made rows of their lines, and no box of them was math - where a table has a column of signs
    // beside its values, »1 × 64d 21.7 5.8«
    let mut rows: HashSet<u64> = HashSet::default();
    for l in lines {
        let numbers: Vec<Gp> = l.r().gaps.iter().filter(|g| g.r().boundary && g.r().number_depth >= NUMBER_DEPTH).cloned().collect();
        if numbers.len() >= 2 && numbers.iter().any(value_gap) {
            rows.insert(l.id());
        }
    }
    let mut cells: HashSet<u64> = HashSet::default();
    for l in lines {
        for g in &l.r().gaps {
            let g = g.r();
            if g.boundary && g.text_stripe {
                cells.insert(g.left.r().id);
                cells.insert(g.right.r().id);
            }
        }
    }
    // and a box at a gutter over a row of values is a cell: the line right under it that reaches across the gutter is a
    // row of a table (rows) with a gutter of its own under it - the heads of a table of statistics in a math font, »p«
    // and »η̂²_G« over ».009« and ».012«, were one formula and one cell over the two columns. A formula's number over
    // the next formula's is no head over a row: no row of values stands right under it. Nor is a row of a matrix over
    // the next: the heads stand on a line with a word of the body text, the row's label (»Effect«), and the line says
    // nothing about two sides (RELATION) - the entries of the matrix after »J τ =« became cells.
    for l in lines {
        let lr = l.r();
        if lr.words.iter().any(|w| w.r().text.chars().any(|c| RELATION.contains(c))) || !lr.words.iter().any(|w| text_word(&w.r(), body)) {
            continue;
        }
        drop(lr);
        for g in &l.r().gaps {
            let gr = g.r();
            if !(gr.boundary && gr.wide && gr.right.r().soi == gr.left.r().soi + 1) {
                continue;
            }
            let base = l.r().baseline();
            let under = lines.iter().filter(|k| {
                let k = k.r();
                k.baseline() < base && k.words[0].r().x < gr.lo && py::max_of(k.words.iter().map(|w| w.r().r)) > gr.hi
            }).max_by(|a, b| a.r().baseline().partial_cmp(&b.r().baseline()).unwrap_or(std::cmp::Ordering::Equal));
            if under.is_some_and(|k| rows.contains(&k.id()) && k.r().gaps.iter().any(|x| { let x = x.r(); x.wide && aligned(&x, gr.lo, gr.hi) })) {
                cells.insert(gr.left.r().id);
                cells.insert(gr.right.r().id);
            }
        }
    }
    let two = built_boxes(lines, bars);
    // in a document that is not set in Computer Modern, the CM fonts stand only in math: the bold vector »y = x +« in
    // CMBX10 before the sum in formula 3. In a document in CMR, CMBX and CMTI are headings and italics. The typewriter
    // faces (CMTT, CMSLTT, CMITT) are no companion: they are code and addresses, not math - the e-mail addresses
    // »{a,b,…}@example.com« and the lines of a listing »v0 := ld state[748]« in CMTT9 were read as formulas
    let cm_body = body.to_uppercase().starts_with("CM");
    let mut boxes: Vec<Bx> = lines.iter().flat_map(|l| l.r().boxes.clone()).collect();
    boxes.sort_by_key(|b| b.r().soi());
    let (rows, cells, two) = (&rows, &cells, &two);
    let m: Vec<bool> = boxes
        .iter()
        .map(|b| {
            let b = b.r();
            math_box(&b, body, two, rows, cells, cm_body) || hanging_box(&b, body, two, rows, cells) || fraction_box(&b, body, two, rows, cells)
        })
        .collect();
    let same_line = |x: &Bx, c: &Bx| identical(Some(&x.r().line()), Some(&c.r().line()));
    let mut taken: HashSet<u64> = HashSet::default();
    let mut out: Vec<Blk> = vec![];
    let mut i = 0;
    while i < boxes.len() {
        // a math box right after body text on the same line is math in a sentence and does not begin a formula - unless
        // it is a sentence of its own with math built in two dimensions in it, a row with text and formula (below)
        if !m[i]
            || (i > 0 && sentence_box(&boxes[i - 1].r(), &boxes[i].r(), body, two) && same_level(&boxes[i - 1].r(), &boxes[i].r())
                && !(two.contains(&boxes[i].id()) && han_letters(&boxes[i].r())))
        {
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < boxes.len() {
            let f = &boxes[i..j + 1];
            let nb = &boxes[j + 1];
            // the formula's number ends it: »(2.2)«, set in CMR10 - a companion on a page set in SimSun - went on into
            // the number of the heading under it, »2.2 κ = 1 时 …«. A number has a digit and stands on one of the
            // formula's lines: »(⃗µ)« over a product in formula 2.1 is its limit
            if formula_number(&nb.r()) && nb.r().text().chars().any(unicode::isdigit) && on_formula_line(&nb.r(), f) {
                break;
            }
            if m[j + 1] || some_math(&nb.r(), body, two, rows, cells) && f.iter().any(|c| same_line(nb, c)) || joins_formula(&nb.r(), f, rows, cells) {
                j += 1;
            } else if j + 2 < boxes.len()
                && m[j + 2]
                && !prose_box(&nb.r(), body, two)
                && !formula_number(&nb.r())
                && f.iter().chain(std::iter::once(&boxes[j + 2])).any(|c| same_line(nb, c))
            {
                j += 2;
            }
            // a word between two of its math boxes on its line is its: the name of a function, »log« in »1 T − t ϕ (
            // log ( T T − t ) , …«
            else if j + 2 < boxes.len()
                && m[j + 2]
                && nb.r().words.len() == 1
                && !formula_number(&nb.r())
                && same_level(&nb.r(), &boxes[j + 2].r())
                && f.iter().any(|c| same_line(nb, c) || same_level(&nb.r(), &c.r()))
            {
                j += 2;
            } else {
                // the pieces stream writes between two of its math boxes, in any font, standing where they are built
                // around it: »3« over »4« in the body text's font between »0 = 3H 2 −« and »β + 2« broke it in two
                let mut k = j + 1;
                while k < boxes.len() && !m[k] && !prose_box(&boxes[k].r(), body, two) && !formula_number(&boxes[k].r()) {
                    k += 1;
                }
                let lh = py::median(f.iter().flat_map(|c| c.r().words.iter().map(|w| w.r().lh).collect::<Vec<_>>()));
                if k < boxes.len() && m[k] && built_between(&boxes[j + 1..k], f, &boxes[k], lh, body) {
                    j = k;
                } else {
                    break;
                }
            }
        }
        // what stands on its lines between it and its number is its: the full stop after formula 2
        {
            let f = &boxes[i..j + 1];
            let mut k = j + 1;
            while k < boxes.len()
                && !m[k]
                && !prose_box(&boxes[k].r(), body, two)
                && !formula_number(&boxes[k].r())
                && on_formula_line(&boxes[k].r(), f)
            {
                k += 1;
            }
            if k > j + 1
                && k < boxes.len()
                && formula_number(&boxes[k].r())
                && boxes[k].r().text().chars().any(unicode::isdigit)
                && on_formula_line(&boxes[k].r(), f)
            {
                j = k - 1;
            }
        }
        let mut f: Vec<Bx> = boxes[i..j + 1].to_vec();
        // math built in two dimensions in a sentence of Chinese, Japanese or Korean (han_letters, built_boxes) - in the
        // math or beside it on its line - is a formula, a row with text and formula, at the body text's left edge and
        // with body text beside it: »6. 已知 𝑎 = e^(−2021/2022), 𝑏 = 1/2022, …« under »[答案]:D [解析]:«, »对于 A 选项, lim 𝑥→0
        // 𝑓(𝑥)/𝑥 = 𝑚, 推不出来 …«
        let beside: Vec<Bx> = [if i > 0 { Some(&boxes[i - 1]) } else { None }, boxes.get(j + 1)]
            .into_iter()
            .flatten()
            .filter(|x| han_letters(&x.r()) && f.iter().any(|c| same_line(x, c)))
            .cloned()
            .collect();
        let row = f.iter().chain(&beside).any(|c| two.contains(&c.id())) && (!beside.is_empty() || f.iter().any(|c| han_letters(&c.r())));
        // body text right after it at the height of its last box - a big sign is no line's: the closing brace of »H ⊥
        // := { χ ∈ Â : … }« reaches down into the height of the next line
        let last = f.iter().rev().find(|c| !c.r().words.iter().all(|w| hangs(&w.r()))).unwrap_or(f.last().unwrap()).clone();
        if !row
            && j + 1 < boxes.len()
            && sentence_box(&boxes[j + 1].r(), &f.last().unwrap().r(), body, two)
            && same_level(&last.r(), &boxes[j + 1].r())
        {
            i = j + 1; // body text right after at the same height: math in a sentence
            continue;
        }
        let line: HashSet<u64> = f.iter().map(|c| c.r().line().id()).collect();
        // what stream writes just before it on one of its lines with a sign of math in it, not body text nor taken, is
        // its left side: »0 = 2Ḣ + H 2« in the body text's font before the bracket of formula 14, and »+« that opens
        // the second line of formula 12 - not the heads of a table's columns before a minus sign set over the line,
        // »CEGAR CEGAR −«, and not a line of the paragraph, at the body text's left edge under its line: »which case χ
        // sudd = 0, and χ ef f = χ pert = 2V C« before »¯hv ( e iβ 1 ωz/v … ) .«. A sign alone is no formula to have
        // one: a name with its marks, »Illia Polosukhin ∗ ‡«
        let mut k = i;
        let alone = !f.iter().any(|c| c.r().text().chars().any(unicode::isalnum));
        while k > 0
            && !alone
            && !m[k - 1]
            && !worded(&boxes[k - 1].r())
            && !formula_number(&boxes[k - 1].r())
            && !taken.contains(&boxes[k - 1].id())
            && on_formula_line(&boxes[k - 1].r(), &f)
            && (signed(&boxes[k - 1].r()) || hung_in(&f))
            && !under_prose(k - 1, &boxes, body, two, h)
        {
            k -= 1;
        }
        f.splice(0..0, boxes[k..i].iter().cloned());
        i = k;
        if i > 0
            && !m[i - 1]
            && boxes[i - 1].r().text().ends_with('=')
            && line.contains(&boxes[i - 1].r().line().id())
            && !taken.contains(&boxes[i - 1].id())
        {
            f.insert(0, boxes[i - 1].clone());
        }
        // the number stands on one of the formula's lines - or just below, at most WIDE line heights, to the right,
        // when the formula fills the layout column - below its lowest line's denominators (built_of, line_distance):
        // »(2)« under »− α log exp(…) / ∑ exp(…) },« stood more than WIDE line heights under its line, and the formula
        // went into the paragraph under it
        let bottom = py::min_of(f.iter().map(|c| c.r().baseline()).chain(f.iter().flat_map(|c| {
            c.r().words.iter().filter(|w| built_piece(&w.r()) && !hangs(&w.r())).map(|w| w.r().y).collect::<Vec<_>>()
        })));
        let fx = |f: &[Bx]| py::min_of(f.iter().map(|c| c.r().x()));
        let fr = |f: &[Bx]| py::max_of(f.iter().map(|c| c.r().r()));
        let mut nr: Option<Bx> = None;
        if j + 1 < boxes.len() && formula_number(&boxes[j + 1].r()) {
            let b = boxes[j + 1].r();
            if on_formula_line(&b, &f) || 0.0 < bottom - b.baseline() && bottom - b.baseline() <= WIDE * b.lh() && b.x() > (fx(&f) + fr(&f)) / 2.0 {
                nr = Some(boxes[j + 1].clone());
            }
        }
        // - or before it on its line, set at the left: »(2.8)« before »U(z) = …«, which stood beside it as two cells of a
        // row, a table with »and« and formula 2.9
        if nr.is_none()
            && i > 0
            && formula_number(&boxes[i - 1].r())
            && !taken.contains(&boxes[i - 1].id())
            && line.contains(&boxes[i - 1].r().line().id())
            && boxes[i - 1].r().r() <= fx(&f)
        {
            nr = Some(boxes[i - 1].clone());
        }
        // - unless it is built around a big sign that hangs under its line, and holds no sentence: displayed math, also
        // where it fills the layout column from its left edge (»F k H −1 ( gr i L h ) → F k H −1 ( h / L i+1 h ) →
        // …«) - not a definition set in a smaller size before its formula, »Definition 7 Let C ∗ : H ∗ ← B ∗ ∧ ϕ ∗ …«
        let big = f.iter().any(|c| c.r().words.iter().any(|w| hangs(&w.r()))) && !f.iter().any(|c| worded(&c.r()));
        if nr.is_none()
            && (i > 0
                && prose_box(&boxes[i - 1].r(), body, two)
                && (fx(&f) - boxes[i - 1].r().x()).abs() <= h
                && !row
                && !big
                || !f.iter().any(|c| c.r().text().chars().any(unicode::isalpha)))
        {
            i = j + 1; // no number, at the body text's left edge or no letters: not a formula
            continue;
        }
        for c in f.iter().chain(nr.iter()) {
            let line = c.r().line();
            let at = place_in(&line.r().boxes, c);
            line.w().boxes.remove(at);
            taken.insert(c.id());
        }
        // if the formula's boxes stand on two or more lines that each say something about two sides (RELATION) in the
        // formula's own size, each line is its own formula, and what stands on other lines (numerator, denominator,
        // limits) belongs to the nearest: »P E (pos,2i) = sin(…)« above »P E (pos,2i+1) = cos(…)«. The limits under a
        // sum (»t=1«) stand smaller, and an array after a tall bracket is one formula
        let mid = py::median(f.iter().flat_map(|c| c.r().words.iter().map(|w| w.r().lh).collect::<Vec<_>>()));
        // - a tall bracket around its lines, not a sign set in one of them (built_of): the brackets of »x (l) = Attn feat X
        // ( Q X (…), K X (…), V X (…) ),« and the line under it
        let high = f.iter().any(|c| {
            c.r().words.iter().any(|w| {
                let w = w.r();
                face(Some(&w.font)).to_uppercase().starts_with("CMEX") && w.lh >= WIDE * mid && !built_piece(&w)
            })
        });
        // its big signs stand where they are drawn: measured up from the point it is set at, »∫« stood a glyph's height
        // above its ink, and the formula it opens stood before the sentence over it, »A straightforward computation
        // yields«
        for c in &f {
            let words: Vec<Wd> = c
                .r()
                .words
                .iter()
                .map(|w| {
                    if hangs(&w.r()) {
                        let k = w.r().raw.as_ref().unwrap().r().box_.unwrap();
                        Rec::new(Word { y: k.1, lh: k.3 - k.1, id: next_id(), ..w.r().clone() })
                    } else {
                        w.clone()
                    }
                })
                .collect();
            c.w().words = words;
        }
        let mut rel: IndexMap<u64, f64> = IndexMap::default();
        if !high {
            for c in &f {
                let c = c.r();
                if c.words.iter().any(|w| w.r().lh >= mid && w.r().text.chars().any(|ch| RELATION.contains(ch))) {
                    rel.insert(c.line().id(), c.line().r().baseline());
                }
            }
        }
        let mut groups: IndexMap<u64, Vec<Bx>> = IndexMap::default();
        // a big sign by where it is drawn: the integral of the second line of »G(t) = ∫ … = ∫ …« hung from a point at
        // the height of the first
        for c in &f {
            let key = if rel.len() > 1 {
                let at = formula_at(&c.r());
                *py::min_by_key(rel.iter(), |(_, y)| (**y - at).abs()).unwrap().0
            } else {
                0
            };
            groups.entry(key).or_default().push(c.clone());
        }
        let mut groups: Vec<Vec<Bx>> = groups.into_values().collect();
        groups.sort_by(|a, b| {
            let top = |cs: &Vec<Bx>| -py::max_of(cs.iter().map(|c| c.r().baseline()));
            top(a).partial_cmp(&top(b)).unwrap()
        });
        // the number goes with the line it stands on - or, set between them, with the one nearest it: given to the
        // last, it raised that line over the one before, »∂y/∂η = …, (40)« over »∂y/∂ξ = …«, the number set in the
        // middle of the four
        let home = match &nr {
            None => groups.len() - 1,
            Some(nr) => groups
                .iter()
                .position(|g| g.iter().any(|c| identical(Some(&c.r().line()), Some(&nr.r().line()))))
                .unwrap_or_else(|| {
                    py::min_by_key(0..groups.len(), |&j| {
                        py::min_of(groups[j].iter().map(|c| (c.r().line().r().baseline() - nr.r().baseline()).abs()))
                    })
                    .unwrap()
                }),
        };
        for (gk, g) in groups.iter().enumerate() {
            let nr_here = if gk == home { nr.clone() } else { None };
            let words: Vec<Wd> = g.iter().flat_map(|c| c.r().words.clone()).collect();
            let formula = numbered(&formula_line(&words, false), nr_here.as_ref(), g, "\t", false);
            let mut bs = g.clone();
            bs.extend(nr_here.iter().cloned());
            out.push(Rec::new(Block { formula: Some(formula), number: nr_here, ..Block::new(bs) }));
        }
        i = j + 1 + usize::from(nr.as_ref().is_some_and(|nr| j + 1 < boxes.len() && identical(Some(nr), Some(&boxes[j + 1]))));
    }
    out
}
