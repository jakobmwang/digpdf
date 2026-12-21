//! The boxes that are not read as they stand (steps 7a-7c): math built in two dimensions in a line (built,
//! fraction_bars, built_boxes), rows of text and formula (formula_rows), and lines with glyphs that cannot be read
//! (mark_garbled).
use crate::boundaries::numeric;
use crate::drawing::{Rule, DRAWN_BULLET, IMAGE_WORD};
use crate::frame::{han, script};
use crate::geometry::overlaps;
use crate::glyphs::face;
use crate::hidden::WIDE;
use crate::layout::{math_word, Box_, Ln, Wd, Word};
use crate::py;
use crate::unicode;
use crate::maps::{HashMap, HashSet};

/// glyphs that say something about two sides: a formula, not an expression in a cell
pub const RELATION: &str = crate::boundaries::RELATION;

/// The words of the lines that stand in math built in two dimensions (their stream order indices): a line's words that
/// stream writes one after the other are a run, and two of them with words between them in stream are one run when all
/// of those stand between the two across and less than WIDE line heights above or below the line - pieces on lines of
/// their own, a numerator or denominator, the limit of a sum, the bound of an integral, written where they are built.
/// Such a run is not read as it stands: »所以 𝑓(𝑥) = ∫ 𝑥 0 𝑒 cos 𝑡 𝑑𝑡 是奇函数«, the bound »0« under the line. Where stream
/// goes elsewhere between two words of a visual line - down the rest of a layout column - the run ends: the sentence in
/// the right column beside a formula in the left is not built.
pub fn built(lines: &[Ln]) -> HashSet<usize> {
    let mut at: HashMap<usize, (Wd, u64)> = HashMap::default();
    for l in lines {
        let lr = l.r();
        for w in &lr.words {
            at.insert(w.r().soi, (w.clone(), lr.id));
        }
    }
    let mut out = HashSet::default();
    for l in lines {
        let lr = l.r();
        let mut ws = lr.words.clone();
        ws.sort_by_key(|w| w.r().soi);
        let mut run: Vec<Wd> = ws.first().cloned().into_iter().collect();
        let mut pieces = false;
        for (a, c) in ws.iter().zip(ws.iter().skip(1)) {
            let (ar, cr) = (a.r(), c.r());
            let between: Vec<&(Wd, u64)> = (ar.soi + 1..cr.soi).filter_map(|s| at.get(&s)).collect();
            let reach = py::max(ar.lh, cr.lh);
            let all_between = between.iter().all(|(w, _)| {
                let w = w.r();
                py::min(ar.x, cr.x) - reach <= w.x && w.r <= py::max(ar.r, cr.r) + reach && (w.y - lr.baseline()).abs() < WIDE * reach
            });
            if !between.is_empty() && !all_between {
                if pieces {
                    out.extend(run.iter().map(|w| w.r().soi));
                }
                run = vec![];
                pieces = false;
            } else if between.iter().any(|(_, m)| *m != lr.id) {
                pieces = true;
            }
            run.push(c.clone());
        }
        if pieces {
            out.extend(run.iter().map(|w| w.r().soi));
        }
    }
    out
}

/// The drawn bars of fractions (y, x0, x1): a drawn horizontal rule with a glyph standing right on it and one right
/// under it, each at most its own height from it, its middle over the rule - a numerator over a denominator, a radical
/// over its root: »𝑏 = 1/2022«.
pub fn fraction_bars(words: &[Wd], horizontals: &[Rule]) -> Vec<Rule> {
    let on = |w: &Word, y: f64, x0: f64, x1: f64, above: bool| {
        let Some(k) = w.raw.as_ref().and_then(|r| r.r().box_) else { return false };
        let mid = (k.0 + k.2) / 2.0;
        if !(x0 <= mid && mid <= x1) {
            return false;
        }
        let d = if above { k.1 - y } else { y - k.3 };
        0.0 <= d && d <= w.lh
    };
    horizontals.iter().copied().filter(|&(y, x0, x1)| {
        words.iter().any(|w| on(&w.r(), y, x0, x1, true)) && words.iter().any(|w| on(&w.r(), y, x0, x1, false))
    }).collect()
}

