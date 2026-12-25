//! The reading frame: the glyphs turned into the page's reading direction (reading_direction), its lines down
//! the page (down_the_page), its lines written from the right read in the order they are read (read_in_mirror), and
//! the accents a file draws as glyphs of their own set on their letters (marks_on_letters) - reading_frame, the step
//! of words_in_stream after the glyphs' shapes are read.
use crate::geometry::{angle, angle_int, in_slice, overlaps, rotate, rotate1, rotate_box, Box4, Slot, EDGE_NOISE, SLICE_REACH};
use crate::glyphs::NOISE;
use crate::hidden::WIDE;
use crate::pdfium::TextPage;
use crate::py;
use crate::records::{identical, next_id, one_of, place_in, truthy, yes, Glyph, Rec, G};
use crate::stream::space;
use crate::unicode;
use crate::maps::IndexMap;
use crate::maps::{HashMap, HashSet};

/// `c[:1] or " "`: a glyph's first character, or a space for one without.
fn first(c: &str) -> char {
    c.chars().next().unwrap_or(' ')
}

/// The direction the page is read in: the paper is turned a quarter turn at a time, so it is 0, 90, 180 or -90
/// degrees - the one in which most words stand after the word before along a line: a word that comes after a space or a
/// line break in stream, at the same angle as the glyph before, and that in that angle's frame stands further along on
/// the same line (the baseline at most SLICE_REACH glyph heights from the previous one's). A word counts in the
/// direction its angle is nearest: a subtitle set at 0.25 degrees is read horizontally like the title above it. On a
/// tie it is horizontal. A landscape page (/Rotate 90) has the words at 90 degrees in the file and horizontal on
/// screen, a slide laid down on a portrait page has them at 90 degrees in both places (KL plancher): both are read in
/// the text's own direction. Labels in a figure, each rotated on its own, do not stand after each other along a line
/// (but each stands on its own line). A glyph set in a square (wide) is a word of its own here: Chinese and Japanese
/// have no spaces between their words, and a page in columns down it is read down them where more of its squares stand
/// one after the other down a column than along a line, but a page of lines with an article in columns is read along
/// its lines. A word written from the right stands after the word before it on either side: the letters of both are of
/// scripts written from the right (bidirectional class R or AL), and stream gives their words in either order. A page
/// of Arabic turned a quarter turn, a table set on its side, was read across its lines, each word a part of its own.
///
/// The direction is a whole number where words count (an int there, and 0.0 where none do): the value is
/// the same as a float, which is what it is here.
pub fn reading_direction(chars: &[G]) -> f64 {
    let mut n: IndexMap<i64, i64> = IndexMap::default();
    for (a, _) in line_votes(chars) {
        *n.entry(angle_int(90 * py::round(a / 90.0))).or_insert(0) += 1;
    }
    py::max_by_key(n.keys(), |a| (n[*a], **a == 0)).map(|a| *a as f64).unwrap_or(0.0)
}

/// The words that stand after the word before along a line, as reading_direction counts them: each with its angle and
/// how far along the line it stands from the word before (origin to origin, in that angle's frame).
pub fn line_votes(chars: &[G]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    let mut p: Option<G> = None;
    let mut broken = false;
    for g in chars {
        let ch = g.r();
        if yes(ch.bind) {
            continue;
        }
        if ch.l.is_none() || space(&ch) {
            broken = true;
            continue;
        }
        if ch.is_hidden() {
            continue;
        }
        if let Some(pg) = &p {
            let pp = pg.r();
            if (broken || wide(pp.ch()) && wide(ch.ch())) && pp.a == ch.a {
                let a = ch.a();
                let v = rotate(&[(pp.ox.unwrap(), pp.oy.unwrap()), (ch.ox.unwrap(), ch.oy.unwrap())], a);
                let ((px, py_), (qx, qy)) = (v[0], v[1]);
                let (hp, hq) = (rotate_box(pp.bx(), a), rotate_box(ch.bx(), a));
                // written from the right
                let back = [&*pp, &*ch].iter().all(|c| RTL.contains(&unicode::bidirectional(first(c.ch()))));
                if (qx > px || back && qx < px) && (qy - py_).abs() <= SLICE_REACH * py::max(hp.3 - hp.1, hq.3 - hq.1) {
                    out.push((a, (qx - px).abs()));
                }
            }
        }
        drop(ch);
        p = Some(g.clone());
        broken = false;
    }
    out
}

/// The angle the page stands turned at against the quarter turns it can be read in (reading_direction): a page scanned
/// askew, its text layer laid on the scan as the scan stands, a page laid turned on another. It is the angle along
/// which the most of the length of the page's lines runs: each word that stands after the word before along a line
/// counts by how far along it stands (line_votes), so a line counts by its length and a label of one word not at all -
/// the labels slanted under a chart's axis are short against the page's text, and the subtitle set at 0.25 degrees is
/// shorter than the title over it. Its angle is counted against the nearest quarter turn: the angles are of one page
/// however its text is turned on it. Angles that follow each other within the matrix's rounding (NOISE) are one angle:
/// an OCR program gives each word the angle it measured, -91.0 to -91.16 degrees on one page, and that angle is the
/// middle one by length. Where the angle that wins holds a quarter turn, or ties with one, the page stands straight:
/// 0.0. Only the text counts, not the drawn rules: a rule says nothing of where the text runs - a hatching at 45
/// degrees over a cross-section is long - and the page's rules turn with the text it was set with.
pub fn page_skew(chars: &[G]) -> f64 {
    let mut v: Vec<(f64, f64)> = line_votes(chars).into_iter().map(|(a, len)| (a - (90 * py::round(a / 90.0)) as f64, len)).collect();
    v.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut runs: Vec<Vec<(f64, f64)>> = vec![];
    for x in v {
        match runs.last_mut() {
            Some(r) if py::tan(py::radians(x.0 - r.last().unwrap().0)).abs() <= NOISE => r.push(x),
            _ => runs.push(vec![x]),
        }
    }
    let length = |r: &[(f64, f64)]| r.iter().map(|x| x.1).sum::<f64>();
    let straight = |r: &[(f64, f64)]| r.iter().any(|x| x.0 == 0.0);
    let Some(best) = runs.iter().max_by(|p, q| {
        (length(p), straight(p)).partial_cmp(&(length(q), straight(q))).unwrap_or(std::cmp::Ordering::Equal)
    }) else {
        return 0.0;
    };
    if straight(best) {
        return 0.0;
    }
    let half = length(best) / 2.0;
    let mut sum = 0.0;
    for x in best {
        sum += x.1;
        if sum >= half {
            return x.0;
        }
    }
    0.0
}

/// The character is set in a square of its own, upright also in a line that runs down the page: a character of East
/// Asian width W or F (UAX #11) - a Chinese character, kana, hangul, their punctuation, the fullwidth forms.
pub fn wide(c: &str) -> bool {
    matches!(unicode::east_asian_width(first(c)), "W" | "F")
}

/// the names of the scripts written without a space between their words, each glyph in a square: Chinese and Japanese
pub const SPACELESS: [&str; 6] = ["CJK", "HIRAGANA", "KATAKANA", "KATAKANA-HIRAGANA", "IDEOGRAPHIC", "BOPOMOFO"];

/// The script of a character: the first word of its name, after the width its form is set in (»HALFWIDTH KATAKANA
/// LETTER A«, »FULLWIDTH LATIN CAPITAL LETTER A«).
pub fn script(c: &str) -> String {
    let name = unicode::name_or(first(c), "?");
    let n: Vec<&str> = name.split_whitespace().collect();
    if (n[0] == "HALFWIDTH" || n[0] == "FULLWIDTH") && n.len() > 1 { n[1].to_string() } else { n[0].to_string() }
}

/// The character is set in a square as Chinese and Japanese are, square after square without a space: a glyph in a
/// square (wide), or in half of one - the halfwidth forms, »｢« of »、｢心の健康づくり計画｣« - but not of Korean, which sets a
/// space between its words.
pub fn in_square(c: &str) -> bool {
    (wide(c) || unicode::east_asian_width(first(c)) == "H") && script(c) != "HANGUL"
}

// set_in_square and spaceless judge words, and stand with them (layout.rs).

/// Lines that run down the page with their glyphs upright in them: Chinese and Japanese set in columns, each glyph in a
/// square under the one before, the next column to the left. pdfium gives each glyph its own angle, and an upright
/// glyph has the angle of the page, so a column of 37 glyphs read along that angle was 37 lines of one glyph each, and
/// the columns beside it the cells of a table read across them.
///
/// A line runs a quarter turn clockwise from its glyphs' angle - down the page, for upright glyphs - where stream
/// writes one glyph after the other one under the other: the second stands after the first along that line, in its
/// slice across it (their squares overlap there by more than half the narrower), at most a square of air after it (the
/// square: the glyph's extent across the line); both are set in squares (wide) and in one size. A character of another
/// script is never set upright under the one before, so a column of single digits, one to a row, and a formula's pieces
/// stacked over each other stay as they are, and a reading set small over its word (ruby) is no line with it. In such a
/// line, text that is turned a quarter turn clockwise runs along it - a code in Latin, »2026－TA005－1« - and a glyph set
/// upright in a square, that stream writes under a glyph of turned text in its slice, is in that text's line: the
/// brackets ︽ ︾ in the lines of Mongolian. And a few glyphs set side by side, upright, in one square of the line
/// (tate-chu-yoko) are in it: the digits of »18年間« stand beside each other in the column. Where stream writes them
/// right before or after a glyph of the line, their ink no wider than its square and in its slice, they are turned into
/// the line within the room their ink takes: read along it, »18« was »1« over »8«.
///
/// Each glyph of such a line gets the line's angle, and the line is read as text turned so is: in the page's frame
/// where most of the page's text runs down it (reading_direction), else in its own (turned_blocks); the glyph's own
/// angle stays as »upright«. A line is one line: its glyphs stand on one baseline across it, the one most of them
/// have - a file that sets each glyph on its own puts the edge of one column at 242.3800049 and 242.3800201 pt, and the
/// words were cut at the rounding and written with a space - and a line break or a space that pdfium makes between two
/// of its glyphs is none: pdfium breaks a line where the next glyph is not beside the one before, and a file that sets
/// each glyph on its own got one after each; it puts a space where the air beside a glyph is wide, and the brackets of
/// »第十七」（原話は«, each drawn at the end of its square, stood as two words over each other, »第十七（ 」原話は«.
///
/// A glyph in a square that stands alone - no glyph that stream writes before or after it stands after or before it
/// along a line, its own or one down the page - is its own line, and it reads the same both ways: where the page
/// is read down its columns it is read with them (alone_down).
pub fn down_the_page(chars: Vec<G>) -> Vec<G> {
    let glyphs: Vec<G> = chars.iter().filter(|g| {
        let ch = g.r();
        ch.l.is_some() && !space(&ch) && !yes(ch.bind)
    }).cloned().collect();
    let n = glyphs.len();
    // the glyphs near a point: in its cell of a grid as coarse as the page's largest glyph, or a cell beside it
    let cell = {
        let c = if glyphs.is_empty() { 0.0 } else { py::max_of(glyphs.iter().map(|g| g.r().size.unwrap())) };
        if c != 0.0 { c } else { 1.0 }
    };
    let mut d = Down { glyphs, line: HashMap::default(), linked: HashMap::default(), grid: HashMap::default(), cell };
    for ch in d.glyphs.clone() {
        let k = d.key(ch.r().lk());
        d.grid.entry(k).or_default().push(ch);
    }
    // a glyph joins a line where the glyph beside it in stream has joined it: »月« between the turned digits of »7月24日«
    // joins once »24« has
    let mut grown = true;
    while grown {
        grown = false;
        for k in 0..n.saturating_sub(1) {
            if !d.linked.contains_key(&k) && d.link(k) {
                grown = true;
            }
        }
        if !d.line.is_empty() {
            for k in 0..n {
                if d.sets_in(k) {
                    grown = true;
                }
            }
        }
        let mut k = 0;
        while k < n {
            if d.line.contains_key(&d.glyphs[k].id()) {
                k += 1;
                continue;
            }
            let (j, turned_in) = d.piece_at(k);
            k = j;
            grown = grown || turned_in;
        }
    }
    // one line, one baseline, and no breaks inside it
    let glyphs = &d.glyphs;
    let at: HashMap<u64, usize> = chars.iter().enumerate().map(|(i, ch)| (ch.id(), i)).collect();
    let mut drop_: HashSet<usize> = HashSet::default();
    let mut m = 0;
    while m < n {
        let mut run = vec![m];
        while let Some(&next) = d.linked.get(run.last().unwrap()) {
            run.push(next);
        }
        if run.len() > 1 {
            let g = d.line[&glyphs[m].id()];
            // a piece turned in stands on the line's
            let mut own: Vec<usize> = run.iter().copied().filter(|&i| !yes(glyphs[i].r().turned_in)).collect();
            if own.is_empty() {
                own = run.clone();
            }
            let base = py::median(own.iter().map(|&i| {
                let c = glyphs[i].r();
                rotate1(c.ox.unwrap(), c.oy.unwrap(), g).1
            }));
            for &i in &run {
                let mut c = glyphs[i].w();
                let (x, _) = rotate1(c.ox.unwrap(), c.oy.unwrap(), g);
                let (ox, oy) = rotate1(x, base, -g);
                c.ox = Some(ox);
                c.oy = Some(oy);
            }
            for (i, i2) in run.iter().zip(&run[1..]) {
                for j in at[&glyphs[*i].id()] + 1..at[&glyphs[*i2].id()] {
                    let c = chars[j].r();
                    if space(&c) && yes(c.r#gen) {
                        drop_.insert(j);
                    }
                }
            }
        }
        m = run.last().unwrap() + 1;
    }
    let mut alone: HashSet<u64> = HashSet::default();
    for (k, x) in glyphs.iter().enumerate() {
        if d.line.contains_key(&x.id()) || !square(x) {
            continue;
        }
        let (xa, xk) = (x.r().a(), x.r().lk());
        let written: Vec<&G> = [k as i64 - 1, k as i64 + 1].iter().filter(|&&j| 0 <= j && (j as usize) < n)
            .map(|&j| &glyphs[j as usize]).collect();
        if written.iter().any(|o| {
            let (oa, ok) = (o.r().a(), o.r().lk());
            angle(oa - xa) == 0.0 && (after(ok, xk, xa) || after(xk, ok, xa))
        }) {
            continue;
        }
        // nor where a glyph stands beside it, wherever stream writes that one, with less air between them than half a
        // square: a bracket in a line that stream writes in pieces out of their order, the dash after the page's number
        // »－ 88 －«. The next column stands further off
        if !d.near(xk).iter().any(|o| {
            let (oa, ok) = (o.r().a(), o.r().lk());
            !identical(Some(o), Some(x)) && angle(oa - xa) == 0.0 && (close(ok, xk, xa) || close(xk, ok, xa))
        }) {
            alone.insert(x.id());
        }
    }
    for x in glyphs {
        let id = x.id();
        let mut ch = x.w();
        if let Some(&v) = d.line.get(&id) {
            ch.upright = ch.a;
            ch.a = Some(v);
        } else if alone.contains(&id) {
            ch.alone = Some(true);
        }
    }
    chars.into_iter().enumerate().filter(|(i, _)| !drop_.contains(i)).map(|(_, ch)| ch).collect()
}

