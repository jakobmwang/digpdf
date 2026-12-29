//! Step 1, the raw data from pdfium: its characters as glyphs, with their boxes, fonts, looks and links
//! (glyphs_read and the readers of a glyph's font and look it calls).
use crate::fonts::{file_glyph_names, glyph_char, glyph_names, os2_weight, program_italic, sfnt_tables, Programs, simple_fonts, twin_chars, FileNames, ProgramNames,
                   TwinChars, EM_UNIT};
use crate::geometry::{rotate1, rotate_box};
use crate::hidden::Ways;
use crate::links::Link;
use crate::pdfium::{TextPage, R};
use crate::py;
use crate::records::{Glyph, G, Rec};
use crate::unicode;
use crate::maps::{IndexMap, IndexSet};
use std::cell::OnceCell;
use std::collections::BTreeSet;
use crate::maps::HashMap;
use std::rc::Rc;

pub const SOFT_BREAK: [char; 2] = ['\u{2}', '\u{fffe}'];
/// The font descriptor's ForceBold flag (bit 19): bold said by flag alone.
pub const FORCE_BOLD: i32 = 0x40000;
/// Text drawn with a stroke: synthetic bold (Geoteknisk rapport, Word's Calibri Light titles).
pub const STROKE_MODES: [i32; 4] = [R::FPDF_TEXTRENDERMODE_STROKE, R::FPDF_TEXTRENDERMODE_FILL_STROKE, R::FPDF_TEXTRENDERMODE_STROKE_CLIP,
                                    R::FPDF_TEXTRENDERMODE_FILL_STROKE_CLIP];
/// x glyph height: a glyph whose matrix leans its top this far over is drawn slanted, an italic of the writer's.
/// Measured over the test documents: italics made so lean 6 to 23 degrees, labels of a chart turned on a curve 1 to 2.
pub const SLANT: f64 = 0.1;
/// How a glyph looks (looks, word_decorations): the bits of a word's runs (inline_runs).
pub const BOLD: i64 = 1;
pub const ITALIC: i64 = 2;
pub const UNDERLINE: i64 = 4;
pub const STRIKE: i64 = 8;
/// raised and lowered text (scripts_of)
pub const SUP: i64 = 16;
pub const SUB: i64 = 32;
/// x glyph height: two pieces of one word whose baselines are closer stand on the same baseline (NOISE,
/// defined with the gaps).
pub const NOISE: f64 = 0.001;

// A face's name says how it is drawn where its writer put it there (looks): bold in »Arial-BoldMT«,
// »TimesNewRoman,Bold«, »NimbusRomNo9L-Medi«, »NimbusSanL-Bol«, »HelveticaNeueLTPro-Bd«, TeX's »CMBX10« and »CMB10«, a
// style after a full stop »AdvOT041ce648.B«; italic in »Arial-ItalicMT«, »NimbusRomNo9L-ReguItal«, »MinionPro-It«,
// »GulliverIT«, TeX's »CMTI10«, »CMMI10«, »CMSL10«, »AdvOT02ce3bbb.I«. A medium is no bold (»Roboto-Medium«, its
// program's weight 500), and »ITC« is no italic (»ErasITC-Bold«)
pub fn bold_face() -> &'static fancy_regex::Regex {
    static R_: std::sync::OnceLock<fancy_regex::Regex> = std::sync::OnceLock::new();
    R_.get_or_init(|| fancy_regex::Regex::new(concat!(
        r"(?i:bold|black|heavy|demi|extrab|ultra(?!light|thin)|medi(?!um|a)|bx\d",
        r"|(?<![a-z])(?:cm|sf|ec|lm)(?:b|bx|bsy|mib|ssbx|bxti|bxsl)\d)",
        r"|(?:(?<=[a-z0-9])|(?<=[-_,. ]))(?:Bd|Bol|Blk|Hv)(?![a-z])|(?<=[-_.])(?:B|BI|b|bi)$")).unwrap())
}

pub fn italic_face() -> &'static fancy_regex::Regex {
    static R_: std::sync::OnceLock<fancy_regex::Regex> = std::sync::OnceLock::new();
    R_.get_or_init(|| fancy_regex::Regex::new(concat!(
        r"(?i:italic|oblique|kursiv|slanted|inclined",
        r"|(?<![a-z])(?:cm|sf|ec|lm)(?:ti|mi|mib|sl|itt|bxti|bxsl|bi|it|ssi)\d)",
        r"|(?:(?<=[a-z0-9])|(?<=[-_,. ]))(?:Ital|Ita|Obl|Obli|Slant|It|IT)(?![A-Za-z])|(?<=[-_.])(?:I|BI|i|bi)$")).unwrap())
}

/// A font name without the embedding-subset prefix ("BCDIEE+ArialMT" and "ArialMT" are the same face).
pub fn face(name: Option<&str>) -> String {
    let n = name.unwrap_or("");
    match n.split_once('+') {
        Some((_, rest)) => rest.to_string(),
        None => n.to_string(),
    }
}

/// The names the file gives its fonts' codes, the characters twins give the glyphs of fonts without a map, and which of
/// its fonts are simple ones (simple_fonts), each read once and only for a file that needs them (page_texts' `own`).
pub struct Own {
    data: Rc<Vec<u8>>,
    names: OnceCell<Rc<FileNames>>,
    twins: OnceCell<Rc<TwinChars>>,
    simple: OnceCell<Rc<IndexMap<String, bool>>>,
}

impl Own {
    pub fn new(data: Rc<Vec<u8>>) -> Own {
        Own { data, names: OnceCell::new(), twins: OnceCell::new(), simple: OnceCell::new() }
    }
    pub fn simple(&self) -> Rc<IndexMap<String, bool>> {
        self.simple.get_or_init(|| Rc::new(simple_fonts(&self.data))).clone()
    }
    pub fn get(&self) -> Rc<FileNames> {
        self.names.get_or_init(|| Rc::new(file_glyph_names(&self.data))).clone()
    }
    pub fn twins(&self) -> Rc<TwinChars> {
        self.twins.get_or_init(|| Rc::new(twin_chars(&self.data))).clone()
    }
}

/// The text a pdfium call writes into a buffer of k bytes (k or 1): decoded as UTF-8 leaving out what is none, the
/// NULs at its end cut off.
fn buffer_text(mut get: impl FnMut(*mut std::ffi::c_void, usize) -> usize) -> String {
    let k = get(std::ptr::null_mut(), 0);
    let n = if k == 0 { 1 } else { k };
    let mut buf = vec![0u8; n];
    get(buf.as_mut_ptr() as *mut _, n);
    py::utf8_ignore(&buf).trim_end_matches('\0').to_string()
}

