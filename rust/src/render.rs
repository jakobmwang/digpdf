//! The page as pdfium draws it: whether a glyph shows (page_bitmap, render_size, page_window, glyph_shows,
//! glyphs_shown, pixel_box) and whether a scan shows ink where its words are (scan_ink).
use crate::paint::Box4;
use crate::pdfium::{Document, Page, R};
use crate::pixels::{cropped, grey_counts, grey_of};
use crate::py;
use crate::maps::IndexMap;
use std::collections::BTreeSet;
use crate::maps::{HashMap, HashSet};

/// Of 255 in each colour channel: the background's colour differs only by rounding, e.g. CMYK converted.
pub const COLOUR_TOL: i32 = 2;
/// The smallest difference between two colours an eye sees, as their distance in CIELAB (Mahy, Van Eycken and Oosterlinck
/// 1994): text nearer than this to the colour it stands on cannot be read on the page.
pub const JUST_NOTICEABLE: f64 = 2.3;

/// An eye does not tell the two colours (red, green, blue) apart: #fafafa on white.
pub fn indistinct(a: [i64; 3], b: [i64; 3]) -> bool {
    if a == b {
        return true;
    }
    // sRGB to CIELAB on its own white
    let lab = |c: [i64; 3]| {
        let v = c.map(|v| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { py::pow((v + 0.055) / 1.055, 2.4) }
        });
        let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
        let x = f((0.4124564 * v[0] + 0.3575761 * v[1] + 0.1804375 * v[2]) / 0.95047);
        let y = f(0.2126729 * v[0] + 0.7151522 * v[1] + 0.0721750 * v[2]);
        let z = f((0.0193339 * v[0] + 0.1191920 * v[1] + 0.9503041 * v[2]) / 1.08883);
        (116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z))
    };
    let (p, q) = (lab(a), lab(b));
    ((p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1) + (p.2 - q.2) * (p.2 - q.2)).sqrt() < JUST_NOTICEABLE
}

/// A glyph is tried in GRID x GRID points over its box, and it shows when it changes the page in at least one
/// GRID x GRID-th of its box.
pub const GRID: i64 = 5;
/// px per pt: the page is looked at as data/renders-out shows it (renders_out.py) - 2 pixels per point, but never
/// more than 2000 on its long side.
pub const RENDER_SCALE: f64 = 2.0;
pub const RENDER_SIDE: f64 = 2000.0;

/// The page rendered as it is shown, with its annotations, w x h pixels on white paper: (BGRx bytes, stride).
pub fn page_bitmap(page: &Page, w: i64, h: i64) -> (Bitmap, usize) {
    unsafe {
        let bm = R::FPDFBitmap_Create(w as i32, h as i32, 0);
        R::FPDFBitmap_FillRect(bm, 0, 0, w as i32, h as i32, 0xFFFFFFFF);
        R::FPDF_RenderPageBitmap(bm, page.raw, 0, 0, w as i32, h as i32, 0, R::FPDF_ANNOT);
        let st = R::FPDFBitmap_GetStride(bm) as usize;
        (Bitmap { raw: bm, len: st * h as usize }, st)
    }
}

/// A bitmap pdfium has drawn: its bytes are read where pdfium wrote them, not copied out - a page drawn 2 pixels to
/// the point is several megabytes, and it is drawn again for each turn of glyphs_shown - and it is destroyed when it
/// is no longer looked at.
pub struct Bitmap {
    raw: R::FPDF_BITMAP,
    len: usize,
}

impl std::ops::Deref for Bitmap {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(R::FPDFBitmap_GetBuffer(self.raw) as *const u8, self.len) }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe { R::FPDFBitmap_Destroy(self.raw) }
    }
}

/// The size in pixels the page is looked at in, and its pixels per point (RENDER_SCALE, RENDER_SIDE).
pub fn render_size(page: &Page) -> (i64, i64, f64) {
    let (pw, ph) = unsafe { (R::FPDF_GetPageWidthF(page.raw) as f64, R::FPDF_GetPageHeightF(page.raw) as f64) };
    let scale = py::min(RENDER_SCALE, RENDER_SIDE / py::max(py::max(pw, ph), 1.0));
    (1.max(py::round(pw * scale)), 1.max(py::round(ph * scale)), scale)
}

