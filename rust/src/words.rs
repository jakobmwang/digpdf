//! The glyphs read into words (words_in_stream after reading_frame): the fonts set on a grid (grid_fonts), the
//! letter tracking of each line (line_tracking), and the words read from the glyphs (words_read).
use crate::frame::{in_square, reading_frame, reflect, script, wide, RTL, RTL_SCRIPTS, SPACELESS};
use crate::geometry::{angle, overlaps, rotate1, rotate_box, EDGE_NOISE};
use crate::glyphs::{face, glyphs_read, Own, BOLD, ITALIC, NOISE};
use crate::fonts::EM_UNIT;
use crate::hidden::{Ways, WIDE};
use crate::links::Link;
use crate::pdfium::TextPage;
use crate::pdfium_sys as R;
use crate::py;
use crate::records::{truthy, yes, Glyph, Inline, RawWord, Rec, Style, Styles, Value, F, G, W};
use crate::stream::{coded_fonts, math_font, read_once, shapes_read, space, Unlike};
use crate::unicode;
use crate::maps::IndexMap;
use std::collections::BTreeSet;
use crate::maps::{HashMap, HashSet};

/// glyphs every proportional font draws narrow, and BROAD glyphs it draws at least half as wide
pub const NARROW: &str = "iljI.,:;'!|";
/// again: a monospace font draws both alike
pub const BROAD: &str = "abdeghmnopquwABCDEFGHKLMNOPQRSTUVWXYZ0123456789";
/// x font size: a line whose median letter gap (beyond the font's advance) is at least this is letter-spaced
pub const TRACKED: f64 = 0.05;
/// x font size: the dots of a leader stand at one pitch but for the rounding of their places in the file. Of 3017 leaders
/// that begin clear of the word before them, the first step differs from the others by 0.006 in one, and by 0.001 or
/// less in the rest. A word's own full stop stands off it by 0.008 or more: »Digital Realty Trust, Inc. . . .«
const PITCH_NOISE: f64 = 0.007;

/// Four dots at xs, of which the last stands off the pitch of the three before it: an ellipsis and the full stop of its
/// sentence, and no leader. »for all k = 0, 1, 2 . . . .«, whose first three dots stand 4.80 apart and the last 5.28.
pub fn ellipsis_and_stop(xs: &[f64]) -> bool {
    let [a, b, c, d] = xs else { return false };
    let pitch = (c - a) / 2.0;
    ((b - a) - (c - b)).abs() <= EDGE_NOISE * pitch && ((d - c) - pitch).abs() > EDGE_NOISE * pitch
}
/// x font size: on a letter-spaced line, a space pdfium generated is a word space only if its gap exceeds the
/// tracking by this much
pub const WORD_GAP: f64 = 0.125;

/// A float as a key of a Python dict or set: 0.0 and -0.0 are one key there.
fn float_key(x: f64) -> u64 {
    (x + 0.0).to_bits()
}

/// `c in s` for a glyph's character c and a string of single characters s: c is one of them.
fn one_char_in(c: &str, s: &str) -> bool {
    py::len(c) == 1 && s.contains(c)
}

pub fn glyph_width(f: usize, c: &str, fonts: &IndexMap<usize, R::FPDF_FONT>, known: &mut HashMap<(usize, String), Option<f64>>,
                   width: &mut f32) -> Option<f64> {
    if let Some(w) = known.get(&(f, c.to_string())) {
        return *w;
    }
    let ch = c.chars().next();
    let w = if py::len(c) == 1 && (ch.unwrap() as u32) < 0x10000
        && unsafe { R::FPDFFont_GetGlyphWidth(fonts[&f], ch.unwrap() as u32, 10.0, width) } != 0 {
        Some(py::round_to(*width as f64, 6))
    } else {
        None
    };
    known.insert((f, c.to_string()), w);
    w
}

/// Each glyph marked where it is set in a monospace font (mono), and where in no proportional font (even).
pub fn grid_fonts(chars: &[G], fonts: &IndexMap<usize, R::FPDF_FONT>) {
    // a font set on a grid - monospace, typewriter type: every glyph has the same width, the font's own (pdfium's
    // widths, FPDFFont_GetGlyphWidth), and that is only evidence where the page shows a glyph a proportional font
    // always draws narrow (NARROW: »i«, »l«, ».«) beside one it always draws broad (BROAD: »m«, »o«, »A«, »0«): two
    // letters alone can share a width, »A« and »P« in Arial, »t« and »i« in Times Italic, and digits share one in most
    // fonts. Every glyph the font draws on the page counts, not only the letters, gathered by the font's name: a file
    // can set one face in several font objects, each with its own glyphs - SFTT0800's quote »'« stands in an object of
    // its own in one paper. A math font is no evidence: its glyph codes are pieces of formulas. And the glyphs as they
    // are drawn agree (the loose box: the advance, less than WIDE times apart): a font without widths of its own gets
    // one width for all from pdfium - 6.0 for every letter of a chart's DejaVuSans, whose »i« is drawn 1.37 pt wide and
    // »m« 4.28. Measured over the test documents: CMTT, SFTT, SFIT, t1xtt, Inconsolata, NimbusMonL, LMMono, plxMono,
    // Courier New, Consolas and DejaVuSansMono, and no other font. Only a glyph that is drawn (each word stretched to
    // the scan, at 5.5-6.2 pt per glyph) and that has a character (not U+FFFD)
    let mut seen: IndexMap<String, HashSet<String>> = IndexMap::default();
    let mut widths: HashMap<String, HashSet<Option<u64>>> = HashMap::default();
    let mut advances: HashMap<(String, u64), Vec<f64>> = HashMap::default();
    let mut width = 0f32;
    let mut known = HashMap::default();
    for g in chars {
        let ch = g.r();
        if ch.lh.is_some() && ch.face.is_some() && !space(&ch) && ch.ch() != "\u{fffd}" {
            let (name, c) = (face(ch.font.as_deref()), ch.ch());
            seen.entry(name.clone()).or_default().insert(c.to_string());
            let w = glyph_width(ch.face.unwrap(), c, fonts, &mut known, &mut width);
            widths.entry(name.clone()).or_default().insert(w.map(float_key));
            if ch.lr.unwrap() > ch.ll.unwrap() {
                advances.entry((name, float_key(ch.lh.unwrap()))).or_default().push(ch.lr.unwrap() - ch.ll.unwrap());
            }
        }
    }
    let mono: HashSet<&String> = seen.iter().filter(|(name, cs)| {
        let ws = &widths[*name];
        cs.iter().any(|c| one_char_in(c, NARROW)) && cs.iter().any(|c| one_char_in(c, BROAD)) && ws.len() == 1
            && !ws.contains(&None) && !math_font().is_match(name)
            && advances.iter().filter(|((g, _), _)| g == *name)
                .all(|(_, v)| py::max_of(v.iter().copied()) < WIDE * py::min_of(v.iter().copied()))
    }).map(|(name, _)| name).collect();
    // a font whose glyphs on the page have different widths is proportional; one that shows only glyphs of one width
    // without the evidence above says nothing either way: the »∗« a listing sets in SFTT0900, its only glyph on the
    // page, in the cell between »:=« and »,« of the listing in CMTT9. A word stands on a grid when none of its glyphs
    // is in a proportional font and one is in a monospace font (»∗,«)
    let proportional: HashSet<&String> = seen.keys().filter(|name| widths[*name].iter().filter(|w| w.is_some()).count() > 1).collect();
    for g in chars {
        let mut ch = g.w();
        if ch.lh.is_some() {
            let shown = ch.face.is_some() && yes(ch.drawn) && ch.ch() != "\u{fffd}";
            let f = face(ch.font.as_deref());
            ch.mono = Some(shown && mono.contains(&f));
            ch.even = Some(shown && !proportional.contains(&f));
        }
    }
}

