//! The layout, what the page is made of: the words as the layout reads them (Word), the runs a stream writes on
//! a line (runs_of), the visual lines (lines_of), the air between words on a line (Gap, gaps_of), and the page's
//! word gap (word_gap_em).
use crate::apart;
use crate::boundaries::square_em;
use crate::drawing::{drawing_of, drawn_bullets, like_colour, rule_key, tiles, word_decorations, word_fills, Drawing, LinePiece, Rule, RuleKey, IMAGE_WORD};
use crate::fonts;
use crate::frame::{in_square, script, wide, SPACELESS};
use crate::glyphs::Own;
use crate::hidden;
use crate::links::Link;
use crate::paint::{Box4, Colour4};
use crate::pdfium::{Document, Page};
use crate::shapes;
use crate::words::words_in_stream;
use crate::maps::IndexMap;
use std::collections::BTreeSet;
use crate::geometry::{in_slice, overlaps, Slot, EDGE_NOISE, SLICE_REACH};
use crate::glyphs::NOISE;
use crate::hidden::WIDE;
use crate::py;
use crate::records::{next_id, Id, RawWord, Rec, Value, F, W};
use crate::unicode;
use crate::maps::{HashMap, HashSet};

/// A word as the layout reads it: its text, its left and right edges, its baseline (y), its line height - the font's
/// own measure, the word's em - its median glyph width, its place in the stream (soi), how it looks, where it links,
/// its rotation from horizontal, from the file (0.0 is horizontal: the matrix's rounding is out), and pdfium's full
/// record (raw), so nothing is thrown away.
#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub x: f64,
    pub r: f64,
    pub y: f64,
    pub lh: f64,
    pub cw: f64,
    pub soi: usize,
    pub font: String,
    pub weight: i64,
    pub italic: bool,
    pub colour: Option<(u32, u32, u32)>,
    pub link: Option<String>,
    pub degrees: f64,
    pub raw: Option<W>,
    pub id: u64,
}

impl Id for Word {
    fn id(&self) -> u64 {
        self.id
    }
}

impl Word {
    pub fn slot(&self) -> Slot {
        Slot { y: self.y, lh: self.lh, degrees: self.degrees }
    }
    /// raw's field, where it has a raw.
    fn raw_size(&self) -> Option<f64> {
        self.raw.as_ref().and_then(|r| r.r().size)
    }
    /// `w.raw.size or w.lh`: its size, the size it is drawn in where that is known.
    pub fn em(&self) -> f64 {
        match self.raw_size() {
            Some(s) if s != 0.0 => s,
            _ => self.lh,
        }
    }
    /// drawn on the page: not a word of an OCR layer
    pub fn painted(&self) -> bool {
        self.raw.as_ref().and_then(|r| r.r().painted).unwrap_or(true)
    }
    fn raw_box(&self) -> Option<(f64, f64, f64, f64)> {
        self.raw.as_ref().and_then(|r| r.r().box_)
    }
}

pub type Wd = Rec<Word>;

/// The largest word - the one with the greatest height; on a tie, the first. Of the words that stand on the line, not
/// of the math built in two dimensions in it (built_of), where there are such: a line stands where its text stands, not
/// where a numerator stands over it - »∇w 1 (x)« is 13.2 pt high in CMSY10 over »that«'s 10.0 - nor where a big sign
/// that hangs under it is set.
pub fn largest(words: &[Wd]) -> Wd {
    let own: Vec<&Wd> = words.iter().filter(|w| !built_piece(&w.r())).collect();
    let pool: Vec<&Wd> = if own.is_empty() { words.iter().collect() } else { own };
    py::max_by_key(pool.into_iter(), |w| w.r().lh).expect("max() arg is an empty sequence").clone()
}

/// The word is math built in two dimensions set in a line (built_of): a piece of a fraction, a big sign that hangs
/// under the point it is set at (words_in_stream), its limits or a script set on it - which says nothing of where the
/// line stands. A big sign that stands on no line, around several, says where it stands itself.
pub fn built_piece(w: &Word) -> bool {
    w.raw.as_ref().is_some_and(|r| r.r().built == Some(true))
}

/// Consecutive words in the stream on the same line. Can span several boxes on one line.
#[derive(Clone, Debug)]
pub struct Run {
    pub idx: usize,
    pub words: Vec<Wd>,
}

impl Run {
    pub fn baseline(&self) -> f64 {
        largest(&self.words).r().y
    }
    pub fn x(&self) -> f64 {
        py::min_of(self.words.iter().map(|w| w.r().x))
    }
    pub fn r(&self) -> f64 {
        py::max_of(self.words.iter().map(|w| w.r().r))
    }
}

/// The air between two words that stand side by side on a line. An interval, not a point.
#[derive(Clone, Debug)]
pub struct Gap {
    pub lo: f64,
    pub hi: f64,
    pub left: Wd,
    pub right: Wd,
    /// at least WIDE times the page's word gap
    pub wide: bool,
    /// lines the stripe through the gap stands as a wide gap
    pub depth: i64,
    /// lines the stripe stands between two numbers
    pub number_depth: i64,
    /// the gap separates two boxes
    pub boundary: bool,
    /// the stripe goes through a gap between two words in the page's own font: a table's gutter
    pub text_stripe: bool,
    /// the gap is spaces on a grid (on_grid): never a boundary, unless a drawn rule goes through it
    pub grid: bool,
    /// the gap is one cell beside a word in monospace (on_grid): a word gap, never wide
    pub space: bool,
    /// the gap is between two groups of digits of one number (boundaries_of): never a boundary
    pub group: bool,
    /// the word gap its air is held against: the page's, or its squares' (boundaries_of)
    pub ws: f64,
    pub id: u64,
}

impl Id for Gap {
    fn id(&self) -> u64 {
        self.id
    }
}

pub type Gp = Rec<Gap>;

impl Gap {
    pub fn new(lo: f64, hi: f64, left: Wd, right: Wd) -> Gap {
        Gap { lo, hi, left, right, wide: false, depth: 0, number_depth: 0, boundary: false, text_stripe: false, grid: false,
              space: false, group: false, ws: 0.0, id: next_id() }
    }

    /// The air of the gap is one space the file types: one space glyph stands in it, and the air is no wider than the
    /// space's advance (within EDGE_NOISE of the glyph height) - measured between the two words' advances, which the
    /// space fills: »1« of »図 1« ends its ink short of its advance. Beside a glyph set in a square (squared) it is the
    /// word gap its writer sets, never wide: a script without spaces types one where its writer sets one - between a
    /// figure's number and its title, the ideographic space »　« of »図 1　職業生活での強いストレス等の状況«, a surname and a given name,
    /// »新井　聡«, the year and the month of a date, »平成 18 年 ３月 31 日« - and as wide as half a square or a square, it stood
    /// out as air: the title stood apart from its number, after the chart under it. Two or more typed in a row, or air
    /// wider than the space, set things apart as air does.
    pub fn typed(&self) -> bool {
        let right = self.right.r();
        let left = self.left.r();
        let (rr, lr) = (right.raw.as_ref().unwrap().r(), left.raw.as_ref().unwrap().r());
        let space = rr.space.clone().unwrap_or_default();
        let air = rr.start.unwrap() - lr.end.unwrap();
        rr.brk.as_deref() == Some("typed") && py::len(&space) == 1 && air <= rr.space_w + EDGE_NOISE * self.em()
    }

    pub fn em(&self) -> f64 {
        let m = py::median([self.left.r().lh, self.right.r().lh]);
        if m != 0.0 { m } else { 1.0 }
    }

    /// The air in em. A glyph of Chinese or Japanese is set in a square, square after square, and its ink stands where
    /// it stands in it: »。« in its lower left corner, »、« at the end of a line hung half into the margin. The square it
    /// leaves empty is its own, no air between it and the next - the air on that side is measured from the square
    /// (in_square, the advance): after »研究报告。« the next square »报« follows at once, 0.6 em of ink away. Beside a square
    /// the word on the other side is measured by its advance too, as the square is: a word of Latin set on its side in
    /// a line down the page has ink that says nothing of the air along the line - »Twitter« over »投稿まとめサイト«.
    pub fn width(&self) -> f64 {
        let (lo, hi) = if set_in_square(&self.left.r(), -1) || set_in_square(&self.right.r(), 0) {
            (self.left.r().raw.as_ref().unwrap().r().end.unwrap(), self.right.r().raw.as_ref().unwrap().r().start.unwrap())
        } else {
            (self.lo, self.hi)
        };
        py::max(hi - lo, 0.0) / self.em()
    }
}

/// A visual line: runs that stand in each other's slice, none of whose words stands over another on another line.
#[derive(Clone, Debug)]
pub struct Line {
    pub runs: Vec<Run>,
    /// the line's largest word - its baseline is the line's
    pub ref_: Wd,
    /// ordered by x
    pub words: Vec<Wd>,
    pub gaps: Vec<Gp>,
    /// the line cut at its boundaries (boxes_of)
    pub boxes: Vec<Bx>,
    /// words that stand joined to the word before (Box.text)
    pub glued: HashSet<u64>,
    pub id: u64,
}

impl Id for Line {
    fn id(&self) -> u64 {
        self.id
    }
}

impl Line {
    pub fn baseline(&self) -> f64 {
        self.ref_.r().y
    }
}

pub type Ln = Rec<Line>;

/// The word's last (k=-1) or first (k=0) glyph is set in a square (in_square) and drawn: the square is the glyph's
/// place where the font draws the page. An OCR layer's text is invisible, set by the OCR engine over the image it read,
/// each word stretched to where it read it, and its advances and spaces say nothing of the squares on the page: the
/// labels and values of a scanned form came apart - as an OCR layer is no grid (on_grid).
pub fn set_in_square(w: &Word, k: i64) -> bool {
    let c: String = if k == -1 {
        w.text.chars().last().map(|c| c.to_string()).unwrap_or_default()
    } else {
        w.text.chars().next().map(|c| c.to_string()).unwrap_or_default()
    };
    in_square(&c) && w.painted()
}

/// A word of a script written without spaces (SPACELESS): it has letters, and all of them are of such a script -
/// »2026年３月期第１四半期«, »“依法纳«.
pub fn spaceless(w: &Word) -> bool {
    let letters: Vec<char> = w.text.chars().filter(|&c| unicode::isalpha(c)).collect();
    !letters.is_empty() && letters.iter().all(|c| SPACELESS.contains(&script(&c.to_string()).as_str()))
}

/// The page's own word gap: the median of the air between two words that stand on the same baseline in the
/// same font. A measurement, not a choice - it is the reference x is held up against in step 3.
pub fn page_word_gap(words: &[Wd]) -> f64 {
    let sp: Vec<f64> = words.iter().zip(words.iter().skip(1)).filter_map(|(a, b)| {
        let (a, b) = (a.r(), b.r());
        (a.y == b.y && b.x > a.r && (a.lh - b.lh).abs() < 0.01).then(|| b.x - a.r)
    }).collect();
    if sp.is_empty() { 0.0 } else { py::median(sp) }
}

/// Words in a slice: `in_slice(a, b)` of two words.
pub fn in_slice_w(a: &Word, b: &Word) -> bool {
    in_slice(&a.slot(), &b.slot(), SLICE_REACH)
}

/// The baselines the page shows to be two lines: (size, lower y, upper y).
pub type Pairs = HashSet<(i64, F, F)>;

/// The baselines the page shows to be two lines: two words of text in one size, in whole points, that stand over each
/// other on two baselines in each other's slice, their ink clear of each other - {(size, lower y, upper y)}. A head set
/// solid on two lines stands in its own slice: »Other Debt« over »Securities«, 7.6 pt apart in a 10.5 pt band. Two
/// copies of a word stand across each other, not over each other. A word of text has two letters or digits at least, no
/// more air between its glyphs than a word gap (sp), and is no piece of math built in two dimensions (built_of): a mark
/// over or under its letter, a piece of a tall bracket and a script over a script stand over another glyph on the line
/// they belong to - »ّ« over its letter, the pieces of the brackets around a matrix and »′« over »ij«; and »44«, which
/// the text layer glued from the »4« of two denominators 70 pt apart, stood under »cos« between them.
pub fn two_lines(words: &[Wd], sp: f64) -> Pairs {
    let mut out: Pairs = HashSet::default();
    let mut ws: Vec<Wd> = words.iter().filter(|w| {
        let w = w.r();
        let Some(raw) = w.raw.as_ref() else { return false };
        let raw = raw.r();
        w.degrees == 0.0 && raw.box_.is_some() && raw.built != Some(true)
            && w.text.chars().filter(|&c| unicode::isalnum(c)).count() >= 2 && raw.lead.unwrap_or(0.0) <= sp
    }).cloned().collect();
    ws.sort_by(|a, b| a.r().y.partial_cmp(&b.r().y).unwrap_or(std::cmp::Ordering::Equal));
    let ys: Vec<f64> = ws.iter().map(|w| w.r().y).collect();
    for (i, v) in ws.iter().enumerate() {
        let v = v.r();
        let end = bisect_right(&ys, v.y + v.lh);
        for w in &ws[(i + 1).min(end.max(i + 1))..end.max(i + 1)] {
            let w = w.r();
            if py::round(w.lh) != py::round(v.lh) || w.y - v.y <= NOISE * py::max(v.lh, w.lh) {
                continue;
            }
            if !overlaps(v.x, v.r, w.x, w.r) || !in_slice_w(&v, &w) {
                continue;
            }
            if w.raw_box().unwrap().1 >= v.raw_box().unwrap().3 - EDGE_NOISE * v.lh {
                out.insert((py::round(v.lh), F(v.y), F(w.y)));
            }
        }
    }
    out
}

/// `bisect.bisect_right(a, x)`
pub fn bisect_right(a: &[f64], x: f64) -> usize {
    let (mut lo, mut hi) = (0, a.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if x < a[mid] { hi = mid } else { lo = mid + 1 }
    }
    lo
}

/// Words a and b stand in one size on two baselines the page shows to be two lines (two_lines).
pub fn on_two_lines(a: &Word, b: &Word, pairs: &Pairs) -> bool {
    py::round(a.lh) == py::round(b.lh) && pairs.contains(&(py::round(a.lh), F(py::min(a.y, b.y)), F(py::max(a.y, b.y))))
}

