//! The things on the page that stand on no line (step 10): the images (images_of) and the drawings that are no
//! figure (drawings_of), placed in the reading order (place_of); and the hidden text - as pieces (Hidden,
//! hidden_pieces), in its line where geometry and stream agree (hidden_places), or a section of its own
//! (hidden_sections).
use crate::blocks::Blk;
use crate::charts::inside;
use crate::drawing::{tiles, Drawing, MARK_SIZE};
use crate::geometry::{overlaps, EDGE_NOISE};
use crate::hidden::{Ways, OFFPAGE};
use crate::layout::{in_slice_w, largest, runs_of, Bx, Ln, Wd, Word};
use crate::parts::{BoxEdges, Part};
use crate::py;
use crate::read::Picture;
use crate::records::{identical, W};
use crate::tables::span_of;
use crate::writer::{hidden_html, text_of, HiddenText};
use crate::maps::IndexMap;
use crate::maps::{HashMap, HashSet};

type K4 = (f64, f64, f64, f64);
type Grid<'a> = &'a dyn Fn(f64, f64, f64, f64) -> (i64, i64, i64, i64);

/// (10) The images and their place in the reading order: [(index in parts, box, inside)]. An image is any image on the
/// page but one that is a drawn bullet (drawn_bullets, written •) - a small one too, which can be a sign: the rings
/// that mark the impacts along the value chain - and images that touch each other within a glyph height are one (a
/// figure in tiles). An image that stands in a figure (its frame) stands in the figure's region (inside: the index is
/// the figure's): the 19 strips of the gradient behind a table drawn as a figure, which had no mark. An image that
/// covers the page (ground, drawing_of) is one too, but it is the ground the others stand on, not a tile of them: the
/// four portraits on the photo behind the page are four images on it. It stands under all of the page, so it stands
/// first, not between the parts its box begins among (the photo whose top is a sixth down the page, between the page
/// numbers of the table of contents). Any other image stands before the first part in the reading order that begins
/// below the image's top and overlaps it in width, otherwise after the last one that overlaps it, otherwise last. An
/// image is not a block in the layout: as a block without text, the images in the poster's panels moved the reading
/// order (figures_of). An image in a picture - a figure where nothing is drawn but images, whose text is the parts
/// start to end (pictures: [(start, end, frame)], read_page) - stands among the picture's parts the same way.
pub fn images_of(drawing: &Drawing, h: f64, parts: &[Part], pictures: &[Picture]) -> Vec<(usize, K4, bool)> {
    let shown: Vec<K4> = drawing.images.iter().copied().filter(|b| !drawing.bullets.contains(b)).collect();
    let out: Vec<K4> = tiles(&shown, h, &drawing.horizontals, &drawing.verticals).into_iter().filter(|b| !drawing.inline.contains(b)).collect();
    let frames: Vec<(usize, K4)> = parts.iter().enumerate().filter_map(|(n, d)| d.block().and_then(|b| b.r().frame).map(|f| (n, f))).collect();
    let span: Vec<K4> = parts.iter().map(span_of).collect();
    let place = |b: K4| match frames.iter().find(|(_, r)| inside(b, *r, h)) {
        None => (place_of(b, &span, pictures, h), b, false),
        Some(&(n, _)) => (n, b, true),
    };
    let mut res: Vec<(usize, K4, bool)> = tiles(&drawing.ground, h, &drawing.horizontals, &drawing.verticals).into_iter().map(|b| (0, b, false)).collect();
    res.extend(py::sorted_by_key(out, |b| -b.3).into_iter().map(place));
    res
}

