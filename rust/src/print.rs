//! The file read page by page (page_texts, unread_page) and its printer: the pages as they are read written as
//! HTML (page_html, document).
use crate::apart::{room, spread, Wire};
use crate::drawing::tiles;
use crate::file::{opened, Unreadable};
use crate::glyphs::Own;
use crate::images::hidden_pieces;
use crate::layout::{page_words, runs_of};
use crate::page::{box_on_grid, drawn_page};
use crate::pdfium::{Document, Page as PdfPage};
use crate::py;
use crate::read::read_page;
use crate::writer::{escape, html_of, text_of, Item, Sec, Section};
use crate::maps::IndexMap;
use std::path::Path;

/// A page as it is read: its number, from 1, and its sections in the reading order, as they are written (Written).
pub struct Page {
    pub number: usize,
    pub sections: Vec<Written>,
}

/// A section as it is written (html_of): its style, where it has a class, its HTML with STYLED where the class
/// stands, and what it shows of itself (Sect), by which the document tells its headings (headings). The classes are named for the whole document, in the order it first uses them (document), so a page read
/// in a copy of the process (spread) is written there and named here.
pub type Written = (Option<String>, String, Option<crate::heads::Sect>);

/// where a section's class stands before document names it: its tag holds no other zero byte, and the class comes
/// before the section's text
const STYLED: &str = "\u{0}";

/// A page's sections (write) as they are written (Written).
pub fn written(sections: &[Sec]) -> Vec<Written> {
    sections.iter().map(|s| {
        let mut style = None;
        let html = html_of(s, &mut |st: &str| {
            style = Some(st.to_string());
            STYLED.to_string()
        });
        let shown = match s {
            Sec::Section(x) => Some(x.shown.clone()),
            // an image shows where it stands: a title over a picture has something under it (headings)
            Sec::Img(b) => b.box_.map(|box_| crate::heads::Sect { kind: crate::heads::IMAGE, box_, ..Default::default() }),
            _ => None,
        };
        (style, html, shown)
    }).collect()
}

/// A page whose reading failed, as one region over all of it - what cannot be read as it stands, the sign to look
/// at the page: <div data-visual data-bbox="0,0,1000,1000">, with the text layer's visible words in it in stream
/// order, a line for each run (runs_of), its images among them as in a figure's region, <img data-bbox="…"> before
/// the first line that stands below the image's top (images_of), and its hidden text after the region, a section for
/// each piece, as hidden text that stands on no line (Hidden). Where even the words cannot be read, the region stands
/// empty: the text layer as it is would show the page's hidden text as its text. The page's sections (Page).
pub fn unread_page(doc: &Document, n: usize, own: Option<&Own>) -> Vec<Sec> {
    let mark = unread_region;
    let (page, links): (PdfPage, Vec<crate::links::Link>) = match drawn_page(doc, n) {
        Ok(p) => p,
        Err(_) => match doc.page(n) {
            Ok(p) => (p, vec![]),
            Err(_) => return vec![mark(vec![])],
        },
    };
    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (words, _unit, h, drawing, hidden_words) = page_words(doc, n, &page, &links, own, false);
        let grid = box_on_grid(&page, drawing.direction, drawing.mirror, true);
        let off = box_on_grid(&page, drawing.direction, drawing.mirror, false);
        let runs = if words.is_empty() { vec![] } else { runs_of(&words) };
        let shown: Vec<_> = drawing.images.iter().copied().filter(|b| !drawing.bullets.contains(b)).collect();
        let images: Vec<_> = tiles(&shown, h, &drawing.horizontals, &drawing.verticals).into_iter().filter(|b| !drawing.inline.contains(b)).collect();
        let place = |b: &(f64, f64, f64, f64)| runs.iter().position(|r| py::max_of(r.words.iter().map(|w| w.r().y)) < b.3).unwrap_or(runs.len());
        let mut placed: Vec<(usize, (f64, f64, f64, f64))> = tiles(&drawing.ground, h, &drawing.horizontals, &drawing.verticals).into_iter().map(|b| (0, b)).collect();
        placed.extend(py::sorted_by_key(images, |b| -b.3).into_iter().map(|b| (place(&b), b)));
        let mut lines: Vec<Item> = vec![];
        for i in 0..runs.len() + 1 {
            for (k, b) in &placed {
                if *k == i {
                    lines.push(Item::Img(crate::writer::Image { box_: Some(grid(b.0, b.1, b.2, b.3)), sha256: crate::drawing::sha256_in(*b, &drawing.sha256, &drawing.bullets), ..Default::default() }));
                }
            }
            if i < runs.len() {
                let t = runs[i].words.iter().map(|w| text_of(&w.r(), false, true)).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
                if !t.is_empty() {
                    lines.push(Item::Str(t));
                }
            }
        }
        let mut out = vec![mark(lines)];
        out.extend(hidden_pieces(&hidden_words).iter().map(|p| Sec::Hidden(p.placed(&off))));
        out
    }));
    got.unwrap_or_else(|_| vec![mark(vec![])])
}

/// The one region a page whose reading failed is written as (unread_page), with body in it.
fn unread_region(body: Vec<Item>) -> Sec {
    let shown = crate::heads::Sect { kind: crate::heads::VISUAL, box_: (0, 0, 1000, 1000), ..Default::default() };
    Sec::Section(Section { box_: Some((0, 0, 1000, 1000)), style: None, visual: true, body, shown, ocr: None })
}

/// What a failed reading says (what_failed): the panic's message.
pub fn what_failed(e: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = e.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = e.downcast_ref::<String>() {
        s.clone()
    } else {
        "a panic".into()
    }
}

