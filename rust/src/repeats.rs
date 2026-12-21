//! Lines that repeat from page to page. Before a document's pages are read, a light pass takes each page's characters
//! as pdfium gives them - their text, boxes and sizes, without the reading's work on glyphs - and joins them into
//! pieces of lines (pieces). The pieces that stand on other pages too, in the same words at the same height in about
//! the same size, are a page's repeats (repeats). Each page is then read with its repeats (Page.repeats), and the words
//! that stand in one are marked (RawWord.repeats, mark).
//!
//! A repeat is information for the reading. This module decides nothing about what a repeated line is: a running
//! head, a footer, a page number, a table's head row on each page of a long table, the labels of a form.
//!
//! Measured on one core: the light pass takes 4.8 s of the 92.7 s a full reading takes on a report of 666 pages, and
//! 1.7 s of 58.6 s on one of 673 pages.
use crate::apart::Wire;
use crate::pdfium::{Document, Page, R};
use crate::unicode;
use std::rc::Rc;

/// A box on the page's grid (page::box_on_grid): x0, y0, x1, y1 from 0 to 1000, (0, 0) in the top left corner of the
/// page as it is shown.
pub type GridBox = (i64, i64, i64, i64);

/// A document has repeats only where it has this many pages at least.
pub const PAGES: usize = 2;
/// A piece repeats where it stands on this many other pages at least, as a running head must (heads::margins) - or on
/// the one other page of a document of two pages: »16. marts 2022 | Side 2 af 2« at the head of both pages of a
/// two-page memo.
const OTHERS: usize = 2;
/// Two characters on a line are in two pieces where the air between them is wider than this many times the size they
/// are set in: the parts of a running head at the two ends of its line, a page's number beside a title.
const AIR: f64 = 1.0;
/// A character begins a new line where its baseline is further than this many times its size from the baseline of
/// the character before it.
const LINE: f64 = 0.5;
/// A piece is compared with other pages' pieces only where its text has this many letters and digits at least, as a
/// running head's has (heads::margins), or where it is a number, a page's number, alone on its line or beside pieces
/// with words that repeat (repeats).
const LETTERS: usize = 3;

/// A run of a page's characters on one line, set apart from the rest of the line by air (AIR): its text as pdfium
/// gives it, its box on the grid, the size its last character is drawn in, and its line, counted from 0 on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: String,
    pub box_: GridBox,
    pub size: f32,
    pub line: u32,
}

impl Wire for Piece {
    fn put(&self, out: &mut Vec<u8>) {
        (self.text.clone(), self.box_, self.size, self.line).put(out)
    }
    fn get(input: &mut &[u8]) -> Self {
        let (text, box_, size, line) = <(String, GridBox, f32, u32)>::get(input);
        Piece { text, box_, size, line }
    }
}

/// A piece of a page that stands on other pages too (repeats): its box on the page's grid, its text as pieces are
/// compared (key), its size, the other pages it stands on, counted from 0, in order, and whether it counts the pages:
/// a number of it goes up from page to page as the pages do, »Side 3 af 3« on the third page and »Side 2 af 3« on the
/// second.
#[derive(Clone, Debug, PartialEq)]
pub struct Repeat {
    pub box_: GridBox,
    pub key: String,
    pub size: f32,
    pub pages: Vec<u32>,
    pub counts: bool,
}

impl Wire for Repeat {
    fn put(&self, out: &mut Vec<u8>) {
        (self.box_, self.key.clone(), self.size, self.pages.clone()).put(out);
        self.counts.put(out)
    }
    fn get(input: &mut &[u8]) -> Self {
        let (box_, key, size, pages) = <(GridBox, String, f32, Vec<u32>)>::get(input);
        Repeat { box_, key, size, pages, counts: bool::get(input) }
    }
}

/// A text as pieces are compared: its letters in lower case, each run of digits as »#«, a space where anything else
/// stands between them - so a page's number does not set its pages apart (»Side 2 af 6« and »Side 3 af 6« are both
/// »side # af #«). A text that is only numbers, of digits or of the small roman numerals, is »#« (»- 12 -«, »iv«).
pub fn key(text: &str) -> String {
    let mut out = String::new();
    let mut apart = false;
    for c in text.chars() {
        if !unicode::isalnum(c) {
            apart = true;
            continue;
        }
        if apart && !out.is_empty() {
            out.push(' ');
        }
        apart = false;
        if unicode::isdigit(c) {
            if !out.ends_with('#') {
                out.push('#');
            }
        } else {
            out.extend(c.to_lowercase());
        }
    }
    if !out.is_empty() && out.split(' ').all(|w| w == "#" || w.chars().all(|c| "ivx".contains(c))) {
        return "#".to_string();
    }
    out
}