/// (10) The images the page does not show (Drawing.hidden_images), each with its place in the reading order, its box
/// and as it is written: <img hidden data-hidden="ways" data-sha256="…">, with no box - a box says where an image is
/// seen, and it is seen nowhere. Images hidden in the same ways that touch each other are one, as shown images are
/// (tiles), naming each image once, in the order the page draws them: the thousands of tiles of a cover's pattern, each
/// laid over by the next. One stands where an image with its box would stand (place_of), one off the page last on it.
pub fn hidden_images_of(drawing: &Drawing, h: f64, parts: &[Part], pictures: &[Picture]) -> Vec<(usize, K4, crate::writer::Image)> {
    let span: Vec<K4> = parts.iter().map(span_of).collect();
    let mut kinds: Vec<crate::hidden::Ways> = vec![];
    for (_, _, w) in &drawing.hidden_images {
        if !kinds.contains(w) {
            kinds.push(*w);
        }
    }
    let mut out = vec![];
    for ways in kinds {
        let of: Vec<&(K4, String, crate::hidden::Ways)> = drawing.hidden_images.iter().filter(|x| x.2 == ways).collect();
        let boxes: Vec<K4> = of.iter().map(|x| x.0).collect();
        for b in crate::drawing::tiles(&boxes, h, &drawing.horizontals, &drawing.verticals) {
            let within = |k: &K4| b.0 - 1e-6 <= k.0 && k.2 <= b.2 + 1e-6 && b.1 - 1e-6 <= k.1 && k.3 <= b.3 + 1e-6;
            let mut sha256: Vec<String> = vec![];
            for (k, s, _) in &of {
                if within(k) && !sha256.contains(s) {
                    sha256.push(s.clone());
                }
            }
            let n = if ways.has(crate::hidden::OFFPAGE) { parts.len() } else { place_of(b, &span, pictures, h) };
            out.push((n, b, crate::writer::Image { box_: None, sha256, hidden: ways.names().join("+"), alt: None }));
        }
    }
    out
}

/// (10) The boxes and the fields nothing is typed in of a form that stand on no line (Drawing.fields, fields_in_lines),
/// each with its place in the reading order, as an image on no line has (place_of): [(index in parts, its field's box,
/// what it writes)], from the top of the page down and from the left. One that stands in a table's cell is written in
/// the cell, as an image is (write, in_cells).
pub fn empty_fields_of(drawing: &Drawing, h: f64, parts: &[Part], pictures: &[Picture]) -> Vec<(usize, K4, String)> {
    let span: Vec<K4> = parts.iter().map(span_of).collect();
    py::sorted_by_key(drawing.fields.clone(), |(b, _)| (-b.3, b.0)).into_iter().map(|(b, t)| (place_of(b, &span, pictures, h), b, t)).collect()
}

/// The place in the reading order - the index of the part it stands before - of a thing on the page that stands on
/// no line, by its box b (l, b, r, t): before the first part in the reading order that begins below its top and
/// overlaps it in width, otherwise after the last one that overlaps it, otherwise last; in a picture among the
/// picture's parts (images_of). span: the parts' extents (span_of).
pub fn place_of(b: K4, span: &[K4], pictures: &[Picture], h: f64) -> usize {
    let (lo, hi) = pictures.iter().find(|(_, _, r)| inside(b, r.unwrap(), h)).map(|&(a, z, _)| (a, z)).unwrap_or((0, span.len()));
    let over: Vec<usize> = (lo..hi).filter(|&i| overlaps(span[i].0, span[i].2, b.0, b.2)).collect();
    over.iter().copied().find(|&i| span[i].3 <= b.3).unwrap_or(if let Some(&l) = over.last() { l + 1 } else { hi })
}

/// A part's boxes: a block's, a row's cells', a table's cells'.
pub fn boxes_in(d: &Part) -> Vec<Bx> {
    match d {
        Part::Block(b) => b.r().boxes.clone(),
        Part::Row(r) => r.r().cells.iter().flat_map(|c| c.r().boxes.clone()).collect(),
        Part::Table(t) => {
            let t = t.r();
            let mut cells: Vec<Blk> = t.rows.iter().flat_map(|r| r.r().cells.clone()).collect();
            if let Some(slots) = &t.slots {
                cells.extend(slots.iter().flat_map(|row| row.iter().filter_map(|c| c.cell().cloned())));
            }
            let mut seen: HashSet<u64> = HashSet::default();
            let mut out = vec![];
            for c in cells {
                for b in c.r().boxes.iter() {
                    if seen.insert(b.id()) {
                        out.push(b.clone());
                    }
                }
            }
            out
        }
    }
}

/// The word's glyphs' box (l, b, r, t), from step 1 - or its advance and line height where it has none.
pub fn glyphs(w: &Word) -> K4 {
    w.raw.as_ref().and_then(|r| r.r().box_).unwrap_or((w.x, w.y, w.r, w.y + w.lh))
}