/// What the document's head says of the file it was read from: the language its catalog names; the title, author,
/// subject and keywords its document information gives, and of the file itself the program it was written in
/// (Creator), the one that wrote the PDF (Producer) and when it was made and last changed (CreationDate, ModDate) -
/// each as the file gives it (Document::meta_text), empty where it gives none; its media type (»application/pdf«);
/// and the SHA-256 of its bytes (sha256_hex).
pub struct Head {
    pub lang: String,
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
    pub creator: String,
    pub producer: String,
    pub created: String,
    pub modified: String,
    pub media_type: String,
    pub source: String,
    /// the PDF's outline: it is not written, it is one of the things the levels of the headings are found from (levels)
    pub outline: Vec<crate::outline::Entry>,
}

impl Head {
    /// The head of the file whose bytes are data, opened as doc (None for a PDF without pages: only its stamp).
    pub fn of(doc: Option<&Document>, data: &[u8]) -> Head {
        let text = |tag: &str| doc.map(|d| d.meta_text(tag)).unwrap_or_default();
        Head {
            lang: doc.map(|d| d.language()).unwrap_or_default(),
            title: text("Title"),
            author: text("Author"),
            subject: text("Subject"),
            keywords: text("Keywords"),
            creator: text("Creator"),
            producer: text("Producer"),
            created: text("CreationDate"),
            modified: text("ModDate"),
            media_type: "application/pdf".into(),
            source: crate::file::sha256_hex(data),
            outline: doc.map(crate::outline::entries).unwrap_or_default(),
        }
    }
}

