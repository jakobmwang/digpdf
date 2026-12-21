//! The links of a page (page_links).
use crate::pdfium::{Document, Page, R};
use crate::py;
use std::ffi::{c_int, c_ulong};

/// A link: where it goes, and its box (left, bottom, right, top) in page points.
pub type Link = (String, (f64, f64, f64, f64));

/// The page's link annotations and where each goes: (target, box) with the box as (left, bottom, right, top) in page
/// points, corners ordered whichever way the file wrote them. The target is the address of a URI action as the file
/// writes it, without the spaces and line breaks around it, `#page=n` for a jump to page n of the document itself -
/// the page's number as <div data-page="n"> gives it - and a file's path for a jump into another file or a launch of
/// it. A link that goes nowhere the file says - a jump to a page the document does not have, a named action - has no
/// target and is left out.
pub fn page_links(doc: &Document, n: usize, page: &Page) -> Vec<Link> {
    let mut out = vec![];
    let mut pos: c_int = 0;
    let mut link: R::FPDF_LINK = std::ptr::null_mut();
    fn text(raw: Vec<u8>) -> String {
        let mut end = raw.len();
        while end > 0 && raw[end - 1] == 0 {
            end -= 1;
        }
        let raw = &raw[..end];
        match py::utf8(raw) {
            Some(s) => py::strip(&s).to_string(),
            None => py::strip(&py::latin1(raw)).to_string(),
        }
    }
    let page_of = |dest: R::FPDF_DEST| -> Option<String> {
        let k = if !dest.is_null() { unsafe { R::FPDFDest_GetDestPageIndex(doc.raw, dest) } } else { -1 };
        if 0 <= k && (k as usize) < doc.len() { Some(format!("#page={}", k + 1)) } else { None }
    };
    while unsafe { R::FPDFLink_Enumerate(page.raw, &mut pos, &mut link) } != 0 {
        let action = unsafe { R::FPDFLink_GetAction(link) };
        let kind = if !action.is_null() { Some(unsafe { R::FPDFAction_GetType(action) } as c_int) } else { None };
        let target = if action.is_null() {
            page_of(unsafe { R::FPDFLink_GetDest(doc.raw, link) })
        } else if kind == Some(R::PDFACTION_URI) {
            Some(text(crate::pdfium::bytes_of(|buf, n| unsafe {
                R::FPDFAction_GetURIPath(doc.raw, action, buf, n as c_ulong) as usize
            })))
        } else if kind == Some(R::PDFACTION_GOTO) {
            page_of(unsafe { R::FPDFAction_GetDest(doc.raw, action) })
        } else if kind == Some(R::PDFACTION_REMOTEGOTO) || kind == Some(R::PDFACTION_LAUNCH) {
            // the annotation FPDFLink_Enumerate gave: pos is one past its place in the page's /Annots
            let written = written_file_path(doc, n, pos as usize - 1);
            Some(text(written.unwrap_or_else(|| crate::pdfium::bytes_of(|buf, k| unsafe { R::FPDFAction_GetFilePath(action, buf, k as c_ulong) as usize }))))
        } else {
            None
        };
        let mut rect = R::FS_RECTF::default();
        let target = match target {
            Some(t) if !t.is_empty() => t,
            _ => continue,
        };
        if unsafe { R::FPDFLink_GetAnnotRect(link, &mut rect) } == 0 {
            continue;
        }
        let (l, r) = sorted2(rect.left as f64, rect.right as f64);
        let (b, t) = sorted2(rect.bottom as f64, rect.top as f64);
        out.push((target, (l, b, r, t)));
    }
    out
}

thread_local! {
    /// The document whose links' file paths are read from the file (written_file_path), as lopdf reads it, and the
    /// bytes it is read from.
    static WRITTEN: std::cell::RefCell<Option<(*const Vec<u8>, Option<lopdf::Document>)>> = const { std::cell::RefCell::new(None) };
}