/// The part of the page around box (x0, y0, x1, y1 in points) as it is shown, zoom pixels per point, on white
/// paper: (BGRx bytes, stride, width, height, the box in the window's pixels). It reaches margin pixels beyond it,
/// and what lies beyond the page's edge stays paper.
pub fn page_window(page: &Page, box_: Box4, zoom: f64, margin: i64) -> (Bitmap, usize, i64, i64, (i64, i64, i64, i64)) {
    let (pw, ph) = unsafe { (py::round(R::FPDF_GetPageWidthF(page.raw) as f64 * 100.0), py::round(R::FPDF_GetPageHeightF(page.raw) as f64 * 100.0)) };
    let (mut xs, mut ys) = (vec![], vec![]);
    for x in [box_.0, box_.2] {
        for y in [box_.1, box_.3] {
            let (mut dx, mut dy) = (0i32, 0i32);
            unsafe { R::FPDF_PageToDevice(page.raw, 0, 0, pw as i32, ph as i32, 0, x, y, &mut dx, &mut dy) };
            xs.push(dx as f64 / 100.0);
            ys.push(dy as f64 / 100.0);
        }
    }
    let (minx, maxx, miny, maxy) = (py::min_of(xs.iter().copied()), py::max_of(xs.iter().copied()), py::min_of(ys.iter().copied()), py::max_of(ys.iter().copied()));
    let (x0, y0) = (minx - margin as f64 / zoom, miny - margin as f64 / zoom);
    let w = 1.max(((maxx - minx) * zoom).ceil() as i64 + 2 * margin);
    let h = 1.max(((maxy - miny) * zoom).ceil() as i64 + 2 * margin);
    let data;
    let st;
    unsafe {
        let bm = R::FPDFBitmap_Create(w as i32, h as i32, 0);
        R::FPDFBitmap_FillRect(bm, 0, 0, w as i32, h as i32, 0xFFFFFFFF);
        // only what is on the page shows: what lies beyond its edge is not drawn
        let mut m = R::FS_MATRIX { a: zoom as f32, b: 0.0, c: 0.0, d: zoom as f32, e: (-x0 * zoom) as f32, f: (-y0 * zoom) as f32 };
        let mut clip = R::FS_RECTF {
            left: py::max(0.0, -x0 * zoom) as f32,
            top: py::max(0.0, -y0 * zoom) as f32,
            right: py::min(w as f64, (pw as f64 / 100.0 - x0) * zoom) as f32,
            bottom: py::min(h as f64, (ph as f64 / 100.0 - y0) * zoom) as f32,
        };
        if clip.right <= clip.left || clip.bottom <= clip.top {
            clip = R::FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
        }
        R::FPDF_RenderPageBitmapWithMatrix(bm, page.raw, &mut m, &mut clip, R::FPDF_ANNOT);
        st = R::FPDFBitmap_GetStride(bm) as usize;
        data = Bitmap { raw: bm, len: st * h as usize };
    }
    let (i0, j0) = (((minx - x0) * zoom + 0.5) as i64, ((miny - y0) * zoom + 0.5) as i64);
    let (i1, j1) = ((i0 + 1).max(((maxx - x0) * zoom + 0.5) as i64), (j0 + 1).max(((maxy - y0) * zoom + 0.5) as i64));
    (data, st, w, h, (i0, j0, i1, j1))
}

/// None if the glyph in box (pixels) shows - the page drawn with it (shown) and without it differ in a part of it
/// large enough to hold one of its GRID x GRID points, in its box and the pixel around it (glyphs_shown) - else
/// whether what lies under it is its colour. A glyph in a colour an eye does not tell from what lies under it
/// (indistinct) does not show, where the page with it is not told from the page without it either: white letters
/// painted over with a gradient, as pdfium names them, show the gradient.
pub fn glyph_shows(shown: &[u8], without: &[u8], st: usize, w: i64, h: i64, box_: (i64, i64, i64, i64), colour: Option<crate::paint::Colour4>) -> Option<bool> {
    let (i0, j0, i1, j1) = box_;
    // the box and the pixel around it, held to the window: a glyph beyond the window's edge has none of it, and a stop
    // before the start is no count from the end
    let (a0, b0) = (0.max(i0 - 1), 0.max(j0 - 1));
    let (a1, b1) = (a0.max(w.min(i1 + 1)), b0.max(h.min(j1 + 1)));
    let mut changed = 0i64;
    // the rows and the columns a pixel changes in, counted: each row is gone through once, a column is marked
    let mut rows = 0i64;
    let mut cols = vec![false; 0.max(a1 - a0) as usize];
    for j in b0..b1 {
        let (lo, hi) = (j * st as i64 + 4 * a0, j * st as i64 + 4 * a1);
        let (p, q) = (py::slice(shown, lo, hi), py::slice(without, lo, hi));
        if p == q {
            continue;
        }
        let mut row = false;
        for (c, (p, q)) in p.chunks_exact(4).zip(q.chunks_exact(4)).enumerate() {
            let d = |k: usize| (p[k] as i32 - q[k] as i32).abs();
            if d(0) > COLOUR_TOL || d(1) > COLOUR_TOL || d(2) > COLOUR_TOL {
                changed += 1;
                row = true;
                cols[c] = true;
            }
        }
        rows += row as i64;
    }
    let cols = cols.iter().filter(|&&c| c).count() as i64;
    let differs = changed * GRID * GRID >= (i1 - i0) * (j1 - j0) && rows * GRID >= j1 - j0 && cols * GRID >= i1 - i0;
    // BGRx: blue, green, red
    let rgb = |p: &[u8]| [p[2] as i64, p[1] as i64, p[0] as i64];
    let faint = || (b0..b1).all(|j| {
        let (lo, hi) = (j * st as i64 + 4 * a0, j * st as i64 + 4 * a1);
        py::slice(shown, lo, hi).chunks_exact(4).zip(py::slice(without, lo, hi).chunks_exact(4)).all(|(p, q)| indistinct(rgb(p), rgb(q)))
    });
    if differs && !faint() {
        return None;
    }
    let Some(colour) = colour else { return if differs { None } else { Some(false) } };
    let own = [colour.0 as i64, colour.1 as i64, colour.2 as i64];
    let (mut any, mut all) = (false, true);
    'under: for j in 0.max(j0)..h.min(j1) {
        for i in 0.max(i0)..w.min(i1) {
            let k = j as usize * st + 4 * i as usize;
            any = true;
            if !indistinct(rgb(&without[k..k + 4]), own) {
                all = false;
                break 'under;
            }
        }
    }
    // thin black letters change the page as little as pale ones do, and are read when looked at closer
    if differs && !(any && all) { None } else { Some(any && all) }
}

