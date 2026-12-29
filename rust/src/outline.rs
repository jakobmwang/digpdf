//! The PDF's outline: the tree of titles a viewer shows beside the pages, each with the page it opens.
use crate::maps::HashSet;
use crate::pdfium::{bytes_of, Document};
use crate::pdfium_sys as R;
use std::ffi::c_ulong;

/// An entry of the outline: its page (from 0), its depth in the tree (from 1) and its title.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub page: usize,
    pub depth: usize,
    pub title: String,
}

/// The outline's entries that open a page of the document, in the order of the tree. An entry that is reached twice,
/// in a damaged tree that leads back into itself, is read once.
pub fn entries(doc: &Document) -> Vec<Entry> {
    let mut out = vec![];
    let mut seen: HashSet<usize> = HashSet::default();
    // the entries still to read, the next one last
    let mut rest = vec![(unsafe { R::FPDFBookmark_GetFirstChild(doc.raw, std::ptr::null_mut()) }, 1)];
    while let Some((e, depth)) = rest.pop() {
        if e.is_null() || !seen.insert(e as usize) {
            continue;
        }
        let page = unsafe {
            let mut dest = R::FPDFBookmark_GetDest(doc.raw, e);
            let action = R::FPDFBookmark_GetAction(e);
            if dest.is_null() && !action.is_null() && R::FPDFAction_GetType(action) as i32 == R::PDFACTION_GOTO {
                dest = R::FPDFAction_GetDest(doc.raw, action);
            }
            if dest.is_null() { -1 } else { R::FPDFDest_GetDestPageIndex(doc.raw, dest) }
        };
        if 0 <= page && (page as usize) < doc.len() {
            let title = crate::pdfium::utf16le(&bytes_of(|buf, n| unsafe { R::FPDFBookmark_GetTitle(e, buf, n as c_ulong) as usize }));
            out.push(Entry { page: page as usize, depth, title });
        }
        rest.push((unsafe { R::FPDFBookmark_GetNextSibling(doc.raw, e) }, depth));
        rest.push((unsafe { R::FPDFBookmark_GetFirstChild(doc.raw, e) }, depth + 1));
    }
    out
}
