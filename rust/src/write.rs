//! The writing of a page (step 10): its parts as sections in the reading order (write), a table as it is
//! written (table_of), a paragraph cut where its style or its indent says a new section begins (styles_of,
//! style_runs, paragraphs), the style of a section (font_of), and a list (list_marker, list_of, list_items).
use crate::blocks::Blk;
use crate::boundaries::is_bullet;
use crate::charts::inside;
use crate::drawing::{FillBox, Rule};
use crate::glyphs::{BOLD, ITALIC, NOISE};
use crate::hidden::WIDE;
use crate::images::{boxes_in, place_of};
use crate::layout::{built_piece, math_word, Bx, Wd, DASHES};
use crate::parts::{block_of, BoxEdges, Edges, Part, Rw};
use crate::py;
use crate::read::Picture;
use crate::records::{identical, truthy, yes, Value};
use crate::tables::{cell_text, grid_text, head_lines, column_headings_joined, table_rows_with, Field};
use crate::unicode;
use crate::writer::{destination, formula_line, item_html, numbered, text_of, unlinked, Cells, Code, GridBox, HiddenText, Item, Items, Region, Sec, Section};
use crate::maps::IndexMap;
use crate::maps::HashMap;
use std::sync::LazyLock;

type K4 = (f64, f64, f64, f64);

/// »a)«, »(iv)«, »B.«
static LIST_MARK: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^(?:\(?(?:[A-Za-z]|[ivxlcdm]{1,6}|[IVXLCDM]{1,6})[.)]|\((?:[A-Za-z]|[ivxlcdm]{1,6}|[IVXLCDM]{1,6})\))\z").unwrap()
});
/// a running number an ordered list says as it stands: »1.«, »12.«
static ORDERED: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^(?:0|[1-9]\d{0,8})\.\z").unwrap());
/// glyphs that only say an item begins: <ul> says it (⮚ is Wingdings' arrowhead as Unicode gives it, symbols)
const PLAIN_BULLETS: &str = "•◦‣⁃∙●▪■◆♦►▶▸➢➤⮚⚫◼>›»";

pub fn plain_bullet(t: &str) -> bool {
    let mut cs = t.chars();
    matches!((cs.next(), cs.next()), (Some(c), None) if PLAIN_BULLETS.contains(c) || DASHES.contains(c))
}

/// A table's rows - [(fields, boxes or None)], a row's fields its cells' texts and the slots they cover (Covered) - as
/// the table that is written (Cells): a row its cells, an empty one too, each with the columns it covers to its right
/// as its colspan and the rows it covers under it as its rowspan. Consecutive rows with boxes stand in one region, with
/// the box region(their boxes) gives them (write).
pub fn table_of(rows: &[(Vec<Field>, Option<Vec<Bx>>)], region: Option<&dyn Fn(&[Bx]) -> GridBox>) -> Cells {
    let td = |n: usize, k: usize, f: &str| {
        let mut cols = 1;
        while k + cols < rows[n].0.len() && rows[n].0[k + cols] == Field::Left {
            cols += 1;
        }
        let mut down = 1;
        while n + down < rows.len() && k < rows[n + down].0.len() && rows[n + down].0[k] == Field::Up {
            down += 1;
        }
        (f.to_string(), cols, down)
    };
    // (rows, boxes or None)
    #[allow(clippy::type_complexity)]
    let mut out: Vec<(Vec<Vec<(String, usize, usize)>>, Option<Vec<Bx>>)> = vec![];
    for (n, (fields, bs)) in rows.iter().enumerate() {
        let tr: Vec<(String, usize, usize)> = fields.iter().enumerate().filter_map(|(k, f)| match f {
            Field::Text(t) => Some(td(n, k, t)),
            _ => None,
        }).collect();
        if bs.is_some() && region.is_some() && out.last().is_some_and(|o| o.1.is_some()) {
            let last = out.last_mut().unwrap();
            last.0.push(tr);
            last.1.as_mut().unwrap().extend(bs.as_ref().unwrap().iter().cloned());
        } else {
            out.push((vec![tr], if region.is_some() { bs.clone() } else { None }));
        }
    }
    Cells { groups: out.into_iter().map(|(trs, bs)| (bs.map(|b| region.unwrap()(&b)), trs)).collect(), heads: vec![] }
}

/// The sizes and the colours that say how box X is set (style_runs): [(size, colour)] of its words of more than one
/// letter or digit that are drawn, lie in no link, are no math and stand on the box's baseline, each in the size and
/// the colour most of its letters have. A note mark is set in a size of its own in any line, an OCR layer's sizes are
/// its engine's choice, a size for each line it read, a link's colour and its address's size are the link's own, and
/// math is set in sizes and faces of its own: a word in a math font (math_word), with a mathematical sign or letter in
/// it, a piece of math built in two dimensions (built_piece), or a script set on a word, off the baseline (»blk« under
/// »cost(𝜏«).
#[allow(clippy::type_complexity)]
pub fn styles_of(x: &Bx) -> Vec<(Option<f64>, Option<(i64, i64, i64)>)> {
    let math = |w: &crate::layout::Word| math_word(w) || built_piece(w)
        || w.text.chars().any(|c| unicode::category(c) == "Sm" || (0x1D400..=0x1D7FF).contains(&(c as u32)));
    let base = x.baseline();
    let mut out = vec![];
    for w in x.r().words.iter() {
        let w = w.r();
        let raw = w.raw.clone().unwrap();
        let raw = raw.r();
        if yes(raw.painted) && w.link.is_none() && w.text.chars().filter(|c| unicode::isalnum(*c)).count() > 1 && !math(&w)
            && (w.y - base).abs() <= NOISE * w.lh {
            let first = |k: &str| -> Value {
                raw.style.as_ref().and_then(|st| st.get(k)).filter(|c| !c.is_empty())
                    .and_then(|c| py::max_by_key(c.iter(), |(_, n)| **n).map(|(v, _)| v.clone())).unwrap_or(Value::None)
            };
            let size = match first("font-size") { Value::Float(f) => Some(f.0), Value::Int(i) => Some(i as f64), _ => None };
            let colour = match first("color") { Value::Colour((r, g, b)) => Some((r as i64, g as i64, b as i64)), _ => None };
            out.push((size, colour));
        }
    }
    out
}

/// The boxes of a paragraph in the runs of them set in one style, each a section of its own (write): a title in a size
/// of its own, set so close over its paragraph that the layout reads them as one block, is a section with its own style
/// in its mark - »Chikane og trusler« at 16 pt over »Kontakt os …« at 12 - and so is a heading set apart by its colour
/// alone, »HR (Human Resources) Compliance-Richtlinien und -Verfahren« in teal over its paragraph in black, both at 9.5
/// pt. Two boxes are set alike where they share a size and a colour, or where one of them has no word that says it
/// (styles_of). A size is shared where two of their words are set less than a point apart, the precision a box's style
/// has (Box.style): the Chinese line of a heading at 12.5 pt and its English line at 13 are one heading. A colour is
/// shared where the two are one within rounding, 5 of 255 in each channel, or are both grey - black, a rich black of 35
/// of 255 and a dark grey, whose channels are each one within rounding, are one ink on the page - and a colour the
/// paragraph's other lines have too is its text's own, a citation's blue, and a line all in it goes on in its sentence
/// (»Aubinet et al., 2005):« under »averaging period (T), which can be expressed«): a heading's colour is its own. A
/// line that runs to the paragraph's right edge, within its word gap, where two of its lines reach it, goes on in the
/// next line whatever the next is set in. A colour alone sets a line apart only where it follows a line that ends short
/// of that edge - a heading is a short line over its text: a sentence breaks where a line ends short, not where its
/// colour changes, and a line of a slide in red that ends a sentence begun in black over it goes on in it
/// (»兔、鼠、蛇、企鹅、鲨鱼、龟、蛙这些动物都有脊« over »柱、它们同属于 …«, the one word 脊柱 over the two lines). Boxes on one line stay together.
/// Only the writing is cut: the block is the layout's, and its place in a table, in the reading order and among the
/// page's parts stays what it is.
pub fn style_runs(boxes: &[Bx]) -> Vec<Vec<Bx>> {
    let styles: Vec<_> = boxes.iter().map(styles_of).collect();
    let sizes = |i: usize| -> Vec<f64> { styles[i].iter().filter_map(|s| s.0).collect() };
    let colours = |i: usize| -> Vec<(i64, i64, i64)> { styles[i].iter().filter_map(|s| s.1).collect() };
    let grey = |c: (i64, i64, i64)| c.0.max(c.1).max(c.2) - c.0.min(c.1).min(c.2) <= 5;
    let one = |c: (i64, i64, i64), d: (i64, i64, i64)| (c.0 - d.0).abs() <= 5 && (c.1 - d.1).abs() <= 5 && (c.2 - d.2).abs() <= 5 || grey(c) && grey(d);
    let own = |i: usize| !colours(i).iter().any(|&c| (0..boxes.len()).filter(|&k| k != i).any(|k| colours(k).iter().any(|&d| one(c, d))));
    let sized = |i: usize, j: usize| {
        let (a, b) = (sizes(i), sizes(j));
        a.is_empty() || b.is_empty() || a.iter().any(|x| b.iter().any(|y| (x - y).abs() < 1.0))
    };
    let coloured = |i: usize, j: usize| {
        let (a, b) = (colours(i), colours(j));
        a.is_empty() || b.is_empty() || a.iter().any(|&x| b.iter().any(|&y| one(x, y))) || !own(i) && !own(j)
    };
    let mut gaps: Vec<f64> = vec![];
    for b in boxes {
        let ws = py::sorted_by_key(b.r().words.clone(), |w| w.r().x);
        for p in ws.windows(2) {
            let (u, v) = (p[0].r(), p[1].r());
            if v.x > u.r {
                gaps.push(v.x - u.r);
            }
        }
    }
    let edge = (if boxes.is_empty() { 0.0 } else { py::max_of(boxes.iter().map(|b| b.rt())) }) - if gaps.is_empty() { 0.0 } else { py::median(gaps.iter().copied()) };
    // the edge is the paragraph's where two lines reach it
    let mut full: Vec<bool> = boxes.iter().map(|b| b.rt() >= edge).collect();
    let known = full.iter().filter(|&&f| f).count() >= 2;
    if !known {
        full = vec![false; boxes.len()];
    }
    // A section begins at box i: it is set in another size than the box before it, or in another colour where the
    // box before it ends short of the paragraph's edge.
    let cut = |i: usize| {
        if !sized(i - 1, i) {
            return true;
        }
        !coloured(i - 1, i) && known && !full[i - 1]
    };
    let mut runs: Vec<Vec<Bx>> = vec![];
    for (i, b) in boxes.iter().enumerate() {
        if let Some(last) = runs.last_mut() {
            if last.last().unwrap().line_id() == b.line_id() || full[i - 1] || !cut(i) {
                last.push(b.clone());
                continue;
            }
        }
        runs.push(vec![b.clone()]);
    }
    runs
}