/// The glyph is drawn with a stroke as well as its fill (text render mode 1, 2, 5, 6): synthetic bold, a light face
/// thickened by the writer. Judged per text object, which the glyph is asked for.
pub fn is_stroked(i: usize, tp: &TextPage, stroked: &mut HashMap<usize, bool>) -> bool {
    let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
    let key = o as usize; // 0 for none
    *stroked.entry(key).or_insert_with(|| !o.is_null() && STROKE_MODES.contains(&unsafe { R::FPDFTextObj_GetTextRenderMode(o) }))
}

/// The glyph is drawn: its render mode is not invisible (3, 7), and it is not an OCR layer's (ocr). An OCR layer is
/// text set over or under the image it was read from (hidden_glyphs), and its font is the OCR engine's choice, not
/// the type on the page.
pub fn is_drawn(i: usize, tp: &TextPage, ocr: &BTreeSet<usize>, shown: &mut HashMap<usize, bool>) -> bool {
    if ocr.contains(&i) {
        return false;
    }
    let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
    let key = o as usize;
    *shown.entry(key).or_insert_with(|| !o.is_null() && ![3, 7].contains(&unsafe { R::FPDFTextObj_GetTextRenderMode(o) }))
}

/// Font name, weight and italic flag of glyph i. The name carries the style only when the writer put it there
/// ("Arial-BoldMT"); CID fonts are called "F1", "F2", so the weight (pdfium's, from the font descriptor), the
/// descriptor's italic flag (bit 7) and the slant the embedded font program says it has (font_programs) are read as
/// well. Weights are not on a fixed scale (220 regular / 235 bold on one page, 260 / 265 on another): they are compared
/// within a page, never against a threshold. Bold is said in five ways in the test documents, and its signals are
/// normalised for weight_of: the name (weight_of), the descriptor's weight, the embedded font program's weight class
/// (font_programs), the descriptor's ForceBold flag ("Verdana" at 400 with the flag set on every bold line), and a
/// stroke drawn around the fill (is_stroked: Geoteknisk rapport's "Sag" and "Emne" in FuturaBT-Light, Word's title
/// style in Calibri Light).
pub fn font_name(i: usize, tp: &TextPage, programs: &Programs, flags: &mut i32, stroked: &mut HashMap<usize, bool>) -> (String, i64, bool) {
    let weights = &programs.weights;
    let name = buffer_text(|buf, n| unsafe { R::FPDFText_GetFontInfo(tp.raw, i as i32, buf, n as _, flags) as usize });
    let mut wt = unsafe { R::FPDFText_GetFontWeight(tp.raw, i as i32) } as i64;
    if !weights.is_empty() && !(100..=1000).contains(&wt) {
        if let Some(&w) = weights.get(&name) {
            wt = w; // the font program's weight where the descriptor's is off the scale (font_programs)
        }
    }
    if (*flags & FORCE_BOLD != 0 || is_stroked(i, tp, stroked)) && !((100..=1000).contains(&wt) && wt >= 600) {
        wt = 700;
    }
    let low = unicode::lower(&name);
    let italic = *flags & 64 != 0 || low.contains("italic") || low.contains("oblique") || programs.italic.contains(&name);
    (name, wt, italic)
}

/// What looks keeps between glyphs: the fonts' looks, and the text objects' fills.
#[derive(Default)]
pub struct Said {
    pub said: HashMap<usize, i64>,
    pub filled: HashMap<usize, bool>,
}

/// How the glyph is drawn, as a reader sees it beside the text around it: bold and italic (BOLD, ITALIC), the facts
/// carried into the written text (styled). Each is said where it is said, and none of them by pdfium's weight, which
/// pdfium takes from the stem width the file gives, or guesses: it weighs Computer Modern's regular CMR10 744 on every
/// page of a paper, Cambria 690 and 952 (its program says 400). Bold is said by the face's name (BOLD_FACE:
/// »TimesNewRoman,Bold« is drawn bold from the regular program it embeds), by the weight the font's own program gives
/// itself, where the file embeds it (os2_weight, 600 and up: Word's »CIDFont+F3«), by the descriptor's ForceBold flag
/// on a font the file does not embed, which is drawn from a bold face of the reader's (»Verdana«), and by a stroke
/// drawn around the fill in its colour: Word's bold of a face without one (»Narkisim«, »Calibri Light«), a title in
/// SimSun. A copy drawn over the glyph a fraction of a point off makes it bold too (words_in_stream). Italic is said by
/// the descriptor's italic angle, by the name (ITALIC_FACE: a page cut out of a paper lost CMTI10's angle), by the
/// font's own program where the file embeds it, when its style and its angle both say italic (program_italic: Word's
/// »CIDFont+F5«), and by a matrix that slants the glyph (SLANT). Not by the descriptor's italic flag alone: DejaVuSans
/// sets it on its upright face. An OCR layer's glyph draws nothing and looks no way.
pub fn looks(i: usize, tp: &TextPage, ocr: &BTreeSet<usize>, mx: &mut R::FS_MATRIX, said: &mut Said, shown: &mut HashMap<usize, bool>) -> i64 {
    let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
    if o.is_null() || !is_drawn(i, tp, ocr, shown) {
        return 0;
    }
    let f = unsafe { R::FPDFTextObj_GetFont(o) };
    let mut out = 0;
    let key = f as usize;
    if !f.is_null() && !said.said.contains_key(&key) {
        let name = face(Some(&buffer_text(|buf, n| unsafe { R::FPDFFont_GetBaseFontName(f, buf as *mut _, n) })));
        let embedded = unsafe { R::FPDFFont_GetIsEmbedded(f) } != 0;
        let mut bold = bold_face().is_match(&name).unwrap_or(false) || (unsafe { R::FPDFFont_GetFlags(f) } & FORCE_BOLD != 0 && !embedded);
        let mut angle: i32 = 0;
        let mut italic = (unsafe { R::FPDFFont_GetItalicAngle(f, &mut angle) } != 0 && angle != 0) || italic_face().is_match(&name).unwrap_or(false);
        let mut size: usize = 0;
        if !(bold && italic) && embedded && unsafe { R::FPDFFont_GetFontData(f, std::ptr::null_mut(), 0, &mut size) } != 0 && size != 0 {
            let mut data = vec![0u8; size];
            unsafe { R::FPDFFont_GetFontData(f, data.as_mut_ptr(), size, &mut size) };
            bold |= os2_weight(&data).unwrap_or(0) >= 600;
            italic |= program_italic(&data);
        }
        said.said.insert(key, BOLD * bold as i64 | ITALIC * italic as i64);
    }
    if !f.is_null() {
        out |= said.said.get(&key).copied().unwrap_or(0);
    }
    let okey = o as usize;
    if !said.filled.contains_key(&okey) {
        let mode = unsafe { R::FPDFTextObj_GetTextRenderMode(o) };
        let v = (mode == R::FPDF_TEXTRENDERMODE_FILL_STROKE || mode == R::FPDF_TEXTRENDERMODE_FILL_STROKE_CLIP) && {
            let (mut s, mut fl) = ([0u32; 4], [0u32; 4]);
            let stroke = unsafe { R::FPDFPageObj_GetStrokeColor(o, &mut s[0], &mut s[1], &mut s[2], &mut s[3]) } != 0;
            stroke && unsafe { R::FPDFPageObj_GetFillColor(o, &mut fl[0], &mut fl[1], &mut fl[2], &mut fl[3]) } != 0 && s[..3] == fl[..3]
        };
        said.filled.insert(okey, v);
    }
    if said.filled[&okey] {
        out |= BOLD;
    }
    if tp.matrix(i, mx) {
        let (a, b, c, d) = (mx.a as f64, mx.b as f64, mx.c as f64, mx.d as f64);
        let turn = (a * d - b * c).abs();
        if turn > 0.0 && (a * c + b * d).abs() >= SLANT * turn {
            out |= ITALIC;
        }
    }
    out
}