/// Each glyph marked with its line's letter tracking, and where the line is spaced out letter by letter.
pub fn line_tracking(chars: &[G]) {
    // pdfium lines -> letter tracking per line
    let mut lines: Vec<Vec<G>> = vec![vec![]];
    for g in chars {
        lines.last_mut().unwrap().push(g.clone());
        let ch = g.r();
        if "\r\n".contains(ch.ch()) || yes(ch.bind) {
            lines.push(vec![]);
        }
    }
    // A line whose glyphs each stand alone, between spaces pdfium generated, at a common air less than a word space is
    // a word spaced out letter by letter: pdfium writes a space after each letter of »B U C H W E R T« and »F A I R V A
    // L U E«, the heads of a table set with 0.11 em between their letters, and that air is the line's tracking. Only a
    // space whose air is a word space above it breaks (see the generated spaces below)
    for ln in &lines {
        // the glyphs, by their place in the line
        let glyphs: Vec<usize> = (0..ln.len()).filter(|&k| {
            let ch = ln[k].r();
            ch.lh.is_some() && !space(&ch) && ch.lh.unwrap() > 0.0
        }).collect();
        // The tracking is the letters': the air between two full stops is the air of a leader's dots, which stand at
        // their own spacing between an item and its value (layout::without_dots) - the dots after »Net Sales« made
        // their line letter-spaced at their 0.2 em, and the space between the label's words, under that tracking and a
        // word space more, was none: »NetSales«, »Costofproductssold«
        let (mut gaps, mut alone) = (vec![], vec![]);
        for (&a, &b2) in glyphs.iter().zip(glyphs.iter().skip(1)) {
            let between = &ln[a + 1..b2];
            let (ga, gb) = (ln[a].r(), ln[b2].r());
            if ga.ch() == "." && gb.ch() == "." {
                continue;
            }
            let air = (gb.ll.unwrap() - ga.lr.unwrap()) / ga.lh.unwrap();
            if !between.iter().any(|m| space(&m.r())) {
                gaps.push(air);
            } else if between.iter().all(|m| space(&m.r()) && yes(m.r().r#gen)) {
                alone.push(air);
            }
        }
        let mut tracking = if gaps.is_empty() { 0.0 } else { py::median(gaps.iter().copied()) };
        // - and so is one whose letters stand further apart than a word space, but closer than they are wide: the
        // statute's rubric »S T A T U T O R Y I N S T R U M E N T S«, 0.34 em between the letters, the width of an »I«,
        // and 0.59 between its two words. A row of column numbers, »1 2 3 4 5 6 7«, stands further apart than its
        // glyphs are wide. A line of letters - most of its glyphs, and none a formula's (math): a formula is set by its
        // own spacing, »1 − γ«, »α + ρ«, and a page number between dashes, »- 5 -«, is no word - whose air is empty: in
        // »P ( s ) G ( s )« the brackets of another line stand between the letters - and in no square: a ledger's heads
        // »月 | 日 | 字«, one glyph to a column, stand closer than a square is wide
        let empty_air = || glyphs.iter().zip(glyphs.iter().skip(1)).all(|(&a, &b)| {
            let (ga, gb) = (ln[a].r(), ln[b].r());
            let (lo, hi) = (ga.lr.unwrap(), gb.ll.unwrap());
            let (bot, top) = (py::max(ga.lk.unwrap().1, gb.lk.unwrap().1), py::min(ga.lk.unwrap().3, gb.lk.unwrap().3));
            !chars.iter().any(|o| {
                let o = o.r();
                o.lh.is_some_and(|h| h > 0.0) && !space(&o) && o.lk.is_some_and(|k| {
                    let mid = (k.0 + k.2) / 2.0;
                    lo < mid && mid < hi && k.1 < top && k.3 > bot
                })
            })
        });
        let spaced = gaps.is_empty() && alone.len() >= 2 && alone.len() == glyphs.len() - 1 && {
            let m = py::median(alone.iter().copied());
            let wide = py::median(glyphs.iter().map(|&k| {
                let g = ln[k].r();
                (g.lr.unwrap() - g.ll.unwrap()) / g.lh.unwrap()
            }));
            let letters = glyphs.iter().filter(|&&k| ln[k].r().ch().chars().all(|c| c.is_alphabetic())).count();
            let lettered = 2 * letters > glyphs.len() && !glyphs.iter().any(|&k| math(&ln[k].r()) || in_square(ln[k].r().ch()));
            TRACKED <= m && (m < WORD_GAP || m < wide && lettered && empty_air())
        };
        if spaced {
            tracking = py::median(alone.iter().copied());
        }
        for g in ln {
            let mut ch = g.w();
            ch.tracking = Some(tracking);
            if spaced {
                ch.spaced_out = Some(true);
            }
        }
    }
}

/// The glyph is a formula's: set in a math font (its name or its family says so, as layout::math_word reads a word),
/// a letter Unicode sets apart for math (layout::math_letters) or a math sign (category Sm: »+«, »=«, »×«).
fn math(g: &Glyph) -> bool {
    let c = g.ch();
    math_font().is_match(&face(g.font.as_deref())) || math_font().is_match(g.family.as_deref().unwrap_or(""))
        || crate::layout::math_letters(c) > 0 || c.chars().next().is_some_and(|k| unicode::category(k) == "Sm")
}

/// The glyphs a and b are typed in one comb field (Glyph.comb), whose characters are one value, each set in a box of
/// its own: no air between them is a word's end, nor a space pdfium generates in it, as one string writes them -
/// »[-418.1(1)-836.2(2)-836.2(3)-836.2(4)-836.2(5)] TJ« for the post code »12345« in boxes 13.5 pt wide, which read as
/// five words stood in five cells, one for each box the form draws. A space typed in it is a space: a box left empty.
pub fn one_comb(a: &Glyph, b: &Glyph) -> bool {
    yes(a.comb) && yes(b.comb) && a.field.is_some() && a.field == b.field
}

/// The air between the advances of the glyphs a and b, in the larger of their heights (as line_tracking measures).
fn air_between(a: &Glyph, b: &Glyph) -> f64 {
    (b.ll.unwrap() - a.lr.unwrap()) / py::max(a.lh.unwrap(), b.lh.unwrap())
}

/// The glyphs a and b stand side by side in a script written from the left with a space between its words: on one
/// baseline, not turned, on a line set without tracking (letter_spaced, on either side: a line pdfium's spaces
/// letter-space is its own), in no monospace grid (grid_fonts), neither a mark set on its letter (category M), nor set
/// in a square as Chinese and Japanese are (in_square, SPACELESS: no word space between their words; the air a page
/// sets between a Chinese glyph and a number, »2010 年«, is no word's end), nor written from the right (RTL: stream
/// writes its glyphs in their order, not the line's), nor a formula's (math): a formula is set by its own spacing, not
/// in words - »[U(x), Π(y)]« has as much air between »x« and »)« as a word space of its text - nor a glyph pdfium has
/// no character for (U+FFFD), of no script that is known: the words of a text layer without a map are read from the
/// page (garbled), and cut between them they cut its regions in pieces over each other.
fn left_written(a: &Glyph, b: &Glyph) -> bool {
    let plain = |g: &Glyph| !yes(g.mono) && g.tracking.unwrap_or(0.0).abs() < TRACKED;
    a.oy == b.oy && in_words(a) && in_words(b) && plain(a) && plain(b)
}

/// The glyph has height, is not turned, and is a letter, digit or sign of a script written from the left with a space
/// between its words: neither a mark set on its letter, nor set in a square, nor written from the right, nor a
/// formula's, nor a glyph pdfium has no character for (left_written says why each is left out).
fn in_words(g: &Glyph) -> bool {
    let c = g.ch();
    let k = c.chars().next().unwrap_or(' ');
    g.lh.is_some_and(|h| h > 0.0) && !truthy(g.a) && !unicode::category(k).starts_with('M') && !in_square(c)
        && !SPACELESS.contains(&script(c).as_str()) && !RTL.contains(&unicode::bidirectional(k)) && !math(g) && c != "\u{fffd}"
}

/// Each glyph's word space: the air (air_between) its face sets between two words - on the glyph's line, where pdfium
/// or the file has put a space between two of the face's glyphs there, else on the page - or None, where the face sets
/// no space on the page. The page's word space of a face is the median air at its spaces: in running text a face writes
/// far more word spaces than tab stops. A line's is the median of its spaces under WIDE times the page's - a list's tab
/// stops left out (word_gap_em's way): a justified line sets its own, tighter or looser than the page's, »crisis in the
/// 2000s« 0.14 where the page sets 0.19, »groupedinto« 0.15 where it sets 0.36. Measured on the pairs of glyphs a space
/// stands between, of one face, side by side as left_written says.
pub fn word_spaces(chars: &[G]) -> Vec<Option<f64>> {
    // the pdfium lines (line_tracking), each glyph's line
    let mut line_of = vec![0usize; chars.len()];
    let mut n = 0;
    for (k, g) in chars.iter().enumerate() {
        line_of[k] = n;
        let ch = g.r();
        if "\r\n".contains(ch.ch()) || yes(ch.bind) {
            n += 1;
        }
    }
    // the air at each space between two glyphs of one face: its line, its face, the air
    let glyphs: Vec<usize> = (0..chars.len()).filter(|&k| {
        let c = chars[k].r();
        c.lh.is_some_and(|h| h > 0.0) && !space(&c)
    }).collect();
    let mut found: Vec<(usize, String, f64)> = vec![];
    for (&a, &b) in glyphs.iter().zip(glyphs.iter().skip(1)) {
        if b == a + 1 || line_of[a] != line_of[b] || !chars[a + 1..b].iter().all(|m| space(&m.r())) {
            continue;
        }
        let (ga, gb) = (chars[a].r(), chars[b].r());
        let f = face(ga.font.as_deref());
        if left_written(&ga, &gb) && f == face(gb.font.as_deref()) {
            found.push((line_of[a], f, air_between(&ga, &gb)));
        }
    }
    let mut on_page: HashMap<String, Vec<f64>> = HashMap::default();
    for (_, f, v) in &found {
        on_page.entry(f.clone()).or_default().push(*v);
    }
    let page: HashMap<String, f64> = on_page.into_iter().map(|(f, v)| (f, py::median(v))).collect();
    let mut on_line: HashMap<(usize, String), Vec<f64>> = HashMap::default();
    for (l, f, v) in found {
        if v < WIDE * page[&f] {
            on_line.entry((l, f)).or_default().push(v);
        }
    }
    let line: HashMap<(usize, String), f64> = on_line.into_iter().map(|(k, v)| (k, py::median(v))).collect();
    chars.iter().enumerate().map(|(k, g)| {
        let f = face(g.r().font.as_deref());
        line.get(&(line_of[k], f.clone())).or_else(|| page.get(&f)).copied()
    }).collect()
}

/// A word ends between the glyphs a and b of one pdfium word where the page sets a word space between them: as much air
/// as the word space of their faces (word_spaces, the larger of the two), less EDGE_NOISE - the file's placement of two
/// edges and its kerning - where that much is air at all (more than EDGE_NOISE) and is not air a word is already cut at
/// (air, pieces). pdfium puts a space where the air is more than half its font's space glyph (or a share of the glyphs'
/// widths, where the font has none), and on a page set tight it leaves out the spaces it puts elsewhere on the same
/// line at the same air: the newspaper sets 1.0 pt between its words, and »TheFACup third round means«,
/// »thisweekendbutforfantasy«, »5.TBoogie1352«; Calibri set justified, »construction sitesin response to coronavirusto
/// help«. Measured over the test documents: in a word of letters the air between two of them is its kerning, within
/// EDGE_NOISE of none; a sign set before a number, »+46,1%«, a bracket hung after it, »(14)«, and the capitals of a
/// word spaced out in a running head, »PHYSICAL REVIEW«, stand with a third to two thirds of a word space of their line
/// beside them; and a face whose spaces stand within the noise of no air has no word space to tell apart: a chart's
/// »-25%«, a formula's letters in a math italic.
fn word_apart(a: &Glyph, b: &Glyph, sa: Option<f64>, sb: Option<f64>, letter_gap: f64) -> bool {
    let (Some(sa), Some(sb)) = (sa, sb) else { return false };
    let s = py::max(sa, sb) - EDGE_NOISE;
    s > EDGE_NOISE && left_written(a, b) && !a.dot && !b.dot && !air(a, b, letter_gap) && air_between(a, b) >= s
}

/// Where a word ends inside one of pdfium's words (word_apart): for each glyph, whether a word ends before it. Not in a
/// word spaced out letter by letter, which is one word (»B U C H W E R T«, line_tracking): a word of pdfium's ends none
/// where the air between its letters - its other pairs of glyphs, closer than a word space - is tracking
/// (letter_spaced, TRACKED): the digits of »×100«, each a word space from the next as »×« is from the first. A word
/// with no such pair is cut at each: the dashes of a table's row, one in each column, that pdfium wrote as one word,
/// »––––«.
fn word_ends(chars: &[G], spaces: &[Option<f64>], letter_gap: f64) -> Vec<bool> {
    let glyph = |k: usize| {
        let c = chars[k].r();
        c.lh.is_some_and(|h| h > 0.0) && !space(&c)
    };
    let mut ends = vec![false; chars.len()];
    let mut k = 0;
    while k < chars.len() {
        if !glyph(k) {
            k += 1;
            continue;
        }
        // the word k..=e: glyphs one after the other in stream, nothing between them
        let mut e = k;
        while e + 1 < chars.len() && glyph(e + 1) && !yes(chars[e].r().bind) {
            e += 1;
        }
        let mut letters = vec![];
        for j in k + 1..=e {
            let (a, b) = (chars[j - 1].r(), chars[j].r());
            if word_apart(&a, &b, spaces[j - 1], spaces[j], letter_gap) {
                ends[j] = true;
            } else if a.oy == b.oy {
                letters.push(air_between(&a, &b));
            }
        }
        if !letters.is_empty() && py::median(letters).abs() >= TRACKED {
            ends[k + 1..=e].iter_mut().for_each(|x| *x = false);
        }
        k = e + 1;
    }
    ends
}

/// x the page's line spacing: a line continues the block when it stands closer than halfway to an ordinary line
pub const HALFWAY: f64 = 1.5;

/// Font names that say bold: Nimbus "Medi" and TeX "bx" are bold
pub fn bold_name() -> &'static regex::Regex {
    static R_: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R_.get_or_init(|| regex::Regex::new(r"(?i)bold|medi|black|semibold|demibold|heavy|extrab|cmbx|sfbx|bx\d").unwrap())
}