/// The path of the file a link's action jumps into or launches - annotation k of page n's /Annots - as the file
/// writes it, in UTF-8: what pdfium's FPDFAction_GetFilePath gives on Linux. pdfium turns the path into the system's
/// own on Windows (»/« made »\«) and on macOS (»/« made »:«), and reads its bytes in the system's code page there;
/// the path the file writes is the same on every system. As pdfium reads it (CPDF_Action::GetFilePath,
/// CPDF_FileSpec::GetFileName): the action's /F - a file specification's /UF as text (PDF_DecodeText), else its /F,
/// as the file specification's address where /FS is /URL, else its /DOS, /Mac or /Unix, whichever comes first, or
/// /F itself as a string - or, for a launch without /F, the /F of its /Win; the bytes of all but /UF as Latin-1. None
/// where lopdf does not read the file, or its pages are not pdfium's.
fn written_file_path(doc: &Document, n: usize, k: usize) -> Option<Vec<u8>> {
    use lopdf::Object;
    let data = doc.data();
    WRITTEN.with(|w| {
        let mut w = w.borrow_mut();
        if w.as_ref().is_none_or(|(of, _)| *of != std::rc::Rc::as_ptr(data)) {
            let pdf = lopdf::Document::load_mem(data).ok().filter(|p| p.get_pages().len() == doc.len());
            *w = Some((std::rc::Rc::as_ptr(data), pdf));
        }
        let pdf = w.as_ref()?.1.as_ref()?;
        let direct = |o: &Object| -> Option<Object> {
            match o {
                Object::Reference(id) => pdf.get_object(*id).ok().cloned(),
                o => Some(o.clone()),
            }
        };
        let dict_of = |o: &Object| -> Option<lopdf::Dictionary> {
            match direct(o)? {
                Object::Dictionary(d) => Some(d),
                Object::Stream(s) => Some(s.dict),
                _ => None,
            }
        };
        let page = pdf.get_dictionary(*pdf.get_pages().get(&(n as u32 + 1))?).ok()?;
        let annots = match direct(page.get(b"Annots").ok()?)? {
            Object::Array(a) => a,
            _ => return None,
        };
        let action = dict_of(dict_of(annots.get(k)?)?.get(b"A").ok()?)?;
        let string = |d: &lopdf::Dictionary, key: &[u8]| -> Option<Vec<u8>> {
            match direct(d.get(key).ok()?)? {
                Object::String(s, _) => Some(s),
                _ => None,
            }
        };
        let latin1 = |b: &[u8]| -> Vec<u32> { b.iter().map(|&c| c as u32).collect() };
        let mut name: Vec<u32> = vec![];
        match action.get(b"F").ok().and_then(direct) {
            Some(Object::Dictionary(spec)) => {
                if let Some(uf) = string(&spec, b"UF") {
                    name = decoded_text(&uf);
                }
                if name.is_empty() {
                    if let Some(f) = string(&spec, b"F") {
                        name = latin1(&f);
                    }
                }
                let url = matches!(spec.get(b"FS").ok().and_then(direct), Some(Object::Name(ref v)) if v == b"URL");
                if !url && name.is_empty() {
                    if let Some(v) = [&b"DOS"[..], b"Mac", b"Unix"].iter().find_map(|key| string(&spec, key)) {
                        name = latin1(&v);
                    }
                }
            }
            Some(Object::String(s, _)) => name = latin1(&s),
            Some(_) => {}
            None => {
                let launch = matches!(action.get(b"S").ok().and_then(direct), Some(Object::Name(ref v)) if v == b"Launch");
                if launch {
                    if let Some(win) = action.get(b"Win").ok().and_then(dict_of) {
                        name = match win.get(b"F").ok().and_then(direct) {
                            Some(Object::String(s, _)) | Some(Object::Name(s)) => latin1(&s),
                            _ => vec![],
                        };
                    }
                }
            }
        }
        Some(utf8_of(&name))
    })
}

/// pdfium's PDF_DecodeText: UTF-16 after its byte order mark, or UTF-8 after its own, a language's mark between two
/// U+001B left out - or PDFDocEncoding - as characters (a lone surrogate kept as a unit, as pdfium keeps it on Linux).
fn decoded_text(b: &[u8]) -> Vec<u32> {
    let units: Vec<u32> = if b.len() >= 2 && (b[..2] == [0xfe, 0xff] || b[..2] == [0xff, 0xfe]) {
        let be = b[0] == 0xfe;
        let u16s: Vec<u16> = b[2..].chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
        char::decode_utf16(u16s.iter().copied()).map(|r| r.map(|c| c as u32).unwrap_or_else(|e| e.unpaired_surrogate() as u32)).collect()
    } else if b.len() >= 3 && b[..3] == [0xef, 0xbb, 0xbf] {
        String::from_utf8_lossy(&b[3..]).chars().map(|c| c as u32).collect()
    } else {
        return b.iter().map(|&c| PDF_DOC_ENCODING[c as usize] as u32).collect();
    };
    let mut out = vec![];
    let mut i = 0;
    while i < units.len() {
        if units[i] == 0x1b {
            i += 1;
            while i < units.len() && units[i] != 0x1b {
                i += 1;
            }
            i += 1;
            continue;
        }
        out.push(units[i]);
        i += 1;
    }
    out
}

/// Characters as UTF-8 bytes, a surrogate as the three bytes its number takes (as pdfium's ToUTF8 writes it).
fn utf8_of(chars: &[u32]) -> Vec<u8> {
    let mut out = vec![];
    for &c in chars {
        match c {
            0..=0x7f => out.push(c as u8),
            0x80..=0x7ff => out.extend([0xc0 | (c >> 6) as u8, 0x80 | (c & 0x3f) as u8]),
            0x800..=0xffff => out.extend([0xe0 | (c >> 12) as u8, 0x80 | ((c >> 6) & 0x3f) as u8, 0x80 | (c & 0x3f) as u8]),
            _ => out.extend([0xf0 | (c >> 18) as u8, 0x80 | ((c >> 12) & 0x3f) as u8, 0x80 | ((c >> 6) & 0x3f) as u8, 0x80 | (c & 0x3f) as u8]),
        }
    }
    out
}