/// (3) The runs: words in a row in stream that stand on the same line.
///
/// The PDF places text by setting a point and writing along the line, and pdfium gives us
/// that point. The word's baseline is that number - we do not compute it from the letters' boxes. Two words
/// set on the same line of text have the same baseline, bit for bit.
///
/// Measured over eight documents, the difference in baseline between two words in a row: 37075 are zero bit for
/// bit, 146 are under a hundredth of a point (rounding, not placement), and 968 are
/// clearly offset.
///
/// A word belongs to the run when both hold:
///
///   x             goes back at most one of the page's word gaps from the word before. If x goes further back, a new
///                 run begins. "Sent the credential ..." comes right after "Items" in stream, but stands 272 pt to the
///                 left of it.
///   y             the baseline is the same as the word before's, or the two stand in each other's slice (in_slice). So
///                 "¹Independent" stands in one run, even though the one has its own baseline. A word in the run's
///                 size - its largest, in whole points - or larger stands on the baseline or in the slice of each word
///                 of the run in that size too, not only of the word before: a row's cells centred between the two
///                 lines of the cell beside them stand in the slice of both, and through them stream climbed from the
///                 cell's lower line to its upper one in one run - »S-Rating« (416,4), »Anzahl 16.178 14.682« (421,0),
///                 »Die Kennzahl …« (425,6), whose lines were then woven word by word into »Lieferanten, Die Kennzahl
///                 die zum berichtet …« (»Ændring på Nørre af Allé brosten …«). A smaller word is measured only against
///                 the word before, as before: a superscript and a subscript stand in the slice of what they are set
///                 on, not in each other's (»v (1) j < v (2) j«), and a small subscript not always in the slice of the
///                 line's text (»𝑚 𝑐« in »|𝑚 𝑑 − 𝑚 𝑐 |«). A word in the run's size does not stand on a baseline the
///                 page shows to be another line than a word of the run in that size (two_lines): stream wrote a head
///                 over two lines set solid cell by cell, and climbed from the lower line of one cell, »Securities«, to
///                 the upper of the next, »Hedge Funds and«, whose lines were then woven into »Hedge Other Funds Assets
///                 and«.
///
///   angle         the word stands in the angle of the word before: a line runs in one direction. A head turned on its
///                 side and a year beside it in the page's direction, bottom-aligned on one baseline, were one run, and
///                 »2025« and »2024« were read with the turned heads.
///
/// There are no scripts: to say that something is superscript or subscript is an interpretation, like saying that
/// something is a heading. The word stands as it is, with its baseline, its size and its font, and between two words in
/// the run there is a space.
///
/// A run says that these words were written in one stretch on one line. Not that they are one cell: it can cover
/// several boxes ("alpha    beta" stands in one stretch), and a box can cover several runs. A run is a section to begin
/// with.
pub fn runs_of(words: &[Wd]) -> Vec<Run> {
    let sp = page_word_gap(words);
    let pairs = two_lines(words, sp);
    let mut out: Vec<Run> = vec![];
    let mut levels: Vec<Wd> = vec![]; // the run's words, one for each baseline and size
    // Superscript and subscript on the same word stand above each other: »l« under »1k« in »AR 1k l«, »50« under »bb«
    // in »AP bb 50«. The word begins where the word before begins, the two stand right after the word they are set on -
    // at most a word gap after it - and both are smaller than that word and stand in its slice. Two lines of a cell in
    // a smaller size beside the row's label across the gutter are no scripts on it: »true[« over »false]« beside »2.
    // Boolean« were read as one line, »false] true[«.
    let under_word_before = |w: &Word, f: &Word, l: &Run| {
        if l.words.len() < 2 {
            return false;
        }
        let a = l.words[l.words.len() - 2].r();
        (w.x - f.x).abs() <= sp && overlaps(w.x, w.r, f.x, f.r) && f.x <= a.r + sp && w.lh < a.lh && f.lh < a.lh
            && in_slice_w(&a, w) && in_slice_w(&a, f)
    };
    for g in words {
        let w = g.r();
        let f = out.last().map(|r| r.words.last().unwrap().clone());
        let top = levels.iter().map(|v| py::round(v.r().lh)).max().unwrap_or(0);
        let joins = match &f {
            None => false,
            Some(f) => {
                let f = f.r();
                w.degrees == f.degrees && (w.x >= f.r - sp && (w.y == f.y || in_slice_w(&f, &w) && (
                    py::round(w.lh) < top || levels.iter().filter(|v| py::round(v.r().lh) == top).all(|v| {
                        let v = v.r();
                        v.y == w.y || in_slice_w(&v, &w) && !on_two_lines(&v, &w, &pairs)
                    })))
                    || under_word_before(&w, &f, out.last().unwrap()))
            }
        };
        if joins {
            out.last_mut().unwrap().words.push(g.clone());
        } else {
            out.push(Run { idx: out.len(), words: vec![g.clone()] });
            levels = vec![];
        }
        if !levels.iter().any(|v| v.r().y == w.y && v.r().lh == w.lh) {
            levels.push(g.clone());
        }
    }
    out
}

/// the dashes a range is written with, »12 –13«, and a table writes for a value it does not have
pub const DASHES: &str = "-‐‒–—−";

/// Word m stands raised on word w: smaller, and over its baseline, each beyond noise - a note mark, an exponent. Two
/// labels of a pie's slices in one size, »68« and »89« 0.000015 pt apart in height, are not.
pub fn raised_on(m: &Word, w: &Word) -> bool {
    m.lh < (1.0 - NOISE) * w.lh && m.y > w.y + NOISE * w.lh
}

/// Word m is a mark set on word w: raised on it (raised_on), right after its end at air that is not wide against the
/// word gap ws, w a word of text or a value - a letter or a digit, or the dash for none. The mark is no word or value
/// of its own: it is read with w, and the number rule's stripe and a list's point do not stand between the two. »–¹«
/// under each of the last four periods, where the stripe between the dash and its note mark ran down through the dashes
/// under it and the note marks stood in four columns of their own; »1 990 *« and »67.6 *«, each value marked as a break
/// in the series, where the marks made a column after each column of 2019. A number beside the piece of a tall bracket
/// is none, the entries of a matrix. Nor is a smaller word raised far from w: the axis labels of a chart that stand on
/// one line with others, »300« and »0« 32 em apart, broke the stripes of the axis under them. Nor is a word of an OCR
/// layer, which is not drawn (painted): its size and baseline are the engine's guesses - »ydx« 0.94 times the size of
/// the number »222.« before it and 0.144 pt higher.
pub fn set_on(m: &Word, w: &Word, ws: f64) -> bool {
    raised_on(m, w) && 0.0 <= m.x - w.r && m.x - w.r < WIDE * ws && m.painted() && w.painted()
        && (w.text.chars().any(unicode::isalnum) || !w.text.is_empty() && w.text.chars().all(|c| DASHES.contains(c)))
}

/// The dots in a table of contents: words side by side that are only full stops, more than three in all - three is an
/// ellipsis. They fill the gap between the item and the page number and are air, not text: »......« and ». . . . .«.
/// Stream writes them one after the other: full stops written apart are each their own - the sentence's last word in
/// four attention figures above each other on the page, which stand on one line in the frame of their turned text. And
/// they stand close, within an em of each other, or at one pitch, within two (at_pitch): a full stop further from the next is a value of its own, ».« for no
/// figure in each column of a table (»2025 Q1« in table 2.4). Measured over the test documents, in the dots' font size:
/// leaders stand 0-0.75 em apart (0.63 in TeX's contents), the values of tables 2.25 em and more.
///
/// Three dots or fewer are a leader too where a long item cut it short: stream writes them right after the item's last
/// word, within an em, after a letter or a digit, and they end where the leaders of the page's other lines end, within an em (ends) - ».« and
/// »...« after »Alder + familiens uddannelse« and »… indkomst« in tabel 6.7, where »Alder ……« has the full leader,
/// stood as a column of their own. The full stop after a formula, written apart from its last letter, ends where no
/// leader does (»O i = A i /l i .«).
pub fn without_dots(words: &[Wd], ends: &[f64]) -> Vec<Wd> {
    let mut out = vec![];
    let pieces = dot_pieces(words);
    for (k, p) in pieces.iter().enumerate() {
        if !dots(p) {
            out.extend(p.iter().cloned());
            continue;
        }
        let before = if k > 0 { pieces[k - 1].last().cloned() } else { None };
        // a form's field or box at the end of the dots stands on their line, after the text they run from
        let drop = || {
            for w in p {
                let raw = w.r().raw.clone();
                let Some((a, z)) = raw.as_ref().and_then(|r| r.w().field_marks.take()) else { continue };
                if let Some(to) = before.as_ref().and_then(|b| b.r().raw.clone()) {
                    to.w().field_marks.get_or_insert_with(|| (vec![], vec![])).1.extend(a.into_iter().chain(z));
                } else if let Some(to) = pieces.get(k + 1).and_then(|n| n[0].r().raw.clone()) {
                    let mut to = to.w();
                    let marks = to.field_marks.get_or_insert_with(|| (vec![], vec![]));
                    marks.0 = a.into_iter().chain(z).chain(marks.0.drain(..)).collect();
                } else if let Some(raw) = raw {
                    raw.w().field_marks = Some((a, z));
                }
            }
        };
        if leader_dots(p) {
            drop();
            continue;
        }
        let em = p[0].r().em();
        let short = before.as_ref().is_some_and(|b| {
            let b = b.r();
            b.text.chars().any(unicode::isalnum) && p[0].r().soi == b.soi + 1 && dots_close(&b, &p[0].r())
                && ends.iter().any(|e| (p.last().unwrap().r().r - e).abs() <= em)
        });
        if short {
            drop();
            continue;
        }
        out.extend(p.iter().cloned());
    }
    out
}

/// Within an em of each other, in the larger of the two words' font size.
pub fn dots_close(a: &Word, b: &Word) -> bool {
    b.x - a.r <= py::max(a.em(), b.em())
}

/// The full stop w stands as far from the last of p as that one stands from the one before it, within two em: the dots
/// of a leader are set at one pitch, however wide it is.
fn at_pitch(p: &[Wd], w: &Wd) -> bool {
    let step = |a: &Wd, b: &Wd| b.r().x - a.r().x;
    let n = p.len();
    let d = step(&p[n - 1], w);
    d <= 2.0 * w.r().em() && (n < 2 || (d - step(&p[n - 2], &p[n - 1])).abs() <= EDGE_NOISE * w.r().lh)
}

pub fn dots(p: &[Wd]) -> bool {
    !p.is_empty() && p.iter().all(|w| {
        let t = &w.r().text;
        !t.is_empty() && t.chars().all(|c| c == '.')
    })
}

/// The line's words in pieces (without_dots): full stops that stream writes one after the other within an em of each
/// other, or at one pitch (at_pitch), are one piece, any other word a piece of its own.
pub fn dot_pieces(words: &[Wd]) -> Vec<Vec<Wd>> {
    let mut out: Vec<Vec<Wd>> = vec![];
    for w in words {
        let joins = dots(std::slice::from_ref(w)) && out.last().is_some_and(|p| {
            dots(p) && w.r().soi == p.last().unwrap().r().soi + 1 && (dots_close(&p.last().unwrap().r(), &w.r()) || at_pitch(p, w))
        });
        if joins { out.last_mut().unwrap().push(w.clone()) } else { out.push(vec![w.clone()]) }
    }
    out
}

/// The piece is the dots of a leader: more than three full stops - three is an ellipsis (without_dots), also before the
/// full stop of its sentence (ellipsis_and_stop).
pub fn leader_dots(p: &[Wd]) -> bool {
    dots(p) && p.iter().map(|w| py::len(&w.r().text)).sum::<usize>() > 3
        && !crate::words::ellipsis_and_stop(&p.iter().map(|w| w.r().x).collect::<Vec<_>>())
}

/// A leader's dots run after the box, to the value on its line: they are among the words of the line's runs, and no
/// longer among the line's own (without_dots).
pub fn leads(x: &Box_) -> bool {
    let line = x.line();
    let line = line.r();
    let mut words: Vec<Wd> = line.runs.iter().flat_map(|r| r.words.iter().cloned()).collect();
    words.sort_by(|a, b| a.r().x.total_cmp(&b.r().x));
    let last = x.words.last().map(|w| w.id());
    dot_pieces(&words).windows(2).any(|p| leader_dots(&p[1]) && p[0].last().map(|w| w.id()) == last)
}