/// The glyphs read into words (words_in_stream): how the page's words are read, and what is read so far. A record
/// is equal only to itself (eq=False).
pub struct WordRead<'a> {
    /// the page's lines are written from the right (written_from_the_right)
    pub right: bool,
    /// the page is read down its columns
    pub read_down: bool,
    /// the page is read in a mirror (read_in_mirror, from_the_left)
    pub mirror: bool,
    /// its lines run down the page and are read from the left (from_the_left)
    pub left: bool,
    /// the page's fonts, by their handle
    pub fonts: &'a IndexMap<usize, R::FPDF_FONT>,
    /// the page's letter gap (air)
    pub letter_gap: f64,
    /// the words read
    pub out: Vec<W>,
    /// the glyphs of the word being read
    pub cur: Vec<G>,
    /// the word whose hyphenation the next word is the tail of (joins)
    pub head: Option<W>,
    /// the next word starts a line in stream
    pub sol: bool,
    /// what separates the next word from the word before (flush)
    pub brk: String,
    /// the spaces typed before the next word, and their advance
    pub typed: Option<String>,
    pub typed_w: f64,
    /// where the spaces typed in a row before the next word begin, also at a line's start (RawWord::typed_from)
    pub typed_from: Option<f64>,
}

pub fn letter_spaced(ch: &Glyph) -> bool {
    let t = ch.tracking.unwrap();
    TRACKED <= t && t <= 5.0
}

pub fn air(a: &Glyph, b: &Glyph, letter_gap: f64) -> bool {
    let h = py::max(a.lh.unwrap(), b.lh.unwrap());
    letter_gap > 0.0 && !yes(b.bind) && !letter_spaced(a) && h > 0.0 && (b.l.unwrap() - a.r.unwrap()) / h > WIDE * letter_gap
}

/// A hyphenation is joined into one word with its hyphen when a letter stands before the hyphen, when what follows
/// stands in the same font and size (as Box.style: »AI-« at 9.02 pt and »anvendelser« at 9.00) as the glyph before or
/// as the hyphen itself - not a footnote number glued to the last word in the layout column (»build« + »1«), and not a
/// table that interrupts (»Ta« + »ResNet-50«) - and when it stands where the next line begins: lower, at most HALFWAY
/// times the page's line spacing down, or at the top of another layout column, higher up (»com-« / »puted«). A page
/// number in the same font as the body text stands 2.6 line spacings below »fac-«. Measured on the test documents: 3690
/// hyphenations of the kind that stands lower, all others within 1.5 times the line spacing. If any of it fails, the
/// first part stands last on the line with its hyphen, and what follows stands on its own. Where the page's blocks are
/// read, the tail is asked again whether it stands where the head's text goes on (blocks::hyphenations_in).
pub fn joins(before: Option<&G>, rule: &G, after: Option<&G>, line_spacing: f64) -> bool {
    let (Some(before), Some(after)) = (before, after) else { return false };
    let (before, rule, after) = (before.r(), rule.r(), after.r());
    if !unicode::str_isalpha(before.ch()) {
        return false;
    }
    if ![&*before, &*rule].iter().any(|g| {
        face(after.font.as_deref()) == face(g.font.as_deref()) && py::round(after.size.unwrap()) == py::round(g.size.unwrap())
    }) {
        return false;
    }
    let dy = before.oy.unwrap() - after.oy.unwrap();
    dy < 0.0 || 0.0 < dy && dy <= HALFWAY * line_spacing * py::max(before.lh.unwrap(), after.lh.unwrap())
}

/// The word's rotation in degrees against the page's reading direction, from the text matrix on the word's first
/// glyph. A number from the file, not a guess: a glyph's box says nothing about its direction. Horizontal is
/// 0.0 - rounding in the matrix is taken out where the glyph is read - so "not horizontal" is != 0. If the matrix
/// cannot be read, we say 0.0, which is what it looked like.
pub fn degrees(ch: &Glyph) -> f64 {
    ch.a()
}

/// The baseline moves between the glyphs a and b because their font places them so: they are in one font and one size,
/// one of them is written from the right (RTL) - a glyph of a script drawn joined (pieces) - and their glyphs stand
/// side by side, the one's ink over the other's height: two lines that an OCR layer writes as one are two.
pub fn placed(a: &Glyph, b: &Glyph) -> bool {
    let rtl = |g: &Glyph| RTL.contains(&unicode::bidirectional(g.ch().chars().next().unwrap_or(' ')));
    a.font == b.font && a.size == b.size && (rtl(a) || rtl(b)) && overlaps(a.b.unwrap(), a.t.unwrap(), b.b.unwrap(), b.t.unwrap())
}

/// The glyph is a mark (Unicode category M) of a script written from the left: set by its font on the letter
/// before it, in its own place there. A mark of a script written from the right can be given anywhere near its
/// letter, and is put on it by where it stands (marks_on_letters, placed).
pub fn mark(c: &Glyph) -> bool {
    let c = c.ch().chars().next().unwrap_or(' ');
    unicode::category(c).starts_with('M')
        && !RTL_SCRIPTS.contains(&unicode::name_or(c, "?").split_whitespace().next().unwrap_or(""))
}