/// The pieces of page n (from 0) of doc (Piece): its characters in pdfium's order, a new line where pdfium breaks the
/// line or where the baseline moves by more than LINE times the size; and a line's characters taken from the left, a
/// new piece where the air between a character and those left of it is wider than AIR times their size - the same
/// for a line written from the right, whose characters pdfium may give in either order. A piece's text has its
/// characters in pdfium's order, a space where pdfium has one between them; characters without a box are left out.
pub fn pieces(doc: &Document, n: usize) -> Vec<Piece> {
    let Ok(page) = doc.page(n) else { return vec![] };
    pieces_of(&page)
}

/// pieces, of a page loaded.
pub fn pieces_of(page: &Page) -> Vec<Piece> {
    let Ok(tp) = page.textpage() else { return vec![] };
    let grid = crate::page::box_on_grid(page, 0.0, false, false);
    // a character with a box: itself, its box (l, b, r, t), its size, and whether a space comes before it
    struct Ch {
        c: char,
        k: (f64, f64, f64, f64),
        size: f64,
        spaced: bool,
    }
    let mut out: Vec<Piece> = vec![];
    let mut lines: u32 = 0;
    let mut ended = |line: &mut Vec<Ch>, out: &mut Vec<Piece>| {
        if line.is_empty() {
            return;
        }
        let mut by_x: Vec<usize> = (0..line.len()).collect();
        by_x.sort_by(|&a, &b| line[a].k.0.total_cmp(&line[b].k.0));
        let mut groups: Vec<Vec<usize>> = vec![];
        let (mut right, mut size) = (f64::NEG_INFINITY, 0.0f64);
        for &i in &by_x {
            let ch = &line[i];
            match groups.last_mut() {
                Some(g) if ch.k.0 - right <= AIR * ch.size.max(size) => g.push(i),
                _ => groups.push(vec![i]),
            }
            right = right.max(ch.k.2);
            size = ch.size;
        }
        for mut g in groups {
            g.sort_unstable();
            let mut text = String::new();
            let mut k = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for (j, &i) in g.iter().enumerate() {
                let ch = &line[i];
                if j > 0 && ch.spaced {
                    text.push(' ');
                }
                text.push(ch.c);
                k = (k.0.min(ch.k.0), k.1.min(ch.k.1), k.2.max(ch.k.2), k.3.max(ch.k.3));
            }
            let size = line[*g.last().unwrap()].size;
            out.push(Piece { text, box_: grid(k.0, k.1, k.2, k.3), size: size as f32, line: lines });
        }
        lines += 1;
        line.clear();
    };
    let mut line: Vec<Ch> = vec![];
    let mut spaced = false;
    // the baseline and the size of the last character with a box
    let mut last: Option<(f64, f64)> = None;
    for i in 0..tp.count_chars() {
        let c = char::from_u32(unsafe { R::FPDFText_GetUnicode(tp.raw, i as i32) }).unwrap_or('\u{FFFD}');
        if c == '\r' || c == '\n' {
            ended(&mut line, &mut out);
            (last, spaced) = (None, false);
            continue;
        }
        let k = tp.charbox(i).ok().filter(|k| k.2 > k.0 || k.3 > k.1);
        let (Some(k), false) = (k, c.is_whitespace()) else {
            spaced = true;
            continue;
        };
        let size = drawn_size(&tp, i);
        let (mut ox, mut oy) = (0.0, 0.0);
        unsafe { R::FPDFText_GetCharOrigin(tp.raw, i as i32, &mut ox, &mut oy) };
        if let Some((base, s)) = last {
            if (oy - base).abs() > LINE * size.max(s) {
                ended(&mut line, &mut out);
                spaced = false;
            }
        }
        line.push(Ch { c, k, size, spaced });
        (last, spaced) = (Some((oy, size)), false);
    }
    ended(&mut line, &mut out);
    out
}

/// The size character i of tp is drawn in: its font size times its matrix, measured across the baseline, as the
/// reading measures a glyph's size (glyphs::glyphs_read) - many files set their text at size 1 and draw it larger.
fn drawn_size(tp: &crate::pdfium::TextPage, i: usize) -> f64 {
    let mut mx = R::FS_MATRIX::default();
    let s = tp.font_size(i);
    if !tp.matrix(i, &mut mx) {
        return s;
    }
    let (a, b, c, d) = (mx.a as f64, mx.b as f64, mx.c as f64, mx.d as f64);
    let across = a.hypot(b);
    if across > 0.0 { s * (a * d - b * c).abs() / across } else { s }
}