/// A value of the head on one line, as the file gives it: a line break, a tab and any other control character a
/// space, a run of spaces one, none at either end.
fn one_line(v: &str) -> String {
    v.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A date of the PDF (ISO 32000-1, 7.9.4: D:YYYYMMDDHHmmSSOHH'mm, each field after the year there only where the one
/// before it is) as ISO 8601 says it, to the field the file gives: »D:20231005123000+02'00'« 2023-10-05T12:30:00+02:00,
/// »D:2023« 2023, »D:20231005123000Z« 2023-10-05T12:30:00Z. A time is said with its minutes (an hour alone is the
/// hour's first minute, as the PDF reads it); a time without its offset has none, as the file does not say where
/// it was. A date that is not so - other text, a field out of its range, an offset with no time - stands as the
/// file gives it.
fn iso_date(v: &str) -> String {
    let t = one_line(v);
    let s = t.strip_prefix("D:").unwrap_or(&t).as_bytes();
    let digits = s.iter().take_while(|c| c.is_ascii_digit()).count();
    let num = |a: usize, b: usize| std::str::from_utf8(&s[a..b]).ok().and_then(|x| x.parse::<u32>().ok());
    if !matches!(digits, 4 | 6 | 8 | 10 | 12 | 14) {
        return t;
    }
    let field = |k: usize| num(4 + 2 * (k - 1), 6 + 2 * (k - 1));
    let ranges = [(1, 12), (1, 31), (0, 23), (0, 59), (0, 59)];
    let given: Vec<u32> = (1..=(digits - 4) / 2).filter_map(field).collect();
    if given.iter().zip(ranges).any(|(&f, (lo, hi))| f < lo || f > hi) {
        return t;
    }
    let mut out = format!("{:04}", num(0, 4).unwrap_or(0));
    for f in given.iter().take(2) {
        out += &format!("-{f:02}");
    }
    if given.len() > 2 {
        out += &format!("T{:02}:{:02}", given[2], given.get(3).copied().unwrap_or(0));
        if let Some(sec) = given.get(4) {
            out += &format!(":{sec:02}");
        }
    }
    // the offset: Z, or + or - and its hours, an apostrophe, its minutes, and an apostrophe PDF 1.7 writes after them
    let rest = &s[digits..];
    let zone = match rest.first() {
        None => return out,
        Some(b'Z') if rest[1..].iter().all(|&c| c == b'0' || c == b'\'') => "Z".to_string(),
        Some(&sign) if sign == b'+' || sign == b'-' => {
            let r: Vec<u8> = rest[1..].iter().copied().filter(|&c| c != b'\'').collect();
            let hm = std::str::from_utf8(&r).unwrap_or("");
            let ok = (hm.len() == 2 || hm.len() == 4) && hm.bytes().all(|c| c.is_ascii_digit()) && rest[1..].iter().take(2).all(|c| c.is_ascii_digit());
            let (h, m) = if ok { (hm[..2].parse::<u32>().unwrap_or(99), hm.get(2..4).map_or(0, |x| x.parse().unwrap_or(99))) } else { (99, 99) };
            if h > 23 || m > 59 {
                return t;
            }
            format!("{}{h:02}:{m:02}", sign as char)
        }
        _ => return t,
    };
    if given.len() <= 2 {
        return t;
    }
    out + &zone
}

/// A value of the head as an attribute's value: one line (one_line), with &, <, > and " as HTML's &amp;, &lt;, &gt;
/// and &quot;.
fn attribute(v: &str) -> String {
    escape(&one_line(v)).replace('"', "&quot;")
}

/// The pages of the PDF at path, opened as o (opened), as they are read, each its sections in the reading order
/// (Page, write), and what the document's head says of the file (Head); document writes them as one HTML document.
///
/// Where the file cannot be opened at all, opened says why (Unreadable). A file pdfium had to repair to open it is
/// read as pdfium repaired it, and a line on stderr says that it is damaged (Opened::repaired). A page whose reading
/// fails does not take the document with it: it is written as one region (unread_page), and
/// the reading goes on with the next page, said on stderr in a line.
///
/// Before the pages are read, a light pass over all of them finds the pieces of lines that stand on other pages too
/// (repeats), and each page is read with its own. Beyond that the pages do not depend on one another, and where the
/// machine has room (room), both the light pass and the reading run side by side in copies of the process (spread),
/// each page's pieces (Reader::pieces) and its reading written there (Written) and handed back; the lines on stderr
/// come in page order when all are read. The document is the same however many copies read it.
pub fn page_texts(path: &Path, o: crate::file::Opened) -> Result<(Head, Vec<Page>), Unreadable> {
    let shown = path.display();
    let head = Head::of(o.doc.as_ref(), &o.data);
    if o.doc.is_none() {
        return Ok((head, vec![]));
    }
    if o.repaired {
        eprintln!("digpdf: {shown} is damaged, and is read as pdfium repairs it");
    }
    let reader = Reader::new(path, o);
    // the pages are read side by side where there is room, each process reading the file as this one does
    // (serve_pages): a page reads the same after whichever pages its process read before it
    let n = reader.pages();
    let (k, args) = (room(n), [path.as_os_str()]);
    let asked = |pno: usize| {
        let mut msg = vec![];
        pno.put(&mut msg);
        msg
    };
    let repeats = if n >= crate::repeats::PAGES {
        crate::repeats::repeats(&spread(n, k, |pno| reader.pieces(pno), asked, "pieces", &args))
    } else {
        vec![vec![]; n]
    };
    let with_repeats = |pno: usize| {
        let mut msg = vec![];
        (pno, repeats[pno].clone()).put(&mut msg);
        msg
    };
    let pages = spread(n, k, |pno| reader.read_with(pno, &repeats[pno]), with_repeats, "pages", &args);
    Ok((head, pages.into_iter().enumerate().map(|(pno, (said, sections))| {
        if let Some(e) = said {
            eprintln!("digpdf: {e}");
        }
        Page { number: pno + 1, sections }
    }).collect()))
}

/// digpdf FILE: the file at path as one HTML document (document). The PDF is read page by page (page_texts), and
/// its headings, running heads and footers are told over the whole document (heads::marks). Unreadable says why
/// where the file cannot be read at all.
pub fn document_of(path: &Path) -> Result<String, Unreadable> {
    let data = crate::file::bytes_of(path)?;
    let (head, pages) = page_texts(path, crate::file::opened_from(path, data)?)?;
    Ok(document(&head, &pages, &crate::heads::marks(&pages, &head.outline)))
}

/// The fonts the pages read in a document may have used before it is opened anew (Reader::read): pdfium keeps each font
/// a page loads with the document until the document is closed, its program and the glyphs it drew - some 240 KB a font
/// in a statistical yearbook whose 622 pages use 30,805 fonts, up to 508 on a page, and which took more than 10 GB
/// before its last pages were read. An annual report's 673 pages use 302, and it reads 44 % slower in a document opened
/// for each page, its fonts loaded anew on every page. A bound on the memory, not on the reading.
const FONTS_HELD: usize = 1000;

/// The fonts the text objects of page use, by their handles, added to fonts (FONTS_HELD).
fn used_fonts(page: &crate::pdfium::Page, fonts: &mut crate::maps::HashSet<usize>) {
    for o in page.objects(usize::MAX) {
        if o.kind == crate::pdfium_sys::FPDF_PAGEOBJ_TEXT {
            fonts.insert(unsafe { crate::pdfium_sys::FPDFTextObj_GetFont(o.raw) } as usize);
        }
    }
}

/// The file at path as page_texts reads it, a page at a time (read).
pub struct Reader {
    path: String,
    data: std::rc::Rc<Vec<u8>>,
    pages: usize,
    /// the document the pages are read in, and the fonts the pages read in it have used (pdfium's, by their handles)
    reading: std::cell::RefCell<(Document, crate::maps::HashSet<usize>)>,
    // read once, and only for a file that needs it
    own: Own,
    /// the repeats of every page, where read reads them here (repeats)
    repeats: std::cell::OnceCell<Vec<Vec<crate::repeats::Repeat>>>,
}

impl Reader {
    /// The file at path, opened (opened), with pages.
    pub fn new(path: &Path, o: crate::file::Opened) -> Reader {
        let own = Own::new(o.data.clone());
        let doc = o.doc.expect("a document with pages");
        Reader { path: path.display().to_string(), data: o.data, pages: doc.len(), reading: std::cell::RefCell::new((doc, Default::default())), own,
                 repeats: Default::default() }
    }

    /// How many pages the file has.
    pub fn pages(&self) -> usize {
        self.pages
    }

    /// The document the pages are read in, opened anew from its bytes once the pages read in it have used more fonts
    /// than FONTS_HELD, with the fonts they have used: a page reads the same after whichever pages were read before it.
    fn held(&self) -> std::cell::RefMut<'_, (Document, crate::maps::HashSet<usize>)> {
        let mut held = self.reading.borrow_mut();
        if held.1.len() > FONTS_HELD {
            if let Ok(doc) = Document::open(self.data.clone()) {
                *held = (doc, Default::default());
            }
        }
        held
    }

    /// Page pno (from 0) as read reads it, with the repeats of every page read here first (repeats): for a reading that
    /// has no other process to read the pieces in (web).
    pub fn read(&self, pno: usize) -> (Option<String>, Vec<Written>) {
        let repeats = self.repeats.get_or_init(|| {
            if self.pages < crate::repeats::PAGES {
                return vec![vec![]; self.pages];
            }
            crate::repeats::repeats(&(0..self.pages).map(|p| self.pieces(p)).collect::<Vec<_>>())
        });
        self.read_with(pno, &repeats[pno])
    }

    /// The pieces of the lines of page pno (from 0) for the light pass (repeats::pieces), read in the document read
    /// reads in (held); none where pdfium fails on the page.
    pub fn pieces(&self, pno: usize) -> Vec<crate::repeats::Piece> {
        let mut held = self.held();
        let reading = &mut *held;
        let (doc, fonts) = (&reading.0, &mut reading.1);
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let Ok(page) = doc.page(pno) else { return vec![] };
            let got = crate::repeats::pieces_of(&page);
            used_fonts(&page, fonts);
            got
        })).unwrap_or_default()
    }

    /// Page pno (from 0), with the pieces of its lines that stand on other pages too (repeats): what stderr says of it,
    /// and its sections as they are written (Written). It is read in the document held.
    pub fn read_with(&self, pno: usize, repeats: &[crate::repeats::Repeat]) -> (Option<String>, Vec<Written>) {
        let mut held = self.held();
        let reading = &mut *held;
        let (doc, fonts, own) = (&reading.0, &mut reading.1, Some(&self.own));
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Vec<Sec>, String> {
            let (mut page, links) = drawn_page(doc, pno).map_err(|e| e.what)?;
            page.repeats = repeats.to_vec();
            let s = read_page(doc, pno, &page, &links, own);
            used_fonts(&page, fonts);
            Ok(s)
        }));
        let failed = match got {
            Ok(Ok(s)) => return (None, written(&s)),
            Ok(Err(e)) => e,
            Err(e) => what_failed(&e),
        };
        drop(held);
        self.unread(pno, &failed, false)
    }

    /// Page pno as a page whose reading failed for the reason failed: what stderr says of it, and the page written
    /// as one region (unread_page) - an empty one where bare, as unread_page writes it where even the words cannot be
    /// read. In WebAssembly a failure ends the instance that reads, and the page is written in another (web).
    pub fn unread(&self, pno: usize, failed: &str, bare: bool) -> (Option<String>, Vec<Written>) {
        let reading = self.reading.borrow();
        let sections = if bare { vec![unread_region(vec![])] } else { unread_page(&reading.0, pno, Some(&self.own)) };
        (Some(format!("{} p{} could not be read, and is written as one region: {failed}", self.path, pno + 1)), written(&sections))
    }
}