/// The box has letters of Chinese, Japanese or Korean (HAN) in it that are a sentence's: math is set in Latin and Greek
/// letters and signs, never in these scripts. A word of two of their letters or more is a sentence's, and so is a
/// letter set in the box's run with math at a word's space: »即 𝑓(𝑥) = arctan 𝑥 − 𝑥, 故«. A Chinese word is a glyph or
/// two where a Latin one is a handful, so a sentence with math in it has more glyphs of math than of words: »8. 若函数
/// 𝑓(𝑥) = 𝑥 3 + 2𝑎𝑥 2 + 𝑎 2 𝑥 在 𝑥 = 1 处有极大值, 则实数 𝑎 的值为«. A formula sets a word of text apart from its math, with air on
/// both sides, and that word is a letter alone: »和« between the two halves of formula 2.2. Nor are the words that open
/// the box and end with »=«: they are the formula's label, as »CAP =« is (formulas_of) - »原式 = 1/2 ∫ …«.
pub fn han_letters(b: &Box_) -> bool {
    let is_han = |c: char| unicode::isalpha(c) && han(&script(&c.to_string()));
    let mut ws: Vec<Wd> = b.words.clone();
    let mut k = 0;
    while k < ws.len() && ws[k].r().text.chars().any(is_han) && !ws[k].r().text.ends_with('=') {
        k += 1;
    }
    if 0 < k && k < ws.len() && ws[k].r().text.ends_with('=') {
        ws = ws[k + 1..].to_vec();
    }
    if !ws.iter().any(|w| w.r().text.chars().any(is_han)) {
        return false;
    }
    let mut run = 0;
    for w in &ws {
        for c in w.r().text.chars().chain(std::iter::once(' ')) {
            run = if is_han(c) { run + 1 } else { 0 };
            if run >= 2 {
                return true;
            }
        }
    }
    ws.iter().any(|w| !w.r().text.chars().any(is_han))
}

/// The boxes of the lines that hold math not read as it stands (their ids): math built in two dimensions - a box whose
/// words stand in a run stream builds (built), or at whose words a fraction's bar stands (fraction_bars), in its band,
/// within a line's height of its words across - or math whose glyphs have no character: a glyph given a character of
/// the private use area, which means nothing outside its font, MathType's brackets and bars »« (»所以 |AB| = |AF| + |FB|
/// = …«).
pub fn built_boxes(lines: &[Ln], bars: &[Rule]) -> HashSet<u64> {
    let two = built(lines);
    let private = |w: &Word| w.text.chars().any(|c| unicode::category(c) == "Co" && !DRAWN_BULLET.contains(c) && !IMAGE_WORD.contains(c));
    let mut out = HashSet::default();
    for l in lines {
        for b in &l.r().boxes {
            let br = b.r();
            let (lh, x, r, top, base) = (br.lh(), br.x(), br.r(), br.top(), br.baseline());
            if br.built() || br.words.iter().any(|w| two.contains(&w.r().soi) || private(&w.r()))
                || bars.iter().any(|&(y, x0, x1)| base - lh <= y && y <= top + lh && overlaps(x - lh, r + lh, x0, x1)) {
                out.insert(br.id);
            }
        }
    }
    out
}

