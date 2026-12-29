//! digpdf: a PDF read and written as HTML for an agent to read. The reading is one flow (read), in modules that follow
//! its parts; a function's documentation says what it reads and why. A change is checked page by page against the
//! output of a set of test documents. Where a thing can be done in more ways than one without a word - rounding, sums,
//! sorting, what counts as a space - py has the reader's way, the same on every system (see py).

pub mod apart;
pub mod bands;
pub mod blocks;
pub mod boundaries;
pub mod charts;
pub mod drawing;
pub mod dump;
pub mod euckr;
pub mod figures;
pub mod file;
pub mod frame;
pub mod fonts;
pub mod formulas;
pub mod geometry;
pub mod garbled;
pub mod glyphs;
pub mod grids;
pub mod heads;
pub mod hidden;
pub mod images;
pub mod layout;
pub mod levels;
pub mod links;
pub mod maps;
pub mod outline;
pub mod page;
pub mod paint;
pub mod parts;
pub mod pdfium;
pub mod pdfium_sys;
pub mod pixels;
pub mod print;
pub mod py;
pub mod read;
pub mod records;
pub mod regions;
pub mod render;
pub mod repeats;
pub mod scripts;
pub mod shapes;
pub mod stream;
pub mod symbols;
pub mod tables;
pub mod tags;
pub mod turned;
pub mod unicode;
pub mod unidata;
#[cfg(target_arch = "wasm32")]
pub mod web;
pub mod words;
pub mod write;
pub mod writer;