/// A piece's text has LETTERS letters and digits at least (key), other than its numbers.
fn worded(k: &str) -> bool {
    k.chars().filter(|c| *c != ' ' && *c != '#').count() >= LETTERS
}

/// The repeats of each page, given each page's pieces (pieces): the pieces that stand on OTHERS other pages at least
/// (the one other page of a document of two) in the same words (key) at the same height (heads::SAME_HEIGHT, the top of
/// their boxes on the grid), in about the same size (heads::SAME_SIZE), in the order the page has them. A piece is
/// compared where its text has words (worded); a number (»#«) is compared where nothing stands on its line but signs
/// and pieces with words that repeat, as a page's number stands beside its running head (»284« before »Accountancy«) -
/// not beside other numbers, as a table's amounts stand in their row.
pub fn repeats(pages: &[Vec<Piece>]) -> Vec<Vec<Repeat>> {
    if pages.len() < PAGES {
        return vec![vec![]; pages.len()];
    }
    let keys: Vec<Vec<String>> = pages.iter().map(|ps| ps.iter().map(|p| key(&p.text)).collect()).collect();
    let mut out = found(pages, &|p, i| worded(&keys[p][i]).then(|| keys[p][i].clone()), vec![vec![]; pages.len()]);
    let numbers = |p: usize, i: usize| -> Option<String> {
        let line = pages[p][i].line;
        let beside_repeats = pages[p].iter().enumerate().filter(|(j, q)| *j != i && q.line == line)
            .all(|(j, _)| keys[p][j].is_empty() || worded(&keys[p][j]) && out[p].iter().any(|r| r.0 == j));
        (keys[p][i] == "#" && beside_repeats).then(|| keys[p][i].clone())
    };
    let numbered = found(pages, &numbers, vec![vec![]; pages.len()]);
    for (p, rs) in numbered.into_iter().enumerate() {
        out[p].extend(rs);
    }
    out.into_iter().map(|mut rs| {
        rs.sort_by_key(|r| r.0);
        rs.into_iter().map(|r| r.1).collect()
    }).collect()
}

/// The runs of digits in a text, in order (key writes each as »#«).
fn numbers(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut run = String::new();
    for c in text.chars().chain([' ']) {
        if unicode::isdigit(c) {
            run.push(c);
        } else if !run.is_empty() {
            out.push(std::mem::take(&mut run));
        }
    }
    out
}

/// Two pieces' numbers (numbers), on pages p and q, say the same: each number is the same on both pages, or goes up
/// from page to page as the pages do - a page's number in its running head, »Side 2 af 6« on the second page and »Side
/// 3 af 6« on the third. The numbers of charts or tables at the same place on several pages do not: »Chart 4« on one
/// page and »Chart 5« two pages on.
fn same_numbers(a: &[String], p: usize, b: &[String], q: usize) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| {
        x == y || x.parse::<i64>().ok().zip(y.parse::<i64>().ok()).is_some_and(|(x, y)| x - y == p as i64 - q as i64)
    })
}

