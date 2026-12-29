//! digpdf in WebAssembly: the reading page_texts does and the page images image_of draws, called from JavaScript
//! (web/digpdf.mjs) a step at a time, where there is no file, no process and no thread to start.
//!
//! pdfium is pdfium-binaries' package »wasm«, a module of its own (an Emscripten build) whose functions digpdf imports
//! (pdfium_sys) and whose memory it shares: digpdf is linked with its memory imported, and allocates in pdfium's heap
//! (PdfiumHeap), so a pointer means the same in both modules and pdfium's functions are called as they are. digpdf's
//! own data and stack lie in a block of that heap that digpdf.mjs reserves before digpdf is instantiated. A digpdf and
//! the pdfium it shares memory with are a pair.
//!
//! Where natively the reading starts a process, here the JavaScript makes another pair:
//! - a page is drawn apart from the reading (apart::drawn) in a second pair, which draws one page at a time as the
//!   process that draws does (digpdf_draw, apart::drawing);
//! - a page whose reading fails ends the pair that reads it - a panic in WebAssembly cannot be caught - and what it
//!   said reaches the JavaScript (failed); the pages read so far are kept, and the reading goes on in a new pair,
//!   where the failed page is written as natively (digpdf_unread, Reader::unread).
//! So the pages are read one call at a time (digpdf_page), handed to the JavaScript as the processes that read pages
//! hand them back (spread), and written as one document at the end (digpdf_document).
//!
//! Each export hands back its reply as [u32 length, the high bit set where it failed][bytes], in the heap, for the
//! JavaScript to read and free (digpdf_free).
use crate::apart::Wire;
use crate::print::{document, image_in, Head, Page, Reader, Written};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    /// len random bytes at dest: the browser's or Node's crypto.getRandomValues
    fn random_fill(dest: *mut u8, len: usize);
    /// pdfium's malloc and free (the Emscripten module's)
    fn pdfium_malloc(size: usize) -> *mut u8;
    fn pdfium_free(ptr: *mut u8);
    /// the drawing (apart::drawing) in the pair that draws: the document's bytes and the message there, the reply in
    /// this pair's heap as out writes one - the answer, or where it failed, what failed in UTF-8
    fn draw_apart(data: *const u8, data_len: usize, msg: *const u8, msg_len: usize) -> *mut u8;
    /// what a panic says, in UTF-8, as the pair ends: the message a failed page is written with
    fn failed(msg: *const u8, len: usize);
}

/// The file being read: the name it is said by, what the document's head says of it, whether pdfium repaired it,
/// and the reading of its pages (None for a file without pages).
struct Open {
    name: String,
    head: Head,
    repaired: bool,
    reader: Option<Reader>,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

/// [u32 length][bytes] at p, taken back as the boxed slice out made of it.
fn taken(p: *mut u8) -> Vec<u8> {
    let len = u32::from_le_bytes(unsafe { *(p as *const [u8; 4]) }) as usize & 0x7fff_ffff;
    let all = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, 4 + len)) };
    all.to_vec()
}

/// bytes as a reply, [u32 length, the high bit where failed][bytes], in the heap.
fn out(bytes: &[u8], failed: bool) -> *mut u8 {
    let mut v = Vec::with_capacity(4 + bytes.len());
    v.extend_from_slice(&((bytes.len() as u32) | if failed { 1 << 31 } else { 0 }).to_le_bytes());
    v.extend_from_slice(bytes);
    Box::into_raw(v.into_boxed_slice()) as *mut u8
}

/// len bytes at p, as a Vec.
fn bytes_at(p: *const u8, len: usize) -> Vec<u8> {
    if len == 0 {
        return vec![];
    }
    unsafe { std::slice::from_raw_parts(p, len) }.to_vec()
}

/// A panic's message reaches the JavaScript (failed) before the pair ends: natively the message a failed reading is
/// said with (print::what_failed).
fn hooked() {
    static SET: std::sync::Once = std::sync::Once::new();
    SET.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            let said = info.payload_as_str().unwrap_or("a panic");
            unsafe { failed(said.as_ptr(), said.len()) };
        }));
    });
}

