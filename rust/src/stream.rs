//! Words in stream: pdfium's glyphs read into words (words_in_stream), and its steps - text drawn twice
//! read once (read_once), fonts that give their codes (coded_fonts), ... - with the small measures they share.
use crate::glyphs::{face, BOLD, NOISE};
use crate::hidden::WIDE;
use crate::py;
use crate::records::{Glyph, G};
use crate::unicode;
use crate::maps::IndexMap;
use crate::maps::{HashMap, HashSet};

/// TeX's math fonts, and fonts that say so in the name.
pub fn math_font() -> &'static regex::Regex {
    static R_: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R_.get_or_init(|| regex::Regex::new(r"(?i)^(CMMI|CMSY|CMEX|MSAM|MSBM)|MATH").unwrap())
}

/// `ch.c.isspace()`
pub fn space(g: &Glyph) -> bool {
    unicode::str_isspace(g.ch())
}

pub fn twin_key(ch: &Glyph) -> (String, Option<usize>, i64, i64) {
    let s = ch.size.unwrap();
    (ch.ch().to_string(), ch.face, (ch.l.unwrap() / s).floor() as i64, (ch.b.unwrap() / s).floor() as i64)
}

pub fn box_area(ch: &Glyph) -> f64 {
    (ch.r.unwrap() - ch.l.unwrap()) * (ch.t.unwrap() - ch.b.unwrap())
}

pub type Step = (f64, f64, G);

pub fn steps_agreeing(ds: &[Step], es: &[Step], tol: f64) -> Vec<Step> {
    ds.iter().filter(|d| es.iter().any(|e| (d.0 - e.0).abs() <= tol && (d.1 - e.1).abs() <= tol)).cloned().collect()
}

pub fn blank_at(n_: i64, chars: &[G]) -> bool {
    n_ < 0 || n_ >= chars.len() as i64 || space(&chars[n_ as usize].r())
}

pub fn close_run(run: &[usize], gone: &mut HashSet<usize>, chars: &[G]) {
    if run.len() >= 2 && blank_at(run[0] as i64 - 1, chars) && blank_at(*run.last().unwrap() as i64 + 1, chars) {
        gone.extend(run[0]..*run.last().unwrap() + 1);
    }
}

pub fn no_character(g: &Glyph) -> bool {
    g.c.as_deref() == Some("\u{fffd}") && g.shown.is_none()
}

pub fn mostly_characters(w: Option<&[G]>) -> bool {
    match w {
        None => true,
        Some(w) => 2 * w.iter().filter(|g| no_character(&g.r())).count() < w.len(),
    }
}

fn hidden_set(g: &Glyph) -> bool {
    g.hidden.is_some_and(|h| !h.is_empty())
}