/// (10) The drawings that are no figure, and their place in the reading order: [(index in parts, box)]. A drawing - a
/// path that is no box and no rule (drawing_of: curves), and holds no word unless it is an open slanted line, as a
/// figure's mark (figures_of) - that stands in no figure is a region without words: text drawn as outlines, with no
/// text layer under it, the icons and dots on a map that say which ingredient's yield goes up or down, a logo. It had
/// no sign, and the page said nothing was there. Drawn pieces that touch each other within a glyph height are one
/// drawing, as a figure's marks are - with the shapes without a word that they touch: a glyph drawn as a rectangle or
/// along its own edge (»l«, »I«, »W« in »Raw material sourcing«). Not a shape that holds pieces of the drawing: that is
/// its ground, a panel or a tile behind it, and the drawing is what stands on it. Nor a piece whose middle lies on a
/// word's glyphs: it is the word's own drawing, an outline or a shadow drawn with the text (in the text layer and drawn
/// again as outlines). And a drawing does not reach over a word of the text layer: the text stands on its own, and
/// pieces are not joined where their box would hold one - the wrench beside »détection«, South America and the dot by
/// the label »Port Arthur«, the decorations and icons around a page of text. A drawing no larger than a bullet
/// (MARK_SIZE glyph heights each way) is none. The words are the parts', the turned text's among them (turned_blocks):
/// the axis labels turned on their side under the bars of a chart. A drawing inside an image (not the page's ground) is
/// seen with the image: a logo on a photo. It stands where an image would (place_of). A path in the paper's colour on a
/// field of another is drawn too (reversed): the white logo on the dark band at the foot of a poster, which had no
/// mark; a white panel that holds the text is its ground, not a drawing.
pub fn drawings_of(drawing: &Drawing, h: f64, parts: &[Part], pictures: &[Picture]) -> Vec<(usize, K4)> {
    let text: Vec<Wd> = parts.iter().flat_map(|d| boxes_in(d).into_iter().flat_map(|b| b.r().words.clone()).collect::<Vec<_>>()).collect();
    let words: Vec<K4> = text.iter().map(|w| glyphs(&w.r())).collect();
    let centres: Vec<(f64, f64)> = words.iter().map(|g| ((g.0 + g.2) / 2.0, (g.1 + g.3) / 2.0)).collect();
    let holds = |m: K4| centres.iter().any(|&(x, y)| m.0 <= x && x <= m.2 && m.1 <= y && y <= m.3);
    let mut frames: Vec<K4> = parts.iter().filter_map(|d| d.block().and_then(|b| b.r().frame)).collect();
    frames.extend(pictures.iter().map(|p| p.2.unwrap()));
    let images = tiles(&drawing.images, h, &drawing.horizontals, &drawing.verticals);
    let on_word = |k: K4| words.iter().any(|g| g.0 <= (k.0 + k.2) / 2.0 && (k.0 + k.2) / 2.0 <= g.2 && g.1 <= (k.1 + k.3) / 2.0 && (k.1 + k.3) / 2.0 <= g.3);
    // in a figure, an image or a word
    let seen = |k: K4| frames.iter().chain(&images).any(|f| inside(k, *f, h)) || on_word(k);
    let curves: Vec<K4> = drawing.curves.iter().copied().chain(drawing.reversed.iter().map(|k| (k.0, k.1, k.2, k.3, false, None, false)))
        .filter(|c| (c.4 || !holds((c.0, c.1, c.2, c.3))) && !seen((c.0, c.1, c.2, c.3))).map(|c| (c.0, c.1, c.2, c.3)).collect();
    if curves.is_empty() {
        return vec![];
    }
    let ground = |k: K4| curves.iter().any(|c| *c != k && k.0 <= (c.0 + c.2) / 2.0 && (c.0 + c.2) / 2.0 <= k.2 && k.1 <= (c.1 + c.3) / 2.0 && (c.1 + c.3) / 2.0 <= k.3);
    let shapes: Vec<K4> = drawing.shapes.iter().copied().filter(|&k| !holds(k) && !ground(k) && !seen(k)).collect();
    let span: Vec<K4> = parts.iter().map(span_of).collect();
    let mut out: Vec<K4> = vec![];
    // tiles, but only where the joined box holds no word
    for &b0 in curves.iter().chain(&shapes) {
        let mut b = b0;
        let mut grown = true;
        while grown {
            grown = false;
            for k in out.clone() {
                if b.0 - h < k.2 && k.0 - h < b.2 && b.1 - h < k.3 && k.1 - h < b.3 {
                    let u = (py::min(b.0, k.0), py::min(b.1, k.1), py::max(b.2, k.2), py::max(b.3, k.3));
                    if holds(u) && u != b && u != k {
                        continue;
                    }
                    b = u;
                    let p = out.iter().position(|x| *x == k).unwrap();
                    out.remove(p);
                    grown = true;
                }
            }
        }
        out.push(b);
    }
    let kept: Vec<K4> = out.iter().copied().filter(|k| !out.iter().any(|j| j != k && j.0 <= k.0 && j.1 <= k.1 && k.2 <= j.2 && k.3 <= j.3)).collect();
    py::sorted_by_key(kept, |k| -k.3).into_iter()
        .filter(|k| (k.2 - k.0 > MARK_SIZE * h || k.3 - k.1 > MARK_SIZE * h) && curves.iter().any(|c| k.0 <= c.0 && k.1 <= c.1 && c.2 <= k.2 && c.3 <= k.3))
        .map(|k| (place_of(k, &span, pictures, h), k)).collect()
}