/// A glyph glyphs_shown is asked about: its index, its text object's index, its box, its colour, the drawings that
/// draw it again, whether it is asked about, whether the drawn things call it hidden.
#[derive(Clone)]
pub struct Judged {
    pub ci: usize,
    pub k: usize,
    pub box_: Box4,
    pub colour: Option<crate::paint::Colour4>,
    pub again: Vec<usize>,
    pub ask: bool,
    pub hidden: bool,
}

/// {glyph index: None if it shows, else whether the page under it is its colour} - whether each glyph can be seen,
/// as the page says it (hidden_glyphs). judged: (glyph index, its text object's index, its box, its colour, the
/// drawings that draw it again, whether it is asked about, whether the drawn things call it hidden) for the glyphs
/// whose box says where they draw.
///
/// pdfium renders page n as it is shown, and again with the glyph's text object drawing nothing (render mode invisible,
/// or clip only where it clips), and the glyph shows where the two differ by more than COLOUR_TOL in a channel - in its
/// box and the pixel around it, where hinting puts the ink of a thin glyph: a dash 0.4 pt high is drawn on the pixel
/// row above its box - in a part large enough to hold one of the GRID x GRID points it is tried in: over at least a
/// GRID-th of its box each way, and in at least a GRID x GRID-th of its pixels - however faint, as long as an eye sees
/// it (indistinct): white text on a pale photo can be read, #fafafa on white cannot. The tips of letters over the edge of a photo that covers their words do not show them, nor the
/// foot of a »2« under a clipping path, nor the faint edge pixels of a clipped parenthesis.
///
/// A glyph the page draws in fewer than GRID pixels each way cannot be seen in its parts - at the edge of a card over
/// text 1 pt high the edge's own pixels show the letters under it - so where the drawn things call it hidden, it is
/// looked at closer, in a window of the page drawn GRID x GRID pixels long: the hyphen in »Cash-flow« over the pie
/// chart, in »BIEN-ÊTRE« painted by a gradient over its white copy, in »1 - Consommations d'énergie« painted by a
/// gradient. Where they call it visible, it is.
///
/// What draws the glyph again over it - a drawing in its own box, a gradient in the letter's shape over its white copy
/// (»CLIMAT«) - and the same text drawn again over it, which pdfium reads once, draw nothing with it: they are the
/// glyph as it shows. Text objects whose glyphs (with the pixel around) touch are rendered without in turns, so that
/// what changes in a glyph's box is its own - every glyph of them, also those not asked about: a hidden copy over a
/// visible line does not show for it, nor a dash in a cell for the clipped »5« over it. The page as it is drawn without
/// the glyph is what lies under it: where it is all in the glyph's colour, the glyph has the background's colour.
///
/// Glyphs touch on the page only, where glyph_shows looks: beyond the page's edge a glyph shows nothing, and the box of
/// one a damaged file draws hundreds of thousands of points wide would fill the memory with the cells it is sought in.
/// A glyph whose box has no size has no window to be looked at closer in: it is looked at on the page as drawn.
pub fn glyphs_shown(doc: &Document, n: usize, page: &Page, judged: &[Judged]) -> IndexMap<usize, Option<bool>> {
    if judged.is_empty() {
        return IndexMap::default();
    }
    let (w, h, _) = render_size(page);
    let boxes: HashMap<usize, (i64, i64, i64, i64)> = judged.iter().map(|g| (g.ci, pixel_box(page, w, h, g.box_))).collect();
    let small = |g: &Judged| {
        let b = boxes[&g.ci];
        (b.2 - b.0).max(b.3 - b.1) < GRID
    };
    let asked = |g: &Judged| g.ask && (!small(g) || g.hidden);
    let objects: BTreeSet<usize> = judged.iter().filter(|g| asked(g)).map(|g| g.k).collect();
    let judged: Vec<&Judged> = judged.iter().filter(|g| objects.contains(&g.k)).collect(); // the glyphs of the text objects that are rendered without
    // the turns: a text object is in another turn than every text object one of whose glyphs touches one of its own
    let cell = 32i64;
    let mut seen: HashMap<(i64, i64), Vec<(usize, (i64, i64, i64, i64))>> = HashMap::default();
    let mut touch: HashMap<usize, HashSet<usize>> = HashMap::default();
    for g in &judged {
        let (i0, j0, i1, j1) = boxes[&g.ci];
        let gb = (0.max(i0 - 1), 0.max(j0 - 1), w.min(i1 + 1), h.min(j1 + 1));
        for cx in py::floordiv_int(gb.0, cell)..py::floordiv_int(gb.2, cell) + 1 {
            for cy in py::floordiv_int(gb.1, cell)..py::floordiv_int(gb.3, cell) + 1 {
                let here = seen.entry((cx, cy)).or_default();
                for &(k2, f) in here.iter() {
                    if k2 != g.k && f.0 < gb.2 && gb.0 < f.2 && f.1 < gb.3 && gb.1 < f.3 {
                        touch.entry(g.k).or_default().insert(k2);
                        touch.entry(k2).or_default().insert(g.k);
                    }
                }
                here.push((g.k, gb));
            }
        }
    }
    let mut turn: HashMap<usize, usize> = HashMap::default();
    for &k in &objects {
        let taken: HashSet<usize> = touch.get(&k).map(|t| t.iter().filter_map(|j| turn.get(j).copied()).collect()).unwrap_or_default();
        turn.insert(k, (0..).find(|t| !taken.contains(t)).unwrap());
    }
    let (shown, st) = page_bitmap(page, w, h);
    let mut out = IndexMap::default();
    let turns: BTreeSet<usize> = turn.values().copied().collect();
    for t in turns {
        let mine: Vec<&&Judged> = judged.iter().filter(|g| turn[&g.k] == t).collect();
        let again = crate::page::page_again(doc, n);
        let objs = again.objects(6);
        let mut quiet: BTreeSet<usize> = mine.iter().map(|g| g.k).collect();
        for &k in &quiet {
            unsafe {
                let mode = R::FPDFTextObj_GetTextRenderMode(objs[k].raw);
                R::FPDFTextObj_SetTextRenderMode(objs[k].raw, if mode >= 4 { R::FPDF_TEXTRENDERMODE_CLIP } else { R::FPDF_TEXTRENDERMODE_INVISIBLE });
            }
        }
        quiet = mine.iter().flat_map(|g| g.again.iter().copied()).collect();
        for &k in &quiet {
            unsafe {
                if objs[k].kind == R::FPDF_PAGEOBJ_TEXT {
                    let mode = R::FPDFTextObj_GetTextRenderMode(objs[k].raw);
                    R::FPDFTextObj_SetTextRenderMode(objs[k].raw, if mode >= 4 { R::FPDF_TEXTRENDERMODE_CLIP } else { R::FPDF_TEXTRENDERMODE_INVISIBLE });
                } else {
                    R::FPDFPageObj_SetFillColor(objs[k].raw, 0, 0, 0, 0);
                    R::FPDFPageObj_SetStrokeColor(objs[k].raw, 0, 0, 0, 0);
                }
            }
        }
        let (without, _) = page_bitmap(&again, w, h);
        for g in mine {
            if !asked(g) {
                continue;
            }
            let extent = py::max(g.box_.2 - g.box_.0, g.box_.3 - g.box_.1);
            if !small(g) || extent <= 0.0 {
                out.insert(g.ci, glyph_shows(&shown, &without, st, w, h, boxes[&g.ci], g.colour));
                continue;
            }
            let zoom = (GRID * GRID) as f64 / extent;
            let (a, sa, ww, wh, bx) = page_window(page, g.box_, zoom, 2);
            let b = page_window(&again, g.box_, zoom, 2).0;
            out.insert(g.ci, glyph_shows(&a, &b, sa, ww, wh, bx, g.colour));
        }
    }
    out
}

