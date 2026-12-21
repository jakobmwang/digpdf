//! The page as it is shown (drawn_page).
use crate::links::{page_links, Link};
use crate::maps::{HashMap, HashSet};
use crate::pdfium::{Document, Page, PdfiumError, TextPage, R};

/// Text markup annotations (drawn_page): a highlight, an underline, a strike-out, a squiggly line.
pub const MARKUP: [i32; 4] = [R::FPDF_ANNOT_HIGHLIGHT, R::FPDF_ANNOT_UNDERLINE, R::FPDF_ANNOT_STRIKEOUT, R::FPDF_ANNOT_SQUIGGLY];

/// (1) Page n as it is shown - with what its annotations draw drawn on it - and its links: (page, links). An
/// annotation's appearance is part of the page: the stamps »14.« and »12.« over the dates »7.« and »5.«, a comment
/// written on a drawing (»Tilnærmede koter i DVR90«), a pen's stroke. pdfium draws the annotations into the page's
/// content, over all of it, as they are shown on screen - not the hidden ones, not a popup (FPDFPage_Flatten) - and the
/// page is read again: their text is text, last in the stream, their images are images and their drawings drawings, and
/// what they cover is covered (hidden_glyphs). Not a highlight, an underline, a strike-out or a squiggly line: a text
/// markup annotation marks the text it lies on and is drawn so the text shows through it (in multiply), which pdfium
/// does not tell, and as covers they would make their text hidden. The links are read first: drawn in, an annotation is
/// no longer one. Where the page takes its MediaBox from the page tree, pdfium sets it to letter size as it draws them
/// in, so the page's box is put back.
///
/// The fields of a form are read first too (form_fields, Page.fields): what is typed in a field is drawn in with
/// it, and its text is known as the field's (Page.drawn_in); a check box and a radio button say whether they are
/// ticked as the file gives it (FPDFAnnot_IsChecked), not as they are drawn - a tick, a cross, a dot, or nothing at
/// all where it is not ticked - and they are not drawn in: the reader writes each ☒ or ☐ (box_words).
pub fn drawn_page(doc: &Document, n: usize) -> Result<(Page<'_>, Vec<Link>), PdfiumError> {
    let page = doc.page(n)?;
    let links = page_links(doc, n, &page);
    let known = doc.fields.borrow().get(&n).cloned();
    let mut fields: Vec<Field> = vec![];
    for i in 0..unsafe { R::FPDFPage_GetAnnotCount(page.raw) } {
        unsafe {
            let a = R::FPDFPage_GetAnnot(page.raw, i);
            if MARKUP.contains(&R::FPDFAnnot_GetSubtype(a)) {
                R::FPDFAnnot_SetFlags(a, R::FPDFAnnot_GetFlags(a) | R::FPDF_ANNOT_FLAG_HIDDEN);
            } else if let Some(f) = form_field(doc, a) {
                if f.tick.is_some() {
                    R::FPDFAnnot_SetFlags(a, R::FPDFAnnot_GetFlags(a) | R::FPDF_ANNOT_FLAG_HIDDEN);
                }
                fields.push(f);
            }
            R::FPDFPage_CloseAnnot(a);
        }
    }
    let (fields, own) = match known {
        Some(k) => k,
        None => {
            let own = unsafe { R::FPDFPage_CountObjects(page.raw) }.max(0) as usize;
            doc.fields.borrow_mut().insert(n, (fields.clone(), own));
            (fields, own)
        }
    };
    let box_ = shown(&page);
    let (mut page, links) = if unsafe { R::FPDFPage_Flatten(page.raw, R::FLAT_NORMALDISPLAY) } != R::FLATTEN_SUCCESS {
        set_straight(doc, n, page, links)?
    } else {
        drop(page);
        let page = doc.page(n)?;
        if shown(&page) != box_ {
            unsafe { R::FPDFPage_SetMediaBox(page.raw, box_.0, box_.1, box_.2, box_.3) };
        }
        set_straight(doc, n, page, links)?
    };
    if !fields.is_empty() {
        page.fields = form_fields(doc, n, &page, &fields);
        page.drawn_in = drawn_in(&page, own);
    }
    Ok((page, links))
}

/// A field of a form on the page, as the file declares it (form_field): its box, for a check box or a radio button
/// whether it is ticked - None for a field text is typed in or chosen (a text field, a list, a box to choose from) -
/// whether its text runs over lines from its top (a text field of several lines, a list) or stands on one line in
/// its middle, how far in from its edges pdfium sets its text: twice the width of its border (/Border), which is
/// 1 where the file gives none, as the PDF has it - and whether it is a comb: a text field the file declares set one
/// character to a box (field flag 25, /Ff bit 1 << 24), as many boxes as it holds characters at most (/MaxLen).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    pub rect: (f64, f64, f64, f64),
    pub tick: Option<bool>,
    pub lines: bool,
    pub pad: f64,
    pub comb: bool,
}

/// A text field's flag that it is a comb (Field.comb): bit 25 of /Ff, as the PDF numbers them from 1.
const COMB: i32 = 1 << 24;

/// The field of a form a widget annotation is, as the file declares it in its form (Document::form): a check box or a
/// radio button, ticked or not (ticked), or a field text is typed in or chosen; None for another widget - a button to
/// press, a signature, a field of text that is read only - and for one the page does not show (hidden, not to be
/// viewed, or of no size). A widget that is no field of the file's form - a page cut out of its document leaves its
/// form behind - is the field its own dictionary says it is, by its type and flags (/FT, /Ff): the check boxes of a
/// court form.
fn form_field(doc: &Document, a: R::FPDF_ANNOTATION) -> Option<Field> {
    unsafe {
        if R::FPDFAnnot_GetSubtype(a) != R::FPDF_ANNOT_WIDGET
            || R::FPDFAnnot_GetFlags(a) & (R::FPDF_ANNOT_FLAG_HIDDEN | R::FPDF_ANNOT_FLAG_INVISIBLE | R::FPDF_ANNOT_FLAG_NOVIEW) != 0 {
            return None;
        }
        let (kind, flags) = match doc.form().map(|f| (f, R::FPDFAnnot_GetFormFieldType(f, a))) {
            Some((f, k)) if k > 0 => (k, R::FPDFAnnot_GetFormFieldFlags(f, a)),
            _ => own_kind(a),
        };
        let tick = match kind {
            R::FPDF_FORMFIELD_CHECKBOX | R::FPDF_FORMFIELD_RADIOBUTTON => Some(ticked(a)),
            // a field no one can type in holds the form's own text: a notice set in one
            R::FPDF_FORMFIELD_TEXTFIELD | R::FPDF_FORMFIELD_COMBOBOX | R::FPDF_FORMFIELD_LISTBOX if flags & R::FPDF_FORMFLAG_READONLY == 0 => None,
            _ => return None,
        };
        let lines = kind == R::FPDF_FORMFIELD_LISTBOX
            || kind == R::FPDF_FORMFIELD_TEXTFIELD && flags & R::FPDF_FORMFLAG_TEXT_MULTILINE != 0;
        let comb = kind == R::FPDF_FORMFIELD_TEXTFIELD && flags & COMB != 0;
        let mut k = R::FS_RECTF::default();
        if R::FPDFAnnot_GetRect(a, &mut k) == 0 {
            return None;
        }
        let (l, r) = (k.left.min(k.right) as f64, k.left.max(k.right) as f64);
        let (b, t) = (k.top.min(k.bottom) as f64, k.top.max(k.bottom) as f64);
        let (mut hr, mut vr, mut w) = (0f32, 0f32, 1f32);
        if R::FPDFAnnot_GetBorder(a, &mut hr, &mut vr, &mut w) == 0 {
            w = 1.0;
        }
        (r > l && t > b).then_some(Field { rect: (l, b, r, t), tick, lines, pad: 2.0 * w as f64, comb })
    }
}

