//! pdfium as the reader has it: the library set up as pypdfium2 sets it up, and that library's helpers -
//! PdfDocument, PdfPage, PdfTextPage, get_objects - doing what they do, in the calls they make. The raw calls
//! (`FPDF...`) are the functions of pdfium_sys, called as they are.
use crate::pdfium_sys::*;
use std::ffi::{c_int, c_ulong, c_void};
use std::rc::Rc;
use std::sync::Once;

pub use crate::pdfium_sys as R;

static INIT: Once = Once::new();

/// pdfium set up as pypdfium2 sets it up when it is imported: FPDF_InitLibraryWithConfig, config version 2, no font
/// paths of its own - and without the fonts of the machine it runs on: a font the file does not embed is stood in for
/// by one pdfium has built in, on every system alike, so a file reads the same wherever it is read. Where pdfium
/// looks for the system's fonts and how it picks one differ between Linux, macOS and Windows (a Windows machine has
/// the Arial a file names and does not embed, and the letters' boxes would come from it); on the Linux the output is
/// checked on, pdfium took none of its fonts, and the documents are the same without them.
pub fn init() {
    INIT.call_once(set_up);
}

fn set_up() {
    unsafe {
        let mut config = FPDF_LIBRARY_CONFIG { version: 2, ..Default::default() };
        FPDF_InitLibraryWithConfig(&mut config);
        FPDF_SetSystemFontInfo(std::ptr::null_mut());
    }
}

/// pdfium as it is when it has just been set up (init): what it drew and every document it opened gone, its fonts
/// fitted to nothing - in a process that draws for the reading (apart), before each drawing. Nothing pdfium gave may
/// be held across it.
pub fn fresh() {
    init();
    unsafe { FPDF_DestroyLibrary() };
    set_up();
}

/// pypdfium2's PdfiumError: what failed, and pdfium's error code where it has one.
#[derive(Debug, Clone)]
pub struct PdfiumError {
    pub what: String,
    pub err_code: Option<c_ulong>,
}

impl std::fmt::Display for PdfiumError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.what)
    }
}

impl std::error::Error for PdfiumError {}

/// pypdfium2's PdfDocument, opened from bytes: the bytes live as long as it.
pub struct Document {
    pub raw: FPDF_DOCUMENT,
    _data: Rc<Vec<u8>>,
    /// each page's turn as it is read, once it is known: the angle it is set straight by and the point it is turned
    /// about, or None for a page that stands straight (page::drawn_page); a process that draws for the reading is
    /// told it (apart)
    pub turns: std::cell::RefCell<std::collections::HashMap<usize, Option<(f64, f64, f64)>>>,
    /// each page's parts set straight as it is read, once they are known (page::PartTurn); a process that draws for
    /// the reading is told them (apart)
    pub parts: std::cell::RefCell<std::collections::HashMap<usize, Vec<crate::page::PartTurn>>>,
    /// the fields of a form each page has, as drawn_page read them before it drew them in, and the number of the page's
    /// own objects (form_fields)
    pub fields: std::cell::RefCell<std::collections::HashMap<usize, (Vec<crate::page::Field>, usize)>>,
    /// the document's form as pdfium reads it, opened for the first page that has a field (Document::form): pdfium tells
    /// a field's type and whether a box is ticked only through it. It holds its info, which pdfium reads as long as it
    /// is open: version 1 and no calls back, zeros
    form: std::cell::RefCell<Option<(FPDF_FORMHANDLE, Box<[u64; 128]>)>>,
}