/// The boxes of a run set in one style (style_runs) in the paragraphs they are set as: where the lines stand at one
/// left edge and a few stand indented from it, each indented line begins a paragraph - the first line of a paragraph
/// set in under the last line of the one before it, with no more air between them than between its own lines, as LaTeX
/// sets the paragraphs of a paper (»This reformulation is motivated by …« under »… the ease of learning might be
/// different.«) and a German report its own (»Wir wollen Vorbild sein …«). Each is a section of its own (write). A line
/// is set in where it begins more than WIDE times the run's word gap in from the edge, and at the edge where it begins
/// less than a word gap from it - the glyphs' own edges stand up to half a point apart. A paragraph's first line is set
/// in under a line its text did not wrap out of. In a justified paragraph, it is set in alone between lines at the
/// edge, under one that ends short of the right edge, and runs to it itself, as the paragraph's lines do. Set ragged
/// right, as Word and Typst set a paper in APA style with no air between its paragraphs, every line ends short of the
/// right edge, a paragraph's first line too, and the paragraph begins where the text before it ends: under a line that
/// could have held its first word - up to the first space, or its first glyph in a script written without spaces, which
/// may break after any glyph - and its own text wraps out of it into the line under it (»Think of each level as …«,
/// »Details about writing headings …«). A block quote set in as a whole begins one, the paragraph set in under it
/// another (»Quality instruction combines …« and »I also indicated …«); a short line set in, under which the text does
/// not wrap, is a label broken by hand, »數目 (4)« under »持牌互聯網服務供應商«. Lines set in together that the text wraps through
/// are the body of an item set in, a dash's (»les risques liés au transport, pour lesquels …« and the nine lines under
/// it, over a paragraph at the edge), a short line under a full one is the last line of a paragraph set to the right
/// (»لللاقة الذرية.«), a line under a footnote's first is its next, a short line set in over a line at the edge it
/// could have held the first word of is a formula set in the middle of its sentence or the end of an index entry
/// (»beslutninger 52 ff«). The first word is measured up to the first space: »(2« and its raised »nd« are one, and
/// »(2nd« did not fit on the line over it in a reference. A run with a line that stands neither, or of lines centred,
/// is one paragraph, and so is a run of formulas, of garbled or turned text, or of lines in more than one box.
///
/// Where the lines set in stand at one place and are the lines the text wraps into - each under a line that could not
/// hold its first word - and a line at the edge never is, the indent hangs: each line at the edge begins an entry of
/// its own, the lines set in under it its next - also under a line that could not have held its first word, »NEWMAN
/// VALENZUELA« under »… Fondo de Cultura Económica, 2003.« - as a list of references by author sets its entries
/// (»Knight JK, Raymond PA. 1990. …« under »… 275:1152–1160.«) and a report its notes (»2 Herrn Blume wurden …« under
/// »… jedoch maximal in Höhe des Jahresbonus«). It shows where an entry wraps into a line set in and a line at the edge
/// begins under one set in, and the indent is one: two lines set in or more, or one under the text after its entry's
/// label. A lone short line set in between lines at the edge is a paragraph's own - a formula set out, its accents, an
/// index (»˜ ˜ ˜« over »of y is given by«). Text wrapped into a line at the edge is a paragraph's: its first line set
/// in, under a paragraph whose last line runs full (»To address this limitation, we present Bao, …«); and so are lines
/// centred, a paragraph's first line set in (above), and a script written from the right, whose lines' left ends are
/// where they end.
pub fn paragraphs(boxes: &[Bx]) -> Vec<Vec<Bx>> {
    let whole = || vec![boxes.to_vec()];
    if boxes.len() < 3 || boxes.iter().any(|b| { let b = b.r(); b.turned != 0.0 || b.formula_box || b.garbled || b.built() }) {
        return whole();
    }
    if boxes.windows(2).any(|p| p[0].line_id() == p[1].line_id()) {
        return whole();
    }
    let Some(word_gap) = word_gap(boxes) else { return whole() };
    let left = py::min_of(boxes.iter().map(|b| b.x()));
    let at_edge = |b: &Bx| b.x() - left < word_gap;
    let set_in = |b: &Bx| b.x() - left > WIDE * word_gap;
    if !boxes.iter().all(|b| at_edge(b) || set_in(b)) {
        return whole();
    }
    let right = py::max_of(boxes.iter().map(|b| b.rt())) - word_gap;
    // a line the line before could not hold the first word of: the text wraps into it. The first word goes up to the
    // first space, where half a word gap or more stands between two words; where a paragraph begins (first_line), in a
    // script written without spaces a line may break after any glyph, and the first word is its first glyph - the
    // hanging indent of a law's articles, each article's own paragraphs set in further, is read as it was, its first
    // word up to the first space
    let first_word = |k: usize, glyph: bool| -> f64 {
        let ws = py::sorted_by_key(boxes[k].r().words.clone(), |w| w.r().x);
        let Some(w0) = ws.first().map(|w| w.r()) else { return 0.0 };
        if glyph && crate::layout::spaceless(&w0) {
            return (w0.r - w0.x) / w0.text.chars().count().max(1) as f64;
        }
        let mut end = w0.r;
        for w in &ws[1..] {
            if w.r().x - end >= word_gap / 2.0 {
                break;
            }
            end = py::max(end, w.r().r);
        }
        end - w0.x
    };
    // the edge is known to a word gap, as a line reaches it within one (right): the word fits where it ends short of
    // that - »sympatric« would have ended 0.7 points inside the edge after »… Resource partitioning and«, and TeX broke
    // before it in a list of references
    let wraps_at = |k: usize, edge: f64| boxes[k - 1].rt() + word_gap + first_word(k, true) > edge - word_gap;
    let wrapped = |k: usize| boxes[k - 1].rt() + word_gap + first_word(k, false) > right + word_gap;
    // lines set in together wrap at their own right edge, where two of them or more show it: a block quote set in on
    // both sides. Not a line the text wraps out of into a line at the edge: a paragraph's first line runs at the
    // paragraph's measure
    let n = boxes.len();
    let mut own: Vec<Option<f64>> = vec![None; n];
    let mut k = 0;
    while k < n {
        if !set_in(&boxes[k]) {
            k += 1;
            continue;
        }
        let mut e = k;
        while e + 1 < n && set_in(&boxes[e + 1]) {
            e += 1;
        }
        let showing: Vec<f64> = (k..=e).filter(|&j| !(j + 1 < n && at_edge(&boxes[j + 1]))).map(|j| boxes[j].rt()).collect();
        if showing.len() >= 2 {
            // a line among them that runs past that edge runs at the paragraph's measure: the first line of the
            // paragraph under a quote set in as far as its indent (»In addition to individual text strings, …« under
            // the quote's »… There was no significant interaction.«)
            let edge = py::max_of(showing.into_iter());
            for j in k..=e {
                own[j] = (boxes[j].rt() <= edge + word_gap).then_some(edge);
            }
        }
        k = e + 1;
    }
    let wrapped_in = |k: usize| match own[k] {
        Some(edge) if set_in(&boxes[k - 1]) => wraps_at(k, edge),
        _ => wraps_at(k, right + word_gap),
    };
    // a paragraph's first line set in: alone between lines at the edge, under one that ends short of the right edge,
    // and running to it itself, as the lines of a justified paragraph do, where most lines stand at the edge - the
    // lines set in of a list whose indent hangs are as many as its entries' first lines or more, and one of them may
    // run to the right edge under an entry's first line that ends short (»correlation analysis for the behavioral
    // sciences …« under »*Cohen, J., … Applied multiple regression/«); or under a line that could have held its first
    // word, its own text wrapping out of it into the line under it - under a line at the edge, but not under the text
    // after a marker the line over it begins with, its text set by hand (»got their businesses back up and« under »▲
    // The Hartford's New York staff«), or over a line at the edge, as the paragraph after a block quote begins. The
    // line before stands over it, reaching in over its beginning: a sign built on the line, read as a line of its own,
    // stands beside it (»√« before »2, from Eq.(52) it follows«) a line set in under the text after the label its entry
    // begins with (»Zeitraum …« under »Beginn« of »1 Beginn der Vorstandstätigkeit …«): the second word of the line at
    // the edge over it begins where it begins
    let under_label = |k: usize| {
        let mut xs: Vec<f64> = boxes[k - 1].r().words.iter().map(|w| w.r().x).collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        set_in(&boxes[k]) && at_edge(&boxes[k - 1]) && xs.len() >= 2 && (xs[1] - boxes[k].x()).abs() < word_gap
    };
    // under the text after a marker - a label with no letter, »▲«, »•«, »1« - the line over it begins with
    let marked = |k: usize| {
        under_label(k)
            && py::min_by_key(boxes[k - 1].r().words.iter(), |w| w.r().x).is_some_and(|w| !w.r().text.chars().any(unicode::isalpha))
    };
    // a script written from the right ends its lines at their left ends, and a line's indent is on the right: no line
    // of it is set in on the left by its paragraph (»معدة للبيع …« under »يُعزى الارتفاع …«)
    let rtl = boxes.iter().any(|b| b.r().words.iter().any(|w| w.r().text.chars().any(|c| unicode::isalpha(c) && crate::frame::RTL.contains(&unicode::bidirectional(c)))));
    let mostly_at_edge = boxes.iter().filter(|b| set_in(b)).count() < boxes.iter().filter(|b| at_edge(b)).count();
    // the lines set in under a line at the edge are most of them lines the text wraps into: the indent hangs, as a list
    // of references sets its entries, also where the hanging indent is not read as one (hanging, below) - TeX breaks a
    // line of an entry before a word that would have fit (»from fragmented speciation …« under »Retchless, A.C., …
    // arising«), and that line is no paragraph's first
    let starts: Vec<usize> = (1..n).filter(|&k| set_in(&boxes[k]) && at_edge(&boxes[k - 1])).collect();
    let hangs = starts.iter().filter(|&&k| wrapped_in(k)).count() > starts.iter().filter(|&&k| !wrapped_in(k)).count();
    let first_line = |k: usize| {
        let b = &boxes[k];
        let last = k + 1 == n;
        k > 0 && set_in(b)
            && (mostly_at_edge && b.rt() >= right && at_edge(&boxes[k - 1]) && boxes[k - 1].rt() < right && (last || at_edge(&boxes[k + 1]))
                || !rtl && !hangs && !last && !wrapped_in(k) && wrapped_in(k + 1) && boxes[k - 1].rt() > b.x() + word_gap
                    && (at_edge(&boxes[k - 1]) && !marked(k) || at_edge(&boxes[k + 1])))
    };
    // a hanging indent: each entry's first line at the edge, the lines it wraps into set in under it, at one place
    let ins: Vec<f64> = boxes.iter().filter(|b| set_in(b)).map(|b| b.x()).collect();
    let mids: Vec<f64> = boxes.iter().map(|b| (b.x() + b.rt()) / 2.0).collect();
    let centred = py::max_of(mids.iter().copied()) - py::min_of(mids.iter().copied()) < word_gap;
    let hanging = !rtl && !centred
        && !ins.is_empty() && py::max_of(ins.iter().copied()) - py::min_of(ins.iter().copied()) < word_gap
        && (ins.len() >= 2 || (1..boxes.len()).any(under_label))
        && (1..boxes.len()).all(|k| if set_in(&boxes[k]) { wrapped(k) } else { set_in(&boxes[k - 1]) || !wrapped(k) })
        && (1..boxes.len()).any(|k| at_edge(&boxes[k]) && set_in(&boxes[k - 1]) && !wrapped(k))
        && (1..boxes.len()).any(|k| set_in(&boxes[k]) && at_edge(&boxes[k - 1]))
        && !(1..boxes.len()).any(first_line);
    if hanging {
        let mut out: Vec<Vec<Bx>> = vec![vec![boxes[0].clone()]];
        for k in 1..boxes.len() {
            if at_edge(&boxes[k]) {
                out.push(vec![boxes[k].clone()]);
            } else {
                out.last_mut().unwrap().push(boxes[k].clone());
            }
        }
        return out;
    }
    if !boxes[1..].iter().any(set_in) || centred {
        return whole();
    }
    let mut out: Vec<Vec<Bx>> = vec![vec![boxes[0].clone()]];
    for k in 1..boxes.len() {
        if first_line(k) {
            out.push(vec![boxes[k].clone()]);
        } else {
            out.last_mut().unwrap().push(boxes[k].clone());
        }
    }
    out
}

/// Splits a paragraph before a line in bold that begins with a section number one level below the last numbered line in bold above it:
/// "I. SPECIAL CONDITIONS" and "I.1. ORDER OF PRIORITY" are two headings. A line that is a word and a number alone, "PART I"
/// below "CHAPTER IV" and "The Executive", begins the next heading too.
fn numbers_apart(pars: Vec<Vec<Bx>>) -> Vec<Vec<Bx>> {
    let number = |b: &Bx| -> Option<Vec<String>> {
        let r = b.r();
        (r.words.len() > 1 && in_bold(&r.words)).then(|| crate::tables::section_number(&r.words[0].r().text)).flatten()
    };
    let part = |b: &Bx| -> bool {
        let r = b.r();
        let [word, n] = &r.words[..] else { return false };
        let (word, n) = (word.r().text.clone(), n.r().text.clone());
        n.chars().all(|c| "IVX".contains(c) || c.is_ascii_digit()) && n.len() <= 4 && n.chars().filter(char::is_ascii_digit).count() < 2
            && crate::levels::word_and_number(&format!("{word} {n}")) && in_bold(&r.words)
    };
    pars.into_iter().flat_map(|par| {
        let mut out: Vec<Vec<Bx>> = vec![];
        let mut above: Option<Vec<String>> = None;
        let mut over = false;
        for b in par {
            let ns = number(&b);
            let begins = over && part(&b);
            over = in_bold(&b.r().words);
            let below = above.as_ref().zip(ns.as_ref()).is_some_and(|(a, n)| n.len() == a.len() + 1 && n[..a.len()] == a[..]);
            match out.last_mut() {
                Some(l) if !below && !begins => l.push(b),
                _ => out.push(vec![b]),
            }
            above = ns.or(above);
        }
        out
    }).collect()
}