/// The font's family name from its descriptor - what a font without a name says about itself: »CIDFont+F2« is »Mathcad
/// UniMath Prime«.
pub fn family(i: usize, tp: &TextPage, families: &mut HashMap<usize, String>) -> String {
    let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
    let f = if o.is_null() { std::ptr::null_mut() } else { unsafe { R::FPDFTextObj_GetFont(o) } };
    let key = f as usize;
    families.entry(key).or_insert_with(|| {
        if f.is_null() { String::new() } else { buffer_text(|buf, n| unsafe { R::FPDFFont_GetFamilyName(f, buf as *mut _, n) }) }
    }).clone()
}

/// The symbol font of a known table (symbols::known) that glyph i is set in, by its family: the family its program
/// gives itself where the file embeds the program and the program names one - Word's »CIDFont+F4« is Symbol's program
/// - and otherwise the font's own name (BaseFont), as pdfium's family for a font the file does not embed is the one it
/// draws in its place (»Chrom Symbol OTF« for »Symbol«). None for any other font. Kept for each font (symbol_fonts).
fn symbol_font<'a>(i: usize, tp: &TextPage, symbol_fonts: &'a mut HashMap<usize, Option<String>>) -> Option<&'a str> {
    let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
    let f = if o.is_null() { std::ptr::null_mut() } else { unsafe { R::FPDFTextObj_GetFont(o) } };
    symbol_fonts.entry(f as usize).or_insert_with(|| {
        if f.is_null() {
            return None;
        }
        let program = if unsafe { R::FPDFFont_GetIsEmbedded(f) } != 0 {
            buffer_text(|buf, n| unsafe { R::FPDFFont_GetFamilyName(f, buf as *mut _, n) })
        } else {
            String::new()
        };
        let name = if !program.trim().is_empty() {
            program
        } else {
            buffer_text(|buf, n| unsafe { R::FPDFFont_GetBaseFontName(f, buf as *mut _, n) })
        };
        crate::symbols::known(&name).then_some(name)
    }).as_deref()
}

/// Whether glyph i is set in a simple font of the file (fonts::simple_fonts), one byte for each code, by the program
/// the file embeds; not for a font the file does not embed, whose program is the one pdfium draws in its place, nor in
/// a file lopdf cannot read. Kept for each font (simple).
fn simple_font(i: usize, tp: &TextPage, own: Option<&Own>, simple: &mut HashMap<usize, bool>) -> bool {
    let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
    let f = if o.is_null() { std::ptr::null_mut() } else { unsafe { R::FPDFTextObj_GetFont(o) } };
    *simple.entry(f as usize).or_insert_with(|| {
        let Some(own) = own.filter(|_| !f.is_null() && unsafe { R::FPDFFont_GetIsEmbedded(f) } != 0) else { return false };
        let mut size: usize = 0;
        if unsafe { R::FPDFFont_GetFontData(f, std::ptr::null_mut(), 0, &mut size) } == 0 || size == 0 {
            return false;
        }
        let mut data = vec![0u8; size];
        unsafe { R::FPDFFont_GetFontData(f, data.as_mut_ptr(), size, &mut size) };
        own.simple().get(&sha1_smol::Sha1::from(&data).digest().to_string()).copied().unwrap_or(false)
    })
}

/// The sign a glyph's character in a symbol font shows (symbol_font), where the character is the font's code and no
/// character of the text: a character at F000 to F0FF, where the file maps the code into the private use area as
/// Word does (»\u{f0b7}« for Symbol's bullet, »\u{f0d8}« for Wingdings' arrowhead), by its low byte; and a character
/// from 0x21 to 0xFF that the font shows at no code (symbols::shows), where the file maps the code to itself - a
/// Latin letter in Symbol, whose letters are Greek - or maps nothing and pdfium gives the code (glyphs_read: in a
/// simple font only). A character the font shows stays as it is - »×« in Symbol is the sign at its code 0xB4 - and so
/// does a code the table gives no sign.
fn symbol_sign(font: &str, c: char) -> Option<char> {
    let p = c as u32;
    if (0xF000..=0xF0FF).contains(&p) {
        crate::symbols::sign(font, p - 0xF000)
    } else if (0x21..=0xFF).contains(&p) && !crate::symbols::shows(font, c) {
        crate::symbols::sign(font, p)
    } else {
        None
    }
}

/// The glyph's fill colour as (r, g, b), or None. Carried on the word for the measurements; no rule reads it.
pub fn fill_colour(i: usize, tp: &TextPage) -> Option<(u32, u32, u32)> {
    let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
    if unsafe { R::FPDFText_GetFillColor(tp.raw, i as i32, &mut r, &mut g, &mut b, &mut a) } != 0 { Some((r, g, b)) } else { None }
}

/// A font's names as name_of keeps them: its program's, and the file's for its program.
pub type FontNames = HashMap<usize, (ProgramNames, Option<(IndexMap<i64, Option<String>>, bool)>)>;