impl Document {
    /// PdfDocument(data): FPDF_LoadMemDocument64, and an error with pdfium's last error where the document has no
    /// page.
    pub fn open(data: Rc<Vec<u8>>) -> Result<Document, PdfiumError> {
        init();
        let raw = unsafe { FPDF_LoadMemDocument64(data.as_ptr() as *mut c_void, data.len(), std::ptr::null_mut()) };
        if unsafe { FPDF_GetPageCount(raw) } < 1 {
            let code = unsafe { FPDF_GetLastError() };
            if !raw.is_null() {
                unsafe { FPDF_CloseDocument(raw) }
            }
            return Err(PdfiumError { what: format!("Failed to load document (PDFium: {}).", code), err_code: Some(code) });
        }
        Ok(Document { raw, _data: data, turns: Default::default(), parts: Default::default(), fields: Default::default(), form: Default::default() })
    }

    /// Of a file pdfium opens and finds no page in: whether pdfium read it by its own cross-reference table
    /// (by_its_table) - None where pdfium does not open the file at all.
    pub fn pageless(data: &Rc<Vec<u8>>) -> Option<bool> {
        init();
        let raw = unsafe { FPDF_LoadMemDocument64(data.as_ptr() as *mut c_void, data.len(), std::ptr::null_mut()) };
        if raw.is_null() {
            return None;
        }
        let by_its_table = unsafe { FPDF_DocumentHasValidCrossReferenceTable(raw) != 0 };
        unsafe { FPDF_CloseDocument(raw) }
        Some(by_its_table)
    }

    /// Whether pdfium read the file by its own cross-reference table (FPDF_DocumentHasValidCrossReferenceTable):
    /// false where it could not, and made a table of its own from what it found in the file.
    pub fn by_its_table(&self) -> bool {
        unsafe { FPDF_DocumentHasValidCrossReferenceTable(self.raw) != 0 }
    }

    /// len(doc)
    pub fn len(&self) -> usize {
        unsafe { FPDF_GetPageCount(self.raw).max(0) as usize }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The bytes the document is read from.
    pub fn data(&self) -> &Rc<Vec<u8>> {
        &self._data
    }

    /// The text the file's document information gives under tag (FPDF_GetMetaText: Title, Author, Subject,
    /// Keywords, Creator, Producer, CreationDate, ModDate) as pdfium decodes it, UTF-8 written without its mark read
    /// as UTF-8 (unmarked_utf8), empty where it gives none.
    pub fn meta_text(&self, tag: &str) -> String {
        let tag = std::ffi::CString::new(tag).expect("a tag without a zero byte");
        unmarked_utf8(utf16le(&bytes_of(|buf, n| unsafe { FPDF_GetMetaText(self.raw, tag.as_ptr() as FPDF_BYTESTRING, buf, n as c_ulong) as usize })))
    }

    /// The language the file's catalog names (FPDFCatalog_GetLanguage, its /Lang), as meta_text reads a text,
    /// empty where it names none.
    pub fn language(&self) -> String {
        unmarked_utf8(utf16le(&bytes_of(|buf, n| unsafe { FPDFCatalog_GetLanguage(self.raw, buf, n as c_ulong) as usize })))
    }

    /// doc[n]: FPDF_LoadPage, an error where pdfium gives no page.
    pub fn page(&self, n: usize) -> Result<Page<'_>, PdfiumError> {
        let raw = unsafe { FPDF_LoadPage(self.raw, n as c_int) };
        if raw.is_null() {
            return Err(PdfiumError { what: "Failed to load page.".into(), err_code: None });
        }
        Ok(Page { raw, doc: self, turn: None, parts: vec![], turned: Default::default(), fields: vec![], drawn_in: Default::default(), repeats: vec![] })
    }

    /// The document's form, as pdfium reads it (FPDFDOC_InitFormFillEnvironment), opened once, when it is first asked
    /// for; None where pdfium cannot open it.
    pub fn form(&self) -> Option<FPDF_FORMHANDLE> {
        let mut form = self.form.borrow_mut();
        if form.is_none() {
            let mut info: Box<[u64; 128]> = Box::new([0; 128]);
            unsafe { *(info.as_mut_ptr() as *mut c_int) = 1 };
            let h = unsafe { FPDFDOC_InitFormFillEnvironment(self.raw, info.as_mut_ptr() as *mut c_void) };
            *form = Some((h, info));
        }
        form.as_ref().map(|f| f.0).filter(|h| !h.is_null())
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        if let Some((h, _)) = self.form.borrow_mut().take() {
            if !h.is_null() {
                unsafe { FPDFDOC_ExitFormFillEnvironment(h) }
            }
        }
        unsafe { FPDF_CloseDocument(self.raw) }
    }
}