/// The word cut where the baseline changes.
///
/// A pdfium word can carry more than one baseline, and that happens for three reasons. A script: "Wang1[0009-...]"
/// is "Wang" at 613.57 and a raised mark at 617.18. A hyphenation pdfium has glued across a line break: "demand-"
/// on one line and "side" on the next. And rotated text, where each glyph stands on its own baseline because the
/// line runs vertically - the arXiv stamp in the margin has 18.
///
/// And the word is cut where it goes from visible to hidden (hidden_glyphs): a glyph is hidden when the whole glyph is,
/// and a word can stand half under an image.
///
/// But a script written from the right in Arabic's letters is drawn joined, and its font moves a glyph up or down in
/// the word where it joins the glyph beside it: in the same font and the same size the baseline moves inside
/// »والسبعون«, whose last letter stands 0.72 pt higher, and »من(« - 385 times between two such letters in the test
/// documents, and once at another size: a script is set smaller (placed).
///
/// And the word is cut where there is more air between two glyphs than a wide word gap (air): five numbers on an axis,
/// 42 pt apart, are »1 2 3 4 5«, not »12345«.
///
/// But a mark (mark) - a vowel sign, a virama, a nukta - is set by its font where it belongs on the letter before it,
/// off the line's baseline: it never cuts the word, and the glyph after it is measured against that letter. Cut at
/// their marks, the words of Khmer and Hindi fell apart, each mark a word of its own, put before its letter by where it
/// stands: »ិ ន ង« for »និង«, »म ू ल्य« for »मूल्य«.
///
/// Only the first has to be cut, and the three are told apart by a source each. None of them is a measurement:
///
///   rotated     the degrees. A number from the file, and horizontal is 0.0 (the matrix's rounding is out).
///   hyphenated  pdfium's own mark for the hyphen (SOFT_BREAK). The word is cut there, and the tail is a word
///               of its own on the next line (joins, flush).
///   script      neither. The baseline changes in the middle of the word, without a mark and without a space.
///
/// Measured over five papers: 37445 words, 895 non-rotated with more than one baseline. 759 of them have pdfium's mark
/// exactly where the baseline changes, 136 have nothing. No overlap, so there is nothing to decide - and that is why
/// the whole old division is out: it chose the word's baseline by weighing ink, and on "Wang1[0009-0004-1557-2914]" the
/// 22 small glyphs weighed more than the 4 large ones, so "Wang" became the script, the word was not cut, and it
/// carried the script's band of 6.19 instead of the text's 9.18 all the way down into the em of the gaps. MARK_SHAPE,
/// SCRIPT_SIZE and baseline_mass existed only for that.
///
/// The cut cuts, it does not judge. The pieces are ordinary words, and the runs (step 3) hold them together when they
/// stand in each other's slice. The pieces carry piece="cut". Only the first carries what stood before the word (brk);
/// the next ones have brk=None, for nothing stood between them - it was one pdfium word. Before, they inherited the
/// whole word's brk, so a script cut off "Wang" looked as if a space stood before it.
pub fn pieces(cur: &[G], rot: bool, letter_gap: f64) -> Vec<(Vec<G>, Option<&'static str>)> {
    let mut out: Vec<Vec<G>> = vec![vec![cur[0].clone()]];
    let mut base = cur[0].clone();
    for (a, b) in cur.iter().zip(&cur[1..]) {
        let (ga, gb) = (a.r(), b.r());
        if mark(&gb) && gb.is_hidden() == ga.is_hidden() {
            out.last_mut().unwrap().push(b.clone());
            continue;
        }
        if gb.is_hidden() != ga.is_hidden() || !rot && gb.oy != base.r().oy && !placed(&base.r(), &gb)
            || !rot && air(&ga, &gb, letter_gap) && !one_comb(&ga, &gb) {
            out.push(vec![]);
        }
        out.last_mut().unwrap().push(b.clone());
        drop(gb);
        base = b.clone();
    }
    let tag = if out.len() > 1 { Some("cut") } else { None };
    out.into_iter().map(|p| (p, tag)).collect()
}

/// The word's glyphs in the order they stand along its line, where stream writes it in pieces out of that order: each
/// piece of glyphs one after the other, the next piece wholly before the last glyph of the one before. In a script
/// without spaces a line is one word of pdfium's, and a file can write its pieces from the line's end - the columns of
/// a Japanese text are written »人間の姫君に恋をした狐が女房に化けて近づく、は』玉水物語『二〇一九年の …御伽草子«, the running head »(井黒』（玉水物語『公家物として見る«. Read
/// in stream order the line said its clauses backwards, and the word began in the middle of its line, so a line under
/// it seemed to stand over the next. Only in a word of such a script - most of its glyphs set in squares (wide) - or on
/// a page read down its columns, where a word of Latin in a column is written in pieces as the column is (the address
/// »https://togetter.com/li/1310338« as »/1310338li/com.togetter://https«): elsewhere a word of Latin written backwards
/// along its line is hidden text set glyph on glyph, or an OCR layer's guess, and stream's order is all there is to it.
/// And only where the pieces stand on one line - each glyph in the slice of the first, their boxes across the line
/// overlapping by more than half the smaller: the dots »･･･« turned in a line down the page stand on a baseline of
/// their own - and none stands over another: the glyphs of a word that runs on to the next line stand where that line
/// begins, and a rule of underscores typed after its word stands under it. Side by side is as in a line down the page
/// (down_the_page): overlapping by less than half a square - the comma of »、一方で« sets its box 2.8 pt into the glyph's
/// beside it. A word turned against the page is put in order in its own frame (turned_glyph) - where all its glyphs are
/// turned so: a line of Chinese whose word begins with a sign drawn upside down, »对其公共定义域上的任« after it, came out
/// backwards. Not in hidden text, which stands where no one reads it: text set too small to see stood with its glyphs
/// in pairs backwards, »析剖标新课« for »新课标剖析«. Not on a page with text written from the right: there the bidirectional
/// algorithm has set each line's order (read_in_mirror).
pub fn in_order(cur: Vec<G>, rd: &WordRead) -> Vec<G> {
    if rd.right || cur.is_empty() || !rd.read_down && 2 * cur.iter().filter(|c| wide(c.r().ch())).count() <= cur.len() {
        return cur;
    }
    // a turned word in its own frame
    let rot = degrees(&cur[0].r());
    let view: Vec<Glyph> = cur.iter().map(|c| if rot != 0.0 { turned_glyph(&c.r(), rot, rd) } else { c.r().clone() }).collect();
    if cur.iter().any(|c| degrees(&c.r()) != rot || c.r().is_hidden()) {
        return cur;
    }
    let f = &view[0];
    if view.iter().any(|c| {
        py::min(c.lk().3, f.lk().3) - py::max(c.lk().1, f.lk().1) <= py::min(c.lh.unwrap(), f.lh.unwrap()) / 2.0
    }) {
        return cur;
    }
    let mut runs: Vec<Vec<usize>> = vec![vec![0]];
    for k in 1..cur.len() {
        if view[k].lr.unwrap() <= view[k - 1].ll.unwrap() {
            runs.push(vec![]);
        }
        runs.last_mut().unwrap().push(k);
    }
    if runs.len() == 1 {
        return cur;
    }
    let mut ext: Vec<(f64, f64, usize)> = runs.iter().enumerate().map(|(k, r)| {
        (py::min_of(r.iter().map(|&c| view[c].ll.unwrap())), py::max_of(r.iter().map(|&c| view[c].lr.unwrap())), k)
    }).collect();
    ext.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let half = py::median(view.iter().map(|c| c.lh.unwrap())) / 2.0;
    if ext.iter().zip(ext.iter().skip(1)).any(|(a, b)| b.0 < a.1 - half) {
        return cur;
    }
    ext.iter().flat_map(|&(_, _, k)| runs[k].iter().map(|&c| cur[c].clone()).collect::<Vec<_>>()).collect()
}

