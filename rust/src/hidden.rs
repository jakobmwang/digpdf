//! Hidden text: text that is in the file, but that a person cannot see on the page. Measured on glyphs, not on words: a
//! glyph is hidden only when the whole glyph is hidden. Whether it shows, the page says: pdfium renders the page with
//! the glyph and without it (glyphs_shown). How it is hidden - the ways a mark names - is read from the drawn things,
//! the glyph tried in a grid of points over its box. A finding is a fact about the page, not an interpretation. In
//! doubt the text is visible.
use crate::apart::{drawn, Ask};
use crate::dump::Dump;
use crate::paint::{box_on_page, clips_of, colour_of, form_matrices, in_box, Area, Box4, Colour4, Paint, Pt};
use crate::pdfium::{Document, Page, TextPage, R};
use crate::py;
use crate::render::{render_size, Judged, COLOUR_TOL, GRID};
use crate::maps::{IndexMap, IndexSet};
use std::collections::BTreeSet;
use crate::maps::HashMap;

/// x the page's plain font size: text below it is microscopic. Measured over the test documents: hidden text stands at
/// 0.045 and 0.001 (a ticket's code), the smallest visible at 0.13 (page numbers at 6.5 pt beside 50 pt text) and 0.24.
pub const MICRO: f64 = 0.1;
/// x the glyph's size: a glyph box thinner than this holds no ink - pdfium's box for a glyph it cannot measure, 0.01 pt
/// high. Measured over the test documents: spaces coded as other characters, soft hyphens and other blanks at most
/// 0.0015, the thinnest glyph that draws 0.0115 (a hyphen).
pub const BLANK: f64 = 0.01;
/// x: a gap is wide at at least twice the page's word gap (WIDE, defined with the gaps).
pub const WIDE: f64 = 2.0;

/// The ways text and images are hidden (HIDDEN_TYPES, hidden_glyphs), in this order: a set of them is a set of these
/// bits.
pub const HIDDEN_TYPES: [&str; 6] = ["offpage", "clipped", "covered", "invisible", "samecolour", "tiny"];
pub const OFFPAGE: Ways = Ways(1 << 0);
pub const CLIPPED: Ways = Ways(1 << 1);
pub const COVERED: Ways = Ways(1 << 2);
pub const INVISIBLE: Ways = Ways(1 << 3);
pub const SAMECOLOUR: Ways = Ways(1 << 4);
pub const TINY: Ways = Ways(1 << 5);

/// A set of the ways a glyph is hidden (of HIDDEN_TYPES' names).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct Ways(pub u16);

impl Ways {
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn has(self, w: Ways) -> bool {
        self.0 & w.0 == w.0
    }
    /// `a <= b`: every way of a is one of b.
    pub fn within(self, b: Ways) -> bool {
        self.0 & !b.0 == 0
    }
    /// The names, in HIDDEN_TYPES' order.
    pub fn names(self) -> Vec<&'static str> {
        HIDDEN_TYPES.iter().enumerate().filter(|(k, _)| self.0 & (1 << k) != 0).map(|(_, n)| *n).collect()
    }
}

impl std::ops::BitOr for Ways {
    type Output = Ways;
    fn bitor(self, o: Ways) -> Ways {
        Ways(self.0 | o.0)
    }
}

impl std::ops::BitOrAssign for Ways {
    fn bitor_assign(&mut self, o: Ways) {
        self.0 |= o.0
    }
}

impl Dump for Ways {
    /// As the check writes a frozenset of names: sorted.
    fn dump(&self, out: &mut String) {
        let mut n = self.names();
        n.sort();
        n.dump(out)
    }
}