/// pypdfium2's PdfPage: closed when it goes.
pub struct Page<'d> {
    pub raw: FPDF_PAGE,
    pub doc: &'d Document,
    /// the angle the page was turned back by before it is read, and the point it was turned about (drawn_page)
    pub turn: Option<(f64, f64, f64)>,
    /// the parts of the page set straight (page::parts_set_straight): each with the angle it was turned back by, the
    /// point it was turned about, and the box it stands in set straight
    pub parts: Vec<(f64, f64, f64, (f64, f64, f64, f64))>,
    /// the text objects of those parts (their pointers)
    pub turned: std::collections::HashSet<usize>,
    /// the fields of a form on the page, where they stand on it as it is read (drawn_page, form_fields)
    pub fields: Vec<crate::page::Field>,
    /// the text objects pdfium drew into the page from its annotations (drawn_page): what a field shows typed in it
    pub drawn_in: crate::maps::HashSet<usize>,
    /// the pieces of its lines that stand on other pages of the document too (repeats::repeats), as the page is read
    pub repeats: Vec<crate::repeats::Repeat>,
}

impl<'d> Page<'d> {
    /// page.get_size()
    pub fn size(&self) -> (f64, f64) {
        unsafe { (FPDF_GetPageWidthF(self.raw) as f64, FPDF_GetPageHeightF(self.raw) as f64) }
    }

    /// page.get_rotation(): the page's /Rotate, in degrees.
    pub fn rotation(&self) -> i64 {
        (unsafe { FPDFPage_GetRotation(self.raw) }) as i64 * 90
    }

    /// page.get_textpage()
    pub fn textpage(&self) -> Result<TextPage<'_>, PdfiumError> {
        let raw = unsafe { FPDFText_LoadPage(self.raw) };
        if raw.is_null() {
            return Err(PdfiumError { what: "Failed to load text page.".into(), err_code: None });
        }
        Ok(TextPage { raw, page: self })
    }

    /// page.get_objects(max_depth=depth): the page's objects in the order pdfium has them, each form's objects right
    /// after it, down to depth levels of forms.
    pub fn objects(&self, max_depth: usize) -> Vec<Rc<PageObject>> {
        let mut out = vec![];
        objects_in(self.raw, None, 0, max_depth, &mut out);
        out
    }
}

fn objects_in(page: FPDF_PAGE, form: Option<&Rc<PageObject>>, level: usize, max_depth: usize, out: &mut Vec<Rc<PageObject>>) {
    let n = unsafe {
        match form {
            Some(f) => FPDFFormObj_CountObjects(f.raw),
            None => FPDFPage_CountObjects(page),
        }
    };
    if n < 0 {
        panic!("Failed to get number of pageobjects.");
    }
    for i in 0..n {
        let raw = unsafe {
            match form {
                Some(f) => FPDFFormObj_GetObject(f.raw, i as c_ulong),
                None => FPDFPage_GetObject(page, i),
            }
        };
        if raw.is_null() {
            panic!("Failed to get pageobject.");
        }
        let o = Rc::new(PageObject { raw, kind: unsafe { FPDFPageObj_GetType(raw) }, level, container: form.cloned() });
        out.push(o.clone());
        if o.kind == FPDF_PAGEOBJ_FORM && level + 1 < max_depth {
            objects_in(page, Some(&o), level + 1, max_depth, out);
        }
    }
}