/// The field a widget's own dictionary says it is (form_field), as pdfium's types say it, and its flags: a button (/FT
/// /Btn) is a push button, a radio button or a check box by its flags, a field of choices (/Ch) a box to choose from or
/// a list, and text (/Tx) a text field. A widget whose type its field says, a dictionary pdfium cannot reach from it,
/// is a check box where it has the state of its appearance (/AS), as only a box to tick has: the boxes of a court form.
/// Anything else is no field (0).
fn own_kind(a: R::FPDF_ANNOTATION) -> (i32, i32) {
    let mut ff = 0f32;
    let flags = if unsafe { R::FPDFAnnot_GetNumberValue(a, c"Ff".as_ptr() as R::FPDF_BYTESTRING, &mut ff) } != 0 { ff as i64 as i32 } else { 0 };
    let kind = match annot_string(a, c"FT").as_deref() {
        Some("Btn") if flags & (1 << 16) != 0 => R::FPDF_FORMFIELD_PUSHBUTTON,
        Some("Btn") if flags & (1 << 15) != 0 => R::FPDF_FORMFIELD_RADIOBUTTON,
        Some("Btn") => R::FPDF_FORMFIELD_CHECKBOX,
        Some("Tx") => R::FPDF_FORMFIELD_TEXTFIELD,
        Some("Ch") if flags & R::FPDF_FORMFLAG_CHOICE_COMBO != 0 => R::FPDF_FORMFIELD_COMBOBOX,
        Some("Ch") => R::FPDF_FORMFIELD_LISTBOX,
        None if annot_string(a, c"AS").is_some() => R::FPDF_FORMFIELD_CHECKBOX,
        _ => 0,
    };
    (kind, flags)
}

/// The text or name under the key in the annotation's own dictionary, or None.
fn annot_string(a: R::FPDF_ANNOTATION, key: &std::ffi::CStr) -> Option<String> {
    let key = key.as_ptr() as R::FPDF_BYTESTRING;
    let n = unsafe { R::FPDFAnnot_GetStringValue(a, key, std::ptr::null_mut(), 0) } as usize;
    if n <= 2 {
        return None;
    }
    let mut buf: Vec<u16> = vec![0; n / 2];
    unsafe { R::FPDFAnnot_GetStringValue(a, key, buf.as_mut_ptr(), n as std::ffi::c_ulong) };
    Some(String::from_utf16_lossy(&buf[..buf.len() - 1]))
}

/// A check box or a radio button is ticked: it shows another appearance than »Off«, the one it has where it is not
/// (its /AS, the state of its appearance, as the page draws it). pdfium's own FPDFAnnot_IsChecked asks a form drawn on
/// the page for it, which would draw the fields anew.
fn ticked(a: R::FPDF_ANNOTATION) -> bool {
    annot_string(a, c"AS").is_some_and(|s| !s.is_empty() && s != "Off")
}

/// The fields where they stand on the page as it is read: turned with it where it was set straight (set_straight),
/// and with a part of it that was (parts_set_straight), as the links are.
fn form_fields(doc: &Document, n: usize, page: &Page, fields: &[Field]) -> Vec<Field> {
    let parts = doc.parts.borrow().get(&n).cloned().unwrap_or_default();
    fields.iter().map(|f| {
        let mut k = f.rect;
        if let Some((a, cx, cy)) = page.turn {
            k = turned_back(k, a, cx, cy);
        }
        let (mx, my) = ((k.0 + k.2) / 2.0, (k.1 + k.3) / 2.0);
        if let Some(((a, cx, cy), _, _)) = parts.iter().find(|p| in_turned(p, (mx, my))) {
            k = turned_back(k, *a, *cx, *cy);
        }
        Field { rect: k, ..*f }
    }).collect()
}

/// The text objects pdfium drew into the page from its annotations (drawn_page): those in what follows the page's
/// own objects, the first own of them.
fn drawn_in(page: &Page, own: usize) -> HashSet<usize> {
    let mut top = 0;
    let mut out = HashSet::default();
    for o in page.objects(6) {
        if o.level == 0 {
            top += 1;
        }
        if top > own && o.kind == R::FPDF_PAGEOBJ_TEXT {
            out.insert(o.raw as usize);
        }
    }
    out
}

/// (1) The page set straight: a page that stands turned at an angle no quarter turn is (page_skew) - scanned askew, or
/// laid turned on another - is turned back by it, all of it at once, and read as it would be read set straight: its
/// text, its rules, its fills and images stand as they stood before it was turned, and nothing touches what it did not
/// touch then. A rule has no angle of its own to read: a rule that was set with the text turns with it, and stands
/// across or along the lines again. pdfium sets the turn before the page's content (FPDFPage_TransFormWithClip, »q …
/// cm« around it), and the page is read again. It is turned about the middle of its text, so the text stays within the
/// page's box: set straight, a block of text is no wider and no higher than it stood turned. The quarter turns are the
/// reading direction's (reading_direction), and the boxes are turned back onto the page as it is shown (box_on_grid);
/// the links' boxes turn with the page. Then the parts of the page that stand at an angle of their own are set straight
/// (parts_set_straight).
fn set_straight<'d>(doc: &'d Document, n: usize, page: Page<'d>, links: Vec<Link>) -> Result<(Page<'d>, Vec<Link>), PdfiumError> {
    let known = doc.turns.borrow().get(&n).copied();
    let (turn, seen) = match known {
        Some(t) => (t, None),
        None => {
            let (t, seen) = turn_of(doc, n, &page);
            doc.turns.borrow_mut().insert(n, t);
            (t, seen)
        }
    };
    let Some((a, cx, cy)) = turn else { return Ok(parts_set_straight(doc, n, page, links, seen, false)) };
    let (c, s) = crate::geometry::cos_sin(a);
    // a point p goes to c + rotate(p - c, a): turned back by a about c
    let m = R::FS_MATRIX { a: c as f32, b: -s as f32, c: s as f32, d: c as f32,
                           e: (cx - (c * cx + s * cy)) as f32, f: (cy - (-s * cx + c * cy)) as f32 };
    let box_ = shown(&page);
    if unsafe { R::FPDFPage_TransFormWithClip(page.raw, &m, std::ptr::null()) } == 0 {
        return Ok(parts_set_straight(doc, n, page, links, seen, false));
    }
    drop(page);
    let mut page = doc.page(n)?;
    if shown(&page) != box_ {
        unsafe { R::FPDFPage_SetMediaBox(page.raw, box_.0, box_.1, box_.2, box_.3) };
    }
    page.turn = Some((a, cx, cy));
    let links = links.into_iter().map(|(u, k)| (u, turned_back(k, a, cx, cy))).collect();
    Ok(parts_set_straight(doc, n, page, links, None, true))
}