/// The word of the glyphs p, measured where they stand.
pub fn word(p: &[G], k: usize, tag: Option<&str>, rot: f64, rd: &WordRead) -> W {
    // a link's box is drawn around words, and its edge can fall a glyph short of the word or past it, as the file
    // measured it: »Biodiversity and ecosystem« of »ecosystems«. The glyphs of a word most of which lie in one link,
    // and none in another, all lie in it
    let mut uris: IndexMap<Option<String>, i64> = IndexMap::default();
    for w in p {
        let w = w.r();
        if !space(&w) {
            *uris.entry(w.uri.clone()).or_default() += 1;
        }
    }
    let linked: Vec<&String> = uris.keys().filter_map(|u| u.as_ref().filter(|u| !u.is_empty())).collect();
    if linked.len() == 1 && 2 * uris[&Some(linked[0].clone())] > uris.values().sum::<i64>() {
        let u = linked[0].clone();
        for w in p {
            w.w().uri = Some(u.clone());
        }
    }
    let mut uris: IndexMap<String, i64> = IndexMap::default();
    for w in p {
        if let Some(u) = w.r().uri.clone().filter(|u| !u.is_empty()) {
            *uris.entry(u).or_default() += 1;
        }
    }
    let style = word_style(p);
    let ps: Vec<std::cell::Ref<Glyph>> = p.iter().map(|g| g.r()).collect();
    // how high its letters and digits stand over their baseline: a line through the word stands half way up (strike_y)
    let tops: Vec<f64> = ps.iter().filter(|c| unicode::str_isalnum(c.ch())).map(|c| c.t.unwrap() - c.oy.unwrap()).collect();
    // a word stands on its first letter's baseline, not on a mark's drawn over or under it: stream can give the mark
    // first, raised over the letter before (»ًا« in »ممكنًا«, its tanwin 2.35 pt over the line), and the word stood on
    // a line of its own. It begins where its first glyph begins: a glyph the text layer calls a mark can be a letter of
    // its own (ϖ as »̟« after »W̄«)
    let f = ps.iter().find(|w| unicode::combining(w.ch().chars().next().unwrap_or(' ')) == 0).unwrap_or(&ps[0]);
    // a word drawn wholly under the point it is set at, at least its size high, hangs under it: a big sign of TeX's, an
    // integral or a tall bracket (formulas_of). Its depth is measured as its size is, in hundredths of a point, and may
    // fall one unit of the font's em (EM_UNIT) short of it: TeX sets a sum, a product or a union in a sentence one em
    // deep, and its outline is 0.999 em - »∑« of »∑ n∈Z 1/(1+(|n|−1)²) < ∞« stood on a line of its own over its
    // sentence, which fell in two at it - where a letter of Chinese set down the page from its top is at most 0.98 em.
    // Its top may rise over the point by EDGE_NOISE of its depth: txfonts' braces rise 0.056 em over the point they
    // hang from, 1.88 em deep (»Conv { ⋃ j∈Λ ∂H j (x ∗ ) }«)
    let ink: Vec<&std::cell::Ref<Glyph>> = ps.iter().filter(|w| !space(w)).collect();
    let hangs = !ink.is_empty() && ink.iter().all(|w| {
        let (t, oy, b, s) = (w.t.unwrap(), w.oy.unwrap(), w.b.unwrap(), w.size.unwrap());
        t - oy <= EDGE_NOISE * (oy - b) && s > 0.0 && py::round_to(oy - b, 2) >= py::round_to((1.0 - EM_UNIT) * s, 2)
    });
    // and a glyph more than WIDE times its size high is a big sign wherever the point it is set at stands (built_of),
    // with signs at it only, no letters or digits: »),« is a bracket and its comma, »所以，(« a sentence's words
    let high = |w: &Glyph| w.t.unwrap() - w.b.unwrap() > WIDE * w.size.unwrap() && WIDE * w.size.unwrap() > 0.0;
    let tall = ink.iter().any(|w| high(w)) && !ink.iter().filter(|w| !high(w)).any(|w| unicode::str_isalnum(w.ch()));
    let first = &ps[0];
    let last = &ps[ps.len() - 1];
    let any_set = |f: &dyn Fn(&Glyph) -> bool| ps.iter().any(|w| f(w));
    let hidden = if first.is_hidden() {
        let mut ways = crate::hidden::Ways(0);
        for w in &ps {
            // frozenset().union(None) raises: every glyph of a hidden word is hidden (pieces)
            ways = crate::hidden::Ways(ways.0 | w.hidden.expect("'NoneType' object is not iterable").0);
        }
        Some(ways)
    } else {
        None
    };
    let digits = |w: &Glyph| unicode::str_isdigit(w.ch());
    let word = RawWord {
        x: first.l,
        y: f.oy,
        text: Some(ps.iter().map(|w| w.ch()).collect()),
        r: Some(py::max_of(ps.iter().map(|w| w.r.unwrap()))),
        lh: Some(py::median(ps.iter().map(|w| w.lh.unwrap()))),
        cw: py::median(ps.iter().map(|w| py::max(w.r.unwrap() - w.l.unwrap(), 0.0))),
        hangs: if hangs { Some(true) } else { None },
        tall: if tall { Some(true) } else { None },
        link: py::max_by_key(uris.iter(), |(_, n)| **n).map(|(u, _)| u.clone()),
        sol: Some(rd.sol),
        brk: if k == 0 { Some(rd.brk.clone()) } else { None },
        piece: tag.map(|t| t.to_string()),
        font: first.font.clone(),
        family: first.family.clone(),
        weight: first.weight,
        italic: first.italic,
        colour: first.colour,
        rot: Some(rot),
        style: Some(style),
        strike_y: if tops.is_empty() { None } else { Some(f.oy.unwrap() + py::median(tops.iter().copied()) / 2.0) },
        inline: Some(inline_runs(p)),
        glyph_spans: Some(ps.iter().map(|c| {
            crate::records::GlyphSpan { l: c.l.unwrap(), r: c.r.unwrap(), al: c.ll.unwrap(), ar: c.lr.unwrap(), b: c.b.unwrap(), t: c.t.unwrap(), bytes: c.shown.as_ref().map_or(c.ch().len(), |s| s.len()),
                                        alnum: unicode::str_isalnum(c.ch()), colour: c.colour, look: c.look }
        }).collect()),
        // a word with a glyph of an OCR layer is the layer's: »010-12345678« whose »-« lies beside the scan's ink. It
        // says so hidden, where the page is no scan, and read as the page's text, where it is (read_page_as)
        ocr: if ps.iter().any(|w| yes(w.ocr)) { Some(true) } else { None },
        hidden,
        mono: Some(ps.iter().all(|w| yes(w.even)) && ps.iter().any(|w| yes(w.mono))),
        start: first.ll,
        end: last.lr,
        advance: Some(py::median(ps.iter().map(|w| w.lr.unwrap() - w.ll.unwrap()))),
        step: if ps.len() > 1 { Some(py::median(ps.iter().zip(&ps[1..]).map(|(a, b)| b.ll.unwrap() - a.ll.unwrap()))) } else { None },
        lead: if ps.len() > 1 { Some(ps[1].l.unwrap() - ps[0].r.unwrap()) } else { None },
        hung: if ps.len() > 1 && ")%".contains(last.ch()) && ps.iter().any(|c| digits(c)) {
            ps.iter().rev().find(|c| digits(c)).and_then(|c| c.lr)
        } else {
            None
        },
        size: Some(py::median(ps.iter().map(|w| w.size.unwrap()))),
        painted: Some(any_set(&|w| yes(w.drawn))),
        styles: Some(glyph_styles(p)),
        space: if k == 0 && rd.brk == "typed" { rd.typed.clone() } else { None },
        space_w: if k == 0 && rd.brk == "typed" { rd.typed_w } else { 0.0 },
        typed_from: if k == 0 { rd.typed_from } else { None },
        unlike: if any_set(&|w| yes(w.unlike)) { Some(true) } else { None },
        foreign: if any_set(&|w| yes(w.foreign)) { Some(true) } else { None },
        unordered: if any_set(&|w| yes(w.unordered)) { Some(true) } else { None },
        spaced: if ps.iter().any(|w| w.spaced.is_some()) { Some(py::median(ps.iter().filter_map(|w| w.spaced))) } else { None },
        box_: Some((py::min_of(ps.iter().map(|w| w.l.unwrap())), py::min_of(ps.iter().map(|w| w.b.unwrap())),
                    py::max_of(ps.iter().map(|w| w.r.unwrap())), py::max_of(ps.iter().map(|w| w.t.unwrap())))),
        objs: Some(ps.iter().filter_map(|w| w.obj).collect()),
        // typed in a field where all its glyphs that are no space are, in the one field
        field: {
            let fs: Vec<Option<usize>> = ps.iter().filter(|w| !space(w)).map(|w| w.field).collect();
            fs.first().copied().flatten().filter(|_| fs.iter().all(|f| *f == fs[0]))
        },
        // under a heading of the file's structure tree where all its glyphs that are no space are
        tagged: ps.iter().find(|w| !space(w)).and_then(|w| w.tagged).filter(|_| ps.iter().filter(|w| !space(w)).all(|w| w.tagged.is_some())),
        shown: if ps.iter().any(|w| w.shown.is_some()) {
            Some(ps.iter().map(|w| w.shown.clone().unwrap_or_else(|| w.ch().to_string())).collect())
        } else {
            None
        },
        ..RawWord::new()
    };
    Rec::new(word)
}

/// The glyph as it stands in the frame of text turned g degrees against the page's reading direction, where its text
/// runs from the left along its baseline: its origin rotated into the frame, and its boxes, which pdfium gives upright
/// on the page. A quarter turn turns them exactly; at any other angle such a box holds more than the glyph, and the
/// glyph's box in the frame is its font's - from the origin its advance along the baseline, and the font's ascent and
/// descent across it, in the size it is drawn in: the names slanted over a heatmap's columns overlapped word by word,
/// each word on a line of its own. On a page read in a mirror (read_in_mirror, from_the_left) the glyph is turned as it
/// stands on the page: its text is read in its own frame, not in the mirror - and where the mirror turned the angles
/// with it (from_the_left), the angle back as well.
pub fn turned_glyph(c: &Glyph, g: f64, rd: &WordRead) -> Glyph {
    let mut c = c.clone();
    if rd.mirror {
        c = c.copy();
        reflect(&mut c, 0.0, 0.0);
    }
    let g = if rd.left { angle(180.0 - g) } else { g };
    let (ox, oy) = rotate1(c.ox.unwrap(), c.oy.unwrap(), g);
    let f = c.face.and_then(|k| rd.fonts.get(&k).copied());
    let (mut w, mut up, mut down) = (0f32, 0f32, 0f32);
    if py::rem(g, 90.0) != 0.0 && f.is_some() && py::len(c.ch()) == 1 && unsafe {
        let f = f.unwrap();
        R::FPDFFont_GetGlyphWidth(f, c.ch().chars().next().unwrap() as u32, c.along.unwrap() as f32, &mut w) != 0
            && R::FPDFFont_GetAscent(f, c.size.unwrap() as f32, &mut up) != 0
            && R::FPDFFont_GetDescent(f, c.size.unwrap() as f32, &mut down) != 0
    } {
        let lk = (ox, oy + down as f64, ox + w as f64, oy + up as f64);
        return Glyph { l: Some(lk.0), b: Some(lk.1), r: Some(lk.2), t: Some(lk.3), ox: Some(ox), oy: Some(oy), lk: Some(lk),
                       ll: Some(lk.0), lr: Some(lk.2), lh: Some(lk.3 - lk.1), a: Some(0.0), ..c.copy() };
    }
    let lk = rotate_box(c.lk(), g);
    let (l, b, r, t) = rotate_box(c.bx(), g);
    Glyph { l: Some(l), b: Some(b), r: Some(r), t: Some(t), ox: Some(ox), oy: Some(oy), lk: Some(lk), ll: Some(lk.0), lr: Some(lk.2),
            lh: Some(lk.3 - lk.1), a: Some(0.0), ..c.copy() }
}

