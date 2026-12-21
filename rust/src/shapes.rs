//! Glyph shapes. A glyph the file does not vouch for (what cannot be read as it stands is a region). Where a font gives
//! no map from its codes to characters, pdfium flags the glyph (FPDFText_HasUnicodeMapError) and gives a character it
//! guesses - and where neither the file nor the font's program names the glyph (name_of), the guess is all there is.
//! The page says what is drawn: the glyph's shape, as the page draws it, is held against the shapes of characters in
//! pdfium's own standard fonts, and where it looks clearly more like another character than like the one it is given,
//! the text layer does not say what the page shows (glyphs_unlike). Where the shape is clearly one character - every
//! other character as like it is told apart from it where the two differ - the glyph is that character; where it is
//! not, the glyph is only marked.
use crate::pdfium::{Document, Page, TextPage, R};
use crate::pixels::*;
use crate::py;
use crate::render::{page_window, COLOUR_TOL, GRID};
use crate::unicode;
use crate::maps::IndexMap;
use std::cell::RefCell;
use crate::maps::HashMap;
use std::rc::Rc;

/// Cells per em: the grid the shapes are compared on.
pub const LIKE_CELLS: i64 = 16;
/// em from the glyph's origin on its baseline, x0, y0, x1, y1 (y up): what a glyph draws in.
pub const LIKE_FRAME: [f64; 4] = [-0.3, -0.4, 1.3, 1.1];
/// A font's letters stand larger or smaller in its em than the standard fonts' do.
pub const LIKE_SCALES: [f64; 5] = [0.8, 0.9, 1.0, 1.12, 1.25];
/// x the glyph's likeness to the character it looks most like: a glyph less like the character it is given is not that
/// character. Measured on a page where pdfium flags every glyph: the wrong ones - a degree sign given as »8«, a
/// dieresis as »È«, »±« as »^«, an en dash as »±«, »©« as »q« - at most 0.53, the right ones, upright, italic and bold,
/// at least 0.70.
pub const UNLIKE: f64 = 0.6;
pub const LIKE_FONTS: [&str; 10] = ["Times-Roman", "Times-Bold", "Times-Italic", "Times-BoldItalic", "Helvetica", "Helvetica-Bold",
                                    "Helvetica-Oblique", "Helvetica-BoldOblique", "Courier", "Symbol"];
/// Pixels per cell when a shape is drawn, before it is reduced to the grid - and where two alike characters are
/// told apart (told_apart).
pub const LIKE_FINE: i64 = 4;

pub fn like_w() -> i64 {
    py::round((LIKE_FRAME[2] - LIKE_FRAME[0]) * LIKE_CELLS as f64)
}

pub fn like_h() -> i64 {
    py::round((LIKE_FRAME[3] - LIKE_FRAME[1]) * LIKE_CELLS as f64)
}

/// The characters shapes are held against, each once, in this order.
pub fn like_chars() -> Vec<String> {
    let mut v: Vec<char> = (0x21..0x7F).map(|c| char::from_u32(c).unwrap()).collect();
    v.extend((0xA1..0x100).filter(|&c| c != 0xAD).map(|c| char::from_u32(c).unwrap()));
    v.extend("–—‘’‚“”„†‡•…‰‹›€™−ﬁﬂ".chars());
    v.extend((0x391..0x3AA).filter(|&c| c != 0x3A2).map(|c| char::from_u32(c).unwrap()));
    v.extend((0x3B1..0x3CA).map(|c| char::from_u32(c).unwrap()));
    v.extend("±×÷≤≥≠≈∞∑∏√∫∂∆∇∈∉∩∪⊂⊃⊆⊇∧∨¬∀∃°′″·→←↑↓⇒⇔∼≡⊥∠ϕϑϖ".chars());
    let mut seen = crate::maps::IndexSet::default();
    for c in v {
        seen.insert(c.to_string());
    }
    seen.into_iter().collect()
}

/// A reference: (font, character, scale), the font and the scale as their places in LIKE_FONTS and LIKE_SCALES.
pub type RefKey = (usize, String, usize);

/// A shape on the grid (an image, LIKE_W x LIKE_H, ink 255): the image, its ink's middle across in cells, its ink per
/// row, its ink.
#[derive(Clone)]
pub struct Shape {
    pub img: Grey,
    pub middle: Option<f64>,
    pub rows: Vec<i64>,
    pub ink: i64,
}