/// A box on the page turned back by a degrees about (cx, cy), as set_straight turns the page: its extent.
fn turned_back(k: (f64, f64, f64, f64), a: f64, cx: f64, cy: f64) -> (f64, f64, f64, f64) {
    let (l, b, r, t) = crate::geometry::rotate_box((k.0 - cx, k.1 - cy, k.2 - cx, k.3 - cy), a);
    (l + cx, b + cy, r + cx, t + cy)
}

/// An angle that is no quarter turn: more than the matrix's rounding (NOISE) from the nearest one.
fn off_quarter(a: f64) -> bool {
    let q = (90 * crate::py::round(a / 90.0)) as f64;
    a != q && crate::py::tan(crate::py::radians(a - q)).abs() > crate::glyphs::NOISE
}

/// An angle against the quarter turn nearest it.
fn skew_of(a: f64) -> f64 {
    a - (90 * crate::py::round(a / 90.0)) as f64
}

/// A text object of the page stands at an angle no quarter turn is: on any other page no line can.
fn turned_text(page: &Page) -> bool {
    page.objects(6).iter().any(|o| {
        o.kind == R::FPDF_PAGEOBJ_TEXT && {
            let mut own = R::FS_MATRIX::default();
            unsafe { R::FPDFPageObj_GetMatrix(o.raw, &mut own) };
            let mut mats = vec![own];
            mats.extend(crate::paint::form_matrices(o));
            let v = crate::paint::on_page(vec![(0.0, 0.0), (1.0, 0.0)], &mats);
            off_quarter(crate::py::degrees(crate::py::atan2(v[1].1 - v[0].1, v[1].0 - v[0].0)))
        }
    })
}

/// The page's glyphs as turn_of and parts_of read them: each with its character, its box, its origin, its angle (a
/// quarter turn where it stands within NOISE of one) and its text object; the line breaks with their character only.
fn page_glyphs(tp: &TextPage) -> Vec<crate::records::G> {
    let mut chars: Vec<crate::records::G> = vec![];
    let mut mx = R::FS_MATRIX::default();
    for i in 0..tp.count_chars() {
        let u = unsafe { R::FPDFText_GetUnicode(tp.raw, i as i32) };
        let c: String = char::from_u32(u).map(String::from).unwrap_or_else(|| "\u{fffd}".into());
        let first = c.chars().next().unwrap_or(' ');
        if c == "\r" || c == "\n" {
            chars.push(crate::records::Rec::new(crate::records::Glyph { c: Some(c), i: Some(i as i64), ..crate::records::Glyph::new() }));
            continue;
        }
        let Ok((l, b, r, t)) = tp.charbox(i) else { continue };
        let (mut x, mut y) = (0.0, 0.0);
        unsafe { R::FPDFText_GetCharOrigin(tp.raw, i as i32, &mut x, &mut y) };
        let m = tp.matrix(i, &mut mx);
        let mut a = if m { crate::py::degrees(crate::py::atan2(mx.b as f64, mx.a as f64)) } else { 0.0 };
        if !off_quarter(a) {
            a = (90 * crate::py::round(a / 90.0)) as f64; // rounding in the matrix (glyphs)
        }
        let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) };
        chars.push(crate::records::Rec::new(crate::records::Glyph {
            c: Some(c), bind: Some(crate::glyphs::SOFT_BREAK.contains(&first)), i: Some(i as i64), l: Some(l), b: Some(b), r: Some(r), t: Some(t),
            ox: Some(x), oy: Some(y), a: Some(a), obj: if o.is_null() { None } else { Some(o as usize) }, ..crate::records::Glyph::new()
        }));
    }
    chars
}

/// The page's glyphs (page_glyphs) with the text a person cannot see marked (hidden_glyphs), where a line of them
/// stands at an angle no quarter turn is; None where none does.
fn seen_glyphs(doc: &Document, n: usize, page: &Page) -> Option<Vec<crate::records::G>> {
    if !turned_text(page) {
        return None;
    }
    let tp = text_page(page).ok()?;
    let chars = page_glyphs(&tp);
    // whether the text is hidden the page says (hidden_glyphs), drawn apart: asked only where a line stands at such an
    // angle - where none does, none stands there once the hidden text is left out either
    if !crate::frame::line_votes(&chars).iter().any(|v| off_quarter(v.0)) {
        return None;
    }
    let (hidden, _) = crate::hidden::hidden_glyphs(doc, n, page, &tp);
    for g in &chars {
        let i = g.r().i.unwrap() as usize;
        g.w().hidden = hidden.get(&i).cloned();
    }
    Some(chars)
}

/// The angle page n stands turned at (page_skew) and the middle of its visible text, where it is no quarter turn. The
/// page's glyphs are read for it only where a text object stands at such an angle: on any other page no line can. Only
/// the text a person sees counts, as in the reading direction: a watermark at 45 degrees under a page's formulas,
/// covered by them, is longer than the line under it, and the labels of a drawing set at -19.9 degrees and covered by
/// its image are all the page's text - the page stands straight. With it, the glyphs read for it, where they were
/// (seen_glyphs).
pub fn turn_of(doc: &Document, n: usize, page: &Page) -> (Option<(f64, f64, f64)>, Option<Vec<crate::records::G>>) {
    let Some(chars) = seen_glyphs(doc, n, page) else { return (None, None) };
    let skew = crate::frame::page_skew(&chars);
    if skew == 0.0 {
        return (None, Some(chars));
    }
    let set: Vec<(f64, f64, f64, f64)> = chars.iter().filter(|g| {
        let g = g.r();
        g.l.is_some() && !crate::stream::space(&g) && !g.is_hidden()
    }).map(|g| g.r().bx()).collect();
    let (l, b) = (crate::py::min_of(set.iter().map(|k| k.0)), crate::py::min_of(set.iter().map(|k| k.1)));
    let (r, t) = (crate::py::max_of(set.iter().map(|k| k.2)), crate::py::max_of(set.iter().map(|k| k.3)));
    (Some((skew, (l + r) / 2.0, (b + t) / 2.0)), Some(chars))
}