/// (7a) Rows with text and formula: a line with a label - a box without math, with letters, that ends with a colon
/// (»Momentpåvirkning:«) - and a box that is mostly math (math_word) and says something about two sides (RELATION: »M
/// ed ≔ …«, not »O(1)« or »5 × 10 −6« in a table), is a row whose math boxes are formulas (»<span data-visual …>
/// Momentpåvirkning:\tM ed ≔ …«). A math box takes the pieces that stand right above and below it - numerator and
/// denominator of a fraction on the line above and below, that are only math, stand within the box's width and come in
/// stream between the box and the line's next box - and they are read in stream order (formula_line). Lines that become
/// empty are no longer lines.
pub fn formula_rows(lines: &mut Vec<Ln>, bars: &[Rule]) {
    let two = built_boxes(lines, bars);
    let chars = |b: &Box_, f: &dyn Fn(&Word) -> bool| -> usize {
        b.words.iter().filter(|w| f(&w.r())).map(|w| py::len(&w.r().text)).sum()
    };
    // Mostly math, and at least one variable or number - a bullet in CMSY is not a formula - and not a sentence whose
    // math stands on its line (han_letters, built_boxes): »8. 若函数 𝑓(𝑥) = … 在 𝑥 = 1 处有极大值, …« on a visual line with
    // »[答案]:B [解析]:« in the other layout column.
    let mat = |b: &Box_| {
        2 * chars(b, &math_word) >= chars(b, &|_| true)
            && b.words.iter().any(|w| { let w = w.r(); math_word(&w) && w.text.chars().any(unicode::isalnum) })
            && !(han_letters(b) && !two.contains(&b.id))
    };
    let statement = |b: &Box_| b.words.iter().any(|w| w.r().text.chars().any(|c| RELATION.contains(c)));
    let label = |b: &Box_| {
        !b.words.iter().any(|w| math_word(&w.r()))
            && b.words.iter().map(|w| w.r().text.chars().filter(|&c| unicode::isalpha(c)).count()).sum::<usize>() >= 2
            && b.words.last().unwrap().r().text.ends_with(':')
    };
    let idx: HashMap<u64, usize> = lines.iter().enumerate().map(|(i, l)| (l.id(), i)).collect();
    for l in lines.iter() {
        let boxes = l.r().boxes.clone();
        if !(boxes.iter().any(|b| label(&b.r())) && boxes.iter().any(|b| { let b = b.r(); mat(&b) && statement(&b) })) {
            continue;
        }
        let mut ordered = boxes.clone();
        ordered.sort_by_key(|b| b.r().soi());
        for j in 0..ordered.len() {
            let b = ordered[j].clone();
            if label(&b.r()) || !mat(&b.r()) {
                continue;
            }
            b.w().formula_box = true;
            let following = if j + 1 < ordered.len() { ordered[j + 1].r().soi() as f64 } else { f64::INFINITY };
            let i = idx[&l.id()] as i64;
            for k in [i - 1, i + 1] {
                if !(0 <= k && (k as usize) < lines.len()) {
                    continue;
                }
                let n = lines[k as usize].clone();
                if (n.r().baseline() - l.r().baseline()).abs() > b.r().lh() {
                    continue;
                }
                let theirs = n.r().boxes.clone();
                for s_ in theirs {
                    let takes = {
                        let (sr, br) = (s_.r(), b.r());
                        let bsoi = br.soi() as f64;
                        sr.words.iter().all(|w| { let w = w.r(); math_word(&w) || numeric(&w) }) && overlaps(sr.x(), sr.r(), br.x(), br.r())
                            && sr.words.iter().all(|w| { let s = w.r().soi as f64; bsoi < s && s < following })
                    };
                    if takes {
                        let taken = s_.r().words.clone();
                        {
                            let mut bw = b.w();
                            bw.words.extend(taken.iter().cloned());
                            bw.words.sort_by(|a, c| a.r().x.partial_cmp(&c.r().x).unwrap_or(std::cmp::Ordering::Equal));
                        }
                        let mut nw = n.w();
                        let at = nw.boxes.iter().position(|x| x.id() == s_.id()).expect("the record is not in the list");
                        nw.boxes.remove(at);
                        let ids: HashSet<u64> = taken.iter().map(|w| w.id()).collect();
                        nw.words.retain(|w| !ids.contains(&w.id()));
                    }
                }
            }
        }
    }
    lines.retain(|l| !l.r().boxes.is_empty());
}

/// A letter of Hangul that Korean is not written with. Korean is written in the 2,350 syllables and the letters of KS X
/// 1001 - the Hangul of EUC-KR - and a syllable outside them stands in no Korean word. A text layer that reads the
/// bytes of another encoding as Hangul gives syllables at random among all 11,172 of Unicode: »튪컅·ퟛ뫏« for the heading
/// of a Chinese newspaper set in GBK, three in four of them outside, where a Korean document has none.
pub fn unwritten(c: char) -> bool {
    if !unicode::isalpha(c) || script(&c.to_string()) != "HANGUL" {
        return false;
    }
    crate::euckr::WRITTEN.binary_search(&(c as u32)).is_err()
}