/// down_the_page's state: the glyphs it reads, each glyph's line angle (line, by its id), each glyph linked to the
/// next in its line (linked: their indices), and the grid of the glyphs near a point.
struct Down {
    glyphs: Vec<G>,
    line: HashMap<u64, f64>,
    linked: HashMap<usize, usize>,
    grid: HashMap<(i64, i64), Vec<G>>,
    cell: f64,
}

/// `square(ch)`: the glyph is set in a square (wide).
fn square(ch: &G) -> bool {
    wide(ch.r().ch())
}

/// `Glyph(lk=ink)`: a glyph that stands for an ink box being measured - a record, which takes an id as any
/// does; its loose box is all it has.
fn ink_glyph(ink: Box4) -> Box4 {
    next_id();
    ink
}

/// q stands after p along a line at g degrees, in its slice, at most a square of air after it (by their loose boxes).
fn after(p: Box4, q: Box4, g: f64) -> bool {
    let (pb, qb) = (rotate_box(p, g), rotate_box(q, g));
    let em = py::min(pb.3 - pb.1, qb.3 - qb.1);
    em > 0.0 && py::min(pb.3, qb.3) - py::max(pb.1, qb.1) > em / 2.0 && pb.2 - em / 2.0 <= qb.0 && qb.0 <= pb.2 + em
}

/// q stands right after p along a line at g degrees, in its slice, advance to advance.
fn touching(p: Box4, q: Box4, g: f64, air: f64) -> bool {
    let (pb, qb) = (rotate_box(p, g), rotate_box(q, g));
    let em = py::min(pb.3 - pb.1, qb.3 - qb.1);
    em > 0.0 && py::min(pb.3, qb.3) - py::max(pb.1, qb.1) > em / 2.0 && pb.2 - em / 2.0 <= qb.0 && qb.0 <= pb.2 + air * em
}

/// q stands after p along a line at g degrees, in its slice, with less air than half a square.
fn close(p: Box4, q: Box4, g: f64) -> bool {
    touching(p, q, g, 0.5)
}

/// `(min(l), min(b), max(r), max(t))` of glyphs: the box their ink takes.
fn ink_of(cs: &[G]) -> Box4 {
    (py::min_of(cs.iter().map(|c| c.r().l.unwrap())), py::min_of(cs.iter().map(|c| c.r().b.unwrap())),
     py::max_of(cs.iter().map(|c| c.r().r.unwrap())), py::max_of(cs.iter().map(|c| c.r().t.unwrap())))
}

/// `sorted((a, b))` of two floats.
fn sorted2(a: f64, b: f64) -> (f64, f64) {
    if b < a { (b, a) } else { (a, b) }
}

impl Down {
    fn key(&self, k: Box4) -> (i64, i64) {
        (py::floordiv((k.0 + k.2) / 2.0, self.cell) as i64, py::floordiv((k.1 + k.3) / 2.0, self.cell) as i64)
    }

    fn near(&self, k: Box4) -> Vec<G> {
        let (i, j) = self.key(k);
        let mut out = vec![];
        for di in [-1, 0, 1] {
            for dj in [-1, 0, 1] {
                if let Some(v) = self.grid.get(&(i + di, j + dj)) {
                    out.extend(v.iter().cloned());
                }
            }
        }
        out
    }

    /// The glyph can stand in a line at g degrees: it is in it, turned so, or upright in a square in a line down.
    fn runs(&self, x: &G, g: f64) -> bool {
        let xa = x.r().a();
        self.line.get(&x.id()) == Some(&g) || angle(xa - g) == 0.0 || angle(xa - 90.0 - g) == 0.0 && square(x)
    }

    /// Stream writes a glyph right before or after glyph k, beside it along its own angle: it is in a line that runs
    /// so. The last glyph of a short line of Chinese and the first of the next, indented to stand under it, are no line
    /// down the page: »作用。« and »全会提出«.
    fn along(&self, k: usize) -> bool {
        let x = &self.glyphs[k];
        let (xa, xk) = (x.r().a(), x.r().lk());
        [k as i64 - 1, k as i64 + 1].iter().any(|&j| {
            if !(0 <= j && (j as usize) < self.glyphs.len()) {
                return false;
            }
            let o = self.glyphs[j as usize].r();
            angle(o.a() - xa) == 0.0 && if (j as usize) < k { after(o.lk(), xk, xa) } else { after(xk, o.lk(), xa) }
        })
    }

    /// The glyph k and the next, one after the other in a line - one that either is in already, or one down the
    /// page that two upright squares in one size begin, or turned text with an upright square in it. A glyph that is
    /// set upright into the line is in no line along its own angle (along).
    fn link(&mut self, k: usize) -> bool {
        let (p, q) = (self.glyphs[k].clone(), self.glyphs[k + 1].clone());
        let (pa, qa) = (p.r().a(), q.r().a());
        let mut g = self.line.get(&p.id()).or(self.line.get(&q.id())).copied();
        if g.is_none() {
            if angle(pa - qa) == 0.0 {
                g = if square(&p) && square(&q) && p.r().size == q.r().size { Some(pa - 90.0) } else { None };
            } else if angle(pa - 90.0 - qa) == 0.0 {
                g = Some(qa);
            } else if angle(qa - 90.0 - pa) == 0.0 {
                g = Some(pa);
            }
        }
        let Some(g) = g else { return false };
        if !(self.runs(&p, g) && self.runs(&q, g) && self.line.get(&p.id()).copied().unwrap_or(g) == g
            && self.line.get(&q.id()).copied().unwrap_or(g) == g && after(p.r().lk(), q.r().lk(), g)) {
            return false;
        }
        if [(k, &p), (k + 1, &q)].iter().any(|(m, x)| !self.line.contains_key(&x.id()) && angle(x.r().a() - g) != 0.0 && self.along(*m)) {
            return false;
        }
        let v = angle(g);
        self.line.insert(p.id(), v);
        self.line.insert(q.id(), v);
        self.linked.insert(k, k + 1);
        true
    }

    /// The glyphs side by side from k, upright, in no line - and, where a glyph of a line down the page stands
    /// right before or after them, no wider than its square: turned into the line.
    fn piece_at(&mut self, k: usize) -> (usize, bool) {
        let n = self.glyphs.len();
        let ka = self.glyphs[k].r().a();
        let mut j = k + 1;
        while j < n && !self.line.contains_key(&self.glyphs[j].id()) && angle(self.glyphs[j].r().a() - ka) == 0.0
            && after(self.glyphs[j - 1].r().lk(), self.glyphs[j].r().lk(), ka) {
            j += 1;
        }
        let piece: Vec<G> = self.glyphs[k..j].to_vec();
        let u = piece[0].r().a();
        let g = angle(u - 90.0);
        let ink = ink_of(&piece);
        let rb = rotate_box(ink, g);
        let beside = |o: i64, first: bool| -> bool {
            if !(0 <= o && (o as usize) < n) {
                return false;
            }
            let x = &self.glyphs[o as usize];
            if self.line.get(&x.id()) != Some(&g) || !square(x) {
                return false;
            }
            // wider than its square
            if rb.3 - rb.1 > x.r().size.unwrap() * (1.0 + EDGE_NOISE) {
                return false;
            }
            if first { after(x.r().lk(), ink_glyph(ink), g) } else { after(ink_glyph(ink), x.r().lk(), g) }
        };
        let sides = [beside(k as i64 - 1, true), beside(j as i64, false)];
        let mut base = None;
        if !sides.iter().any(|s| *s) {
            // or where it stands next to a glyph of the line, along it, wherever stream writes it: the circled numbers
            // of »公家物は①恋愛譚、②継子譚«, written after the lines
            let around = self.near(ink);
            let fore = around.iter().find(|o| self.line.get(&o.id()) == Some(&g) && square(o) && after(o.r().lk(), ink_glyph(ink), g)).cloned();
            let back = around.iter().find(|o| self.line.get(&o.id()) == Some(&g) && square(o) && after(ink_glyph(ink), o.r().lk(), g)).cloned();
            let Some(o) = fore.clone().or(back.clone()) else { return (j, false) };
            if rb.3 - rb.1 > o.r().size.unwrap() * (1.0 + EDGE_NOISE) {
                return (j, false);
            }
            // at the line's start or end, only where nothing stands against it along its own angle: »②の場合は«
            if (fore.is_none() || back.is_none()) && around.iter().any(|c| {
                !one_of(c, &piece) && angle(c.r().a() - u) == 0.0
                    && (touching(c.r().lk(), ink_glyph(ink), u, EDGE_NOISE) || touching(ink_glyph(ink), c.r().lk(), u, EDGE_NOISE))
            }) {
                return (j, false);
            }
            base = Some(rotate1(o.r().ox.unwrap(), o.r().oy.unwrap(), g).1);
        }
        let (cx, cy) = ((ink.0 + ink.2) / 2.0, (ink.1 + ink.3) / 2.0);
        let turn = |x: f64, y: f64| {
            let (dx, dy) = rotate1(x - cx, y - cy, u - g);
            (cx + dx, cy + dy)
        };
        for c in &piece {
            let id = c.id();
            let mut c = c.w();
            let ((l, b), (r, t)) = (turn(c.l.unwrap(), c.b.unwrap()), turn(c.r.unwrap(), c.t.unwrap()));
            let ((l, r), (b, t)) = (sorted2(l, r), sorted2(b, t));
            (c.l, c.r, c.b, c.t) = (Some(l), Some(r), Some(b), Some(t));
            let lk = c.lk();
            let ((l, b_), (r, t)) = (turn(lk.0, lk.1), turn(lk.2, lk.3));
            c.lk = Some((py::min(l, r), py::min(b_, t), py::max(l, r), py::max(b_, t)));
            let (ox, oy) = turn(c.ox.unwrap(), c.oy.unwrap());
            (c.ox, c.oy) = (Some(ox), Some(oy));
            if let Some(base) = base {
                let (x, _) = rotate1(ox, oy, g);
                let (ox, oy) = rotate1(x, base, -g);
                (c.ox, c.oy) = (Some(ox), Some(oy));
            }
            self.line.insert(id, g);
            c.turned_in = Some(true);
        }
        let lo = if sides[0] { k - 1 } else { k };
        let hi = if sides[1] { j } else { j - 1 };
        for m in lo..hi {
            self.linked.insert(m, m + 1);
        }
        (j, true)
    }