/// The glyph's font and the name it is drawn by (glyph_char), for a glyph pdfium has no map for: pdfium then gives the
/// glyph's code as its character - »6« for TeX's »lessorequalslant« (⩽, MSAM10), »P« for »summationtext« (∑, CMEX10),
/// »k« for »bardbl« (‖, CMSY10) - and a reader takes the code for a letter the page does not show (»n 6 3« for »n ⩽
/// 3«): (font, character or None, whether the named glyph is the one drawn, or None for a glyph that cannot be
/// measured). The font is None where the file names the code itself.
///
/// The name the file gives the code (file_glyph_names) is the glyph drawn: the page is drawn by the file's encoding.
/// Where the file names nothing, the font's own program names its codes (glyph_names) - but its encoding is the one the
/// page is drawn by only where the file does not give its own, and where pikepdf finds no font of the file with the
/// program, the file may still give one: there the program can name another glyph at the code (»braceleftbt« for the ⋃
/// drawn at »[«). So the named glyph must be the one drawn: its advance in the program is the advance pdfium gives the
/// glyph - its loose box - to within the thousandth of an em a file writes its widths in, or, where the glyph's ink
/// reaches past its advance (an integral's tail, TeX's negation slash with no advance at all) and the loose box ends
/// with the ink, no wider than it. Measured over the test documents: 4264 named glyphs agree to the thousandth, 811
/// have ink past the advance, and the 33 left are names of glyphs the program does not have, or of another width (the
/// glyph drawn is another). An upright glyph only.
pub fn name_of(i: usize, code: i64, tp: &TextPage, own: Option<&Own>, loose: &mut R::FS_RECTF, mx: &mut R::FS_MATRIX,
               names: &mut FontNames) -> (Option<usize>, Option<String>, Option<bool>) {
    let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
    let f = if o.is_null() { std::ptr::null_mut() } else { unsafe { R::FPDFTextObj_GetFont(o) } };
    if f.is_null() {
        return (None, None, None);
    }
    let key = f as usize;
    if !names.contains_key(&key) {
        let mut size: usize = 0;
        let mut data = vec![];
        if unsafe { R::FPDFFont_GetFontData(f, std::ptr::null_mut(), 0, &mut size) } != 0 && size != 0 {
            data = vec![0u8; size];
            unsafe { R::FPDFFont_GetFontData(f, data.as_mut_ptr(), size, &mut size) };
        }
        let file = match own {
            Some(own) if !data.is_empty() => own.get().get(&sha1_smol::Sha1::from(&data).digest().to_string()).cloned(),
            _ => None,
        };
        names.insert(key, (glyph_names(&data), file));
    }
    let (program, file) = &names[&key];
    if let Some(file) = file {
        if let Some(n) = file.0.get(&code) {
            return (None, n.as_ref().and_then(|n| glyph_char(Some(n))), Some(true));
        }
    }
    if file.as_ref().is_some_and(|f| !f.1) || program.is_empty() {
        return (Some(key), None, None);
    }
    let (name, advance) = match program.get(&code) {
        Some((n, a)) => (Some(n.clone()), *a),
        None => (None, None),
    };
    let Some(advance) = advance else { return (Some(key), None, Some(false)) };
    if !tp.matrix(i, mx) || mx.b != 0.0 || mx.c != 0.0 {
        return (Some(key), None, None);
    }
    let size = tp.font_size(i) * (mx.a as f64).abs();
    if size <= 0.0 {
        return (Some(key), None, None);
    }
    unsafe { R::FPDFText_GetLooseCharBox(tp.raw, i as i32, loose) };
    let ink = tp.charbox(i).expect("Failed to get charbox.");
    let drawn = (loose.right as f64 - loose.left as f64).abs() / size;
    let past = (loose.right as f64 - ink.2).abs() / size;
    (Some(key), glyph_char(name.as_deref()), Some((advance - drawn).abs() <= EM_UNIT || past <= EM_UNIT && advance <= drawn + EM_UNIT))
}

/// The character the glyph's name says, where the file names the code or the font's program names the glyphs drawn
/// (name_of).
pub fn named_char(i: usize, named_at: &HashMap<usize, (Option<usize>, String)>, trusted: &HashMap<usize, bool>) -> Option<String> {
    let (key, c) = named_at.get(&i)?;
    match key {
        None => Some(c.clone()),
        Some(k) => if trusted.get(k).copied().unwrap_or(false) { Some(c.clone()) } else { None },
    }
}

/// Whether pdfium keeps a character in 16 bits, as it does on Windows (its wchar_t). A font's glyph named beyond the
/// BMP, »u1D434« (𝐴, mathematical italic) in its /Differences, then comes with its top cut off - U+D434, a Hangul
/// syllable (»𝑽« read »푽«) - where on Linux it is the character the name says.
const NARROW: bool = cfg!(windows);

/// The characters beyond the BMP the font of glyph i names in the file (file_glyph_names, its /Differences), each by
/// what is left of it in 16 bits - those that leave a character no name of the font says itself, and that no other
/// name leaves: {what pdfium gives (NARROW): the character named}. Kept for each font (beyond).
fn beyond_bmp<'a>(i: usize, tp: &TextPage, own: Option<&Own>, beyond: &'a mut HashMap<usize, HashMap<u32, u32>>) -> &'a HashMap<u32, u32> {
    let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
    let f = if o.is_null() { std::ptr::null_mut() } else { unsafe { R::FPDFTextObj_GetFont(o) } };
    beyond.entry(f as usize).or_insert_with(|| {
        let mut out = HashMap::default();
        let Some(own) = own.filter(|_| !f.is_null()) else { return out };
        let mut size: usize = 0;
        if unsafe { R::FPDFFont_GetFontData(f, std::ptr::null_mut(), 0, &mut size) } == 0 || size == 0 {
            return out;
        }
        let mut data = vec![0u8; size];
        unsafe { R::FPDFFont_GetFontData(f, data.as_mut_ptr(), size, &mut size) };
        let Some((names, _)) = own.get().get(&sha1_smol::Sha1::from(&data).digest().to_string()).cloned() else { return out };
        let named: Vec<u32> = names.values().flatten().filter_map(|n| named_code(n)).collect();
        let said: std::collections::HashSet<u32> = named.iter().copied().filter(|&c| c <= 0xFFFF).collect();
        let mut left: HashMap<u32, Vec<u32>> = HashMap::default();
        for &c in named.iter().filter(|&&c| c > 0xFFFF) {
            let v = left.entry(c & 0xFFFF).or_default();
            if !v.contains(&c) {
                v.push(c);
            }
        }
        for (low, cs) in left {
            if cs.len() == 1 && !said.contains(&low) {
                out.insert(low, cs[0]);
            }
        }
        out
    })
}