/// A process digpdf started of itself to read the pages of the file at path (spread, page_texts): the file opened as
/// page_texts opens it, then for each page asked for on stdin with its repeats, the page read (Reader::read_with)
/// and handed back on stdout, until stdin is closed.
pub fn serve_pages(path: &Path) {
    serve(path, &|reader, msg| {
        let (pno, repeats) = <(usize, Vec<crate::repeats::Repeat>)>::get(&mut &msg[..]);
        let mut out = vec![];
        reader.read_with(pno, &repeats).put(&mut out);
        out
    })
}

/// A process digpdf started of itself for the light pass over the pages of the file at path (spread, page_texts): as
/// serve_pages, each page asked for handed back as its pieces (Reader::pieces).
pub fn serve_pieces(path: &Path) {
    serve(path, &|reader, msg| {
        let mut out = vec![];
        reader.pieces(usize::get(&mut &msg[..])).put(&mut out);
        out
    })
}

/// The file at path opened as page_texts opens it, and each message on stdin answered on stdout, until stdin is
/// closed.
fn serve(path: &Path, answer: &dyn Fn(&Reader, &[u8]) -> Vec<u8>) {
    let o = match opened(path) {
        Ok(o) if o.doc.is_some() => o,
        _ => std::process::exit(1),
    };
    let reader = Reader::new(path, o);
    let (mut input, mut output) = (std::io::stdin().lock(), std::io::stdout().lock());
    while let Some(msg) = crate::apart::receive(&mut input) {
        if crate::apart::send(&mut output, &answer(&reader, &msg)).is_err() {
            return;
        }
    }
}

/// What the reader takes a section to be. This is a guess, not a verdict. Header is the page's running head, written as
/// <header>; Footer is its footer, written as <footer>; Heading(n) is a heading of level n in the
/// document, from 1 to 6, written as <hn>. The printer only writes the marks it is given: heads::marks
/// decides them from the whole document before printing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Header,
    Footer,
    Heading(usize),
}

/// The box a section's first tag says its text is presumed to be read from (data-ocr), and the section without it.
fn ocr_of(html: &str) -> (Option<String>, String) {
    let first = html.find('>').unwrap_or(html.len());
    let Some(at) = html[..first].find(" data-ocr=\"") else { return (None, html.to_string()) };
    let from = at + " data-ocr=\"".len();
    let Some(len) = html[from..first].find('"') else { return (None, html.to_string()) };
    (Some(html[from..from + len].to_string()), format!("{}{}", &html[..at], &html[from + len + 1..]))
}

/// Renames a section's element (the <div> or <p> that html_of wrote) to `tag` and keeps its attributes and content.
/// The printer uses it to write a mark (Mark) as the element name.
fn retagged(html: &str, tag: &str) -> String {
    let name = html[1..].find([' ', '>']).map_or("", |k| &html[1..1 + k]);
    match html.strip_suffix(&format!("</{name}>")) {
        Some(inner) if !name.is_empty() => format!("<{tag}{}</{tag}>", &inner[1 + name.len()..]),
        _ => html.to_string(),
    }
}

/// The box a section's first tag gives it (data-bbox), on the grid.
fn bbox_of(html: &str) -> Option<(i64, i64, i64, i64)> {
    let first = html.find('>').unwrap_or(html.len());
    let at = html[..first].find(" data-bbox=\"")? + " data-bbox=\"".len();
    let len = html[at..first].find('"')?;
    let v: Vec<i64> = html[at..at + len].split(',').filter_map(|x| x.parse().ok()).collect();
    (v.len() == 4).then(|| (v[0], v[1], v[2], v[3]))
}