/// A paragraph's lines stand under each other at its line spacing, and a line that stands further under the line over
/// it - more than AIRED times the spacing the run's lines stand at, the distance most of them stand near - begins a
/// paragraph of its own: the air of a blank half line between two paragraphs that blocks_of glues into one block, under
/// HALFWAY times the page's line spacing (»Term loans bear interest …« under »Drawdowns under the term loans …«).
/// Measured baseline to baseline (line_distance), as blocks_of measures, not on the air between the lines, which small
/// swings double - in the larger of the two lines' heights: a line in a smaller size stands as far under a line of the
/// text as the text's own lines stand, and in its own height it stood far (the notes in small red type at the end of
/// the references, »not abstracted in DAI …«) - and on the block's lines in all its styles: a line in italics in the
/// middle of a paragraph is a run of its own (style_runs), and the lines of the run over and under it stand two lines
/// apart (»Committee of Sponsoring Organizations of the Treadway Commission«) - and the lines of a web address that a
/// link on the line over them writes stand between the lines of the text (»science/wp/2017/12/04/…« and »predictions/«
/// under »… https://www.washingtonpost.com/news/speaking-of«). The spacing is the one the block's lines of the line's
/// size stand at, and a line begins a paragraph only under a line of its size: a block that holds a title set large and
/// tight over a paragraph set in a smaller size and wider had the title's spacing, and the paragraph fell apart line by
/// line (»From new flavors to new packaging, …« under »new ideas that make it better«); a quote's large quotation mark,
/// a caption's larger lead and a name over its role set smaller stand in their lines' paragraph. Nor does a line begin
/// one that stands apart for a script raised in it, or under a line with a script lowered in it. The paragraphs (pars)
/// of a run of the block (boxes) are split where such a line stands in one; a block of turned, formula, garbled or
/// built lines, of boxes beside each other on a line, of a line not under the one before it, or of fewer than three
/// lines, is not.
fn apart_by_air(pars: Vec<Vec<Bx>>, boxes: &[Bx]) -> Vec<Vec<Bx>> {
    if boxes.len() < 3
        || boxes.iter().any(|b| { let b = b.r(); b.turned != 0.0 || b.formula_box || b.garbled || b.built() })
        || boxes.windows(2).any(|p| p[0].line_id() == p[1].line_id())
    {
        return pars;
    }
    let d: Vec<f64> = boxes.windows(2).map(|p| {
        let (a, b) = (p[0].r().lh(), p[1].r().lh());
        crate::blocks::line_distance(&p[0], &p[1]) * py::min(a, b) / py::max(a, b)
    }).collect();
    if d.iter().any(|&x| x <= 0.0) {
        return pars;
    }
    // the lines' heights, and two of about one size
    let lh: Vec<f64> = boxes.iter().map(|b| b.r().lh()).collect();
    let alike = |a: f64, b: f64| py::min(a, b) >= SAME_SIZE * py::max(a, b);
    // the spacing the block's lines in the font and size of line k stand at - a listing drawn in signs in another font
    // in the same block stands at its own (»You can print various kinds of printout …« over a drawing of boxes set line
    // under line): the distance most of their distances stand near (NEAR), the smallest at a tie - with every distance
    // a value of its own, the most common one was any line's (»stationary states, … a†1a1 …« in »Figure 2 shows a
    // schematic diagram …«); and not their median, which is the first lines' where a paragraph's first line stands a
    // little nearer the line over it than its other lines stand to each other, and many paragraphs begin (2.03 against
    // 2.37 em) - and how many distances show it. Where no two show one spacing, a line begins a paragraph only under
    // air wider by LONE: of a paragraph of two lines and a line of the next, set at 2.37 and 2.05 em, either can be the
    // spacing (»See here for explanations, examples, …« over »example, apaquarto can …«), and the air between two
    // paragraphs of a note stands at 2.25 against their 1.62 (»Term loans bear interest …« under »Drawdowns under the
    // term loans …«) The air between paragraphs is rarer than their lines' spacing where paragraphs have more lines
    // than two: where as many distances stand near the wider as near the narrower, the wider is air only by LONE too -
    // paragraphs of two lines with air between them, 1.79 against 1.26 em, three each (»Under the terms of the Plan, …«
    // under »The Santos Executive Share Plan was approved …«), and paragraphs whose first line stands a little nearer
    // the paragraph over it, 2.03 against 2.36 em, three each. the font most of a line's letters are set in
    let font: Vec<String> = boxes.iter().map(|b| {
        let mut n: IndexMap<String, usize> = IndexMap::default();
        for w in &b.r().words {
            *n.entry(w.r().font.clone()).or_default() += w.r().text.chars().count();
        }
        py::max_by_key(n.into_iter(), |(_, c)| *c).map(|(f, _)| f).unwrap_or_default()
    }).collect();
    // a line with a script raised in it stands further under the line over it, and one with a script lowered in it
    // further over the line under it: the room the script takes (»<Legal status/title> 4 , …« with its raised note
    // numbers under »… led and represented by …«)
    let written: Vec<String> = boxes.iter().map(|b| b.r().written()).collect();
    // and so does a smaller sign set above (below) the line's baseline where nothing marks it a script: »[n]« over »C
    // m,α« (»a set of numerically determined functions C m,α [n] (z).« under »k space to evaluate …«)
    let set_off = |k: usize, up: bool| -> bool {
        let b = boxes[k].r();
        let (base, h) = (b.baseline(), b.lh());
        b.words.iter().any(|w| {
            let w = w.r();
            w.lh < SAME_SIZE * h && if up { w.y > base + SET_OFF * h } else { w.y < base - SET_OFF * h }
        })
    };
    // a line with a script, or a sign set off its baseline, in it
    let scripted = |k: usize| written[k].contains("<sup>") || written[k].contains("<sub>") || set_off(k, true) || set_off(k, false);
    let spacing_at = |k: usize| -> Option<(f64, usize, usize)> {
        let js: Vec<usize> = (1..boxes.len())
            .filter(|&j| font[j - 1] == font[k] && font[j] == font[k] && alike(lh[j - 1], lh[k]) && alike(lh[j], lh[k]))
            .collect();
        let ds: Vec<f64> = js.iter().map(|&j| d[j - 1]).collect();
        let near = |a: f64, b: f64| (a - b).abs() <= NEAR * py::max(a, b);
        let count = |c: f64| ds.iter().filter(|&&x| near(x, c)).count();
        // the air of a blank line between paragraphs stands at twice their lines' spacing, and is the most common
        // distance where most paragraphs are of one line: two lines at least that stand at half of it show the spacing
        // (»Stk. 2. Samtidig ophæves …« over »1971 med senere ændringer.«, 12.9 against the 26 between the sections and
        // their parts)
        let half = |c: f64| py::min_by_key(ds.iter().copied().filter(|&h| near(2.0 * h, c) && count(h) >= 2), |&h| h);
        // and where the air between them is a paragraph's spacing after it, less than a blank line, one pair of lines
        // that stands at single spacing - their own height apart, up to SINGLE times it - and nearer than the most
        // common distance by LONE shows the spacing: the lines of the one paragraph that runs over two lines stand 1.07
        // times their height apart, the six paragraphs of one line around it 1.66. Two lines an OCR layer sets 0.22
        // times their height apart are no paragraph's lines, and a paragraph set double whose first line stands nearer
        // the paragraph over it, 1.71 against 2.35, has no line spacing of 1.71. Nor does a pair of lines with a script
        // or a sign set off the baseline in one of them: it moves the line's baseline, and the lines of a paragraph in
        // a paper set at one and a half stood 1.25 apart over »… plus a constant, H = a†a + E.«, whose baseline is the
        // raised »†«
        let narrow = |c: f64| {
            py::min_by_key(js.iter().copied().filter(|&j| {
                let h = d[j - 1];
                (1.0 - NEAR..=SINGLE).contains(&h) && c > LONE * h && !scripted(j - 1) && !scripted(j)
            }).map(|j| d[j - 1]), |&h| h)
        };
        py::max_by_key(ds.iter().copied(), |&c| (count(c), -c)).map(|c| half(c).or_else(|| narrow(c)).unwrap_or(c)).map(|c| (c, count(c), count(d[k - 1])))
    };
    // a line that stands further from the line under it by as much as it stands nearer the line over it - half of that
    // at least - is a line of the paragraph whose baseline is moved, by a sign raised or lowered in it, and the air
    // under it is none (»stationary states, … a†1a1 …«); the line under it moved down as well
    let moved = |k: usize, spacing: f64| -> bool {
        let excess = d[k - 1] - spacing;
        (k >= 2 && d[k - 2] < spacing - excess / 2.0) || (k + 1 < boxes.len() && d[k] < spacing - excess / 2.0)
    };
    let after_air: crate::maps::HashSet<u64> = (1..boxes.len())
        .filter(|&k| !written[k].contains("<sup>") && !written[k - 1].contains("<sub>") && !set_off(k, true) && !set_off(k - 1, false))
        .filter(|&k| alike(lh[k - 1], lh[k]) && spacing_at(k).is_some_and(|(spacing, shown, air)| {
            d[k - 1] > if shown >= 2 && air < shown { AIRED } else { LONE } * spacing && !moved(k, spacing)
        }))
        .map(|k| boxes[k].id()).collect();
    if after_air.is_empty() {
        return pars;
    }
    let mut out: Vec<Vec<Bx>> = vec![];
    for par in pars {
        let mut cur: Vec<Bx> = vec![];
        for b in par {
            if !cur.is_empty() && after_air.contains(&b.id()) {
                out.push(std::mem::take(&mut cur));
            }
            cur.push(b);
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

/// How far along its line, in points, a box's direction is followed onto the page set straight (Sect.across): far
/// enough that a quarter turn is told from none on the grid of thousandths.
const ALONG: f64 = 20.0;
/// x the line spacing a run's lines stand at: a line further under the line over it begins a paragraph (apart_by_air).
/// A paragraph's lines stand at one spacing to within a few hundredths; the air between two paragraphs is a fifth of
/// the spacing more at least (»Acquisitions in Ontario represented …« 1.21 times the spacing under »… exposure to
/// higher growth markets.«)
const AIRED: f64 = 1.15;
/// two lines are of one size where the smaller height is this much of the larger at least (apart_by_air)
const SAME_SIZE: f64 = 0.9;
/// two distances between lines are the same spacing where they differ by this much of the larger at most (apart_by_air)
const NEAR: f64 = 0.1;
/// a smaller sign is set above or below its line's baseline by this much of the line's height at least (apart_by_air)
const SET_OFF: f64 = 0.15;
/// x the smaller distance between a block's lines, where no two distances show one spacing or the air is no rarer
/// than the spacing: a line further under the line over it begins a paragraph (apart_by_air)
pub const LONE: f64 = 1.3;
/// the lines of a paragraph set at single spacing stand this many times their height apart at most (apart_by_air): the
/// lines of the paragraphs of manuals, financial reports and Word documents stand 1.07 to 1.44 times it apart, the
/// lines of a paper set at one and a half 1.74
const SINGLE: f64 = 1.5;

/// The word gap of the boxes' lines: the median air between two words beside each other on a line. None where no
/// line has two words.
fn word_gap(boxes: &[Bx]) -> Option<f64> {
    let mut gaps: Vec<f64> = vec![];
    for b in boxes {
        let ws = py::sorted_by_key(b.r().words.clone(), |w| w.r().x);
        for p in ws.windows(2) {
            let (u, v) = (p[0].r(), p[1].r());
            if v.x > u.r {
                gaps.push(v.x - u.r);
            }
        }
    }
    if gaps.is_empty() { None } else { Some(py::median(gaps.iter().copied())) }
}

/// The size and the weight most of the boxes' letters are set in (glyph_styles, as font_of counts them): bold where
/// it is 600 and up. None where no letter is drawn.
fn look_of(boxes: &[Bx]) -> Option<(f64, bool)> {
    let mut count: IndexMap<(i64, bool), i64> = IndexMap::default();
    for b in boxes {
        for w in b.r().words.iter() {
            let raw = w.r().raw.clone().unwrap();
            for ((_, size, looks, _), n) in raw.r().styles.clone().unwrap_or_default() {
                *count.entry(((size.map_or(0.0, |s| s.0) * 100.0).round() as i64, looks & BOLD != 0)).or_default() += n;
            }
        }
    }
    py::max_by_key(count.iter(), |(_, n)| **n).map(|((size, bold), _)| (*size as f64 / 100.0, *bold))
}

/// Whether at least nine in ten of the words' letters and digits are written in bold.
pub fn in_bold(words: &[Wd]) -> bool {
    let (mut bold, mut all) = (0, 0);
    for w in words {
        let raw = w.r().raw.clone().unwrap();
        for ((_, _, looks, _), n) in raw.r().styles.clone().unwrap_or_default() {
            all += n;
            bold += if looks & BOLD != 0 { n } else { 0 };
        }
    }
    all > 0 && 10 * bold >= 9 * all
}

/// The name as CSS takes it: a plain word, `-?[A-Za-z_][\w-]*` (Python's \w).
fn plain_name(name: &str) -> bool {
    let mut cs = name.chars().peekable();
    if cs.peek() == Some(&'-') {
        cs.next();
    }
    match cs.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    cs.all(|c| unicode::isalnum(c) || c == '_' || c == '-')
}

/// The style most of the letters and digits of the boxes are set in (glyph_styles), as CSS's font property - its looks,
/// its size in points and its face, quoted where the name is no plain word - and its colour where the file gives one
/// other than black, CSS's own: »font:bold 14pt Arial-BoldMT; color:#1f4e79«, and the colour of the ground more of the
/// letters in that style stand on than any other (word_fills) where it is a fill other than the paper: »font:9pt Arial;
/// background:#dbe5f1« for a box of facts on a tinted panel. Not the ground most letters stand on: in a table of dark
/// rows under a head of white letters on green, no letter is dark on green. A ground of no one colour - a shading, an
/// image, a fill seen through, an edge - is a ground like the others, and where it or a tie is the most, the style says
/// nothing of its ground: »Operating«, »Investing« and »Financing« on red, dark and light grey. The style of a section,
/// said by its class (write, document), as a class says it of the elements it is given to: a heading set apart from the
/// paragraphs by its size or weight says so itself, and nothing is read into it. None where no letter is drawn (an OCR
/// layer's, a drawn bullet). A name that is no plain word is quoted, its < escaped, so no name ends the style.
pub fn font_of(boxes: &[Bx]) -> Option<String> {
    type Key = (String, Option<crate::records::F>, i64, Option<(u32, u32, u32)>);
    let mut count: IndexMap<Key, i64> = IndexMap::default();
    // style -> ground -> letters
    let mut grounds: HashMap<Key, IndexMap<Value, f64>> = HashMap::default();
    for b in boxes {
        for w in b.r().words.iter() {
            let raw = w.r().raw.clone().unwrap();
            let raw = raw.r();
            let styles = raw.styles.clone().unwrap_or_default();
            for (k, n) in &styles {
                *count.entry(k.clone()).or_default() += n;
            }
            let ground: IndexMap<Value, i64> = raw.style.as_ref().and_then(|st| st.get("background-color")).cloned().unwrap_or_default();
            let n: i64 = ground.values().sum();
            for (key, k) in &styles {
                for (g, m) in &ground {
                    if *m != 0 {
                        *grounds.entry(key.clone()).or_default().entry(g.clone()).or_insert(0.0) += (k * m) as f64 / n as f64;
                    }
                }
            }
        }
    }
    let (key, _) = py::max_by_key(count.iter(), |(_, n)| **n)?;
    let (name, size, looks, colour) = key.clone();
    let ground = grounds.get(key).cloned().unwrap_or_default();
    // a name that is no plain word is a CSS string: its quote, backslash and `<` escaped, and a line break or
    // another control character, which would end the string and let what follows it be read as CSS of its own
    let quoted = |name: &str| -> String {
        name.chars().map(|c| match c {
            '\\' => "\\\\".to_string(),
            '"' => "\\\"".to_string(),
            '<' => "\\3c ".to_string(),
            c if (c as u32) < 0x20 || c == '\u{7f}' => format!("\\{:x} ", c as u32),
            c => c.to_string(),
        }).collect()
    };
    let name = if plain_name(&name) { name } else { format!("\"{}\"", quoted(&name)) };
    let mut font: Vec<&str> = vec![];
    if looks & ITALIC != 0 {
        font.push("italic");
    }
    if looks & BOLD != 0 {
        font.push("bold");
    }
    let css = match size.filter(|s| s.0 != 0.0) {
        Some(s) => {
            let mut v: Vec<String> = font.iter().map(|f| f.to_string()).collect();
            v.push(format!("{}pt", py::fmt_g(s.0)));
            v.push(name.clone());
            format!("font:{}", v.join(" "))
        }
        None => {
            let mut t = format!("font-family:{name}");
            for (k, v) in [("style", "italic"), ("weight", "bold")] {
                if font.contains(&v) {
                    t += &format!("; font-{k}:{v}");
                }
            }
            t
        }
    };
    // ground.most_common(2): by count, ties in the order they came
    let mut top: Vec<(Value, f64)> = ground.into_iter().collect();
    top.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let back = if !top.is_empty() && (top.len() == 1 || top[0].1 > top[1].1) { Some(top[0].0.clone()) } else { None };
    let mut out = css;
    if let Some((r, g, b)) = colour.filter(|c| c.0 != 0 || c.1 != 0 || c.2 != 0) {
        out += &format!("; color:#{r:02x}{g:02x}{b:02x}");
    }
    if let Some(Value::Colour((r, g, b))) = back {
        out += &format!("; background:#{r:02x}{g:02x}{b:02x}");
    }
    Some(out)
}

/// The word begins a list item where it stands alone before the item's text (list_of): a bullet (is_bullet: a glyph
/// without letters and digits, a drawn one, a number in brackets or with a full stop or parenthesis) or a letter or a
/// Roman number set as one - »a)«, »(iv)«, »B.«.
pub fn list_marker(w: &Wd) -> bool {
    let w = w.r();
    yes(w.raw.as_ref().unwrap().r().drawn) || is_bullet(&w) || LIST_MARK.is_match(&w.text)
}

/// The kind of a list's marker (list_marker): a sign - one glyph, »•«, »➓« among the dingbats, a glyph without letters
/// and digits, a drawn one - a number, or a letter. A list's items begin with one kind: a running number after bullets
/// begins no item of theirs - the headings »4. DET, DU KAN TAGE MED« under the red squares of the list before it and
/// »2. MÅLSÆTNINGER OG FORVENTNINGER« under the bullets of 1.3 - and a number alone is no list (list_of). Rows that
/// were one list's items but for their kinds are text where no list is left: »2. Hvad skal jeg kigge efter …« over »a.
/// Hvis der er tale om …« are a heading and a paragraph, not a table of their markers.
pub fn marker_kind(w: &Wd) -> u8 {
    let w = w.r();
    if yes(w.raw.as_ref().unwrap().r().drawn) || py::len(&w.text) == 1 || !w.text.chars().any(unicode::isalnum) {
        0
    } else if w.text.chars().any(unicode::isdigit) {
        1
    } else {
        2
    }
}

/// A list item (list_of): its marker word, its marker as written, its lines.
pub type ListItem = (Wd, String, Vec<String>);

/// A piece of a part read as a list (list_of): its rows, by their places in the part, and the items of the list
/// they are, or None where they are text of their own.
pub type ListPiece = (std::ops::Range<usize>, Option<Vec<ListItem>>);

/// The row is one text in its first column, with nothing in the columns after it (empty, or covered by its span), and
/// the text is no marker standing alone (list_marker): a row without columns (list_of).
fn one_text(r: &Rw, f: &[Field]) -> bool {
    if f.len() < 2 || !f[0].truthy() || !f[1..].iter().all(|x| *x == Field::Left || matches!(x, Field::Text(t) if t.is_empty())) {
        return false;
    }
    let cells = r.r().cells.clone();
    let ws: Vec<Wd> = cells.first().map(|c| c.r().boxes.iter().flat_map(|b| b.r().words.clone()).collect()).unwrap_or_default();
    !(ws.len() == 1 && list_marker(&ws[0]))
}

/// The rows - [(row, fields)], a row its cells left to right (Row) and its fields as written (table_rows) - as lists'
/// items, [(marker word, marker as written, [lines])], and the text between them, where the part is a list. Lists are
/// tabular: the left column holds the bullet or the running number (list_marker) alone, in every row that begins an
/// item; the next column holds the item's text, in every row, and nothing stands after it.
///
/// A row with nothing in the marker's column, or the marker's own rowspan, goes on with the item above where its text
/// begins at the edge the item's text begins at, or in from it, out of it by less than a word gap - the right edge
/// where the marker stands right of its text - and does not stand out of the list's own text, the size and weight most
/// of its letters are set in (look_of), as a heading does: larger, or in bold where the text is not. An item's lines
/// hang at its text's edge, and the lines set in under them are its own (»o Policy 1410, Procedure 1: …« under »1.
/// Policy 1410: Notice of Meeting«), under an item that begins with its title in bold too (»Cash Benefit Policies …«
/// under »17. History of Rate Adjustments«), and a line set smaller goes on in its item (»ตามความใน ประมวลรัษฎากร …« in
/// item (62)).
///
/// Any other row with nothing in the marker's column is text of its own, a section, and the items after it another
/// list: a heading set apart over the items under it (»WHAT THE STUDY ADDS« in bold capitals between two lists of
/// bullets, »Graviditetsgener«), and the rows over the first marker: a heading over the list, or the end of the item
/// the page or the column before ended on (»978-3-642-23702-7 26. URL …« over »[33] D. Beyer, …«). A row with a formula
/// is a region, and the part a table. None where the part is no list.
///
/// The rows with columns decide whether the part is a list. A row of one text in the marker's column that is no marker,
/// with nothing in the columns after it (one_text), has no columns, and is text of its own in its place: a line the
/// part took in as its title row, as a table has one - a lead-in set out of the items' column and over the marker's
/// (»The objectives of the Audit and Risk Management Committee is to assist the Board in:« over its bullets), a heading
/// over the markers (»Airport Diagram Features:« over »1. | Runways«) - or a heading between two runs of items. Where
/// the part is a table, such a row stays its row.
///
/// A column after the item's text that holds one cell only, and that another item's text spans, is no column: its cell
/// goes on its item's line. »Procentfordel«, the name of a tab in a yellow fill, stands after »Du skal nu ind på den
/// fane der hedder«, in a column of its own under the two lines of the item over it. A column of values, one in each of
/// several rows, is a table's: the rates of depreciation after each class of assets, where one row's cells stand as one
/// (»Vessels 4% diminishing value 8% diminishing value«).
pub fn list_of(rows: &[(Rw, Vec<Field>)], cut: bool) -> Option<Vec<ListPiece>> {
    let mut pieces: Vec<ListPiece> = vec![];
    // the edge the item's text begins at, and how far a line may stand out of it: its word gap
    let mut edge: Option<(f64, f64)> = None;
    let mut rtl = false;
    // items of more than one kind of marker follow each other (marker_kind)
    let mut kinds = false;
    let text_boxes: Vec<Bx> = rows.iter().flat_map(|(r, _)| r.r().cells.iter().flat_map(|c| c.r().boxes.clone()).collect::<Vec<_>>()).collect();
    // where its lines have no word gap - a script set in squares, without spaces - the gap it sets where it takes in a
    // word of another script: a quarter of its square, the words' height (»商品流通需要经历多环节的商品« under »商品流通效率大幅提升：传统的«)
    let heights: Vec<f64> = text_boxes.iter().flat_map(|b| b.r().words.iter().map(|w| w.r().lh).collect::<Vec<f64>>()).filter(|h| *h > 0.0).collect();
    let gap = word_gap(&text_boxes).or_else(|| (!heights.is_empty()).then(|| crate::layout::SQUARE_GAP * py::median(heights.iter().copied())));
    // the size and weight the list's text is set in
    let look = look_of(&text_boxes);
    for (k, (r, f)) in rows.iter().enumerate() {
        if one_text(r, f) {
            pieces.push((k..k + 1, None));
            continue;
        }
        let text1 = match f.get(1) { Some(Field::Text(t)) if !t.is_empty() => t.clone(), _ => return None };
        if f.len() < 2 || f[2..].iter().any(|x| *x == Field::Up) {
            return None;
        }
        // what stands after the item's text, in the columns another item's text spans, goes on its line
        let mut text1 = text1;
        for (j, x) in f.iter().enumerate().skip(2) {
            if !x.truthy() {
                continue;
            }
            let spanned = rows.iter().any(|(_, g)| matches!(g.get(1), Some(Field::Text(t)) if !t.is_empty())
                && (2..=j).all(|m| g.get(m) == Some(&Field::Left)))
                && rows.iter().filter(|(_, g)| g.get(j).is_some_and(|x| x.truthy())).count() == 1;
            match x {
                Field::Text(t) if spanned => text1 = format!("{text1}\t{t}"),
                _ => return None,
            }
        }
        let lines = || text1.split("<br>").map(|s| s.to_string()).collect::<Vec<String>>();
        let listed = matches!(pieces.last(), Some((_, Some(_))));
        match &f[0] {
            Field::Text(t0) if !t0.is_empty() => {
                let cells = r.r().cells.clone();
                let c = &cells[0];
                let ws: Vec<Wd> = c.r().boxes.iter().flat_map(|b| b.r().words.clone()).collect();
                if cells.len() < 2 || ws.len() != 1 || !list_marker(&ws[0]) || cell_text(c) != *t0 {
                    return None;
                }
                rtl = c.x() > cells[1].x();
                let text: Vec<&Blk> = cells[1..].iter().collect();
                edge = Some(if rtl { py::max_of(text.iter().map(|c| c.rt())) } else { py::min_of(text.iter().map(|c| c.x())) }).zip(gap);
                let item = (ws[0].clone(), t0.clone(), lines());
                match pieces.last_mut() {
                    Some((range, Some(items))) if marker_kind(&items[0].0) == marker_kind(&item.0) => {
                        items.push(item);
                        range.end = k + 1;
                    }
                    Some((_, Some(_))) => {
                        kinds = true;
                        pieces.push((k..k + 1, Some(vec![item])));
                    }
                    _ => pieces.push((k..k + 1, Some(vec![item]))),
                }
            }
            Field::Text(_) | Field::Up if listed => {
                let cells = r.r().cells.clone();
                let at = if rtl { py::max_of(cells.iter().map(|c| c.rt())) } else { py::min_of(cells.iter().map(|c| c.x())) };
                let hangs = edge.is_some_and(|(e, g)| if rtl { at < e + g } else { at > e - g });
                let alike = match (look, look_of(&cells.iter().flat_map(|c| c.r().boxes.clone()).collect::<Vec<Bx>>())) {
                    (Some((s, b)), Some((t, c))) => t - s < 1.0 && (b || !c),
                    _ => true,
                };
                let hangs = hangs && alike;
                if hangs || f[0] == Field::Up {
                    let (range, items) = pieces.last_mut().unwrap();
                    items.as_mut().unwrap().last_mut().unwrap().2.extend(lines());
                    range.end = k + 1;
                } else {
                    pieces.push((k..k + 1, None));
                }
            }
            Field::Text(_) => pieces.push((k..k + 1, None)),
            _ => return None,
        }
    }
    // an item alone is a list where one bullet glyph begins it: a number alone before a line's text is no running
    // number - »2017)«, the end of a citation the line is cut after, »5.« before a heading - nor are two glyphs a
    // bullet, »□□« before a byline; its rows are text. It is one where its table is a part of a list an image stands
    // across (cut, read::split_at_images): the number goes on from the items over the image, »4. ekstra opgave« under
    // the sheet after item 3 - text as the rows of items of more than one kind are where no list is left (kinds), not a
    // table: »./.«, the mark in the margin that says a letter has an enclosure, beside its first paragraph under »Kære
    // borgmester« stood as a table of two rows
    let mut alone = false;
    for piece in pieces.iter_mut() {
        if let Some(items) = piece.1.as_ref().filter(|items| items.len() == 1 && !cut) {
            let w = items[0].0.r();
            if !(yes(w.raw.as_ref().unwrap().r().drawn) || py::len(&w.text) == 1 && is_bullet(&w)) {
                drop(w);
                piece.1 = None;
                alone = true;
            }
        }
    }
    if !kinds && !alone && !pieces.iter().any(|(_, items)| items.is_some()) {
        return None;
    }
    // text is a section of its own, row by row: rows the part reads apart are not glued
    Some(pieces.into_iter().flat_map(|(range, items)| match items {
        Some(items) => vec![(range, Some(items))],
        None => range.map(|k| (k..k + 1, None)).collect(),
    }).collect())
}

/// `int(s)` of a running number's digits, which may be any script's.
fn int_of(s: &str) -> i64 {
    s.chars().fold(0i64, |n, c| n * 10 + unicode::decimal(c).unwrap_or(0) as i64)
}

/// A list's items (list_of) as the list that is written (Items). Where a running number with a full stop begins every
/// item (ORDERED) and links nowhere, it is <ol>, its numbers as the page has them: the first as its start where it is
/// not 1, and one that is not the one before plus one as its item's value. Otherwise it is <ul>, and an item a bullet
/// begins is its text alone where every item of the list a bullet begins begins with the same bullet, one that only
/// says an item begins (PLAIN_BULLETS, a drawn one) and links nowhere its text does not; any other item has its marker
/// as written before its text: »§ 16. Der ydes«, »(a) text«, »+ Fordele«, »12) text«, and the two kinds of mandate, »○«
/// and »⊙« in a symbol font, in one list. The item's lines keep the PDF's line breaks.
pub fn list_items(items: &[ListItem]) -> Items {
    let ordered = |w: &Wd, mark: &str| ORDERED.is_match(&w.r().text) && unlinked(mark) == mark;
    // the bullet says no more than <ul>'s own: no link the item's text does not have
    let said = |w: &Wd, lines: &[String]| {
        let link = w.r().raw.as_ref().unwrap().r().link.clone();
        match link {
            None => true,
            Some(l) if l.is_empty() => true,
            Some(l) => lines.iter().any(|t| t.contains(&destination(&l)) || t.contains(&l)),
        }
    };
    let drawn = |w: &Wd| yes(w.r().raw.as_ref().unwrap().r().drawn);
    let glyph = |w: &Wd| if drawn(w) { "•".to_string() } else { w.r().text.clone() };
    // a running number is no bullet
    let bullets: Vec<&ListItem> = items.iter().filter(|(w, mark, _)| !ordered(w, mark)).collect();
    let glyphs: crate::maps::HashSet<String> = bullets.iter().map(|(w, _, _)| glyph(w)).collect();
    let plain = glyphs.len() == 1 && bullets.iter().all(|(w, _, lines)| (drawn(w) || plain_bullet(&w.r().text)) && said(w, lines));
    if bullets.is_empty() {
        let numbers: Vec<i64> = items.iter().map(|(w, _, _)| { let t = w.r().text.clone(); let k = t.chars().count(); int_of(&t.chars().take(k - 1).collect::<String>()) }).collect();
        return Items { ordered: true, start: Some(numbers[0]), items: items.iter().enumerate().map(|(k, (_, _, lines))| {
            (if k > 0 && numbers[k] != numbers[k - 1] + 1 { Some(numbers[k]) } else { None }, None, lines.clone())
        }).collect() };
    }
    Items { ordered: false, start: None, items: items.iter().map(|(w, mark, lines)| {
        (None, if plain && !ordered(w, mark) { None } else { Some(mark.clone()) }, lines.clone())
    }).collect() }
}

/// The boxes of each line of rows written as lines - a list's items, a row read as one line - top to bottom, for the
/// numbers of their lines (line_numbers): a row's boxes with text by the line they stand on, where they are as many as
/// the lines of its text as written (texts, a row's lines between <br>). None where they are not: a line that is only
/// a hyphenation's tail stands with the line before (cell_text), and a number is not put on a line it does not number.
fn row_lines(rows: &[Rw], texts: &[String]) -> Option<Vec<Vec<Bx>>> {
    let mut out: Vec<Vec<Bx>> = vec![];
    for (r, t) in rows.iter().zip(texts) {
        let mut groups: Vec<Vec<Bx>> = vec![];
        for b in r.r().cells.iter().flat_map(|c| c.r().boxes.clone()).filter(|b| !b.r().text().is_empty()) {
            match groups.iter_mut().find(|g| g[0].line_id() == b.line_id()) {
                Some(g) => g.push(b),
                None => groups.push(vec![b]),
            }
        }
        if groups.len() != t.split("<br>").count() {
            return None;
        }
        groups.sort_by(|a, b| b[0].baseline().partial_cmp(&a[0].baseline()).unwrap_or(std::cmp::Ordering::Equal));
        out.extend(groups);
    }
    Some(out)
}

/// What write is given beside the parts: the rules, the grid, the images, the fills, the hidden text, the drawings
/// and the charts.
pub struct Given<'a> {
    pub verticals: &'a [Rule],
    pub horizontals: &'a [Rule],
    /// the horizontal rules that show on the page (Drawing::shown_across)
    pub shown_across: &'a [Rule],
    pub fills: &'a [FillBox],
    pub grid: &'a dyn Fn(f64, f64, f64, f64) -> GridBox,
    /// the grid of the page set straight (straight_grid): where a section stands for its headings and running heads
    pub straight: &'a dyn Fn(f64, f64, f64, f64) -> GridBox,
    /// the page is read from the right (read_in_mirror)
    pub mirror: bool,
    pub images: Vec<(usize, K4, bool)>,
    /// every image the page draws, its box, its SHA-256 and whether it covers the page (Drawing.sha256), and the drawn
    /// bullets, which are no images (Drawing.bullets)
    pub sha256: &'a [(K4, String, bool)],
    pub bullets: &'a [K4],
    pub hidden: Vec<(usize, HiddenText)>,
    /// the images the page does not show, each with its place, its box and as it is written (hidden_images_of)
    pub hidden_images: Vec<(usize, K4, crate::writer::Image)>,
    pub drawings: Vec<(usize, K4)>,
    /// the boxes and the fields nothing is typed in of a form that stand on no line, each with its place and what it
    /// writes (empty_fields_of)
    pub empty: Vec<(usize, K4, String)>,
    /// the drawn marks no larger than a bullet (marks_of): written only where they stand in a table's cell
    pub marks: Vec<K4>,
    pub charts: Vec<Picture>,
    /// the line numbers by the box of the text they stand with, each with its place (line_numbers), and how many of
    /// them are written
    pub numbers: &'a HashMap<u64, Vec<(Bx, crate::blocks::Place)>>,
    pub wrote: &'a std::cell::Cell<usize>,
    /// the boxes of the page's running head as the page's reading takes it (read_page's Block.header)
    pub running: &'a crate::maps::HashSet<u64>,
    /// the boxes of the page's footer as the page's reading takes it (read_page's Block.footer)
    pub footing: &'a crate::maps::HashSet<u64>,
}

/// (10) The page's sections, in the reading order (Section, Img, HiddenText), which the printer writes in HTML, each
/// on a line of its own (page_html). Each part is a section, a <div> with the box around its glyphs on the grid as its
/// data-bbox="x0,y0,x1,y1" (box, span), so all of the page can be traced to where it stands, and the style most of its
/// letters are set in as its style (font_of), which document makes a class. A paragraph keeps its line breaks, a line
/// after the other, as the document's style shows them (document). A table is a <table> (table_of); \t only stands in
/// a row that is not part of a table, where two things on the same line have more air than a space.
///
/// What cannot be read - a figure, a formula and a row with text and formula - is a region, data-visual: a region that
/// is the whole section is the section, <div data-visual>; one inside a paragraph is a <span data-visual> around its
/// lines, and one inside a table a <tbody data-visual> around its rows, with the box around it. A figure keeps the text
/// layer's lines: its boxes in stream order, a new line where the next stands on another visual line. A formula stands
/// on one line with its number. Consecutive rows with text and formula stand in the same region. An image stands on its
/// own in its place, <img data-bbox="x0,y0,x1,y1"> (images_of), and so does hidden text that stands on no line, <div
/// hidden …></div> (hidden: [(index in parts, mark)], hidden_sections). Hidden text on a line stands in it, with its
/// word (text_of); in a code block, <pre>, after the block.
///
/// A picture - a figure where nothing is drawn but images - is no region: the image is the sign to look at the page,
/// and it does not make the text by it unintelligible. Its text is read as text, in the picture's place (read_page),
/// and its images stand among it (images_of).
///
/// A chart drawn in bars (charts_of) is a region whose text is read as text: its parts start to end (charts: [(start,
/// end, frame)], read_page) stand in one section, <div data-visual>, each as it is written, a line after the other,
/// with no section or region of its own - an image in it as <img>, hidden text as <span hidden>, and a region in it
/// is the chart's.
pub fn write(parts: &[Part], given: &Given) -> Vec<Sec> {
    let (verticals, horizontals, fills, grid, charts) = (given.verticals, given.horizontals, given.fills, given.grid, &given.charts);
    let gridk = |k: K4| grid(k.0, k.1, k.2, k.3);
    // an image as it is written: its box, and the images it is made of (sha256_in)
    let image = |k: K4| crate::writer::Image { box_: Some(gridk(k)), sha256: crate::drawing::sha256_in(k, given.sha256, given.bullets), ..Default::default() };
    let straightk = |k: K4| (given.straight)(k.0, k.1, k.2, k.3);
    // an image or a drawing in a chart that its place puts after the chart's last part stands in the chart, and one
    // that is not in it stands after it: the hidden text off the page, placed among the chart's parts by the page's
    // reading order, stood in the region of the chart
    let into = |i: usize, b: Option<K4>, k: Option<GridBox>| -> usize {
        for &(a, z, f) in charts.iter() {
            let f = f.unwrap();
            let held = match k {
                None => inside(b.unwrap(), f, 0.0),
                Some(k) => {
                    let g = gridk(f);
                    inside((k.0 as f64, k.1 as f64, k.2 as f64, k.3 as f64), (g.0 as f64, g.1 as f64, g.2 as f64, g.3 as f64), 0.0)
                }
            };
            if i == z && z > a && held {
                return z - 1;
            }
            if a <= i && i < z && !held {
                return z;
            }
        }
        i
    };
    let images: Vec<(usize, K4, bool)> = given.images.iter().map(|&(i, b, inner)| (into(i, Some(b), None), b, inner)).collect();
    let drawings: Vec<(usize, K4)> = given.drawings.iter().map(|&(i, b)| (into(i, Some(b), None), b)).collect();
    let hidden: Vec<(usize, HiddenText)> = given.hidden.iter().map(|(n, m)| (into(*n, None, m.box_), m.clone())).collect();
    let hidden_images: Vec<(usize, crate::writer::Image)> = given.hidden_images.iter().map(|(n, b, m)| (into(*n, Some(*b), None), m.clone())).collect();
    let empty: Vec<(usize, GridBox, String)> = given.empty.iter().map(|(i, b, t)| (into(*i, Some(*b), None), gridk(*b), t.clone())).collect();
    // The box around the glyphs - the words' tight boxes from step 1 - and around the drawing (frame).
    let span = |boxes: &[Bx], frame: Option<K4>| -> K4 {
        let mut ks: Vec<K4> = boxes.iter().flat_map(|b| b.r().words.iter().filter_map(|w| w.r().raw.as_ref().and_then(|r| r.r().box_)).collect::<Vec<_>>()).collect();
        if let Some(f) = frame {
            ks.push(f);
        }
        if ks.is_empty() {
            return (py::min_of(boxes.iter().map(|b| b.x())), py::min_of(boxes.iter().map(|b| b.baseline())), py::max_of(boxes.iter().map(|b| b.rt())),
                    py::max_of(boxes.iter().map(|b| b.top())));
        }
        (py::min_of(ks.iter().map(|k| k.0)), py::min_of(ks.iter().map(|k| k.1)), py::max_of(ks.iter().map(|k| k.2)), py::max_of(ks.iter().map(|k| k.3)))
    };
    // The box of a region inside a section, around lines (Region) or rows (Cells), on the grid.
    let region = |boxes: &[Bx]| gridk(span(boxes, None));
    // The boxes of the cells, when one of them is math or garbled: a row with text and formula, a garbled line, or a
    // formula built in two dimensions, over more than one line (formulas_of) - and the row stands in a region. A
    // formula on one line reads as it stands: »α« and »β« heading a table's columns.
    let formula = |cells: &[Blk]| -> Option<Vec<Bx>> {
        let built = |c: &Blk| c.r().formula.is_some() && c.r().boxes.iter().map(|b| b.line_id()).collect::<crate::maps::HashSet<_>>().len() > 1;
        if cells.iter().any(|c| c.r().boxes.iter().any(|b| built(c) || { let b = b.r(); b.formula_box || b.garbled || b.built() })) {
            Some(cells.iter().flat_map(|c| c.r().boxes.clone()).collect())
        } else {
            None
        }
    };
    // The section - a Section with its body, a region for kind "region", with its box and the style most of the
    // letters of its boxes are set in (font_of), or an image's Img with its box; None when it says nothing and has no
    // kind.
    let section = |body: Vec<Item>, k: K4, kind: Option<&str>, boxes: &[Bx]| -> Option<Sec> {
        if crate::writer::blank(&body) && kind.is_none() {
            return None;
        }
        if kind == Some("image") {
            return Some(Sec::Img(image(k)));
        }
        let (box_, visual) = (gridk(k), kind == Some("region"));
        // the headings and the running heads are told on the page set straight (set_straight): turned onto the page, a
        // section's box holds all of its turned lines and reaches over the sections beside it
        // its lines run up or down the page set straight: a piece of each box's line, along its angle, stands taller
        // than wide there. The angle is the box's in the page's reading, which the grid turns onto the page as shown
        let across = !boxes.is_empty() && boxes.iter().all(|b| {
            let b = b.r();
            let (x, y) = ((b.x() + b.r()) / 2.0, (b.baseline() + b.top()) / 2.0);
            let (dx, dy) = (ALONG * b.turned.to_radians().cos(), ALONG * b.turned.to_radians().sin());
            let (p, q) = (straightk((x, y, x, y)), straightk((x + dx, y + dy, x + dx, y + dy)));
            (q.1 - p.1).abs() > (q.0 - p.0).abs()
        });
        let mut shown = crate::heads::shown(&body, visual, straightk(k), boxes, across);
        shown.running = !boxes.is_empty() && boxes.iter().all(|b| given.running.contains(&b.id()));
        // all of its words repeat at the same place on other pages (repeats::mark), and the page's reading took all of
        // it for its running head or for its footer
        let repeats = boxes.iter().all(|b| b.r().words.iter().all(|w| w.r().raw.as_ref().is_some_and(|r| r.r().repeats.is_some())));
        shown.own = if boxes.is_empty() || !repeats {
            None
        } else if shown.running {
            Some(crate::heads::Edge::Header)
        } else if boxes.iter().all(|b| given.footing.contains(&b.id())) {
            Some(crate::heads::Edge::Footer)
        } else {
            None
        };
        shown.mirror = given.mirror;
        // a section whose words are all a scan's OCR layer, read as the page's text (read_page_as), says so with the
        // box of the images its words stand on: the scan as the page shows it, not the box of the words an OCR program
        // put on it
        let ocr = {
            let words: Vec<K4> = boxes.iter().flat_map(|b| b.r().words.clone())
                .filter(|w| w.r().raw.as_ref().is_some_and(|r| crate::records::yes(r.r().ocr))).map(|w| crate::images::glyphs(&w.r())).collect();
            let all = boxes.iter().all(|b| b.r().words.iter().all(|w| w.r().raw.as_ref().is_some_and(|r| crate::records::yes(r.r().ocr))));
            let on: Vec<K4> = given.images.iter().map(|&(_, b, _)| b)
                .filter(|b| words.iter().any(|k| { let (x, y) = ((k.0 + k.2) / 2.0, (k.1 + k.3) / 2.0); b.0 <= x && x <= b.2 && b.1 <= y && y <= b.3 }))
                .collect();
            if all && !words.is_empty() && !on.is_empty() {
                Some(gridk((py::min_of(on.iter().map(|b| b.0)), py::min_of(on.iter().map(|b| b.1)), py::max_of(on.iter().map(|b| b.2)), py::max_of(on.iter().map(|b| b.3)))))
            } else {
                None
            }
        };
        Some(Sec::Section(Section { box_: Some(box_), style: font_of(boxes), visual, body, shown, ocr }))
    };
    // The section of lines [(text, boxes or None)]: lines with boxes stand in regions, consecutive ones in the same
    // one, and a section that is all region is the region. In a chart's region (flat), the lines alone. Only a list the
    // reader reads, its markers in a column of their own, is a list (list_items) - the page number »- 1 -« under a
    // table is the page's text, no bullet.
    let regions = |lines: Vec<(String, Option<Vec<Bx>>)>, boxes: &[Bx], flat: bool| -> Option<Sec> {
        if lines.is_empty() {
            return None;
        }
        if flat || lines.iter().all(|(_, bs)| bs.is_some()) {
            return section(lines.into_iter().map(|(t, _)| Item::Str(t)).collect(), span(boxes, None), if flat { None } else { Some("region") }, boxes);
        }
        let mut out: Vec<Item> = vec![];
        let mut i = 0;
        while i < lines.len() {
            if lines[i].1.is_none() {
                out.push(Item::Str(lines[i].0.clone()));
                i += 1;
                continue;
            }
            let mut j = i;
            while j < lines.len() && lines[j].1.is_some() {
                j += 1;
            }
            let bs: Vec<Bx> = lines[i..j].iter().flat_map(|(_, bs)| bs.clone().unwrap()).collect();
            out.push(Item::Region(Region { box_: Some(region(&bs)), lines: lines[i..j].iter().map(|(t, _)| t.clone()).collect() }));
            i = j;
        }
        section(out, span(boxes, None), None, boxes)
    };
    // an image or a drawing that stands in a table's cell is written in the cell, not on its own (table_rows_with), and
    // so is a mark no larger than a bullet (marks_of), which is written nowhere else, and a box or a field nothing is
    // typed in of a form on no line (empty_fields_of) - the fields of a table of amounts stood after it, column by
    // column, among the page's footers: each table's fields, read once, with the things in its cells. A table written
    // as a list is no table: its things stand where they stand among its parts - the section numbers »1.1.«, »1.2.« set
    // as images before the paragraphs of a list made the list a table of numbers and paragraphs, and its headings rows
    let things: Vec<(K4, String)> = images.iter().filter(|x| !x.2).map(|&(_, b, _)| (b, item_html(&Item::Img(image(b)))))
        .chain(drawings.iter().map(|&(_, b)| b).chain(given.marks.iter().copied()).map(|b| (b, item_html(&Item::Region(Region { box_: Some(gridk(b)), lines: vec![] })))))
        .chain(given.empty.iter().map(|(_, b, t)| (*b, t.clone())))
        .collect();
    let mut taken: crate::maps::HashSet<usize> = crate::maps::HashSet::default();
    let mut fields_at: HashMap<usize, Vec<Option<Vec<Field>>>> = HashMap::default();
    // the boxes of the things each table writes in its cells: the table's box holds them (write_parts)
    let mut held_at: HashMap<usize, Vec<K4>> = HashMap::default();
    for (n, d) in parts.iter().enumerate() {
        if let Part::Table(t) = d {
            let free: Vec<usize> = (0..things.len()).filter(|i| !taken.contains(i)).collect();
            let mine: Vec<(K4, String)> = free.iter().map(|&i| things[i].clone()).collect();
            let others: Vec<K4> = parts.iter().enumerate().filter(|&(j, _)| j != n)
                .flat_map(|(_, p)| crate::images::boxes_in(p).iter().map(crate::grids::glyph_box).collect::<Vec<_>>()).collect();
            let (fields, used) = table_rows_with(t, verticals, horizontals, fills, &mine, &others);
            if used.is_empty() {
                fields_at.insert(n, fields);
                continue;
            }
            let plain = table_rows_with(t, verticals, horizontals, fills, &[], &[]).0;
            let rows: Vec<(Rw, Vec<Field>)> = t.r().rows.iter().cloned().zip(plain.iter().cloned()).filter_map(|(r, f)| f.map(|f| (r, f))).collect();
            let slotted = t.r().slots.as_ref().is_some_and(|s| !s.is_empty());
            if !rows.is_empty() && !slotted && !rows.iter().any(|(r, _)| formula(&r.r().cells).is_some()) && list_of(&rows, t.r().cut).is_some() {
                fields_at.insert(n, plain);
                continue;
            }
            held_at.insert(n, used.iter().map(|&u| things[free[u]].0).collect());
            taken.extend(used.into_iter().map(|u| free[u]));
            fields_at.insert(n, fields);
        }
    }
    let shown: Vec<usize> = (0..images.len()).filter(|&i| !images[i].2).collect();
    let images: Vec<(usize, K4, bool)> = images.iter().enumerate()
        .filter(|(i, x)| x.2 || !shown.iter().position(|j| j == i).is_some_and(|p| taken.contains(&p))).map(|(_, x)| *x).collect();
    let fields_from = shown.len() + drawings.len() + given.marks.len();
    let drawings: Vec<(usize, K4)> = drawings.iter().enumerate().filter(|(i, _)| !taken.contains(&(shown.len() + i))).map(|(_, x)| *x).collect();
    let empty: Vec<(usize, GridBox, String)> = empty.into_iter().enumerate().filter(|(j, _)| !taken.contains(&(fields_from + j))).map(|(_, x)| x).collect();
    let sections = write_parts(parts, &images, &drawings, &hidden, &hidden_images, &empty, (horizontals, given.shown_across), &fields_at, &held_at, &image, &span, &region, &formula, &section, &regions, charts,
                               (given.numbers, given.wrote));
    let mut sections = sections;
    let mut cs = charts.clone();
    cs.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    for (a, z, f) in cs {
        let boxes: Vec<Bx> = parts[a..z].iter().flat_map(boxes_in).collect();
        let body: Vec<Item> = sections.iter().filter(|(n, _)| a <= *n && *n < z).flat_map(|(_, s)| crate::writer::in_region(s)).collect();
        let k = if boxes.is_empty() { f.unwrap() } else { span(&boxes, f) };
        let chart = section(body, k, Some("region"), &boxes).unwrap();
        let mut new: Vec<(usize, Sec)> = sections.iter().filter(|s| s.0 < a).cloned().collect();
        new.push((a, chart));
        new.extend(sections.iter().filter(|s| s.0 >= z).cloned());
        sections = new;
    }
    sections.into_iter().map(|(_, s)| s).collect()
}

/// write's walk through the parts (the loop of write), with write's own helpers.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn write_parts(parts: &[Part], images: &[(usize, K4, bool)], drawings: &[(usize, K4)], hidden: &[(usize, HiddenText)], hidden_images: &[(usize, crate::writer::Image)],
               empty: &[(usize, GridBox, String)],
               (horizontals, shown_across): (&[Rule], &[Rule]), fields_at: &HashMap<usize, Vec<Option<Vec<Field>>>>, held_at: &HashMap<usize, Vec<K4>>,
               image: &dyn Fn(K4) -> crate::writer::Image,
               span: &dyn Fn(&[Bx], Option<K4>) -> K4,
               region: &dyn Fn(&[Bx]) -> GridBox, formula: &dyn Fn(&[Blk]) -> Option<Vec<Bx>>,
               section: &dyn Fn(Vec<Item>, K4, Option<&str>, &[Bx]) -> Option<Sec>,
               regions: &dyn Fn(Vec<(String, Option<Vec<Bx>>)>, &[Bx], bool) -> Option<Sec>, charts: &[Picture],
               (numbers, wrote): (&HashMap<u64, Vec<(Bx, crate::blocks::Place)>>, &std::cell::Cell<usize>)) -> Vec<(usize, Sec)> {
    // (index in parts, the section)
    let mut sections: Vec<(usize, Sec)> = vec![];
    let code_at = listings(parts, images);
    let mut skip: i64 = -1;
    let add = |sections: &mut Vec<(usize, Sec)>, n: usize, s: Option<Sec>| {
        if let Some(s) = s {
            sections.push((n, s));
        }
    };
    // a line as written (t, its boxes bs) with the numbers the page numbers it with (line_numbers), wherever the line is
    // written - a paragraph's, a list item's, a row's read as one line: the numbers alone on the line before it, the
    // line with its numbers before its text and after it, a tab between, and the numbers alone on the line after it.
    // The numbers' boxes stand in the section's box (with)
    let number_line = |t: String, bs: &[Bx], with: &mut Vec<Bx>| -> (Vec<String>, String, Vec<String>) {
        use crate::blocks::Place;
        let ns: Vec<(Bx, Place)> = bs.iter().flat_map(|b| numbers.get(&b.id()).cloned().unwrap_or_default()).collect();
        let of = |p: Place| ns.iter().filter(|(_, q)| *q == p).map(|(x, _)| x.r().written()).collect::<Vec<String>>();
        let mut t = t;
        for x in of(Place::Before) {
            t = format!("{}\t{}", x, t);
        }
        for x in of(Place::After) {
            t = format!("{}\t{}", t, x);
        }
        wrote.set(wrote.get() + ns.len());
        with.extend(ns.iter().map(|(x, _)| x.clone()));
        (of(Place::LineBefore), t, of(Place::LineAfter))
    };
    // a list's items (list_items) with the numbers of their lines (number_line), each line's boxes in lines
    // (row_lines): where the page numbers an item's first line, its marker as written stands after the number, in the
    // line - »8 a. Especially strict handling …«. Unchanged where the lines are not the items' lines one to one
    let number_items = |x: &mut Items, lines: Option<Vec<Vec<Bx>>>, with: &mut Vec<Bx>| {
        let Some(lines) = lines.filter(|ls| x.items.iter().map(|i| i.2.len()).sum::<usize>() == ls.len()) else { return };
        if !lines.iter().flatten().any(|b| numbers.contains_key(&b.id())) {
            return;
        }
        let mut at = lines.iter();
        for item in x.items.iter_mut() {
            let mut out: Vec<String> = vec![];
            for (j, t) in std::mem::take(&mut item.2).into_iter().enumerate() {
                let g = at.next().unwrap();
                let t = match item.1.take() {
                    Some(m) if j == 0 && g.iter().any(|b| numbers.contains_key(&b.id())) => format!("{m} {t}"),
                    m => {
                        item.1 = m;
                        t
                    }
                };
                let (before, t, after) = number_line(t, g, with);
                out.extend(before);
                out.push(t);
                out.extend(after);
            }
            item.2 = out;
        }
    };
    for n in 0..parts.len() + 1 {
        let flat = charts.iter().any(|&(a, z, _)| a <= n && n < z);
        for &(i, b, inner) in images {
            if i == n && !inner {
                let s = section(vec![], b, Some("image"), &[]);
                add(&mut sections, n, s);
            }
        }
        for &(i, b) in drawings {
            if i == n {
                let s = section(vec![], b, Some("region"), &[]);
                add(&mut sections, n, s);
            }
        }
        // hidden text that is a section of its own stands in a chart's region as it stands in a line (in_region)
        sections.extend(hidden.iter().filter(|(i, _)| *i == n).map(|(_, m)| (n, Sec::Hidden(m.clone()))));
        sections.extend(hidden_images.iter().filter(|(i, _)| *i == n).map(|(_, m)| (n, Sec::Img(m.clone()))));
        sections.extend(empty.iter().filter(|(i, _, _)| *i == n).map(|(_, b, t)| (n, Sec::Field(*b, t.clone()))));
        if n == parts.len() {
            break;
        }
        let d = &parts[n];
        if (n as i64) <= skip {
            continue;
        }
        if let Some((j, boxes)) = code_at.get(&n) {
            skip = *j as i64;
            let s = section(vec![Item::Code(code(boxes))], span(boxes, None), None, boxes);
            add(&mut sections, n, s);
            continue;
        }
        // a box that is only the tail of a hyphenation stands with the word before, not on its own (text_of)
        let own: Vec<K4> = images.iter().filter(|(i, _, inner)| *i == n && *inner).map(|(_, b, _)| *b).collect();
        if let Part::Block(b) = d {
            let (frame, has_boxes, formula_text, bars) = { let r = b.r(); (r.frame, !r.boxes.is_empty(), r.formula.clone(), r.bars.clone()) };
            if frame.is_some() && !has_boxes && own.is_empty() {
                continue;
            }
            if formula_text.as_ref().is_some_and(|f| !f.is_empty()) {
                let r = b.r();
                let words: Vec<Wd> = r.boxes.iter().filter(|x| !identical(Some(*x), r.number.as_ref())).flat_map(|x| x.r().words.clone()).collect();
                let text = numbered(&formula_line(&words, true), r.number.as_ref(), &r.boxes, "\t", true);
                let s = section(vec![Item::Str(text)], span(&r.boxes, None), Some("region"), &r.boxes);
                drop(r);
                add(&mut sections, n, s);
                continue;
            }
            let bxs = b.r().boxes.clone();
            if frame.is_some() {
                // text set on a grid is a code block in a figure too: the listings in the boxes of a diagram keep their
                // cells, read by the same rule as the page's (listings), each box a part (whose loops lost their
                // indentation; the two panels of code beside the graph in Figure 5)
                let mut lines: Vec<(Item, Vec<Bx>)> = vec![];
                let inner = listings(&bxs.iter().map(|x| Part::Block(block_of(vec![x.clone()]))).collect::<Vec<_>>(), &[]);
                let mut last: i64 = -1;
                let mut listed = false;
                for k in 0..bxs.len() {
                    if (k as i64) <= last {
                        continue;
                    }
                    if let Some((j, ib)) = inner.get(&k) {
                        last = *j as i64;
                        lines.push((Item::Code(code(ib)), ib.clone()));
                        listed = true;
                        continue;
                    }
                    let b = &bxs[k];
                    if b.r().text().is_empty() {
                        continue;
                    }
                    let a = if k > 0 { Some(&bxs[k - 1]) } else { None };
                    if !lines.is_empty() && a.is_some_and(|a| a.line_id() == b.line_id()) && !listed {
                        let l = lines.last_mut().unwrap();
                        if let Item::Str(t) = &mut l.0 {
                            *t = format!("{} {}", t, b.r().written());
                        }
                        l.1.push(b.clone());
                    } else {
                        lines.push((Item::Str(b.r().written()), vec![b.clone()]));
                    }
                    listed = false;
                }
                // the images in the figure stand among its lines as an image stands among the page's parts (place_of):
                // before the first line that begins below the image's top and overlaps it in width
                let spans: Vec<K4> = lines.iter().map(|(_, bs)| (py::min_of(bs.iter().map(|x| x.x())), 0.0, py::max_of(bs.iter().map(|x| x.rt())), py::max_of(bs.iter().map(|x| x.top())))).collect();
                let at: Vec<usize> = own.iter().map(|&b| place_of(b, &spans, &[], 0.0)).collect();
                let mut text: Vec<Item> = vec![];
                for k in 0..lines.len() + 1 {
                    for (b, a) in own.iter().zip(&at) {
                        if *a == k {
                            text.push(Item::Img(image(*b)));
                        }
                    }
                    if k < lines.len() {
                        text.push(lines[k].0.clone());
                    }
                }
                let s = section(text, span(&bxs, frame), Some("region"), &bxs);
                add(&mut sections, n, s);
            } else if let Some(bars) = bars.filter(|b| !b.is_empty()) {
                // a bar chart is a table, a row per label: the label and its values, from the top, a space between two
                // parts on one line and <br> between lines (bar_charts)
                let rows: Vec<(Vec<Field>, Option<Vec<Bx>>)> = bars.iter().map(|(l, v)| {
                    (vec![Field::Text(grid_text(&block_of(l.clone()))), Field::Text(grid_text(&block_of(v.clone())))], None)
                }).collect();
                let s = section(vec![Item::Cells(table_of(&rows, None))], span(&bxs, None), None, &bxs);
                add(&mut sections, n, s);
            } else {
                // the block's lines with words, those whose text a link on the line over them writes too
                let lined: Vec<Bx> = bxs.iter().filter(|b| !b.r().words.is_empty()).cloned().collect();
                for run in style_runs(&bxs) {
                    let texted: Vec<Bx> = run.iter().filter(|b| !b.r().text().is_empty()).cloned().collect();
                    let pars = numbers_apart(apart_by_air(paragraphs(&texted), &lined));
                    let groups = if pars.len() > 1 { pars } else { vec![run.clone()] };
                    for par in groups {
                        // each line with its number, where the page numbers its lines (line_numbers): in the line, a tab
                        // between, or alone as a line of its own where it numbers an empty line
                        let mut lines: Vec<(String, Option<Vec<Bx>>)> = vec![];
                        let mut with: Vec<Bx> = par.clone();
                        for b in par.iter().filter(|b| !b.r().text().is_empty()) {
                            let r = b.r();
                            let (before, t, after) = number_line(r.written(), std::slice::from_ref(b), &mut with);
                            lines.extend(before.into_iter().map(|t| (t, None)));
                            lines.push((t, if r.formula_box || r.garbled || r.built() { Some(vec![b.clone()]) } else { None }));
                            lines.extend(after.into_iter().map(|t| (t, None)));
                        }
                        let s = regions(lines, &with, flat);
                        add(&mut sections, n, s);
                    }
                }
            }
        } else if let Part::Row(r) = d {
            let cells = r.r().cells.clone();
            let texts: Vec<String> = cells.iter().map(cell_text).collect();
            let items = if formula(&cells).is_some() { None } else { list_of(&[(r.clone(), texts.iter().cloned().map(Field::Text).collect())], false).and_then(|mut p| p.pop()).and_then(|(_, items)| items) };
            let bs = boxes_in(d);
            let mut with = bs.clone();
            if let Some(items) = items {
                let mut x = list_items(&items);
                number_items(&mut x, row_lines(&[r.clone()], &[texts.get(1).cloned().unwrap_or_default()]), &mut with);
                let s = section(vec![Item::Items(x)], span(&with, None), None, &with);
                add(&mut sections, n, s);
            } else if texts.iter().any(|t| !t.is_empty()) {
                // a row read as one line - its cells a tab apart - has its numbers as a line has (number_line)
                let mut lines: Vec<(String, Option<Vec<Bx>>)> = vec![];
                match row_lines(&[r.clone()], &[texts.join("\t")]).filter(|ls| ls.len() == 1) {
                    Some(ls) => {
                        let (before, t, after) = number_line(texts.join("\t"), &ls[0], &mut with);
                        lines.extend(before.into_iter().map(|t| (t, None)));
                        lines.push((t, formula(&cells)));
                        lines.extend(after.into_iter().map(|t| (t, None)));
                    }
                    None => lines.push((texts.join("\t"), formula(&cells))),
                }
                let s = regions(lines, &with, flat);
                add(&mut sections, n, s);
            }
        } else if let Part::Table(t) = d {
            // the table's box: its text's, and the things written in its cells - the images beside the steps of a drawn
            // table stood outside it, the table's box over the column of text alone
            let table_box = |bs: &[Bx]| -> K4 {
                let k = span(bs, None);
                held_at.get(&n).map_or(k, |hs| hs.iter().fold(k, |u, h| (u.0.min(h.0), u.1.min(h.1), u.2.max(h.2), u.3.max(h.3))))
            };
            let trows = t.r().rows.clone();
            let rows: Vec<(Rw, Vec<Field>)> = trows.into_iter().zip(fields_at[&n].clone()).filter_map(|(r, f)| f.map(|f| (r, f))).collect();
            if rows.is_empty() {
                continue;
            }
            let slotted = t.r().slots.as_ref().is_some_and(|s| !s.is_empty());
            let items = if slotted || rows.iter().any(|(r, _)| formula(&r.r().cells).is_some()) { None } else { list_of(&rows, t.r().cut) };
            let bs = boxes_in(d);
            if let Some(pieces) = items {
                // each piece a section: a list, or text of its own, its lines as the page has them
                let whole = pieces.len() == 1;
                for (range, items) in pieces {
                    let of_rows: Vec<Bx> = rows[range.clone()].iter().flat_map(|(r, _)| r.r().cells.iter().flat_map(|c| c.r().boxes.clone()).collect::<Vec<_>>()).collect();
                    if let Some(items) = items {
                        let mut with = if whole { bs.clone() } else { of_rows };
                        let mut x = list_items(&items);
                        let texts: Vec<String> = rows[range.clone()].iter().map(|(_, f)| match f.get(1) { Some(Field::Text(t)) => t.clone(), _ => String::new() }).collect();
                        let rs: Vec<Rw> = rows[range].iter().map(|(r, _)| r.clone()).collect();
                        number_items(&mut x, row_lines(&rs, &texts), &mut with);
                        let s = section(vec![Item::Items(x)], span(&with, None), None, &with);
                        add(&mut sections, n, s);
                        continue;
                    }
                    let bs: Vec<Bx> = of_rows.into_iter().filter(|b| !b.r().text().is_empty()).collect();
                    // each line with its boxes, and with its numbers (number_line)
                    let mut grouped: Vec<(String, Vec<Bx>)> = vec![];
                    for (k, b) in bs.iter().enumerate() {
                        let t = b.r().written();
                        if k > 0 && bs[k - 1].line_id() == b.line_id() {
                            let l = grouped.last_mut().unwrap();
                            l.0 = format!("{} {}", l.0, t);
                            l.1.push(b.clone());
                        } else {
                            grouped.push((t, vec![b.clone()]));
                        }
                    }
                    let mut with = bs.clone();
                    let mut lines: Vec<(String, Option<Vec<Bx>>)> = vec![];
                    for (t, g) in grouped {
                        let (before, t, after) = number_line(t, &g, &mut with);
                        lines.extend(before.into_iter().map(|t| (t, None)));
                        lines.push((t, None));
                        lines.extend(after.into_iter().map(|t| (t, None)));
                    }
                    add(&mut sections, n, regions(lines, &with, flat));
                }
                continue;
            }
            if rows.iter().all(|(r, _)| formula(&r.r().cells).is_some()) {
                let tr: Vec<(Vec<Field>, Option<Vec<Bx>>)> = rows.iter().map(|(_, f)| (f.clone(), None)).collect();
                let s = section(vec![Item::Cells(table_of(&tr, None))], table_box(&bs), Some("region"), &bs);
                add(&mut sections, n, s);
            } else {
                let apart = rows.clone();
                let headings_joined = |rows: Vec<(Rw, Vec<Field>)>| {
                    let joinable: Vec<bool> = rows.iter().map(|(r, _)| formula(&r.r().cells).is_none()).collect();
                    let rows = head_lines(rows, &joinable, horizontals);
                    let joinable: Vec<bool> = rows.iter().map(|(r, _)| formula(&r.r().cells).is_none()).collect();
                    column_headings_joined(rows, &joinable, horizontals, shown_across)
                };
                let mut rows = if flat { rows } else { headings_joined(rows) };
                if !flat && !slotted {
                    let columns = rows.first().map_or(0, |(_, f)| f.len());
                    rows = symbols_joined_with_labels(rows, horizontals);
                    // try again to join the lines of the column headings: a cell can have spanned the column of symbols
                    if rows.first().map_or(0, |(_, f)| f.len()) < columns {
                        rows = headings_joined(rows);
                    }
                }
                let tr: Vec<(Vec<Field>, Option<Vec<Bx>>)> = rows.iter().map(|(r, f)| (f.clone(), formula(&r.r().cells))).collect();
                let mut cells = if flat { table_of(&tr, None) } else { table_of(&tr, Some(region)) };
                if !flat {
                    cells.heads = crate::heads::head_rows(&rows, horizontals);
                    // where no row is head after the lines were joined, the rows made of head rows alone are the head still
                    if cells.heads.is_empty() && rows.len() < apart.len() {
                        let boxes = |r: &Rw| r.r().cells.iter().filter(|c| c.has_boxes()).flat_map(|c| c.r().boxes.iter().map(|x| x.id()).collect::<Vec<_>>()).collect::<Vec<u64>>();
                        let of_head: crate::maps::HashSet<u64> = crate::heads::head_rows(&apart, horizontals).iter().flat_map(|&i| boxes(&apart[i].0)).collect();
                        cells.heads = (0..rows.len()).filter(|&i| { let b = boxes(&rows[i].0); !b.is_empty() && b.iter().all(|x| of_head.contains(x)) }).collect();
                    }
                }
                let s = section(vec![Item::Cells(cells)], table_box(&bs), None, &bs);
                add(&mut sections, n, s);
            }
        }
    }
    sections
}

/// Joins each symbol before a label with the label: »- obligations«, »+ afskrivninger«, »+/- regulering«, »% of
/// premium«, »☐ Accelerated filer«. The gap after the symbol can make the symbols a separate column. That column is
/// joined with the next one when at least one row has a symbol with its label, and each row
///
/// - has a symbol, not superscripted, in the first column and a label in the next cell, at most two and a half line
///   heights away,
/// - has a cell that spans the two columns, or one that spans the first and the column before it,
/// - or has text in at most one of the two columns, no symbol alone in the first, and no cell that continues the cell
///   above it.
///
/// A label contains two consecutive letters, does not begin with a comma, semicolon, period or colon, and is no number
/// (heads::number). After a comparison sign it can be one: »180 <= 270 days« after »>«. A dash indicating a missing
/// value is usually farther from the next text.
///
/// The columns stay separate in two cases:
///
/// - The symbol, other than a dash, is also in another column without a label after it. It is then a check mark in a
///   separate column: »Upstream | Own operations | Downstream« above »•  •«.
/// - A header row has a different symbol in the first column from the other rows: »# | Attribute« above »✓ | serial«.
///
/// When the symbol is a dash between a number and a text that begins with a digit in every row that has it, the three
/// cells are a range, »1 – 10 years«, and are joined. When the result has fewer than two columns, the rows are returned
/// unchanged.
fn symbols_joined_with_labels(rows: Vec<(Rw, Vec<Field>)>, horizontals: &[Rule]) -> Vec<(Rw, Vec<Field>)> {
    let before = rows.clone();
    let mut rows = rows;
    let text = |f: Option<&Field>| match f { Some(Field::Text(t)) => crate::heads::plain(t).trim().to_string(), _ => String::new() };
    // one character that is not a letter, a digit, a closing bracket or one of ».,:;!?«, or up to three dashes,
    // slashes and signs of »+−±=•«, not slashes alone: »+/-«
    let symbol = |t: &str| {
        let (dash, maths) = (|c: char| unicode::category(c) == "Pd", |c: char| "+−±=•".contains(c));
        t.chars().count() == 1 && !t.chars().any(|c| unicode::isalnum(c) || unicode::category(c) == "Pe" || ".,:;!?".contains(c))
            || t.chars().count() <= 3 && t.chars().any(|c| dash(c) || maths(c)) && t.chars().all(|c| dash(c) || maths(c) || c == '/')
    };
    let raised = |f: Option<&Field>| matches!(f, Some(Field::Text(t)) if t.trim().starts_with("<sup>"));
    let has_word = |t: &str| !t.starts_with([',', ';', '.', ':']) && t.chars().zip(t.chars().skip(1)).any(|(a, b)| a.is_alphabetic() && b.is_alphabetic());
    // after a comparison sign, text containing a word qualifies as a label even when it counts as a number:
    // »> 180 <= 270 days«
    let is_label = |s: &str, t: &str| has_word(t) && (!crate::heads::number(t) || ["<", ">", "≤", "≥"].contains(&s));
    let join = |f: &mut Vec<Field>, a: usize, b: usize| {
        if let (Field::Text(s), Field::Text(t)) = (&f[a], &f[b]) {
            f[a] = Field::Text(format!("{} {}", s.trim(), t.trim()));
            f[b] = Field::Left;
        }
    };
    let heads: crate::maps::HashSet<usize> = crate::heads::head_rows(&rows, horizontals).into_iter().collect();
    let mut k = 0;
    while rows.iter().all(|(_, f)| k + 1 < f.len()) {
        let next = |f: &[Field]| (k + 1..f.len()).find(|&j| f[j] != Field::Left).unwrap_or(f.len());
        let near = |r: &Rw, a: &str, b: &str| {
            let of = |t: &str| r.r().cells.iter().filter(|c| c.has_boxes() && crate::heads::plain(&crate::tables::cell_text(c)).trim() == t).cloned().collect::<Vec<Blk>>();
            let after = of(b);
            of(a).iter().any(|c| {
                let lh = py::max_of(c.r().boxes.iter().map(|x| x.lh()));
                after.iter().any(|d| (-lh..=2.5 * lh).contains(&(d.x() - c.rt()).max(c.x() - d.rt())))
            })
        };
        let with_symbol: Vec<bool> = rows.iter().map(|(r, f)| symbol(&text(f.get(k))) && !raised(f.get(k)) && is_label(&text(f.get(k)), &text(f.get(next(f)))) && near(r, &text(f.get(k)), &text(f.get(next(f))))).collect();
        // the symbol, unless it is a dash, is also in another column without a label after it: the symbols are check marks
        let tick = rows.iter().zip(&with_symbol).filter(|(_, s)| **s).map(|((_, f), _)| text(f.get(k))).any(|t| {
            !t.chars().all(|c| unicode::category(c) == "Pd")
                && rows.iter().any(|(_, f)| (0..f.len()).any(|j| j != k && text(f.get(j)) == t && !(j + 1..f.len()).find(|&i| f[i] != Field::Left).is_some_and(|i| is_label(&t, &text(f.get(i))))))
        });
        // a header row has a symbol that none of the other rows has, and they have other symbols: it is the heading of the
        // symbol column
        let headed = {
            let of = |i: usize| text(rows[i].1.get(k));
            let (upper, lower): (Vec<usize>, Vec<usize>) = (0..rows.len()).filter(|&i| with_symbol[i]).partition(|i| heads.contains(i));
            !lower.is_empty() && upper.iter().any(|&i| lower.iter().all(|&j| of(j) != of(i)))
        };
        let joined = !tick && !headed && with_symbol.iter().any(|&s| s) && rows.iter().zip(&with_symbol).all(|((_, f), &s)| {
            let (a, b) = (text(f.get(k)), text(f.get(k + 1)));
            s || f[k] == Field::Left || f[k] != Field::Up && f[k + 1] != Field::Up && (a.is_empty() || f[k + 1] == Field::Left || b.is_empty() && !symbol(&a))
        });
        if joined {
            // a range in three cells: »1 – 10 years«
            let first = |t: &str| t.chars().find(|&c| unicode::isalnum(c)).is_some_and(|c| c.is_ascii_digit());
            let range = k > 0 && rows.iter().zip(&with_symbol).all(|((_, f), &s)| {
                if s { text(f.get(k)).chars().all(|c| unicode::category(c) == "Pd") && crate::heads::number(&text(f.get(k - 1))) && first(&text(f.get(next(f)))) }
                else { text(f.get(k - 1)).is_empty() || f[k] == Field::Left || f[k - 1] == Field::Left }
            });
            for ((_, f), _) in rows.iter_mut().zip(&with_symbol).filter(|(_, s)| **s) {
                let j = (k + 1..f.len()).find(|&j| f[j] != Field::Left).unwrap();
                join(f, k, j);
                if range {
                    join(f, k - 1, k);
                }
            }
            if range {
                k -= 1;
            }
            while rows.iter().all(|(_, f)| k + 1 < f.len()) && rows.iter().all(|(_, f)| f[k] != Field::Left && text(f.get(k)).is_empty() || text(f.get(k + 1)).is_empty()) {
                for (_, f) in rows.iter_mut() {
                    // when neither column has text, a cell that continues the cell above it is kept
                    let gone = if text(f.get(k + 1)).is_empty() && !(f[k + 1] == Field::Up && text(f.get(k)).is_empty()) { k + 1 } else { k };
                    f.remove(gone);
                }
            }
        }
        k += 1;
    }
    // restore the rows if fewer than two columns remain
    if rows.iter().all(|(_, f)| f.len() < 2) { before } else { rows }
}

/// The boxes of a part that is lines of text set on a grid - a block, a row or a table read from the distances, not a
/// figure and not a table drawn as a grid of cells, where the rules decide - or None. Each of its lines is one run on
/// the grid (Box.cell), with the line's number before it or not: where a gutter between two boxes stays, the columns
/// are not on the grid, and they are a table's.
fn listing(d: &Part) -> Option<Vec<Bx>> {
    let boxes: Vec<Bx> = match d {
        Part::Block(b) => {
            let r = b.r();
            if r.frame.is_some() || r.formula.as_ref().is_some_and(|f| !f.is_empty()) || r.picture { vec![] } else { r.boxes.clone() }
        }
        Part::Row(r) => r.r().cells.iter().flat_map(|c| c.r().boxes.clone()).collect(),
        Part::Table(t) => {
            let t = t.r();
            if t.slots.as_ref().is_some_and(|s| !s.is_empty()) { vec![] } else { t.rows.iter().flat_map(|r| r.r().cells.iter().flat_map(|c| c.r().boxes.clone()).collect::<Vec<_>>()).collect() }
        }
    };
    if boxes.is_empty() || !boxes.iter().all(|b| truthy(b.r().cell())) {
        return None;
    }
    let mut lines: IndexMap<u64, Vec<Bx>> = IndexMap::default();
    for b in &boxes {
        lines.entry(b.line_id()).or_default().push(b.clone());
    }
    let number = |b: &Bx| b.r().words.iter().all(|w| yes(w.r().raw.as_ref().unwrap().r().line_number));
    // the line's run on the grid, with its number before it or not
    let one_line = |bs: &Vec<Bx>| {
        bs.len() == 1 && !number(&bs[0])
            || bs.len() == 2 && number(py::min_by_key(bs.iter(), |b| b.x()).unwrap()) && !number(py::max_by_key(bs.iter(), |b| b.x()).unwrap())
    };
    if !lines.values().all(one_line) {
        return None;
    }
    Some(boxes)
}

/// {index of the first part: (index of the last, boxes)}: consecutive parts in the reading order that are lines of one
/// listing - text set on a grid of the same cell (listing), where stream goes straight on from the one to the next, and
/// the next stands below it, with no image in between: a listing's closing brace that stands to the left of the line
/// above it is a block of its own (»}« under »// expensive«). They are written as one code block when the grid says
/// something: when a line has two words on it, with spaces between them (code). A line of words in typewriter type
/// alone, each on its own line - web addresses, a logo (»AItonomyFoundation«) - is written as the lines it is.
fn listings(parts: &[Part], images: &[(usize, K4, bool)]) -> HashMap<usize, (usize, Vec<Bx>)> {
    let mut out: HashMap<usize, (usize, Vec<Bx>)> = HashMap::default();
    let mut i = 0;
    while i < parts.len() {
        let Some(mut boxes) = listing(&parts[i]) else {
            i += 1;
            continue;
        };
        let mut j = i;
        while j + 1 < parts.len() {
            let Some(more) = listing(&parts[j + 1]) else { break };
            if more[0].r().cell() != boxes[0].r().cell() || images.iter().any(|(k, _, _)| j < *k && *k <= j + 1) {
                break;
            }
            let last = boxes.iter().flat_map(|b| b.r().words.iter().map(|w| w.r().soi).collect::<Vec<_>>()).max().unwrap();
            let first = more.iter().flat_map(|b| b.r().words.iter().map(|w| w.r().soi).collect::<Vec<_>>()).min().unwrap();
            if first != last + 1 || py::max_of(more.iter().map(|b| b.baseline())) >= py::min_of(boxes.iter().map(|b| b.baseline())) {
                break;
            }
            boxes.extend(more);
            j += 1;
        }
        if boxes.iter().any(|b| b.r().words.iter().filter(|w| {
            let raw = w.r().raw.clone().unwrap();
            let raw = raw.r();
            !yes(raw.line_number) && !yes(raw.mark)
        }).count() >= 2) {
            out.insert(i, (j, boxes));
        }
        i = j + 1;
    }
    out
}

/// `html.unescape` of written text: its &amp;, &lt; and &gt; back as &, < and >.
fn unescape(t: &str) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(k) = rest.find('&') {
        out += &rest[..k];
        let tail = &rest[k..];
        let (s, n) = if tail.starts_with("&amp;") { ("&", 5) } else if tail.starts_with("&lt;") { ("<", 4) } else if tail.starts_with("&gt;") { (">", 4) } else { ("&", 1) };
        out += s;
        rest = &tail[n..];
    }
    out + rest
}