/// (4) The visual lines, from the top down.
///
/// A run goes on a line when its largest word stands on the same baseline as the line's largest, or they stand in each
/// other's slice (in_slice), and the run does not overlap the line's other runs in x - unless the run it overlaps
/// stands on its baseline and none of the words of the one stands over a word of the other on another line, out of its
/// slice: a line is read from the left, and two words that stand over each other stand on two lines. Two layout
/// columns' lines can stand in each other's slice, and they are the same, because they stand side by side. Any run of
/// the line on the run's baseline let it overlap all of them: a large word stands in the slice of the lines of small
/// text beside it, and »of Danmarks Nationalbank« in the title, on the baseline of one of two lines of the next layout
/// column and in the slice of the other, wove them word by word into one, »a 2022. reference Unlike rate its
/// predecessor …«; so did the large parentheses around a fraction with its numerator's and denominator's lines, »Total
/// Volumes volumes of of key key ingredients ingredients«. A cell that is centred over two lines goes on the first one
/// it stands in the slice of: »Mangler« stands in the slice of both »Dokumentforståelse - parsing« and »og opmærkning«.
/// A run goes on no line where a run in its size stands on a baseline the page shows to be another line than its own
/// (two_lines): »($ in millions) Real Estate«, on the lower line of a head set solid, went on the upper, beside »Other
/// Debt«, since it stands over none of its words.
///
/// The pieces of a fraction set in a line (built_of: hosts, each piece's word whose line it is) stand on that line,
/// over and under its words and over each other: a run of nothing but pieces stands where that word stands, and a piece
/// stands over no word of a line. The numerator over »w 1 (x) =« went on the line, the denominator under it could not,
/// and stood on a line of its own with the »=« after it.
///
/// A run that stream writes on into the pieces of a fraction set in another word's line is two runs: the line's words
/// and the pieces - »and consequently« and the ceiling's »⌈« with the numerator »g r« over »2 ⌉ ≤ k.« under it, which
/// stood on the sentence's line, and the formula fell in two.
///
/// Turned text is on no line of the page's: it is read in its own frame (turned_blocks). The dots in a table of
/// contents are not either (without_dots): the gap over them is one gap.
pub fn lines_of(runs: &[Run], hosts: Option<&IndexMap<u64, Wd>>) -> Vec<Ln> {
    let empty = IndexMap::default();
    let hosts = hosts.unwrap_or(&empty);
    let mut out: Vec<Ln> = vec![];
    let parts = |l: &Run| -> Vec<Run> {
        let inside: HashSet<u64> = l.words.iter().map(|w| w.id()).collect();
        let away = |w: &Wd| hosts.get(&w.id()).is_some_and(|h| !inside.contains(&h.id()));
        let first = away(&l.words[0]);
        if l.words.iter().all(|w| away(w) == first) {
            return vec![l.clone()];
        }
        let mut cut: Vec<Vec<Wd>> = vec![];
        for w in &l.words {
            if cut.last().is_some_and(|c| away(c.last().unwrap()) == away(w)) {
                cut.last_mut().unwrap().push(w.clone());
            } else {
                cut.push(vec![w.clone()]);
            }
        }
        cut.into_iter().map(|ws| Run { idx: l.idx, words: ws }).collect()
    };
    let runs: Vec<Run> = runs.iter().flat_map(parts).collect();
    // The word that says where run L stands: its largest - for a run of a fraction's pieces only, the word whose line
    // the fraction is set in.
    let standing = |l: &Run| -> Wd {
        if l.words.iter().all(|w| hosts.contains_key(&w.id())) { hosts[&l.words[0].id()].clone() } else { largest(&l.words) }
    };
    let off_host = |w: &Wd| !hosts.contains_key(&w.id());
    // v and w stand over each other as the scripts set on a letter: in runs that stream writes one right after the
    // other, right after a larger word of the line's text, their base, within half its em - »∇ ˆ N Φ ∗ X«, the
    // superscript »N« over the subscript »Φ ∗ X«, whose »∗« is a script of »Φ«. Glyphs set one under the other down the
    // page stand after no base.
    let scripts = |v: &Word, w: &Word, l: &Run, m: &Run, line: &[Run]| -> bool {
        let (l0, ll) = (l.words[0].r().soi, l.words.last().unwrap().r().soi);
        let (m0, ml) = (m.words[0].r().soi, m.words.last().unwrap().r().soi);
        if !(l0 == ml + 1 || m0 == ll + 1) {
            return false;
        }
        // scripts are smaller than the text of their line: two lines of a label beside a tall bracket are none,
        // »Volumes of« over »ingredients« the base is a letter of the line's text, no taller: a tall bracket beside two
        // lines of a label is none, »Volumes of« over »ingredients«
        let all: Vec<&Run> = [l, m].into_iter().chain(line.iter()).collect();
        let mut sizes = vec![];
        for k in &all {
            for u in k.words.iter().filter(|u| off_host(u)) {
                let u = u.r();
                for _ in u.text.chars() {
                    sizes.push(u.em());
                }
            }
        }
        let text = if sizes.is_empty() { 0.0 } else { py::median(sizes) };
        // or the one is set on the other, tucked under its end: the subscript »𝑏« under »cost(𝜏« in »cost(𝜏 VM 𝑏 ).«
        let (small, large) = if w.em() < v.em() { (w, v) } else { (v, w) };
        if small.em() < large.em() && large.em() <= text && small.x >= large.r - large.em() / 4.0 {
            return true;
        }
        let x0 = py::min(v.x, w.x);
        all.iter().any(|k| k.words.iter().filter(|u| off_host(u)).any(|u| {
            let u = u.r();
            py::max(v.em(), w.em()) < u.em() && u.em() <= text && -u.em() / 4.0 <= x0 - u.r && x0 - u.r <= u.em() / 2.0
        }))
    };
    // Where run P reaches over run Q, its words stand right over or under Q's, their ink clear of each other: an accent
    // over its letter in its slice - a mark, its ink at most half as tall as the letter's - »ˆ« over »∇« in »∇ ˆ N«,
    // set 3 pt higher with the superscript »N« after it as a run of its own, or a script over a script on one letter,
    // »N« over »Φ ∗ X«. Glyphs set one under the other, each a line of its own, are as tall as each other: »等« over »ス«
    // in a label down the page. Two lines woven word by word stand beside each other, not over each other, and two
    // copies of a line stand across each other.
    let clear = |v: &Word, w: &Word| match (v.raw_box(), w.raw_box()) {
        (Some(a), Some(b)) => a.1 >= b.3 - EDGE_NOISE * w.lh || a.3 <= b.1 + EDGE_NOISE * w.lh,
        _ => false,
    };
    let stacked = |p: &Run, q: &Run, line: &[Run]| -> bool {
        // One of the two is an accent on the other: a glyph alone, its ink at most half as tall as the other's, right
        // over it - at most a quarter of the letter's em above its ink: a piece of a brace 1.3 em under »u« is none.
        let accent = |v: &Word, w: &Word| {
            let (vb, wb) = (v.raw_box().unwrap(), w.raw_box().unwrap());
            let (a, b) = (vb.3 - vb.1, wb.3 - wb.1);
            let (mark, letter) = if a <= b { (v, w) } else { (w, v) };
            let em = letter.em();
            let gap = mark.raw_box().unwrap().1 - letter.raw_box().unwrap().3;
            in_slice_w(v, w) && py::len(&mark.text) == 1 && 2.0 * py::min(a, b) <= py::max(a, b)
                && letter.raw.as_ref().unwrap().r().hangs != Some(true) && -EDGE_NOISE * em <= gap && gap <= em / 4.0
        };
        let (qx, qr) = (q.x(), q.r());
        p.words.iter().filter(|v| off_host(v) && { let v = v.r(); overlaps(v.x, v.r, qx, qr) }).all(|v| {
            let v = v.r();
            q.words.iter().any(|w| {
                let w = w.r();
                overlaps(v.x, v.r, w.x, w.r) && clear(&v, &w) && (accent(&v, &w) || scripts(&v, &w, p, q, line))
            })
        })
    };
    // Runs L and M overlap in x, on two baselines or with a word of the one over a word of the other on another line -
    // on another baseline and out of its slice. An accent drawn as a glyph of its own over its letter (»V b«) stands in
    // the letter's slice, on its line, and a fraction's pieces stand over its line's words. Two baselines closer than
    // NOISE are one, rounded: the end of a line of Arabic that stream writes before its beginning, 0.0007 pt lower,
    // stood on a line of its own - »ا عن المعدل الخاص« after »… مختلف« - and »=« after a fraction 0.00006 pt off »that«
    // before it.
    let over = |l: &Run, m: &Run, line: &[Run]| -> bool {
        let two = |a: &Word, b: &Word| (a.y - b.y).abs() > NOISE * py::max(a.lh, b.lh);
        if !overlaps(l.x(), l.r(), m.x(), m.r()) {
            return false;
        }
        if l.words.iter().filter(|v| off_host(v)).any(|v| m.words.iter().filter(|w| off_host(w)).any(|w| {
            let (v, w) = (v.r(), w.r());
            overlaps(v.x, v.r, w.x, w.r) && two(&v, &w) && !in_slice_w(&v, &w) && !scripts(&v, &w, l, m, line)
        })) {
            return true;
        }
        two(&standing(l).r(), &standing(m).r()) && !(stacked(l, m, line) && stacked(m, l, line))
    };
    let mut by_soi: Vec<Wd> = runs.iter().flat_map(|l| l.words.iter().cloned()).collect();
    by_soi.sort_by_key(|w| w.r().soi);
    let sp = page_word_gap(&by_soi);
    let all: Vec<Wd> = runs.iter().flat_map(|l| l.words.iter().cloned()).collect();
    let pairs = two_lines(&all, sp);
    // Run L is a mark set on a word of line l (set_on, against the page's word gap), one word in the word's slice, over
    // none of the line's words. It goes on that line, whatever the line's other runs stand on. Stream can write the
    // mark apart from its word: the note mark »1« on the label »تعديل تكلفة الاستبدال«, which stream writes before the
    // label, stood on a line of its own, and in a column of its own between the labels and the currencies.
    let mark_on = |l: &Run, line: &Line| -> bool {
        if l.words.len() != 1 {
            return false;
        }
        let m = l.words[0].r();
        let ws: Vec<Wd> = line.runs.iter().flat_map(|r| r.words.iter().filter(|w| off_host(w)).cloned()).collect();
        ws.iter().any(|w| { let w = w.r(); set_on(&m, &w, sp) && in_slice_w(&w, &m) })
            && !ws.iter().any(|w| { let w = w.r(); overlaps(m.x, m.r, w.x, w.r) })
    };
    // Run L holds a script stacked with a script of line l on a letter of it: a word of L stands over or under a word
    // of the line, as the scripts set on one letter (scripts), their ink clear of each other, the one raised over the
    // letter's baseline and the other lowered under it, and the one of L reaching into the letter's height - the letter
    // a larger word of the line that ends right before them; and each other word of L stands on the letter's baseline.
    // It goes on that line, as a mark does. A subscript set under a superscript stands lower than a subscript alone,
    // and out of the line's slice: the »G« of »η̂²_G« stood on a line of its own, and the head of the table it stood in
    // fell apart and left the table; stream wrote the line's number in the margin between the two scripts, and the
    // number stood with the »G« apart from its line. A word in the size of the line's text is no script: the first line
    // of a table's head, »United« over »States«, stream writes right after the sentence over the table. Nor is the next
    // line of a caption on it, its words on their own baseline: the two lines were woven word by word. Nor are two
    // labels set close over each other, the subscript of the one over the subscript of the other: »N 2« over »O 2«
    // beside a heatmap's rows were one line, »O N 2 2«.
    let script_on = |l: &Run, line: &Line| -> bool {
        let ws: Vec<Wd> = line.runs.iter().flat_map(|m| m.words.iter().filter(|w| off_host(w)).cloned()).collect();
        // the baseline of the letter scripts v and w are set on
        let letter = |v: &Word, w: &Word| -> Option<f64> {
            let x0 = py::min(v.x, w.x);
            ws.iter().find(|u| {
                let u = u.r();
                py::max(v.em(), w.em()) < u.em() && -u.em() / 4.0 <= x0 - u.r && x0 - u.r <= u.em() / 2.0
                    && (v.y < u.y && w.y > u.y || v.y > u.y && w.y < u.y) && overlaps(v.y, v.y + v.lh, u.y, u.y + u.lh)
            }).map(|u| u.r().y)
        };
        let mut on: Option<f64> = None;
        let mut rest: Vec<f64> = vec![];
        for v in l.words.iter().filter(|v| off_host(v)) {
            let v = v.r();
            let y = line.runs.iter().find_map(|m| m.words.iter().filter(|w| off_host(w)).find_map(|w| {
                let w = w.r();
                (overlaps(v.x, v.r, w.x, w.r) && clear(&v, &w) && scripts(&v, &w, l, m, &line.runs)).then(|| letter(&v, &w)).flatten()
            }));
            match y {
                Some(y) => on = Some(y),
                None => rest.push(v.y),
            }
        }
        on.is_some_and(|y| rest.iter().all(|&r| r == y))
    };
    let mut flat: Vec<Run> = runs.iter().filter(|l| l.words[0].r().degrees == 0.0).cloned().collect();
    let ys: HashMap<usize, f64> = flat.iter().enumerate().map(|(i, l)| (i, -standing(l).r().y)).collect();
    let mut order: Vec<usize> = (0..flat.len()).collect();
    order.sort_by(|a, b| ys[a].partial_cmp(&ys[b]).unwrap_or(std::cmp::Ordering::Equal));
    for i in order {
        let l = std::mem::replace(&mut flat[i], Run { idx: 0, words: vec![] });
        let a = standing(&l);
        let home = out.iter().rev().find(|line| {
            let line = line.r();
            let (ar, rr) = (a.r(), line.ref_.r());
            (ar.y == rr.y || in_slice_w(&ar, &rr)) && !line.runs.iter().any(|m| on_two_lines(&ar, &standing(m).r(), &pairs))
                && !line.runs.iter().any(|m| over(&l, m, &line.runs)) || mark_on(&l, &line) || script_on(&l, &line)
        }).cloned();
        match home {
            None => out.push(Rec::new(Line { runs: vec![l.clone()], ref_: a, words: vec![], gaps: vec![], boxes: vec![], glued: HashSet::default(), id: next_id() })),
            Some(home) => {
                let mut h = home.w();
                h.runs.push(l.clone());
                if a.r().lh > h.ref_.r().lh {
                    h.ref_ = a;
                }
            }
        }
    }
    out.sort_by(|a, b| (-a.r().baseline()).partial_cmp(&-b.r().baseline()).unwrap_or(std::cmp::Ordering::Equal));
    for l in &out {
        let mut words: Vec<Wd> = l.r().runs.iter().flat_map(|r| r.words.iter().cloned()).collect();
        words.sort_by(|a, b| a.r().x.partial_cmp(&b.r().x).unwrap_or(std::cmp::Ordering::Equal));
        l.w().words = words;
    }
    // where the page's leaders end
    let ends: Vec<f64> = out.iter().flat_map(|l| dot_pieces(&l.r().words).into_iter().filter(|p| leader_dots(p)).map(|p| p.last().unwrap().r().r).collect::<Vec<_>>()).collect();
    for l in &out {
        let words = without_dots(&l.r().words, &ends);
        l.w().words = words;
    }
    out.into_iter().filter(|l| !l.r().words.is_empty()).collect()
}

/// (5) The line's gaps: the air between two words that stand side by side, from the left one's right edge to
/// the right one's left. Where words stand on top of each other, the one that reaches furthest counts.
pub fn gaps_of(line: &Ln) -> Vec<Gp> {
    let mut out = vec![];
    let (mut hi, mut left): (Option<f64>, Option<Wd>) = (None, None);
    for w in line.r().words.iter() {
        let (x, r) = (w.r().x, w.r().r);
        if let Some(h) = hi {
            if x > h {
                out.push(Rec::new(Gap::new(h, x, left.clone().unwrap(), w.clone())));
            }
        }
        if hi.is_none_or(|h| r > h) {
            hi = Some(r);
            left = Some(w.clone());
        }
    }
    line.w().gaps = out.clone();
    out
}

/// x the square: the word gap a script without spaces sets where it takes in a number or a word of another script - a
/// quarter of its square, as Japanese and Chinese typesetting set it (JLREQ, CLREQ). Measured over the test documents:
/// on the 325 pages that take a number or a word of Latin into a line of Chinese or Japanese with the text layer's
/// space on each side, the middle half of the 5374 spaces are 0.19-0.32 of the square, the median 0.25
pub const SQUARE_GAP: f64 = 0.25;

/// The word gap of a page in a script without spaces that sets none of its own (square_gap_em): SQUARE_GAP times its
/// square, in em - the advance of its glyphs, each a square of its own, over the word's height.
pub fn quarter_square(words: &[Wd]) -> f64 {
    let squares: Vec<f64> = words.iter().filter(|w| w.r().lh != 0.0).map(|w| {
        let w = w.r();
        w.raw.as_ref().unwrap().r().advance.unwrap() / w.lh
    }).collect();
    if squares.is_empty() { 0.0 } else { SQUARE_GAP * py::median(squares) }
}

/// The word stands at a gap - with its last glyph (k=-1) or its first (k=0) - as a script set in squares: the glyph is
/// set in a square (set_in_square), or the letter nearest the gap is of a script written without spaces - »“依法纳«, whose
/// quote is set narrow. Drawn: an OCR layer's text is held against the page's word gap, as it was read (set_in_square).
pub fn by_square(w: &Word, k: i64) -> bool {
    let letters: Vec<char> = w.text.chars().filter(|&c| unicode::isalpha(c)).collect();
    let near = if k == -1 { letters.last() } else { letters.first() };
    w.painted() && (set_in_square(w, k) || near.is_some_and(|c| SPACELESS.contains(&script(&c.to_string()).as_str())))
}

/// The air of the gap is a script set in squares' on either side (by_square): it is held against that script's word
/// gap (square_gap_em), not the page's word gap (word_gap_em).
pub fn squared(g: &Gap) -> bool {
    by_square(&g.left.r(), -1) || by_square(&g.right.r(), 0)
}

/// The word gap in em of a script set in squares, as the page sets it: the air beside its glyphs is held against it
/// (squared), and the air between words of other scripts against the page's word gap (word_gap_em) - each script's gaps
/// against its own: on a page of Chinese, the typed spaces of 0.6 em in a chart's »+10% p.a« were the word gap the
/// gutter between its two columns, 0.86 em, was held against, and it was not wide, while the words of Latin on a page
/// of Japanese, set loose, »Univ. of Tokyo«, would be cut at their word gaps if held against the Japanese's. None where
/// no glyph on the page is set in a square.
///
/// A script written without spaces - Chinese, Japanese (SPACELESS) - sets no word gap between its words: they follow
/// each other square after square, and the text layer's words in it are stretches of a line. The air between two of
/// them is a gutter, a cell's edge or air the writer left: the gutters of a newspaper's columns, one square wide, were
/// the page's word gap, and no gutter was wide; a word of Latin on the other side of a panel's edge made it a word gap
/// of 9.7 em (»Z世代社交态度  MAT2021天猫平台«). Such a script sets a word gap where it takes a number or a word of another
/// script into its line: on each side of it, where stream writes the three in a row with the text layer's space between
/// (»年和 2008 年«), not where the number stands at the end of a stretch - a table's row, »コード番号 3231« - and not
/// where a side's air is WIDE squares or more: a whole square does stand inside a line (»2016 年 4 月«), but a page
/// number 12 and 15 squares from the two texts of a footer is no word in a line. It was the page's only measure, so no
/// air beside a square was a gutter, and each label of the page's table stood in one cell with its first value,
/// »净利息收入 2,533.78«. Measured in two steps, as word_gap_em measures. A page of it with no such word sets the word gap
/// its script sets there: a quarter of its square (quarter_square).
pub fn square_gap_em(lines: &[Ln]) -> Option<f64> {
    let letter = |w: &Word, k: i64| {
        let letters: Vec<char> = w.text.chars().filter(|&c| unicode::isalpha(c)).collect();
        let near = if k == -1 { letters.last() } else { letters.first() };
        w.painted() && near.is_some_and(|c| SPACELESS.contains(&script(&c.to_string()).as_str()))
    };
    let spaced = |g: &Gap| {
        g.right.r().soi == g.left.r().soi + 1
            && matches!(g.right.r().raw.as_ref().unwrap().r().brk.as_deref(), Some("layout") | Some("typed"))
    };
    let near = |g: &Gap| square_em(g) == 0.0 || g.width() < WIDE * square_em(g);
    let mut inside: Vec<Vec<f64>> = vec![vec![]; lines.len()];
    for (n, l) in lines.iter().enumerate() {
        let gaps = l.r().gaps.clone();
        for (a, b) in gaps.iter().zip(gaps.iter().skip(1)) {
            let (a, b) = (a.r(), b.r());
            let w = a.right.r();
            if a.right.id() == b.left.id() && letter(&a.left.r(), -1) && letter(&b.right.r(), 0) && spaced(&a) && spaced(&b)
                && w.text.chars().any(unicode::isalnum)
                && !w.text.chars().filter(|&c| unicode::isalpha(c)).any(|c| SPACELESS.contains(&script(&c.to_string()).as_str())) {
                inside[n].extend([&a, &b].into_iter().filter(|g| near(g)).map(|g| g.width()));
            }
        }
    }
    let smallest: Vec<f64> = inside.iter().filter(|m| !m.is_empty()).map(|m| py::min_of(m.iter().copied())).collect();
    if !smallest.is_empty() {
        let estimate = py::median(smallest);
        let under: Vec<f64> = inside.iter().flatten().copied().filter(|b| *b < WIDE * estimate).collect();
        return Some(if under.is_empty() { estimate } else { py::median(under) });
    }
    let painted: Vec<Wd> = lines.iter().flat_map(|l| l.r().words.clone()).filter(|w| w.r().painted()).collect();
    let mut squares: Vec<Wd> = painted.iter().filter(|w| spaceless(&w.r())).cloned().collect();
    if squares.is_empty() {
        squares = painted.iter().filter(|w| w.r().text.chars().any(|c| in_square(&c.to_string()))).cloned().collect();
    }
    if squares.is_empty() { None } else { Some(quarter_square(&squares)) }
}