/// The characters a twin in the file gives the glyphs of glyph i's font (twin_chars), where the font's program is a
/// TrueType program without a map from its glyphs to characters - the file is read only for a font like that. Kept
/// for each font (twins).
fn twin_of<'a>(i: usize, tp: &TextPage, own: Option<&Own>, twins: &'a mut HashMap<usize, Option<IndexMap<i64, String>>>)
               -> Option<&'a IndexMap<i64, String>> {
    let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
    let f = if o.is_null() { std::ptr::null_mut() } else { unsafe { R::FPDFTextObj_GetFont(o) } };
    twins.entry(f as usize).or_insert_with(|| {
        let own = own.filter(|_| !f.is_null())?;
        let mut size: usize = 0;
        if unsafe { R::FPDFFont_GetFontData(f, std::ptr::null_mut(), 0, &mut size) } == 0 || size == 0 {
            return None;
        }
        let mut data = vec![0u8; size];
        unsafe { R::FPDFFont_GetFontData(f, data.as_mut_ptr(), size, &mut size) };
        let tables = sfnt_tables(&data);
        if !tables.contains_key(b"glyf") || tables.contains_key(b"cmap") {
            return None;
        }
        own.twins().get(&sha1_smol::Sha1::from(&data).digest().to_string()).cloned()
    }).as_ref()
}

/// The character a glyph's name says by its number, as pdfium reads it (the Adobe Glyph List's »uXXXX« to
/// »uXXXXXX« and »uniXXXX«, a suffix after ».« left out), or None.
fn named_code(name: &str) -> Option<u32> {
    let base = name.split('.').next().unwrap_or("");
    let hex = if let Some(h) = base.strip_prefix("uni") { (h.len() == 4).then_some(h)? } else { base.strip_prefix('u').filter(|h| (4..=6).contains(&h.len()))? };
    let c = u32::from_str_radix(hex, 16).ok()?;
    (c <= 0x10FFFF && !(0xD800..=0xDFFF).contains(&c)).then_some(c)
}