/// The drawn marks no larger than a bullet (MARK_SIZE glyph heights each way, and at least 0.15 of one, as
/// drawn_bullets measures them) that are nothing else: a drawing (curves) or a fill that paints less than its box - its
/// ground has a shape with a side neither horizontal nor vertical, a triangle, a dot (ground_of) - that holds no word,
/// stands in no figure, image or drawing (drawings) and on no word's glyphs, with the marks it overlaps - pieces of one
/// mark - as one, still no larger than a bullet. A box painted full is no mark, as it is no drawing (drawings_of), nor
/// are boxes side by side: the squares a QR code is drawn in were 171 marks in the cells beside it, the two bars of a
/// double rule drawn in pieces, row by row, 31 at the cells' edges. A drawing no larger than a bullet is none on the
/// page (drawings_of): such a mark is written only where it stands in a table's cell (write, in_cells), as a region
/// without words - what the cell holds: the filled triangle a timetable draws where a bus passes a stop without
/// stopping, in 130 cells with no text. What it means is not read - it is no glyph.
pub fn marks_of(drawing: &Drawing, h: f64, parts: &[Part], pictures: &[Picture], drawings: &[(usize, K4)]) -> Vec<K4> {
    let small = |k: K4| {
        let (w, t) = (k.2 - k.0, k.3 - k.1);
        0.15 * h <= w && w <= MARK_SIZE * h && 0.15 * h <= t && t <= MARK_SIZE * h
    };
    let key = |k: K4| (k.0.to_bits(), k.1.to_bits(), k.2.to_bits(), k.3.to_bits());
    // a shape with a side that is neither horizontal nor vertical: boxes side by side, each drawn along the page's
    // axes, are boxes
    let slanted = |shape: &crate::drawing::Shape| shape.iter().any(|(polys, _)| polys.iter().any(|p| {
        (0..p.len()).any(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let (dx, dy) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
            py::min(dx, dy) > 0.01 * py::max(dx, dy)
        })
    }));
    let drawn: HashSet<(u64, u64, u64, u64)> = drawing.curves.iter().map(|c| key((c.0, c.1, c.2, c.3)))
        .chain(drawing.grounds.iter().filter(|g| slanted(&g.5)).map(|g| key((g.0, g.1, g.2, g.3)))).collect();
    let candidates: Vec<K4> = drawing.shapes.iter().copied().filter(|&k| small(k) && drawn.contains(&key(k))).collect();
    if candidates.is_empty() {
        return vec![];
    }
    let text: Vec<Wd> = parts.iter().flat_map(|d| boxes_in(d).into_iter().flat_map(|b| b.r().words.clone()).collect::<Vec<_>>()).collect();
    let words: Vec<K4> = text.iter().map(|w| glyphs(&w.r())).collect();
    let holds = |m: K4| words.iter().any(|g| { let (x, y) = ((g.0 + g.2) / 2.0, (g.1 + g.3) / 2.0); m.0 <= x && x <= m.2 && m.1 <= y && y <= m.3 });
    let on_word = |k: K4| words.iter().any(|g| g.0 <= (k.0 + k.2) / 2.0 && (k.0 + k.2) / 2.0 <= g.2 && g.1 <= (k.1 + k.3) / 2.0 && (k.1 + k.3) / 2.0 <= g.3);
    let mut frames: Vec<K4> = parts.iter().filter_map(|d| d.block().and_then(|b| b.r().frame)).collect();
    frames.extend(pictures.iter().map(|p| p.2.unwrap()));
    frames.extend(tiles(&drawing.images, h, &drawing.horizontals, &drawing.verticals));
    frames.extend(drawings.iter().map(|d| d.1));
    let seen = |k: K4| frames.iter().any(|f| inside(k, *f, 0.0)) || on_word(k);
    // the pieces that overlap are one mark
    let mut out: Vec<K4> = vec![];
    for b0 in candidates {
        let mut b = b0;
        let mut grown = true;
        while grown {
            grown = false;
            for k in out.clone() {
                if overlaps(b.0, b.2, k.0, k.2) && overlaps(b.1, b.3, k.1, k.3) {
                    b = (py::min(b.0, k.0), py::min(b.1, k.1), py::max(b.2, k.2), py::max(b.3, k.3));
                    let p = out.iter().position(|x| *x == k).unwrap();
                    out.remove(p);
                    grown = true;
                }
            }
        }
        out.push(b);
    }
    out.into_iter().filter(|&k| small(k) && !holds(k) && !seen(k)).collect()
}