/// The page's word gap in em, between two words with at least two letters each - in a sentence, not between numbers in
/// a table (»Hartmann  1888« at 7 em) or the glyphs in a formula - or where the file itself has written a space
/// character: that is a word gap, whatever stands on each side (»Forud (1)«, »Uge 50-02«) - in the estimate. Measured
/// in two steps: an estimate, the median of each line's smallest gap, and then the median of all gaps between two words
/// under WIDE times the estimate. A page that is almost only table cells has more gutters between two words than word
/// gaps (the median of all was 4,6 em, the estimate is 0,3 on a page where each row is cells over two lines, and
/// without the written spaces the estimate was 1,75 em, so no gutter was wide), and a page with a straight margin has
/// word gaps that are stretched beyond the line's smallest (with the estimate alone »Fine-tuning is
/// straightforward  since  the« got \t).
///
/// Air beside a glyph set in a square, or a word of a script written without spaces, is not measured here: it is held
/// against that script's own word gap (square_gap_em, by_square). Nor is a space set in a square of its own, the
/// ideographic space »　«, as wide as a glyph (»上場取引所　東«, »ＴＥＬ　03-3348-8117«). A page with no word gap of this kind -
/// Chinese with numbers in it, and no words of Latin - has its squares'. And on a page with glyphs set in squares,
/// words of Latin stand in its lines as words written in a row: a gap between two words of Latin that stream does not
/// write in a row stands between two things, an e-mail address in the margin and the head of a table beside it,
/// »…@example.com  YOY(%)«, 7.2 em - the page's only such gap, it made the gutter between the margin and the text, 2.6
/// em, no wider than a word gap, and the margin's rows and the text's lines beside them one table. Nor is a space the
/// file types there a word gap where the file sets air past it (Gap.typed): the numbers of a table of valuations stand
/// each after a typed space and 3-4 em of air, which made the page's word gap 3.5 em, and the values of each row one
/// cell, »2.23 1.90 1.82 1.68 1.53«.
///
/// A word gap is about half as wide as a letter, and in a justified or spaced line as wide as one. A measure more than
/// WIDE times as wide as the page's letters (letter_em) is a gutter's: the page holds little but a table of single
/// words with no rules, »Navn | Budget | Forbrug«, most of its lines have only gutters between words, and with a word
/// gap of 1.07 em no gutter was wide. It is measured again without the gaps that wide, and where the page has no other,
/// its word gap is half a letter. On a page with glyphs set in squares, what stands between them is numbers and the
/// signs of formulas, set looser than words: there it is a letter, and only where most of the page's gaps are gutters.
pub fn word_gap_em(lines: &[Ln]) -> f64 {
    let gap = word_gap_under(lines, f64::INFINITY);
    match letter_em(lines) {
        Some(letter) if gap > WIDE * letter => {
            if square_gap_em(lines).is_some() {
                let widths: Vec<f64> = lines.iter().flat_map(|l| l.r().gaps.iter().map(|g| g.r().width()).collect::<Vec<_>>()).collect();
                let gutters = widths.iter().filter(|w| **w > WIDE * letter).count();
                return if 2 * gutters > widths.len() { letter } else { gap };
            }
            let again = word_gap_under(lines, WIDE * letter);
            if again > 0.0 { again } else { letter / WIDE }
        }
        _ => gap,
    }
}

/// How wide the page's letters are, in em: the median advance of its words of letters or digits, drawn on the page - an
/// OCR layer's words are stretched to where they were read, and their advances say nothing. None without such words.
fn letter_em(lines: &[Ln]) -> Option<f64> {
    let widths: Vec<f64> = lines.iter().flat_map(|l| l.r().words.iter().filter_map(|w| {
        let w = w.r();
        let advance = w.raw.as_ref()?.r().advance?;
        (w.painted() && w.lh > 0.0 && advance > 0.0 && w.text.chars().any(unicode::isalnum)).then(|| advance / w.lh)
    }).collect::<Vec<_>>()).collect();
    if widths.is_empty() { None } else { Some(py::median(widths)) }
}

/// word_gap_em, measured on the gaps at most widest em wide; 0 where the page has none.
fn word_gap_under(lines: &[Ln], widest: f64) -> f64 {
    let is_word = |w: &Word| w.text.chars().filter(|&c| unicode::isalpha(c)).count() >= 2;
    let square = |g: &Gap| {
        let raw = g.right.r().raw.clone().unwrap();
        let raw = raw.r();
        raw.brk.as_deref() == Some("typed") && wide(raw.space.as_deref().unwrap_or(""))
    };
    let squares = square_gap_em(lines);
    let counts = |g: &Gap| !(squared(g) || square(g)) && g.width() <= widest && (squares.is_none() || g.right.r().soi == g.left.r().soi + 1);
    let between_words: Vec<Vec<f64>> = lines.iter().map(|l| l.r().gaps.iter().filter(|g| {
        let g = g.r();
        counts(&g) && is_word(&g.left.r()) && is_word(&g.right.r())
    }).map(|g| g.r().width()).collect()).collect();
    let written: Vec<Vec<f64>> = lines.iter().map(|l| l.r().gaps.iter().filter(|g| {
        let g = g.r();
        g.right.r().raw.as_ref().unwrap().r().brk.as_deref() == Some("typed") && counts(&g) && (squares.is_none() || g.typed())
    }).map(|g| g.r().width()).collect()).collect();
    let smallest: Vec<f64> = between_words.iter().zip(&written).filter(|(m, s)| !m.is_empty() || !s.is_empty())
        .map(|(m, s)| py::min_of(m.iter().chain(s.iter()).copied())).collect();
    if smallest.is_empty() {
        if let Some(s) = squares {
            return s;
        }
        let all: Vec<f64> = lines.iter().flat_map(|l| l.r().gaps.iter().map(|g| g.r().width()).collect::<Vec<_>>()).filter(|w| *w <= widest).collect();
        return if all.is_empty() { 0.0 } else { py::median(all) };
    }
    let estimate = py::median(smallest);
    let under: Vec<f64> = between_words.iter().flatten().copied().filter(|b| *b < WIDE * estimate).collect();
    if under.is_empty() { py::median([estimate]) } else { py::median(under) }
}

/// The words as the layout reads them, each with its place in the stream (soi) and its record (raw).
pub fn as_words(ws: &[W]) -> Vec<Wd> {
    ws.iter().enumerate().map(|(i, w)| {
        let r = w.r();
        Rec::new(Word {
            text: r.text.clone().unwrap(), x: r.x.unwrap(), r: r.r.unwrap(), y: r.y.unwrap(), lh: r.lh.unwrap(), cw: r.cw, soi: i,
            font: r.font.clone().unwrap_or_default(), weight: match r.weight { Some(v) if v != 0 => v, _ => 400 },
            italic: r.italic == Some(true), colour: r.colour, link: r.link.clone(),
            degrees: match r.rot { Some(v) if v != 0.0 => v, _ => 0.0 }, raw: Some(w.clone()), id: next_id(),
        })
    }).collect()
}

/// Placeholder words for the images that stand on a line where a glyph stands, so the line is read with them: the
/// button in »2. Tryk på [Gem og beregn løn]«, a badge before a footer's text, a symbol before its name in a legend.
/// Returns the words and the boxes of the images put in them.
///
/// An image stands on a line as a glyph does when it stands in the band of a word of the line - its middle in the band,
/// and it reaches no more than SLICE_REACH of the word's height above its top or below its baseline, as one word stands
/// in another's slice (in_slice): the three squares before »basedpyright« stand on its line, not on the line of
/// »fragment checks« under it - and stands no further from the word than a word gap does: the gap is not wide - under
/// WIDE times the page's word gap ws (word_gap_em), in the word's own size - as the layout will measure it
/// (boundaries_of). A logo or a picture beside the text, an icon in a column of its own stand further off, and a photo
/// whose bottom is level with a name is taller than the name's band. An image a word stands on - the word's middle on
/// it - is the ground under the word, not a glyph beside it: the box drawn behind a page number.
///
/// The image goes into the stream right after the word it stands after, or right before the word it stands before,
/// the nearest: a stamp has no place in the stream of the page it is stamped on. It carries the word's keys, as a
/// drawn bullet does, but no style and no text: it is written as its image, <img data-bbox="x0,y0,x1,y1"> (Img; grid:
/// box_on_grid; text_of). An image on no line is placed between the parts (images_of).
pub fn inline_images(words: Vec<W>, images: &[Box4], sha256: &[(Box4, String, bool)], bullets: &[Box4], ws: f64, grid: &dyn Fn(f64, f64, f64, f64) -> (i64, i64, i64, i64)) -> (Vec<W>, Vec<Box4>) {
    if words.is_empty() || images.is_empty() {
        return (words, vec![]);
    }
    let mut flat: Vec<W> = words.iter().filter(|w| !w.r().rot.is_some_and(|r| r != 0.0)).cloned().collect();
    let (mut after, mut before): (HashMap<u64, Vec<W>>, HashMap<u64, Vec<W>>) = (HashMap::default(), HashMap::default());
    let mut put: Vec<Box4> = vec![];
    let mut order: Vec<Box4> = images.to_vec();
    order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    for k in order {
        let (l, b, r, t) = k;
        if flat.iter().any(|w| {
            let w = w.r();
            let (mx, my) = ((w.x.unwrap() + w.r.unwrap()) / 2.0, w.y.unwrap() + w.lh.unwrap() / 2.0);
            l <= mx && mx <= r && b <= my && my <= t
        }) {
            continue;
        }
        let near: Vec<(f64, W)> = flat.iter().filter_map(|g| {
            let w = g.r();
            let (wx, wr, wy, lh) = (w.x.unwrap(), w.r.unwrap(), w.y.unwrap(), w.lh.unwrap());
            let mid = (b + t) / 2.0;
            (wy <= mid && mid <= wy + lh && wy - SLICE_REACH * lh <= b && t <= wy + (1.0 + SLICE_REACH) * lh)
                .then(|| (py::max(l - wr, wx - r), g.clone()))
        }).filter(|(gap, g)| *gap < WIDE * ws * g.r().lh.unwrap()).collect();
        if near.is_empty() {
            continue;
        }
        let (_, w) = py::min_by_key(near.into_iter(), |(gap, g)| (*gap, g.r().x.unwrap())).unwrap();
        let p = {
            let wr = w.r();
            RawWord { tail: None, head: None, cell: None, line_number: None, mark: None, x: Some(l), r: Some(r),
                      text: Some(IMAGE_WORD.into()), cw: r - l, link: None, sol: Some(false), brk: None, piece: None, font: None,
                      family: None, weight: None, italic: None, colour: None, style: Some(IndexMap::default()), strike_y: None,
                      inline: Some(vec![]), glyph_spans: None, hidden: None, mono: Some(false), start: Some(l), end: Some(r), advance: Some(r - l),
                      step: None, box_: Some(k), drawn: None, image: Some(crate::writer::Image { box_: Some(grid(l, b, r, t)), sha256: crate::drawing::sha256_in(k, sha256, bullets), ..Default::default() }),
                      field: None, ..wr.copy() }
        };
        let p = Rec::new(p);
        let (wx, wrr) = (w.r().x.unwrap(), w.r().r.unwrap());
        if (l + r) / 2.0 >= (wx + wrr) / 2.0 {
            after.entry(w.id()).or_default().push(p.clone());
        } else {
            before.entry(w.id()).or_default().push(p.clone());
        }
        flat.push(p);
        put.push(k);
    }
    if put.is_empty() {
        return (words, vec![]);
    }
    // an image beside an image put beside a word stands beside both
    fn chain(w: &W, before_side: bool, before: &mut HashMap<u64, Vec<W>>, after: &mut HashMap<u64, Vec<W>>, out: &mut Vec<W>) {
        let side = if before_side { before.remove(&w.id()) } else { after.remove(&w.id()) };
        let mut ps = side.unwrap_or_default();
        ps.sort_by(|a, b| a.r().x.partial_cmp(&b.r().x).unwrap_or(std::cmp::Ordering::Equal));
        for p in ps {
            chain(&p, true, before, after, out);
            out.push(p.clone());
            chain(&p, false, before, after, out);
        }
    }
    let mut out = vec![];
    for w in &words {
        chain(w, true, &mut before, &mut after, &mut out);
        out.push(w.clone());
        chain(w, false, &mut before, &mut after, &mut out);
    }
    (out, put)
}

/// What is written over covered text takes its place: it is read where the text it covers stands, in stream right after
/// the visible word stream writes before the covered one - a correction, written last on the page over a white box that
/// covers a word of a line, belongs to that line: »Karin Holm« over »Lise Mortensen« after »Ordstyrer:«, stood on a
/// line of its own, and stream wrote it after the rows under it, so the rows were read as layout columns; »2.08« over
/// »2.14« after »Mødelokale«. A word is written over a covered word where it stands over most of the narrower of the
/// two in x and in its slice, as words of one line stand (in_slice), later in stream, both on one ground no higher than
/// two of the covered word's size: the box of a correction, a line high. The covered word is a part of a line: a
/// visible word stream writes right before or after it stands on its baseline - a picture over whole lines of a slide
/// hides text that the text over the picture does not replace. Such a word is no script (scripts_of): it stands where
/// the covered word stood, on the line, also where it is set a little smaller and lower - »1.450.000« in red over
/// »1.250.000« in »Projektets ramme er 1.250.000 kr.«.
///
/// The words, the hidden ones among them, in stream order.
fn in_place(words: &[W], grounds: &[crate::drawing::GroundBox]) -> Vec<W> {
    let hidden = |w: &W| w.r().hidden.is_some_and(|x| !x.is_empty());
    let covered = |w: &W| w.r().hidden.is_some_and(|x| x.has(hidden::COVERED));
    let geometry = |w: &W| -> Option<(f64, f64, f64, f64, f64, f64)> {
        let r = w.r();
        let b = r.box_?;
        Some((b.0, b.1, b.2, b.3, r.y?, r.lh?))
    };
    // the place a word moves to: the index in words of the visible word it is to follow, or None for the first place
    let mut moved: HashMap<usize, Option<usize>> = HashMap::default();
    let index: HashMap<u64, usize> = words.iter().enumerate().map(|(i, w)| (w.id(), i)).collect();
    for (i, h) in words.iter().enumerate() {
        if !covered(h) {
            continue;
        }
        let Some(hg) = geometry(h) else { continue };
        let on_line = |v: &Option<W>| v.as_ref().and_then(geometry).is_some_and(|g| (g.4 - hg.4).abs() <= NOISE * py::max(g.5, hg.5));
        let (before, next) = (h.r().stream_before.clone(), h.r().stream_next.clone());
        if !(on_line(&before) || on_line(&next)) {
            continue;
        }
        let size = h.r().size.unwrap_or(hg.5);
        let middle = |g: &(f64, f64, f64, f64, f64, f64)| ((g.0 + g.2) / 2.0, (g.1 + g.3) / 2.0);
        let holds = |b: &crate::drawing::GroundBox, p: (f64, f64)| b.0 <= p.0 && p.0 <= b.2 && b.1 <= p.1 && p.1 <= b.3;
        let anchor = before.as_ref().and_then(|b| index.get(&b.id()).copied());
        for (j, v) in words.iter().enumerate().skip(i + 1) {
            if hidden(v) || moved.contains_key(&j) {
                continue;
            }
            let Some(vg) = geometry(v) else { continue };
            let xo = py::min(hg.2, vg.2) - py::max(hg.0, vg.0);
            let slice = |g: &(f64, f64, f64, f64, f64, f64)| Slot { y: g.4, lh: g.5, degrees: 0.0 };
            // on a ground of one line under both, the box the correction is written on: cards laid over each other hide
            // the lines of the one behind, and the text of the one in front is no correction of them, nor is a page
            // number in a box over the corner of a drawing's note
            let on_box = grounds.iter().any(|b| holds(b, middle(&hg)) && holds(b, middle(&vg)) && b.3 - b.1 <= 2.0 * size);
            if 2.0 * xo > py::min(hg.2 - hg.0, vg.2 - vg.0) && in_slice(&slice(&hg), &slice(&vg), SLICE_REACH) && on_box {
                moved.insert(j, anchor);
            }
        }
    }
    if moved.is_empty() {
        return words.to_vec();
    }
    for &j in moved.keys() {
        words[j].w().over = Some(true);
    }
    let mut out: Vec<W> = vec![];
    let place = |a: Option<usize>, out: &mut Vec<W>| {
        let mut js: Vec<usize> = moved.iter().filter(|(_, t)| **t == a).map(|(j, _)| *j).collect();
        js.sort();
        for j in js {
            out.push(words[j].clone());
        }
    };
    place(None, &mut out);
    for (i, w) in words.iter().enumerate() {
        if moved.contains_key(&i) {
            continue;
        }
        out.push(w.clone());
        place(Some(i), &mut out);
    }
    out
}