/// The glyphs without the copies of text drawn again over itself.
pub fn read_once(chars: Vec<G>) -> Vec<G> {
    // text drawn again over itself is read once: bold made by drawing a line three times, each a fraction of a point
    // from the last (»Looks Looks like like we're we're«), a whole table drawn twice (»Smith Smith et et al. al.«). A
    // copy is drawn by text objects each of whose glyphs is drawn over a twin drawn before it by another text object -
    // the same glyph: the same character in the same font and size, its ink box as wide and as high (to NOISE), the one
    // box over more than half of the other and the other over more than half of the one. It is a run of such glyphs,
    // two or more, that stream writes one after the other - with no other glyph between, spaces aside - all moved by
    // the same step from their twins, the way a line drawn again is moved, and that stands as whole words: a space, a
    // line's end or nothing before it and after it. The copy is read nowhere, its spaces with it; of a twin hidden and
    // one that can be seen, the one that can be seen is read (hidden_glyphs). A line drawn twice in two cuts into text
    // objects - »1« ».« »01« over »1.01« - is read once. Not a text object only some of whose glyphs lie on twins: two
    // hidden copies of a paragraph half a line apart, whose tall letters overlap and short ones do not, a label in
    // French over its English twin, »2,5°C« over »2.5°C«; not a piece of a word - »45« of »A．45、44« over a number of a
    // copy cut otherwise; not a glyph alone on its twin - the pieces of »:=« or of a tall bracket stacked; and not two
    // glyphs the text layer gives one character (an Indic font's pieces both read »क«, of two sizes). pdfium reads a
    // copy once itself only where it stands closer than pdfium's own measure, which it takes from the font size without
    // the matrix the size is drawn in (»Yahoo!« set at 1 pt, drawn at 20). The glyphs of an OCR layer draw nothing
    // (is_drawn)
    let mut seen: HashMap<(String, Option<usize>, i64, i64), Vec<G>> = HashMap::default();
    let mut steps: HashMap<usize, Vec<Step>> = HashMap::default();
    for (n_, g) in chars.iter().enumerate() {
        let ch = g.r();
        if ch.l.is_none() || space(&ch) || ch.ch() == "\u{fffd}" || ch.drawn != Some(true) || ch.obj.is_none() || ch.face.is_none()
            || ch.size.unwrap() <= 0.0 || box_area(&ch) <= 0.0
            || py::max(ch.r.unwrap() - ch.l.unwrap(), ch.t.unwrap() - ch.b.unwrap()) > WIDE * ch.size.unwrap() {
            continue;
        }
        let (c, f, kx, ky) = twin_key(&ch);
        let tol = NOISE * ch.size.unwrap();
        let (cl, cr, cb, ct) = (ch.l.unwrap(), ch.r.unwrap(), ch.b.unwrap(), ch.t.unwrap());
        for dx in [-1, 0, 1] {
            for dy in [-1, 0, 1] {
                for og in seen.get(&(c.clone(), f, kx + dx, ky + dy)).map(|v| v.as_slice()).unwrap_or(&[]) {
                    let o = og.r();
                    let (ol, or, ob, ot) = (o.l.unwrap(), o.r.unwrap(), o.b.unwrap(), o.t.unwrap());
                    if o.obj == ch.obj || (o.size.unwrap() - ch.size.unwrap()).abs() > tol || hidden_set(&o) && !hidden_set(&ch)
                        || ((or - ol) - (cr - cl)).abs() > tol || ((ot - ob) - (ct - cb)).abs() > tol {
                        continue;
                    }
                    let common = py::max(0.0, py::min(cr, or) - py::max(cl, ol)) * py::max(0.0, py::min(ct, ot) - py::max(cb, ob));
                    if 2.0 * common > box_area(&ch) && 2.0 * common > box_area(&o) {
                        steps.entry(n_).or_default().push((ch.ox.unwrap() - o.ox.unwrap(), ch.oy.unwrap() - o.oy.unwrap(), og.clone()));
                    }
                }
            }
        }
        seen.entry((c, f, kx, ky)).or_default().push(g.clone());
    }
    let mut drawn: IndexMap<usize, Vec<usize>> = IndexMap::default();
    for (n_, g) in chars.iter().enumerate() {
        let ch = g.r();
        if ch.l.is_some() && !space(&ch) && ch.drawn == Some(true) && ch.obj.is_some() {
            drawn.entry(ch.obj.unwrap()).or_default().push(n_);
        }
    }
    let twinned: HashSet<usize> = drawn.iter().filter(|(_, ns)| ns.iter().all(|n_| steps.contains_key(n_))).map(|(k, _)| *k).collect();
    let mut gone: HashSet<usize> = HashSet::default();
    let mut run: Vec<usize> = vec![];
    let mut shared: Vec<Step> = vec![];
    for (n_, g) in chars.iter().enumerate() {
        let (sp, nl, obj, size) = {
            let ch = g.r();
            (space(&ch), ch.ch() == "\r" || ch.ch() == "\n", ch.obj, ch.size)
        };
        if sp && !nl && !run.is_empty() {
            continue;
        }
        let tw = obj.is_some_and(|o| twinned.contains(&o));
        if tw && steps.contains_key(&n_) {
            let mut mine = if !run.is_empty() { steps_agreeing(&shared, &steps[&n_], NOISE * size.unwrap()) } else { steps[&n_].clone() };
            if !run.is_empty() && mine.is_empty() {
                close_run(&run, &mut gone, &chars);
                run = vec![];
                mine = steps[&n_].clone();
            }
            run.push(n_);
            shared = mine;
            continue;
        }
        if tw && !run.is_empty() {
            continue; // a glyph of a twinned object that draws nothing
        }
        close_run(&run, &mut gone, &chars);
        run = vec![];
        shared = vec![];
    }
    close_run(&run, &mut gone, &chars);
    // a copy drawn off its twin widens its strokes: the twin read is bold (looks), as »Yahoo!« and »Looks like we're on
    // a role...« are drawn bold in a face that has no bold. A copy drawn where its twin is drawn widens nothing, nor
    // does one that cannot be seen
    for &n_ in &gone {
        let (hid, size) = {
            let ch = chars[n_].r();
            (hidden_set(&ch), ch.size)
        };
        if hid {
            continue;
        }
        for (dx, dy, twin) in steps.get(&n_).map(|v| v.as_slice()).unwrap_or(&[]) {
            if py::hypot(*dx, *dy) > NOISE * size.unwrap() {
                twin.w().look |= BOLD;
            }
        }
    }
    if !gone.is_empty() {
        return chars.into_iter().enumerate().filter(|(n_, _)| !gone.contains(n_)).map(|(_, g)| g).collect();
    }
    chars
}

/// The glyphs pdfium has no map for, in a font that gives control characters, without a character.
pub fn coded_fonts(chars: &[G]) {
    // a font that gives control characters lacks a map from its glyphs to characters, and then its printable codes can
    // be glyph codes too: »!��"« and »>?@ABC�DECFBGE«. In such a font, a glyph pdfium says has no valid map
    // (FPDFText_HasUnicodeMapError) has no character either. Not in other fonts: pdfium sets the flag on the right
    // letters of a chart's labels. And not in a math font, whose codes are the pieces of its formulas, read as formulas
    // (formulas_of): TeX's CMEX10 gives its large brackets as control characters and its integral as »R«
    let coded: HashSet<Option<usize>> = chars.iter().filter(|g| {
        let ch = g.r();
        ch.l.is_some() && ch.ch() == "\u{fffd}"
    }).map(|g| g.r().face).collect();
    for g in chars {
        let hit = {
            let ch = g.r();
            ch.l.is_some() && ch.unmapped == Some(true) && coded.contains(&ch.face) && !space(&ch)
                && !math_font().is_match(&face(ch.font.as_deref())) && !math_font().is_match(ch.family.as_deref().unwrap_or(""))
        };
        if hit {
            g.w().c = Some("\u{fffd}".into());
        }
    }
}