/// Text set on a grid is written on its grid: a code block, <pre>, a line for each visual line, and each word in its
/// cell - as many spaces before it as there are empty cells, counted from the leftmost word's start - and an empty line
/// where the page leaves a line of the listing empty (between the functions of Listing 1). The spaces are what the page
/// has, not an indentation read into it. A line's number in another font, or off the grid, and a callout stand in the
/// cell nearest their start, at least a space from the words beside them.
fn code(boxes: &[Bx]) -> Code {
    let mut lines: IndexMap<u64, Vec<Wd>> = IndexMap::default();
    for b in boxes {
        let ws: Vec<Wd> = b.r().words.iter().filter(|w| !text_of(&w.r(), false, false).is_empty()).cloned().collect();
        lines.entry(b.line_id()).or_default().extend(ws);
    }
    let raw = |w: &Wd| w.r().raw.clone().unwrap();
    let off = |w: &Wd| { let r = raw(w); let r = r.r(); yes(r.line_number) || yes(r.mark) };
    let grid: Vec<Wd> = lines.values().flat_map(|ws| ws.iter().filter(|w| !off(w)).cloned().collect::<Vec<_>>()).collect();
    let cell = py::median(grid.iter().map(|w| raw(w).r().cell.unwrap()));
    let x0 = py::min_of(grid.iter().map(|w| raw(w).r().start.unwrap()));
    // the line's height is its own words', not the visual line's: the listing beside it can share the visual line (»}«
    // of the right listing 6.7 pt above »14  #@ decreases i« of the left one)
    let height = |ws: &[Wd]| py::median(ws.iter().map(|w| w.r().y));
    let ordered = py::sorted_by_key(lines.into_values(), |ws| -height(ws));
    let steps: Vec<f64> = ordered.windows(2).map(|p| height(&p[0]) - height(&p[1])).collect();
    // the listing's line spacing
    let pos: Vec<f64> = steps.iter().copied().filter(|&s| s > 0.0).collect();
    let unit = if pos.is_empty() { None } else { Some(py::min_of(pos)) };
    let mut placed: Vec<Vec<(i64, String)>> = vec![];
    let mut marks: Vec<HiddenText> = vec![];
    for (n, ws) in ordered.iter().enumerate() {
        if let Some(u) = unit.filter(|_| n > 0) {
            // the listing's empty lines
            for _ in 0..(py::round(steps[n - 1] / u) - 1).max(0) {
                placed.push(vec![]);
            }
        }
        let mut row: Vec<(i64, String)> = vec![];
        let (mut end, mut before): (Option<i64>, Option<Wd>) = (None, None);
        for w in py::sorted_by_key(ws.iter().cloned(), |w| raw(w).r().start.unwrap()) {
            let mut c = py::round((raw(&w).r().start.unwrap() - x0) / cell);
            if let Some(e) = end {
                c = c.max(if !off(&w) && !off(before.as_ref().unwrap()) { e } else { e + 1 });
            }
            // counted in the page's characters, not in HTML's
            let t = unescape(&text_of(&w.r(), false, true));
            end = Some(c + py::len(&t) as i64);
            row.push((c, t));
            let r = raw(&w);
            marks.extend(r.r().hidden_before.clone().unwrap_or_default());
            marks.extend(r.r().hidden_after.clone().unwrap_or_default());
            before = Some(w);
        }
        placed.push(row);
    }
    let left = placed.iter().filter(|r| !r.is_empty()).map(|r| r[0].0).min().unwrap();
    let out: Vec<String> = placed.iter().map(|row| {
        let mut t = String::new();
        for (c, s) in row {
            let pad = c - left - py::len(&t) as i64;
            t += &" ".repeat(pad.max(0) as usize);
            t += s;
        }
        t
    }).collect();
    Code { lines: out, marks }
}