/// A shape on the grid (an image, LIKE_W x LIKE_H, ink 255): (the image, its ink's middle across in cells, its ink
/// per row, its ink).
pub fn like_shape(img: Grey) -> Shape {
    let rows: Vec<i64> = (0..img.h).map(|y| (0..img.w).map(|x| img.at(x, y) as i64).sum()).collect();
    let cols: Vec<i64> = (0..img.w).map(|x| (0..img.h).map(|y| img.at(x, y) as i64).sum()).collect();
    let ink: i64 = rows.iter().sum();
    let middle = if ink != 0 { Some(cols.iter().enumerate().map(|(k, v)| v * k as i64).sum::<i64>() as f64 / ink as f64) } else { None };
    Shape { img, middle, rows, ink }
}

/// The characters keys - (font, character, scale) - as pdfium's standard fonts draw them, at scale of the em, in
/// LIKE_FRAME around their origin on the baseline, ink 255, reduced to w x h pixels (box_resize): {key: image},
/// without the ones that draw nothing.
pub fn draw_characters(keys: &[RefKey], w: i64, h: i64) -> IndexMap<RefKey, Grey> {
    let (fw, fh) = ((LIKE_FRAME[2] - LIKE_FRAME[0]) * 100.0, (LIKE_FRAME[3] - LIKE_FRAME[1]) * 100.0);
    crate::pdfium::init();
    let mut out = IndexMap::default();
    unsafe {
        let pdf = R::FPDF_CreateNewDocument();
        let page = R::FPDFPage_New(pdf, 0, fw, fh);
        let (dw, dh) = ((like_w() * LIKE_FINE) as i32, (like_h() * LIKE_FINE) as i32);
        let bm = R::FPDFBitmap_Create(dw, dh, 0);
        let st = R::FPDFBitmap_GetStride(bm) as usize;
        for key in keys {
            let (font, c, scale) = (LIKE_FONTS[key.0], &key.1, LIKE_SCALES[key.2]);
            let name = std::ffi::CString::new(font).unwrap();
            let obj = R::FPDFPageObj_NewTextObj(pdf, name.as_ptr() as *mut _, (100.0 * scale) as f32);
            let mut text: Vec<u16> = c.encode_utf16().collect();
            text.push(0);
            R::FPDFText_SetText(obj, text.as_mut_ptr());
            R::FPDFPageObj_Transform(obj, 1.0, 0.0, 0.0, 1.0, -LIKE_FRAME[0] * 100.0, -LIKE_FRAME[1] * 100.0);
            R::FPDFPage_InsertObject(page, obj);
            R::FPDFBitmap_FillRect(bm, 0, 0, dw, dh, 0xFFFFFFFF);
            R::FPDF_RenderPageBitmap(bm, page, 0, 0, dw, dh, 0, 0);
            let data = std::slice::from_raw_parts(R::FPDFBitmap_GetBuffer(bm) as *const u8, st * dh as usize).to_vec();
            R::FPDFPage_RemoveObject(page, obj);
            R::FPDFPageObj_Destroy(obj);
            let mut g = grey_of(&data, dw as usize, dh as usize, st);
            for v in g.px.iter_mut() {
                *v = 255 - *v;
            }
            let img = box_resize(&g, w as usize, h as usize);
            if img.px.iter().any(|&v| v != 0) {
                out.insert(key.clone(), img);
            }
        }
        R::FPDFBitmap_Destroy(bm);
        R::FPDF_ClosePage(page);
        R::FPDF_CloseDocument(pdf);
    }
    out
}

/// The characters of LIKE_CHARS as pdfium's standard fonts draw them, at each of LIKE_SCALES of the em, on the grid:
/// {(font, character, scale): the image's bytes}. A shape that more than three characters of one font share is the
/// font's mark for a character it does not have, and is left out.
pub fn draw_references() -> IndexMap<RefKey, Vec<u8>> {
    let chars = like_chars();
    let keys: Vec<RefKey> = (0..LIKE_FONTS.len()).flat_map(|f| {
        let chars = &chars;
        chars.iter().flat_map(move |c| (0..LIKE_SCALES.len()).map(move |s| (f, c.clone(), s)))
    }).collect();
    let mut out: IndexMap<RefKey, Vec<u8>> = draw_characters(&keys, like_w(), like_h()).into_iter().map(|(k, v)| (k, v.px)).collect();
    let mut shared: IndexMap<(usize, usize, Vec<u8>), Vec<RefKey>> = IndexMap::default();
    for (k, v) in &out {
        shared.entry((k.0, k.2, v.clone())).or_default().push(k.clone());
    }
    // left out in one pass: a shift_remove each would move every key after it
    let gone: crate::maps::HashSet<&RefKey> = shared.values().filter(|ks| ks.len() > 3).flatten().collect();
    let gone: crate::maps::HashSet<RefKey> = gone.into_iter().cloned().collect();
    out.retain(|k, _| !gone.contains(k));
    out
}