    /// An upright square that stands next to a glyph of a line down the page, along it, is in that line wherever stream
    /// writes it: a file that writes a line in pieces out of their order writes a comma as a piece of its own
    /// (»恋愛譚、②継子譚«). Also where a glyph stands against it along its own angle: the wavy rule drawn in glyphs over a
    /// title touched »外« of »外交部部長« down the page.
    fn sets_in(&mut self, k: usize) -> bool {
        let x = self.glyphs[k].clone();
        let g = angle(x.r().a() - 90.0);
        if self.line.contains_key(&x.id()) || !square(&x) {
            return false;
        }
        let around = self.near(x.r().lk());
        let xk = x.r().lk();
        if !around.iter().any(|o| {
            self.line.get(&o.id()) == Some(&g) && o.r().size == x.r().size && (after(o.r().lk(), xk, g) || after(xk, o.r().lk(), g))
        }) {
            return false;
        }
        self.line.insert(x.id(), g);
        true
    }
}

/// A glyph in a square that stands alone (down_the_page) is read with the page's columns where the page is read down
/// them - most of its glyphs stand in lines down it: the last glyph of a paragraph on a line of its own, »し«, stood as
/// a word turned against the page. Only there: on a page of lines across, the glyphs of a line set on their side with
/// wide air between them, »此 卷 只 装 订 不 密 封« up the margin of an exam paper, each stand alone, and read with the page
/// they came out each on its own, from the top.
pub fn alone_down(chars: Vec<G>, direction: f64) -> Vec<G> {
    for g in &chars {
        let mut ch = g.w();
        if yes(ch.alone) && angle(ch.a() - 90.0 - direction) == 0.0 {
            ch.upright = ch.a;
            ch.a = Some(direction);
        }
    }
    chars
}

/// the names of the scripts written in lines down the page, each line to the right of the one before
pub const LEFT_SCRIPTS: [&str; 2] = ["MONGOLIAN", "PHAGS-PA"];

/// The page's lines down it are read from the left, each to the right of the one before: more of its letters are of the
/// scripts written so - Mongolian and Phags-pa, whose letters a line down the page sets turned a quarter turn
/// clockwise - than of others. The page cannot show it: a line of Latin turned so has the next line to its left, as a
/// column of Chinese has. In their frame its lines stand each over the one before, so it is read in the mirror of the
/// frame turned half round, where each stands under the one before.
pub fn from_the_left(chars: &[G]) -> bool {
    let (mut yes_, mut no) = (0, 0);
    for g in chars {
        let ch = g.r();
        if ch.l.is_some() && py::len(ch.ch()) == 1 && unicode::str_isalpha(ch.ch()) {
            let name = unicode::name_or(first(ch.ch()), "?");
            if LEFT_SCRIPTS.contains(&name.split_whitespace().next().unwrap_or("")) { yes_ += 1 } else { no += 1 }
        }
    }
    yes_ > no
}

/// Unicode's bidirectional classes of the letters of scripts written from the right
pub const RTL: [&str; 2] = ["R", "AL"];
/// their names
pub const RTL_SCRIPTS: [&str; 7] = ["HEBREW", "ARABIC", "SYRIAC", "THAANA", "NKO", "SAMARITAN", "MANDAIC"];
/// each opening bracket and the one that closes it
pub const BRACKETS: [(&str, &str); 5] = [("(", ")"), ("[", "]"), ("{", "}"), ("«", "»"), ("‹", "›")];

/// `OTHER[c]`: a bracket's glyph mirrored is the other; None for a glyph that is no bracket.
pub fn other(c: &str) -> Option<&'static str> {
    BRACKETS.iter().find_map(|&(o, s)| if c == o { Some(s) } else if c == s { Some(o) } else { None })
}

/// The page is read from the right: more of its letters are of scripts written from the right (Hebrew, Arabic and
/// the scripts written in Arabic's letters, Syriac, Thaana, N'Ko: Unicode's bidirectional class R or AL) than of
/// scripts written from the left (class L). Its layout is read from the right as well - the right layout column
/// first, a table's right column first - so the page is read in a mirror (mirror).
pub fn from_the_right(chars: &[G]) -> bool {
    let (mut r, mut l) = (0, 0);
    for g in chars {
        let ch = g.r();
        if ch.l.is_some() && py::len(ch.ch()) == 1 {
            match unicode::bidirectional(first(ch.ch())) {
                "R" | "AL" => r += 1,
                "L" => l += 1,
                _ => {}
            }
        }
    }
    r > l
}

/// The page has text written from the right: most of its letters of scripts written from the right (bidirectional class
/// R or AL) stand beside a letter of their own script - the script is the first word of the character's name, »HEBREW«,
/// »ARABIC«, »SYRIAC« - with nothing but marks and spaces between them: they make words. A text layer that is not the
/// page's text has such letters too, one at a time among the letters of other scripts: Cambria Math's glyphs given as
/// Syriac letters, a Chinese page whose font maps its glyphs to Arabic, Hebrew, Samaritan and N'Ko letters. Spaces are
/// passed over, for a text layer can set one between the letters of a word.
pub fn written_from_the_right(chars: &[G]) -> bool {
    fn script_of(c: char) -> Option<String> {
        if unicode::isalpha(c) && RTL.contains(&unicode::bidirectional(c)) {
            Some(unicode::name_or(c, "?").split_whitespace().next().unwrap_or("").to_string())
        } else {
            None
        }
    }
    let cs: Vec<char> = chars.iter().filter_map(|g| {
        let ch = g.r();
        let c = ch.ch().chars().next()?;
        (ch.l.is_some() && !space(&ch) && !matches!(unicode::category(c), "Mn" | "Me")).then_some(c)
    }).collect();
    let ss: Vec<Option<String>> = cs.iter().map(|&c| script_of(c)).collect();
    let (mut n, mut paired) = (0, 0);
    for (i, s) in ss.iter().enumerate() {
        let Some(s) = s else { continue };
        n += 1;
        if i > 0 && ss[i - 1].as_ref() == Some(s) || i + 1 < ss.len() && ss[i + 1].as_ref() == Some(s) {
            paired += 1;
        }
    }
    2 * paired > n
}

/// the scripts written together with Chinese characters, in one word: Japanese's kana, Korean's hangul, Chinese's
/// bopomofo (UTS #39's Jpan, Kore and Hanb)
pub fn han(s: &str) -> bool {
    SPACELESS.contains(&s) || s == "HANGUL"
}

/// Marks each letter of a script without upper and lower case that the page does not write in (ch.foreign). A script is
/// written on the page where its letters make words: most of them stand beside a letter of their own script, with
/// nothing but marks and spaces between them, as written_from_the_right counts - Chinese characters and the kana and
/// hangul written with them are one script there (HAN): »問合せ先« is one word. A text layer that is not the page's text
/// gives letters of a script one at a time among the letters of other scripts: the glyphs of a font whose map gives its
/// glyph numbers are letters of whatever block the numbers fall in - Cambria Math's »𝐸« as the Syriac »ܧ« in the middle
/// of a Danish sentence, Telugu, Oriya, Kannada and Ethiopic letters for a formula's indices. Only a letter without
/// upper and lower case is judged so (Unicode category Lo): a letter with case stands alone as a sign, »x«, »α«, »A股«.
/// Nor is a letter that Unicode gives as a form of another character (a compatibility decomposition): a sign or a shape
/// set from that letter - »º« is a raised o (»nº 5«), »ℵ« the alef of set theory, »ﺍ« alef as it stands alone - counted
/// as the letter it is a form of.
pub fn foreign_letters(chars: &[G]) {
    fn form(c: char) -> String {
        if unicode::decomposition(c).starts_with('<') {
            match unicode::normalize("NFKC", &c.to_string()).chars().next() {
                Some(f) => f.to_string(),
                None => c.to_string(),
            }
        } else {
            c.to_string()
        }
    }
    fn of(c: char) -> Option<String> {
        if !unicode::isalpha(c) {
            return None;
        }
        let s = script(&form(c));
        Some(if han(&s) { "HAN".to_string() } else { s })
    }
    let cs: Vec<(G, char)> = chars.iter().filter_map(|g| {
        let ch = g.r();
        let c = ch.ch().chars().next()?;
        (ch.l.is_some() && !space(&ch) && !matches!(unicode::category(c), "Mn" | "Me")).then(|| (g.clone(), c))
    }).collect();
    let ss: Vec<Option<String>> = cs.iter().map(|(_, c)| of(*c)).collect();
    let (mut n, mut paired): (HashMap<&str, i64>, HashMap<&str, i64>) = (HashMap::default(), HashMap::default());
    for (i, s) in ss.iter().enumerate() {
        let Some(s) = s else { continue };
        *n.entry(s).or_default() += 1;
        if i > 0 && ss[i - 1].as_ref() == Some(s) || i + 1 < ss.len() && ss[i + 1].as_ref() == Some(s) {
            *paired.entry(s).or_default() += 1;
        }
    }
    for ((g, c), s) in cs.iter().zip(&ss) {
        let Some(s) = s else { continue };
        if 2 * paired.get(s.as_str()).copied().unwrap_or(0) <= n[s.as_str()] && unicode::category(*c) == "Lo"
            && !unicode::decomposition(*c).starts_with('<') {
            g.w().foreign = Some(true);
        }
    }
}