/// Close the current word. `kind` is what separates it from the NEXT word: "line" (a line break), "layout" (a
/// space pdfium generated from the geometry: a tab stop, a cell boundary), "accent" (a space pdfium generated
/// beside an accent glyph that has left the stream, marks_on_letters) or "typed" (a space glyph in the file).
/// A word turned against the page's reading direction is measured in its own frame too (raw.turned): there it
/// stands on a line as a word in the page's direction does on the page, and its lines are read there
/// (turned_blocks).
pub fn flush(rd: &mut WordRead, kind: Option<&str>) {
    // a word that runs into a line down the page, or out of one, is a word in each line: read in its first glyph's
    // angle, the rest stood each on a line of its own (down_the_page). Only there: the letters of a word set along a
    // curve each have an angle of their own
    let mut parts: Vec<Vec<G>> = vec![];
    for ch in &rd.cur {
        let joins = parts.last().is_some_and(|p: &Vec<G>| {
            let (c, l) = (ch.r(), p.last().unwrap().r());
            degrees(&c) == degrees(&l) || c.upright.is_none() && l.upright.is_none()
        });
        if joins { parts.last_mut().unwrap().push(ch.clone()) } else { parts.push(vec![ch.clone()]) }
    }
    let mut cut: Vec<(Vec<G>, f64, Option<&str>)> = vec![];
    for part in &parts {
        let d = degrees(&part[0].r());
        for (p, tag) in pieces(&in_order(part.clone(), rd), d != 0.0, rd.letter_gap) {
            cut.push((p, d, tag));
        }
    }
    if parts.len() > 1 {
        cut = cut.into_iter().map(|(p, rot, _)| (p, rot, Some("cut"))).collect();
    }
    for (k, (p, rot, tag)) in cut.iter().enumerate() {
        let w = word(p, k, *tag, *rot, rd);
        rd.out.push(w.clone());
        if *rot != 0.0 {
            let turned: Vec<G> = p.iter().map(|c| Rec::new(turned_glyph(&c.r(), *rot, rd))).collect();
            let t = word(&turned, k, *tag, 0.0, rd);
            w.w().turned = Some(t);
        }
        rd.sol = false;
        // the tail of a hyphenation that is joined (joins): the first piece of the next word. It stands where it
        // stands - on the next line - so the line begins where it begins, and it is written with the word before
        // (text_of)
        if k == 0 {
            if let Some(head) = rd.head.take() {
                head.w().tail = Some(w.clone());
                w.w().head = Some(head.clone());
                let (ht, wt) = (head.r().turned.clone(), w.r().turned.clone());
                if let (Some(ht), Some(wt)) = (ht, wt) {
                    ht.w().tail = Some(wt.clone());
                    wt.w().head = Some(ht);
                }
            }
        }
    }
    if let Some(kind) = kind {
        if !rd.cur.is_empty() || kind == "line" || rd.brk != "line" {
            rd.brk = kind.to_string();
        }
    }
    if !rd.cur.is_empty() {
        rd.typed_from = None;
    }
    rd.cur.clear();
}

/// A break pdfium generated before a mark is none - a line break or a space: the mark after it is set on the letter
/// before it, its ink's middle over that letter's advance and its baseline within the letter's height. And a line break
/// after a mark is none where the glyph after it stands on that letter's line, set against its advance - a word space
/// after it is a word's end: »हेतु आधार«. pdfium breaks where a mark stands above the letters, and the word fell apart
/// there: »แตงต / ั้ / ง« for »แตงตั้ง«.
pub fn on_mark(k: usize, chars: &[G], rd: &WordRead) -> bool {
    let nxt = chars[k + 1..].iter().find(|c| {
        let c = c.r();
        c.lh.is_some() && !space(&c)
    });
    let base = rd.cur.iter().rev().find(|g| !mark(&g.r()));
    let (Some(nxt), Some(base)) = (nxt, base) else { return false };
    let (nxt, base) = (nxt.r(), base.r());
    let (blh, nlh) = (base.lh.unwrap(), nxt.lh.unwrap());
    if mark(&nxt) {
        let tol = EDGE_NOISE * blh;
        let mid = (nxt.l.unwrap() + nxt.r.unwrap()) / 2.0;
        return base.ll.unwrap() - tol <= mid && mid <= base.lr.unwrap() + tol && (nxt.oy.unwrap() - base.oy.unwrap()).abs() <= blh;
    }
    let gap = nxt.ll.unwrap() - base.lr.unwrap();
    "\r\n".contains(chars[k].r().ch()) && mark(&rd.cur.last().unwrap().r())
        && (nxt.oy.unwrap() - base.oy.unwrap()).abs() <= NOISE * py::max(blh, nlh) && 0.0 <= gap && gap <= EDGE_NOISE * blh
}

/// A line break pdfium generated between two glyphs the page shows side by side on one baseline is none: the second
/// begins past the middle of the advance of the first and no further than EDGE_NOISE of their height after it ends, so
/// the page shows no air between them - kerned back into the first, it shows none either. A file that writes each glyph
/// in a text object of its own gets such breaks from pdfium between some of its glyphs: »Payments« was read as eight
/// words, each letter in a cell of its own, and »11.05« as »1«, »1.0« and »5«; »$1,206.66« as »$1«, »,« and »206.66«,
/// its »6« kerned 0.05 of its height back into the one before. Only between glyphs of a script written from the left
/// with spaces between its words (in_words): there, glyphs that touch are one word, in a monospace font too, and on a
/// line of any tracking - the line »0,« there is set 0.07 of its height tighter than its glyphs' advances, and
/// left_written leaves out its pairs. Not between glyphs the page does not show (hidden), nor an OCR layer's (ocr),
/// also where the layer is read as a scan's text: the advances of its font say nothing of where the scan's letters
/// stand - each of its glyphs 14 pt wide, set 5 pt from the next, and the word space before »2566« lay inside the
/// advance of the letter before it.
pub fn side_by_side(k: usize, chars: &[G], rd: &WordRead) -> bool {
    let nxt = chars[k + 1..].iter().find(|c| {
        let c = c.r();
        c.lh.is_some() && !space(&c)
    });
    let (Some(nxt), Some(last)) = (nxt, rd.cur.last()) else { return false };
    let (a, b) = (last.r(), nxt.r());
    let h = py::max(a.lh.unwrap(), b.lh.unwrap());
    let (al, ar, bl) = (a.ll.unwrap(), a.lr.unwrap(), b.ll.unwrap());
    let shown = |g: &Glyph| !g.is_hidden() && !yes(g.ocr);
    a.oy == b.oy && shown(&a) && shown(&b) && in_words(&a) && in_words(&b) && (al + ar) / 2.0 < bl && bl - ar <= EDGE_NOISE * h
}