/// A reply, freed.
#[unsafe(no_mangle)]
pub extern "C" fn digpdf_free(p: *mut u8) {
    drop(taken(p));
}

/// The PDF of len bytes at pdf opened (file::opened_from), said by the name of name_len bytes at name: the reply is
/// the number of its pages (u32), or where it cannot be read, why (Unreadable).
#[unsafe(no_mangle)]
pub extern "C" fn digpdf_open(pdf: *const u8, len: usize, name: *const u8, name_len: usize) -> *mut u8 {
    hooked();
    let name = String::from_utf8_lossy(&bytes_at(name, name_len)).into_owned();
    let data = bytes_at(pdf, len);
    let o = match crate::file::opened_from(Path::new(&name), data) {
        Ok(o) => o,
        Err(e) => return out(e.0.as_bytes(), true),
    };
    let head = Head::of(o.doc.as_ref(), &o.data);
    let repaired = o.repaired;
    let reader = o.doc.is_some().then(|| Reader::new(Path::new(&name), o));
    let pages = reader.as_ref().map(|r| r.pages()).unwrap_or(0);
    OPEN.with(|x| *x.borrow_mut() = Some(Open { name, head, repaired, reader }));
    out(&(pages as u32).to_le_bytes(), false)
}

/// A page of the open file as Reader gives it, written as the processes that read pages hand it back (spread).
fn page_reply(f: impl FnOnce(&Reader) -> (Option<String>, Vec<Written>)) -> *mut u8 {
    OPEN.with(|x| {
        let x = x.borrow();
        let reader = x.as_ref().and_then(|o| o.reader.as_ref()).expect("an open file with pages");
        let mut b = vec![];
        f(reader).put(&mut b);
        out(&b, false)
    })
}

/// Page pno (from 0) of the open file read (Reader::read).
#[unsafe(no_mangle)]
pub extern "C" fn digpdf_page(pno: usize) -> *mut u8 {
    page_reply(|r| r.read(pno))
}

/// Page pno of the open file written as a page whose reading failed, with what failed (msg_len bytes at msg), as
/// one region; an empty one where bare (Reader::unread).
#[unsafe(no_mangle)]
pub extern "C" fn digpdf_unread(pno: usize, msg: *const u8, msg_len: usize, bare: u32) -> *mut u8 {
    let failed = String::from_utf8_lossy(&bytes_at(msg, msg_len)).into_owned();
    page_reply(|r| r.unread(pno, &failed, bare != 0))
}

/// The open file's pages, as digpdf_page and digpdf_unread handed them back, one after the other in len bytes at
/// pages, written as one HTML document (document). The reply is what stderr says natively - that the file is damaged,
/// and each page that could not be read - as [u32 length][the notes, a zero byte between two], then the document.
#[unsafe(no_mangle)]
pub extern "C" fn digpdf_document(pages: *const u8, len: usize) -> *mut u8 {
    let all = bytes_at(pages, len);
    OPEN.with(|x| {
        let x = x.borrow();
        let o = x.as_ref().expect("an open file");
        let mut said = vec![];
        if o.repaired {
            said.push(format!("{} is damaged, and is read as pdfium repairs it", o.name));
        }
        let n = o.reader.as_ref().map(|r| r.pages()).unwrap_or(0);
        let mut rest = &all[..];
        let mut read = vec![];
        for pno in 0..n {
            let (s, sections) = <(Option<String>, Vec<Written>)>::get(&mut rest);
            said.extend(s);
            read.push(Page { number: pno + 1, sections });
        }
        let notes = said.join("\0");
        let mut b = (notes.len() as u32).to_le_bytes().to_vec();
        b.extend_from_slice(notes.as_bytes());
        b.extend_from_slice(document(&o.head, &read, &crate::heads::marks(&read, &o.head.outline)).as_bytes());
        out(&b, false)
    })
}