/// pdfium's characters on the text page tp as glyphs, in stream order, and the page's fonts by their handle
/// (words_in_stream).
pub fn glyphs_read(tp: &TextPage, links: &[Link], programs: &Programs, hidden: Option<&IndexMap<usize, Ways>>,
                   own: Option<&Own>, ocr: &BTreeSet<usize>) -> (Vec<G>, IndexMap<usize, R::FPDF_FONT>) {
    let n = tp.count_chars();
    let (mut x, mut y) = (0f64, 0f64);
    let mut loose = R::FS_RECTF::default();
    let mut flags: i32 = 0;
    let mut mx = R::FS_MATRIX::default();
    let mut chars: Vec<G> = vec![];
    let mut stroked: HashMap<usize, bool> = HashMap::default();
    let mut shown: HashMap<usize, bool> = HashMap::default();
    let mut fonts: IndexMap<usize, R::FPDF_FONT> = IndexMap::default();
    let mut said = Said::default();
    let mut families: HashMap<usize, String> = HashMap::default();
    let mut names: FontNames = HashMap::default();
    // a font's program names the glyphs drawn only if it names every glyph of the font on the page that pdfium has no
    // map for and the file does not name, each by a glyph of the advance drawn: one that disagrees shows that the file
    // draws by an encoding of its own. A mirrored pair, »(« and »)«, has one advance, so their names can be swapped and
    // still agree - which is why the file's own names come first
    let mut trusted: HashMap<usize, bool> = HashMap::default();
    // each text object drawn in from a field's appearance (drawn_page): the field of text that holds the middle of the
    // em box of one of its glyphs, the first that one does. A line of a field's text is one object, and runs on past
    // its field's edge, or begins before it, where it is longer than the field is wide: »Konstrueret eksempel« in a
    // field as wide as »Konstrueret ekse«, »Made-up example« of which »e-up exa« shows
    let mut field_of: HashMap<usize, usize> = HashMap::default();
    if !tp.page.drawn_in.is_empty() {
        let mut lk = R::FS_RECTF::default();
        for i in 0..n {
            let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) } as usize;
            if o == 0 || field_of.contains_key(&o) || !tp.page.drawn_in.contains(&o) || unsafe { R::FPDFText_GetLooseCharBox(tp.raw, i as i32, &mut lk) } == 0 {
                continue;
            }
            let (cx, cy) = ((lk.left as f64 + lk.right as f64) / 2.0, (lk.bottom as f64 + lk.top as f64) / 2.0);
            if let Some(k) = tp.page.fields.iter().position(|f| f.tick.is_none() && f.rect.0 <= cx && cx <= f.rect.2 && f.rect.1 <= cy && cy <= f.rect.3) {
                field_of.insert(o, k);
            }
        }
    }
    // what the file's own structure tree has under a heading on this page, and each text object's answer
    let headings = crate::tags::heading_content(tp.page);
    let mut told: HashMap<usize, Option<u8>> = HashMap::default();
    let mut named_at: HashMap<usize, (Option<usize>, String)> = HashMap::default();
    for i in 0..n {
        let u = unsafe { R::FPDFText_GetUnicode(tp.raw, i as i32) };
        if u >= 256 || unsafe { R::FPDFText_HasUnicodeMapError(tp.raw, i as i32) } == 0 || unsafe { R::FPDFText_IsGenerated(tp.raw, i as i32) } != 0 {
            continue;
        }
        let (key, c, agrees) = name_of(i, u as i64, tp, own, &mut loose, &mut mx, &mut names);
        let Some(agrees) = agrees else { continue };
        if let Some(k) = key {
            let t = trusted.get(&k).copied().unwrap_or(true) && agrees;
            trusted.insert(k, t);
        }
        if let Some(c) = c.filter(|c| !c.is_empty()) {
            named_at.insert(i, (key, c));
        }
    }
    let mut skip = false;
    let mut beyond: HashMap<usize, HashMap<u32, u32>> = HashMap::default();
    let mut twins: HashMap<usize, Option<IndexMap<i64, String>>> = HashMap::default();
    let mut symbol_fonts: HashMap<usize, Option<String>> = HashMap::default();
    let mut simple: HashMap<usize, bool> = HashMap::default();
    for i in 0..n {
        if skip {
            skip = false;
            continue;
        }
        let mut u = unsafe { R::FPDFText_GetUnicode(tp.raw, i as i32) };
        if NARROW && u <= 0xFFFF && !(0xD800..=0xDFFF).contains(&u) {
            if let Some(&full) = beyond_bmp(i, tp, own, &mut beyond).get(&u) {
                u = full;
            }
        }
        if (0xD800..=0xDBFF).contains(&u) && i + 1 < n {
            // a character beyond the BMP (𝑥, U+1D465: mathematical italic) comes as two UTF-16 units with the same
            // box (pdfium is UTF-16 inside): one character
            let lo = unsafe { R::FPDFText_GetUnicode(tp.raw, i as i32 + 1) };
            if (0xDC00..=0xDFFF).contains(&lo) {
                u = 0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00);
                skip = true;
            }
        }
        // a unit without its partner is no character (mark_garbled)
        let mut c: String = if !(0xD800..=0xDFFF).contains(&u) { char::from_u32(u).unwrap().to_string() } else { "\u{fffd}".into() };
        let r#gen = unsafe { R::FPDFText_IsGenerated(tp.raw, i as i32) } != 0;
        let mut unmapped = unsafe { R::FPDFText_HasUnicodeMapError(tp.raw, i as i32) } != 0;
        // a font whose program has no map from its glyphs to characters, with a twin in the file that has one
        // (twin_chars): its codes are the indices of its glyphs, and a glyph has the character the twin gives the
        // same glyph, or none - pdfium's character is the index (»&ŝŶĂŶĐŝĂů« for »Financial«)
        if unmapped && !r#gen {
            if let Some(m) = twin_of(i, tp, own, &mut twins) {
                match m.get(&(u as i64)) {
                    Some(t) => {
                        c = t.clone();
                        unmapped = false;
                    }
                    None => c = "\u{fffd}".into(),
                }
            }
        }
        // a symbol font's code is the sign it shows (symbol_sign), also where the file gives it as a control character.
        // Where nothing maps the glyph, pdfium's character is its code, and that is the symbol font's code of one byte
        // only in a simple font (simple_font): a composite font's is a CID - in a Wingdings font the index of a glyph,
        // whose CID 0x89 is its »❑«, not the »➈« at code 0x89
        if !r#gen && c.chars().count() == 1 {
            if let Some(family) = symbol_font(i, tp, &mut symbol_fonts) {
                if !unmapped || simple_font(i, tp, own, &mut simple) {
                    if let Some(s) = symbol_sign(family, c.chars().next().unwrap()) {
                        c = s.to_string();
                    }
                }
            }
        }
        let mut named = if unmapped && !r#gen { named_char(i, &named_at, &trusted) } else { None };
        // a control character that pdfium did not make itself is no character either: a font without a map from its
        // glyphs to characters gives its glyph codes, »\x04\x05\x06\x04\x07« for a whole page, and a ligature »ffi«
        // without a map comes as »\x0e« (»Insu\x0esant«). But a tab is a tab, and pdfium does not make its own mark for
        // a hyphenation (SOFT_BREAK) either
        let ch = c.chars().next().unwrap();
        if !r#gen && unicode::category(ch) == "Cc" && !"\t\r\n".contains(ch) && !SOFT_BREAK.contains(&ch) {
            c = "\u{fffd}".into();
        }
        // a glyph whose code is a space or a line break stays one, even where the font names it: TeX's CMEX10 draws its
        // tallest »(« at the code of the space (»parenleftBigg«), and as glyphs the tall delimiters break a display
        // formula into pieces
        let space = unicode::str_isspace(&c);
        if space {
            named = None;
        }
        if c == "\r" || c == "\n" {
            chars.push(Rec::new(Glyph { c: Some(c), r#gen: Some(r#gen), ..Glyph::new() }));
            continue;
        }
        // pdfium's mark for a hyphenation (SOFT_BREAK) stands where the hyphen stands, in its font: it is the
        // hyphen, and it stays
        let bind = c.chars().count() == 1 && SOFT_BREAK.contains(&c.chars().next().unwrap());
        if bind {
            c = "-".into();
        }
        let (l, b, r, t) = tp.charbox(i).expect("Failed to get charbox.");
        unsafe {
            R::FPDFText_GetCharOrigin(tp.raw, i as i32, &mut x, &mut y);
            R::FPDFText_GetLooseCharBox(tp.raw, i as i32, &mut loose);
        }
        let m = tp.matrix(i, &mut mx);
        let (ma, mb, mc, md) = (mx.a as f64, mx.b as f64, mx.c as f64, mx.d as f64);
        let a = if m { py::degrees(py::atan2(mb, ma)) } else { 0.0 };
        // the glyph's size is the size it is drawn in: the font size times the glyph's matrix, measured across the
        // baseline. Many files carry the size in the matrix and not in the font size: nearly every glyph of two annual
        // reports is set at size 1 and drawn at 9 or 7.5, every glyph of another report at 327.68 and drawn at 11.5 or
        // 6.6, and a file written in pixels draws its 14.67 at 11 points. Read from the font size alone, every line of
        // such a page has one size
        let mut s = tp.font_size(i);
        let across = if m { py::hypot(ma, mb) } else { 0.0 };
        let along = if across > 0.0 { s * across } else { s }; // the size along the baseline: the glyph's advance (turned_glyph)
        if across > 0.0 {
            s = py::round_to(s * (ma * md - mb * mc).abs() / across, 2);
        }
        // a soft hyphen (U+00AD) that the file gives as a glyph is the hyphen the page shows where its box holds ink,
        // and no character where it holds none (BLANK, as hidden_glyphs measures ink). A browser shows no soft hyphen:
        // »j.nr. 2025-« at the end of its line and »Indenrigs- og Sundhedsministeriet«, each drawn with a hyphen and
        // given as U+00AD, were »2025 10768« and »Indenrigs og«, and »-« for data that do not exist and »non-seasonally
        // adjusted« lost their dash. A soft hyphen that draws nothing inside »Volkswagen«, or alone between two rows of
        // a table, where it stood as a row of its own, is not on the page; nor is one of the characters the file gives
        // one glyph, which stand at that glyph's origin: »A-1« drawn with one hyphen given as »-«, U+00AD and »‐«. Not
        // a glyph that pdfium has no character for, whose code is no character's (»\xad« among the codes of a font
        // drawn without a map)
        if !r#gen && !unmapped && c == "\u{ad}" {
            let shared = [i.wrapping_sub(1), i + 1].iter().filter(|&&j| j < n).any(|&j| {
                let (mut jx, mut jy) = (0f64, 0f64);
                unsafe { R::FPDFText_GetCharOrigin(tp.raw, j as i32, &mut jx, &mut jy) };
                (jx - x).abs() < 0.01 && (jy - y).abs() < 0.01
            });
            if shared || py::min(r - l, t - b) < crate::hidden::BLANK * s {
                continue;
            }
            c = "-".into();
        }
        let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
        let f = if o.is_null() { std::ptr::null_mut() } else { unsafe { R::FPDFTextObj_GetFont(o) } };
        if !f.is_null() {
            fonts.insert(f as usize, f);
        }
        // the link the glyph lies in is the link annotation that holds the middle of its em box - its advance from the
        // font's ascent to its descent, as a link's box is drawn around its line - on the page as it stands, before the
        // glyph is put where it stands in its reading order: not the middle of its ink, which for a full stop lies on
        // the baseline, where the box of a link on the line under it reaches (»Organization.« over the address it links
        // to), nor where the bidirectional order puts it (»63« beside »صفحة«)
        let (ll, lb, lr, lt) = (loose.left as f64, loose.bottom as f64, loose.right as f64, loose.top as f64);
        let (cx, cy) = ((ll + lr) / 2.0, (lb + lt) / 2.0);
        let uri = links.iter().find(|(_, (l2, b2, r2, t2))| *l2 <= cx && cx <= *r2 && *b2 <= cy && cy <= *t2).map(|(u, _)| u.clone());
        // the field it is typed in: its text object's (field_of), where it is drawn by what the page's annotations
        // draw - not a word the page prints in the field's box
        let field = if o.is_null() { None } else { field_of.get(&(o as usize)).copied() };
        let comb = field.filter(|&k| tp.page.fields[k].comb).map(|_| true);
        // under a heading of the file's structure tree: its text object's marked content is
        let tagged = (!headings.is_empty() && !o.is_null())
            .then(|| *told.entry(o as usize).or_insert_with(|| headings.get(&unsafe { R::FPDFPageObj_GetMarkedContentID(o) }).copied()))
            .flatten();
        let drawn = is_drawn(i, tp, ocr, &mut shown);
        let colour = if !space { fill_colour(i, tp) } else { None };
        let fam = if !space { Some(family(i, tp, &mut families)) } else { None };
        let look = if !space { looks(i, tp, ocr, &mut mx, &mut said, &mut shown) } else { 0 };
        let (font, weight, italic) = if !space {
            let (n_, w_, i_) = font_name(i, tp, programs, &mut flags, &mut stroked);
            (Some(n_), Some(w_), Some(i_))
        } else {
            (None, None, None)
        };
        chars.push(Rec::new(Glyph {
            c: Some(c), code: Some(u as i64), r#gen: Some(r#gen), bind: Some(bind), i: Some(i as i64),
            hidden: hidden.and_then(|h| h.get(&i).copied()), ocr: if ocr.contains(&i) { Some(true) } else { None }, l: Some(l), b: Some(b), r: Some(r), t: Some(t), ox: Some(x), oy: Some(y),
            a: Some(a), drawn: Some(drawn), obj: if o.is_null() { None } else { Some(o as usize) },
            face: if f.is_null() { None } else { Some(f as usize) }, unmapped: Some(unmapped), shown: named.filter(|s| !s.is_empty()),
            lk: Some((py::min(ll, lr), py::min(lb, lt), py::max(ll, lr), py::max(lb, lt))), size: Some(s), along: Some(along), uri,
            colour, family: fam, look, font, weight, italic, field, comb, tagged, ..Glyph::new()
        }));
    }
    let _ = IndexSet::<usize>::default;
    let measured: Vec<Option<f64>> = chars.iter().map(|g| g.r().a).collect();
    rounded(&chars);
    font_boxes(&chars);
    if tp.page.turn.is_some() {
        set_on_their_angle(&chars, &measured);
        on_baselines(&chars, None);
    } else if !tp.page.turned.is_empty() {
        on_baselines(&chars, Some(&tp.page.turned));
    }
    (chars, fonts)
}