/// (7c) Lines with glyphs that cannot be read as they stand: a word with a letter of a script without upper and lower
/// case that the page does not write in (foreign_letters) on a line whose other letters have upper and lower case -
/// Cambria Math glyphs that the text layer has turned into Syriac and Tamil letters in the middle of a Danish sentence
/// (»De angivne oedometermoduler, ݋ܧ݁݀, er fastlagt …«) - and a Latin letter left in a font that calls itself a symbol
/// font. A symbol font whose signs are known has its codes read as the signs it shows (glyphs::symbol_sign): »φ« where
/// the file says »j«, same page, and no Latin letter is left. A Latin letter that is left is in a symbol font whose
/// signs are not known, or is a glyph's number in a composite font: »c« for the χ of Euclid Symbol. Greek and the
/// mathematical letters (𝐵, ℓ, µ) have upper and lower case and stand in a sentence as they are. A script the page
/// writes in stands beside Latin as it is: »ＴＥＬ 03-3348-8117« and »問合せ先責任者 …«, »101kPa« in a Chinese sentence, a Latin
/// name in an Arabic one. The whole line stands in a region, also a row in a table.
///
/// And a word of which at least half the glyphs have no character (U+FFFD, step 1): a font without a map from its
/// glyphs to characters - or a character no text is written with (unwritten): bytes of another encoding read as Hangul
/// (»튪컅·ퟛ뫏«). Its box stands in a region, not the whole visual line: the line goes across the layout columns of a
/// timeline, where one column has »o\u{fffd}shore« - and a word with one glyph without character, a ligature without a
/// map, can be read: »o\u{fffd}shore«, »Insu\u{fffd}sant«. A single glyph without character is a sign, not text that
/// cannot be read: the envelope after an author's name, the icons before »Project« and »GitHub«, a large bracket in a
/// font that does not call itself math. Not in a math font, where it is a piece of a formula, TeX's large brackets in
/// CMEX10, and the formula is read as a formula (formulas_of).
///
/// And a word in a font whose text layer gives its glyphs out of the order of their script (unordered_fonts):
/// »िथष्ट्रीय सथंख्ययकी«.
///
/// And a word with a glyph whose shape is another character's than the one the text layer gives it (glyphs_unlike): its
/// letters are valid, so nothing else shows that they are not what the page shows - »28 8C« for »28 °C«, »GoÈbel« for
/// »Göbel«. Its box stands in a region, as a word without characters does. A glyph whose shape is clearly one character
/// is that character (glyphs_unlike), and the word is judged as it is written: »28 °C« stands as text.
pub fn mark_garbled(lines: &[Ln]) {
    let with_case = |c: char| unicode::isalpha(c) && matches!(unicode::category(c), "Lu" | "Ll");
    let symbol = |w: &Word| unicode::lower(&face(Some(&w.font))).contains("symbol") && w.text.chars().any(|c| c.is_ascii() && unicode::isalpha(c));
    // a glyph its name says is that character (named_char)
    let written = |w: &Word| -> String {
        w.raw.as_ref().and_then(|r| r.r().shown.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| w.text.clone())
    };
    let flag = |w: &Word, f: fn(&crate::records::RawWord) -> Option<bool>| w.raw.as_ref().is_some_and(|r| f(&r.r()) == Some(true));
    for l in lines {
        let lr = l.r();
        let foreign_on_cased = lr.words.iter().any(|w| {
            let wr = w.r();
            flag(&wr, |r| r.foreign) && lr.words.iter().filter(|v| v.id() != w.id()).any(|v| v.r().text.chars().any(with_case))
                || symbol(&wr)
        });
        if !foreign_on_cased {
            for b in &lr.boxes {
                let garbled = b.r().words.iter().any(|w| {
                    let w = w.r();
                    let t = written(&w);
                    let n = py::len(&t);
                    n > 1 && 2 * t.chars().filter(|&c| c == '\u{fffd}' || unwritten(c)).count() >= n && !math_word(&w)
                        || flag(&w, |r| r.unlike) || flag(&w, |r| r.unordered)
                });
                if garbled {
                    b.w().garbled = true;
                }
            }
            continue;
        }
        for b in &lr.boxes {
            b.w().garbled = true;
        }
    }
}