/// A part of a page set straight (parts_set_straight): the angle it was turned back by and the point it was turned
/// about, the box it stands in set straight, and the places of the objects turned in the page's list of objects
/// (Page::objects(6)).
pub type PartTurn = ((f64, f64, f64), (f64, f64, f64, f64), Vec<usize>);

/// (1) The parts of the page set straight: a part of a page that stands at an angle of its own - another page laid
/// turned on it, a minute set at 0.8 degrees on a poster - is turned back by its angle about its middle, as a page that
/// stands turned is (set_straight), and read where it stands as it would be read set straight: its table's rules stand
/// along and across its lines again, and its paragraphs, its table and its labels are read as the page's are. The
/// page's glyphs are read for it where its lines stand at such an angle (seen_glyphs: those read for the page's own
/// turn, where it was not turned); each part's objects are turned by pdfium (FPDFPageObj_Transform, their clip with
/// them), and the page keeps what it turned (Page.parts, Page.turned) - each time it is loaded again to be drawn
/// (page_again), and in a process that draws for the reading, which is told the parts (Document.parts). The links whose
/// middle stands in a part turn with it.
fn parts_set_straight<'d>(doc: &'d Document, n: usize, page: Page<'d>, links: Vec<Link>, seen: Option<Vec<crate::records::G>>,
                          anew: bool) -> (Page<'d>, Vec<Link>) {
    let known = doc.parts.borrow().get(&n).cloned();
    let parts = match known {
        Some(p) => p,
        None => {
            let chars = if anew { seen_glyphs(doc, n, &page) } else { seen };
            let p = chars.map(|c| parts_of(&page, &c)).unwrap_or_default();
            doc.parts.borrow_mut().insert(n, p.clone());
            p
        }
    };
    if parts.is_empty() {
        return (page, links);
    }
    let mut page = page;
    with_parts(&mut page, &parts);
    let links = links.into_iter().map(|(u, k)| {
        let (mx, my) = ((k.0 + k.2) / 2.0, (k.1 + k.3) / 2.0);
        match parts.iter().find(|p| in_turned(p, (mx, my))) {
            Some(((a, cx, cy), _, _)) => (u, turned_back(k, *a, *cx, *cy)),
            None => (u, k),
        }
    }).collect();
    (page, links)
}

/// The point stands where the part stood before it was set straight: in its box set straight, turned onto the page.
fn in_turned(p: &PartTurn, (x, y): (f64, f64)) -> bool {
    let ((a, cx, cy), k, _) = p;
    // the point as it stands once the part is set straight
    let (u, v) = crate::geometry::rotate1(x - cx, y - cy, *a);
    let (u, v) = (u + cx, v + cy);
    k.0 <= u && u <= k.2 && k.1 <= v && v <= k.3
}

/// Page n loaded again, as it is read: its parts set straight (parts_set_straight) - the page as drawn_page left it,
/// for a drawing of it with some of its objects left out.
pub fn page_again(doc: &Document, n: usize) -> Page<'_> {
    let mut page = doc.page(n).expect("the page again");
    let parts = doc.parts.borrow().get(&n).cloned().unwrap_or_default();
    if !parts.is_empty() {
        with_parts(&mut page, &parts);
    }
    page
}

/// The parts' objects turned on the page, as parts_set_straight turns them.
fn with_parts(page: &mut Page, parts: &[PartTurn]) {
    let objs = page.objects(6);
    let top = top_places(&objs);
    for ((a, cx, cy), k, ks) in parts {
        let (c, s) = crate::geometry::cos_sin(*a);
        let m = (c, -s, s, c, cx - (c * cx + s * cy), cy - (-s * cx + c * cy));
        for &i in ks {
            if i < objs.len() {
                unsafe {
                    R::FPDFPageObj_Transform(objs[i].raw, m.0, m.1, m.2, m.3, m.4, m.5);
                    R::FPDFPageObj_TransformClipPath(objs[i].raw, m.0, m.1, m.2, m.3, m.4, m.5);
                }
            }
        }
        for (j, o) in objs.iter().enumerate() {
            if o.kind == R::FPDF_PAGEOBJ_TEXT && ks.contains(&top[j]) {
                page.turned.insert(o.raw as usize);
            }
        }
        page.parts.push((*a, *cx, *cy, *k));
    }
}

/// For each object of the page's list, the place of the object on the page it is in: itself, or the form at the top of
/// the forms it is in.
fn top_places(objs: &[std::rc::Rc<crate::pdfium::PageObject>]) -> Vec<usize> {
    let at: HashMap<usize, usize> = objs.iter().enumerate().filter(|(_, o)| o.level == 0).map(|(i, o)| (o.raw as usize, i)).collect();
    objs.iter().enumerate().map(|(i, o)| {
        let mut f = o.clone();
        while let Some(up) = f.container.clone() {
            f = up;
        }
        at.get(&(f.raw as usize)).copied().unwrap_or(i)
    }).collect()
}

/// How a thing of the page stands to a part's angle (parts_of).
#[derive(Clone, Copy, PartialEq)]
enum Set {
    /// at the part's angle: its lines run along it, its rules along and across it, an image is set at it
    Along,
    /// at a quarter turn of the page: upright text, rules and images
    Upright,
    /// at another angle or none: a curve, a mark, a slanted label
    Loose,
}