/// The glyphs read into words, and the widths and heights of the glyphs read (the page's glyph width and
/// height).
pub fn words_read(chars: &[G], right: bool, read_down: bool, mirror: bool, left: bool, fonts: &IndexMap<usize, R::FPDF_FONT>)
                  -> (Vec<W>, Vec<f64>, Vec<f64>) {
    let (mut widths, mut heights) = (vec![], vec![]);
    // the page's line spacing, as step 1 can see it: the most frequent distance from the last glyph on a line to the
    // first on the next, when the next stands lower, in the larger of the two glyph heights, in tenths (on a tie the
    // smallest)
    let mut distances: IndexMap<F, i64> = IndexMap::default();
    let mut p_: Option<G> = None;
    let mut broken = false;
    for g in chars {
        let ch = g.r();
        if "\r\n".contains(ch.ch()) {
            broken = true;
            continue;
        }
        if ch.lh.is_none() || space(&ch) || ch.lh.unwrap() <= 0.0 {
            continue;
        }
        if let Some(p) = p_.as_ref().filter(|_| broken) {
            let p = p.r();
            if p.oy.unwrap() > ch.oy.unwrap() {
                let d = py::round_to((p.oy.unwrap() - ch.oy.unwrap()) / py::max(p.lh.unwrap(), ch.lh.unwrap()), 1);
                *distances.entry(F(d)).or_default() += 1;
            }
        }
        broken = yes(ch.bind);
        drop(ch);
        p_ = Some(g.clone());
    }
    let line_spacing = py::max_by_key(distances.iter(), |(k, n)| (**n, -k.0)).map(|(k, _)| k.0).unwrap_or(f64::INFINITY);
    // the page's word gap, as step 1 can see it: the air between the tight boxes around two glyphs on the same baseline
    // with a space between, in the larger of the two glyph heights. More than WIDE times as much air between two glyphs
    // in one pdfium word is two words (pieces) - but not on a letter-spaced line, where the word gap is measured
    // against the tracking (see the generated spaces below). Measured over the test documents: the numbers on a chart's
    // axis stand 19 times the page's word gap apart, a hyphen the file wrote before the word 14 times, an arrow before
    // a »y« 2.4 times, and otherwise nothing above 1.3 (web addresses in typewriter type). The loose boxes are no good
    // for it: in the filled-in fields of a form they are narrower than the glyphs
    let mut letter_gaps = vec![];
    for k in 2..chars.len() {
        let (a, m, c) = (chars[k - 2].r(), chars[k - 1].r(), chars[k].r());
        if space(&m) && a.lh.is_some() && c.lh.is_some() && !space(&a) && !space(&c) && a.oy == c.oy {
            let h = py::max(a.lh.unwrap(), c.lh.unwrap());
            if h > 0.0 && !truthy(a.a) && !truthy(c.a) {
                letter_gaps.push((c.l.unwrap() - a.r.unwrap()) / h);
            }
        }
    }
    let letter_gap = if letter_gaps.is_empty() { 0.0 } else { py::median(letter_gaps) };
    // the dots in a table of contents can stand in the same word as the entry and the page number
    // (»borders............1«): a stripe of more than three full stops is its own word, so the line step can count it
    // as air (without_dots)
    let mut k = 0;
    while k < chars.len() {
        let mut j = k;
        while j < chars.len() && chars[j].r().ch() == "." {
            j += 1;
        }
        for m in k..j {
            chars[m].w().dot = j - k > 3;
        }
        k = j.max(k + 1);
    }
    // the dots of a leader set apart, »Overlays . . . . 7«, stand at one pitch, within two em: the first of
    // them is no full stop of the item and the last no point of the number, however close they stand (at_pitch). More
    // than three stand apart from the item and the number: a sentence's full stop and the three dots after it are none
    let stops: Vec<usize> = (0..chars.len()).filter(|&k| !space(&chars[k].r()) && chars[k].r().lh.is_some()).collect();
    let step = |a: usize, b: usize| {
        let (a, b) = (chars[stops[a]].r(), chars[stops[b]].r());
        let d = b.ll.unwrap() - a.ll.unwrap();
        (a.ch() == "." && b.ch() == "." && a.oy == b.oy && 0.0 < d && d <= 2.0 * a.size.unwrap_or(a.lh.unwrap())).then_some(d)
    };
    let mut k = 0;
    while k + 1 < stops.len() {
        let mut j = k + 1;
        if let Some(d) = step(k, j) {
            while j + 1 < stops.len() && step(j, j + 1).is_some_and(|e| (e - d).abs() <= EDGE_NOISE * chars[stops[k]].r().lh.unwrap()) {
                j += 1;
            }
            let ends = [k > 0 && stops[k - 1] + 1 == stops[k], j + 1 < stops.len() && stops[j] + 1 == stops[j + 1]];
            if j - k + 1 - ends.iter().filter(|e| **e).count() > 3 {
                // »U.S. . . . .«: a word whose last letter stands after a full stop ends with its own
                let word: Vec<G> = chars[..stops[k]].iter().rev().take(3).cloned().collect();
                let short = word.windows(3).any(|w| w[1].r().ch() == "." && [&w[0], &w[2]].iter().all(|g| g.r().ch().chars().all(|c| c.is_alphabetic())));
                // and so does a word whose full stop stands off the pitch of the dots after it, by more than those differ
                // among themselves: »Inc. . . . .«, 0.528 em from the first dot where the dots stand 0.5 em apart
                let steps: Vec<f64> = (k..j).filter_map(|m| step(m, m + 1)).collect();
                let (lo, hi) = (py::min_of(steps[1..].iter().copied()), py::max_of(steps[1..].iter().copied()));
                let off = py::max(steps[0] - hi, lo - steps[0]) > (hi - lo) + PITCH_NOISE * chars[stops[k]].r().size.unwrap_or(0.0);
                let list = ellipsis_and_stop(&(k..=j).map(|m| chars[stops[m]].r().ll.unwrap()).collect::<Vec<_>>());
                for &m in stops[k + (ends[0] && (short || off)) as usize..=j].iter().filter(|_| !list) {
                    chars[m].w().dot = true;
                }
            }
        }
        k = if step(k, k + 1).is_some() && j > k + 1 { j } else { k + 1 };
    }
    // and where a word ends that pdfium wrote no space after (word_spaces, word_ends)
    let ends = word_ends(chars, &word_spaces(chars), letter_gap);
    let mut rd = WordRead { right, read_down, mirror, left, fonts, letter_gap, out: vec![], cur: vec![], head: None, sol: true,
                            brk: "line".into(), typed: None, typed_w: 0.0, typed_from: None };
    let mut prev_glyph: Option<G> = None;
    let mut prev_at = 0;
    for (k, g) in chars.iter().enumerate() {
        let ch = g.r().clone();
        let c = ch.ch();
        if rd.cur.last().is_some_and(|l| ch.dot != l.r().dot) && !space(&ch) {
            flush(&mut rd, Some("layout"));
        }
        if yes(ch.bind) {
            let nxt = chars[k + 1..].iter().find(|x| {
                let x = x.r();
                x.lh.is_some() && !space(&x)
            });
            rd.cur.push(g.clone()); // the hyphen stands last on the line
            let glued = joins(prev_glyph.as_ref(), g, nxt, line_spacing);
            flush(&mut rd, Some("line"));
            prev_glyph = None;
            rd.sol = true;
            if glued {
                rd.head = rd.out.last().cloned(); // the next word is the tail
            }
            continue;
        }
        if "\r\n".contains(c) {
            if yes(ch.r#gen) && (on_mark(k, chars, &rd) || side_by_side(k, chars, &rd)) {
                continue;
            }
            flush(&mut rd, Some("line"));
            rd.typed_from = None;
            prev_glyph = None;
            rd.sol = true;
            continue;
        }
        if space(&ch) {
            if yes(ch.accent) {
                // beside an accent that left (marks_on_letters)
                flush(&mut rd, Some("accent"));
                prev_glyph = None;
                continue;
            }
            if !yes(ch.r#gen) {
                // a space in the file right after a ligature - one glyph for several letters, each of them in its box -
                // that begins inside it, where the page shows no air - the glyph after it begins where the ligature
                // ends - is no word's end: »fi led«, »Signifi cant«, »Offi cer« for »filed«, »Significant«, »Officer«.
                // A space after a letter is a space, air or none: the »f« of »of« reaches over the space after it, »of
                // BOE«, and »profit for« has none. Only in a script written from the left with spaces between its words
                // (left_written): the joined letters at the end of an Arabic word share a box too, and the word after
                // them is another
                let n = rd.cur.len();
                let ligature = n >= 2 && {
                    let (a, b) = (rd.cur[n - 2].r(), rd.cur[n - 1].r());
                    a.ll.is_some() && a.ll == b.ll && a.lr == b.lr
                };
                let inside = ligature && rd.cur.last().is_some_and(|before| {
                    let b = before.r();
                    let nxt = chars[k + 1..].iter().find(|x| {
                        let x = x.r();
                        x.lh.is_some() && !space(&x)
                    });
                    let tol = EDGE_NOISE * b.lh.unwrap_or(0.0);
                    nxt.is_some_and(|n| {
                        let n = n.r();
                        b.lh.is_some_and(|h| h > 0.0) && left_written(&b, &n) && ch.ll.is_some_and(|l| l < b.lr.unwrap() - tol)
                            && (n.ll.unwrap() - b.lr.unwrap()).abs() <= tol
                    })
                });
                if inside {
                    continue;
                }
                // a real space glyph: the spaces typed in a row before the next word, and their advance
                let more = rd.cur.is_empty() && rd.brk == "typed";
                let run_on = rd.cur.is_empty() && rd.typed_from.is_some();
                flush(&mut rd, Some("typed"));
                rd.typed_from = if run_on { rd.typed_from } else { ch.ll };
                rd.typed = Some(if more { format!("{}{}", rd.typed.as_ref().expect("can only concatenate str"), c) } else { c.to_string() });
                rd.typed_w = if more { rd.typed_w + ch.lr.unwrap() - ch.ll.unwrap() } else { ch.lr.unwrap() - ch.ll.unwrap() };
                prev_glyph = None;
                continue;
            }
            // a space pdfium generated: none before a mark set on the letter before it (on_mark); on a letter-spaced
            // line it must be a word space above the tracking
            if on_mark(k, chars, &rd) {
                continue;
            }
            let nxt = chars[k + 1..].iter().find(|x| {
                let x = x.r();
                x.lh.is_some() && !space(&x)
            });
            // nor between two boxes of a comb field (one_comb)
            if rd.cur.last().zip(nxt).is_some_and(|(a, b)| one_comb(&a.r(), &b.r())) {
                continue;
            }
            let tracking = ch.tracking.unwrap();
            let Some(prev) = prev_glyph.clone().filter(|_| {
                nxt.is_some_and(|n| !"\r\n".contains(n.r().ch())) && !(tracking < TRACKED || tracking > 5.0)
            }) else {
                flush(&mut rd, Some("layout"));
                prev_glyph = None;
                continue;
            };
            let nxt = nxt.unwrap().r();
            let plh = prev.r().lh.unwrap();
            let gap = (nxt.ll.unwrap() - prev.r().lr.unwrap()) / if plh != 0.0 { plh } else { 1.0 };
            if gap - tracking >= WORD_GAP {
                flush(&mut rd, Some("layout"));
                prev_glyph = None;
            } else if yes(ch.spaced_out) {
                prev.w().spaced = Some(gap); // the air between two letters of a word spaced out
            }
            continue;
        }
        let (l, b, r, t) = ch.bx();
        if r > l && !ch.is_hidden() {
            widths.push(r - l);
        }
        if t > b && !ch.is_hidden() {
            heights.push(t - b);
        }
        if ends[k] && prev_glyph.as_ref().is_some_and(|p| !one_comb(&p.r(), &ch)) && prev_at + 1 == k && !rd.cur.is_empty() {
            flush(&mut rd, Some("layout"));
        }
        rd.cur.push(g.clone());
        prev_glyph = Some(g.clone());
        prev_at = k;
    }
    flush(&mut rd, None);
    (rd.out, widths, heights)
}