/// The fields of marks: the drawn marks no larger than a bullet (marks_of) that stand in rows and columns, in no table,
/// are one drawing - what they say is where they stand and how many there are, and it is seen on the page, not read:
/// the answers of a chart drawn as dots, one dot for each answer, 25 to a cell, which were not on the page at all. Two
/// marks stand in one row when their middles' heights differ by no more than the noise (EDGE_NOISE glyph heights), in
/// one column when their middles' places across do, and they are of one field when they stand in one row or one column
/// with no word, image or drawing between them: the decimal points of the axes' numbers beside four plots, each an
/// image, are no field. A field has two rows that share two columns, fields that overlap are one, and its box holds no
/// word and is larger than a bullet (MARK_SIZE glyph heights), as a drawing is (drawings_of). A field among a part's
/// text is the part's: the grid of dots in a figure that is read as a region with its labels. A mark in a table is the
/// table's, written in its cell (marks_of): the triangles of a timetable where a bus does not stop stand in rows and
/// columns too. The other things the field is drawn with, no larger than a bullet each - the dashes among the dots -
/// are in its box. It stands where an image would (place_of).
pub fn fields_of(drawing: &Drawing, h: f64, parts: &[Part], pictures: &[Picture], marks: &[K4], drawings: &[(usize, K4)]) -> Vec<(usize, K4)> {
    let tables: Vec<K4> = parts.iter().filter(|d| matches!(d, Part::Table(_))).map(span_of).collect();
    let mid = |k: K4| ((k.0 + k.2) / 2.0, (k.1 + k.3) / 2.0);
    let free: Vec<K4> = marks.iter().copied().filter(|&k| {
        let (x, y) = mid(k);
        !tables.iter().any(|t| t.0 <= x && x <= t.2 && t.1 <= y && y <= t.3)
    }).collect();
    if free.len() < 4 {
        return vec![];
    }
    let text: Vec<Wd> = parts.iter().flat_map(|d| boxes_in(d).into_iter().flat_map(|b| b.r().words.clone()).collect::<Vec<_>>()).collect();
    let words: Vec<K4> = text.iter().map(|w| glyphs(&w.r())).collect();
    let holds = |m: K4| words.iter().any(|g| { let (x, y) = mid(*g); m.0 <= x && x <= m.2 && m.1 <= y && y <= m.3 });
    // an image or a drawing between two marks parts them
    let things: Vec<K4> = tiles(&drawing.images, h, &drawing.horizontals, &drawing.verticals).into_iter().chain(drawings.iter().map(|d| d.1)).collect();
    let between = |m: K4| holds(m) || things.iter().any(|t| overlaps(t.0, t.2, m.0, m.2) && overlaps(t.1, t.3, m.1, m.3));
    let noise = EDGE_NOISE * h;
    // the rows and the columns, by the middles: each a run of middles no further than the noise apart
    let lines = |at: &dyn Fn(K4) -> f64| -> Vec<usize> {
        let order = py::sorted_by_key((0..free.len()).collect::<Vec<_>>(), |&i| at(free[i]));
        let mut id = vec![0usize; free.len()];
        for w in 1..order.len() {
            id[order[w]] = id[order[w - 1]] + usize::from(at(free[order[w]]) - at(free[order[w - 1]]) > noise);
        }
        id
    };
    let (row, column) = (lines(&|k: K4| mid(k).1), lines(&|k: K4| mid(k).0));
    let mut group: Vec<usize> = (0..free.len()).collect();
    fn root(group: &mut [usize], i: usize) -> usize {
        let mut r = i;
        while group[r] != r {
            r = group[r];
        }
        group[i] = r;
        r
    }
    for a in 0..free.len() {
        for b in a + 1..free.len() {
            if row[a] != row[b] && column[a] != column[b] {
                continue;
            }
            let (p, q) = (free[a], free[b]);
            if between((py::min(p.0, q.0), py::min(p.1, q.1), py::max(p.2, q.2), py::max(p.3, q.3))) {
                continue;
            }
            let (ra, rb) = (root(&mut group, a), root(&mut group, b));
            group[ra] = rb;
        }
    }
    let mut fields: IndexMap<usize, Vec<usize>> = IndexMap::default();
    for i in 0..free.len() {
        let r = root(&mut group, i);
        fields.entry(r).or_default().push(i);
    }
    let small = |k: K4| k.2 - k.0 <= MARK_SIZE * h && k.3 - k.1 <= MARK_SIZE * h;
    let span: Vec<K4> = parts.iter().map(span_of).collect();
    let mut out: Vec<K4> = vec![];
    for (_, ms) in fields {
        // two rows that share two columns
        let mut in_row: HashMap<usize, HashSet<usize>> = HashMap::default();
        for &i in &ms {
            in_row.entry(row[i]).or_default().insert(column[i]);
        }
        let rows: Vec<&HashSet<usize>> = in_row.values().filter(|c| c.len() >= 2).collect();
        if !(0..rows.len()).any(|a| (a + 1..rows.len()).any(|b| rows[a].intersection(rows[b]).count() >= 2)) {
            continue;
        }
        let k = (py::min_of(ms.iter().map(|&i| free[i].0)), py::min_of(ms.iter().map(|&i| free[i].1)),
                 py::max_of(ms.iter().map(|&i| free[i].2)), py::max_of(ms.iter().map(|&i| free[i].3)));
        let k = drawing.shapes.iter().copied().filter(|&s| small(s) && overlaps(s.0, s.2, k.0, k.2) && overlaps(s.1, s.3, k.1, k.3))
            .fold(k, |k, s| (py::min(k.0, s.0), py::min(k.1, s.1), py::max(k.2, s.2), py::max(k.3, s.3)));
        out.push(k);
    }
    // fields that overlap are one: the dots of the signs among the dots, a little off their columns
    let mut joined: Vec<K4> = vec![];
    for b0 in out {
        let mut b = b0;
        let mut grown = true;
        while grown {
            grown = false;
            for k in joined.clone() {
                if overlaps(b.0, b.2, k.0, k.2) && overlaps(b.1, b.3, k.1, k.3) {
                    b = (py::min(b.0, k.0), py::min(b.1, k.1), py::max(b.2, k.2), py::max(b.3, k.3));
                    let p = joined.iter().position(|x| *x == k).unwrap();
                    joined.remove(p);
                    grown = true;
                }
            }
        }
        joined.push(b);
    }
    // a field among a part's text is the part's: the dots of a figure read as a region with its labels
    let among = |k: K4| span.iter().any(|s| overlaps(s.0, s.2, k.0, k.2) && overlaps(s.1, s.3, k.1, k.3));
    let out: Vec<K4> = joined.into_iter().filter(|&k| !holds(k) && !small(k) && !among(k)).collect();
    py::sorted_by_key(out, |k| -k.3).into_iter().map(|k| (place_of(k, &span, pictures, h), k)).collect()
}