/// What a field of a form shows (Page.fields, drawn_page) - what is typed in it, ☒ or ☐ for a check box or a radio
/// button ticked or not, or nothing - has no place in the stream of the page it lies on: pdfium draws it in last, over
/// all of it. What is typed in it is read in the stream of the line it stands on, as an image that stands on a line as
/// a glyph does (inline_images): right after the word of the page's it stands nearest to on that line, where it stands
/// after that word, or right before it - its words together, in their order, where its first word goes. It stands on a
/// word's line where the word's middle lies in its field's first line (rects) - the full stop a row of dots ends in is
/// a word no higher than a dot - or the two stand as the words of one line do (in_slice): a box's line is its box,
/// which can be set taller than the letters beside it and hang under their baseline (»☐ Samvær«); a field of one
/// line's, all of it; a field of several lines', the line at its top where its text begins: all of a field half a page
/// high held the line of a label in the next column, and the band of »MUS«, set 38 pt high, the line of a field beside
/// it. A field of text beside more than one line of the words before it stands on none of them: a field of a number cut
/// in boxes, two lines high, was read at the end of a line of the paragraph across the gutter from it. Words are on one
/// line as the words of a line are (in_slice): the number of a line in bold, its »$« and its dots, half a point apart,
/// were three lines, and the field after »12 $« stood on none. And it stands no further from the word than its first
/// line is high or the word's letters are large (its size), as a field stands by the label it follows, or, a box before
/// its label, within 3 of the label's glyph heights, as a bullet stands before its line (drawn_bullets: the boxes 18 pt
/// before »En konkret beskrivelse af projektet«). A field of text follows its label, read before it, and stands after a
/// word, never before one: a field filling its cell stood nearer the label of the next cell than its own
/// (»Enkeltmandsfirma [ ] Selvejende institution [ ]«); a box stands before its label or after it (»☐ Ja«, »Gift ☐«).
/// Each stands beside its word, or over it on its own line - the blank printed under a field, »PHONE ____«, a label in
/// its corner - not over a word of the line above or below: the boxes of »A B D« over »9. Are you covered by
/// insurance«, the field of an answer under »If I am employed, my employer’s name and address are:«. Read with a word
/// further off, a field in the next column, on whose line a column's last line stands, split the column's block,
/// »Afsnit 1 - Personlige oplysninger« in the margin beside the field of »Fulde navn«. A word that a rule drawn up the
/// line stands between it and is another cell's. A rule at the field's edge, no further out than its text is set in, is
/// the edge of the field's own box (a box's square), unless it is a side of a cell drawn around the word as well: rules
/// drawn across over the word and under it reach it. The field fills the next cell, and the label of one line in the
/// cell before was read with it, its own cell empty (»Udbetalinger fra pensionsordning«); a box beside its label, drawn
/// on a rule under the label, stands by it (»☐ Yes, indicate in item 10 below.«). So is a word on another colour than a
/// field of text stands on - a white cell beside the blue one of its row's label, where a box drawn white on a coloured
/// panel stands by its label - and so is a word another field stands between it and: that field is the word's - the m³
/// asked for after »Spildevandsmængde der afledes« was read with »☐ Offentlig kloak« in the next cell. What is typed in
/// a field that stands on no line of the page's words - under its label, in a cell of its own - stays last, read where
/// it stands.
///
/// A box and a field nothing is typed in (empty: none of its glyphs is read, Glyph.field) have no glyph, and are no
/// word of the layout: as words where their text would stand, their air and their edges were read as the page's - two
/// fields in the cells of a row as one cell, the blank of »åben for børn i ___ timer pr. uge« as a row of the table
/// above, the air between a row of fields as a gutter through the sentence under it, a box at the end of a row of dots
/// as the bullet of the note beside it. Each is written where it stands, ☒, ☐ or <span data-field></span>
/// (EMPTY_FIELD): right after or before the word whose line it stands on as above, in that word's line
/// (RawWord.field_marks: »Dato for opsamling: <span data-field></span>«, »See instructions . . . ☐«, »☐
/// Forældresamarbejde«), or, on no line, as a section of its own with its field's box, placed among the page's sections
/// as an image is (Drawing.fields, empty_fields_of), or in a table's cell (in_cells). Returns the words, and the fields
/// on no line, each with what it writes.
fn fields_in_lines(words: Vec<W>, page_fields: &[crate::page::Field], rects: &[Box4], verticals: &[Rule], horizontals: &[Rule], grounds: &[crate::drawing::GroundBox],
                   empty: &[usize]) -> (Vec<W>, Vec<(usize, String)>) {
    let field = |w: &W| w.r().field;
    let shows = |k: usize| -> Option<String> {
        match page_fields[k].tick {
            Some(true) => Some("☒".into()),
            Some(false) => Some("☐".into()),
            None => empty.contains(&k).then(|| crate::writer::EMPTY_FIELD.to_string()),
        }
    };
    let marked: Vec<usize> = (0..page_fields.len()).filter(|&k| shows(k).is_some()).collect();
    if marked.is_empty() && !words.iter().any(|w| field(w).is_some()) {
        return (words, vec![]);
    }
    let page: Vec<W> = words.iter().filter(|w| field(w).is_none() && !w.r().rot.is_some_and(|r| r != 0.0)).cloned().collect();
    // each field's words in stream order, the fields in the order they come
    let mut groups: IndexMap<usize, Vec<W>> = IndexMap::default();
    for w in &words {
        if let Some(k) = field(w) {
            groups.entry(k).or_default().push(w.clone());
        }
    }
    let present: Vec<usize> = groups.keys().copied().chain(marked.iter().copied()).collect();
    // the colour painted last at a point, white the paper's (word_fills)
    let ground = |x: f64, y: f64| -> Option<crate::drawing::Ground> {
        match grounds.iter().rev().find(|(l, b, r, t, _, shape)| *b <= y && y <= *t && *l <= x && x <= *r && shape.iter().all(|s| crate::drawing::painted_at(s, x, y))).map(|g| g.4.clone()) {
            None | Some(crate::drawing::Ground::Paper) | Some(crate::drawing::Ground::Col((255, 255, 255))) => None,
            g => g,
        }
    };
    // the word field k stands with on its line, and whether it stands after it
    let anchor = |k: usize| -> Option<(W, bool)> {
        let (l, b, r, t) = rects[k];
        let mid = (b + t) / 2.0;
        let text = page_fields[k].tick.is_none();
        // a field of text beside more than one line of the words before it stands on none of them; words stand on one
        // line as the words of a line do (in_slice)
        let mut lines: Vec<(f64, f64)> = vec![];
        for g in &page {
            let w = g.r();
            let (wr, wy, lh) = (w.r.unwrap(), w.y.unwrap(), w.lh.unwrap());
            let one = |&(y, h): &(f64, f64)| (y - wy).abs() <= NOISE * lh || in_slice(&Slot { y, lh: h, degrees: 0.0 }, &Slot { y: wy, lh, degrees: 0.0 }, SLICE_REACH);
            if wr <= l && b <= wy + lh / 2.0 && wy + lh / 2.0 <= t && !lines.iter().any(one) {
                lines.push((wy, lh));
            }
        }
        if text && lines.len() > 1 {
            return None;
        }
        let near: Vec<(f64, f64, &W)> = page.iter().filter_map(|g| {
            let w = g.r();
            let (wx, wr, wy, lh) = (w.x.unwrap(), w.r.unwrap(), w.y.unwrap(), w.lh.unwrap());
            let at = wy + lh / 2.0;
            // a rule drawn up the line between them: the word is another cell's; another field between them: the
            // word is that field's neighbour
            let (lo, hi) = if wr <= l { (wr, l) } else { (r, wx) };
            // a rule of the field's own box - its edge, a box's square - stands no further out than its text is set in,
            // unless rules drawn across over the word and under it reach it: then it is a side of the word's cell
            let pad = page_fields[k].pad;
            let (mx, tol) = ((wx + wr) / 2.0, EDGE_NOISE * lh);
            let side = |x: f64, y0: f64, y1: f64, over: bool| horizontals.iter().any(|&(hy, hx0, hx1)| {
                (if over { hy >= at } else { hy <= at }) && hx0 <= mx && mx <= hx1 && hx0 - tol <= x && x <= hx1 + tol && y0 - tol <= hy && hy <= y1 + tol
            });
            let apart = verticals.iter().any(|&(x, y0, y1)| lo <= x && x <= hi && y0 <= py::min(at, mid) && py::max(at, mid) <= y1
                && (x < l - pad || r + pad < x || side(x, y0, y1, true) && side(x, y0, y1, false)))
                || present.iter().any(|&j| { let (jl, jb, jr, jt) = rects[j]; j != k && lo <= jl && jr <= hi && (b <= (jb + jt) / 2.0 && (jb + jt) / 2.0 <= t || jb <= mid && mid <= jt) });
            // a field of text in a cell of one colour, the word on another: the word is another cell's
            let other = text && ground((l + r) / 2.0, mid) != ground((wx + wr) / 2.0, wy + 0.3 * lh);
            // a field of text follows its label, which is read before it: it stands after a word, not before one
            let follows = !text || (wx + wr) / 2.0 < (l + r) / 2.0;
            let gap = py::max(l - wr, wx - r);
            // a box before its label stands where a bullet stands before its line, within 3 of its glyph heights
            // (drawn_bullets)
            let size = w.size.unwrap_or(lh);
            // a field stands beside the word, not over or under it
            let near = (gap <= py::max(t - b, size) || !text && r <= wx && gap <= 3.0 * lh) && (gap >= -pad || b <= at && at <= t);
            (b <= at && at <= t || in_slice(&Slot { y: b, lh: t - b, degrees: 0.0 }, &Slot { y: wy, lh, degrees: 0.0 }, SLICE_REACH)).then_some(())
                .filter(|_| !apart && !other && near && follows).map(|_| (gap, (at - mid).abs(), g))
        }).collect();
        // a box stands on the line whose middle is its own, beside the nearest word on it; a field of text by the
        // nearest word
        let (_, _, g) = py::min_by_key(near.into_iter(), |(gap, dy, g)| if text { (*gap, *dy, g.r().x.unwrap()) } else { (*dy, *gap, g.r().x.unwrap()) })?;
        let (gx, gr) = (g.r().x.unwrap(), g.r().r.unwrap());
        Some((g.clone(), (l + r) / 2.0 >= (gx + gr) / 2.0))
    };
    let (mut after, mut before): (HashMap<u64, Vec<(f64, usize)>>, HashMap<u64, Vec<(f64, usize)>>) = (HashMap::default(), HashMap::default());
    let mut moved: HashSet<usize> = HashSet::default();
    for (&k, ws) in &groups {
        if ws[0].r().rot.is_some_and(|r| r != 0.0) {
            continue;
        }
        let Some((g, after_it)) = anchor(k) else { continue };
        let side = if after_it { &mut after } else { &mut before };
        side.entry(g.id()).or_default().push((rects[k].0, k));
        moved.insert(k);
    }
    // the marks at each word, from the left: (word, before it, after it)
    let mut marks: IndexMap<u64, (W, Vec<(f64, usize)>, Vec<(f64, usize)>)> = IndexMap::default();
    let mut loose = vec![];
    for &k in &marked {
        match anchor(k) {
            Some((g, after_it)) => {
                let e = marks.entry(g.id()).or_insert_with(|| (g.clone(), vec![], vec![]));
                if after_it { e.2.push((rects[k].0, k)) } else { e.1.push((rects[k].0, k)) }
            }
            None => loose.push((k, shows(k).unwrap())),
        }
    }
    for (_, (g, a, z)) in marks {
        let order = |mut v: Vec<(f64, usize)>| -> Vec<String> {
            v.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(std::cmp::Ordering::Equal));
            v.into_iter().map(|(_, k)| shows(k).unwrap()).collect()
        };
        g.w().field_marks = Some((order(a), order(z)));
    }
    if moved.is_empty() {
        return (words, loose);
    }
    let put = |at: Option<&Vec<(f64, usize)>>, out: &mut Vec<W>| {
        let mut ks = at.cloned().unwrap_or_default();
        ks.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        for (_, k) in ks {
            out.extend(groups[&k].iter().cloned());
        }
    };
    let mut out = vec![];
    for w in &words {
        if field(w).is_some_and(|k| moved.contains(&k)) {
            continue;
        }
        put(before.get(&w.id()), &mut out);
        out.push(w.clone());
        put(after.get(&w.id()), &mut out);
    }
    (out, loose)
}

/// A letter set as a bullet: Word sets the bullet of a list's second level as the small letter »o« in a font of its
/// own, Courier New, before the item's text in the text's font. An »o« alone at the start of its line, before a word on
/// its baseline in another family of font (symbols::family, its style left out), is such a bullet, and is marked as
/// one, as a drawn bullet is (raw.drawn), its text kept: each item of the second level of the lists of what a leader is
/// to agree on stood as a row of a table whose first column held the »o«, and the item over each list kept its letter,
/// »b.«, apart from its text. The font tells it from the word »o« of Spanish, Italian or Czech, which a line sets in
/// the font of its text; an »o« set in italics, before a word that begins with no letter or digit, is a variable of a
/// formula: the point »o« of »o ∈ M« and of »o if η o < 0.1«. Its text stays »o« where no list reads it.
fn letter_bullets(words: &[W]) {
    let family = |w: &RawWord| -> String {
        let k = crate::symbols::family(w.font.as_deref().unwrap_or(""));
        ["bolditalic", "boldoblique", "italic", "oblique", "bold", "regular"].iter().find_map(|s| k.strip_suffix(s)).unwrap_or(&k).to_string()
    };
    let mut found: Vec<usize> = vec![];
    for k in 0..words.len() {
        let w = words[k].r();
        if w.text.as_deref() != Some("o") || w.painted != Some(true) || w.ocr == Some(true) || w.drawn == Some(true) || w.italic == Some(true) {
            continue;
        }
        let (Some(x), Some(r), Some(y), Some(lh)) = (w.x, w.r, w.y, w.lh) else { continue };
        let on = |v: &RawWord| v.y.is_some_and(|vy| (vy - y).abs() <= NOISE * lh);
        let first = k == 0 || {
            let p = words[k - 1].r();
            !(on(&p) && p.r.is_some_and(|pr| pr <= x))
        };
        let before = words.get(k + 1).is_some_and(|n| {
            let n = n.r();
            on(&n) && n.x.is_some_and(|nx| nx >= r) && family(&n) != family(&w)
                && n.text.as_deref().and_then(|t| t.chars().next()).is_some_and(unicode::isalnum)
        });
        if first && before {
            found.push(k);
        }
    }
    for k in found {
        words[k].w().drawn = Some(true);
    }
}