/// The box (x0, y0, x1, y1, in points as pdfium gives them) in the pixels of the page drawn w x h: (i0, j0, i1,
/// j1), at least a pixel each way.
pub fn pixel_box(page: &Page, w: i64, h: i64, box_: Box4) -> (i64, i64, i64, i64) {
    let (mut xs, mut ys) = (vec![], vec![]);
    for x in [box_.0, box_.2] {
        for y in [box_.1, box_.3] {
            let (mut dx, mut dy) = (0i32, 0i32);
            unsafe { R::FPDF_PageToDevice(page.raw, 0, 0, (w * 100) as i32, (h * 100) as i32, 0, x, y, &mut dx, &mut dy) };
            xs.push(dx as f64 / 100.0);
            ys.push(dy as f64 / 100.0);
        }
    }
    fn span(a: f64, b: f64) -> (i64, i64) {
        let (i, j) = ((a + 0.5) as i64, (b + 0.5) as i64);
        if j > i { (i, j) } else { (((a + b) / 2.0) as i64, ((a + b) / 2.0) as i64 + 1) }
    }
    let (i0, i1) = span(py::min_of(xs.iter().copied()), py::max_of(xs.iter().copied()));
    let (j0, j1) = span(py::min_of(ys.iter().copied()), py::max_of(ys.iter().copied()));
    (i0, j0, i1, j1)
}

/// A piece of straight ink at least this many times as long as it is wide is a line, not a drawing: a thick rule, the
/// dark edge of a scanned sheet, the shadow of a book's binding (scan_strokes).
pub const LINE_LONG: f64 = 10.0;
/// How far the ink of a drawing on a scan reaches at least, both ways, in the page's glyph heights: the ink of a word,
/// from the tops of its tall letters to the tails of its low ones, reaches less (scan_strokes).
pub const STROKE_SPAN: f64 = 3.0;
/// A stroke cell's side, in the page's glyph heights: ink this close together is one piece (scan_strokes).
pub const STROKE_CELL: f64 = 0.25;
/// How far a glyph's box is widened above and below, in the box's own height, to hold all of the glyph's ink.
pub const GLYPH_MARGIN: f64 = 0.25;
/// How far, in the page's glyph heights, ink beside text on the same line still counts as the text's: an OCR program's
/// boxes may be shorter than the words' ink, »DEFINITIONS« ending 2 em before its ink does.
pub const TEXT_REACH: f64 = 3.0;