/// What shapes_read asks the page: glyphs_unlike in a copy of the process.
pub type Unlike<'a> = &'a dyn Fn(&IndexMap<crate::shapes::AskKey, (String, Vec<i64>)>) -> IndexMap<crate::shapes::AskKey, Option<String>>;

/// pdfium's guesses and the glyphs without a character, read by their shape where it is clearly one character
/// (unlike).
pub fn shapes_read(chars: &[G], unlike: Option<Unlike>) {
    // a glyph pdfium has no map for and that nothing names is pdfium's guess: where its shape is another character's
    // than the one it is given, the text layer does not say what the page shows (glyphs_unlike) - »28 8C« for »28 °C«,
    // »GoÈbel« for »Göbel«. Where its shape is clearly one character, it is that character, written as a name is
    // (named_char), and the layout is read on its code: »K1« is »K+«, while »n 5 9« for »n = 9« stays marked, its »=«
    // too like »≈« to tell. So is a glyph without a character, where its shape is clearly one (»(�4.0 mmol/L« is »(<4.0
    // mmol/L«) - where it is a sign among text: the glyphs beside it in its word have characters (»Na�/H�«, »1�g/ml«),
    // or it is a word of its own between words of which fewer than half the glyphs have none (»P � 0.05«,
    // mark_garbled). A glyph without a character beside another is a letter of a font without a map, and reading it by
    // its shape would be reading the page: »l« is no »1« there (whose spaces are glyphs too, so »usefulness:The« is one
    // word). Only a glyph that draws on the page: an OCR layer's invisible text has no shape to hold against anything
    let Some(unlike) = unlike else { return };
    let mut asked: IndexMap<crate::shapes::AskKey, (String, Vec<i64>)> = IndexMap::default();
    let mut words: Vec<Vec<G>> = vec![vec![]];
    let mut read: HashSet<i64> = HashSet::default();
    for g in chars {
        let ch = g.r();
        if ch.l.is_some() && !space(&ch) && ch.r#gen != Some(true) {
            words.last_mut().unwrap().push(g.clone());
        } else if !words.last().unwrap().is_empty() {
            words.push(vec![]);
        }
    }
    let words: Vec<Vec<G>> = words.into_iter().filter(|w| !w.is_empty()).collect();
    for (k, w) in words.iter().enumerate() {
        if w.len() == 1 {
            let before = if k > 0 { Some(words[k - 1].as_slice()) } else { None };
            let after = if k + 1 < words.len() { Some(words[k + 1].as_slice()) } else { None };
            if no_character(&w[0].r()) && mostly_characters(before) && mostly_characters(after) {
                read.insert(w[0].r().i.unwrap());
            }
            continue;
        }
        for (j, g) in w.iter().enumerate() {
            if no_character(&g.r()) && !(j > 0 && no_character(&w[j - 1].r())) && !(j + 1 < w.len() && no_character(&w[j + 1].r())) {
                read.insert(g.r().i.unwrap());
            }
        }
    }
    for g in chars {
        let ch = g.r();
        if !(ch.l.is_some() && ch.shown.is_none() && ch.r#gen != Some(true) && ch.drawn == Some(true) && !hidden_set(&ch)) {
            continue;
        }
        if ch.unmapped == Some(true) && !space(&ch) && ch.ch() != "\u{fffd}" && py::len(ch.ch()) == 1 {
            asked.entry((ch.face, ch.ch().to_string(), None)).or_insert_with(|| (ch.ch().to_string(), vec![])).1.push(ch.i.unwrap());
        } else if ch.ch() == "\u{fffd}" && read.contains(&ch.i.unwrap()) {
            asked.entry((ch.face, "\u{fffd}".into(), ch.code)).or_insert_with(|| ("\u{fffd}".into(), vec![])).1.push(ch.i.unwrap());
        }
    }
    if !asked.is_empty() {
        // the glyphs asked about: a »T« the font maps is not pdfium's guess
        let mut said: HashMap<i64, Option<String>> = HashMap::default();
        for (key, c) in unlike(&asked) {
            for &i in &asked[&key].1 {
                said.insert(i, c.clone());
            }
        }
        for g in chars {
            let i = {
                let ch = g.r();
                if ch.l.is_none() { continue }
                ch.i
            };
            let Some(s) = i.and_then(|i| said.get(&i)) else { continue };
            match s {
                Some(c) if !c.is_empty() => g.w().shown = Some(c.clone()),
                _ => g.w().unlike = Some(true),
            }
        }
    }
}