/// The parts of the page that stand at an angle of their own (parts_set_straight), from the page's glyphs as seen_glyphs
/// reads them. A part's text is the visible text whose lines run at one angle that is no quarter turn and that is
/// not the page's own: the angles of its glyphs follow each other within the matrix's rounding (NOISE), none of them a
/// quarter turn's (as glyphs' rounded counts them), and words stand after each other along its lines (line_votes) - a
/// label of one word at 45 degrees is no part. Its angle is the one along which the most of the length of its lines
/// runs (as page_skew counts it). Its things are its text and what is drawn at its angle where it stands: rules and
/// fills whose straight sides all run along or across its lines and images set at it, where they reach into the box
/// its text and such things stand in, in its own frame - the table's rules, the card it is printed on and the card's
/// shadow -, and then whatever stands within that box and is not set upright on the page: a circle, a mark, a label
/// at an angle of its own. Text, rules and images set upright are the page's.
///
/// A part is set straight only where it stands apart: nothing of the page's that is not the part's reaches into its
/// box, as it stands turned or set straight - so it comes to touch nothing it did not touch, and nothing it touched is
/// read otherwise: a stamp at 30 degrees over a paragraph would be read in its lines, set straight -, but for what holds
/// all of its box both ways, the page's paper, a panel it lies on. A form whose objects are not all the part's keeps
/// it as it stands.
fn parts_of(page: &Page, chars: &[crate::records::G]) -> Vec<PartTurn> {
    use crate::geometry::{rotate, rotate1};
    use crate::py;
    let near = |p: f64, q: f64| py::tan(py::radians(p - q)).abs() <= crate::glyphs::NOISE;
    let visible = |g: &crate::records::Glyph| g.l.is_some() && !crate::stream::space(g) && !g.is_hidden();
    // the angles of the visible glyphs against the nearest quarter turn, in runs that follow each other within NOISE;
    // a run that holds a quarter turn is the page's own
    let mut skews: Vec<f64> = chars.iter().filter(|g| visible(&g.r())).map(|g| skew_of(g.r().a())).collect();
    skews.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    skews.dedup();
    let mut runs: Vec<Vec<f64>> = vec![];
    for x in skews {
        match runs.last_mut() {
            Some(r) if near(x, *r.last().unwrap()) => r.push(x),
            _ => runs.push(vec![x]),
        }
    }
    runs.retain(|r| !r.iter().any(|&x| near(x, 0.0)));
    if runs.is_empty() {
        return vec![];
    }
    let votes = crate::frame::line_votes(chars);
    let objs = page.objects(6);
    let top = top_places(&objs);
    // each object's points on the page
    let points = |o: &crate::pdfium::PageObject, pts: Vec<(f64, f64)>| -> Vec<(f64, f64)> {
        let mut own = R::FS_MATRIX::default();
        unsafe { R::FPDFPageObj_GetMatrix(o.raw, &mut own) };
        let mut mats = vec![own];
        mats.extend(crate::paint::form_matrices(o));
        crate::paint::on_page(pts, &mats)
    };
    let mut glyphs_of: HashMap<usize, Vec<(f64, (f64, f64, f64, f64))>> = HashMap::default(); // object: [(skew, box)]
    for g in chars {
        let g = g.r();
        if visible(&g) {
            if let Some(o) = g.obj {
                glyphs_of.entry(o).or_default().push((skew_of(g.a()), g.bx()));
            }
        }
    }
    // each object: (its corners or points on the page, its straight sides' angles against the quarter turns, the
    // angle of its glyphs or its image, whether it shows text)
    struct Thing {
        pts: Vec<(f64, f64)>,
        sides: Vec<f64>,
        angle: Option<f64>,
        text: bool,
    }
    let corners = |k: (f64, f64, f64, f64)| vec![(k.0, k.1), (k.0, k.3), (k.2, k.1), (k.2, k.3)];
    let mut things: Vec<Option<Thing>> = vec![];
    for o in &objs {
        let thing = match o.kind {
            R::FPDF_PAGEOBJ_TEXT => glyphs_of.get(&(o.raw as usize)).map(|gs| Thing {
                pts: gs.iter().flat_map(|(_, k)| corners(*k)).collect(),
                sides: vec![],
                angle: Some(gs[0].0),
                text: true,
            }),
            R::FPDF_PAGEOBJ_PATH => {
                let count = unsafe { R::FPDFPath_CountSegments(o.raw) };
                let (mut raw, mut kinds, mut closes) = (vec![], vec![], vec![]);
                for i in 0..count.max(0) {
                    let sg = unsafe { R::FPDFPath_GetPathSegment(o.raw, i) };
                    let (mut x, mut y) = (0f32, 0f32);
                    if sg.is_null() || unsafe { R::FPDFPathSegment_GetPoint(sg, &mut x, &mut y) } == 0 {
                        continue;
                    }
                    raw.push((x as f64, y as f64));
                    kinds.push(unsafe { R::FPDFPathSegment_GetType(sg) });
                    closes.push(unsafe { R::FPDFPathSegment_GetClose(sg) } != 0);
                }
                let pts = points(o, raw);
                let mut sides = vec![];
                let mut start: Option<(f64, f64)> = None;
                for i in 0..pts.len() {
                    let side = |p: (f64, f64), q: (f64, f64), sides: &mut Vec<f64>| {
                        if p != q {
                            sides.push(skew_of(py::degrees(py::atan2(q.1 - p.1, q.0 - p.0))));
                        }
                    };
                    if kinds[i] == R::FPDF_SEGMENT_MOVETO {
                        start = Some(pts[i]);
                    } else if kinds[i] == R::FPDF_SEGMENT_LINETO && i > 0 {
                        side(pts[i - 1], pts[i], &mut sides);
                    }
                    if closes[i] {
                        if let Some(p) = start {
                            side(pts[i], p, &mut sides);
                        }
                    }
                }
                if pts.is_empty() { None } else { Some(Thing { pts, sides, angle: None, text: false }) }
            }
            R::FPDF_PAGEOBJ_IMAGE => {
                let pts = points(o, vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]);
                let angle = skew_of(py::degrees(py::atan2(pts[1].1 - pts[0].1, pts[1].0 - pts[0].0)));
                Some(Thing { pts, sides: vec![], angle: Some(angle), text: false })
            }
            R::FPDF_PAGEOBJ_FORM => None,
            _ => {
                let k = crate::paint::box_on_page(o);
                if k.2 > k.0 || k.3 > k.1 { Some(Thing { pts: corners(k), sides: vec![], angle: None, text: false }) } else { None }
            }
        };
        things.push(thing);
    }
    let extent = |pts: &[(f64, f64)]| (py::min_of(pts.iter().map(|p| p.0)), py::min_of(pts.iter().map(|p| p.1)),
                                       py::max_of(pts.iter().map(|p| p.0)), py::max_of(pts.iter().map(|p| p.1)));
    let mut out: Vec<PartTurn> = vec![];
    let mut taken: HashSet<usize> = HashSet::default();
    for run in &runs {
        let (lo, hi) = (run[0], run[run.len() - 1]);
        let within = |x: f64| lo <= x && x <= hi;
        // the angle along which the most of the length of its lines runs
        let mut v: Vec<(f64, f64)> = votes.iter().map(|&(a, len)| (skew_of(a), len)).filter(|&(x, _)| within(x)).collect();
        v.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(std::cmp::Ordering::Equal));
        let length: f64 = v.iter().map(|x| x.1).sum();
        if length <= 0.0 {
            continue;
        }
        let mut sum = 0.0;
        let a = v.iter().find(|x| { sum += x.1; sum >= length / 2.0 }).map(|x| x.0).unwrap_or(v[0].0);
        let set = |t: &Thing| -> Set {
            if let Some(x) = t.angle {
                if t.text && within(x) || !t.text && near(x, a) {
                    Set::Along
                } else if near(x, 0.0) {
                    Set::Upright
                } else {
                    Set::Loose
                }
            } else if !t.sides.is_empty() && t.sides.iter().all(|&x| near(x, a)) {
                Set::Along
            } else if !t.sides.is_empty() && t.sides.iter().all(|&x| near(x, 0.0)) {
                Set::Upright
            } else {
                Set::Loose
            }
        };
        // in the part's frame
        let framed = |t: &Thing| extent(&rotate(&t.pts, a));
        let meets = |p: (f64, f64, f64, f64), q: (f64, f64, f64, f64)| p.0 <= q.2 && q.0 <= p.2 && p.1 <= q.3 && q.1 <= p.3;
        let holds = |p: (f64, f64, f64, f64), q: (f64, f64, f64, f64)| p.0 <= q.0 && q.2 <= p.2 && p.1 <= q.1 && q.3 <= p.3;
        let mut mine: Vec<usize> = (0..things.len()).filter(|&i| things[i].as_ref().is_some_and(|t| t.text && set(t) == Set::Along)).collect();
        if mine.is_empty() {
            continue;
        }
        let mut k = extent(&mine.iter().flat_map(|&i| rotate(&things[i].as_ref().unwrap().pts, a)).collect::<Vec<_>>());
        // what stands within a glyph's height of it is set with it: the bullets drawn before the items of a list
        let mut hs: Vec<f64> = chars.iter().filter(|g| { let g = g.r(); visible(&g) && within(skew_of(g.a())) })
            .map(|g| { let f = extent(&rotate(&corners(g.r().bx()), a)); f.3 - f.1 }).collect();
        hs.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
        let h = hs[hs.len() / 2];
        let close = |p: (f64, f64, f64, f64), q: (f64, f64, f64, f64)| meets(p, (q.0 - h, q.1 - h, q.2 + h, q.3 + h));
        loop {
            let more: Vec<usize> = (0..things.len()).filter(|&i| !mine.contains(&i) && things[i].as_ref().is_some_and(|t| set(t) == Set::Along && close(framed(t), k))).collect();
            if more.is_empty() {
                break;
            }
            for &i in &more {
                let f = framed(things[i].as_ref().unwrap());
                k = (py::min(k.0, f.0), py::min(k.1, f.1), py::max(k.2, f.2), py::max(k.3, f.3));
            }
            mine.extend(more);
        }
        let inside: Vec<usize> = (0..things.len()).filter(|&i| !mine.contains(&i) && things[i].as_ref().is_some_and(|t| set(t) == Set::Loose && holds((k.0 - h, k.1 - h, k.2 + h, k.3 + h), framed(t)))).collect();
        mine.extend(inside);
        // the point it is turned about, its box turned onto the page as it stands, and set straight
        let (hx, hy) = ((k.0 + k.2) / 2.0, (k.1 + k.3) / 2.0);
        let (cx, cy) = rotate1(hx, hy, -a);
        let before = rotate(&corners(k), -a);
        let after = (k.0 - hx + cx, k.1 - hy + cy, k.2 - hx + cx, k.3 - hy + cy);
        let reaches = |p: (f64, f64, f64, f64)| crosses(&corners(p), &before) || p.0 < after.2 && after.0 < p.2 && p.1 < after.3 && after.1 < p.3;
        let ground = |p: (f64, f64, f64, f64)| holds(p, after) && holds(p, extent(&before));
        let apart = (0..things.len()).all(|i| {
            mine.contains(&i) || things[i].as_ref().is_none_or(|t| {
                let p = extent(&t.pts);
                !reaches(p) || ground(p)
            })
        });
        // a form's objects are turned with it, all of them
        let mut turned: Vec<usize> = mine.iter().map(|&i| top[i]).collect();
        turned.sort();
        turned.dedup();
        let whole = turned.iter().all(|&f| objs[f].kind != R::FPDF_PAGEOBJ_FORM
            || (0..objs.len()).all(|j| top[j] != f || j == f || objs[j].kind == R::FPDF_PAGEOBJ_FORM || things[j].is_none() || mine.contains(&j)));
        let alone = out.iter().all(|(_, o, _)| !(o.0 < after.2 && after.0 < o.2 && o.1 < after.3 && after.1 < o.3)) && turned.iter().all(|f| !taken.contains(f));
        if apart && whole && alone {
            taken.extend(turned.iter().copied());
            out.push(((a, cx, cy), after, turned));
        }
    }
    out
}