/// draw_references as the pdfium digpdf is linked to draws them, packed by `stage references` (packed_references) into
/// src/references.bin: they are the same in every process, and drawn anew they took up a large part of a page's time
/// where a glyph's shape is read. They are drawn on the Linux the output is checked on, and used with the same version
/// of pdfium on every system, so a glyph is held against the same shapes wherever it is read.
static PACKED: &[u8] = include_bytes!("references.bin");

/// The version of the pdfium digpdf is linked to, as build.rs finds it: the build's number (chromium/7999 is 7999).
fn pdfium_version() -> u64 {
    env!("DIGPDF_PDFIUM_VERSION").parse().expect("the pdfium version")
}

/// draw_references, zlib-packed: the version of the pdfium that drew them, then each reference in its order - its
/// font, its character's place in like_chars, its scale - and its image.
pub fn packed_references(drawn: &IndexMap<RefKey, Vec<u8>>) -> Vec<u8> {
    use std::io::Write;
    let chars = like_chars();
    let mut raw = pdfium_version().to_le_bytes().to_vec();
    for ((f, c, s), img) in drawn {
        raw.push(*f as u8);
        raw.extend((chars.iter().position(|x| x == c).expect("a character of like_chars") as u16).to_le_bytes());
        raw.push(*s as u8);
        raw.extend(img);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(&raw).expect("packed");
    z.finish().expect("packed")
}

/// draw_references as they are packed in src/references.bin, or None where another version of pdfium drew them - a
/// version may draw a character otherwise - or none did.
pub fn packed_drawn() -> Option<IndexMap<RefKey, Vec<u8>>> {
    use std::io::Read;
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(PACKED).read_to_end(&mut raw).ok()?;
    if raw.len() < 8 || raw[..8] != pdfium_version().to_le_bytes() {
        return None;
    }
    let chars = like_chars();
    let n = (like_w() * like_h()) as usize;
    let mut out = IndexMap::default();
    for r in raw[8..].chunks(4 + n) {
        out.insert((r[0] as usize, chars[u16::from_le_bytes([r[1], r[2]]) as usize].clone(), r[3] as usize), r[4..].to_vec());
    }
    Some(out)
}

/// The reference shapes, and the keys of each character's and of each text's (reference_shapes).
pub struct References {
    pub shapes: IndexMap<RefKey, Shape>,
    pub of: IndexMap<String, Vec<RefKey>>,
    pub texts: IndexMap<String, Vec<RefKey>>,
    /// reference_stack: the keys of the shapes that have ink
    pub stack: Vec<RefKey>,
    /// their places in shapes, so a glyph is held against them without a key looked up
    pub stack_at: Vec<usize>,
}

thread_local! {
    static REFERENCES: RefCell<Option<Rc<References>>> = const { RefCell::new(None) };
    static FINE: RefCell<HashMap<RefKey, Option<Grey>>> = RefCell::new(HashMap::default());
}

/// The reference shapes (draw_references), as packed in src/references.bin or else drawn once in a process of their
/// own (apart::references), and the keys of each character's:
/// {key: shape}, {character: keys}, {text: keys} - the text a character is the same as in Unicode's compatibility
/// form, so the micro sign and the Greek mu are one (NFKC). With them the keys of those that have ink
/// (reference_stack).
pub fn reference_shapes() -> Rc<References> {
    if let Some(r) = REFERENCES.with(|r| r.borrow().clone()) {
        return r;
    }
    let drawn: IndexMap<RefKey, Vec<u8>> = packed_drawn().unwrap_or_else(crate::apart::references);
    let (w, h) = (like_w() as usize, like_h() as usize);
    let shapes: IndexMap<RefKey, Shape> = drawn.into_iter().map(|(k, v)| (k, like_shape(Grey { w, h, px: v }))).collect();
    let mut of: IndexMap<String, Vec<RefKey>> = IndexMap::default();
    let mut texts: IndexMap<String, Vec<RefKey>> = IndexMap::default();
    for k in shapes.keys() {
        of.entry(k.1.clone()).or_default().push(k.clone());
        texts.entry(unicode::normalize("NFKC", &k.1)).or_default().push(k.clone());
    }
    let stack_at: Vec<usize> = (0..shapes.len()).filter(|&i| shapes[i].ink != 0).collect();
    let stack = stack_at.iter().map(|&i| shapes.get_index(i).unwrap().0.clone()).collect();
    let r = Rc::new(References { shapes, of, texts, stack, stack_at });
    REFERENCES.with(|x| *x.borrow_mut() = Some(r.clone()));
    r
}


/// The reference (font, character, scale) as it is drawn, LIKE_FINE pixels to the cell of the grid, or None.
pub fn fine_reference(key: &RefKey) -> Option<Grey> {
    if let Some(v) = FINE.with(|f| f.borrow().get(key).cloned()) {
        return v;
    }
    let v = draw_characters(std::slice::from_ref(key), like_w() * LIKE_FINE, like_h() * LIKE_FINE).shift_remove(key);
    FINE.with(|f| f.borrow_mut().insert(key.clone(), v.clone()));
    v
}

/// How alike the shape a is to each of the shapes, whose ink's middles across are middles: the ink a and the shape
/// share over the ink of either, the shape set on a's middle across and on its baseline or a cell above or below
/// it, what it then has beyond the grid cut off. The ink is counted, so a likeness is the same number however it is
/// computed - shape by shape, as here, or all at once.
pub fn likeness_to(a: &Shape, shapes: &[&Grey], middles: &[f64]) -> Vec<f64> {
    let (w, h) = (like_w(), like_h());
    let am = a.middle.expect("a shape with ink");
    let wu = w as usize;
    let mut out = vec![0.0f64; shapes.len()];
    for (s, (img, m)) in shapes.iter().zip(middles).enumerate() {
        let dx = (am - m).round_ties_even() as i64;
        let (x0, x1) = (0.max(dx), w.min(w + dx));
        for dy in [-1i64, 0, 1] {
            let (y0, y1) = (0.max(dy), h.min(h + dy));
            // where the shape set dx right and dy down has no pixel, a's ink is either's alone: either starts as all
            // of a's ink and gains what the shape has over a where the two lie on each other
            let (mut either, mut shared) = (a.ink, 0i64);
            if x0 < x1 && y0 < y1 {
                let n = (x1 - x0) as usize;
                for y in y0..y1 {
                    let ga = &a.img.px[y as usize * wu + x0 as usize..][..n];
                    let gv = &img.px[(y - dy) as usize * wu + (x0 - dx) as usize..][..n];
                    let (mut e, mut sh) = (0u32, 0u32);
                    for (&g, &v) in ga.iter().zip(gv) {
                        e += (g.max(v) - g) as u32;
                        sh += g.min(v) as u32;
                    }
                    either += e as i64;
                    shared += sh as i64;
                }
            }
            let r = if either > 0 { shared as f64 / either.max(1) as f64 } else { 0.0 };
            if r > out[s] {
                out[s] = r;
            }
        }
    }
    out
}

/// How alike two shapes are: the ink they share over the ink of either, with b set on a's middle across and on its
/// baseline or a cell above or below it (likeness_to).
pub fn likeness(a: &Shape, b: &Shape) -> f64 {
    if a.ink == 0 || b.ink == 0 {
        return 0.0;
    }
    likeness_to(a, &[&b.img], &[b.middle.unwrap()])[0]
}

/// The glyph's likeness to every reference shape that is at least UNLIKE times as like it as the shape most like it:
/// {key: likeness}, in the order of a bound on the likeness from above - so of two shapes of a character equally like
/// the glyph, the one first in that order stands for it (glyph_read). A shape's ink row by row bounds its likeness -
/// what two shapes share in a row is at most the less ink of the two, what either has at least the more - set on the
/// baseline or a cell above or below it, as likeness sets it.
pub fn likenesses(g: &Shape, refs: &References) -> IndexMap<RefKey, f64> {
    let h = like_h() as usize;
    let keys = &refs.stack;
    let shapes: Vec<&Shape> = refs.stack_at.iter().map(|&i| refs.shapes.get_index(i).unwrap().1).collect();
    let imgs: Vec<&Grey> = shapes.iter().map(|s| &s.img).collect();
    let middles: Vec<f64> = shapes.iter().map(|s| s.middle.unwrap()).collect();
    let like = likeness_to(g, &imgs, &middles);
    let best = like.iter().copied().fold(0.0f64, |a, b| if b > a { b } else { a });
    // the bound orders only the shapes that are kept, so it is worked out for those alone
    let mut bound = vec![0.0f64; keys.len()];
    for k in (0..keys.len()).filter(|&k| like[k] >= UNLIKE * best) {
        let rows = &shapes[k].rows;
        for dy in [-1i64, 0, 1] {
            let q = |y: usize| {
                let src = y as i64 - dy;
                if 0 <= src && src < h as i64 { rows[src as usize] } else { 0 }
            };
            let either: i64 = g.rows.iter().enumerate().map(|(y, a)| *a.max(&q(y))).sum();
            let shared: i64 = g.rows.iter().enumerate().map(|(y, a)| *a.min(&q(y))).sum();
            let r = if either > 0 { shared as f64 / either.max(1) as f64 } else { 0.0 };
            if r > bound[k] {
                bound[k] = r;
            }
        }
    }
    let mut order: Vec<usize> = (0..keys.len()).filter(|&k| like[k] >= UNLIKE * best).collect();
    // sorted(zip(bound, keys, like), reverse=True): by the bound, then by the key - font, character, scale - from
    // the largest
    order.sort_by(|&x, &y| {
        let kx = (LIKE_FONTS[keys[x].0], &keys[x].1, LIKE_SCALES[keys[x].2]);
        let ky = (LIKE_FONTS[keys[y].0], &keys[y].1, LIKE_SCALES[keys[y].2]);
        bound[y].partial_cmp(&bound[x]).unwrap()
            .then_with(|| ky.0.cmp(kx.0)).then_with(|| ky.1.cmp(kx.1)).then_with(|| ky.2.partial_cmp(&kx.2).unwrap())
    });
    order.into_iter().map(|k| (keys[k].clone(), like[k])).collect()
}

/// Where the reference r fits the glyph g best, both as drawn: set on g's middle across, on its baseline or up to a
/// cell of the grid above or below it - (dx, dy), or None.
pub fn fine_place(g: &Grey, r: &Grey) -> Option<(i64, i64)> {
    fn middle(img: &Grey) -> Option<f64> {
        let cols: Vec<i64> = (0..img.w).map(|x| (0..img.h).map(|y| img.at(x, y) as i64).sum()).collect();
        let ink: i64 = cols.iter().sum();
        if ink != 0 { Some(cols.iter().enumerate().map(|(k, v)| v * k as i64).sum::<i64>() as f64 / ink as f64) } else { None }
    }
    let (cg, cr) = (middle(g)?, middle(r)?);
    let dx = py::round(cg - cr);
    let mut best: Option<(f64, (i64, i64))> = None;
    for dy in -LIKE_FINE..LIKE_FINE + 1 {
        let p = pasted(r, g.w, g.h, dx, dy);
        let either: i64 = g.px.iter().zip(&p.px).map(|(a, b)| *a.max(b) as i64).sum();
        let shared: i64 = g.px.iter().zip(&p.px).map(|(a, b)| *a.min(b) as i64).sum();
        let v = if either != 0 { shared as f64 / either as f64 } else { 0.0 };
        if best.is_none_or(|b| v > b.0) {
            best = Some((v, (dx, dy)));
        }
    }
    best.map(|b| b.1)
}

/// Whether the glyph, g as drawn, is the character of the reference kb rather than that of kc. The two are drawn in one
/// font at one size, so where the font draws the one it would draw the other, and are put where kb's character fits the
/// glyph best. There the glyph has that character - at least UNLIKE of its ink has the glyph's ink on it or a pixel
/// beside it - and where both have something of their own, it has of what only kc's has less than UNLIKE times what it
/// has of what only kb's has, as unlike is judged of the whole (glyph_read); where only kb's has, the glyph has at
/// least UNLIKE of it (a round dot is no comma: the comma's tail is its own, the full stop has nothing the comma
/// lacks); where only kc's has, the glyph has under 1 - UNLIKE of it. The glyph has a pixel where its ink is on it or
/// beside it, either way, so a part another font draws a little shorter is still had: the short arms of a »]« make it
/// no »|«. What only one of them has is its ink more than a pixel from the other's, so two characters drawn alike but
/// for their weight have nothing of their own, and a difference smaller than a cell of the grid is none: where neither
/// has anything of its own, they are not told apart.
pub fn told_apart(g: &Grey, kb: &RefKey, kc: &RefKey) -> bool {
    let (b, c) = (fine_reference(kb), fine_reference(kc));
    let at = match (&b, &c) {
        (Some(b), Some(_)) => fine_place(g, b),
        _ => None,
    };
    let Some(at) = at else { return false };
    let (b, c) = (b.unwrap(), c.unwrap());
    let near = max_filter(g, 3); // the glyph's ink and the pixel around it
    let cell = (LIKE_FINE * LIKE_FINE) as f64;
    let ink = |img: &Grey| inked(&pasted(img, g.w, g.h, at.0, at.1));
    let fill = |img: &Grey, wh: &Grey, n: f64| pixel_sum(&multiplied(img, wh)) as f64 / (255.0 * n);
    let (pb, pc) = (ink(&b), ink(&c));
    let only_b = subtracted(&pb, &max_filter(&pc, 3));
    let only_c = subtracted(&pc, &max_filter(&pb, 3));
    let (nb, nc) = (pixel_sum(&only_b) as f64 / 255.0, pixel_sum(&only_c) as f64 / 255.0);
    let whole = fill(&near, &pb, py::max(1.0, pixel_sum(&pb) as f64 / 255.0));
    if (nb < cell && nc < cell) || whole < UNLIKE {
        return false;
    }
    if nb >= cell && nc >= cell {
        return fill(&near, &only_c, nc) < UNLIKE * fill(&near, &only_b, nb);
    }
    if nb >= cell {
        return fill(&near, &only_b, nb) >= UNLIKE;
    }
    fill(&near, &only_c, nc) < 1.0 - UNLIKE
}

/// What the glyph's shape says of it, given the character c (U+FFFD for none): (whether it is unlike c, the character
/// it clearly is or None). It is unlike c where its likeness to c - to any character that is c in Unicode's
/// compatibility form - is under UNLIKE times its likeness to the character it looks most like. It is clearly that
/// character where it shares more ink with it than either has alone, has nothing of its own - less than a cell of the
/// grid of its ink lies more than a cell from the character's, put where it fits the glyph best, or in a counter the
/// character's ink closes: a star is no bullet, »≥« with its bar under it no »>«, »≅« no »=«, and the bar inside an
/// italic »θ« no »0« - and every other character at least UNLIKE times as like it is told apart from it (told_apart),
/// drawn in one font at one size with it - in the font and size where the glyph's character fits it best. A character
/// no standard font draws at the size of the other is not told apart from it: a Latin letter from the Greek one it
/// looks like. A bar - a character whose ink fills at least UNLIKE of its box, a box at least twice as long as it is
/// wide - differs from its kin (»-«, »–«, »—«, »_«, »¯«, »|«, Helvetica's »l«) only in its length and height, which the
/// grid lets a font set (LIKE_SCALES, a cell up or down): it is not read, nor is a glyph read as one - the small arrow
/// over a vector is no »_«. A glyph the frame does not hold whole (fine is None) is not read. No likeness is more than
/// 1, so a glyph at least UNLIKE like c is not unlike it, and is not held against every other shape: its likeness to
/// c's shapes decides it. Held against all of them, a page of a few hundred such glyphs took minutes.
pub fn glyph_read(g: &Shape, fine: Option<&Grey>, c: &str, refs: &References) -> (bool, Option<String>) {
    let mut own = 0.0;
    if c != "\u{fffd}" {
        own = refs.texts.get(&unicode::normalize("NFKC", c)).map(|ks| ks.iter().map(|k| likeness(g, &refs.shapes[k])).fold(None, |a: Option<f64>, b| Some(match a { None => b, Some(a) => py::max(a, b) }))).flatten().unwrap_or(0.0);
        if own >= UNLIKE {
            return (false, None);
        }
    }
    let found = likenesses(g, refs);
    let mut per: IndexMap<String, (f64, RefKey)> = IndexMap::default();
    for (k, &v) in &found {
        let t = unicode::normalize("NFKC", &k.1);
        if v > per.get(&t).map(|p| p.0).unwrap_or(0.0) {
            per.insert(t, (v, k.clone()));
        }
    }
    if per.is_empty() {
        return (false, None);
    }
    let (best_t, (best, kb)) = py::max_by_key(per.iter(), |x| x.1.0).map(|(t, v)| (t.clone(), v.clone())).unwrap();
    let unlike = if c == "\u{fffd}" {
        true
    } else {
        let u = own < UNLIKE * best;
        if !u {
            return (false, None);
        }
        u
    };
    let Some(fine) = fine else { return (unlike, None) };
    if 2.0 * best < 1.0 {
        return (unlike, None); // it shares less ink with the character than the two have alone
    }
    let b = fine_reference(&kb);
    let at = b.as_ref().and_then(|b| fine_place(fine, b));
    let Some(at) = at else { return (unlike, None) };
    let b = b.unwrap();
    if let Some(bx) = ink_box(&inked(&b)) {
        let (w, h) = (bx.2 - bx.0, bx.3 - bx.1);
        if pixel_sum(&inked(&cropped(&b, bx.0, bx.1, bx.2, bx.3))) as f64 / (w * h) as f64 / 255.0 >= UNLIKE && w.max(h) >= 2 * w.min(h) {
            return (unlike, None); // a bar
        }
    }
    let p = inked(&pasted(&b, fine.w, fine.h, at.0, at.1));
    let ink = inked(fine);
    let own_ink = subtracted(&ink, &max_filter(&p, (2 * LIKE_FINE + 1) as usize));
    let held = pasted(&max_filter(&p, 3), fine.w + 2, fine.h + 2, 1, 1); // the counters: paper the character's ink closes
    let held = flood(&held, 0, 0, 255);
    let mut paper = cropped(&held, 1, 1, held.w as i64 - 1, held.h as i64 - 1);
    for v in paper.px.iter_mut() {
        *v = 255 - *v;
    }
    let inside = multiplied(&paper, &ink);
    let cellpx = (LIKE_FINE * LIKE_FINE) as f64;
    if pixel_sum(&own_ink) as f64 / 255.0 >= cellpx || pixel_sum(&inside) as f64 / 255.0 >= cellpx {
        return (unlike, None);
    }
    let mut like: IndexMap<RefKey, f64> = IndexMap::default();
    for t in per.keys() {
        if *t == best_t {
            continue;
        }
        let pairs: Vec<(RefKey, RefKey)> = refs.texts[&best_t].iter().flat_map(|kb_| {
            refs.texts[t].iter().filter(move |kc| kc.0 == kb_.0 && kc.2 == kb_.2).map(move |kc| (kb_.clone(), kc.clone()))
        }).collect();
        if pairs.is_empty() {
            return (unlike, None);
        }
        for (k, _) in &pairs {
            if !like.contains_key(k) {
                let v = found.get(k).copied().filter(|v| *v != 0.0).unwrap_or_else(|| likeness(g, &refs.shapes[k]));
                like.insert(k.clone(), v);
            }
        }
        let top = py::max_of(pairs.iter().map(|(k, _)| like[k]));
        if !pairs.iter().filter(|(k, _)| like[k] == top).all(|(k, kc)| told_apart(fine, k, kc)) {
            return (unlike, None);
        }
    }
    (unlike, Some(kb.1.clone()))
}

/// The shape glyph i draws on page n, on the grid around its origin, and as it is drawn (None where its box reaches
/// out of the frame, so the frame does not hold it whole: a bracket drawn taller than an em), or None: the page drawn
/// with the glyph's text object and without it, as glyphs_shown does, and what changes in the glyph's box and the
/// pixel around it - the glyph's own ink, scaled to its strongest change, whatever its colour and whatever lies under
/// it. Only an upright glyph, not turned or slanted by its matrix.
pub fn glyph_shape(doc: &Document, n: usize, page: &Page, tp: &TextPage, objects: &HashMap<usize, usize>, i: usize) -> Option<(Shape, Option<Grey>)> {
    let mut mx = R::FS_MATRIX::default();
    let (mut ox, mut oy) = (0f64, 0f64);
    if !tp.matrix(i, &mut mx) || mx.b != 0.0 || mx.c != 0.0 || mx.a <= 0.0 || mx.d <= 0.0 {
        return None;
    }
    let em = tp.font_size(i) * mx.a as f64;
    let k = objects.get(&(unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) } as usize)).copied();
    let k = match k {
        Some(k) if em > 0.0 => k,
        _ => return None,
    };
    unsafe { R::FPDFText_GetCharOrigin(tp.raw, i as i32, &mut ox, &mut oy) };
    let (l, b, r, t) = tp.charbox(i).expect("Failed to get charbox.");
    let frame = (ox + LIKE_FRAME[0] * em, oy + LIKE_FRAME[1] * em, ox + LIKE_FRAME[2] * em, oy + LIKE_FRAME[3] * em);
    let zoom = (LIKE_CELLS * LIKE_FINE) as f64 / em;
    let (shown, st, w, h, _) = page_window(page, frame, zoom, 0);
    let without = {
        let again = crate::page::page_again(doc, n);
        let objs = again.objects(6);
        let obj = objs[k].raw;
        unsafe {
            let mode = R::FPDFTextObj_GetTextRenderMode(obj);
            R::FPDFTextObj_SetTextRenderMode(obj, if mode >= 4 { R::FPDF_TEXTRENDERMODE_CLIP } else { R::FPDF_TEXTRENDERMODE_INVISIBLE });
        }
        page_window(&again, frame, zoom, 0).0
    };
    let change = grey_change(&shown, &without, w as usize, h as usize, st);
    let (i0, i1) = (0.max(((l - frame.0) * zoom) as i64 - 1), w.min(((r - frame.0) * zoom) as i64 + 2));
    let (j0, j1) = (0.max(((frame.3 - t) * zoom) as i64 - 1), h.min(((frame.3 - b) * zoom) as i64 + 2));
    if i1 <= i0 || j1 <= j0 {
        return None;
    }
    // a glyph that does not show, by the measure glyphs_shown takes, has no shape: a space the font codes as »-«
    // changes the page by a stray pixel of the letter beside it (»Overview- of-the-«), or by the tail of an italic
    // letter of its own text object that reaches into its box (»Decision-«) - so what lies in the boxes of the glyphs
    // beside it in its text object is theirs
    let mut mask = cropped(&change, i0, j0, i1, j1);
    for v in mask.px.iter_mut() {
        *v = if *v as i32 > COLOUR_TOL { 255 } else { 0 };
    }
    let obj = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) } as usize;
    for j in i.saturating_sub(4)..tp.count_chars().min(i + 5) {
        if j == i || unsafe { R::FPDFText_GetTextObject(tp.raw, j as i32) } as usize != obj {
            continue;
        }
        let u = unsafe { R::FPDFText_GetUnicode(tp.raw, j as i32) };
        if char::from_u32(u).is_some_and(py::isspace) {
            continue;
        }
        let (jl, jb, jr, jt) = tp.charbox(j).expect("Failed to get charbox.");
        mask = fill_box(&mask, (jl - frame.0) * zoom - i0 as f64, (frame.3 - jt) * zoom - j0 as f64, (jr - frame.0) * zoom - i0 as f64,
                        (frame.3 - jb) * zoom - j0 as f64, 0);
    }
    let nonzero = |g: &Grey| g.px.iter().filter(|&&v| v != 0).count() as i64;
    if nonzero(&mask) * GRID * GRID < (i1 - i0) * (j1 - j0)
        || nonzero(&box_resize(&mask, 1, (j1 - j0) as usize)) * GRID < j1 - j0
        || nonzero(&box_resize(&mask, (i1 - i0) as usize, 1)) * GRID < i1 - i0 {
        return None;
    }
    let mut ink = pasted(&cropped(&change, i0, j0, i1, j1), w as usize, h as usize, i0, j0);
    let strongest = ink.max() as i64;
    if strongest == 0 {
        return None;
    }
    for v in ink.px.iter_mut() {
        *v = 255.min(*v as i64 * 255 / strongest) as u8;
    }
    let whole = frame.0 <= l && r <= frame.2 && frame.1 <= b && t <= frame.3;
    let (lw, lh) = (like_w() as usize, like_h() as usize);
    Some((like_shape(box_resize(&ink, lw, lh)), if whole { Some(box_resize(&ink, lw * LIKE_FINE as usize, lh * LIKE_FINE as usize)) } else { None }))
}

