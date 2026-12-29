//! What the file says of its own structure - its tags - where it declares itself tagged: pdfium reads the structure
//! tree only of a file whose catalog says so (/MarkInfo /Marked true). A tag is the writer's word, not the page's: a
//! witness the reading may hear beside what the page shows, never in its place.
use crate::maps::HashMap;
use crate::pdfium::Page;
use crate::pdfium_sys as R;

/// The types of a heading in a structure tree, each at the index of its level: H has none, and is 0.
const HEADINGS: [&str; 7] = ["H", "H1", "H2", "H3", "H4", "H5", "H6"];
/// How deep a structure tree is followed: a tree that leads back into itself ends there.
const DEPTH: usize = 64;

/// A structure element's type as the file's role map gives it (»H1«, »P«, »TD«), empty where it has none.
fn type_of(e: R::FPDF_STRUCTELEMENT) -> String {
    let bytes = unsafe { R::FPDF_StructElement_GetType(e, std::ptr::null_mut(), 0) } as usize;
    if bytes < 2 {
        return String::new();
    }
    let mut buf = vec![0u16; bytes / 2 + 1];
    unsafe { R::FPDF_StructElement_GetType(e, buf.as_mut_ptr() as *mut std::ffi::c_void, (2 * buf.len()) as std::ffi::c_ulong) };
    String::from_utf16_lossy(&buf).trim_end_matches('\0').to_string()
}

/// The page's marked content that stands under a heading of the file's structure tree, by its ids (MCID): the
/// content of each element of a heading's type and of the elements under it (a »Span«, a »Link« in a heading), as
/// far as it lies on this page, each with the level of the heading (HEADINGS). Empty where the file has no tree, does
/// not declare itself tagged, or tags no heading on the page.
pub fn heading_content(page: &Page) -> HashMap<i32, u8> {
    let mut out: HashMap<i32, u8> = HashMap::default();
    let tree = unsafe { R::FPDF_StructTree_GetForPage(page.raw) };
    if tree.is_null() {
        return out;
    }
    fn walk(e: R::FPDF_STRUCTELEMENT, heading: Option<u8>, depth: usize, out: &mut HashMap<i32, u8>) {
        let kind = type_of(e);
        let heading = HEADINGS.iter().position(|h| *h == kind).map(|n| n as u8).or(heading);
        for k in 0..unsafe { R::FPDF_StructElement_CountChildren(e) }.max(0) {
            if let Some(level) = heading {
                let id = unsafe { R::FPDF_StructElement_GetChildMarkedContentID(e, k) };
                if id >= 0 {
                    out.insert(id, level);
                }
            }
            let child = unsafe { R::FPDF_StructElement_GetChildAtIndex(e, k) };
            if !child.is_null() && depth < DEPTH {
                walk(child, heading, depth + 1, out);
            }
        }
    }
    for k in 0..unsafe { R::FPDF_StructTree_CountChildren(tree) }.max(0) {
        let child = unsafe { R::FPDF_StructTree_GetChildAtIndex(tree, k) };
        if !child.is_null() {
            walk(child, None, 0, &mut out);
        }
    }
    unsafe { R::FPDF_StructTree_Close(tree) };
    out
}