/// pdfium's kPDFDocEncoding: the character of each byte of a text string in PDFDocEncoding.
pub(crate) const PDF_DOC_ENCODING: [u16; 256] = [
    0x0000, 0x0001, 0x0002, 0x0003, 0x0004, 0x0005, 0x0006, 0x0007, 0x0008, 0x0009, 0x000a, 0x000b, 0x000c, 0x000d,
    0x000e, 0x000f, 0x0010, 0x0011, 0x0012, 0x0013, 0x0014, 0x0015, 0x0016, 0x0017, 0x02d8, 0x02c7, 0x02c6, 0x02d9,
    0x02dd, 0x02db, 0x02da, 0x02dc, 0x0020, 0x0021, 0x0022, 0x0023, 0x0024, 0x0025, 0x0026, 0x0027, 0x0028, 0x0029,
    0x002a, 0x002b, 0x002c, 0x002d, 0x002e, 0x002f, 0x0030, 0x0031, 0x0032, 0x0033, 0x0034, 0x0035, 0x0036, 0x0037,
    0x0038, 0x0039, 0x003a, 0x003b, 0x003c, 0x003d, 0x003e, 0x003f, 0x0040, 0x0041, 0x0042, 0x0043, 0x0044, 0x0045,
    0x0046, 0x0047, 0x0048, 0x0049, 0x004a, 0x004b, 0x004c, 0x004d, 0x004e, 0x004f, 0x0050, 0x0051, 0x0052, 0x0053,
    0x0054, 0x0055, 0x0056, 0x0057, 0x0058, 0x0059, 0x005a, 0x005b, 0x005c, 0x005d, 0x005e, 0x005f, 0x0060, 0x0061,
    0x0062, 0x0063, 0x0064, 0x0065, 0x0066, 0x0067, 0x0068, 0x0069, 0x006a, 0x006b, 0x006c, 0x006d, 0x006e, 0x006f,
    0x0070, 0x0071, 0x0072, 0x0073, 0x0074, 0x0075, 0x0076, 0x0077, 0x0078, 0x0079, 0x007a, 0x007b, 0x007c, 0x007d,
    0x007e, 0x0000, 0x2022, 0x2020, 0x2021, 0x2026, 0x2014, 0x2013, 0x0192, 0x2044, 0x2039, 0x203a, 0x2212, 0x2030,
    0x201e, 0x201c, 0x201d, 0x2018, 0x2019, 0x201a, 0x2122, 0xfb01, 0xfb02, 0x0141, 0x0152, 0x0160, 0x0178, 0x017d,
    0x0131, 0x0142, 0x0153, 0x0161, 0x017e, 0x0000, 0x20ac, 0x00a1, 0x00a2, 0x00a3, 0x00a4, 0x00a5, 0x00a6, 0x00a7,
    0x00a8, 0x00a9, 0x00aa, 0x00ab, 0x00ac, 0x0000, 0x00ae, 0x00af, 0x00b0, 0x00b1, 0x00b2, 0x00b3, 0x00b4, 0x00b5,
    0x00b6, 0x00b7, 0x00b8, 0x00b9, 0x00ba, 0x00bb, 0x00bc, 0x00bd, 0x00be, 0x00bf, 0x00c0, 0x00c1, 0x00c2, 0x00c3,
    0x00c4, 0x00c5, 0x00c6, 0x00c7, 0x00c8, 0x00c9, 0x00ca, 0x00cb, 0x00cc, 0x00cd, 0x00ce, 0x00cf, 0x00d0, 0x00d1,
    0x00d2, 0x00d3, 0x00d4, 0x00d5, 0x00d6, 0x00d7, 0x00d8, 0x00d9, 0x00da, 0x00db, 0x00dc, 0x00dd, 0x00de, 0x00df,
    0x00e0, 0x00e1, 0x00e2, 0x00e3, 0x00e4, 0x00e5, 0x00e6, 0x00e7, 0x00e8, 0x00e9, 0x00ea, 0x00eb, 0x00ec, 0x00ed,
    0x00ee, 0x00ef, 0x00f0, 0x00f1, 0x00f2, 0x00f3, 0x00f4, 0x00f5, 0x00f6, 0x00f7, 0x00f8, 0x00f9, 0x00fa, 0x00fb,
    0x00fc, 0x00fd, 0x00fe, 0x00ff,
];

/// `sorted((a, b))` of two floats: a first unless b < a.
fn sorted2(a: f64, b: f64) -> (f64, f64) {
    if b < a { (b, a) } else { (a, b) }
}