/// The pieces of the pages that repeat (repeats), each with its place among its page's pieces, of those that compared
/// gives a key, added to out. A number alone (»#«) of one number is a page's number on any page; the numbers in a text,
/// and in a number alone of more numbers, say the same where same_numbers holds.
fn found(pages: &[Vec<Piece>], compared: &dyn Fn(usize, usize) -> Option<String>, mut out: Vec<Vec<(usize, Repeat)>>) -> Vec<Vec<(usize, Repeat)>> {
    // for each key: the page, the piece's place among the page's pieces, its top, its size, its numbers
    let mut by_key: crate::maps::IndexMap<String, Vec<(usize, usize, i64, f32, Vec<String>)>> = Default::default();
    for (p, ps) in pages.iter().enumerate() {
        for (i, piece) in ps.iter().enumerate() {
            if let Some(k) = compared(p, i) {
                // a number alone says nothing by its number where it has one, as a page's number does on any page;
                // where it has more, they say the same (same_numbers) from page to page, as »3 / 12« on the third page
                // and »4 / 12« on the fourth do. A value of a row is not the page's: »16,9 %« beside
                // »Udskrivningsprocent« at the same height on each page of a budget overview, »20,8 %« two pages on
                let ns = numbers(&piece.text);
                let ns = if k == "#" && ns.len() < 2 { vec![] } else { ns };
                by_key.entry(k).or_default().push((p, i, piece.box_.1, piece.size, ns));
            }
        }
    }
    let like = |a: f32, b: f32| (a.min(b) as f64) >= crate::heads::SAME_SIZE * a.max(b) as f64;
    for (k, mut es) in by_key {
        es.sort_by_key(|e| (e.2, e.0, e.1));
        for e in &es {
            let lo = es.partition_point(|f| f.2 < e.2 - crate::heads::SAME_HEIGHT);
            let hi = es.partition_point(|f| f.2 <= e.2 + crate::heads::SAME_HEIGHT);
            let mut others: Vec<u32> = es[lo..hi].iter().filter(|f| f.0 != e.0 && like(f.3, e.3) && same_numbers(&e.4, e.0, &f.4, f.0))
                .map(|f| f.0 as u32).collect();
            others.sort_unstable();
            others.dedup();
            if others.len() >= OTHERS.min(pages.len() - 1) {
                let piece = &pages[e.0][e.1];
                // it counts the pages where its numbers go up as the pages do on every other page it stands on at its
                // height, and are not the same on one of them at least. The numbers of tables, one on each page, go up
                // as the pages do for a stretch of pages, but not on all of them: »Table 2.« on two pages, then »Table
                // 3.«, »Table 4.«
                let mine = numbers(&piece.text);
                let theirs: Vec<Vec<String>> = es[lo..hi].iter().filter(|f| f.0 != e.0 && like(f.3, e.3)).map(|f| numbers(&pages[f.0][f.1].text)).collect();
                let at: Vec<usize> = es[lo..hi].iter().filter(|f| f.0 != e.0 && like(f.3, e.3)).map(|f| f.0).collect();
                // A number alone (»#«) does not tell: it can be the page's number, or one of a table's that is
                // swallowed by the table when it stands at its edge
                let counts = k != "#" && theirs.iter().any(|t| *t != mine) && theirs.iter().zip(&at).all(|(t, &q)| same_numbers(&mine, e.0, t, q));
                out[e.0].push((e.1, Repeat { box_: piece.box_, key: k.clone(), size: piece.size, pages: others, counts }));
            }
        }
    }
    out
}

/// The repeats of each page of doc, read here page by page (pieces, repeats): for a reading that has no other process
/// to read the pieces in (print::Reader::read, the stage binary).
pub fn of_document(doc: &Document) -> Vec<Vec<Repeat>> {
    let n = doc.len();
    if n < PAGES {
        return vec![vec![]; n];
    }
    repeats(&(0..n).map(|p| pieces(doc, p)).collect::<Vec<_>>())
}

/// Marks the words of a page that stand in one of its repeats (Page.repeats), each with its repeat (RawWord.repeats):
/// the middle of the word's glyphs' box on the grid in the repeat's box, and its text (key) in the repeat's text. The
/// words are in the page's reading direction, and mirrored where the page is read from the right, as page_words gives
/// them.
pub fn mark(words: &[crate::layout::Wd], page: &Page, direction: f64, mirror: bool) {
    if page.repeats.is_empty() {
        return;
    }
    let grid = crate::page::box_on_grid(page, direction, mirror, false);
    let repeats: Vec<Rc<Repeat>> = page.repeats.iter().cloned().map(Rc::new).collect();
    let keys: Vec<String> = repeats.iter().map(|r| r.key.replace(' ', "")).collect();
    for w in words {
        let (k, text, letters) = {
            let w = w.r();
            let letters: String = w.text.chars().filter(|c| unicode::isalnum(*c)).flat_map(|c| c.to_lowercase()).collect();
            (crate::images::glyphs(&w), key(&w.text).replace(' ', ""), letters)
        };
        // a word of signs alone, which has no text as pieces are compared (key), is the repeat's where it stands in the
        // repeat's box: it is one of the piece's characters, which the piece is compared without - »/« in »Side 2 / 12«
        // at the foot of each page of a document, which then was not a line that repeats. A word made only of the
        // letters of small roman numerals has the key of a number (»#«), and the piece's key has the word itself: such
        // a word is the repeat's where it stands in the repeat's box and the repeat's text has it as a word. »i« in
        // »Oversigt over meddelelser i systemet« kept the running head from repeating, and »I« in »Financial
        // Statements - I | 283« kept it in the table under it
        let b = grid(k.0, k.1, k.2, k.3);
        let (x, y) = ((b.0 + b.2) / 2, (b.1 + b.3) / 2);
        let found = repeats.iter().zip(&keys).find(|(r, rk)| r.box_.0 <= x && x <= r.box_.2 && r.box_.1 <= y && y <= r.box_.3
            && (text.is_empty() || rk.contains(&text) || text == "#" && !letters.is_empty() && r.key.split(' ').any(|k| k == letters)));
        if let (Some((r, _)), Some(raw)) = (found, w.r().raw.clone()) {
            raw.w().repeats = Some(r.clone());
        }
    }
}