/// A font that draws no glyph of its own - an empty outline for every code - gives pdfium no ink to measure, and pdfium
/// gives each glyph the font's box instead: the same box for every letter, whatever its advance. The text laid over a
/// slide drawn as a picture is set in such a font, »Glyphless«, with Helvetica's advances and a box half an em wide:
/// the air after each wide letter, »w«, »m«, »W«, »M«, was a word's end, »AI-w orkshop«, »decem ber«, »W ater M ain«. A
/// face's boxes are the font's where each of its text objects that holds a glyph narrower than its glyphs' box and one
/// wider (by their advances) gives every glyph a box of one size (to NOISE of the glyph's size), and there is such an
/// object: a font that draws its letters gives »I« a box within its advance and »w« a wider one. The advance is
/// measured from a glyph's origin to the next one's. Two digits of one box but two advances are no such evidence: »86«
/// in a page's footer, each box within its advance. Its glyphs stand where their advances stand, their loose box. A
/// font whose glyphs all have one advance and one box (an OCR program's, each word stretched to its place) has boxes
/// that say where it stands already.
fn font_boxes(chars: &[G]) {
    let glyph = |g: &Glyph| g.l.is_some() && g.lk.is_some() && g.obj.is_some() && g.face.is_some() && g.a == Some(0.0)
        && !unicode::str_isspace(g.ch());
    let mut objects: IndexMap<(usize, usize), Vec<G>> = IndexMap::default();
    for g in chars {
        let c = g.r();
        if glyph(&c) {
            objects.entry((c.face.unwrap(), c.obj.unwrap())).or_default().push(g.clone());
        }
    }
    // each face: whether an object of it shows its boxes are the font's (Some(true)), or one shows they are not
    let mut faces: IndexMap<usize, bool> = IndexMap::default();
    for ((face, _), gs) in &objects {
        let size = |g: &Glyph| g.size.unwrap_or(0.0);
        let first = gs[0].r();
        let (w0, h0) = (first.r.unwrap() - first.l.unwrap(), first.t.unwrap() - first.b.unwrap());
        let one_box = gs.iter().all(|g| {
            let c = g.r();
            (c.r.unwrap() - c.l.unwrap() - w0).abs() <= NOISE * size(&c) && (c.t.unwrap() - c.b.unwrap() - h0).abs() <= NOISE * size(&c)
        });
        // the one box stands over a narrow glyph's advance and inside a wide one's: the advance from a glyph's origin
        // to the next one's on its line (the loose box reaches as far as the box, also past a narrow glyph's advance)
        let advances: Vec<(f64, f64)> = gs.windows(2).filter_map(|p| {
            let (a, b) = (p[0].r(), p[1].r());
            (a.oy == b.oy).then(|| (b.ox.unwrap() - a.ox.unwrap(), NOISE * size(&a)))
        }).collect();
        let narrow = advances.iter().any(|&(d, e)| d < w0 - e);
        let wide = advances.iter().any(|&(d, e)| d > w0 + e);
        // and the glyphs are of different characters: one glyph set again and again has one box by itself, the
        // underscores of a field to fill in, »________«, spaced by the writer
        let mut chars_in: Vec<String> = gs.iter().map(|g| g.r().ch().to_string()).collect();
        chars_in.sort();
        chars_in.dedup();
        if !(narrow && wide) || chars_in.len() < 2 {
            continue;
        }
        let e = faces.entry(*face).or_insert(true);
        *e = *e && one_box;
    }
    for g in chars {
        let font = { let c = g.r(); c.face.is_some_and(|f| faces.get(&f) == Some(&true)) && glyph(&c) };
        if font {
            let mut c = g.w();
            let lk = c.lk();
            (c.l, c.b, c.r, c.t) = (Some(lk.0), Some(lk.1), Some(lk.2), Some(lk.3));
        }
    }
}