/// Hidden words that stream writes one after the other on one line, hidden in the same ways (hidden_pieces).
#[derive(Clone, Debug)]
pub struct Hidden {
    pub words: Vec<Wd>,
    pub types: Option<Ways>,
}

impl Hidden {
    pub fn box_(&self) -> K4 {
        let ks: Vec<K4> = self.words.iter().map(|w| glyphs(&w.r())).collect();
        (py::min_of(ks.iter().map(|k| k.0)), py::min_of(ks.iter().map(|k| k.1)), py::max_of(ks.iter().map(|k| k.2)), py::max_of(ks.iter().map(|k| k.3)))
    }

    /// The piece as it is written (HiddenText), with its box on the grid (grid: box_on_grid, not held to the page - off
    /// the page the box says so). The text stands in the element's attribute, not in the element: a rendering hides it,
    /// and so does every reader that takes the text out of the tags - a hidden element's own text stays where the tags
    /// are taken out.
    pub fn placed(&self, grid: Grid) -> HiddenText {
        let text = self.words.iter().map(|w| text_of(&w.r(), false, true)).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ").replace('"', "&quot;");
        let k = self.box_();
        HiddenText { types: self.types.unwrap_or(Ways(0)).names().join("+"), box_: Some(grid(k.0, k.1, k.2, k.3)), text }
    }
}