/// ({pdfium's glyph index: the reasons} for the glyphs that are in the file but cannot be seen on page n, the glyphs of
/// an OCR layer). Whether a glyph can be seen, the page says (glyphs_shown): a glyph that does not change the page as
/// it is shown is hidden, however it is hidden, and one that does is visible, whatever is drawn around it. The page
/// knows what a reading of the drawn things does not: that a white »1« in »15%« stands on a blue slice of a ring, not
/// on the white disc in the ring's middle, whose curve stops short of it; that »~60 Mt/an« is painted orange by a
/// gradient, where pdfium gives the fill of text painted by a pattern as white; that the yellow field over the labels
/// of a pie chart is in a layer that is not shown; that a white »3« on the white part of a picture cannot be seen. The
/// page is drawn in a copy of the process (apart). Only microscopic text is hidden however it shows: a speck is not
/// text that can be read.
///
/// The ways a glyph is hidden are read from the drawn things, the glyph tried in GRID x GRID points over its box. All
/// ways are counted, not only the first - whoever wants to cheat hides in several ways at once:
///
///   offpage      the point lies outside the page's CropBox (what is shown)
///   clipped      the point lies outside the text's clipping path
///   covered      the point is painted opaquely by something drawn later in the stream - not for invisible text:
///                being covered does not make it more hidden
///   invisible    render mode 3 or 7, or alpha 0
///   samecolour   the text's colour is the background's within COLOUR_TOL, and the background is known: the last
///                thing drawn under the glyph's middle before the text is an opaque filled path, or there is nothing
///                (the paper is white). If it is an image, a shading or something transparent, the background is
///                unknown. Not for invisible text
///   tiny         the font size is under MICRO times the page's plain one (the median over the page's glyphs)
///
/// The first three apply to each point, the last three to the whole glyph. The ways are the glyph's own (invisible, the
/// background's colour, microscopic) and those of the first three that apply to every point - or, where it has none of
/// its own, those of the first three that apply to some point: a box over one half of »k« and its clipping path around
/// the other. A hidden glyph for which the drawn things name no way has the background's colour where the page without
/// it is its colour under it, and is covered where it is not.
///
/// A glyph whose box does not say where it draws is judged by the drawn things alone, as before the page was asked -
/// and so is text that is itself invisible, which draws nothing for the page to show, and a glyph too small for its
/// parts to be seen apart that the drawn things call visible (glyphs_shown): it is hidden when it is itself invisible,
/// has the background's colour or is microscopic, or when every point is hidden in one of the first three ways. A box
/// thinner than BLANK times the glyph's size holds no ink - a space the font codes as another character, a soft hyphen
/// inside »Volkswagen« - and one more than WIDE times the glyph's size high or wide is the font's, not the glyph's (a
/// Type3 font whose every glyph has a box 200 pt square at 11 pt).
///
/// The OCR layer is hidden like any other text the page does not show; that it is the image's text is a presumption,
/// which the set of its glyphs returned beside the hidden ones says, and it is made only where the page's images are
/// placed (read_page): rather once too seldom than too often. Invisible text on or under an image is taken for the
/// image's text, but only when invisible is the only reason - invisible text on an image that is also microscopic or
/// off the page is hidden (a URL at 1.2 pt in alpha 0 on an image, beside a visible one at 18 pt). It lies on the image
/// where the image paints in its box, at any of its GRID x GRID points: a headline drawn as an image that paints only
/// its letters leaves the middle of »业« and »着« clear, and the invisible text over it was read »11年种植 <hidden 业> 8大
/// <hidden 着> 力«. So is the text a scan is laid over: an OCR program can write a scanned page's text first and draw the
/// scan over all of it, the text drawn and covered, in the paper's colour or not. An image that covers all the text
/// drawn before it is such a scan where it shows that text's words in its ink - most of them, an OCR program's reading
/// of a page being what it is (scan_ink) - and the text it hides only by covering it, in the paper's colour or not, is
/// its text. A picture laid over a part of the page's text covers only that part: a photograph over a line, the stamps
/// »14.« and »12.« over the dates »7.« and »5.«; and a slide's picture laid over all of the links hidden under it does
/// not show them. Text the page hides in another way as well - cut off by a clipping path, off the page, microscopic -
/// is hidden, as the payslip's text under its picture.
///
/// Where the page writes text of its own over the scan - a line typed on it, a library's footer - the OCR layer's word
/// there is its reading of that text, which the scan does not have: the OCR layer reads »The Japan Society of
/// Mechanical Engineers« typed over the scan as »The Japan Sooiety of Meohanioal Engineers«, and the two were woven
/// word by word. A word of the OCR layer whose box the visible glyphs cover more than half of is hidden as the layer
/// hides it, and is not taken for the image's text. The glyphs of the OCR layer are not drawn: the page shows the
/// scan's letters, not theirs.
pub fn hidden_glyphs(doc: &Document, n: usize, page: &Page, tp: &TextPage) -> (IndexMap<usize, Ways>, BTreeSet<usize>) {
    let mut pb = R::FS_RECTF::default();
    unsafe { R::FPDF_GetPageBoundingBox(page.raw, &mut pb) };
    let page_box = (pb.left as f64, pb.bottom as f64, pb.right as f64, pb.top as f64);
    let objs = page.objects(6);
    let idx: HashMap<usize, usize> = objs.iter().enumerate().map(|(i, o)| (o.raw as usize, i)).collect();
    let mut paint: Vec<Paint> = vec![];
    for (i, o) in objs.iter().enumerate() {
        if o.kind == R::FPDF_PAGEOBJ_PATH {
            let (mut fm, mut st) = (0i32, 0i32);
            unsafe { R::FPDFPath_GetDrawMode(o.raw, &mut fm, &mut st) };
            if fm != 0 {
                paint.push(Paint::new(i, o, doc.raw, page.raw));
            }
        } else if o.kind == R::FPDF_PAGEOBJ_IMAGE || o.kind == R::FPDF_PAGEOBJ_SHADING {
            paint.push(Paint::new(i, o, doc.raw, page.raw));
        }
    }
    // only what is drawn over a glyph's box can cover it or be its background (paints is false outside its box): a
    // grid of 48 x 48 cells over the page, and one more on each side for everything outside it
    let cell = py::max(py::max(page_box.2 - page_box.0, page_box.3 - page_box.1), 1.0) / 48.0;
    let cells = |b: Box4| {
        let span = |a: f64, b: f64, lo: f64| {
            let f = |v: f64| (((v - lo) / cell).floor() as i64).max(-1).min(48);
            f(a)..f(b) + 1
        };
        (span(py::min(b.0, b.2), py::max(b.0, b.2), page_box.0), span(py::min(b.1, b.3), py::max(b.1, b.3), page_box.1))
    };
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::default();
    for (j, m) in paint.iter().enumerate() {
        let (xs, ys) = cells(m.box_);
        for cx in xs {
            for cy in ys.clone() {
                grid.entry((cx, cy)).or_default().push(j);
            }
        }
    }
    // The paints whose box overlaps the glyph's, and maybe a few more, in stream order.
    let over = |b: Box4| -> Vec<&Paint> {
        let (xs, ys) = cells(b);
        let mut found = BTreeSet::new();
        for cx in xs {
            for cy in ys.clone() {
                if let Some(v) = grid.get(&(cx, cy)) {
                    found.extend(v.iter().copied());
                }
            }
        }
        found.into_iter().map(|j| &paint[j]).collect()
    };
    let size = |o: &crate::pdfium::PageObject| {
        let mut fs = 0f32;
        unsafe { R::FPDFTextObj_GetFontSize(o.raw, &mut fs) };
        let mut m = R::FS_MATRIX::default();
        unsafe { R::FPDFPageObj_GetMatrix(o.raw, &mut m) };
        let det = |m: &R::FS_MATRIX| (m.a as f64 * m.d as f64 - m.b as f64 * m.c as f64).abs();
        let mut sc = py::pow(det(&m), 0.5);
        for f in form_matrices(o) {
            sc *= py::pow(det(&f), 0.5);
        }
        (fs as f64).abs() * sc // a negative font size is the size turned a half turn (TextPage::font_size)
    };
    struct Text {
        mode: i32,
        clip: Vec<Area>,
        colour: Option<Colour4>,
        size: f64,
    }
    let mut text: IndexMap<usize, Text> = IndexMap::default();
    let mut glyphs: Vec<(usize, usize)> = vec![];
    let mut line_of: HashMap<usize, i64> = HashMap::default();
    let mut line = 0i64;
    for ci in 0..unsafe { R::FPDFText_CountChars(tp.raw) }.max(0) as usize {
        let u = unsafe { R::FPDFText_GetUnicode(tp.raw, ci as i32) };
        let c = char::from_u32(u); // a lone surrogate is no character, and no space
        if c == Some('\n') {
            line += 1;
        }
        if c.is_some_and(py::isspace) {
            continue;
        }
        let to = unsafe { R::FPDFText_GetTextObject(tp.raw, ci as i32) };
        let k = if to.is_null() { None } else { idx.get(&(to as usize)).copied() };
        let Some(k) = k else { continue };
        line_of.insert(ci, line);
        if !text.contains_key(&k) {
            let o = &objs[k];
            let mode = unsafe { R::FPDFTextObj_GetTextRenderMode(o.raw) };
            let (fill, rule) = (colour_of(o.raw, R::FPDFPageObj_GetFillColor), colour_of(o.raw, R::FPDFPageObj_GetStrokeColor));
            text.insert(k, Text { mode, clip: clips_of(o), colour: if mode == 1 || mode == 5 { rule } else { fill }, size: size(o) });
        }
        glyphs.push((ci, k));
    }
    if glyphs.is_empty() {
        return (IndexMap::default(), BTreeSet::new());
    }
    let plain = py::median(glyphs.iter().map(|(_, k)| text[k].size));
    // a text object that draws the same text over another is read once (pdfium leaves it out of the text layer): it is
    // the text it lies on drawn again (»NOS PLANS D'ACTION LOCAUX« twice)
    let boxes: IndexMap<usize, Box4> = text.keys().map(|&k| (k, box_on_page(&objs[k]))).collect();
    let mut read: HashMap<(i64, i64), IndexSet<usize>> = HashMap::default();
    let mut twins: HashMap<usize, Vec<usize>> = HashMap::default();
    for (&k, &q) in &boxes {
        let (xs, ys) = cells(q);
        for cx in xs {
            for cy in ys.clone() {
                read.entry((cx, cy)).or_default().insert(k);
            }
        }
    }
    for (i, o) in objs.iter().enumerate() {
        if o.kind != R::FPDF_PAGEOBJ_TEXT || text.contains_key(&i) {
            continue;
        }
        let q = box_on_page(o);
        let (xs, ys) = cells(q);
        let common = |k: usize| {
            let b = boxes[&k];
            py::max(0.0, py::min(q.2, b.2) - py::max(q.0, b.0)) * py::max(0.0, py::min(q.3, b.3) - py::max(q.1, b.1))
        };
        let mut near = BTreeSet::new();
        for cx in xs {
            for cy in ys.clone() {
                if let Some(v) = read.get(&(cx, cy)) {
                    near.extend(v.iter().copied());
                }
            }
        }
        let best = py::max_by_key(near, |&k| common(k));
        if let Some(b) = best {
            if common(b) > 0.0 {
                twins.entry(b).or_default().push(i);
            }
        }
    }
    let pixel = 1.0 / render_size(page).2; // a pixel of the page as it is looked at, in points
    let mut found: IndexMap<usize, (Ways, Ways, bool, bool)> = IndexMap::default();
    // the glyphs set in a square, each a word of its own (in_square)
    let square: crate::maps::HashSet<usize> = glyphs.iter().filter(|(ci, _)| {
        let u = unsafe { R::FPDFText_GetUnicode(tp.raw, *ci as i32) };
        char::from_u32(u).is_some_and(|c| crate::frame::in_square(&c.to_string()))
    }).map(|(ci, _)| *ci).collect();
    // per glyph: of its GRID x GRID points, how many something drawn over it covers, and how many there are
    let mut cover: HashMap<usize, (usize, usize)> = HashMap::default();
    let mut judged: Vec<Judged> = vec![];
    let mut where_: HashMap<usize, Box4> = HashMap::default();
    for &(ci, k) in &glyphs {
        let (mut l, mut r, mut b, mut t) = (0f64, 0f64, 0f64, 0f64);
        unsafe { R::FPDFText_GetCharBox(tp.raw, ci as i32, &mut l, &mut r, &mut b, &mut t) };
        let (mut x0, mut x1, mut y0, mut y1) = (l, r, b, t);
        let tx = &text[&k];
        let (mode, colour, em) = (tx.mode, tx.colour, tx.size);
        let sound = BLANK * em <= py::min(x1 - x0, y1 - y0) && py::max(x1 - x0, y1 - y0) <= WIDE * em; // the box says where the glyph draws
        if x1 - x0 < 0.01 && y1 - y0 < 0.01 {
            let mut lb = R::FS_RECTF::default();
            unsafe { R::FPDFText_GetLooseCharBox(tp.raw, ci as i32, &mut lb) };
            (x0, x1, y0, y1) = (lb.left as f64, lb.right as f64, lb.bottom as f64, lb.top as f64);
        }
        let xs: Vec<f64> = (0..GRID).map(|a| x0 + (x1 - x0) * (a as f64 + 0.5) / GRID as f64).collect();
        let ys: Vec<f64> = (0..GRID).map(|c| y0 + (y1 - y0) * (c as f64 + 0.5) / GRID as f64).collect();
        let points: Vec<Pt> = xs.iter().flat_map(|&x| ys.iter().map(move |&y| (x, y))).collect();
        let middle = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        where_.insert(ci, (x0, y0, x1, y1));
        let near = over((x0, y0, x1, y1));
        let invisible = mode == 3 || mode == 7 || colour.is_some_and(|c| c.3 == 0);
        // a glyph whose outermost points are on the page has all of them on it, and without a clipping path none is clipped
        let inside = page_box.0 <= py::min_of(xs.iter().copied()) && py::max_of(xs.iter().copied()) <= page_box.2
            && page_box.1 <= py::min_of(ys.iter().copied()) && py::max_of(ys.iter().copied()) <= page_box.3;
        let off_page: Vec<bool> = if inside { vec![false; points.len()] } else { points.iter().map(|&p| !in_box(page_box, p)).collect() };
        let clipped: Vec<bool> = if !tx.clip.is_empty() {
            points.iter().map(|&p| !tx.clip.iter().all(|c| c.contains(p.0, p.1))).collect()
        } else {
            vec![false; points.len()]
        };
        let covered: Vec<bool> = if invisible {
            vec![false; points.len()]
        } else {
            let later: Vec<&&Paint> = near.iter().filter(|m| m.i > k && m.opaque && m.box_.0 <= x1 && m.box_.2 >= x0 && m.box_.1 <= y1 && m.box_.3 >= y0).collect();
            if !later.is_empty() { points.iter().map(|&p| later.iter().any(|m| m.paints(p, true))).collect() } else { vec![false; points.len()] }
        };
        let mut reasons = Ways::default();
        if invisible {
            reasons |= INVISIBLE;
        } else {
            let under: Vec<&&Paint> = near.iter().filter(|m| m.i < k && m.paints(middle, false)).collect();
            let bottom = under.last();
            let known = match bottom {
                None => Some((255, 255, 255)),
                Some(m) => if m.area.is_some() && m.opaque { m.colour } else { None },
            };
            if let (Some(known), Some(colour)) = (known, colour) {
                let (a, b) = ([colour.0, colour.1, colour.2], [known.0, known.1, known.2]);
                if (0..3).all(|j| (a[j] as i64 - b[j] as i64).abs() <= COLOUR_TOL as i64) {
                    reasons |= SAMECOLOUR;
                }
            }
        }
        if em < MICRO * plain {
            reasons |= TINY;
        }
        let per_point = [(OFFPAGE, &off_page), (CLIPPED, &clipped), (COVERED, &covered)];
        let mut some = Ways::default();
        for (name, v) in per_point {
            if v.iter().any(|&x| x) {
                some |= name;
            }
        }
        if !reasons.is_empty() {
            for (name, v) in per_point {
                if v.iter().all(|&x| x) {
                    reasons |= name;
                }
            }
        }
        let ocr = reasons == INVISIBLE && near.iter().any(|m| m.image && points.iter().any(|&p| m.paints(p, false))); // the OCR layer
        let everywhere = (0..points.len()).all(|j| per_point.iter().any(|(_, v)| v[j]));
        found.insert(ci, (reasons, some, everywhere, ocr));
        if sound {
            let b4 = [x0, y0, x1, y1];
            let mut again: Vec<usize> = near.iter().filter(|m| {
                let mb = [m.box_.0, m.box_.1, m.box_.2, m.box_.3];
                m.i > k && (0..4).all(|j| (mb[j] - b4[j]).abs() <= pixel)
            }).map(|m| m.i).collect();
            again.extend(twins.get(&k).cloned().unwrap_or_default());
            // the points a fill drawn over it covers: what draws the glyph again is the glyph as it shows, and a
            // picture may show the word itself
            let others: Vec<&&Paint> = near.iter().filter(|m| m.i > k && m.opaque && !m.image && !again.contains(&m.i)
                && m.box_.0 <= x1 && m.box_.2 >= x0 && m.box_.1 <= y1 && m.box_.3 >= y0).collect();
            let n = if invisible { 0 } else { points.iter().filter(|&&p| others.iter().any(|m| m.paints(p, true))).count() };
            cover.insert(ci, (n, points.len()));
            let hidden = !(if !reasons.is_empty() { reasons } else if everywhere { some } else { Ways::default() }).is_empty() && !ocr; // as the drawn things read it
            judged.push(Judged { ci, k, box_: (x0, y0, x1, y1), colour, again, ask: !invisible && !reasons.has(TINY), hidden });
        }
    }
    let shown: IndexMap<usize, Option<bool>> = if !judged.is_empty() { drawn(doc, n, Ask::Shown(judged.clone())) } else { IndexMap::default() };
    let mut out: IndexMap<usize, Ways> = IndexMap::default();
    let mut layer: IndexMap<usize, Ways> = IndexMap::default();
    for (&ci, &(reasons, some, everywhere, ocr)) in &found {
        let mut reasons = reasons;
        if let Some(s) = shown.get(&ci) {
            let Some(s) = s else { continue };
            if reasons.is_empty() {
                reasons = if !some.is_empty() { some } else if *s { SAMECOLOUR } else { COVERED };
            }
        } else if reasons.is_empty() && everywhere {
            reasons = some;
        }
        if ocr {
            layer.insert(ci, reasons);
            continue;
        }
        if !reasons.is_empty() {
            out.insert(ci, reasons);
        }
    }
    // A word is read whole or not at all: where what is drawn over a word covers most of it - most of the points its
    // glyphs are tried in - and hides one of its glyphs entirely, the parts of its other glyphs that show are pieces of
    // a covered word, which no one reads, and a glyph something covers a part of is covered: »2.14« under the white box
    // of a correction, its »1« and »4« covered but for a sliver at their feet, and of »2.« only the left of the »2« and
    // the foot of the full stop left to see beside the blue »2.08« written over them. A glyph nothing covers is seen
    // whole, and stays: the minus before a value whose digits a correction covers. What draws a glyph again over it
    // covers nothing of it, it is the glyph as it shows: a title drawn twice, its outline and its fill, »Isaac
    // Bashevis« on a street sign, and a footer whose year a new one is written over, the same characters drawn again. A
    // glyph set in a square (in_square) is a word of its own: Chinese and Japanese set no space between their words.
    // What covers is a fill drawn over the word - a white box, a sticker: a picture laid over a word may show the word
    // itself, »IL Math Online« in a banner over the text of its link, and what it shows of it is judged glyph by glyph
    let runs: Vec<Vec<usize>> = words(found.keys().copied()).into_iter().flat_map(|run| {
        let mut out: Vec<Vec<usize>> = vec![];
        for ci in run {
            match out.last_mut() {
                Some(w) if !square.contains(&ci) && !square.contains(w.last().unwrap()) => w.push(ci),
                _ => out.push(vec![ci]),
            }
        }
        out
    }).collect();
    for run in runs {
        if run.iter().any(|ci| found[ci].3) {
            continue;
        }
        let (c, t) = run.iter().fold((0, 0), |(c, t), ci| {
            let (a, b) = cover.get(ci).copied().unwrap_or((0, 0));
            (c + a, t + b)
        });
        if t > 0 && 2 * c > t && run.iter().any(|ci| out.get(ci).is_some_and(|w| w.has(COVERED))) {
            for ci in &run {
                if cover.get(ci).is_some_and(|c| c.0 > 0) {
                    out.entry(*ci).or_insert(COVERED);
                }
            }
        }
    }
    // The glyphs as words: runs of glyphs pdfium reads one after the other, nothing between them.
    fn words(cis: impl IntoIterator<Item = usize>) -> Vec<Vec<usize>> {
        let mut cis: Vec<usize> = cis.into_iter().collect();
        cis.sort();
        let mut runs: Vec<Vec<usize>> = vec![];
        for ci in cis {
            match runs.last_mut() {
                Some(r) if *r.last().unwrap() + 1 == ci => r.push(ci),
                _ => runs.push(vec![ci]),
            }
        }
        runs
    }
    let box_ = |run: &[usize]| -> Box4 {
        (py::min_of(run.iter().map(|ci| where_[ci].0)), py::min_of(run.iter().map(|ci| where_[ci].1)),
         py::max_of(run.iter().map(|ci| where_[ci].2)), py::max_of(run.iter().map(|ci| where_[ci].3)))
    };
    // the scans: images that cover all the text drawn before them, and the text they hide only by covering it
    for m in &paint {
        if !(m.image && m.opaque) {
            continue;
        }
        let before: Vec<usize> = glyphs.iter().filter(|(_, k)| *k < m.i).map(|(ci, _)| *ci).collect();
        if before.is_empty() || !before.iter().all(|ci| {
            let q = where_[ci];
            m.paints(((q.0 + q.2) / 2.0, (q.1 + q.3) / 2.0), true)
        }) {
            continue;
        }
        let under: Vec<usize> = before.iter().copied().filter(|ci| out.get(ci).is_some_and(|w| w.has(COVERED) && w.within(COVERED | SAMECOLOUR))).collect();
        if under.is_empty() {
            continue;
        }
        let runs = words(under.iter().copied());
        let boxes: Vec<Box4> = runs.iter().map(|r| box_(r)).collect();
        let scan = m.box_;
        let inked: Vec<bool> = drawn(doc, n, Ask::Ink(scan, boxes.clone()));
        if 2 * inked.iter().filter(|&&x| x).count() > runs.len() {
            for ci in under {
                let w = out.shift_remove(&ci).unwrap();
                layer.insert(ci, w);
            }
        }
    }
    // a line of the OCR layer on the page's own visible text is its reading of that text: the visible words - runs
    // of visible glyphs - cover more than half of its box
    if !layer.is_empty() {
        let mut seen: HashMap<(i64, i64), IndexSet<(u64, u64, u64, u64)>> = HashMap::default();
        let key = |q: Box4| ((q.0 + 0.0).to_bits(), (q.1 + 0.0).to_bits(), (q.2 + 0.0).to_bits(), (q.3 + 0.0).to_bits()); // as a tuple of floats is told apart: 0.0 and -0.0 are one
        let visible = glyphs.iter().filter(|(ci, k)| !out.contains_key(ci) && !layer.contains_key(ci) && !(text[k].mode == 3 || text[k].mode == 7)).map(|(ci, _)| *ci);
        for run in words(visible) {
            let q = box_(&run);
            let (xs, ys) = cells(q);
            for cx in xs {
                for cy in ys.clone() {
                    seen.entry((cx, cy)).or_default().insert(key(q));
                }
            }
        }
        let mut lines: IndexMap<i64, Vec<usize>> = IndexMap::default();
        for &ci in layer.keys() {
            lines.entry(line_of[&ci]).or_default().push(ci);
        }
        for run in lines.values() {
            let q = box_(run);
            let (xs, ys) = cells(q);
            let mut near: IndexSet<(u64, u64, u64, u64)> = IndexSet::default();
            for cx in xs {
                for cy in ys.clone() {
                    if let Some(v) = seen.get(&(cx, cy)) {
                        near.extend(v.iter().copied());
                    }
                }
            }
            let area = (q.2 - q.0) * (q.3 - q.1);
            let covered = py::sum(near.iter().map(|g| {
                let g = (f64::from_bits(g.0), f64::from_bits(g.1), f64::from_bits(g.2), f64::from_bits(g.3));
                py::max(0.0, py::min(q.2, g.2) - py::max(q.0, g.0)) * py::max(0.0, py::min(q.3, g.3) - py::max(q.1, g.1))
            }));
            if area > 0.0 && 2.0 * covered > area {
                for &ci in run {
                    let w = layer.shift_remove(&ci).unwrap();
                    out.insert(ci, w);
                }
            }
        }
    }
    // the OCR layer is hidden as the page hides it, and it is presumed to be the image's text
    for (&ci, &w) in &layer {
        out.insert(ci, w);
    }
    (out, layer.keys().copied().collect())
}