/// What a glyph is asked about by: its font, the character pdfium gives (U+FFFD where the glyph has none), and for
/// one without a character its code.
pub type AskKey = (Option<usize>, String, Option<i64>);

/// What the page shows for the keys of asked - {key: (the character pdfium gives, U+FFFD where the glyph has none,
/// the glyphs of that font and code)}: {key: the character the glyph's shape clearly is, or None} for every key whose
/// glyph is not the character it is given (glyph_read), and for every key without a character whose shape is read.
/// The glyphs are tried in turn until one can be measured, and a glyph found unlike, or read, is checked on the next
/// as well, so one glyph half covered by another does not condemn the font: the key is unlike where both are, and
/// read where both are read the same. A character no standard font draws, and a page turned by /Rotate, are not
/// judged.
pub fn glyphs_unlike(doc: &Document, n: usize, page: &Page, tp: &TextPage, asked: &IndexMap<AskKey, (String, Vec<i64>)>) -> IndexMap<AskKey, Option<String>> {
    if unsafe { R::FPDFPage_GetRotation(page.raw) } != 0 {
        return IndexMap::default();
    }
    let refs = reference_shapes();
    let objects: HashMap<usize, usize> = page.objects(6).iter().enumerate().map(|(k, o)| (o.raw as usize, k)).collect();
    let mut out = IndexMap::default();
    for (key, (c, glyphs)) in asked {
        if c != "\u{fffd}" && !refs.of.contains_key(c) {
            continue;
        }
        let mut seen: Vec<(bool, Option<String>)> = vec![];
        for &i in glyphs {
            let Some(got) = glyph_shape(doc, n, page, tp, &objects, i as usize) else { continue };
            if got.0.ink == 0 {
                continue;
            }
            seen.push(glyph_read(&got.0, got.1.as_ref(), c, &refs));
            let last = seen.last().unwrap();
            if seen.len() == 2 || !last.0 || last.1.is_none() && c == "\u{fffd}" {
                break;
            }
        }
        if seen.is_empty() {
            continue;
        }
        let read = if seen.iter().all(|s| s.1 == seen[0].1) { seen[0].1.clone() } else { None };
        if c == "\u{fffd}" {
            if read.is_some() {
                out.insert(key.clone(), read);
            }
        } else if seen.iter().all(|s| s.0) {
            out.insert(key.clone(), read);
        }
    }
    out
}