fn raw_of(w: &Wd) -> W {
    w.r().raw.clone().unwrap()
}

/// The hidden words as pieces: words that stream writes one after the other - no visible word between them - on
/// one line (runs_of), hidden in the same ways.
pub fn hidden_pieces(hidden_words: &[Wd]) -> Vec<Hidden> {
    let mut out: Vec<Hidden> = vec![];
    if hidden_words.is_empty() {
        return out;
    }
    for run in runs_of(hidden_words) {
        let mut open = false;
        for w in &run.words {
            let raw = raw_of(w);
            if open {
                let p = out.last_mut().unwrap();
                let last = raw_of(p.words.last().unwrap());
                if p.types == raw.r().hidden && identical(last.r().stream_next.as_ref(), raw.r().stream_next.as_ref()) {
                    p.words.push(w.clone());
                    continue;
                }
            }
            out.push(Hidden { words: vec![w.clone()], types: raw.r().hidden });
            open = true;
        }
    }
    out
}

/// (10) Where the hidden text stands. It takes no part in reading the page - it is placed when the page is read.
///
/// A piece stands in a visible line where geometry and stream agree on its place. Geometry: it stands on the line - it
/// would have been on it, were it visible: on the line's baseline or in its slice (lines_of), within the line's width
/// or a line height from its ends - in the box on its lines it stands nearest to in width, the one it overlaps most,
/// and at the nearest height (the hidden »%« right after »35« in a chart whose labels stand on lines that overlap in
/// height), where it begins: after the last word whose middle stands left of its beginning, otherwise before the first
/// (a covered copy of a running head before the words it lies under, not in the middle of them). Stream: it writes the
/// piece right after the word before that place or right before the word after it. The covered »7.« that stream writes
/// between »den« and »september« is in the line: »fra den <span hidden data-hidden="covered" … data-text="7."></span>
/// september«. The text of a chart, clipped, that lies over the paragraphs beside it and that stream writes with the
/// chart is not, nor the clipped last line of a head cell, »Emittenten«, which lies in the row under it, by the row's
/// last value, and which stream writes after the cell's »des«. Its mark (grid: box_on_grid) is tied to that word
/// (raw.hidden_before, raw.hidden_after; text_of), a hyphenation's tail's to the word it is written with, and the marks
/// at one word stand in stream order: »Amé« with »rique« and, under it, »latine«.
///
/// A piece that stands on no line is a section of its own (hidden_sections).
///
/// Returns the pieces on no line, and the marks tied to words as they are written, [(mark, Hidden)].
pub fn hidden_places(pieces: Vec<Hidden>, lines: &[Ln], grid: Grid) -> (Vec<Hidden>, Vec<(String, Hidden)>) {
    let (mut loose, mut tied): (Vec<Hidden>, Vec<(String, Hidden)>) = (vec![], vec![]);
    let mut at: IndexMap<(u64, bool), Vec<(usize, HiddenText, W)>> = IndexMap::default();
    for p in pieces {
        let (l0, b0, r0, t0) = p.box_();
        let mid = (b0 + t0) / 2.0;
        let a = largest(&p.words);
        let on: Vec<Ln> = lines.iter().filter(|l| {
            let l = l.r();
            let rf = l.ref_.r();
            !l.boxes.is_empty() && (a.r().y == rf.y || in_slice_w(&a.r(), &rf))
                && overlaps(l0, r0, l.words[0].r().x - rf.lh, py::max_of(l.words.iter().map(|w| w.r().r)) + rf.lh)
        }).cloned().collect();
        if on.is_empty() {
            loose.push(p);
            continue;
        }
        let nearest = |b: &Bx| {
            let ks: Vec<K4> = b.r().words.iter().map(|w| glyphs(&w.r())).collect();
            (py::max(py::max(b.x() - r0, l0 - b.rt()), 0.0), py::max(l0, b.x()) - py::min(r0, b.rt()),
             ((py::min_of(ks.iter().map(|k| k.1)) + py::max_of(ks.iter().map(|k| k.3))) / 2.0 - mid).abs())
        };
        let all: Vec<Bx> = on.iter().flat_map(|l| l.r().boxes.clone()).collect();
        let bx = py::min_by_key(all.iter(), |b| nearest(b)).unwrap().clone();
        let ws = py::sorted_by_key(bx.r().words.clone(), |w| w.r().x);
        // what an image on the line covers stands after the image: an image begins where what it covers begins or
        // before it (the stamp »14.« over »7.«), and the text under it stands after what is seen. An image has no place
        // in stream (inline_images): stream is tested on the words
        let image = |w: &Wd| raw_of(w).r().image.is_some();
        let left: Vec<Wd> = ws.iter().filter(|w| (if image(w) { w.r().x } else { (w.r().x + w.r().r) / 2.0 }) <= l0).cloned().collect();
        let on_left: HashSet<u64> = left.iter().map(|w| w.id()).collect();
        let t0_: Vec<&Wd> = left.iter().filter(|w| !image(w)).collect();
        let t1_: Vec<&Wd> = ws.iter().filter(|w| !on_left.contains(&w.id()) && !image(w)).collect();
        let (u, v) = (t0_.last(), t1_.first());
        let first = raw_of(&p.words[0]);
        let last = raw_of(p.words.last().unwrap());
        let before = first.r().stream_before.clone();
        let next = last.r().stream_next.clone();
        if !(u.is_some_and(|u| identical(before.as_ref(), Some(&raw_of(u)))) || v.is_some_and(|v| identical(next.as_ref(), Some(&raw_of(v))))) {
            loose.push(p);
            continue;
        }
        let (mut target, mut after) = if let Some(l) = left.last() { (raw_of(l), true) } else { (raw_of(&ws[0]), false) };
        loop {
            let head = target.r().head.clone();
            let Some(hd) = head else { break };
            target = hd;
            after = true;
        }
        let m = p.placed(grid);
        at.entry((target.id(), after)).or_default().push((p.words[0].r().soi, m.clone(), target.clone()));
        tied.push((hidden_html(&m, "span"), p));
    }
    for ((_, after), ms) in at {
        let target = ms[0].2.clone();
        let marks: Vec<HiddenText> = py::sorted_by_key(ms, |t| t.0).into_iter().map(|t| t.1).collect();
        if after {
            target.w().hidden_after = Some(marks);
        } else {
            target.w().hidden_before = Some(marks);
        }
    }
    (loose, tied)
}