/// Marks each glyph of a font whose text layer gives a vowel sign with no letter before it (ch.unordered): a word of
/// the scripts of India and South-East Asia never begins with its vowel sign, for the sign is written after the letter
/// it is set on (Unicode's defective combining sequence). A file whose font maps its glyphs one by one, in the order
/// they are drawn, gives the sign that is drawn before its letter first, conjuncts in their parts and letters for each
/// other: »िथष्ट्रीय सथंख्ययकी कथयथालय« for »राष्ट्रीय सांख्यिकी कार्यालय« in the font Mangal. Its other words are no
/// surer than those: the whole font's text is not the page's. So is a font whose glyph numbers land among the letters
/// of such scripts. Spaces and line breaks pdfium generated are passed over: they are its reading of where glyphs
/// stand, not the file's text.
pub fn unordered_fonts(chars: &[G]) {
    fn sign(c: &str) -> bool {
        unicode::name(first(c)).is_some_and(|n| n.contains("VOWEL SIGN"))
    }
    let cs: Vec<&G> = chars.iter().filter(|g| {
        let ch = g.r();
        !ch.ch().is_empty() && !(yes(ch.r#gen) && space(&ch))
    }).collect();
    let mut broken: HashSet<Option<String>> = HashSet::default();
    for (k, g) in cs.iter().enumerate() {
        let ch = g.r();
        if ch.l.is_some() && sign(ch.ch()) && (k == 0 || {
            let prev = cs[k - 1].r();
            let last = prev.ch().chars().last().unwrap_or(' ');
            !matches!(unicode::category(last).chars().next(), Some('L' | 'M'))
        }) {
            broken.insert(ch.font.clone());
        }
    }
    for g in chars {
        let hit = {
            let ch = g.r();
            ch.l.is_some() && broken.contains(&ch.font)
        };
        if hit {
            g.w().unordered = Some(true);
        }
    }
}

/// The glyph mirrored within a..b along the line: its boxes and its origin. reflect(ch, 0, 0) is the mirror.
pub fn reflect(ch: &mut Glyph, a: f64, b: f64) {
    let (l, r) = (ch.l.unwrap(), ch.r.unwrap());
    (ch.l, ch.r) = (Some(a + b - r), Some(a + b - l));
    let (l, lb, r, t) = ch.lk();
    ch.lk = Some((a + b - r, lb, a + b - l, t));
    ch.ox = Some(a + b - ch.ox.unwrap());
}

/// A box (l, b, r, t, ...) in the mirror of a page read from the right (read_in_mirror), and back: the mirror is
/// its own way back.
pub fn mirrored(k: Box4, mirror: bool) -> Box4 {
    if mirror { (-k.2, k.1, -k.0, k.3) } else { k }
}

/// The embedding level of each of a line's pieces, in the order they stand from the left, by the rules of Unicode's
/// bidirectional algorithm (UAX #9) for a text without explicit embeddings: the weak types (W1-W7), the neutrals
/// (N1-N2) and the levels (I1-I2), from the piece's bidirectional class. base is the line's own level: 0 read from the
/// left, 1 from the right; blank holds the places of its spaces, stops those of its stops, commas and dashes (Unicode's
/// categories Po and Pd: not brackets, not quotes, not signs of mathematics). The algorithm resolves the types in the
/// order a text is written in, and the order is what is sought here, so the rules that look one way are read both ways.
/// A European number is part of the Latin text on its left (W7): a line read from the right draws »IFRS 9« and »9 IFRS«
/// alike, Latin on the left, and the standard reads a number after Latin as Latin - »IFRS 9« in a Hebrew sentence,
/// »OECD 358, 364, 366, 368«, »?ua=1«. In a line read from the right only where signs glued to both, or nothing but
/// spaces, and stops and commas set against the text before, stand between them: a stop closes the text before it and
/// stands against it, so where it stands against the number with a space before it, the number was read first -
/// »1.11.2023. www.btl.gov.il.« is drawn »www.btl.gov.il .1.11.2023« - and a bracket or a sign standing apart parts
/// them: the »1« of »APRI > 1« and the »0« of »(SVS) 0«. There a number is part of the Latin right after it, with only
/// stops between, as well: »A/77/600« in an Arabic sentence is one piece of Latin text.
///
/// (There is no near, the nearest strong type one way: nothing would call it.)
pub fn bidi_levels(kinds: &[&'static str], base: i64, blank: &HashSet<usize>, stops: &HashSet<usize>) -> Vec<i64> {
    let e = if base != 0 { "R" } else { "L" };
    let mut t: Vec<&'static str> = kinds.to_vec();
    let n = t.len();
    for i in 0..n {
        // W1, W3
        if t[i] == "NSM" {
            t[i] = if i > 0 { t[i - 1] } else { e };
        }
        if t[i] == "AL" {
            t[i] = "R";
        }
    }
    for i in 1..n.saturating_sub(1) {
        // W4
        if t[i] == "ES" && t[i - 1] == t[i + 1] && t[i + 1] == "EN" {
            t[i] = "EN";
        } else if t[i] == "CS" && t[i - 1] == t[i + 1] && (t[i - 1] == "EN" || t[i - 1] == "AN") {
            t[i] = t[i - 1];
        }
    }
    let mut i = 0;
    while i < n {
        // W5
        if t[i] != "ET" {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && t[j] == "ET" {
            j += 1;
        }
        if i > 0 && t[i - 1] == "EN" || j < n && t[j] == "EN" {
            for x in &mut t[i..j] {
                *x = "EN";
            }
        }
        i = j;
    }
    for x in t.iter_mut() {
        // W6
        if matches!(*x, "ES" | "ET" | "CS") {
            *x = "ON";
        }
    }
    for i in 0..n {
        // W7
        if t[i] != "EN" || i > 0 && t[i - 1] == "EN" {
            continue;
        }
        let mut j = i;
        while j < n && t[j] == "EN" {
            j += 1; // the number, t[i:j]
        }
        let mut h = i as i64 - 1;
        while h >= 0 && matches!(t[h as usize], "WS" | "ON") {
            h -= 1; // between it and the text before
        }
        let between = (h + 1) as usize..i;
        let spaced: Vec<usize> = between.clone().filter(|g| blank.contains(g)).collect();
        // in a line from the right: signs glued to both (»ua=1«), or spaces, and stops or commas set against the
        // text before (Po, Pd)
        let leans = spaced.is_empty()
            || between.clone().all(|g| blank.contains(&g) || stops.contains(&g))
                && between.clone().filter(|g| !blank.contains(g)).all(|g| g < *spaced.iter().min().unwrap());
        let mut m = j;
        while m < n && matches!(t[m], "WS" | "ON") && stops.contains(&m) {
            m += 1; // stops joining it to the text after
        }
        if (if h >= 0 { t[h as usize] } else { e }) == "L" && (leans || base == 0) || base != 0 && m < n && t[m] == "L" {
            for x in &mut t[i..j] {
                *x = "L";
            }
        }
    }
    fn side(k: &str) -> Option<&'static str> {
        match k {
            "R" | "EN" | "AN" => Some("R"),
            "L" => Some("L"),
            _ => None,
        }
    }
    let mut i = 0;
    while i < n {
        // N1, N2
        if side(t[i]).is_some() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && side(t[j]).is_none() {
            j += 1;
        }
        let a = if i > 0 { side(t[i - 1]) } else { Some(e) };
        let b = if j < n { side(t[j]) } else { Some(e) };
        let v = if a == b { a.unwrap() } else { e };
        for x in &mut t[i..j] {
            *x = v;
        }
        i = j;
    }
    if base != 0 {
        return t.iter().map(|&k| if k == "R" { 1 } else { 2 }).collect(); // I2
    }
    t.iter().map(|&k| if k == "L" { 0 } else if k == "R" { 1 } else { 2 }).collect() // I1
}

pub fn drawn_glyph(ch: &Glyph) -> bool {
    ch.l.is_some() && !space(ch)
}

pub fn cluster_middle(cl: &[G]) -> f64 {
    (py::min_of(cl.iter().map(|ch| ch.r().l.unwrap())) + py::max_of(cl.iter().map(|ch| ch.r().r.unwrap()))) / 2.0
}

pub fn glyph_height(ch: &Glyph) -> f64 {
    let lk = ch.lk();
    lk.3 - lk.1
}

/// The room a run takes on the line: its glyphs' - a space can stand in the gutter beyond them.
pub fn glyph_room(run: &[G]) -> (f64, f64) {
    let drawn: Vec<&G> = run.iter().filter(|ch| drawn_glyph(&ch.r())).collect();
    let g: Vec<&G> = if drawn.is_empty() { run.iter().collect() } else { drawn };
    (py::min_of(g.iter().map(|ch| ch.r().l.unwrap())), py::max_of(g.iter().map(|ch| ch.r().r.unwrap())))
}

pub fn bidi_kind(ch: &Glyph) -> Option<&'static str> {
    match unicode::bidirectional(first(ch.ch())) {
        "R" | "AL" => Some("R"),
        "L" => Some("L"),
        "EN" | "AN" => Some("N"),
        _ => None,
    }
}

pub fn bidi_class(cl: &[G]) -> &'static str {
    let ks: Vec<&'static str> = cl.iter().map(|ch| unicode::bidirectional(first(ch.r().ch()))).collect();
    ["AL", "R", "L", "AN", "EN"].into_iter().find(|k| ks.contains(k)).unwrap_or(ks[0])
}

pub fn nonspacing(ch: &Glyph) -> bool {
    let c = first(ch.ch());
    unicode::combining(c) != 0 || matches!(unicode::category(c), "Mn" | "Me")
}

pub fn glyph_pieces(st: &[G]) -> Vec<Vec<G>> {
    let mut word: HashMap<u64, i64> = HashMap::default();
    let mut n = 0;
    for ch in st {
        if space(&ch.r()) {
            n += 1;
        }
        word.insert(ch.id(), n);
    }
    let same = |p: &G, ch: &G| drawn_glyph(&ch.r()) && drawn_glyph(&p.r()) && word[&p.id()] == word[&ch.id()];
    let mut out: Vec<Vec<G>> = vec![];
    for ch in st {
        let p = out.last().map(|cl| cl.last().unwrap().clone());
        // the first kind in the last piece that is no mark (None where that glyph has none), "mark" where all are
        let k: Option<Option<&str>> = out.last().map(|cl| {
            cl.iter().find(|c| !nonspacing(&c.r())).map(|c| bidi_kind(&c.r())).unwrap_or(Some("mark"))
        });
        let joins = match &p {
            None => false,
            Some(p) => same(p, ch) && {
                let (c, q) = (ch.r(), p.r());
                let k = k.unwrap();
                let kc = bidi_kind(&c);
                (c.l, c.b, c.r, c.t) == (q.l, q.b, q.r, q.t) || nonspacing(&c)
                    || kc == Some("R") && matches!(k, Some("R") | Some("mark"))
                    || kc.is_some() && (k == kc || k == Some("mark"))
                        && (c.l.unwrap() < q.r.unwrap() && q.l.unwrap() < c.r.unwrap()
                            || cluster_middle(std::slice::from_ref(ch)) >= cluster_middle(std::slice::from_ref(p)))
            },
        };
        if joins { out.last_mut().unwrap().push(ch.clone()) } else { out.push(vec![ch.clone()]) }
    }
    out
}

/// A line of pieces as read_in_mirror holds it: its baseline (y) and height (lh), the medians of its glyphs', its
/// room on the line, and its pieces (by their place in read_in_mirror's list of pieces).
pub struct MirrorLine {
    pub y: f64,
    pub lh: f64,
    pub degrees: f64,
    pub room: (f64, f64),
    pub pieces: Vec<usize>,
}

impl MirrorLine {
    fn slot(&self) -> Slot {
        Slot { y: self.y, lh: self.lh, degrees: self.degrees }
    }
}

pub fn mirror_line(pieces: &[usize], pcs: &[Vec<G>]) -> MirrorLine {
    let all: Vec<G> = pieces.iter().flat_map(|&p| pcs[p].iter().cloned()).collect();
    let drawn: Vec<G> = all.iter().filter(|ch| drawn_glyph(&ch.r())).cloned().collect();
    let g = if drawn.is_empty() { all } else { drawn };
    MirrorLine {
        y: py::median(g.iter().map(|ch| ch.r().oy.unwrap())),
        lh: py::median(g.iter().map(|ch| glyph_height(&ch.r()))),
        degrees: 0.0,
        room: glyph_room(&g),
        pieces: pieces.to_vec(),
    }
}

pub fn air_before(k: usize, seen: &[usize], pcs: &[Vec<G>]) -> f64 {
    glyph_room(&pcs[seen[k]]).0 - glyph_room(&pcs[seen[k - 1]]).1
}

/// The page shows a space between seen[k - 1] and seen[k]: more air between them than between two glyphs inside either
/// as a rule, by more than the file's placement (EDGE_NOISE). The air is the air between the room the font gives the
/// glyphs, their advances (pdfium's loose boxes), where the two are set advance to advance - where they are one glyph
/// each, where the row's words are (row_set) - for the ink cannot tell: a narrow »1« has as much air around it as a
/// space would - »(1)«, »100/0« drawn »100«, a space without width, »0/«, a quote set against a word - while a space of
/// 1.7 pt in a line of 14 pt is one (»المعدل¹: 92.0«). Else the air between their ink, which must stand apart: a file
/// can set glyphs closer than their advances, 6 pt over each other in »الجلسة العامة 55«; joined letters overlap, and a
/// space of 1.2 pt shows (»الف) شاخص«); slanted letters' boxes reach over the air, 0.96 pt in »أي 0.3«. Letters joined
/// in their words - Arabic's, and those written in its kind of letters (bidirectional class AL) - show it in their
/// form: the last letter of a word takes the form that ends it, and two words can touch, even run into each other (»کل
/// کشور«, »عدوى السبيل«). Hebrew's do not join: its words stand apart (»הַחֹבֵל«).
pub fn space_shown(k: usize, seen: &[usize], pcs: &[Vec<G>], row_set: bool) -> bool {
    let drawn_of = |j: usize| -> Vec<G> { pcs[seen[j]].iter().filter(|ch| drawn_glyph(&ch.r())).cloned().collect() };
    let (g, h) = (drawn_of(k - 1), drawn_of(k));
    let joined = |cl: &[G]| cl.iter().any(|ch| unicode::bidirectional(first(ch.r().ch())) == "AL");
    let noise = EDGE_NOISE * py::max_of(g.iter().chain(&h).map(|ch| glyph_height(&ch.r())));
    type Edges = fn(&Glyph) -> (f64, f64);
    fn ink(ch: &Glyph) -> (f64, f64) {
        (ch.l.unwrap(), ch.r.unwrap())
    }
    fn advances(ch: &Glyph) -> (f64, f64) {
        let lk = ch.lk();
        (lk.0, lk.2)
    }
    let air = |edges: Edges| {
        py::min_of(h.iter().map(|ch| edges(&ch.r()).0)) - py::max_of(g.iter().map(|ch| edges(&ch.r()).1))
    };
    if joined(&g) && joined(&h) {
        return true;
    }
    // The air between two glyphs inside either: as it goes, for a text layer can glue words, »عبربثإلكتروني«.
    let gaps = |edges: Edges| -> Option<f64> {
        let mut out = vec![];
        for cl in [&g, &h] {
            let mut r: Option<f64> = None;
            let mut es: Vec<(f64, f64)> = cl.iter().map(|ch| edges(&ch.r())).collect();
            es.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
            for (a, b) in es {
                if let Some(r) = r {
                    out.push(a - r);
                }
                r = Some(match r { None => b, Some(r) => py::max(r, b) });
            }
        }
        if out.is_empty() { None } else { Some(py::median(out)) }
    };
    // set advance to advance here - else as the row is, where both are one glyph
    let within = gaps(advances);
    let loose = match within { Some(w) => w.abs() <= noise, None => row_set };
    let edges: Edges = if loose { advances } else { ink };
    let within = gaps(edges);
    // overlapping letters: touching
    air(edges) > py::max(within.filter(|w| *w != 0.0).unwrap_or(0.0), 0.0) + noise
}

/// The places in seen of the pieces of the word w that stand together with w[0], the one beside a space.
pub fn together_run(w: &[usize], index: &HashMap<u64, usize>, pcs: &[Vec<G>]) -> std::ops::Range<usize> {
    let ks: HashSet<usize> = w.iter().map(|&x| index[&pcs[x][0].id()]).collect();
    let (mut lo, mut hi) = (index[&pcs[w[0]][0].id()], index[&pcs[w[0]][0].id()]);
    while lo > 0 && ks.contains(&(lo - 1)) {
        lo -= 1;
    }
    while ks.contains(&(hi + 1)) {
        hi += 1;
    }
    lo..hi + 1
}

/// `text_way(Counter(kinds))`: 1 where the kinds are written from the right only, 0 where from the left only, else
/// None.
pub fn text_way(kinds: impl IntoIterator<Item = Option<&'static str>>) -> Option<i64> {
    let (mut r, mut l) = (0, 0);
    for k in kinds {
        match k {
            Some("R") => r += 1,
            Some("L") => l += 1,
            _ => {}
        }
    }
    if r > 0 && l == 0 { Some(1) } else if l > 0 && r == 0 { Some(0) } else { None }
}

/// The text from the piece i on one way up to a space: a number as it stands.
pub fn token_at(i: i64, step: i64, part: &[usize], pcs: &[Vec<G>]) -> String {
    let mut out: Vec<usize> = vec![];
    let mut i = i;
    while 0 <= i && (i as usize) < part.len() && drawn_glyph(&pcs[part[i as usize]][0].r()) {
        out.push(part[i as usize]);
        i += step;
    }
    if step < 0 {
        out.reverse();
    }
    out.iter().flat_map(|&cl| pcs[cl].iter().map(|c| c.r().ch().to_string())).collect()
}

/// `re.search(r"(?<!\d[.,/٫])(?<!\d)\d{1,3}[.,]?$", s)`: s ends in a group of one to three digits - before a stop or a
/// comma, or not - that no digit stands right before, nor a digit and a stop, a comma, a slash or »٫« (Python's \d: a
/// decimal digit, category Nd).
fn ends_in_group(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    let d = |k: usize| unicode::isdecimal(c[k]);
    // where the text ends: at its end, and ($) before a newline at its end
    let mut ends = vec![c.len()];
    if c.last() == Some(&'\n') {
        ends.push(c.len() - 1);
    }
    // where the digits end: at the end, or before a stop or a comma there
    let mut digits_end = vec![];
    for end in ends {
        digits_end.push(end);
        if end > 0 && matches!(c[end - 1], '.' | ',') {
            digits_end.push(end - 1);
        }
    }
    digits_end.into_iter().any(|e| {
        // no digit stands before the group: it is the whole run of digits that ends there
        let mut p = e;
        while p > 0 && d(p - 1) {
            p -= 1;
        }
        (1..=3).contains(&(e - p)) && !(p >= 2 && d(p - 2) && matches!(c[p - 1], '.' | ',' | '/' | '٫'))
    })
}

/// `re.match(r"\d{3}(?!\d)", s)`: s begins with a group of three digits.
fn begins_with_group(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    c.len() >= 3 && c[..3].iter().all(|&x| unicode::isdecimal(x)) && !(c.len() > 3 && unicode::isdecimal(c[3]))
}

pub fn broken_stretch(st: &[G], rank: &HashMap<u64, usize>, at: &HashMap<u64, usize>, row_of: &HashMap<u64, usize>,
                      part_of: &HashMap<u64, usize>) -> Vec<G> {
    let mut sorted = st.to_vec();
    sorted.sort_by_key(|ch| (rank.get(&ch.id()).copied().unwrap_or(usize::MAX), at[&ch.id()]));
    let mut out: Vec<G> = vec![];
    for ch in sorted {
        let p = out.iter().rev().find(|c| drawn_glyph(&c.r())).cloned();
        let apart = match &p {
            None => false,
            Some(p) => drawn_glyph(&ch.r()) && !out[place_in(&out, p)..].iter().any(|c| space(&c.r())),
        };
        if apart && row_of.get(&p.as_ref().unwrap().id()) != row_of.get(&ch.id()) {
            out.push(Rec::new(Glyph { c: Some("\n".into()), r#gen: Some(true), ..Glyph::new() }));
        } else if apart && part_of.get(&p.as_ref().unwrap().id()) != part_of.get(&ch.id()) {
            let copy = {
                let c = ch.r();
                Glyph { c: Some(" ".into()), r#gen: Some(true), l: c.l, r: c.l, ..c.copy() }
            };
            out.push(Rec::new(copy));
        }
        out.push(ch);
    }
    out
}

pub fn brackets_open(seq: &[String]) -> bool {
    let mut stack: Vec<&str> = vec![];
    for c in seq {
        if let Some(&(_, s)) = BRACKETS.iter().find(|(o, _)| o == c) {
            stack.push(s);
        } else if BRACKETS.iter().any(|(_, s)| s == c) && (stack.is_empty() || stack.pop().unwrap() != c) {
            return false;
        }
    }
    stack.is_empty()
}

/// A run of read_in_mirror's: a pdfium line's horizontal glyphs and spaces, or a glyph that cuts them (a line break, a
/// hyphenation, a turned glyph).
enum Stretch {
    Run(Vec<G>),
    One(G),
}

/// `bisect.bisect_right(a, x)`
fn bisect_right(a: &[f64], x: f64) -> usize {
    let (mut lo, mut hi) = (0, a.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if x < a[mid] { hi = mid } else { lo = mid + 1 }
    }
    lo
}

/// Lines that run from the right are read from the left: each line's glyphs are put where they stand in the order they
/// are read, and stream gives them in that order. pdfium gives the letters of a word of Arabic or Hebrew in the order
/// they are read, from the right, and the words of a line in the order they stand on the page, from the left or in the
/// order they are read, as the file writes them: stream does not say the order of the words. Read as a line from the
/// left, the first letter of a word of Arabic stood at its right end, so the word was as wide as that letter, and a
/// line of five words became a table of five cells, its words last to first.
///
/// A line is read as Unicode's bidirectional algorithm reads it (bidi_levels), as it stands on the page: pdfium's lines
/// on one baseline, or in each other's slice without standing over each other - a footnote's raised number beside its
/// line, a line that stream writes in two pieces, its end first - cut where more air stands between two glyphs than a
/// wide word gap: a gutter, a table's cells. Each part is read in the direction its letters are written in where they
/// are all written one way, else in the direction of the line's letters where they are, else in the page's: a line of
/// English on an Arabic page is read from the left, the number »2.« of a Hebrew list item beside its text from the
/// right, and a line with an address in Latin in a Hebrew paragraph from the right, also where its Latin letters
/// outnumber its Hebrew ones (»1.11.2023. www.btl.gov.il. נדלה בתאריך 18/8/2024.«). Its pieces are the glyphs of a word
/// that stream gives in the direction their script runs in - a word of Arabic, of Latin, a number - or one glyph with
/// what is drawn with it (a ligature »لا« drawn as one glyph, a mark on its letter). In the order they stand, each gets
/// its level, and every run of pieces at a level or above, from the highest to 1, is mirrored within the room it takes
/// on the line (UAX #9's rule L2). A number in a line of Arabic is mirrored twice and reads from the left; the line of
/// Arabic once, and reads from the left in its letters' order. Stream gives each of pdfium's lines in the order its
/// pieces are read, and the lines as before: two layout columns are not woven together where they stand on one line.
///
/// A space stands where the file draws it: pdfium can give it a glyph off (»من(« with the space after the bracket,
/// where the page has it between the word and the bracket), and where stream has it: a file can draw it without width
/// at a word's first letter - it stands where there is air. And the letters of a word written from the right - between
/// two spaces in stream - are read in stream's order, wherever their boxes stand: pdfium gives a word's letters in the
/// order they are read, and the file's boxes can stand off its glyphs - the running head »الصدمة« of an Arabic report
/// has its letters at 519, 516, 512, 523, 534 and 530 pt, which read by where they stand say »مة دالص«.
///
/// On a page read from the right (from_the_right) the page itself is mirrored, and its layout read from the right: the
/// right layout column first, a table's right column first. There a line read from the left is mirrored within its room
/// as well, so that it reads from the left where the mirror puts it. Turned glyphs are mirrored with the page and read
/// in their own frame as they stand on the page (turned in words_in_stream). On a page with letters written from the
/// right every line is read so, also a line of Latin alone: pdfium gives a line of English in a paragraph from the
/// right in the paragraph's order, its full stop first and its words from the right (».d isease« for »disease.«). It is
/// read so only where it has text written from the right (written_from_the_right): a page in Latin is not touched.
pub fn read_in_mirror(chars: Vec<G>, mirror: bool) -> Vec<G> {
    // a pdfium line's horizontal glyphs and spaces, cut by what is not
    let mut stretches: Vec<Stretch> = vec![Stretch::Run(vec![])];
    for g in &chars {
        let cut = {
            let ch = g.r();
            ch.l.is_none() || yes(ch.bind) || truthy(ch.a)
        };
        if cut {
            stretches.push(Stretch::One(g.clone()));
            stretches.push(Stretch::Run(vec![]));
        } else if let Some(Stretch::Run(v)) = stretches.last_mut() {
            v.push(g.clone());
        }
    }
    let has_drawn = |st: &[G]| st.iter().any(|ch| drawn_glyph(&ch.r()));
    let lists: Vec<&Vec<G>> = stretches.iter().filter_map(|s| match s {
        Stretch::Run(v) if has_drawn(v) => Some(v),
        _ => None,
    }).collect();
    let at: HashMap<u64, usize> = chars.iter().enumerate().map(|(k, ch)| (ch.id(), k)).collect();
    // the page's word gap, from the room each word takes: between two words that stream gives one after the other,
    // with a space between them, on the same baseline - wherever on the line the file puts the second
    let mut gaps = vec![];
    for st in &lists {
        let mut ws: Vec<Vec<G>> = vec![vec![]];
        for ch in st.iter() {
            if space(&ch.r()) { ws.push(vec![]) } else { ws.last_mut().unwrap().push(ch.clone()) }
        }
        let ws: Vec<Vec<G>> = ws.into_iter().filter(|w| !w.is_empty()).collect();
        for (p, q) in ws.iter().zip(&ws[1.min(ws.len())..]) {
            if p.last().unwrap().r().oy != q[0].r().oy {
                continue;
            }
            let h = py::max_of(p.iter().chain(q).map(|ch| glyph_height(&ch.r())));
            let ((pl, pr), (ql, qr)) = (glyph_room(p), glyph_room(q));
            if h > 0.0 && py::max(ql - pr, pl - qr) > 0.0 {
                gaps.push(py::max(ql - pr, pl - qr) / h);
            }
        }
    }
    let gap = if gaps.is_empty() { f64::INFINITY } else { py::median(gaps) };
    // the pieces of each of pdfium's lines the lines as they stand: pdfium's lines on one baseline, or in each other's
    // slice where they do not stand over each other. A line of pdfium's can hold glyphs of the line under it - the
    // raised »2« of the next footnote in the line of »Window(x1, y1, x2, y2)«, all of the next line of an OCR layer -
    // so it is cut where stream goes to another baseline, and each run stands on the line it stands in. Two lines of an
    // OCR layer whose glyphs are larger than their spacing stand in each other's slice, but over each other, and stay
    // two
    let mut pcs: Vec<Vec<G>> = vec![]; // every piece, told by its place here
    let mut units: Vec<MirrorLine> = vec![];
    let mut neighbours: HashMap<u64, (Vec<usize>, Vec<usize>)> = HashMap::default();
    for st in &lists {
        let start = pcs.len();
        pcs.extend(glyph_pieces(st));
        let ps: Vec<usize> = (start..pcs.len()).collect();
        let drawn0 = |x: usize| drawn_glyph(&pcs[x][0].r());
        for (i, &cl) in ps.iter().enumerate() {
            if drawn0(cl) {
                continue;
            }
            // the words stream has on either side, over other spaces
            let back: Vec<usize> = ps[..i].iter().rev().copied().skip_while(|&x| !drawn0(x)).collect();
            let on: Vec<usize> = ps[i + 1..].iter().copied().skip_while(|&x| !drawn0(x)).collect();
            let before: Vec<usize> = back.iter().copied().take_while(|&x| drawn0(x)).collect();
            let after: Vec<usize> = on.iter().copied().take_while(|&x| drawn0(x)).collect();
            neighbours.insert(pcs[cl][0].id(), (before, after)); // the words stream has on either side of the space
        }
        let mut runs: Vec<Vec<usize>> = vec![];
        for &cl in &ps {
            if drawn0(cl) && (runs.is_empty() || !runs.last().unwrap().iter().any(|&x| drawn0(x)) || {
                let last: Vec<usize> = runs.last().unwrap().iter().copied().filter(|&x| drawn0(x)).collect();
                mirror_line(&[cl], &pcs).y != mirror_line(&last, &pcs).y
            }) {
                runs.push(vec![]);
            }
            if runs.is_empty() {
                runs.push(vec![]);
            }
            runs.last_mut().unwrap().push(cl);
        }
        units.extend(runs.iter().map(|r| mirror_line(r, &pcs)));
    }
    units.sort_by(|a, b| (-a.y).partial_cmp(&-b.y).unwrap_or(std::cmp::Ordering::Equal));
    let mut rows: Vec<Vec<MirrorLine>> = vec![];
    for line in units {
        let home: Vec<usize> = (0..rows.len()).filter(|&r| {
            let row = &rows[r];
            row.iter().any(|m| m.y == line.y)
                || in_slice(&py::max_by_key(row.iter(), |m| m.lh).unwrap().slot(), &line.slot(), SLICE_REACH)
                    && !row.iter().any(|m| m.y != line.y && overlaps(m.room.0, m.room.1, line.room.0, line.room.1))
        }).collect();
        if home.is_empty() {
            rows.push(vec![line]);
        } else {
            let r = py::min_by_key(home.into_iter(), |&r| (rows[r][0].y - line.y).abs()).unwrap();
            rows[r].push(line);
        }
    }
    let mut level: HashMap<u64, i64> = HashMap::default();
    let mut rank: HashMap<u64, usize> = HashMap::default();
    let mut row_of: HashMap<u64, usize> = HashMap::default();
    let mut part_of: HashMap<u64, usize> = HashMap::default();
    let mut brackets: Vec<Vec<G>> = vec![];
    for (row_no, row) in rows.iter().enumerate() {
        let row_pieces: Vec<usize> = row.iter().flat_map(|l| l.pieces.iter().copied()).collect();
        let drawn0 = |x: usize| drawn_glyph(&pcs[x][0].r());
        let g: Vec<G> = row_pieces.iter().flat_map(|&cl| pcs[cl].iter()).filter(|ch| drawn_glyph(&ch.r())).cloned().collect();
        // a space stands in the air between two glyphs: where the file draws it on a glyph, that is no place of its
        // (»66,630 ریال« with the space on the riyal's left edge), and it stands where stream has it. One the file
        // draws with its width in air stands where it is drawn, also where stream has it a glyph off (»من(« with the
        // space after the bracket, where the page has it between the word and the bracket, »139 4« where the page has
        // »به 1394«). One without width - pdfium makes spaces itself and gives them the left edge of a glyph, inside a
        // number (»١٠٠/٠« read »١٠٠/ ٠«), and a file can draw them without width at a word's first letter (»حمل و نقل«
        // read »حملو نقل«, there) or of its last glyph (»0.3« read »0. 3«) - has two places, where it is drawn and
        // where stream has it, between the words before and after it. Of those where the page shows a space (shown) it
        // stands where stream has it, where no space stands yet - not in the gutter before the »و« it is drawn at the
        // edge of (»خوراکیو« for »خوراکی و«) - else in the one with more air: one space between two words. A space with
        // one place stands there first: in »Accessed 6 May« the space on the »d« has only the air before »6«, and the
        // one pdfium gives the edge of »6« takes the air after it. Where the page shows no space at any place of its,
        // there is none: »100 0/« is »100/0«
        let mut seen: Vec<usize> = row_pieces.iter().copied().filter(|&cl| drawn0(cl)).collect();
        let mids: HashMap<usize, f64> = seen.iter().map(|&cl| (cl, cluster_middle(&pcs[cl]))).collect();
        seen.sort_by(|a, b| (mids[a], at[&pcs[*a][0].id()]).partial_cmp(&(mids[b], at[&pcs[*b][0].id()])).unwrap_or(std::cmp::Ordering::Equal));
        let index: HashMap<u64, usize> = seen.iter().enumerate().map(|(k, &cl)| (pcs[cl][0].id(), k)).collect();
        // the row's words set advance to advance: the air between the advances of two glyphs of a piece, as it goes
        let mut inside: Vec<f64> = vec![];
        for &cl in &seen {
            let mut cs: Vec<G> = pcs[cl].iter().filter(|ch| drawn_glyph(&ch.r()) && !nonspacing(&ch.r())).cloned().collect();
            cs.sort_by(|a, b| a.r().lk().0.partial_cmp(&b.r().lk().0).unwrap_or(std::cmp::Ordering::Equal));
            for (a, b) in cs.iter().zip(cs.iter().skip(1)) {
                inside.push(b.r().lk().0 - a.r().lk().2);
            }
        }
        let row_set = inside.is_empty() || py::median(inside).abs() <= EDGE_NOISE * py::median(g.iter().map(|ch| glyph_height(&ch.r())));
        let mut held: Vec<Vec<usize>> = vec![vec![]; seen.len() + 1];
        let mut choice: Vec<(usize, Vec<usize>, Option<usize>)> = vec![];
        let mut spaces: Vec<usize> = row_pieces.iter().copied().filter(|&cl| !drawn0(cl)).collect();
        spaces.sort_by_key(|&cl| at[&pcs[cl][0].id()]);
        let middles: Vec<f64> = seen.iter().map(|&x| cluster_middle(&pcs[x])).collect();
        for cl in spaces {
            let cm = cluster_middle(&pcs[cl]);
            let own = bisect_right(&middles, cm);
            let inside = seen.iter().any(|&x| {
                let room = glyph_room(&pcs[x]);
                room.0 <= cm && cm <= room.1
            });
            let mut places: Vec<usize> = if 0 < own && own < seen.len() && !inside { vec![own] } else { vec![] };
            let (p, q) = neighbours[&pcs[cl][0].id()].clone();
            let mut stream: Option<usize> = None;
            let in_row = !p.is_empty() && !q.is_empty() && p.iter().chain(&q).all(|&x| index.contains_key(&pcs[x][0].id()));
            let (mut a, mut b): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
            if in_row {
                // the pieces of each word that stand together with the one beside the space: a word of stream can reach
                // over a gutter - »(١)« of a row's label and »٧/٤« in its last cell, without a space between them
                let together = |w: &[usize]| -> Vec<usize> {
                    let run = together_run(w, &index, &pcs);
                    let mut v: Vec<usize> = w.iter().copied().filter(|&x| run.contains(&index[&pcs[x][0].id()])).collect();
                    v.sort_by_key(|&x| index[&pcs[x][0].id()]);
                    v
                };
                let (p2, q2) = (together(&p), together(&q));
                a = p2.iter().map(|&x| index[&pcs[x][0].id()]).collect();
                b = q2.iter().map(|&x| index[&pcs[x][0].id()]).collect();
                a.sort();
                b.sort();
                if a.last().unwrap() + 1 == b[0] {
                    stream = Some(b[0]);
                } else if b.last().unwrap() + 1 == a[0] {
                    stream = Some(a[0]);
                }
                if let Some(s) = stream {
                    places.push(s);
                }
            }
            let (c0l, c0r) = (pcs[cl][0].r().l.unwrap(), pcs[cl][0].r().r.unwrap());
            if c0r > c0l && 0 < own && own < seen.len() && !inside {
                held[own].push(cl); // width in air
            } else if !in_row {
                held[seen.len()].push(cl);
            } else if places.is_empty() {
                // a space between words that stand on two lines joins the lines: it stands at the line's end, not where
                // the file draws it inside the line (»12 ,882« in an OCR layer)
                held[own].push(cl);
            } else {
                let mut ok: Vec<usize> = places.iter().copied().filter(|&k| space_shown(k, &seen, &pcs, row_set)).collect();
                if ok.is_empty() && stream.is_some() {
                    // a text layer can give a word's punctuation to the word beside it - »-"« and »החברה"« where the
                    // page has »- "החברה"«: where the page shows no space where stream has it, and stops, quotes,
                    // brackets stand beside it, it stands on the other side of them, where the page shows one inside
                    // that word - »0((« and »SVS(« where the page has »(SVS)) 0« - not inside a number: »(1,351)«
                    let s = stream.unwrap() as i64;
                    let span = (a[0].min(b[0]) as i64 + 1)..(*a.last().unwrap().max(b.last().unwrap()) as i64 + 1);
                    ok = vec![];
                    for (k0, step) in [(s - 1, -1i64), (s, 1)] {
                        // over the signs beside it, one by one
                        let (mut k, mut j) = (k0, s);
                        while 0 <= k && (k as usize) < seen.len() && !pcs[seen[k as usize]].iter().any(|ch| unicode::str_isalnum(ch.r().ch())) {
                            j += step;
                            if !span.contains(&j) {
                                break;
                            }
                            if space_shown(j as usize, &seen, &pcs, row_set) {
                                ok.push(j as usize);
                                break;
                            }
                            k += step;
                        }
                    }
                }
                if !ok.is_empty() && ok.iter().all(|&k| k == ok[0]) {
                    held[ok[0]].push(cl); // one place: it stands there, first
                } else if !ok.is_empty() {
                    choice.push((cl, ok, stream));
                }
            }
        }
        for (cl, ok, stream) in choice {
            // where stream has it, if no space stands there yet; else the airiest free
            let free: Vec<usize> = ok.iter().copied().filter(|&k| held[k].is_empty()).collect();
            let k = if stream.is_some_and(|s| free.contains(&s)) {
                stream.unwrap()
            } else if !free.is_empty() {
                py::max_by_key(free.into_iter(), |&k| air_before(k, &seen, &pcs)).unwrap()
            } else {
                *ok.last().unwrap()
            };
            held[k].push(cl);
        }
        let mut pieces: Vec<usize> = vec![];
        for k in 0..seen.len() + 1 {
            pieces.extend(held[k].iter().copied());
            if k < seen.len() {
                pieces.push(seen[k]);
            }
        }
        let mut parts: Vec<Vec<usize>> = vec![vec![]];
        let mut p: Option<usize> = None;
        for q in pieces {
            if drawn0(q) {
                if let Some(p) = p {
                    let h = py::max_of(pcs[p].iter().chain(&pcs[q]).map(|ch| glyph_height(&ch.r())));
                    if h > 0.0 && (glyph_room(&pcs[q]).0 - glyph_room(&pcs[p]).1) / h > WIDE * gap {
                        parts.push(vec![]);
                    }
                }
                p = Some(q);
            }
            parts.last_mut().unwrap().push(q);
        }
        let line = text_way(g.iter().map(|ch| bidi_kind(&ch.r())));
        // parts in a row written the same way - or without letters - are one text: a page's word gap measured on Hebrew
        // whose text layer sets a space inside its words is narrower than a word gap in English, and a Hebrew page's
        // title on a page read in a mirror came out word by word from the right
        // The gutter between two parts is air, also where the file writes no space in it: a space of its own stands there,
        // which no number reaches over - the years »2025 | 2025 | 2024« over three columns were put in order as one
        // number, read from the left, and 2024 stood over the column of 2025
        let mut texts: Vec<(Option<i64>, Vec<usize>)> = vec![];
        let mut gutters: HashSet<usize> = HashSet::default();
        for part in parts {
            let w = text_way(part.iter().flat_map(|&cl| pcs[cl].iter().map(|ch| bidi_kind(&ch.r()))));
            if let Some(last) = texts.last_mut().filter(|t| w.is_none() || t.0.is_none() || t.0 == w) {
                last.0 = if w.is_none() { last.0 } else { w };
                let end = *last.1.last().unwrap();
                if drawn_glyph(&pcs[end][0].r()) {
                    let edge = glyph_room(&pcs[end]).1;
                    let air = Glyph { c: Some(" ".into()), r#gen: Some(true), l: Some(edge), r: Some(edge), ..pcs[end][0].r().copy() };
                    pcs.push(vec![Rec::new(air)]);
                    last.1.push(pcs.len() - 1);
                }
                gutters.insert(*last.1.last().unwrap());
                last.1.extend(part);
            } else {
                texts.push((w, part));
            }
        }
        let drawn0 = |x: usize| drawn_glyph(&pcs[x][0].r());
        for (w, part) in texts.iter_mut() {
            let base = if w.is_none() && line.is_none() { mirror as i64 } else if w.is_none() { line.unwrap() } else { w.unwrap() };
            // a space between the groups of a number written in groups of three digits is the number's own separator
            // (UAX #9's CS), as a comma is: »36 000« is one number, not »000 36«, »6, 277«, »15 000/مم³« and »(1:10
            // 000)«: a group of one to three digits that the text before the space ends in, and one of three that the
            // text after it begins with - not a number's decimals: »١٧/٧ ١١٧/٧« are two values
            let mut kinds: Vec<&'static str> = part.iter().map(|&cl| bidi_class(&pcs[cl])).collect();
            for i in 1..part.len().saturating_sub(1) {
                if gutters.contains(&part[i]) {
                    kinds[i] = "WS";
                } else if !drawn0(part[i]) && ends_in_group(&token_at(i as i64 - 1, -1, part, &pcs))
                    && begins_with_group(&token_at(i as i64 + 1, 1, part, &pcs)) {
                    kinds[i] = "CS";
                }
            }
            // each piece's, in its place
            let blank: HashSet<usize> = (0..part.len()).filter(|&i| !drawn0(part[i])).collect();
            let stops: HashSet<usize> = (0..part.len()).filter(|&i| pcs[part[i]].iter().all(|ch| {
                matches!(unicode::category(first(ch.r().ch())), "Po" | "Pd")
            })).collect();
            let mut levels = bidi_levels(&kinds, base, &blank, &stops);
            for (&cl, &lv) in part.iter().zip(&levels) {
                for ch in &pcs[cl] {
                    level.insert(ch.id(), lv);
                }
            }
            let top = *levels.iter().max().unwrap();
            for k in (1..=top).rev() {
                let mut i = 0;
                while i < part.len() {
                    if levels[i] < k {
                        i += 1;
                        continue;
                    }
                    let mut j = i;
                    while j < part.len() && levels[j] >= k {
                        j += 1;
                    }
                    let run: Vec<G> = part[i..j].iter().flat_map(|&cl| pcs[cl].iter().cloned()).collect();
                    let (a, b) = glyph_room(&run);
                    for ch in &run {
                        reflect(&mut ch.w(), a, b);
                    }
                    part[i..j].reverse();
                    levels[i..j].reverse();
                    i = j;
                }
            }
            if mirror {
                let run: Vec<G> = part.iter().flat_map(|&cl| pcs[cl].iter().cloned()).collect();
                let (a, b) = glyph_room(&run);
                for ch in &run {
                    reflect(&mut ch.w(), a, b);
                }
            }
        }
        let mut parts: Vec<Vec<usize>> = texts.into_iter().map(|(_, part)| part).collect();
        if mirror {
            parts.reverse();
        }
        let order: Vec<G> = parts.iter().flat_map(|part| part.iter().flat_map(|&cl| pcs[cl].iter().cloned())).collect();
        brackets.push(order.iter().filter(|ch| other(ch.r().ch()).is_some()).cloned().collect());
        for (n, part) in parts.iter().enumerate() {
            for &cl in part {
                for ch in &pcs[cl] {
                    part_of.insert(ch.id(), n);
                }
            }
        }
        for ch in &order {
            let k = rank.len();
            rank.insert(ch.id(), k);
            row_of.insert(ch.id(), row_no);
        }
    }
    // where a line of pdfium's goes on to another line on the page, stream has a line break: the last word of one line
    // of an OCR layer and the first of the next were one word where the space between them stood at the line's other
    // end (»יכוללהשוות«). And where it goes over a gutter to another part of the line, a space: the last word of a cell
    // and the first of the cell beside it were one (»دقيقةأصغر«)
    let mut read: HashMap<usize, Vec<G>> = HashMap::default(); // by its place in stretches
    for (k, st) in stretches.iter().enumerate() {
        if let Stretch::Run(st) = st {
            if has_drawn(st) && st.iter().any(|ch| rank.contains_key(&ch.id())) {
                read.insert(k, broken_stretch(st, &rank, &at, &row_of, &part_of));
            }
        }
    }
    // a bracket opens before it closes: where every bracket of a line stands the other way round in the order it is
    // read, the text layer names the glyphs in the other order - by their shape, which a line from the right draws
    // mirrored (UAX #9's rule L4), where it is read from the right: »البند 3) ب (من« is »البند 3 (ب) من«, while the
    // italic line under it names its glyphs by their character - and each is the other. A font names its glyphs one
    // way, so a bracket whose line does not close it - a bracket that opens on one line and closes on the next - is
    // named the way the font names its brackets elsewhere on the page, where it stands in a line from the right
    let mut shape: HashMap<Option<usize>, i64> = HashMap::default();
    let mut char_: HashMap<Option<usize>, i64> = HashMap::default();
    let mut open_: Vec<G> = vec![];
    for bs in &brackets {
        let right: Vec<G> = bs.iter().filter(|ch| level[&ch.id()] % 2 != 0).cloned().collect();
        let cs: Vec<String> = bs.iter().map(|ch| ch.r().ch().to_string()).collect();
        let others: Vec<String> = cs.iter().map(|c| other(c).unwrap().to_string()).collect();
        if !brackets_open(&cs) && brackets_open(&others) {
            for (ch, o) in bs.iter().zip(others) {
                ch.w().c = Some(o);
            }
            for ch in &right {
                *shape.entry(ch.r().face).or_default() += 1;
            }
        } else if brackets_open(&cs) {
            for ch in &right {
                *char_.entry(ch.r().face).or_default() += 1;
            }
        } else {
            open_.extend(right);
        }
    }
    for ch in &open_ {
        let f = ch.r().face;
        if shape.get(&f).copied().unwrap_or(0) > char_.get(&f).copied().unwrap_or(0) {
            let o = other(ch.r().ch()).unwrap();
            ch.w().c = Some(o.to_string());
        }
    }
    let mut out: Vec<G> = vec![];
    for (k, st) in stretches.into_iter().enumerate() {
        match st {
            Stretch::Run(st) => out.extend(read.remove(&k).unwrap_or(st)),
            Stretch::One(ch) => out.push(ch),
        }
    }
    if mirror {
        for ch in &out {
            let mut c = ch.w();
            if c.l.is_some() {
                reflect(&mut c, 0.0, 0.0);
            }
        }
    }
    out
}

pub fn height_ratio(cs: &[G]) -> f64 {
    py::median(cs.iter().map(|c| {
        let c = c.r();
        c.lh.unwrap() / (c.lr.unwrap() - c.ll.unwrap())
    }))
}

/// The combining mark a spacing accent stands for, by Unicode: its compatibility decomposition is a space and the
/// mark (»´« ACUTE ACCENT is U+0020 U+0301), or, for an accent without one (»ˆ«, »ˇ«, »`«), the mark's name is
/// COMBINING and its own (»ˆ« MODIFIER LETTER CIRCUMFLEX ACCENT, U+0302 COMBINING CIRCUMFLEX ACCENT); a glyph that is a
/// combining mark is its own (TeX's negation slash, U+0338, glyph_char). None for every other glyph: a letter is no
/// accent, though Unicode has COMBINING LATIN SMALL LETTER H.
pub fn combining_mark(c: &str) -> Option<char> {
    // a ligature named by its letters (glyph_char) is no accent
    if py::len(c) != 1 {
        return None;
    }
    let c = first(c);
    if unicode::combining(c) != 0 {
        return Some(c);
    }
    let d: Vec<&str> = unicode::decomposition(c).split_whitespace().collect();
    if d.len() == 3 && d[0] == "<compat>" && d[1] == "0020" {
        if let Some(m) = u32::from_str_radix(d[2], 16).ok().and_then(char::from_u32) {
            if unicode::combining(m) != 0 {
                return Some(m);
            }
        }
    }
    if !matches!(unicode::category(c), "Sk" | "Lm") {
        return None;
    }
    let name = unicode::name_or(c, "");
    let m = unicode::lookup(&format!("COMBINING {}", name.strip_prefix("MODIFIER LETTER ").unwrap_or(&name)))?;
    if unicode::combining(m) != 0 { Some(m) } else { None }
}

/// Unicode's combining classes: a mark above the letter; attached below or below it; drawn through it
pub const ABOVE: [u8; 1] = [230];
pub const BELOW: [u8; 2] = [202, 220];
pub const OVERLAY: [u8; 1] = [1];

/// An accent the file draws as a glyph of its own on a letter is part of that letter: the letter gets the accent's
/// combining mark (combining_mark), composed where Unicode has the letter composed (»a« and »´« are »á«), and the
/// accent's glyph leaves the stream. That is how a viewer copies it. TeX sets accents this way - every accent on a
/// capital, and in some files every accent - and pdfium gives the glyph where the file draws it: right after the
/// letter, after the word (»Dollar´«, where it stood as »´ 2« on a line of its own over »Piotr Dollar«), or at the end
/// of the line, 80 glyphs on. So the letter is found from where the accent stands: the middle of its glyph stands over
/// the letter's glyph, its baseline in the letter's slice (in_slice: it is set on the letter's line), its glyph is
/// lower than the letter's, and it stands above the letter's middle, or below it for a mark below (the cedilla, the
/// ogonek). A glyph in a font without usable metrics has a box as large as any other (199 pt at size 1 in 3.3.1
/// Invitationer, where codes without a ToUnicode come out as »^« and »`«), and a box like that is no mark on a letter.
/// An i without its dot with a mark above is the i, for the mark stands where the dot was (»Garc´ıa«). Measured over
/// the test documents: every accent over a letter has its baseline 0.00-0.28 of the letter's band from the letter's,
/// and its glyph is at most 0.43 of the letter's height; every other accent glyph stands beside the letters (an
/// apostrophe: »It´s«, »l`Arana«, »kN/m^2«) or 0.86 band or more from the letter it stands over, on another line.
///
/// A mark drawn through a glyph (OVERLAY: TeX's negation slash, drawn before the glyph it strikes, »6=« in the text
/// layer) is that glyph's, whatever the glyph: the glyph whose box holds the mark's middle and whose height its own
/// overlaps, on its baseline or in its slice, and Unicode composes them (»=« and the slash are »≠«, »∈« and the slash
/// »∉«).
pub fn marks_on_letters(chars: Vec<G>) -> Vec<G> {
    fn slot(c: &Glyph) -> Slot {
        Slot { y: c.oy.unwrap(), lh: c.lh.unwrap(), degrees: c.a() }
    }
    // the glyph's character as its name says it (named_char)
    fn shown(c: &Glyph) -> String {
        c.shown.clone().unwrap_or_else(|| c.ch().to_string())
    }
    // The glyph c with the mark m of the glyph ch, as it is written (shown): the layout reads the letter as it was, for
    // a mark that Unicode has no letter composed with stands beside it as a character of its own, which is no letter.
    // The letter keeps its own box: grown to hold its mark, the letters of a display formula fall into other lines and
    // rows - a formula read as a table, its marks lost - though a subscript with a hat then leaves its line (»G« with
    // »d̂« under it).
    fn mark(c: &G, m: char) {
        let mut base = shown(&c.r());
        // a long mark drawn in pieces is one mark (an arrow over »AB«)
        if base.contains(m) {
            return;
        }
        let b0 = first(&base);
        if ABOVE.contains(&unicode::combining(m)) && unicode::name_or(b0, "").contains("DOTLESS ") {
            if let Some(l) = unicode::lookup(&unicode::name_or(b0, "").replace("DOTLESS ", "")) {
                base = format!("{}{}", l, &base[b0.len_utf8()..]);
            }
        }
        base.push(m);
        c.w().shown = Some(unicode::normalize("NFC", &base));
    }
    let glyphs: Vec<G> = chars.iter().filter(|g| {
        let c = g.r();
        c.lh.is_some() && !space(&c) && c.r.unwrap() > c.l.unwrap() && c.t.unwrap() > c.b.unwrap()
    }).cloned().collect();
    let letters: Vec<G> = glyphs.iter().filter(|g| unicode::str_isalpha(&shown(&g.r()))).cloned().collect();
    let mut gone: HashSet<usize> = HashSet::default();
    let accents: Vec<(usize, G, Option<char>)> = chars.iter().enumerate().filter(|(_, g)| g.r().lh.is_some())
        .map(|(k, g)| (k, g.clone(), combining_mark(&shown(&g.r())))).collect();
    for (k, chg, m) in accents {
        let Some(m) = m else { continue };
        let ch = chg.r().clone();
        let (cl, cb, cr, ct) = ch.bx();
        let mid = (cl + cr) / 2.0;
        let cm = unicode::combining(m);
        if OVERLAY.contains(&cm) {
            let on: Vec<G> = glyphs.iter().filter(|g| {
                let c = g.r();
                let (l, b, r, t) = c.bx();
                c.id != ch.id && l <= mid && mid <= r && c.is_hidden() == ch.is_hidden()
                    && (c.oy == ch.oy || in_slice(&slot(&c), &slot(&ch), SLICE_REACH)) && overlaps(b, t, cb, ct)
                    && unicode::combining(first(&shown(&c))) == 0
            }).cloned().collect();
            if on.is_empty() {
                continue;
            }
            let c = py::min_by_key(on.into_iter(), |g| {
                let (l, _, r, _) = g.r().bx();
                ((l + r) / 2.0 - mid).abs()
            }).unwrap();
            mark(&c, m);
            gone.insert(k);
            continue;
        }
        let above = ABOVE.contains(&cm);
        let mark_script = unicode::name_or(m, "?");
        if RTL_SCRIPTS.contains(&mark_script.split_whitespace().next().unwrap_or(""))
            && !ABOVE.contains(&cm) && !BELOW.contains(&cm) && !OVERLAY.contains(&cm) {
            // a point or a vowel mark of a script written from the right is above or below its letter as it stands: a
            // file can give it apart from its letter, between other words (»يُعد« with its damma after a mark of
            // another word), and where it stood it cut words and lines apart and its ink need not stand with its middle
            // over the letter: the tanwin of »نيابةً« reaches 0.4 pt over the »ة« it is set on
            let under: Vec<G> = letters.iter().filter(|g| {
                let c = g.r();
                let (l, b, r, t) = c.bx();
                overlaps(l, r, cl, cr) && c.is_hidden() == ch.is_hidden()
                    && (c.oy == ch.oy || in_slice(&slot(&c), &slot(&ch), SLICE_REACH)) && ct - cb < t - b
            }).cloned().collect();
            if under.is_empty() {
                continue;
            }
            // How far the mark stands from the letter, over or under it, and how little of its ink is over it.
            let apart = |g: &G| {
                let (l, b, r, t) = g.r().bx();
                let over = (cb + ct) / 2.0 >= (b + t) / 2.0;
                (if over { cb - t } else { b - ct }, -(py::min(r, cr) - py::max(l, cl)))
            };
            let c = py::min_by_key(under.into_iter(), apart).unwrap();
            mark(&c, m);
            gone.insert(k);
            continue;
        } else if !above && !BELOW.contains(&cm) {
            continue;
        }
        let on: Vec<G> = letters.iter().filter(|g| {
            let c = g.r();
            let (l, b, r, t) = c.bx();
            l <= mid && mid <= r && c.is_hidden() == ch.is_hidden() && in_slice(&slot(&c), &slot(&ch), SLICE_REACH)
                && ct - cb < t - b && if above { cb >= (b + t) / 2.0 } else { ct <= (b + t) / 2.0 }
        }).cloned().collect();
        if on.is_empty() {
            continue;
        }
        let c = py::min_by_key(on.into_iter(), |g| {
            let (_, b, _, t) = g.r().bx();
            if above { cb - t } else { b - ct }
        }).unwrap();
        mark(&c, m);
        gone.insert(k);
    }
    // a space pdfium generated beside the accent was made for the accent's place, out of the line's flow (»Ga ¨ el«,
    // »Fl ´ oge«): it is no word gap of its own, and it is judged as a line break pdfium has put inside a word - by the
    // air between the glyphs on each side of it (boundaries_of). So is a space without width that a file sets beside a
    // point of a script written from the right, where it draws the point apart from its letter (»تصو« · »َ« · »رة«);
    // and judged by the air, a point stream gives between two words leaves them two (»سالبيوتامول ِ بخاخ«)
    fn rtl(c: &Glyph) -> bool {
        let s = shown(c);
        let c0 = s.chars().next().unwrap_or('?');
        RTL_SCRIPTS.contains(&unicode::name_or(c0, "?").split_whitespace().next().unwrap_or(""))
    }
    for &k in &gone {
        for step in [-1i64, 1] {
            let mut j = k as i64 + step;
            while j >= 0 && gone.contains(&(j as usize)) {
                j += step;
            }
            if 0 <= j && (j as usize) < chars.len() {
                let hit = {
                    let c = chars[j as usize].r();
                    c.ch() == " " && (yes(c.r#gen) || rtl(&chars[k].r()) && c.r.unwrap() <= c.l.unwrap())
                };
                if hit {
                    chars[j as usize].w().accent = Some(true);
                }
            }
        }
    }
    chars.into_iter().enumerate().filter(|(k, _)| !gone.contains(k)).map(|(_, ch)| ch).collect()
}

/// The glyphs turned into the page's reading frame: the glyphs; the reading direction; whether the page is read
/// down its columns, whether its lines down the page are read from the left, whether its lines are written from the
/// right, and whether it is read in a mirror.
pub fn reading_frame(chars: Vec<G>, tp: &TextPage) -> (Vec<G>, f64, bool, bool, bool, bool) {
    // the page's reading direction: if the page is rotated, each glyph is rotated into the text's frame, and the angle
    // is the glyph's angle against that frame - a glyph's angle is its line's, where the line runs down the page with
    // its glyphs upright in it (down_the_page)
    let mut chars = down_the_page(chars);
    let mut direction = reading_direction(&chars);
    let set_glyphs: Vec<&G> = chars.iter().filter(|g| {
        let ch = g.r();
        ch.l.is_some() && !space(&ch)
    }).collect();
    // the page is read down its columns
    let read_down = 2 * set_glyphs.iter().filter(|g| g.r().upright.is_some()).count() > set_glyphs.len();
    if read_down {
        chars = alone_down(chars, direction);
    }
    // lines down the page that are read from the left, each to the right of the one before (from_the_left), stand
    // each over the one before in their frame: they are read in the mirror of the frame turned half round, where each
    // stands under the one before - where they run down the page as it is shown (its /Rotate turns it clockwise)
    let left = angle(direction - tp.page.rotation() as f64) == -90.0 && from_the_left(&chars);
    if left {
        direction = angle(direction + 180.0);
    }
    for g in &chars {
        let mut ch = g.w();
        if ch.l.is_none() {
            continue;
        }
        if direction != 0.0 {
            let (l, b, r, t) = rotate_box(ch.bx(), direction);
            (ch.l, ch.b, ch.r, ch.t) = (Some(l), Some(b), Some(r), Some(t));
            let (ox, oy) = rotate1(ch.ox.unwrap(), ch.oy.unwrap(), direction);
            (ch.ox, ch.oy) = (Some(ox), Some(oy));
            ch.lk = Some(rotate_box(ch.lk(), direction));
            ch.a = Some(angle(ch.a() - direction));
        }
        if left {
            reflect(&mut ch, 0.0, 0.0);
            ch.a = Some(angle(180.0 - ch.a()));
        }
    }
    // lines written from the right are read from the left, and a page written from the right in a mirror
    // (read_in_mirror)
    for g in &chars {
        let mut ch = g.w();
        if ch.l.is_none() {
            continue;
        }
        let lk = ch.lk();
        (ch.ll, ch.lr, ch.lh) = (Some(lk.0), Some(lk.2), Some(lk.3 - lk.1));
    }
    // the glyph's height is the loose box's, the font's own measure - but a math font has a box that must hold large
    // operators: Cambria Math's is 50.9 pt high at 9.1 pt, where Verdana's is 11.1, and a word in it in the middle of a
    // sentence became a boundary by size. If a font's box is more than WIDE times as high relative to its glyphs' width
    // (the loose box's, the glyph's advance) as the page's fonts are, it gets the page's ratio. Measured: Cambria Math
    // 4.5-4.8 times the page's, every other font on six pages with math under 1.8. Rotated glyphs are left out: their
    // box stands on end
    let ink: Vec<G> = chars.iter().filter(|g| {
        let c = g.r();
        c.lh.is_some() && !space(&c) && c.lr.unwrap() > c.ll.unwrap() && c.lh.unwrap() > 0.0 && !truthy(c.a)
    }).cloned().collect();
    if !ink.is_empty() {
        let page_ratio = height_ratio(&ink);
        let mut faces: IndexMap<Option<String>, Vec<G>> = IndexMap::default();
        for c in &ink {
            faces.entry(c.r().font.clone()).or_default().push(c.clone());
        }
        for (name, cs) in &faces {
            let f = height_ratio(cs);
            if f > WIDE * page_ratio {
                for c in &chars {
                    let mut c = c.w();
                    if c.lh.is_some() && c.font == *name {
                        c.lh = Some(c.lh.unwrap() * (page_ratio / f));
                    }
                }
            }
        }
    }
    let chars = marks_on_letters(chars);
    foreign_letters(&chars);
    unordered_fonts(&chars);
    let right = written_from_the_right(&chars);
    let mut mirror = right && from_the_right(&chars) && !left;
    let mut chars = chars;
    if right {
        chars = read_in_mirror(chars, mirror);
        for g in &chars {
            let mut ch = g.w();
            if ch.l.is_some() {
                let lk = ch.lk();
                (ch.ll, ch.lr) = (Some(lk.0), Some(lk.2));
            }
        }
    }
    mirror = mirror || left;
    (chars, direction, read_down, left, right, mirror)
}