/// On a page set straight (set_straight) a glyph whose angle was rounded to the page's (rounded) stands where it stands
/// at that angle: the words an OCR program gave each its own angle, a tenth of a degree from the page's, stand sloped
/// by that much on it, and their letters over and under each other - »J u d g m e n t«, each letter a word. The glyphs
/// of one text object at one angle are turned by what was rounded off, about the first one's origin, so they stand on
/// its baseline.
fn set_on_their_angle(chars: &[G], measured: &[Option<f64>]) {
    let mut run: Option<(Option<usize>, f64, f64, f64)> = None; // the text object, the angle measured, the origin turned about
    for (g, m) in chars.iter().zip(measured) {
        let (Some(m), Some(a)) = (*m, g.r().a) else { continue };
        if g.r().ox.is_none() || g.r().l.is_none() {
            continue;
        }
        let obj = g.r().obj;
        let (x, y) = (g.r().ox.unwrap(), g.r().oy.unwrap());
        let (px, py_) = match run {
            Some((o, rm, px, py_)) if o == obj && rm == m => (px, py_),
            _ => {
                run = Some((obj, m, x, y));
                continue;
            }
        };
        if m == a {
            continue;
        }
        let d = m - a;
        let mut ch = g.w();
        let (ox, oy) = rotate1(x - px, y - py_, d);
        (ch.ox, ch.oy) = (Some(ox + px), Some(oy + py_));
        let k = rotate_box((ch.l.unwrap() - px, ch.b.unwrap() - py_, ch.r.unwrap() - px, ch.t.unwrap() - py_), d);
        (ch.l, ch.b, ch.r, ch.t) = (Some(k.0 + px), Some(k.1 + py_), Some(k.2 + px), Some(k.3 + py_));
        if let Some(lk) = ch.lk {
            let k = rotate_box((lk.0 - px, lk.1 - py_, lk.2 - px, lk.3 - py_), d);
            ch.lk = Some((k.0 + px, k.1 + py_, k.2 + px, k.3 + py_));
        }
    }
}

/// On a page set straight (set_straight) the turn's rounding is in the glyphs' origins as well: pdfium turns them in
/// 32-bit floats, and the letters of »When« came to stand 0.0001 pt over and under each other, where the reader takes a
/// baseline that changes inside a word for a script set on it (pieces) - »W he n«. A glyph whose origin stands across
/// its line within NOISE of its size from the glyph before it, at the same angle, stands on that glyph's baseline. Only
/// there: on a page as the file has it, the file's own numbers are the baselines, and a piece set 0.003 pt higher is
/// set apart (»Mrd. €«). On a page whose parts were set straight (parts_set_straight), only there: of two glyphs of the
/// text objects turned.
fn on_baselines(chars: &[G], turned: Option<&std::collections::HashSet<usize>>) {
    let mut before: Option<G> = None;
    for g in chars {
        if g.r().ox.is_none() || g.r().a.is_none() {
            continue;
        }
        if let Some(p) = &before {
            let (pp, mut ch) = (p.r(), g.w());
            let a = ch.a.unwrap();
            let both = turned.is_none_or(|t| pp.obj.is_some_and(|o| t.contains(&o)) && ch.obj.is_some_and(|o| t.contains(&o)));
            if both && pp.a == Some(a) && py::rem(a, 90.0) == 0.0 {
                let size = py::max(pp.size.unwrap_or(0.0), ch.size.unwrap_or(0.0));
                if py::rem(a, 180.0) == 0.0 {
                    if (ch.oy.unwrap() - pp.oy.unwrap()).abs() <= NOISE * size {
                        ch.oy = pp.oy;
                    }
                } else if (ch.ox.unwrap() - pp.ox.unwrap()).abs() <= NOISE * size {
                    ch.ox = pp.ox;
                }
            }
        }
        before = Some(g.clone());
    }
}

/// Rounding in the matrix: a glyph whose angle stands within NOISE of a quarter turn stands at that quarter turn, and
/// so does one within NOISE of such an angle, step by step. An OCR program gives each word the angle it measured: on a
/// page set straight (set_straight) they stand from -89.91 to -90.07 degrees, a few hundredths apart, and they are one
/// angle - read one by one, each word at its own angle was a line of its own. Where nothing stands within NOISE of the
/// angle before, the angle is the glyph's own: the subtitle set at 0.25 degrees under a title at 0.
fn rounded(chars: &[G]) {
    let mut angles: Vec<f64> = chars.iter().filter_map(|g| g.r().a).collect();
    angles.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    angles.dedup();
    let near = |p: f64, q: f64| (p - q).abs() < 45.0 && py::tan(py::radians(p - q)).abs() <= NOISE; // tan turns every half turn
    let mut to: HashMap<u64, f64> = HashMap::default();
    for q in [-180.0, -90.0, 0.0, 90.0, 180.0] {
        let at = angles.partition_point(|&x| x < q);
        let mut last = q;
        for &x in &angles[at..] {
            if !near(x, last) {
                break;
            }
            to.insert(x.to_bits(), q);
            last = x;
        }
        let mut last = q;
        for &x in angles[..at].iter().rev() {
            if !near(x, last) {
                break;
            }
            to.insert(x.to_bits(), q);
            last = x;
        }
    }
    for g in chars {
        let mut ch = g.w();
        if let Some(q) = ch.a.and_then(|a| to.get(&a.to_bits()).copied()) {
            ch.a = Some(q);
        }
    }
}