/// Writes a page as HTML: <div data-page="n"> with one section per line. If a section has a mark (Mark), it is written
/// as the element the mark names. Consecutive sections that were read from the same scan's OCR layer are wrapped in one
/// <div data-ocr="x0,y0,x1,y1">, whose box is the scanned image's box. The wrapper also includes anything between two
/// such sections, as long as it is not text that the page shows on top of the scan: hidden text wherever its box is,
/// and an image, a hidden image or a data-visual region inside the scan's box. Text that the file shows on top of the
/// scan stays outside the wrapper.
pub fn page_html(page: &Page, marks: &[Option<Mark>], named: &mut dyn FnMut(&str) -> String) -> String {
    let taken: Vec<(Option<String>, String)> = page.sections.iter().map(|(_, html, _)| ocr_of(html)).collect();
    let mut areas: Vec<Option<String>> = taken.iter().map(|(o, _)| o.clone()).collect();
    let inside = |k: &str, html: &str| -> bool {
        let v: Vec<i64> = k.split(',').filter_map(|x| x.parse().ok()).collect();
        if html.starts_with("<div hidden") || html.starts_with("<span hidden") {
            return true;
        }
        let plain = html.starts_with("<img") || html.starts_with("<div data-visual");
        plain && v.len() == 4 && bbox_of(html).is_none_or(|b| v[0] <= b.0 && v[1] <= b.1 && b.2 <= v[2] && b.3 <= v[3])
    };
    let mut i = 0;
    while i < areas.len() {
        if let Some(k) = areas[i].clone() {
            let mut j = i + 1;
            while j < areas.len() && areas[j].is_none() && inside(&k, &taken[j].1) {
                j += 1;
            }
            if j > i + 1 && j < areas.len() && areas[j].as_deref() == Some(k.as_str()) {
                for a in areas.iter_mut().take(j).skip(i + 1) {
                    *a = Some(k.clone());
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    let mut lines: Vec<String> = vec![];
    let mut area: Option<String> = None;
    for (((style, _, _), m), ((_, html), ocr)) in page.sections.iter().zip(marks).zip(taken.into_iter().zip(areas)) {
        let tag = match m {
            Some(Mark::Header) => Some("header".to_string()),
            Some(Mark::Footer) => Some("footer".to_string()),
            Some(Mark::Heading(n)) => Some(format!("h{n}")),
            None => None,
        };
        if ocr != area {
            if area.is_some() {
                lines.push("</div>".to_string());
            }
            if let Some(k) = &ocr {
                lines.push(format!("<div data-ocr=\"{k}\">"));
            }
            area = ocr;
        }
        lines.push(match style {
            Some(st) => {
                let html = html.replacen(STYLED, &named(st), 1);
                match tag {
                    Some(t) => retagged(&html, &t),
                    None => html,
                }
            }
            None => html,
        });
    }
    if area.is_some() {
        lines.push("</div>".to_string());
    }
    let text = lines.join("\n");
    format!("<div data-page=\"{}\">\n{}</div>\n", page.number, if text.is_empty() { text } else { text + "\n" })
}

/// The CSS rules that every document starts with. A section keeps its line breaks and tabs (white-space:pre-wrap), and
/// sections get a small vertical margin, so that a browser shows where one section ends and the next begins. The page
/// is white and the text black, like a PDF's paper, so the colours of the section styles show as they do on the page
/// whatever the browser's own colours are. Table cells get thin borders so a browser shows where each cell ends.
/// Sections inside a data-ocr wrapper are styled like other sections, but the wrapper itself gets no white-space rule,
/// because the line breaks between its children would show as blank lines. The selectors match sections by their
/// position and not by their element, because a section can be a <div>, <p>, <h1>-<h6>, <header> or <footer>; images
/// are left out. A <th> looks like a <td> (not bold, not centred), so the elements change nothing in how a page looks.
pub const LINES: &str = "div[data-page]>:not(img):not([data-ocr]),div[data-ocr]>:not(img),li{white-space:pre-wrap}\nul,ol,table{white-space:normal}\ndiv[data-page]>:not(img),div[data-ocr]>:not(img){margin:.5em 0}\nbody{background:#fff;color:#000}\ntable{border-collapse:collapse}\ntd,th{border:1px solid #808080;padding:0 .25em}\nth{font-weight:inherit;text-align:inherit}\n";

/// The pages (page_texts) as one HTML document: the styles of its sections as classes in one <style> - s1, s2, …
/// in the order the document first uses them, each a style as CSS says it (font_of) - and the pages in its body. The
/// style shows a section's lines and a list item's as the source has them, a line after the other, and a tab as air
/// (LINES): a line break of the source is no <br>, and a reader of the source, an agent or a search, has it as it
/// is.
///
/// Before the style, the head says what the file says of itself (Head), each where the file gives it. What it says of
/// what the document holds, the document says as well, under HTML's own names: its language as <html lang>, its title
/// as <title>, its author, subject and keywords as <meta name="author">, <meta name="description"> and <meta
/// name="keywords">. What it says of the source file, of the HTML file would be false: the programs it was written in
/// and written by as <meta name="source.creator"> and <meta name="source.producer">, and when it was made and last
/// changed as <meta name="source.created"> and <meta name="source.modified">, in ISO 8601's form (iso_date). Then the
/// program and its version that wrote the document, <meta name="generator" content="digpdf 0.1.0">, the source file's
/// media type, <meta name="source.type" content="application/pdf">, and the SHA-256 of its bytes as sha256sum prints
/// it, <meta name="source.sha256" content="…">. Each value stands on one line, as the file gives it (one_line). Each
/// section has the mark it is given (marks: for every page, for every section, its Mark or None).
pub fn document(head: &Head, pages: &[Page], marks: &[Vec<Option<Mark>>]) -> String {
    let mut styles: IndexMap<String, String> = IndexMap::default();
    let mut named = |style: &str| -> String {
        let k = styles.len() + 1;
        styles.entry(style.to_string()).or_insert_with(|| format!("s{k}")).clone()
    };
    let body: String = pages.iter().zip(marks).map(|(p, m)| page_html(p, m, &mut named)).collect();
    let classes: String = styles.iter().map(|(v, k)| format!(".{k}{{{v}}}\n")).collect();
    let lang = if one_line(&head.lang).is_empty() { String::new() } else { format!(" lang=\"{}\"", attribute(&head.lang)) };
    let mut said = String::new();
    if !one_line(&head.title).is_empty() {
        said += &format!("<title>{}</title>\n", escape(&one_line(&head.title)));
    }
    let (created, modified) = (iso_date(&head.created), iso_date(&head.modified));
    for (name, v) in [("author", &head.author), ("description", &head.subject), ("keywords", &head.keywords), ("source.creator", &head.creator),
                      ("source.producer", &head.producer), ("source.created", &created), ("source.modified", &modified)] {
        if !one_line(v).is_empty() {
            said += &format!("<meta name=\"{name}\" content=\"{}\">\n", attribute(v));
        }
    }
    said += &format!("<meta name=\"generator\" content=\"digpdf {}\">\n", env!("CARGO_PKG_VERSION"));
    if !one_line(&head.media_type).is_empty() {
        said += &format!("<meta name=\"source.type\" content=\"{}\">\n", attribute(&head.media_type));
    }
    said += &format!("<meta name=\"source.sha256\" content=\"{}\">\n", head.source);
    format!("<!DOCTYPE html>\n<html{lang}>\n<head>\n<meta charset=\"utf-8\">\n{said}<style>\n{LINES}{classes}</style>\n</head>\n<body>\n{body}</body>\n</html>\n")
}

/// an image of a page or of a piece of it: 2 pixels per point (144 dpi), 2000 on the long side of a box longer than
/// 1000 points
pub const IMAGE_SCALE: f64 = 2.0;
pub const IMAGE_SIDE: f64 = 2000.0;

/// Page pno (from 0) as it is shown - after /Rotate, within the CropBox, with its annotations, on white paper - or
/// the piece of it in box: x0,y0,x1,y1 on the grid from 0 to 1000 of the page's width and height, with (0,0) in the
/// top left corner, the grid data-bbox is on (box_on_grid). The box of a region in the HTML is the image of the
/// region: what cannot be read as it stands is read from it. A box is held to the page (hidden text off the page has
/// a box off the grid), and a box with nothing of the page in it is an error.
///
/// The image has 2 pixels per point (IMAGE_SCALE), and where the box is longer than 1000 points, the scale that puts
/// 2000 pixels on its long side (IMAGE_SIDE): a piece of a large page has the pixels its own size allows, and a whole
/// page is the image renders_out.py makes of it. The piece is that part of the whole page drawn at its scale, the
/// pixels that hold all of the box, rounded outward as the box is - a pixel or two over the 2000. (width, height, its
/// pixels as RGB rows.)
pub fn page_image(doc: &Document, pno: usize, bx: (i64, i64, i64, i64)) -> Result<(usize, usize, Vec<u8>), String> {
    use crate::pdfium::R;
    let (x0, y0, x1, y1) = (bx.0.max(0), bx.1.max(0), bx.2.min(1000), bx.3.min(1000));
    if x0 >= x1 || y0 >= y1 {
        return Err(format!("the box {},{},{},{} holds nothing of the page", bx.0, bx.1, bx.2, bx.3));
    }
    let page = with_fields(doc, pno, doc.page(pno).map_err(|e| e.what)?).map_err(|e| e.what)?;
    let (w, h) = page.size();
    let scale = py::min(IMAGE_SCALE, IMAGE_SIDE / py::max((x1 - x0) as f64 * w / 1000.0, (y1 - y0) as f64 * h / 1000.0));
    // the whole page at that scale, in pixels
    let (sw, sh) = ((w * scale).ceil() as i64, (h * scale).ceil() as i64);
    let fd = py::floordiv_int;
    let (l, t, r, b) = (fd(x0 * sw, 1000), fd(y0 * sh, 1000), -fd(-x1 * sw, 1000), -fd(-y1 * sh, 1000));
    let (bw, bh) = ((r - l) as i32, (b - t) as i32);
    unsafe {
        let bm = R::FPDFBitmap_CreateEx(bw, bh, R::FPDFBitmap_BGR, std::ptr::null_mut(), 0);
        if bm.is_null() {
            return Err("the image cannot be made".into());
        }
        R::FPDFBitmap_FillRect(bm, 0, 0, bw, bh, 0xFFFFFFFF);
        R::FPDF_RenderPageBitmap(bm, page.raw, -l as i32, -t as i32, sw as i32, sh as i32, 0, R::FPDF_ANNOT);
        let st = R::FPDFBitmap_GetStride(bm) as usize;
        let buf = std::slice::from_raw_parts(R::FPDFBitmap_GetBuffer(bm) as *const u8, st * bh as usize);
        let mut rgb = Vec::with_capacity(bw as usize * bh as usize * 3);
        for y in 0..bh as usize {
            for x in 0..bw as usize {
                let p = &buf[y * st + 3 * x..y * st + 3 * x + 3];
                rgb.extend_from_slice(&[p[2], p[1], p[0]]);
            }
        }
        R::FPDFBitmap_Destroy(bm);
        Ok((bw as usize, bh as usize, rgb))
    }
}

/// The page with what is filled in its form fields drawn, as the reader reads it (drawn_page): pdfium draws a page's
/// annotations with it (FPDF_ANNOT), but not its widgets - the fields of a form, their values and check boxes - which
/// it draws only into a form it fills in. A page that has widgets is drawn flattened, its annotations drawn into the
/// page as they show, and its box as it was; a page that has none is drawn as it is.
fn with_fields<'a>(doc: &'a Document, pno: usize, page: PdfPage<'a>) -> Result<PdfPage<'a>, crate::pdfium::PdfiumError> {
    use crate::pdfium::R;
    let widgets = (0..unsafe { R::FPDFPage_GetAnnotCount(page.raw) }).any(|i| unsafe {
        let a = R::FPDFPage_GetAnnot(page.raw, i);
        let w = R::FPDFAnnot_GetSubtype(a) == R::FPDF_ANNOT_WIDGET;
        R::FPDFPage_CloseAnnot(a);
        w
    });
    if !widgets {
        return Ok(page);
    }
    let box_ = crate::page::shown(&page);
    if unsafe { R::FPDFPage_Flatten(page.raw, R::FLAT_NORMALDISPLAY) } != R::FLATTEN_SUCCESS {
        return Ok(page);
    }
    drop(page);
    let page = doc.page(pno)?;
    if crate::page::shown(&page) != box_ {
        unsafe { R::FPDFPage_SetMediaBox(page.raw, box_.0, box_.1, box_.2, box_.3) };
    }
    Ok(page)
}

/// An RGB image as PNG bytes: its rows unfiltered, deflated (the pixels are the image's; the bytes are not PIL's).
pub fn png(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
    png_of(w, h, 3, rgb)
}

/// An image of 1 (grey), 3 (RGB) or 4 (RGB and alpha) channels as PNG bytes, as png writes it.
pub fn png_of(w: usize, h: usize, channels: usize, px: &[u8]) -> Vec<u8> {
    use std::io::Write;
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut c = crc32fast::Hasher::new();
        c.update(kind);
        c.update(data);
        out.extend(kind);
        out.extend(data);
        out.extend(c.finalize().to_be_bytes());
    }
    let row = w * channels;
    let mut raw = Vec::with_capacity((row + 1) * h);
    for y in 0..h {
        raw.push(0);
        raw.extend_from_slice(&px[y * row..(y + 1) * row]);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&raw).unwrap();
    let idat = z.finish().unwrap();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = vec![];
    ihdr.extend((w as u32).to_be_bytes());
    ihdr.extend((h as u32).to_be_bytes());
    ihdr.extend([8, match channels { 1 => 0, 4 => 6, _ => 2 }, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// `int(s)` of a number as a person writes it: white space around it, a sign, digits of any script.
fn int_of(s: &str) -> Option<i64> {
    let t = py::strip(s);
    let (neg, d) = match t.strip_prefix('-') { Some(d) => (true, d), None => (false, t.strip_prefix('+').unwrap_or(t)) };
    if d.is_empty() || d.starts_with('_') || d.ends_with('_') || d.contains("__") {
        return None;
    }
    let mut n: i64 = 0;
    for c in d.chars().filter(|c| *c != '_') {
        n = n.checked_mul(10)?.checked_add(crate::unicode::decimal(c)? as i64)?;
    }
    Some(if neg { -n } else { n })
}

/// digpdf FILE.pdf PAGE [X0,Y0,X1,Y1]: page n (from 1, as data-page="n" counts) of the PDF at path, or the piece
/// of it in box (data-bbox's text, »120,40,880,300«), as PNG bytes (page_image). The file is opened as page_texts
/// opens it, a damaged one as pdfium repairs it, and the error says why one cannot be read at all, or what is wrong
/// with the page or the box.
pub fn image_of(path: &Path, n: i64, bx: Option<&str>) -> Result<Vec<u8>, String> {
    image_in(path, n, bx, || crate::file::opened_from(path, crate::file::bytes_of(path)?))
}

/// What an image's own dictionary says of how it is painted, as the file has it (image_masking): its soft mask or
/// its mask as an image of its own, as alpha (width, height, a byte a pixel, 255 painted); that it has such a mask
/// in a filter lopdf does not decode (unread: DCTDecode, JPXDecode, JBIG2Decode, CCITTFaxDecode); the colour ranges
/// its mask keys out (a pair of numbers a component); that it is itself a stencil, painted in its fill colour; and
/// that it says how its samples are read (Decode).
#[derive(Default, Debug)]
pub struct Masking {
    pub alpha: Option<(usize, usize, Vec<u8>)>,
    pub unread: bool,
    pub key: Option<Vec<i64>>,
    pub stencil: bool,
    pub decode: bool,
}

/// The masking (Masking) of the image of the file whose data, as the file stores it, has the SHA-256 sha, as lopdf
/// reads the file: the first image stream with that data. None where lopdf does not read the file or finds no such
/// image (an image in a page's content, »BI … ID … EI«, is no object of its own).
pub fn image_masking(data: &[u8], sha: &str) -> Option<Masking> {
    use lopdf::Object;
    let pdf = lopdf::Document::load_mem(data).ok()?;
    let deref = |o: &Object| -> Option<Object> {
        match o {
            Object::Reference(id) => pdf.get_object(*id).ok().cloned(),
            _ => Some(o.clone()),
        }
    };
    let int = |o: Option<Object>| -> Option<i64> {
        match o? {
            Object::Integer(i) => Some(i),
            Object::Real(r) => Some(r as i64),
            _ => None,
        }
    };
    let image = crate::file::image_stream(&pdf, sha)?.clone();
    let d = &image.dict;
    let mut out = Masking {
        stencil: matches!(d.get(b"ImageMask").ok().and_then(|o| deref(o)), Some(Object::Boolean(true))),
        decode: d.get(b"Decode").is_ok(),
        ..Default::default()
    };
    // a mask as an image of its own: its samples, a bit or a byte each, as alpha
    let as_alpha = |m: &lopdf::Stream, soft: bool| -> Option<(usize, usize, Vec<u8>)> {
        let (w, h) = (int(m.dict.get(b"Width").ok().cloned())? as usize, int(m.dict.get(b"Height").ok().cloned())? as usize);
        let bpc = if soft { int(m.dict.get(b"BitsPerComponent").ok().cloned()).unwrap_or(8) as usize } else { 1 };
        let raw = m.decompressed_content().ok()?;
        let row = (w * bpc).div_ceil(8);
        if w == 0 || h == 0 || raw.len() < row * h {
            return None;
        }
        // an explicit mask paints where its sample is 0, as a stencil does; its Decode [1 0] the other way
        let inverted = matches!(m.dict.get(b"Decode").ok().and_then(|o| deref(o)), Some(Object::Array(ref a)) if a.first().and_then(|x| int(Some(x.clone()))) == Some(1));
        if ![1, 2, 4, 8, 16].contains(&bpc) {
            return None;
        }
        let max = (1u32 << bpc.min(8)) - 1;
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let a = if bpc == 16 {
                    raw[y * row + x * 2]
                } else {
                    let bit = x * bpc;
                    let v = ((raw[y * row + bit / 8] as u32) >> (8 - bpc - bit % 8)) & max;
                    (v * 255 / max) as u8
                };
                px.push(if soft { a } else if (a == 0) != inverted { 255 } else { 0 });
            }
        }
        Some((w, h, px))
    };
    if let Some(Object::Stream(m)) = d.get(b"SMask").ok().and_then(|o| deref(o)) {
        out.alpha = as_alpha(&m, true);
        out.unread = out.alpha.is_none();
    } else {
        match d.get(b"Mask").ok().and_then(|o| deref(o)) {
            Some(Object::Stream(m)) => {
                out.alpha = as_alpha(&m, false);
                out.unread = out.alpha.is_none();
            }
            Some(Object::Array(a)) => out.key = a.iter().map(|x| int(deref(x))).collect(),
            _ => {}
        }
    }
    Some(out)
}

/// Whether a call's argument is a SHA-256 as data-sha256 gives it: 64 hexadecimal digits.
pub fn is_sha256(a: &str) -> bool {
    a.len() == 64 && a.chars().all(|c| c.is_ascii_hexdigit())
}

/// The image of the file at path whose SHA-256 is sha (as data-sha256 gives it), as a file of its own
/// (PageObject::image_file), as it is in the file - not as the page draws it, turned, cut or seen through, which the
/// call with its box gives: a JPEG as the file stores it, any other image as PNG, its own mask its alpha. The first
/// image of that name the pages draw, in the order of the pages and of each page's stream, in a form or not. An image
/// no page draws, or one pdfium cannot decode, is said in a line, with nothing written.
pub fn image_file_of(path: &Path, sha: &str) -> Result<Vec<u8>, String> {
    image_file_in(path, sha, crate::file::bytes_of(path).map_err(|e| e.0)?)
}

/// image_file_of, of the file whose bytes are data, said by path - in WebAssembly (web), the bytes it is handed.
pub fn image_file_in(path: &Path, sha: &str, data: Vec<u8>) -> Result<Vec<u8>, String> {
    let shown = path.display();
    let sha = sha.to_ascii_lowercase();
    let o = crate::file::opened_from(path, data).map_err(|e| e.0)?;
    if o.repaired {
        eprintln!("digpdf: {shown} is damaged, and is read as pdfium repairs it");
    }
    let Some(doc) = o.doc.as_ref() else {
        return Err(format!("{shown} has no image {sha}"));
    };
    // the page as the reader draws it (drawn_page): an image an annotation draws is drawn into it, as the reader has it
    for n in 0..doc.len() {
        let Ok((page, _)) = crate::page::drawn_page(doc, n) else { continue };
        for obj in page.objects(4) {
            if obj.kind == crate::pdfium::R::FPDF_PAGEOBJ_IMAGE && obj.image_sha256() == sha {
                let masking = image_masking(&o.data, &sha);
                return obj.image_file(doc.raw, page.raw, masking.as_ref()).ok_or_else(|| format!("{shown}: the image {sha} on p{} cannot be decoded", n + 1));
            }
        }
    }
    Err(format!("{shown} has no image {sha}"))
}

/// image_of, of the file open opens - in WebAssembly (web), the bytes it is handed - path the name it is said by.
pub fn image_in(path: &Path, n: i64, bx: Option<&str>, open: impl FnOnce() -> Result<crate::file::Opened, Unreadable>) -> Result<Vec<u8>, String> {
    let shown = path.display();
    let grid = match bx {
        None => (0, 0, 1000, 1000),
        Some(b) => {
            let v: Vec<Option<i64>> = b.split(',').map(int_of).collect();
            if v.len() != 4 || v.iter().any(|x| x.is_none()) {
                return Err(format!("the box is four whole numbers on the 0-1000 grid, x0,y0,x1,y1 as data-bbox gives them, not »{b}«"));
            }
            (v[0].unwrap(), v[1].unwrap(), v[2].unwrap(), v[3].unwrap())
        }
    };
    let o = open().map_err(|e| e.0)?;
    let pages = o.doc.as_ref().map(|d| d.len()).unwrap_or(0);
    if !(1 <= n && n <= pages as i64) {
        return Err(format!("{shown} has {}, and no page {n}", if pages == 1 { "1 page".to_string() } else { format!("{pages} pages") }));
    }
    if o.repaired {
        eprintln!("digpdf: {shown} is damaged, and is drawn as pdfium repairs it");
    }
    let (w, h, rgb) = page_image(o.doc.as_ref().unwrap(), n as usize - 1, grid).map_err(|e| format!("{shown} p{n} cannot be drawn: {e}"))?;
    Ok(png(w, h, &rgb))
}