/// Page n (from 1) of the PDF of len bytes at pdf, said by the name at name, or the piece of it in the box at bx
/// (data-bbox's text; none where bx_len is 0), as PNG bytes (image_in); where it cannot be drawn, why.
#[unsafe(no_mangle)]
pub extern "C" fn digpdf_image(pdf: *const u8, len: usize, name: *const u8, name_len: usize, n: i64, bx: *const u8, bx_len: usize) -> *mut u8 {
    hooked();
    let name = String::from_utf8_lossy(&bytes_at(name, name_len)).into_owned();
    let bx = (bx_len > 0).then(|| String::from_utf8_lossy(&bytes_at(bx, bx_len)).into_owned());
    let data = bytes_at(pdf, len);
    match image_in(Path::new(&name), n, bx.as_deref(), || crate::file::opened_from(Path::new(&name), data)) {
        Ok(png) => out(&png, false),
        Err(e) => out(e.as_bytes(), true),
    }
}

/// The image of the file of len bytes at pdf whose SHA-256 is sha (sha_len bytes, as data-sha256 gives it), as a file
/// of its own (image_file_in), name the file's name as digpdf says it.
#[unsafe(no_mangle)]
pub extern "C" fn digpdf_image_file(pdf: *const u8, len: usize, name: *const u8, name_len: usize, sha: *const u8, sha_len: usize) -> *mut u8 {
    hooked();
    let name = String::from_utf8_lossy(&bytes_at(name, name_len)).into_owned();
    let sha = String::from_utf8_lossy(&bytes_at(sha, sha_len)).into_owned();
    let data = bytes_at(pdf, len);
    match crate::print::image_file_in(Path::new(&name), &sha, data) {
        Ok(bytes) => out(&bytes, false),
        Err(e) => out(e.as_bytes(), true),
    }
}

/// The drawing apart::drawn asks for, made in the pair that draws (draw_apart): its reply as the process that draws
/// sends it, the answer after a 1, or what failed after a 0.
pub fn draw(data: &[u8], msg: &[u8]) -> Vec<u8> {
    let p = unsafe { draw_apart(data.as_ptr(), data.len(), msg.as_ptr(), msg.len()) };
    let failed = u32::from_le_bytes(unsafe { *(p as *const [u8; 4]) }) & (1 << 31) != 0;
    let got = taken(p)[4..].to_vec();
    if !failed {
        return got;
    }
    let mut reply = vec![0u8];
    String::from_utf8_lossy(&got).into_owned().put(&mut reply);
    reply
}

/// In the pair that draws: one drawing (apart::drawing) for the message of msg_len bytes at msg, on the document of
/// data_len bytes at data, its reply a 1 and the answer. A failure ends the pair, what it said gone to failed.
#[unsafe(no_mangle)]
pub extern "C" fn digpdf_draw(data: *const u8, data_len: usize, msg: *const u8, msg_len: usize) -> *mut u8 {
    hooked();
    let data = Rc::new(bytes_at(data, data_len));
    let mut reply = vec![1u8];
    reply.extend_from_slice(&crate::apart::drawing(&data, &bytes_at(msg, msg_len)));
    out(&reply, false)
}

/// getrandom's custom backend, for lopdf's random bytes: crypto.getRandomValues, through the JavaScript.
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(dest: *mut u8, len: usize) -> Result<(), getrandom::Error> {
    unsafe { random_fill(dest, len) };
    Ok(())
}

/// Every allocation in pdfium's heap. pdfium's malloc aligns to 8; a larger alignment takes more, and the word
/// before the pointer handed out keeps how far it lies from the block's start.
struct PdfiumHeap;

unsafe impl std::alloc::GlobalAlloc for PdfiumHeap {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let align = layout.align().max(8);
        let raw = unsafe { pdfium_malloc(layout.size() + align) };
        if raw.is_null() {
            return raw;
        }
        let at = (raw as usize + 4 + align - 1) & !(align - 1);
        unsafe { *((at - 4) as *mut u32) = (at - raw as usize) as u32 };
        at as *mut u8
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: std::alloc::Layout) {
        let back = unsafe { *((ptr as usize - 4) as *const u32) } as usize;
        unsafe { pdfium_free((ptr as usize - back) as *mut u8) };
    }
}

#[global_allocator]
static HEAP: PdfiumHeap = PdfiumHeap;