/// Two convex shapes, each by its corners, have a piece in common: no line along a side of either holds them apart.
/// Touching is not overlapping.
fn crosses(p: &[(f64, f64)], q: &[(f64, f64)]) -> bool {
    let hull = |pts: &[(f64, f64)]| -> Vec<(f64, f64)> {
        // the corners in their order around the shape (a box's four corners, given in any order)
        let (mx, my) = (pts.iter().map(|p| p.0).sum::<f64>() / pts.len() as f64, pts.iter().map(|p| p.1).sum::<f64>() / pts.len() as f64);
        let mut v = pts.to_vec();
        v.sort_by(|a, b| (a.1 - my).atan2(a.0 - mx).partial_cmp(&(b.1 - my).atan2(b.0 - mx)).unwrap_or(std::cmp::Ordering::Equal));
        v
    };
    let (p, q) = (hull(p), hull(q));
    for shape in [&p, &q] {
        for i in 0..shape.len() {
            let (a, b) = (shape[i], shape[(i + 1) % shape.len()]);
            let (nx, ny) = (b.1 - a.1, a.0 - b.0);
            if nx == 0.0 && ny == 0.0 {
                continue;
            }
            let span = |s: &[(f64, f64)]| {
                let d: Vec<f64> = s.iter().map(|c| c.0 * nx + c.1 * ny).collect();
                (crate::py::min_of(d.iter().copied()), crate::py::max_of(d.iter().copied()))
            };
            let ((p0, p1), (q0, q1)) = (span(&p), span(&q));
            if p1 <= q0 || q1 <= p0 {
                return false;
            }
        }
    }
    true
}

/// How many text objects back pdfium looks for the twin of a text object it takes for a copy
/// (CPDF_TextPage::IsSameAsPreTextObject).
const LOOKED_BACK: usize = 5;