/// The pieces of ink in a scan that no text stands on, as boxes in the page's coordinates (left, bottom, right,
/// top). They are the strokes of a drawing on the scan (a chemical structure, a graph, a diagram), which a
/// born-digital page would draw as paths (drawing_of), and figures_of takes them as marks.
///
/// The page is drawn without its text, and only pixels inside its images count. A pixel is ink if it is darker than a
/// quarter of the way from the paper (the most common grey) to the darkest grey (the darkest one in a thousand
/// pixels, so a speck of noise does not set it): the thin grey bonds of a structure drawn in a patent are ink. A scan
/// on dark paper has no strokes.
///
/// The ink is gathered in square cells of STROKE_CELL of the page's glyph height h. A cell is ink if it holds at least
/// two ink pixels, and cells that touch (sideways or at a corner) are one piece. The text on the scan is ink too, so a
/// label that touches a drawing's lines is part of the drawing's piece: a structure's bonds run through its »CH2« and
/// »O«.
///
/// The ink that belongs to text is:
/// - ink inside a glyph's box (visible text and the OCR layer alike), with the box widened by GLYPH_MARGIN on each
///   side;
/// - ink at most one glyph height above or below a cell of the piece's text and at most TEXT_REACH glyph heights to its
///   left or right, because an OCR program's boxes may sit lower or higher than the ink of a line with exponents (»x³ −
///   27 x − 54 = 0«);
/// - ink that continues along a row of the piece's text cells with no gap wider than TEXT_REACH, because an OCR
///   program's boxes may be shorter than the words' ink all along a line.
///
/// A piece with no other ink is text and is left out. The rest of a piece's ink decides what the piece is:
/// - It is a drawing only if that ink reaches at least STROKE_SPAN glyph heights both ways. A word or a line of text
///   the OCR layer did not hold, an underline, a rule and the blur of a rule are smaller.
/// - It is no drawing if it is a grid of straight lines, such as a ruled table or a frame: at most a quarter of its box
///   is ink, and almost all of that ink lies on a horizontal or vertical run of the piece's cells at least a glyph
///   height long, where the run may pass through the cells of text. The ink on the rows of the piece's text is left out
///   of this count, because it may be the rest of words whose boxes are short.
/// - It is no drawing either if it is LINE_LONG times as long as it is wide and almost all of its ink lies on such
///   runs. A thick rule, the dark edge of a scanned sheet and the shadow of a book's binding are straight and run along
///   the page. The zigzag of a long chain molecule is not straight.
///
/// Drawings that are at most a glyph height apart are merged into one drawing, so the parts of one figure (a graph's
/// curve and the ticks around it) make one mark. A drawing's box is the whole box of its piece, so the labels in it
/// are included.
pub fn scan_strokes(doc: &Document, n: usize, page: &Page, h: f64) -> Vec<Box4> {
    let (w, hh, scale) = render_size(page);
    let (wu, hu) = (w as usize, hh as usize);
    let to_device = |x: f64, y: f64| {
        let (mut dx, mut dy) = (0i32, 0i32);
        unsafe { R::FPDF_PageToDevice(page.raw, 0, 0, w as i32, hh as i32, 0, x, y, &mut dx, &mut dy) };
        (dx as f64, dy as f64)
    };
    let pixels = |b: Box4| {
        let corners = [to_device(b.0, b.1), to_device(b.0, b.3), to_device(b.2, b.1), to_device(b.2, b.3)];
        let (x0, x1) = (corners.iter().map(|c| c.0).fold(f64::MAX, f64::min), corners.iter().map(|c| c.0).fold(f64::MIN, f64::max));
        let (y0, y1) = (corners.iter().map(|c| c.1).fold(f64::MAX, f64::min), corners.iter().map(|c| c.1).fold(f64::MIN, f64::max));
        let (x0, x1) = ((x0.max(0.0) as usize).min(wu), (x1.max(0.0) as usize).min(wu));
        let (y0, y1) = ((y0.max(0.0) as usize).min(hu), (y1.max(0.0) as usize).min(hu));
        (x0, y0, x1.max(x0), y1.max(y0))
    };
    let images: Vec<(usize, usize, usize, usize)> = page.objects(6).iter().filter(|o| o.kind == R::FPDF_PAGEOBJ_IMAGE).filter_map(|o| {
        let (mut l, mut b, mut r, mut t) = (0f32, 0f32, 0f32, 0f32);
        let ok = unsafe { R::FPDFPageObj_GetBounds(o.raw, &mut l, &mut b, &mut r, &mut t) } != 0 && r > l && t > b;
        ok.then(|| pixels((l as f64, b as f64, r as f64, t as f64))).filter(|p| p.2 > p.0 && p.3 > p.1)
    }).collect();
    if images.is_empty() || h <= 0.0 {
        return vec![];
    }
    let drawn = {
        let again = crate::page::page_again(doc, n);
        for o in again.objects(6) {
            if o.kind == R::FPDF_PAGEOBJ_TEXT {
                unsafe {
                    let mode = R::FPDFTextObj_GetTextRenderMode(o.raw);
                    R::FPDFTextObj_SetTextRenderMode(o.raw, if mode >= 4 { R::FPDF_TEXTRENDERMODE_CLIP } else { R::FPDF_TEXTRENDERMODE_INVISIBLE });
                }
            }
        }
        let (data, st) = page_bitmap(&again, w, hh);
        grey_of(&data, wu, hu, st)
    };
    let mut inside = vec![false; wu * hu];
    for &(x0, y0, x1, y1) in &images {
        for y in y0..y1 {
            inside[y * wu + x0..y * wu + x1].iter_mut().for_each(|v| *v = true);
        }
    }
    let mut counts = [0i64; 256];
    for (k, &v) in drawn.px.iter().enumerate() {
        if inside[k] {
            counts[v as usize] += 1;
        }
    }
    let total: i64 = counts.iter().sum();
    let paper = (0..256).max_by_key(|&g| counts[g]).unwrap_or(255) as i64;
    let mut seen = 0;
    let darkest = (0..256).find(|&g| { seen += counts[g]; 1000 * seen >= total }).unwrap_or(0) as i64;
    if total == 0 || paper < 128 || paper - darkest < 2 * COLOUR_TOL as i64 {
        return vec![];
    }
    let threshold = paper - (paper - darkest) / 4;
    let ink: Vec<bool> = drawn.px.iter().enumerate().map(|(k, &v)| inside[k] && (v as i64) < threshold).collect();
    let mut text = vec![false; wu * hu];
    if let Ok(tp) = crate::page::text_page(page) {
        for i in 0..tp.count_chars() {
            let Ok(b) = tp.charbox(i) else { continue };
            if b.2 <= b.0 || b.3 <= b.1 {
                continue;
            }
            let m = GLYPH_MARGIN * (b.3 - b.1);
            let (x0, y0, x1, y1) = pixels((b.0 - m, b.1 - m, b.2 + m, b.3 + m));
            for y in y0..y1 {
                text[y * wu + x0..y * wu + x1].iter_mut().for_each(|v| *v = true);
            }
        }
    }
    let c = 1.max((STROKE_CELL * h * scale).round() as usize);
    let (gw, gh) = (wu.div_ceil(c), hu.div_ceil(c));
    let (mut cell, mut drawn_ink) = (vec![0u32; gw * gh], vec![0u32; gw * gh]);
    for y in 0..hu {
        for x in 0..wu {
            if ink[y * wu + x] {
                cell[(y / c) * gw + x / c] += 1;
                if !text[y * wu + x] {
                    drawn_ink[(y / c) * gw + x / c] += 1;
                }
            }
        }
    }
    let on: Vec<bool> = cell.iter().map(|&k| k >= 2).collect();
    let mut piece = vec![usize::MAX; gw * gh];
    let mut out = vec![];
    let run = (1.0 / STROKE_CELL).round() as usize;
    let device_to_page = {
        let (o, ex, ey) = (to_device(0.0, 0.0), to_device(1000.0, 0.0), to_device(0.0, 1000.0));
        let (a, b, cc, d) = ((ex.0 - o.0) / 1000.0, (ey.0 - o.0) / 1000.0, (ex.1 - o.1) / 1000.0, (ey.1 - o.1) / 1000.0);
        let det = a * d - b * cc;
        move |px: f64, py_: f64| {
            let (u, v) = (px - o.0, py_ - o.1);
            ((d * u - b * v) / det, (-cc * u + a * v) / det)
        }
    };
    for start in 0..gw * gh {
        if !on[start] || piece[start] != usize::MAX {
            continue;
        }
        let id = out.len();
        let mut stack = vec![start];
        piece[start] = id;
        let mut cells = vec![];
        while let Some(k) = stack.pop() {
            cells.push(k);
            let (i, j) = ((k % gw) as i64, (k / gw) as i64);
            for dj in -1..=1i64 {
                for di in -1..=1i64 {
                    let (ni, nj) = (i + di, j + dj);
                    if ni < 0 || nj < 0 || ni >= gw as i64 || nj >= gh as i64 {
                        continue;
                    }
                    let q = nj as usize * gw + ni as usize;
                    if on[q] && piece[q] == usize::MAX {
                        piece[q] = id;
                        stack.push(q);
                    }
                }
            }
        }
        let (i0, i1) = (cells.iter().map(|k| k % gw).min().unwrap(), cells.iter().map(|k| k % gw).max().unwrap());
        let (j0, j1) = (cells.iter().map(|k| k / gw).min().unwrap(), cells.iter().map(|k| k / gw).max().unwrap());
        out.push(None);
        // what the piece is depends on its ink that is not text: ink outside the glyph boxes, and not beside the text
        // on the same line
        let text_cells: HashSet<usize> = cells.iter().copied().filter(|&k| cell[k] - drawn_ink[k] >= 2).collect();
        let (reach, rise) = ((TEXT_REACH / STROKE_CELL).round() as i64, (1.0 / STROKE_CELL).round() as i64);
        let beside_text = |k: usize| {
            let (i, j) = ((k % gw) as i64, (k / gw) as i64);
            (-rise..=rise).any(|dj| (-reach..=reach).any(|di| {
                let (ni, nj) = (i + di, j + dj);
                ni >= 0 && nj >= 0 && (ni as usize) < gw && (nj as usize) < gh && text_cells.contains(&(nj as usize * gw + ni as usize))
            }))
        };
        // ink that continues along a row of the text's cells, with no gap wider than TEXT_REACH, is the rest of the
        // text's line
        let member: HashSet<usize> = cells.iter().copied().collect();
        let mut line: HashSet<usize> = HashSet::default();
        for &t in &text_cells {
            let (ti, tj) = ((t % gw) as i64, t / gw);
            for sign in [-1i64, 1] {
                let (mut i, mut gap) = (ti + sign, 0);
                while i >= 0 && i < gw as i64 && gap <= reach {
                    let k = tj * gw + i as usize;
                    if text_cells.contains(&k) {
                        break;
                    }
                    if member.contains(&k) {
                        line.insert(k);
                        gap = 0;
                    } else {
                        gap += 1;
                    }
                    i += sign;
                }
            }
        }
        let drawn_cells: Vec<usize> = cells.iter().copied().filter(|&k| drawn_ink[k] >= 2 && !beside_text(k) && !line.contains(&k)).collect();
        if drawn_cells.is_empty() {
            continue;
        }
        let (di0, di1) = (drawn_cells.iter().map(|k| k % gw).min().unwrap(), drawn_cells.iter().map(|k| k % gw).max().unwrap());
        let (dj0, dj1) = (drawn_cells.iter().map(|k| k / gw).min().unwrap(), drawn_cells.iter().map(|k| k / gw).max().unwrap());
        let (bw, bh) = (di1 - di0 + 1, dj1 - dj0 + 1);
        let side = |cells_: usize| (cells_ * c) as f64 / scale;
        if side(bw.min(bh)) < STROKE_SPAN * h {
            continue;
        }
        let length = |k: usize, step: (i64, i64)| {
            let mut n_ = 1;
            for sign in [-1i64, 1] {
                let (mut i, mut j) = ((k % gw) as i64, (k / gw) as i64);
                loop {
                    i += sign * step.0;
                    j += sign * step.1;
                    if i < 0 || j < 0 || !member.contains(&(j as usize * gw + i as usize)) {
                        break;
                    }
                    n_ += 1;
                }
            }
            n_
        };
        // ink on a row of the piece's text may be the rest of that text, so only the other ink is checked for lines
        let text_rows: HashSet<usize> = text_cells.iter().map(|&k| k / gw).collect();
        let off_text: Vec<usize> = drawn_cells.iter().copied().filter(|k| !text_rows.contains(&(k / gw))).collect();
        let ruled = off_text.iter().filter(|&&k| length(k, (1, 0)) >= run || length(k, (0, 1)) >= run).count();
        let (sparse, long) = (4 * drawn_cells.len() <= bw * bh, bw.max(bh) as f64 >= LINE_LONG * bw.min(bh) as f64);
        if (sparse || long) && 100 * ruled >= 85 * off_text.len() {
            continue;
        }
        let corners = [device_to_page((i0 * c) as f64, (j0 * c) as f64), device_to_page(((i1 + 1) * c) as f64, ((j1 + 1) * c) as f64)];
        let k = (corners[0].0.min(corners[1].0), corners[0].1.min(corners[1].1), corners[0].0.max(corners[1].0), corners[0].1.max(corners[1].1));
        *out.last_mut().unwrap() = Some(k);
    }
    // drawings that are at most a glyph height apart are merged into one
    let mut kept: Vec<Box4> = out.into_iter().flatten().collect();
    loop {
        let near = |p: Box4, q: Box4| p.0 - h <= q.2 && q.0 - h <= p.2 && p.1 - h <= q.3 && q.1 - h <= p.3;
        let pair = (0..kept.len()).flat_map(|a| (a + 1..kept.len()).map(move |b| (a, b))).find(|&(a, b)| near(kept[a], kept[b]));
        let Some((a, b)) = pair else { break };
        let (p, q) = (kept[a], kept.remove(b));
        kept[a] = (p.0.min(q.0), p.1.min(q.1), p.2.max(q.2), p.3.max(q.3));
    }
    kept
}