impl Drop for Page<'_> {
    fn drop(&mut self) {
        unsafe { FPDF_ClosePage(self.raw) }
    }
}

/// pypdfium2's PdfObject as get_objects gives it: the object, its type, how deep in forms it lies, and the form it
/// lies in.
pub struct PageObject {
    pub raw: FPDF_PAGEOBJECT,
    pub kind: c_int,
    pub level: usize,
    pub container: Option<Rc<PageObject>>,
}

impl PageObject {
    /// An image object's data as the file stores it - its stream, still in its filters (an empty Vec for any other
    /// object).
    pub fn image_data(&self) -> Vec<u8> {
        let n = unsafe { FPDFImageObj_GetImageDataRaw(self.raw, std::ptr::null_mut(), 0) } as usize;
        let mut out = vec![0u8; n];
        if n > 0 {
            let got = unsafe { FPDFImageObj_GetImageDataRaw(self.raw, out.as_mut_ptr() as *mut c_void, n as c_ulong) } as usize;
            out.truncate(got.min(n));
        }
        out
    }

    /// The SHA-256 of an image object's data as the file stores it (image_data), as sha256sum prints it: the image's
    /// name in the document (data-sha256), the same for every place it is drawn.
    pub fn image_sha256(&self) -> String {
        crate::file::sha256_hex(&self.image_data())
    }

    /// The filters an image object's data is stored in, in the order the file names them (»DCTDecode«, »FlateDecode«).
    pub fn image_filters(&self) -> Vec<String> {
        let n = unsafe { FPDFImageObj_GetImageFilterCount(self.raw) }.max(0);
        (0..n).map(|i| {
            let len = unsafe { FPDFImageObj_GetImageFilter(self.raw, i, std::ptr::null_mut(), 0) } as usize;
            let mut buf = vec![0u8; len];
            if len > 0 {
                unsafe { FPDFImageObj_GetImageFilter(self.raw, i, buf.as_mut_ptr() as *mut c_void, len as c_ulong) };
            }
            String::from_utf8_lossy(&buf).trim_end_matches('\0').to_string()
        }).collect()
    }