/// The page's text as pdfium reads it, and with it the text pdfium leaves out though it stands on the page. pdfium
/// takes a text object for a copy of one of the five text objects before it where both have the same character codes
/// and font size - the font is not asked - and stand near each other by its own measure: less than a character apart
/// along the line, an eighth of the longer side of their box across it. It reads the copy nowhere. A wide text object
/// reaches a whole line down by that measure: »n.m. 190 bps« under the same words in the row above was left out, and
/// the row »Tier 1 capital ratio« stood without its last cells; and »월« after »6«, in another font under the same code,
/// was a copy of the »6« (»2026년 6 국제수지« for »2026년 6월 국제수지«).
///
/// A copy stands on its twin: it is drawn again where one of those five stands, in its font and its box
/// (drawn_again), or each of its glyphs stands over more than half of the same character as the page was first
/// read, and that one over more than half of it (on_twins: read_once's measure, on the boxes the glyphs are set in). A text object pdfium left out
/// that does neither is text of its own. pdfium tells nothing of an object it left out, so it is made to read it:
/// five empty text objects put before it in the page's list are all pdfium finds when it looks back (shielded).
/// The text is read so with every object left out that is not drawn again where it stands, to see their glyphs,
/// and then with those that are no copies; the empty objects are taken out again each time, and the page is as it
/// was. What is read that way only adds: where an object pdfium read before is not read now, or one that is a
/// copy is, the page's text is as pdfium first read it - five more text objects in the list move what pdfium
/// finds when it looks back from the objects after them, and an object read where it was left out takes the text
/// a marked content gives the next one (/ActualText). An object inside a form cannot be reached this way and
/// stays left out.
pub fn text_page<'p>(page: &'p Page<'p>) -> Result<TextPage<'p>, PdfiumError> {
    let tp = page.textpage()?;
    let n = unsafe { R::FPDFPage_CountObjects(page.raw) }.max(0);
    let texts: Vec<R::FPDF_PAGEOBJECT> = (0..n)
        .map(|i| unsafe { R::FPDFPage_GetObject(page.raw, i) })
        .filter(|&o| !o.is_null() && unsafe { R::FPDFPageObj_GetType(o) } == R::FPDF_PAGEOBJ_TEXT)
        .collect();
    if texts.is_empty() {
        return Ok(tp);
    }
    let read = objects_read(&tp);
    let left: Vec<R::FPDF_PAGEOBJECT> = (0..texts.len())
        .filter(|&k| !read.contains(&(texts[k] as usize)) && bounds(texts[k]).is_some() && !drawn_again(&texts, k))
        .map(|k| texts[k])
        .collect();
    if left.is_empty() {
        return Ok(tp);
    }
    let own: Vec<R::FPDF_PAGEOBJECT> = {
        let all = shielded(page, &left)?;
        let on = on_twins(&tp, &all, &left);
        left.into_iter().filter(|o| !on.contains(&(*o as usize))).collect()
    };
    if own.is_empty() {
        return Ok(tp);
    }
    let with = shielded(page, &own)?;
    let now = objects_read(&with);
    let wanted: HashSet<usize> = own.iter().map(|&o| o as usize).collect();
    if read.iter().all(|o| now.contains(o)) && now.iter().all(|o| read.contains(o) || wanted.contains(o)) {
        Ok(with)
    } else {
        Ok(tp)
    }
}

/// The text objects the characters of a text page belong to.
fn objects_read(tp: &TextPage) -> HashSet<usize> {
    (0..tp.count_chars()).map(|i| unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) } as usize).filter(|&o| o != 0).collect()
}

/// A page object's box (left, bottom, right, top), where it has one that is not empty.
fn bounds(o: R::FPDF_PAGEOBJECT) -> Option<(f32, f32, f32, f32)> {
    let (mut l, mut b, mut r, mut t) = (0f32, 0f32, 0f32, 0f32);
    if unsafe { R::FPDFPageObj_GetBounds(o, &mut l, &mut b, &mut r, &mut t) } != 0 && r > l && t > b { Some((l, b, r, t)) } else { None }
}

/// The text object at place k of the page's text objects is drawn again where one of the five before it stands:
/// in its font, in its box, to NOISE of the box's height.
fn drawn_again(texts: &[R::FPDF_PAGEOBJECT], k: usize) -> bool {
    let Some((l, b, r, t)) = bounds(texts[k]) else { return false };
    let font = unsafe { R::FPDFTextObj_GetFont(texts[k]) };
    let tol = crate::glyphs::NOISE as f32 * (t - b);
    texts[k.saturating_sub(LOOKED_BACK)..k].iter().any(|&o| {
        (unsafe { R::FPDFTextObj_GetFont(o) }) == font
            && bounds(o).is_some_and(|(l2, b2, r2, t2)| (l - l2).abs() <= tol && (b - b2).abs() <= tol && (r - r2).abs() <= tol && (t - t2).abs() <= tol)
    })
}

/// The page's text read with each of the text objects given behind five empty text objects (text_page).
fn shielded<'p>(page: &'p Page<'p>, objects: &[R::FPDF_PAGEOBJECT]) -> Result<TextPage<'p>, PdfiumError> {
    let wanted: HashSet<usize> = objects.iter().map(|&o| o as usize).collect();
    let n = unsafe { R::FPDFPage_CountObjects(page.raw) }.max(0);
    let places: Vec<(usize, R::FPDF_PAGEOBJECT)> = (0..n)
        .map(|i| (i as usize, unsafe { R::FPDFPage_GetObject(page.raw, i) }))
        .filter(|(_, o)| wanted.contains(&(*o as usize)))
        .collect();
    let mut shields: Vec<R::FPDF_PAGEOBJECT> = vec![];
    // from the last one, so the places of those before it stay
    for &(i, o) in places.iter().rev() {
        let font = unsafe { R::FPDFTextObj_GetFont(o) };
        for _ in 0..LOOKED_BACK {
            let s = if font.is_null() { std::ptr::null_mut() } else { unsafe { R::FPDFPageObj_CreateTextObj(page.doc.raw, font, 1.0) } };
            if s.is_null() {
                continue;
            }
            if unsafe { R::FPDFPage_InsertObjectAtIndex(page.raw, s, i) } != 0 {
                shields.push(s);
            } else {
                unsafe { R::FPDFPageObj_Destroy(s) };
            }
        }
    }
    let tp = page.textpage();
    for s in shields {
        unsafe {
            R::FPDFPage_RemoveObject(page.raw, s);
            R::FPDFPageObj_Destroy(s);
        }
    }
    tp
}