/// (1) pdfium's glyphs -> words in stream order, each with x, y, soi and style, and the drawn things on the page.
///
/// soi is the word's place in stream - the list's own index. The word's full record from pdfium
/// comes along in .raw, so nothing is thrown away and nothing is used without being in the
/// design. A bullet that is drawn stands in stream as a word of its own (DRAWN_BULLET,
/// raw.drawn) right before the word it stands in front of.
///
/// The hidden text (hidden_glyphs) comes on its own, in stream order, last: it is not on the page, so it
/// is not included when bullets, lines and columns are found. Each hidden word knows the visible words stream writes
/// right before and right after it (raw.stream_before, raw.stream_next), for its place (hidden_places).
///
/// Where the page is a scan (read_page_as), its OCR layer is read as the page's text (scan): its glyphs are not hidden,
/// and they keep their mark as the layer's (Glyph.ocr), which says the text is presumed to be the scan's (data-ocr).
pub fn page_words(doc: &Document, n: usize, page: &Page, links: &[Link], own: Option<&Own>, scan: bool) -> (Vec<Wd>, f64, f64, Drawing, Vec<Wd>) {
    let (raw_words, unit, h, (direction, mirror)) = {
        let tp = crate::page::text_page(page).expect("the text page");
        let unlike = |asked: &IndexMap<shapes::AskKey, (String, Vec<i64>)>| -> IndexMap<shapes::AskKey, Option<String>> {
            apart::drawn(doc, n, apart::Ask::Unlike(asked.clone()))
        };
        let (mut hidden, ocr) = hidden::hidden_glyphs(doc, n, page, &tp);
        if scan {
            hidden.retain(|i, _| !ocr.contains(i));
        }
        words_in_stream(&tp, links, &fonts::font_programs(page), Some(&hidden), own, Some(&unlike), &ocr)
    };
    let mut before: Option<W> = None;
    let mut waiting: Vec<W> = vec![];
    for w in &raw_words {
        if w.r().hidden.is_some_and(|x| !x.is_empty()) {
            w.w().stream_before = before.clone();
            waiting.push(w.clone());
            continue;
        }
        before = Some(w.clone());
        for v in &waiting {
            v.w().stream_next = Some(w.clone());
        }
        waiting = vec![];
    }
    let is_hidden = |w: &W| w.r().hidden.is_some_and(|x| !x.is_empty());
    let mut drawing = drawing_of(page, direction, mirror);
    // on a scan, the ink that no text stands on is a drawing's strokes (scan_strokes), which pass the text in their box
    // as an open line does: the labels of a structure or a graph on the scan stand in a figure (figures_of)
    if scan {
        let strokes: Vec<Box4> = apart::drawn(doc, n, apart::Ask::Strokes(h));
        for k in strokes {
            let k = crate::frame::mirrored(crate::geometry::rotate_box(k, direction), mirror);
            drawing.curves.push((k.0, k.1, k.2, k.3, true, None, false));
        }
    }
    let raw_words = in_place(&raw_words, &drawing.grounds);
    let typed: HashSet<usize> = raw_words.iter().filter_map(|w| w.r().field).collect();
    let hidden_words: Vec<W> = raw_words.iter().filter(|w| is_hidden(w)).cloned().collect();
    let raw_words: Vec<W> = raw_words.iter().filter(|w| !is_hidden(w)).cloned().collect();
    // where each field's first line stands: a box's box, a field's of one line all of it, and a field of several lines
    // the line at its top, as high as the page's letters, where its text begins
    let boxes: Vec<Box4> = page.fields.iter().map(|f| crate::frame::mirrored(crate::geometry::rotate_box(f.rect, direction), mirror)).collect();
    let rects: Vec<Box4> = page.fields.iter().zip(&boxes).map(|(f, &(l, b, r, t))| if f.lines { (l, py::max(b, t - h), r, t) } else { (l, b, r, t) }).collect();
    let empty: Vec<usize> = page.fields.iter().enumerate().filter(|(k, f)| f.tick.is_none() && !typed.contains(k)).map(|(k, _)| k).collect();
    let (raw_words, loose) = fields_in_lines(raw_words, &page.fields, &rects, &drawing.verticals, &drawing.horizontals, &drawing.grounds, &empty);
    drawing.fields = loose.into_iter().map(|(k, t)| (boxes[k], t)).collect();
    let figures: Vec<Box4> = drawing.shapes.iter().chain(&drawing.images).copied().collect();
    let raw_words = drawn_bullets(raw_words, &figures, h, Some((&drawing.horizontals, &drawing.verticals)));
    // an image drawn as a bullet is written •
    let mut bullets: Vec<Box4> = vec![];
    for w in &raw_words {
        if w.r().drawn == Some(true) {
            let k = w.r().box_.unwrap();
            if !bullets.contains(&k) {
                bullets.push(k);
            }
        }
    }
    drawing.bullets = bullets;
    letter_bullets(&raw_words);
    word_fills(&raw_words, &drawing.grounds);
    // an underline or strike-through belongs to the text and is no rule in the layout: an underlined reference in a
    // table's cell does not stand between two rows {(rule, kind): whether the decoration is drawn on the text}: it
    // shows - by its colour on its ground where they say it, else as the page shows it (rules_shown) - and a strike
    // lies over its text: in the text's colour, or drawn after the text in the stream, over it (word_decorations). The
    // steps of a radial gradient on a slide, thin bands in shades of pink, cross the »2« drawn over them in black: a
    // glare behind the figure, where Word draws a line it strikes through »720« with right after the text.
    let seen_of = drawing.seen.clone();
    let shown = |found: &[(Rule, &'static str, Vec<W>)]| -> HashMap<(RuleKey, &'static str), bool> {
        let mut seen: IndexMap<RuleKey, (Option<bool>, Option<Box4>, Option<BTreeSet<usize>>, Option<Colour4>)> = IndexMap::default();
        for (r, _, _) in found {
            let v = match seen_of.get(&(true, rule_key(*r))) {
                Some((s, k, objs, col)) => (*s, Some(*k), Some(objs.clone()), *col),
                None => (Some(true), None, None, None),
            };
            seen.insert(rule_key(*r), v);
        }
        let asked: Vec<((f64, f64, f64), Box4, Vec<usize>)> = seen.iter().filter(|(_, (s, _, objs, _))| {
            s.is_none() && objs.as_ref().is_some_and(|o| !o.is_empty())
        }).map(|(r, (_, k, objs, _))| ((r.0.0, r.1.0, r.2.0), k.unwrap(), objs.clone().unwrap().into_iter().collect())).collect();
        let out: Vec<((f64, f64, f64), bool)> = if asked.is_empty() { vec![] } else { apart::drawn(doc, n, apart::Ask::Rules(asked.clone())) };
        let order: HashMap<usize, usize> = page.objects(4).iter().enumerate().map(|(i, o)| (o.raw as usize, i)).collect();
        let over = |r: &Rule, run: &[W]| {
            let (_, _, objs, col) = &seen[&rule_key(*r)];
            if col.is_none() || run.iter().any(|w| { let c = w.r().colour; c.is_none() || like_colour(*col, c) }) {
                return true;
            }
            let text: Vec<usize> = run.iter().flat_map(|w| w.r().objs.clone().unwrap_or_default().into_iter()
                .filter_map(|o| order.get(&o).copied()).collect::<Vec<_>>()).collect();
            let objs = objs.clone().unwrap_or_default();
            objs.is_empty() || text.is_empty() || *objs.iter().max().unwrap() > *text.iter().min().unwrap()
        };
        let mut res = HashMap::default();
        for (r, kind, run) in found {
            let shows = match out.iter().find(|(q, _)| q == r) {
                Some((_, s)) => *s,
                None => seen[&rule_key(*r)].0 != Some(false),
            };
            res.insert((rule_key(*r), *kind), shows && (*kind != "line-through" || over(r, run)));
        }
        res
    };
    // the pieces of lines that may decorate the text: the rules, the lines stroked thicker than a rule, and the strokes
    // too short to be rules on their own. A line drawn in rules side by side is taken whole: the rules under the total of
    // each year, a line's thickness apart, are the table's, though one of them is as wide as its number
    let whole: Vec<Rule> = drawing.horizontals.iter().filter(|r| !drawing.parted.iter().any(|(_, rs)| rs.contains(r)))
        .chain(drawing.parted.iter().map(|(line, _)| line)).copied().collect();
    let pieces: Vec<LinePiece> = whole.iter().map(|r| {
        let key = (true, rule_key(*r));
        (*r, drawing.thickness.get(&key).copied().unwrap_or(0.0), drawing.seen.get(&key).and_then(|s| s.3), true)
    }).chain(drawing.lines.iter().map(|&(r, thick, colour)| (r, thick, colour, true)))
        .chain(drawing.strokes.iter().map(|&(r, thick, colour)| (r, thick, colour, false))).collect();
    let decoration = word_decorations(&raw_words, &pieces, Some(&shown));
    let parted: Vec<Rule> = drawing.parted.iter().filter(|(line, _)| decoration.contains(line)).flat_map(|(_, rs)| rs.clone()).collect();
    drawing.horizontals.retain(|st| !decoration.contains(st) && !parted.contains(st));
    // the images that stand on a line as glyphs go into it, measured against the page's word gap as the layout measures
    // it (inline_images)
    let not_bullets: Vec<Box4> = drawing.images.iter().copied().filter(|b| !drawing.bullets.contains(b)).collect();
    let images = tiles(&not_bullets, h, &drawing.horizontals, &drawing.verticals);
    drawing.inline = vec![];
    let mut raw_words = raw_words;
    if !images.is_empty() && !raw_words.is_empty() {
        let lines = lines_of(&runs_of(&as_words(&raw_words)), None);
        for l in &lines {
            gaps_of(l);
        }
        let grid = crate::page::box_on_grid(page, direction, mirror, true);
        let (ws, inline) = inline_images(raw_words, &images, &drawing.sha256, &drawing.bullets, word_gap_em(&lines), &grid);
        raw_words = ws;
        drawing.inline = inline;
    }
    (as_words(&raw_words), unit, h, drawing, as_words(&hidden_words))
}

/// `w.raw.size or w.lh`
pub fn size_em(w: &Word) -> f64 {
    w.em()
}

/// The word's ink box (raw.box).
fn rb(w: &Word) -> Box4 {
    w.raw_box().expect("a word without a box")
}

fn raw_flag(w: &Word, f: impl Fn(&RawWord) -> Option<bool>) -> bool {
    w.raw.as_ref().is_some_and(|r| f(&r.r()) == Some(true))
}

pub fn big_sign(w: &Word) -> bool {
    raw_flag(w, |r| r.hangs) || raw_flag(w, |r| r.tall)
}

pub fn above_bar(w: &Word, y: f64, thick: f64) -> bool {
    rb(w).1 >= y - thick
}

pub fn bar_gap(w: &Word, y: f64, thick: f64) -> f64 {
    if above_bar(w, y, thick) { rb(w).1 - y } else { y - rb(w).3 }
}

pub fn within_bar(w: &Word, x0: f64, x1: f64, y: f64, thick: f64) -> bool {
    let k = rb(w);
    x0 - size_em(w) / 4.0 <= k.0 && k.2 <= x1 + size_em(w) / 4.0 && (above_bar(w, y, thick) || k.3 <= y + thick)
}

pub fn built_on_bar(w: &Word, x0: f64, x1: f64, y: f64, thick: f64) -> bool {
    let g = bar_gap(w, y, thick);
    within_bar(w, x0, x1, y, thick) && 0.0 <= g && g <= WIDE * size_em(w)
}

pub fn on_sign(v: &Word, u: &Word) -> bool {
    let (m, n) = (rb(v), rb(u));
    size_em(v) < size_em(u) && -size_em(u) / 4.0 <= m.0 - n.2 && m.0 - n.2 <= size_em(u) && overlaps(m.1, m.3, n.1, n.3)
}

pub fn stacked_rows(ws: &[Wd], hosts: &IndexMap<u64, Wd>, size: f64) -> bool {
    let free: Vec<Box4> = ws.iter().filter(|w| !hosts.contains_key(&w.id()) && size_em(&w.r()) >= size).map(|w| rb(&w.r())).collect();
    free.iter().any(|m| free.iter().any(|n| m.1 >= n.3 && overlaps(m.0, m.2, n.0, n.2)))
}

pub fn run_beyond(i: usize, step: i64, k: Box4, order: &[Wd]) -> Vec<Wd> {
    let mut out = vec![];
    let mut i = i as i64 + step;
    while 0 <= i && (i as usize) < order.len() && !big_sign(&order[i as usize].r()) {
        let o = order[i as usize].r();
        let (m, e) = (rb(&o), size_em(&o) / 4.0);
        if !(k.1 - e <= m.1 && m.3 <= k.3 + e && if step > 0 { m.0 >= k.2 - e } else { m.2 <= k.0 + e }) {
            break;
        }
        out.push(order[i as usize].clone());
        i += step;
    }
    out
}

pub fn under_word(v: &Word, w: &Word) -> bool {
    let (m, k) = (rb(v), rb(w));
    size_em(v) < size_em(w) && m.3 <= w.y && k.1 - m.3 <= size_em(w)
}

/// The glyphs of the text that Unicode sets apart for math, its Mathematical Alphanumeric Symbols (U+1D400-U+1D7FF):
/// math in any font - »𝑡« in »(𝑡)«, set in the symbol font txsys, whose name says nothing of math.
pub fn math_letters(t: &str) -> usize {
    t.chars().filter(|&c| (0x1D400..=0x1D7FF).contains(&(c as u32))).count()
}

/// The word stands in a math font: the name says so, or the font's family name does (Mathcad's »CIDFont+F2« is »Mathcad
/// UniMath Prime«).
pub fn math_word(w: &Word) -> bool {
    let family = w.raw.as_ref().and_then(|r| r.r().family.clone()).unwrap_or_default();
    crate::stream::math_font().is_match(&crate::glyphs::face(Some(&w.font))) || crate::stream::math_font().is_match(&family)
}

pub fn mathy(u: &Word) -> bool {
    math_word(u) || u.text.chars().any(|c| unicode::category(c) == "Sm")
}

pub fn on_its_line(k: i64, order: &[Wd], hosts: &IndexMap<u64, Wd>, w: &Word) -> bool {
    if !(0 <= k && (k as usize) < order.len()) {
        return false;
    }
    let o = &order[k as usize];
    // a piece of math built in the line stands where its host does
    let u = hosts.get(&o.id()).unwrap_or(o).r();
    (u.y - w.y).abs() <= crate::drawing::BASE_TOL * size_em(w) && (mathy(&o.r()) || mathy(&u) || hosts.contains_key(&o.id()))
}

/// v stands over or under the sign s, in its width - a quarter of an em's ink past it at most - set smaller than the
/// sign, as a limit is: a letter right after an opening bracket, in the bracket's size, stands beside it - »t« of »( t
/// n 1 h 1 …«, taken with its scripts as the bracket's limit, stood on a line of its own beside the line's other half,
/// and »ḡ j« of »max j [ ḡ j z (h(z)) ]« on one under its sentence.
pub fn limit_over(v: &Word, s: &Word) -> bool {
    let (m, n) = (rb(v), rb(s));
    m.0 < n.2 + size_em(s) / 4.0 && n.0 - size_em(s) / 4.0 < m.2 && size_em(v) < size_em(s)
}

/// v is a piece of the same sign, on it: right over or under it in its width, the ends of their ink touching.
pub fn touches_sign(v: &Word, k: Box4, w: &Word) -> bool {
    let m = rb(v);
    overlaps(m.0, m.2, k.0, k.2) && py::min((m.1 - k.3).abs(), (k.1 - m.3).abs()) <= EDGE_NOISE * size_em(w)
}

pub fn script_beside(v: &Word, u: &Word) -> bool {
    let (m, n) = (rb(v), rb(u));
    size_em(v) < size_em(u) && -size_em(u) / 4.0 <= m.0 - n.2 && m.0 - n.2 <= size_em(u) / 2.0 && overlaps(m.1, m.3, n.1, n.3)
}

pub fn on_baseline(v: &Word) -> bool {
    let m = rb(v);
    m.3 - v.y > v.y - m.1 && m.3 - m.1 <= (1.0 + EDGE_NOISE) * size_em(v)
}

/// `bisect.bisect_left(a, x)`
pub fn bisect_left(a: &[f64], x: f64) -> usize {
    let (mut lo, mut hi) = (0, a.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if a[mid] < x { lo = mid + 1 } else { hi = mid }
    }
    lo
}

/// (3) The math built in two dimensions in a line - its fractions and its big signs - read from what is drawn and
/// where it stands, in any font: its words are the pieces of the line it is set in (lines_of).
///
/// A fraction is a drawn bar - a rule, or a shape no thicker than a quarter of the em of the glyphs over and under it -
/// and a stretch of stream that writes words over it and then words under it, the numerator and the denominator, each
/// within its width - a glyph's ink reaches a quarter of its em past it at most - and within WIDE ems of it, at least
/// one of them right over it and one right under it, at most an em from it: what is built in them is theirs, »∂u s«
/// with its exponent over »∂r«. The widest of them is as wide as the bar - its ink within half an em of the bar's ends:
/// a glyph's ink stands in from its box, and the bar is as wide as the box, »dζ 2« under »d 2« 0.24 em in from the bar
/// on its left.
///
/// A fraction is set in a line: stream writes a word right before it or right after it - past a big sign that hangs
/// under its line, the brackets around »1/q − 1/p« - that stands beside the bar, at most WIDE ems from it, with the bar
/// in the lower half of its em: where math sets its axis, at the height of a minus sign. The fraction's words are
/// pieces of that word's line (lines_of): »∇w 1 (x)« over »w 1 (x)« after »that« stood on lines of their own, and the
/// denominator took the »=« after it with it. Two rows of a table with a rule between them, one written right after the
/// other, are no fraction: no word stands beside the rule on a line. A fraction in a fraction stands on the line the
/// outer one is set in.
///
/// A big sign that hangs under the point it is set at (words_in_stream) - a tall bracket, an integral, a sum - stands
/// on the line of the word stream writes right before or right after it - past its limits - beside it, at most WIDE ems
/// from it, whose baseline its ink spans, when no other line stands beside it in its height, however tall it is: the
/// brackets of »∇ ( w 2 / w 1 ) = w 2 / w 1 ( ∇w 2 / w 2 − ∇w 1 / w 1 ) = 0 a.e. on Ω.« stood on a line of their own
/// over it, and the line fell apart at the air they left. One that stands around several lines - the cases of »x i,j =
/// { E miss , if …; E num (…), otherwise.«, the three lines of a cell in brackets - stands on none of them; so does a
/// sign built of pieces that stand on each other, the top, the middle and the bottom of a tall brace, whose middle was
/// set on the line of the brace's own piece under it (the cases of formula 10).
///
/// Returns {piece.id: the word whose line it stands on}.
pub fn built_of(words: &[Wd], drawing: &Drawing) -> IndexMap<u64, Wd> {
    let mut order: Vec<Wd> = words.iter().filter(|w| { let w = w.r(); w.degrees == 0.0 && w.raw_box().is_some() }).cloned().collect();
    order.sort_by_key(|w| w.r().soi);
    let at: HashMap<u64, usize> = order.iter().enumerate().map(|(i, w)| (w.id(), i)).collect();
    let em = |w: &Wd| size_em(&w.r());
    let bx = |w: &Wd| rb(&w.r());
    // A big sign is one that hangs (words_in_stream) - TeX's - or a word with a glyph more than WIDE ems high, wherever
    // the point it is set at stands: a font of OpenType math sets its big brackets on the line, around the axis - the
    // brackets of the matrices of »例如 𝐴 = (1 0; 0 0), …« in NewCMMath, three ems high, stand 1.2 ems under the baseline
    // and 1.8 over it, and stream writes the comma after the last one in its word, »),«
    let mut bars: Vec<(f64, f64, f64, f64)> = drawing.horizontals.iter().map(|&(y, x0, x1)| (y, x0, x1, 0.0)).collect();
    bars.extend(drawing.shapes.iter().filter(|k| k.2 - k.0 > 2.0 * (k.3 - k.1)).map(|k| ((k.1 + k.3) / 2.0, k.0, k.2, k.3 - k.1)));
    // or an image in the line drawn as a thin stroke: the bars of »Q ( 1/v , u/v )«, each an image half a point high,
    // and the line fell apart into its numerators and denominators
    let strokes: Vec<Wd> = order.iter().filter(|w| {
        let k = bx(w);
        w.r().raw.as_ref().is_some_and(|r| r.r().image.is_some()) && k.2 - k.0 > 2.0 * (k.3 - k.1)
    }).cloned().collect();
    bars.extend(strokes.iter().map(|w| { let k = bx(w); ((k.1 + k.3) / 2.0, k.0, k.2, k.3 - k.1) }));
    // a stack set between two big signs with no bar - a binomial coefficient - is built as a fraction is, its bar where
    // its rows part: stream writes the upper row and then the lower, between the signs and within their height (a
    // quarter of an em's ink past it at most), the one clear over the other in the same width. »[n]« over »r« in »( [n]
    // r ) = {T ⊆ [n] : |T| = r}«: the closing bracket went with »r« onto a line of its own, and the sentence fell apart
    // at the air it left
    let hangs = |w: &Wd| raw_flag(&w.r(), |r| r.hangs);
    let signs: Vec<Wd> = order.iter().filter(|w| { let k = bx(w); hangs(w) && k.3 - k.1 <= WIDE * em(w) }).cloned().collect();
    for (a, b) in signs.iter().zip(signs.iter().skip(1)) {
        let inner = &order[at[&a.id()] + 1..at[&b.id()].max(at[&a.id()] + 1)];
        let (ka, kb) = (bx(a), bx(b));
        if inner.is_empty() || inner.iter().any(hangs) || !overlaps(ka.1, ka.3, kb.1, kb.3) {
            continue;
        }
        let (low, high) = (py::min(ka.1, kb.1), py::max(ka.3, kb.3));
        if !inner.iter().all(|w| { let k = bx(w); ka.2 <= k.0 && k.2 <= kb.0 && low - em(w) / 4.0 <= k.1 && k.3 <= high + em(w) / 4.0 }) {
            continue;
        }
        for t in 1..inner.len() {
            let (up, down) = (&inner[..t], &inner[t..]);
            let floor = py::min_of(up.iter().map(|w| bx(w).1));
            let ceiling = py::max_of(down.iter().map(|w| bx(w).3));
            let (x0, x1) = (py::min_of(inner.iter().map(|w| bx(w).0)), py::max_of(inner.iter().map(|w| bx(w).2)));
            let span = |ws: &[Wd]| (py::min_of(ws.iter().map(|w| w.r().x)), py::max_of(ws.iter().map(|w| w.r().r)));
            let ((ua, ub), (da, db)) = (span(up), span(down));
            if floor >= ceiling && overlaps(ua, ub, da, db)
                && !bars.iter().any(|&(y, c0, c1, _)| ceiling <= y && y <= floor && overlaps(x0, x1, c0, c1)) {
                bars.push(((floor + ceiling) / 2.0, x0, x1, 0.0));
                break;
            }
        }
    }
    let reach = WIDE * if order.is_empty() { 0.0 } else { py::max_of(order.iter().map(em)) };
    let mut rows = order.clone();
    rows.sort_by(|a, b| bx(a).1.partial_cmp(&bx(b).1).unwrap_or(std::cmp::Ordering::Equal));
    let bottoms: Vec<f64> = rows.iter().map(|w| bx(w).1).collect();
    let mut hosts: IndexMap<u64, Wd> = IndexMap::default();
    let mut by_width = bars.clone();
    // the widest first: a fraction in a fraction is the outer one's
    by_width.sort_by(|a, b| (a.1 - a.2).partial_cmp(&(b.1 - b.2)).unwrap_or(std::cmp::Ordering::Equal));
    for (y, x0, x1, thick) in by_width {
        let span = &rows[bisect_left(&bottoms, y - 2.0 * reach)..bisect_right(&bottoms, y + reach).max(bisect_left(&bottoms, y - 2.0 * reach))];
        let mut near: Vec<Wd> = span.iter().filter(|w| built_on_bar(&w.r(), x0, x1, y, thick)).cloned().collect();
        // what is built in them is theirs: a piece set smaller in a numerator or a denominator - further from the bar
        // in its own ems - that stands within the height its neighbours reach, »g« under »2σ« in the root of the
        // denominator of »cos γ / g √(2σ/g (cos ψ m − cos γ))«: the fraction ended at it, its denominator did not fill
        // the bar, and the numerator stood on a line of its own
        if !near.is_empty() {
            let (low, high) = (py::min_of(near.iter().map(|w| bx(w).1)), py::max_of(near.iter().map(|w| bx(w).3)));
            let ids: HashSet<u64> = near.iter().map(|w| w.id()).collect();
            let more: Vec<Wd> = span.iter().filter(|w| {
                !ids.contains(&w.id()) && within_bar(&w.r(), x0, x1, y, thick) && low <= bx(w).1 && bx(w).3 <= high
            }).cloned().collect();
            near.extend(more);
        }
        let close = |w: &Wd, up: bool| above_bar(&w.r(), y, thick) == up && bar_gap(&w.r(), y, thick) <= em(w);
        let tops: Vec<Wd> = near.iter().filter(|w| close(w, true)).cloned().collect();
        if tops.is_empty() || !near.iter().any(|w| close(w, false)) {
            continue;
        }
        // the bar drawn as an image is a piece of its fraction too, wherever stream writes it
        let drawn: HashSet<u64> = strokes.iter().filter(|w| { let k = bx(w); k.0 == x0 && k.2 == x1 && (k.1 + k.3) / 2.0 == y }).map(|w| w.id()).collect();
        let inner: HashSet<u64> = near.iter().map(|w| w.id()).chain(drawn.iter().copied()).collect();
        let mut found: Option<(usize, usize)> = None;
        for o in &tops {
            let (mut lo, mut hi) = (at[&o.id()], at[&o.id()]);
            while lo > 0 && inner.contains(&order[lo - 1].id()) {
                lo -= 1;
            }
            while hi + 1 < order.len() && inner.contains(&order[hi + 1].id()) {
                hi += 1;
            }
            let stretch = &order[lo..hi + 1];
            let sides: Vec<bool> = stretch.iter().filter(|w| !drawn.contains(&w.id())).map(|w| above_bar(&w.r(), y, thick)).collect();
            if sides.iter().zip(sides.iter().skip(1)).filter(|(a, b)| a != b).count() == 1 && stretch.iter().any(|w| close(w, false)) {
                found = Some((lo, hi));
                break;
            }
        }
        let Some((lo, hi)) = found else { continue };
        let stretch = &order[lo..hi + 1];
        let pieces: Vec<&Wd> = stretch.iter().filter(|w| !drawn.contains(&w.id())).collect();
        if 4.0 * thick > py::min_of(pieces.iter().map(|w| em(w))) {
            continue;
        }
        let tol = py::median(pieces.iter().map(|w| em(w))) / 2.0;
        if py::min_of(pieces.iter().map(|w| bx(w).0)) > x0 + tol || py::max_of(pieces.iter().map(|w| bx(w).2)) < x1 - tol {
            continue;
        }
        let smallest = py::min_of(pieces.iter().map(|w| em(w)));
        let mut host: Option<Wd> = None;
        // past a big sign and the script set on it: »( (w 1 + w 2 )/2 ) 3 = 1/12 (…)«, whose closing bracket stream
        // writes after the fraction with its exponent and then the »=« - and past the script on the word before it,
        // when the fraction is set larger than that script: »cos 2« before »5π/12« in »2(cos 2 π/12 − cos 2 5π/12)«,
        // not the minus of the exponent »−1/2« the fraction stands in
        for (step, start) in [(-1i64, lo as i64 - 1), (1, hi as i64 + 1)] {
            let mut i = start;
            let n = order.len() as i64;
            while 0 <= i && i < n && {
                let (c, prev) = (order[i as usize].r(), if i > 0 { Some(order[i as usize - 1].r()) } else { None });
                big_sign(&c)
                    || step > 0 && prev.as_ref().is_some_and(|p| big_sign(p) && on_sign(&c, p))
                    || step < 0 && i > 0 && prev.as_ref().is_some_and(|p| !big_sign(p) && on_sign(&c, p)) && smallest > size_em(&c)
            } {
                i += step;
            }
            if !(0 <= i && i < n) {
                continue;
            }
            // a piece of math built in the line beside it stands where its host stands: »lρ/ρ(r A )« between »π/8« and
            // »(ρ i − ρ e ) 2 /(ρ i − ρ e )« in formula 27 measured its bar against the denominator »8« and stood on
            // lines of its own
            let c = &order[i as usize];
            let k = bx(c);
            let on = hosts.get(&c.id()).unwrap_or(c).clone();
            let air = if step < 0 { x0 - k.2 } else { k.0 - x1 };
            let (oy, oem) = (on.r().y, em(&on));
            if -em(c) / 4.0 <= air && air <= WIDE * em(c) && 0.0 <= y - oy && y - oy <= oem / 2.0 {
                host = Some(on);
                break;
            }
        }
        let Some(host) = host else { continue };
        for w in stretch {
            hosts.entry(w.id()).or_insert_with(|| host.clone());
        }
    }
    // a matrix: what stream writes between two big signs that stand beside each other - an opening and a closing
    // bracket - wholly between them and within their height, in a stack, one word clear over another in its width, is
    // built in the line the signs stand in, however tall they are: its rows are the pieces of that line, as a
    // binomial's are (above), and the signs and the rows stand on it together. »𝐴 = (1 0; 0 0)«, three ems high in the
    // sentence »例如 𝐴 = (1 0; 0 0), 𝐵 = (0 0; 0 1), 𝐴𝐵 = (0 0; 0 0) 但是«, stood in rows of its own, each entry a section
    // of its own, and so did the three matrices of »A := [−x 1 /Θ 1 α 1 α 1 ; −β 1 0] [−x 0 /Θ 0 α 0 α 0 ; −β 0 0] =
    // […].«
    let mut entries: HashMap<usize, HashSet<u64>> = HashMap::default();
    let mut mates: HashMap<usize, Vec<Wd>> = HashMap::default();
    let hung: Vec<usize> = (0..order.len()).filter(|&i| big_sign(&order[i].r())).collect();
    for (&a, &b) in hung.iter().zip(hung.iter().skip(1)) {
        let inner = &order[a + 1..b];
        let (ka, kb) = (bx(&order[a]), bx(&order[b]));
        if inner.is_empty() || !overlaps(ka.1, ka.3, kb.1, kb.3) {
            continue;
        }
        let (low, high) = (py::min(ka.1, kb.1), py::max(ka.3, kb.3));
        if !inner.iter().all(|w| {
            let (k, e) = (bx(w), em(w) / 4.0);
            ka.2 - e <= k.0 && k.2 <= kb.0 + e && low - e <= k.1 && k.3 <= high + e
        }) {
            continue;
        }
        // its rows stand in the size of its brackets: a script set over another, »∥φ h ∥ 2 Σ −1 h« between »[« and »|«
        // in »P [ ∥φ h (x h , a h )∥ 2 Σ −1 h > 2(ζ ∨ …) | x ℓ = x ℓ , a ℓ = a ℓ ]«, is no row, and formula 90 fell in
        // two at it
        let size = (1.0 - EDGE_NOISE) * py::min(em(&order[a]), em(&order[b]));
        if !stacked_rows(inner, &hosts, size) {
            continue;
        }
        // the one opens it and the other closes it: a stack of words stream writes right after the second, within its
        // height and to its right, is its own - two braces that open each its cases side by side, »∂ t |U p (t)| = {…
        // and ∇ x |U p (t)| = {…«, are no matrix, and the first cases with the words between were read into the line
        // and the second not - and so is a stack stream writes right before the first, to its left
        if stacked_rows(&run_beyond(b, 1, kb, &order), &hosts, size) || stacked_rows(&run_beyond(a, -1, ka, &order), &hosts, size) {
            continue;
        }
        for x in [a, b] {
            entries.entry(x).or_default().extend(inner.iter().map(|w| w.id()));
        }
        mates.entry(a).or_default().push(order[b].clone());
        mates.entry(b).or_default().push(order[a].clone());
    }
    // a limit under a word: what stream writes right after a word of the line - set smaller, wholly under its baseline,
    // at most an em of the word under its ink, centred under it, or under it and the words stream writes right before
    // it on its baseline in its font - with math in it, a math font or letters of math, is the word's limit, and stands
    // in its line: the word is an operator of math, »lim«, »max«, »arg min«. »y∈R n« under »arg min« in »prox γφ (x) :=
    // arg min ( φ(y) + 1/2γ ∥x − y∥ 2 ) .« stood on a line of its own under its formula, and so did »x∈[−1/(n 0 +2),
    // 1/(n 0 +2)]« under »max« and »min«, »T→∞« under »lim« and »Q ⊤ Q=I s , Q∈R N×s«, wider than »arg max« over it
    for i in 0..order.len() {
        let w = order[i].clone();
        if hosts.contains_key(&w.id()) || big_sign(&w.r()) {
            continue;
        }
        let (mut run, mut seen): (Vec<Wd>, Vec<Wd>) = (vec![], vec![]);
        for v in &order[i + 1..] {
            let m = bx(v);
            if !under_word(&v.r(), &w.r()) || run.is_empty() && (hosts.contains_key(&v.id()) || big_sign(&v.r())) {
                break;
            }
            // the math built in it goes with it, and the limit goes on past it: the fractions of »x∈[−1/(n 0 +2), 1/(n
            // 0 +2)]«, the product and the hat over its »B« in »Map CAlg (TMF,(∏ p B̂) Q )« under »×«
            let free = !hosts.contains_key(&v.id()) && !big_sign(&v.r());
            if !run.is_empty() && free && !(overlaps(m.1 - em(v) / 4.0, m.3 + em(v) / 4.0, py::min_of(seen.iter().map(|u| bx(u).1)),
                                                     py::max_of(seen.iter().map(|u| bx(u).3)))
                && m.0 - py::max_of(seen.iter().map(|u| bx(u).2)) <= em(v)) {
                break;
            }
            seen.push(v.clone());
            if free {
                run.push(v.clone());
            }
        }
        // in a math font or in letters of math: a sign alone is no evidence, »(n = 603)« under »Goal / scope« in a
        // chart, a note in a smaller size with »～« under its paragraph
        if run.is_empty() || !run.iter().any(|v| math_word(&v.r()) || math_letters(&v.r().text) > 0) {
            continue;
        }
        let mut name: Vec<Wd> = vec![w.clone()];
        while at[&name[0].id()] > 0 {
            let u = order[at[&name[0].id()] - 1].clone();
            let ok = { let (u, n0, ww) = (u.r(), name[0].r(), w.r()); u.y == ww.y && u.font == ww.font && 0.0 <= n0.x - u.r && n0.x - u.r <= size_em(&ww) };
            if !ok {
                break;
            }
            name.insert(0, u);
        }
        let (x0, x1) = (py::min_of(seen.iter().map(|v| bx(v).0)), py::max_of(seen.iter().map(|v| bx(v).2)));
        let wk = bx(&w);
        if !name.iter().any(|u| ((x0 + x1) / 2.0 - (bx(u).0 + wk.2) / 2.0).abs() <= em(&w) / 2.0) {
            continue;
        }
        // and the operator stands in math: it is math itself, »×«, or the word before it on its line is, »= arg max«,
        // »:= max«, or the word after its limit, »min x f(x)« - not »Microsoft Research« over »{a, …}@example.com«,
        // whose brace TeX sets in its math font
        let first = at[&name[0].id()] as i64;
        if !(mathy(&w.r()) || on_its_line(first - 1, &order, &hosts, &w.r()) || on_its_line((i + 1 + seen.len()) as i64, &order, &hosts, &w.r())) {
            continue;
        }
        for v in &run {
            hosts.insert(v.id(), w.clone());
        }
        let raw = w.r().raw.clone().unwrap();
        raw.w().operator = Some(true);
    }
    // the smallest first: what a sign stands around is smaller than it, and stands in its line before the sign is set
    // there - the integral with its limits »R n« inside the brackets around it
    let mut by_height = hung.clone();
    by_height.sort_by(|a, b| {
        let (ka, kb) = (bx(&order[*a]), bx(&order[*b]));
        (ka.3 - ka.1).partial_cmp(&(kb.3 - kb.1)).unwrap_or(std::cmp::Ordering::Equal)
    });
    for i in by_height {
        let w = order[i].clone();
        if hosts.contains_key(&w.id()) {
            continue;
        }
        let k = bx(&w);
        if order[i.saturating_sub(3)..(i + 4).min(order.len())].iter().any(|v| v.id() != w.id() && touches_sign(&v.r(), k, &w.r())) {
            continue;
        }
        // the host is found past the sign's limits - what stream writes right before or after it over or under it, at
        // most an em from its ink: »|S tr |« over a sum and »i=1« under it, which stood on lines of their own, the sum
        // on a third - and they are the pieces of its line too - and what is set on a limit, its own script right after
        // it, smaller, beside its end: »min« on »τ« under the integral of »∫ ∞ τ min p(x, y; t) dt < ∞?«, past the
        // sign's width, stood on a line of its own - and past a matrix's rows and its other bracket, and that one's
        // limits: the word beside the matrix is the word beside the bracket, measured from the bracket stream writes
        // last
        let (mut limits, mut beside): (Vec<Wd>, Vec<(i64, Wd, Wd)>) = (vec![], vec![]);
        let ents = entries.get(&i).cloned().unwrap_or_default();
        let mts = mates.get(&i).cloned().unwrap_or_default();
        for step in [-1i64, 1] {
            let mut j = i as i64 + step;
            let mut s = w.clone();
            let n = order.len() as i64;
            while 0 <= j && j < n && {
                let o = &order[j as usize];
                let (or_, sr) = (o.r(), s.r());
                big_sign(&or_) || ents.contains(&o.id())
                    || limit_over(&or_, &sr) && !hosts.contains_key(&o.id())
                        && py::min((bx(o).1 - bx(&s).3).abs(), (bx(&s).1 - bx(o).3).abs()) <= size_em(&sr)
                    || step > 0 && !limits.is_empty() && limits.last().unwrap().id() == order[j as usize - 1].id()
                        && !hosts.contains_key(&o.id()) && script_beside(&or_, &limits.last().unwrap().r())
            } {
                let o = order[j as usize].clone();
                if mts.iter().any(|v| v.id() == o.id()) {
                    s = o.clone();
                }
                if !big_sign(&o.r()) {
                    limits.push(o);
                }
                j += step;
            }
            if 0 <= j && j < n {
                beside.push((step, order[j as usize].clone(), s.clone()));
            }
        }
        // what stands beside it in its height - its ink in the sign's, at most WIDE ems from the sign on either side -
        // other than its limits and what stands in a line already (pieces, other signs): the text of the line the sign
        // stands in, in the largest size there, and the scripts set on the sign, smaller than the sign and than that
        // text - what stream writes right after it, to its right within an em - »Φ(p)« under the closing bracket of »(
        // ∇ ˆ N Φ ∗ X Φ ∗ Y ) Φ(p)« stood on a line of its own in the middle of its sentence's, »≃« over the closing
        // bracket of »Ell or ((∏ p B̂) Q ) ≃« over its formula - and what is set on such a script, its own script:
        // »(q)« and »i« on »t∈R« after »∑« in a sentence A glyph set from its top - more of its ink under the point it
        // is set at than over it, however deep - or taller than its size, past EDGE_NOISE, is a sign too, not a line's
        // text: a line's text stands on its baseline, in its em - the small bracket txfonts hangs from its top in »− ∑
        // q i=1 [ Λ ki ( f i − f eq i ) ] (x, t)« stood 0.98 of its height over the line
        let (lo_, hi_) = (bisect_left(&bottoms, k.1 - reach), bisect_left(&bottoms, k.3));
        let near: Vec<Wd> = rows[lo_..hi_.max(lo_)].iter().filter(|v| {
            let vk = bx(v);
            v.id() != w.id() && !hosts.contains_key(&v.id()) && !big_sign(&v.r()) && !limits.iter().any(|u| u.id() == v.id())
                && overlaps(vk.1, vk.3, k.1, k.3) && on_baseline(&v.r()) && py::max(k.0 - vk.2, vk.0 - k.2) <= WIDE * em(&w)
        }).cloned().collect();
        let text = if near.is_empty() { em(&w) } else { py::max_of(near.iter().map(em)) };
        let mut scripts: Vec<Wd> = vec![];
        for c in &order[i + 1..] {
            let m = bx(c);
            let fits = 0.0 <= m.0 - k.2 && m.0 - k.2 <= em(&w) && em(c) < py::min(em(&w), text) && overlaps(m.1, m.3, k.1, k.3)
                || scripts.iter().any(|u| script_beside(&c.r(), &u.r()));
            if hosts.contains_key(&c.id()) || !fits {
                break;
            }
            scripts.push(c.clone());
        }
        // it stands in a line when no other line stands beside it in its height: the text beside it - set in the sign's
        // size or the text's, whichever is smaller: »=« set at 10.38 pt beside the cases' »E« at 9.96 - stands on one
        // baseline (BASE_TOL: the colon of »:=« raised 0.04 em over it): math sets its text on one, and only what is
        // set smaller off it. One slice is not enough: the »=« of »ϕ i u (t) = { 0 for i ≠ j, 1 [0,ζ) for i = j.«
        // stands halfway between the two cases, in the slice of each. A sign around several lines stands in none of
        // them - the cases of »x i,j = { E miss , if …; E num (…), otherwise.«, the three lines of a cell in brackets -
        // however tall it is: the brackets of »Ell or ((∏ p B̂) Q ) ≃ ≃ Map CAlg (TMF, (∏ p B̂) Q )«, three ems high
        // around its one line, stood on lines of their own, and the formula fell apart at them into the pieces of its
        // line, »Ell or«, »≃ Map CAlg« written as text - and a sign set smaller than the text beside it stands in a
        // script, on the script's line: the words in its size, not the base the script is set on, »∫ x ϕdx« over »e« in
        // »ψ(x) = e^{(i/ℏ)∫ x ϕdx}«, which stood on a line of its own in the middle of its sentence
        let ew = em(&w);
        let line: Vec<Wd> = near.iter().filter(|v| {
            py::min(ew, text) <= em(v) && (ew >= text || em(v) <= ew) && !scripts.iter().any(|c| c.id() == v.id())
        }).cloned().collect();
        let mut apart = false;
        'pairs: for (x, a) in line.iter().enumerate() {
            for b in &line[x + 1..] {
                if (a.r().y - b.r().y).abs() > crate::drawing::BASE_TOL * py::min(em(a), em(b)) {
                    apart = true;
                    break 'pairs;
                }
            }
        }
        if apart {
            continue;
        }
        // The word beside it stands on the line its ink spans - a piece of math built in the line on the line it stands
        // on: »∑« after the denominator of »1/(q|R i |)« in »M i (R i (q) ) = 1/(q|R i |) ∑ t∈R (q) i ℓ i,t =«
        for (step, c, s) in &beside {
            let (m, n) = (bx(c), bx(s));
            let air = if *step < 0 { n.0 - m.2 } else { m.0 - n.2 };
            let on = hosts.get(&c.id()).unwrap_or(c).clone();
            let oy = on.r().y;
            if -em(c) / 4.0 <= air && air <= WIDE * em(c) && k.1 <= oy && oy <= k.3 && on.id() != w.id() {
                hosts.insert(w.id(), on.clone());
                for v in limits.iter().chain(&scripts).chain(&mts) {
                    hosts.entry(v.id()).or_insert_with(|| on.clone());
                }
                break;
            }
        }
    }
    // a piece set on a piece stands where that one stands: on the line it is set in
    let keys: Vec<u64> = hosts.keys().copied().collect();
    for key in keys {
        let mut host = hosts[&key].clone();
        let mut seen: HashSet<u64> = HashSet::from_iter([key]);
        while hosts.contains_key(&host.id()) && !seen.contains(&host.id()) {
            seen.insert(host.id());
            host = hosts[&host.id()].clone();
        }
        hosts.insert(key, host);
    }
    hosts
}