    /// An image object as a file of its own, as it is in the file, at its own size and not turned (doc and page: the
    /// document and the page it is drawn on; masking: what its dictionary says of how it is painted, as lopdf reads the
    /// file - None where lopdf does not find it). As the file stores it where that is a JPEG (its one filter DCTDecode)
    /// of grey or colour (one or three components) with no mask and no Decode of its own, which any viewer shows as the
    /// page does; otherwise as PNG: its pixels as pdfium decodes them, grey or colour, and where it has a mask of its
    /// own, that mask as alpha - a soft mask's samples, a mask's painted ones, the colours a mask keys out; a stencil
    /// is its fill colour where it paints. A mask lopdf does not decode, or an image lopdf does not find, takes its
    /// alpha from pdfium's painting of it alone (image_painted), which has the mask's shapes but not its every value:
    /// pdfium paints the image again, smoothed. A JPEG of four components (CMYK) is often stored inverted, the PDF's
    /// own word putting it right, and shows black as it is stored; a pattern of a chart is an image black all over that
    /// its soft mask paints in stripes, a black field without it. None where pdfium cannot decode it.
    pub fn image_file(&self, doc: FPDF_DOCUMENT, page: FPDF_PAGE, masking: Option<&crate::print::Masking>) -> Option<Vec<u8>> {
        // a JPEG whose dictionary gives it no mask, as it is, before pdfium decodes it: one pdfium cannot decode - its
        // colour space refused - is still the file's
        let plain = masking.is_some_and(|m| !m.unread && m.alpha.is_none() && m.key.is_none() && !m.stencil && !m.decode);
        if plain && self.image_filters() == ["DCTDecode"] {
            let data = self.image_data();
            if matches!(jpeg_components(&data), Some(1) | Some(3)) {
                return Some(data);
            }
        }
        let (w, h, channels, px) = self.image_pixels()?;
        // pdfium's painting where the file's own mask is not read
        let painted = masking.is_none_or(|m| m.unread).then(|| self.image_painted(doc, page, w, h)).flatten()
            .filter(|p| p.chunks(4).any(|x| x[3] < 255));
        let masked = painted.is_some() || masking.is_some_and(|m| m.alpha.is_some() || m.key.is_some() || m.stencil);
        if !masked && !masking.is_some_and(|m| m.decode) && self.image_filters() == ["DCTDecode"] {
            let data = self.image_data();
            if matches!(jpeg_components(&data), Some(1) | Some(3)) {
                return Some(data);
            }
        }
        if !masked {
            return Some(crate::print::png_of(w, h, channels, &px));
        }
        // an image lopdf does not find: as pdfium paints it
        let Some(m) = masking else {
            return painted.map(|p| crate::print::png_of(w, h, 4, &p));
        };
        // as colour and alpha, a pixel each
        let mut rgba: Vec<[u8; 4]> = (0..w * h).map(|i| match channels {
            1 => [px[i], px[i], px[i], 255],
            4 => [px[4 * i], px[4 * i + 1], px[4 * i + 2], px[4 * i + 3]],
            _ => [px[3 * i], px[3 * i + 1], px[3 * i + 2], 255],
        }).collect();
        if m.stencil {
            // pdfium gives a stencil's painted samples white and the rest black: it paints in its fill colour
            let (mut r, mut g, mut b, mut a) = (0, 0, 0, 255);
            unsafe { FPDFPageObj_GetFillColor(self.raw, &mut r, &mut g, &mut b, &mut a) };
            for p in rgba.iter_mut() {
                *p = [r as u8, g as u8, b as u8, p[0]];
            }
        }
        if let Some((mw, mh, alpha)) = &m.alpha {
            for y in 0..h {
                for x in 0..w {
                    let s = alpha[(y * mh / h) * mw + x * mw / w] as u32;
                    let p = &mut rgba[y * w + x];
                    p[3] = (p[3] as u32 * s / 255) as u8;
                }
            }
        } else if let Some(p) = &painted {
            for (q, x) in rgba.iter_mut().zip(p.chunks(4)) {
                q[3] = x[3];
            }
        }
        // the colours a mask keys out, a range a component, as the samples are, where they are what pdfium gives
        if let Some(key) = m.key.as_ref().filter(|k| k.len() == 2 * channels.min(3) && channels != 4) {
            let n = key.len() / 2;
            for p in rgba.iter_mut() {
                if (0..n).all(|c| key[2 * c] <= p[c] as i64 && p[c] as i64 <= key[2 * c + 1]) {
                    p[3] = 0;
                }
            }
        }
        Some(crate::print::png_of(w, h, 4, &rgba.concat()))
    }

    /// An image object's pixels as pdfium decodes them (FPDFImageObj_GetBitmap), without its mask: its width and
    /// height, 1 (grey), 3 (RGB) or 4 (RGB and alpha) channels, and the samples, row by row.
    fn image_pixels(&self) -> Option<(usize, usize, usize, Vec<u8>)> {
        let bm = unsafe { FPDFImageObj_GetBitmap(self.raw) };
        if bm.is_null() {
            return None;
        }
        let (w, h, stride, format) = unsafe {
            (FPDFBitmap_GetWidth(bm).max(0) as usize, FPDFBitmap_GetHeight(bm).max(0) as usize, FPDFBitmap_GetStride(bm).max(0) as usize, FPDFBitmap_GetFormat(bm))
        };
        let buf = unsafe { FPDFBitmap_GetBuffer(bm) } as *const u8;
        let out = if buf.is_null() || w == 0 || h == 0 {
            None
        } else {
            let data = unsafe { std::slice::from_raw_parts(buf, stride * h) };
            Some(match format {
                f if f == FPDFBitmap_Gray => (w, h, 1, (0..h).flat_map(|y| data[y * stride..y * stride + w].to_vec()).collect::<Vec<u8>>()),
                f if f == FPDFBitmap_BGR => (w, h, 3, (0..h).flat_map(|y| (0..w).flat_map(move |x| { let p = y * stride + x * 3; [data[p + 2], data[p + 1], data[p]] })).collect()),
                f if f == FPDFBitmap_BGRA || f == FPDFBitmap_BGRA_Premul => (w, h, 4, (0..h).flat_map(|y| (0..w).flat_map(move |x| { let p = y * stride + x * 4; [data[p + 2], data[p + 1], data[p], data[p + 3]] })).collect()),
                _ => (w, h, 3, (0..h).flat_map(|y| (0..w).flat_map(move |x| { let p = y * stride + x * 4; [data[p + 2], data[p + 1], data[p]] })).collect()),
            })
        };
        unsafe { FPDFBitmap_Destroy(bm) };
        out
    }