/// Those of the text objects given (left out of the text page first, read in the text page all) that stand on twins, or
/// have no glyph but spaces: each glyph of theirs stands over more than half of the same character as the page was
/// first read, and that one over more than half of it - the boxes they are set in, their advance and their font's
/// height, not their ink: the shadow of a headline stands off the ink of its thin glyphs, »一« and the quotation marks
/// of »盘点“十一五”«, and is a copy all the same.
fn on_twins(first: &TextPage, all: &TextPage, objects: &[R::FPDF_PAGEOBJECT]) -> HashSet<usize> {
    let glyphs = |tp: &TextPage, of: &dyn Fn(usize) -> bool| -> Vec<(u32, usize, (f64, f64, f64, f64))> {
        (0..tp.count_chars())
            .filter_map(|i| {
                let o = unsafe { R::FPDFText_GetTextObject(tp.raw, i as i32) } as usize;
                let u = unsafe { R::FPDFText_GetUnicode(tp.raw, i as i32) };
                if o == 0 || !of(o) || char::from_u32(u).is_none_or(|c| c.is_whitespace()) {
                    return None;
                }
                let mut k = R::FS_RECTF::default();
                if unsafe { R::FPDFText_GetLooseCharBox(tp.raw, i as i32, &mut k) } == 0 {
                    return None;
                }
                let (l, b, r, t) = (k.left.min(k.right) as f64, k.bottom.min(k.top) as f64, k.left.max(k.right) as f64, k.bottom.max(k.top) as f64);
                if r > l && t > b { Some((u, o, (l, b, r, t))) } else { None }
            })
            .collect()
    };
    let wanted: HashSet<usize> = objects.iter().map(|&o| o as usize).collect();
    let mut twins: HashMap<u32, Vec<(f64, f64, f64, f64)>> = HashMap::default();
    for (u, _, k) in glyphs(first, &|_| true) {
        twins.entry(u).or_default().push(k);
    }
    let mut off: HashSet<usize> = HashSet::default();
    for (u, o, (l, b, r, t)) in glyphs(all, &|o| wanted.contains(&o)) {
        let on = twins.get(&u).is_some_and(|ks| {
            ks.iter().any(|&(l2, b2, r2, t2)| {
                let common = (r.min(r2) - l.max(l2)).max(0.0) * (t.min(t2) - b.max(b2)).max(0.0);
                2.0 * common > (r - l) * (t - b) && 2.0 * common > (r2 - l2) * (t2 - b2)
            })
        });
        if !on {
            off.insert(o);
        }
    }
    wanted.into_iter().filter(|o| !off.contains(o)).collect()
}

/// The page's bounding box as pdfium shows it: (left, bottom, right, top).
pub fn shown(page: &Page) -> (f32, f32, f32, f32) {
    let mut k = R::FS_RECTF::default();
    unsafe { R::FPDF_GetPageBoundingBox(page.raw, &mut k) };
    (k.left, k.bottom, k.right, k.top)
}

/// A box (l, b, r, t) in the page's reading direction as [x0,y0,x1,y1] on a grid from 0 to 1000 relative to the page's
/// width and height, with (0,0) in the top left corner, as the page is shown - after /Rotate, within CropBox (as
/// LayoutLM and Qwen2-VL). The corners are rotated back from the reading direction to the file's coordinates, and
/// pdfium's own mapping to the screen (FPDF_PageToDevice) takes /Rotate and CropBox. It computes in whole units, so the
/// computing is done on a grid a hundred times finer, and rounded outward. A box is held to the page, unless held is
/// False: hidden text off the page has a box off the grid (hidden_places).
pub fn box_on_grid<'a>(page: &'a Page, direction: f64, mirror: bool, held: bool) -> impl Fn(f64, f64, f64, f64) -> (i64, i64, i64, i64) + 'a {
    grid_of(page, direction, mirror, held, false)
}

/// The grid of the page set straight (set_straight): box_on_grid as if the page had stood straight, where a turned
/// page's text stands once it is turned back, and a part's set straight (parts_set_straight) - the same as box_on_grid
/// on any other page.
pub fn straight_grid<'a>(page: &'a Page, direction: f64, mirror: bool) -> impl Fn(f64, f64, f64, f64) -> (i64, i64, i64, i64) + 'a {
    grid_of(page, direction, mirror, true, true)
}

fn grid_of<'a>(page: &'a Page, direction: f64, mirror: bool, held: bool, straight: bool) -> impl Fn(f64, f64, f64, f64) -> (i64, i64, i64, i64) + 'a {
    // pdfium's answers, kept from one call to the next
    let d = std::cell::Cell::new((0i32, 0i32));
    let turn = if straight { None } else { page.turn };
    let parts: &[(f64, f64, f64, (f64, f64, f64, f64))] = if straight { &[] } else { &page.parts };
    move |l, b, r, t| {
        let (l, b, r, t) = crate::frame::mirrored((l, b, r, t), mirror); // out of the mirror of a page read from the right
        let corners = [(l, b), (l, t), (r, b), (r, t)];
        let mut pts = if direction != 0.0 { crate::geometry::rotate(&corners, -direction) } else { corners.to_vec() };
        // a box in a part set straight (parts_set_straight) - its middle in the part's box - turned onto the page as the
        // part stands on it
        let (mx, my) = (pts.iter().map(|p| p.0).sum::<f64>() / 4.0, pts.iter().map(|p| p.1).sum::<f64>() / 4.0);
        if let Some(&(a, cx, cy, _)) = parts.iter().find(|p| p.3 .0 <= mx && mx <= p.3 .2 && p.3 .1 <= my && my <= p.3 .3) {
            pts = crate::geometry::rotate(&pts.iter().map(|p| (p.0 - cx, p.1 - cy)).collect::<Vec<_>>(), -a).into_iter().map(|p| (p.0 + cx, p.1 + cy)).collect();
        }
        if let Some((a, cx, cy)) = turn {
            // set straight (set_straight): turned onto the page as it stands
            pts = crate::geometry::rotate(&pts.iter().map(|p| (p.0 - cx, p.1 - cy)).collect::<Vec<_>>(), -a).into_iter().map(|p| (p.0 + cx, p.1 + cy)).collect();
        }
        let (mut xs, mut ys) = (vec![], vec![]);
        for (x, y) in pts {
            let (mut dx, mut dy) = d.get();
            unsafe { R::FPDF_PageToDevice(page.raw, 0, 0, 100000, 100000, 0, x, y, &mut dx, &mut dy) };
            d.set((dx, dy));
            let (dx, dy) = (dx as i64, dy as i64);
            xs.push(if held { dx.clamp(0, 100000) } else { dx });
            ys.push(if held { dy.clamp(0, 100000) } else { dy });
        }
        // the box holds all of it
        let fd = crate::py::floordiv_int;
        (fd(*xs.iter().min().unwrap(), 100), fd(*ys.iter().min().unwrap(), 100), -fd(-*xs.iter().max().unwrap(), 100),
         -fd(-*ys.iter().max().unwrap(), 100))
    }
}