/// [whether the scan shows ink at each word] - for the words (boxes in points) of the text a scan covers
/// (hidden_glyphs), the scan's box given. The page is drawn without its text, as the scan and the drawings show it, and
/// a word lies on ink where its box holds pixels that stand out from the ground around it - the middle value of the
/// pixels within half the box's narrow side of it - by more than half the contrast the scan has in all of its box, dark
/// ink on light paper or light ink on a dark ground, in a part large enough to hold one of the GRID x GRID points a
/// glyph is tried in (glyphs_shown). A scan of a page shows its words in its ink; a picture laid over text shows paper,
/// a cloud or a photograph where the text stands: the place of the hidden labels of a figure that is blank on its page,
/// the clouds of a slide over the links hidden under them.
pub fn scan_ink(doc: &Document, n: usize, page: &Page, scan: Box4, words: &[Box4]) -> Vec<bool> {
    let (w, h, _) = render_size(page);
    let (data, st) = {
        let again = crate::page::page_again(doc, n);
        for o in again.objects(6) {
            if o.kind == R::FPDF_PAGEOBJ_TEXT {
                unsafe {
                    let mode = R::FPDFTextObj_GetTextRenderMode(o.raw);
                    R::FPDFTextObj_SetTextRenderMode(o.raw, if mode >= 4 { R::FPDF_TEXTRENDERMODE_CLIP } else { R::FPDF_TEXTRENDERMODE_INVISIBLE });
                }
            }
        }
        page_bitmap(&again, w, h)
    };
    let drawn = grey_of(&data, w as usize, h as usize, st);
    let pixels = |b: Box4| {
        let (mut xs, mut ys) = (vec![], vec![]);
        for x in [b.0, b.2] {
            for y in [b.1, b.3] {
                let (mut dx, mut dy) = (0i32, 0i32);
                unsafe { R::FPDF_PageToDevice(page.raw, 0, 0, w as i32, h as i32, 0, x, y, &mut dx, &mut dy) };
                xs.push(dx as i64);
                ys.push(dy as i64);
            }
        }
        (0.max(*xs.iter().min().unwrap()), 0.max(*ys.iter().min().unwrap()), w.min(*xs.iter().max().unwrap()), h.min(*ys.iter().max().unwrap()))
    };
    let k = pixels(scan);
    if k.2 <= k.0 || k.3 <= k.1 {
        return vec![false; words.len()];
    }
    let part = cropped(&drawn, k.0, k.1, k.2, k.3);
    let (lo, hi) = (part.min() as i64, part.max() as i64);
    let half = (hi - lo) as f64 / 2.0;
    let mut out = vec![];
    for &b in words {
        let (i0, j0, i1, j1) = pixels(b);
        if i1 <= i0 || j1 <= j0 {
            out.push(false);
            continue;
        }
        let m = 1.max((i1 - i0).min(j1 - j0) / 2);
        let inner = grey_counts(&cropped(&drawn, i0, j0, i1, j1));
        let outer = grey_counts(&cropped(&drawn, 0.max(i0 - m), 0.max(j0 - m), w.min(i1 + m), h.min(j1 + m)));
        let ring: Vec<i64> = outer.iter().zip(inner.iter()).map(|(a, b)| a - b).collect();
        let total: i64 = ring.iter().sum();
        if total == 0 {
            out.push(false);
            continue;
        }
        let mut seen = 0;
        let mut ground = 0i64;
        for (g, count) in ring.iter().enumerate() {
            seen += count;
            ground = g as i64;
            if 2 * seen >= total {
                break;
            }
        }
        let ink: i64 = inner.iter().enumerate().filter(|(v, _)| (*v as i64 - ground).abs() as f64 > half).map(|(_, c)| c).sum();
        out.push(ink * GRID * GRID >= (i1 - i0) * (j1 - j0));
    }
    out
}