/// A glyph's or word's weight as a number: pdfium's weight from the font descriptor when it lies on the standard
/// 100-1000 scale (IDSans-Bold 680, IDSans-DemiBold 560, ScalaSans Regular 440: every distinct weight is its own face,
/// compared within the document, never against a threshold), else 700 or 400 from the font name (CID fonts report
/// 3304-3716, which says nothing). A font whose NAME says bold weighs at least 600 whatever the descriptor says: a PDF
/// without a weight field gets pdfium's guess from the stem width, and the guess gives Computer Modern's bold SFBX1000
/// the same 250 as the regular SFRM1000, Arial-BoldMT 235 or 400 beside Arial 400, Verdana-Bold 400 beside Verdana
/// 400 - thirteen bold-named fonts in the test documents weighed no more than their document's body, and every bold
/// heading set in them was the body's face. The name is the designer's word; the number only refines it (680 against
/// 560 stays two faces).
pub fn weight_of(weight: Option<i64>, font: Option<&str>) -> i64 {
    let wt = weight.unwrap_or(0);
    let name = font.unwrap_or("");
    let bold = bold_name().is_match(name.rsplit('+').next().unwrap_or(""));
    if (100..=1000).contains(&wt) {
        return if bold { wt.max(600) } else { wt };
    }
    if bold { 700 } else { 400 }
}

/// The word's characters as they are written (a glyph its name says is that character, named_char), in runs of how
/// they look (looks) and where they link to (page_links): [(text, bits, target)], the bits BOLD and ITALIC, and
/// UNDERLINE and STRIKE from word_decorations, the target None where no link lies on the character. They keep
/// where a look or a link changes inside a word. Text is never marked up until it is written (styled).
pub fn inline_runs(chars: &[G]) -> Inline {
    let mut out: Inline = vec![];
    for c in chars {
        let c = c.r();
        let (t, bits, target) = (c.shown.clone().unwrap_or_else(|| c.ch().to_string()), c.look, c.uri.clone());
        match out.last_mut() {
            Some(last) if last.1 == bits && last.2 == target => last.0.push_str(&t),
            _ => out.push((t, bits, target)),
        }
    }
    out
}

/// How the word's letters and digits are set, as a page shows them, counted: {(face, size, looks, colour): letters}
/// - the face's name without its subset prefix (face), the size it is drawn in to half a point (half_point), BOLD and
/// ITALIC (looks) and the fill colour (r, g, b) or None. Only drawn glyphs: an OCR layer's font is its engine's choice,
/// not the type on the page (is_drawn). A section's style is the one most of its letters have (write).
pub fn glyph_styles(chars: &[G]) -> Styles {
    let mut out: Styles = IndexMap::default();
    for c in chars {
        let c = c.r();
        if unicode::str_isalnum(c.ch()) && yes(c.drawn) {
            *out.entry((face(c.font.as_deref()), half_point(c.size).map(F), c.look & (BOLD | ITALIC), c.colour)).or_default() += 1;
        }
    }
    out
}

/// A size in points to the nearest half point - 9.96 (TeX's 10 pt) and 10.02 are 10, 10.5 stays - or None for a
/// glyph without a size.
pub fn half_point(size: Option<f64>) -> Option<f64> {
    match size {
        Some(s) if s != 0.0 && s > 0.0 => Some((s * 2.0 + 0.5).floor() / 2.0),
        _ => None,
    }
}

/// Per-property counts of original alphanumeric characters, before any output syntax or word glue. Font names retain
/// their variants (only the PDF subset prefix is removed) but never decide continuation. Size is in points to two decimals.
/// Missing measurements have no votes; None under background-color means measured absence of a fill. Decorations are
/// measured on the words after the characters have been counted (word_decorations); fills are not measured. Capitals count
/// only cased letters.
///
/// In a word that cannot be read, of two glyphs or more and at least half of them without a character (as in
/// garbled::mark_garbled), these glyphs count too, as they have a font, a size and a weight: a title in one font and the
/// paragraph under it in another are two texts, also where the second font has no map from its glyphs to characters.
pub fn word_style(chars: &[G]) -> Style {
    const UNKNOWN: &str = "\u{fffd}";
    let mut out: Style = IndexMap::default();
    let unread = chars.len() > 1 && 2 * chars.iter().filter(|c| c.r().ch() == UNKNOWN).count() >= chars.len();
    for c in chars {
        let c = c.r();
        if !unicode::str_isalnum(c.ch()) && !(unread && c.ch() == UNKNOWN) {
            continue;
        }
        let size = c.size.unwrap();
        let s = c.ch();
        let values: [(&'static str, Value); 9] = [
            ("font-family", if c.font.as_deref().is_some_and(|f| !f.is_empty()) { Value::Str(face(c.font.as_deref())) } else { Value::None }),
            ("font-size", if size > 0.0 { Value::Float(F(py::round_to(size, 2))) } else { Value::None }),
            ("font-weight", if c.font.as_deref().is_some_and(|f| !f.is_empty()) || (100..=1000).contains(&c.weight.unwrap_or(0)) {
                Value::Int(weight_of(c.weight, c.font.as_deref()))
            } else {
                Value::None
            }),
            ("font-style", match c.italic { Some(i) => Value::Str(if i { "italic" } else { "normal" }.into()), None => Value::None }),
            ("color", match c.colour { Some(k) => Value::Colour(k), None => Value::None }),
            ("background-color", Value::None),
            ("underline", Value::Bool(false)),
            ("line-through", Value::Bool(false)),
            ("all-caps", if unicode::str_isupper(s) || unicode::str_islower(s) { Value::Bool(unicode::str_isupper(s)) } else { Value::None }),
        ];
        for (key, value) in values {
            if value != Value::None || key == "background-color" {
                *out.entry(key).or_default().entry(value).or_default() += 1;
            }
        }
    }
    out
}

/// pdfium's characters -> words. pdfium marks the spaces it generated itself (FPDFText_IsGenerated); it decides
/// them from glyph shapes and is wrong on letter-spaced headings ("ANBEFAL ING"). Geometry instead: the loose char
/// box is the font's own advance, so the gap between two loose boxes is the extra spacing the layout added. On a
/// letter-spaced line that extra spacing is uniform (tracking), and a generated space stands only where the gap is a
/// word space above the tracking. Real space glyphs always break; on lines that are not letter-spaced, or whose font
/// metrics are unusable (loose boxes overlapping), pdfium's word breaks stand as they are. `hidden` is hidden_glyphs: a
/// word is cut where it goes from visible to hidden, and the page's glyph width and height are measured on what is
/// visible.
///
/// Everything is measured in the page's reading direction (reading_direction): if the page is rotated, each glyph's
/// boxes and baseline are rotated into the text's frame, and the glyph's angle is its angle against that frame. The
/// reading direction is returned too, so the drawn things can be rotated with it. `own` gives the names the file
/// gives its fonts' codes (file_glyph_names), read when a glyph needs them.
#[allow(clippy::too_many_arguments)]
pub fn words_in_stream(tp: &TextPage, links: &[Link], programs: &crate::fonts::Programs, hidden: Option<&IndexMap<usize, Ways>>,
                       own: Option<&Own>, unlike: Option<Unlike>, ocr: &BTreeSet<usize>) -> (Vec<W>, f64, f64, (f64, bool)) {
    let (chars, fonts) = glyphs_read(tp, links, programs, hidden, own, ocr);
    let chars = read_once(chars);
    coded_fonts(&chars);
    shapes_read(&chars, unlike);
    let (chars, direction, read_down, left, right, mirror) = reading_frame(chars, tp);
    grid_fonts(&chars, &fonts);
    line_tracking(&chars);
    let (words, widths, heights) = words_read(&chars, right, read_down, mirror, left, &fonts);
    (words, if widths.is_empty() { 5.0 } else { py::median(widths) }, if heights.is_empty() { 10.0 } else { py::median(heights) },
     (direction, mirror))
}