    /// An image object as pdfium paints it alone, with its mask, at its own size w x h and not turned: its matrix set
    /// to its size for the painting (FPDFImageObj_GetRenderedBitmap paints it at its matrix's size, its first row on
    /// top), and given back after. RGB and alpha a pixel, row by row; None where pdfium paints nothing of that size.
    fn image_painted(&self, doc: FPDF_DOCUMENT, page: FPDF_PAGE, w: usize, h: usize) -> Option<Vec<u8>> {
        let mut was = FS_MATRIX::default();
        let own = FS_MATRIX { a: w as f32, b: 0.0, c: 0.0, d: h as f32, e: 0.0, f: 0.0 };
        let bm = unsafe {
            FPDFPageObj_GetMatrix(self.raw, &mut was);
            FPDFPageObj_SetMatrix(self.raw, &own);
            let bm = FPDFImageObj_GetRenderedBitmap(doc, page, self.raw);
            FPDFPageObj_SetMatrix(self.raw, &was);
            bm
        };
        if bm.is_null() {
            return None;
        }
        let (bw, bh, stride, format) = unsafe {
            (FPDFBitmap_GetWidth(bm).max(0) as usize, FPDFBitmap_GetHeight(bm).max(0) as usize, FPDFBitmap_GetStride(bm).max(0) as usize, FPDFBitmap_GetFormat(bm))
        };
        let buf = unsafe { FPDFBitmap_GetBuffer(bm) } as *const u8;
        let out = (!buf.is_null() && bw == w && bh == h && (format == FPDFBitmap_BGRA || format == FPDFBitmap_BGRA_Premul)).then(|| {
            let data = unsafe { std::slice::from_raw_parts(buf, stride * h) };
            (0..h).flat_map(|y| (0..w).flat_map(move |x| { let p = y * stride + x * 4; [data[p + 2], data[p + 1], data[p], data[p + 3]] })).collect()
        });
        unsafe { FPDFBitmap_Destroy(bm) };
        out
    }
}

/// The number of components a JPEG's frame header (SOFn) gives: 1 grey, 3 colour, 4 CMYK; None where its markers do
/// not lead to one.
fn jpeg_components(data: &[u8]) -> Option<u8> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 4 <= data.len() {
        if data[i] != 0xFF {
            return None;
        }
        let marker = data[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        // a frame header: SOF0 to SOF15 but DHT (C4), JPG (C8) and DAC (CC)
        if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
            return data.get(i + 9).copied();
        }
        i += 2 + len;
    }
    None
}

/// pypdfium2's PdfTextPage: closed when it goes.
pub struct TextPage<'p> {
    pub raw: FPDF_TEXTPAGE,
    pub page: &'p Page<'p>,
}