/// {rule: whether it shows on the page} - for the rules whose colour and ground do not say it (drawn_objects). asked:
/// [(rule, its box on the page as pdfium gives it, the indexes of the objects that draw it)]. pdfium renders page n as
/// it is shown, and again with the rule's objects drawing nothing (fill and stroke transparent), and the rule shows
/// where the two differ by more than COLOUR_TOL in a channel, in its box and the pixel around it, over at least a
/// GRID-th of its length: the black rule under »SIGNATUR FORKLARING« on the frame of a floor plan's legend, and not the
/// steps a radial gradient is painted in, each a shade off the one under it, through the »2« on a slide. Rules whose
/// boxes touch are drawn without in turns, so that what changes in a rule's box is its own: the steps of a gradient lie
/// one in another, and without all of them at once its middle changes. A rule an image draws shows. (As [(rule,
/// shows)], a rule once.)
pub fn rules_shown(doc: &Document, n: usize, page: &Page, asked: &[((f64, f64, f64), Box4, Vec<usize>)]) -> Vec<((f64, f64, f64), bool)> {
    let (w, h, _) = render_size(page);
    let boxes: Vec<(i64, i64, i64, i64)> = asked.iter().map(|(_, b, _)| pixel_box(page, w, h, *b)).collect();
    let mut out: Vec<((f64, f64, f64), bool)> = vec![];
    let has = |out: &[((f64, f64, f64), bool)], r: (f64, f64, f64)| out.iter().any(|(q, _)| *q == r);
    let mut turn: Vec<usize> = vec![];
    for (k, _) in asked.iter().enumerate() {
        let (i0, j0, i1, j1) = boxes[k];
        let taken: crate::maps::HashSet<usize> = (0..k).filter(|&q| {
            let b = boxes[q];
            b.0 <= i1 + 1 && i0 - 1 <= b.2 && b.1 <= j1 + 1 && j0 - 1 <= b.3
        }).map(|q| turn[q]).collect();
        turn.push((0..).find(|t| !taken.contains(t)).unwrap());
    }
    let (shown, st) = page_bitmap(page, w, h);
    let mut turns: Vec<usize> = turn.clone();
    turns.sort();
    turns.dedup();
    for t in turns {
        let mine: Vec<usize> = (0..asked.len()).filter(|&k| turn[k] == t).collect();
        let without = {
            let again = crate::page::page_again(doc, n);
            let objs = again.objects(4);
            for &k in &mine {
                let (rule, _, own) = &asked[k];
                if own.iter().any(|&i| i >= objs.len() || objs[i].kind != R::FPDF_PAGEOBJ_PATH) && !has(&out, *rule) {
                    out.push((*rule, true));
                }
            }
            for &k in &mine {
                let (rule, _, own) = &asked[k];
                if has(&out, *rule) {
                    continue;
                }
                for &i in own {
                    unsafe {
                        R::FPDFPageObj_SetFillColor(objs[i].raw, 0, 0, 0, 0);
                        R::FPDFPageObj_SetStrokeColor(objs[i].raw, 0, 0, 0, 0);
                    }
                }
            }
            page_bitmap(&again, w, h).0
        };
        for &k in &mine {
            let rule = asked[k].0;
            if has(&out, rule) {
                continue;
            }
            let (i0, j0, i1, j1) = boxes[k];
            let (a0, a1, b0, b1) = ((i0 - 1).max(0), (i1 + 1).min(w), (j0 - 1).max(0), (j1 + 1).min(h));
            // the rows and the columns a pixel changes in, counted: each row is gone through once, a column is marked
            let mut rows = 0usize;
            let mut cols = vec![false; 0.max(a1 - a0) as usize];
            for j in b0..b1 {
                let (s, e) = (j as usize * st + 4 * a0 as usize, j as usize * st + 4 * a1.max(a0) as usize);
                let (p, q) = (&shown[s.min(shown.len())..e.min(shown.len())], &without[s.min(without.len())..e.min(without.len())]);
                if p == q {
                    continue;
                }
                let mut row = false;
                for (c, (p, q)) in p.chunks_exact(4).zip(q.chunks_exact(4)).enumerate() {
                    if (0..3).any(|d| (p[d] as i32 - q[d] as i32).abs() > COLOUR_TOL) {
                        row = true;
                        cols[c] = true;
                    }
                }
                rows += row as usize;
            }
            let n_ = if i1 - i0 >= j1 - j0 { cols.iter().filter(|&&c| c).count() } else { rows } as i64;
            out.push((rule, n_ * GRID >= (i1 - i0).max(j1 - j0)));
        }
    }
    out
}