/// (10) The hidden pieces that stand on no line, each a section of its own, and their place in the reading order:
/// [(index in parts, Hidden)]. On the page a piece stands where an image would (place_of); hidden off the page, it has
/// no place on it, and it stands where stream writes it: after the part with the visible word stream writes before
/// it, otherwise before the part with the one after it, otherwise last. Pieces at one place, hidden in the same ways,
/// that stream writes one after the other - no visible word between them - are one section.
pub fn hidden_sections(pieces: &[Hidden], parts: &[Part], pictures: &[Picture], h: f64) -> Vec<(usize, Hidden)> {
    let mut part_of: HashMap<u64, usize> = HashMap::default();
    for (n, d) in parts.iter().enumerate() {
        for b in boxes_in(d) {
            for w in b.r().words.iter() {
                part_of.insert(raw_of(w).id(), n);
            }
        }
    }
    let span: Vec<K4> = parts.iter().map(span_of).collect();
    let mut out: Vec<(usize, Hidden)> = vec![];
    for p in py::sorted_by_key(pieces.iter().cloned(), |p| p.words[0].r().soi) {
        let n = if p.types.is_some_and(|t| t.has(OFFPAGE)) {
            let a = raw_of(&p.words[0]).r().stream_before.clone();
            let z = raw_of(p.words.last().unwrap()).r().stream_next.clone();
            match (a.as_ref().and_then(|a| part_of.get(&a.id())), z.as_ref().and_then(|z| part_of.get(&z.id()))) {
                (Some(&k), _) => k + 1,
                (None, Some(&k)) => k,
                _ => parts.len(),
            }
        } else {
            place_of(p.box_(), &span, pictures, h)
        };
        if let Some(last) = out.last_mut().filter(|o| o.0 == n) {
            let lw = raw_of(last.1.words.last().unwrap()).r().stream_next.clone();
            let pw = raw_of(&p.words[0]).r().stream_next.clone();
            if last.1.types == p.types && identical(lw.as_ref(), pw.as_ref()) {
                let mut words = last.1.words.clone();
                words.extend(p.words.iter().cloned());
                last.1 = Hidden { words, types: p.types };
                continue;
            }
        }
        out.push((n, p));
    }
    out
}