impl TextPage<'_> {
    /// tp.count_chars()
    pub fn count_chars(&self) -> usize {
        let n = unsafe { FPDFText_CountChars(self.raw) };
        if n < 0 {
            panic!("Failed to get character count.");
        }
        n as usize
    }

    /// tp.get_charbox(i): (left, bottom, right, top); an error where pdfium has no box.
    pub fn charbox(&self, i: usize) -> Result<(f64, f64, f64, f64), PdfiumError> {
        let (mut l, mut r, mut b, mut t) = (0.0, 0.0, 0.0, 0.0);
        let ok = unsafe { FPDFText_GetCharBox(self.raw, i as c_int, &mut l, &mut r, &mut b, &mut t) };
        if ok == 0 {
            return Err(PdfiumError { what: "Failed to get charbox.".into(), err_code: None });
        }
        Ok((l, b, r, t))
    }

    /// The size glyph i is set in. A glyph is drawn in its font size times its matrix, so a negative font size is the
    /// size turned a half turn (matrix): the size is its magnitude. »/F -100 Tf« under a matrix of -0.12 is upright
    /// text at 12 points.
    pub fn font_size(&self, i: usize) -> f64 {
        unsafe { FPDFText_GetFontSize(self.raw, i as c_int) }.abs()
    }

    /// The matrix glyph i is drawn in: pdfium's matrix for it, turned a half turn where its font size is negative
    /// (font_size), so the angle and the direction of its axes are the ones it is shown at. False where pdfium has
    /// no matrix for it.
    pub fn matrix(&self, i: usize, mx: &mut FS_MATRIX) -> bool {
        if unsafe { FPDFText_GetMatrix(self.raw, i as c_int, mx) } == 0 {
            return false;
        }
        if unsafe { FPDFText_GetFontSize(self.raw, i as c_int) } < 0.0 {
            (mx.a, mx.b, mx.c, mx.d) = (-mx.a, -mx.b, -mx.c, -mx.d);
        }
        true
    }
}

impl Drop for TextPage<'_> {
    fn drop(&mut self) {
        unsafe { FPDFText_ClosePage(self.raw) }
    }
}

/// A text of the file that pdfium read byte by byte, each byte a letter of PDFDocEncoding - the file gave it no
/// byte order mark, which a text in UTF-16 or UTF-8 is to begin with (ISO 32000-2, 7.9.2.2) - read as UTF-8 where
/// its bytes are UTF-8 and some of them stand beyond ASCII: the file wrote it in UTF-8 without the mark, as a
/// program may (»UdlÃ¥n« is »Udlån«). Bytes beyond ASCII that are UTF-8 by chance would be letters of PDFDocEncoding
/// such as »Ã©« side by side, which a text does not hold. A text pdfium read otherwise, or whose bytes are no
/// UTF-8, stays as pdfium read it.
fn unmarked_utf8(text: String) -> String {
    let byte = |c: char| crate::links::PDF_DOC_ENCODING.iter().position(|&u| u != 0 && u as u32 == c as u32).map(|b| b as u8);
    let bytes: Option<Vec<u8>> = text.chars().map(|c| if c == '\0' { Some(0) } else { byte(c) }).collect();
    match bytes {
        Some(b) if b.iter().any(|&x| x >= 0x80) => String::from_utf8(b).unwrap_or(text),
        _ => text,
    }
}

/// pdfium's UTF-16LE text, up to its terminating zero, a lone surrogate as U+FFFD.
pub fn utf16le(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    String::from_utf16_lossy(&units)
}

/// The text a pdfium call writes into a buffer it is asked for twice: first its length with no buffer, then the
/// bytes - `get(None, 0)`, then `get(buf, n)`: the length first, then the bytes.
pub fn bytes_of(get: impl Fn(*mut c_void, usize) -> usize) -> Vec<u8> {
    let n = get(std::ptr::null_mut(), 0);
    if n == 0 {
        return vec![];
    }
    let mut buf = vec![0u8; n];
    get(buf.as_mut_ptr() as *mut c_void, n);
    buf
}