/// The words on one line between two boundaries. A garbled box stands on a line with glyphs that cannot be read
/// (mark_garbled): it is written as it stands, in a region. A formula box is math in a row with text (formula_rows):
/// it is written as a formula, and the row stands in a region. A turned box is a block of text turned against the
/// page's reading direction, read in its own frame and standing on the page as one line where its glyphs stand
/// (turned_blocks): turned is its angle, its text its lines with a line break between them, its baseline the bottom
/// of its glyphs on the page, its top their top, and its height its text's own.
#[derive(Clone, Debug)]
pub struct Box_ {
    pub words: Vec<Wd>,
    /// its line, which holds it (a weak reference: the line holds its boxes)
    pub line: crate::records::WeakRec<Line>,
    pub formula_box: bool,
    pub garbled: bool,
    pub turned: f64,
    pub id: u64,
}

impl Id for Box_ {
    fn id(&self) -> u64 {
        self.id
    }
}

pub type Bx = Rec<Box_>;

impl Box_ {
    /// Its line.
    pub fn line(&self) -> Ln {
        self.line.get()
    }
    pub fn x(&self) -> f64 {
        py::min_of(self.words.iter().map(|w| w.r().x))
    }
    pub fn r(&self) -> f64 {
        py::max_of(self.words.iter().map(|w| w.r().r))
    }
    pub fn baseline(&self) -> f64 {
        largest(&self.words).r().y
    }
    pub fn lh(&self) -> f64 {
        largest(&self.words).r().lh
    }
    /// The top of its words - of a big sign that hangs under the point it is set at, its ink's (built_of).
    pub fn top(&self) -> f64 {
        let raw_box = |w: &Word| w.raw.as_ref().unwrap().r().box_.unwrap();
        if self.turned != 0.0 {
            return py::max_of(self.words.iter().map(|w| raw_box(&w.r()).3));
        }
        py::max_of(self.words.iter().map(|w| {
            let w = w.r();
            if w.raw.as_ref().is_some_and(|r| r.r().hangs == Some(true)) { raw_box(&w).3 } else { w.y + w.lh }
        }))
    }
    pub fn soi(&self) -> usize {
        self.words.iter().map(|w| w.r().soi).min().unwrap()
    }
    /// Math built in two dimensions is set in the box's line (built_of) - a fraction, a big sign that hangs under the
    /// line - and it is not read as it stands: »∇w 1 (x) w 1 (x)« for the numerator over the denominator. The box is
    /// written in stream order, as a formula is, and stands in a region. A big sign alone is a sign (mark_garbled).
    pub fn built(&self) -> bool {
        self.words.iter().any(|w| built_piece(&w.r()))
    }
    /// The grid's cell when the box is text set on a grid (on_grid), the line's number included; otherwise None.
    pub fn cell(&self) -> Option<f64> {
        let cells: Vec<Option<f64>> = self.words.iter().map(|w| w.r().raw.as_ref().unwrap().r().cell).collect();
        if self.formula_box || self.garbled || self.built() || cells.contains(&None) { None } else { cells[0] }
    }
    /// The words with a space between them - except where the text layer has broken a word with a line break, or
    /// punctuation stands right after a word: two words on the same baseline in the same size with less than half a
    /// word gap between them (glued, see boundaries_of). »E g e nla s t ,« is »Egenlast,«, »29-10-2025 .« is
    /// »29-10-2025.«.
    pub fn text(&self) -> String {
        self.text_as(false)
    }
    /// The text as it is written (text_of, written).
    pub fn written(&self) -> String {
        self.text_as(true)
    }
    pub fn text_as(&self, written: bool) -> String {
        crate::writer::text_as(self, written)
    }
    /// The box's size in whole points - the one most of its glyphs have - and for each word whether it is bold (600 and
    /// up, as inline_runs) and italic, with the weight and font most of the word's glyphs have. Whole points, because
    /// the same font can stand as 9.0 and 9.02 or 11.04 and 11.06 in one paragraph; the size for the box as a whole,
    /// because small capitals stand mostly in the smaller size (»II. RELATED WORK«); bold or not, because pdfium
    /// guesses the weight from the stroke thickness where the file does not say it, and gives 425 and 390 in one
    /// paragraph. »3.1. Sektormål« is italic above a paragraph in plain font. A word without glyphs with style (a drawn
    /// bullet) is not counted.
    pub fn style(&self) -> (Option<i64>, Vec<(bool, bool)>) {
        let mut size: IndexMap<i64, i64> = IndexMap::default();
        let mut out: Vec<(bool, bool)> = vec![];
        let first = |c: &IndexMap<Value, i64>| py::max_by_key(c.iter(), |(_, n)| **n).map(|(v, _)| v.clone());
        for w in &self.words {
            let raw = w.r().raw.clone().unwrap();
            let raw = raw.r();
            let empty = IndexMap::default();
            let st = raw.style.as_ref().unwrap_or(&empty);
            if let Some(s) = st.get("font-size") {
                for (x, n) in s {
                    if let Value::Float(f) = x {
                        *size.entry(py::round(f.0)).or_default() += n;
                    }
                }
            }
            if let Some(v) = st.get("font-weight").filter(|v| !v.is_empty()) {
                let bold = matches!(first(v), Some(Value::Int(k)) if k >= 600);
                let italic = st.get("font-style").filter(|k| !k.is_empty()).is_some_and(|k| first(k) == Some(Value::Str("italic".into())));
                if !out.contains(&(bold, italic)) {
                    out.push((bold, italic));
                }
            }
        }
        (py::max_by_key(size.iter(), |(_, n)| **n).map(|(s, _)| *s), out)
    }
}

/// (7) The line cut at its boundaries: the words between two boundaries are a box.
pub fn boxes_of(line: &Ln) -> Vec<Bx> {
    let boundary: HashSet<u64> = line.r().gaps.iter().filter(|g| g.r().boundary).map(|g| g.r().right.id()).collect();
    let mut out: Vec<Bx> = vec![];
    for w in line.r().words.iter() {
        if out.is_empty() || boundary.contains(&w.id()) {
            out.push(Rec::new(Box_ { words: vec![w.clone()], line: line.downgrade(), formula_box: false, garbled: false, turned: 0.0, id: next_id() }));
        } else {
            out.last().unwrap().w().words.push(w.clone());
        }
    }
    line.w().boxes = out.clone();
    out
}
