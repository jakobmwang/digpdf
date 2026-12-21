//! Bands and columns: the blocks split into bands from the top (height_of, bands_of) and into columns from
//! the left (columns_of), and what their places in stream say (counted, in_stream, turned_in_stream, inverted,
//! out_of_place).
use crate::blocks::{Block, Blk};
use crate::boundaries::is_bullet;
pub use crate::charts::turned;
use crate::geometry::{overlaps, SLICE_REACH};
use crate::layout::Box_;
use crate::py;
use crate::records::{yes, Rec};

/// The height a block stands in (bands_of): from its lowest baseline up to its highest baseline plus a slice
/// (SLICE_REACH line heights); a figure over its drawing, turned text over its glyphs, and a block the page gives a
/// height of its own (Block.reach) over that. A chart drawn in bars (charts_of) stands over its text, each block of
/// it as text stands, and over its bars and axis (Block.plot).
pub fn height_of(b: &Block) -> (f64, f64) {
    if b.chart {
        let mut hs: Vec<(f64, f64)> = b.blocks.as_ref().unwrap().iter()
            .filter(|c| !c.r().boxes.is_empty() || c.r().frame.is_some()).map(|c| height_of(&c.r())).collect();
        let plot = b.plot.unwrap();
        hs.push((plot.1, plot.3));
        return (py::min_of(hs.iter().map(|h| h.0)), py::max_of(hs.iter().map(|h| h.1)));
    }
    if b.frame.is_some() {
        return (b.bottom(), b.top());
    }
    if let Some(reach) = b.reach {
        return reach;
    }
    if turned(b) {
        return (b.bottom(), b.top());
    }
    (py::min_of(b.boxes.iter().map(|x| x.r().baseline())),
     py::max_of(b.boxes.iter().map(|x| { let x = x.r(); x.baseline() + SLICE_REACH * x.lh() })))
}

/// The blocks split into bands from top to bottom: blocks that overlap in height, chain by chain. A block reaches from
/// its lowest baseline up to its highest baseline plus a slice (SLICE_REACH line heights) - the same measure as for the
/// same line. Not the height of the loose boxes: the hyphen in »-  Museumsgenstande:« has a line height of 16.2 against
/// the text's 14.3, and its box reached 1.2 pt up into the row above, so three rows became one band. A figure reaches
/// over its drawing.
///
/// A block of turned text (turned_blocks) has no lines at the page's heights: it reaches over its glyphs, which stand
/// on end, and chains nothing. It stands in the highest band it reaches into, as a cell over several rows stands in the
/// first of them - the name of a group of rows standing up beside them, »Screening der potenziellen Auswirkungen und
/// Abhängigkeiten von Aktivitäten (ENCORE)« beside the rows of potential impacts and dependencies, which it chained
/// into one band read column by column - and where it reaches into no band, it stands in a band of its own, with the
/// turned blocks beside it: the heads of a table's columns set on their side. Turned text on a fill of its own reaches
/// over its fill (Block.reach, read_page).
///
/// A chart drawn in bars (charts_of) is one block, and it chains as one: the panel of bars under »+8 GW EN 2025« holds
/// the table beside it in one band, its head and its rows, read column by column - as a block that stood in the highest
/// band it reaches into, it stood in the band of the table's head, and the head's cells stood apart from the rows.
pub fn bands_of(blocks: &[Blk]) -> Vec<Vec<Blk>> {
    let apart = |b: &Blk| turned(&b.r());
    let mut out: Vec<(Vec<Blk>, f64, f64)> = vec![];
    let flat: Vec<(Blk, (f64, f64))> = blocks.iter().filter(|b| !apart(b)).map(|b| (b.clone(), height_of(&b.r()))).collect();
    for (b, (lo, hi)) in py::sorted_by_key(flat, |(_, h)| -h.1) {
        if let Some(last) = out.last_mut().filter(|g| hi > g.1) {
            last.0.push(b);
            last.1 = py::min(last.1, lo);
        } else {
            out.push((vec![b], lo, hi));
        }
    }
    // the bands of turned blocks that reach into no other band
    let mut own: Vec<(Vec<Blk>, f64, f64)> = vec![];
    let up: Vec<(Blk, (f64, f64))> = blocks.iter().filter(|b| apart(b)).map(|b| (b.clone(), height_of(&b.r()))).collect();
    for (b, (lo, hi)) in py::sorted_by_key(up, |(_, h)| -h.1) {
        if let Some(band) = out.iter_mut().find(|g| overlaps(lo, hi, g.1, g.2)) {
            band.0.push(b);
            continue;
        }
        if let Some(last) = own.last_mut().filter(|g| hi > g.1) {
            last.0.push(b);
            last.1 = py::min(last.1, lo);
        } else {
            own.push((vec![b], lo, hi));
        }
    }
    out.extend(own);
    py::sorted_by_key(out, |g| -g.2).into_iter().map(|g| g.0).collect()
}

/// The blocks split into columns from the left: blocks whose widths overlap, chain by chain. As layout columns
/// (layout), a column that is only bullets is not a column of its own: the bullets belong to the text to their right
/// (where the two bullets stand to the left of everything else on the page and were read first). As a row's columns,
/// they are a cell each.
pub fn columns_of(blocks: &[Blk], layout: bool) -> Vec<Vec<Blk>> {
    let mut out: Vec<(Vec<Blk>, f64)> = vec![];
    for b in py::sorted_by_key(blocks.iter().cloned(), |b| b.r().x()) {
        let (x, r) = (b.r().x(), b.r().r());
        if let Some(last) = out.last_mut().filter(|g| x < g.1) {
            last.0.push(b);
            last.1 = py::max(last.1, r);
        } else {
            out.push((vec![b], r));
        }
    }
    let mut k_: Vec<Vec<Blk>> = out.into_iter().map(|g| g.0).collect();
    let all_bullets = |k: &[Blk]| k.iter().all(|b| {
        let b = b.r();
        !b.boxes.is_empty() && b.boxes.iter().all(|x| x.r().words.iter().all(|w| {
            let w = w.r();
            is_bullet(&w) || yes(w.raw.as_ref().unwrap().r().drawn)
        }))
    });
    let mut i = 0;
    while layout && i + 1 < k_.len() {
        if all_bullets(&k_[i]) {
            let next = k_.remove(i + 1);
            k_[i].extend(next);
        } else {
            i += 1;
        }
    }
    k_
}

/// The block's place in stream says where it is read: not a figure's, whose labels' place in stream is incidental, and
/// not turned text's, which a file writes apart from the text it stands by - the names of the groups of rows standing
/// up beside a table come after all the rest of the page, and »Biodiversitäts-sensible Gebiete«, by the last row of the
/// group it names, tipped the page's rows into its columns. A chart drawn in bars (charts_of) is text set as the page's
/// text is, and stream writes it where it is read.
pub fn counted(b: &Block) -> bool {
    (b.frame.is_none() || b.chart) && !b.boxes.is_empty() && !turned(b)
}

/// The blocks whose places in stream count for the block b (counted), each with its weight: a chart drawn in bars
/// (charts_of) is all its blocks - the blocks of the three charts down the panel beside two layout columns of text,
/// which stream writes after them, are the panel's evidence, and as three blocks the three columns were read in bands.
pub fn in_stream(b: &Blk) -> Vec<Blk> {
    let r = b.r();
    if r.chart {
        r.blocks.as_ref().unwrap().iter().filter(|c| counted(&c.r())).cloned().collect()
    } else if counted(&r) {
        vec![b.clone()]
    } else {
        vec![]
    }
}

/// A block's or a box's place in stream: the soi of a counted block (in_stream), which has boxes.
pub fn soi_of(b: &Blk) -> usize {
    b.r().soi().unwrap()
}

/// What turned_in_stream asks of a block or a box: whether it is turned text, and its place in stream.
pub trait Stands {
    fn is_turned(&self) -> bool;
    fn stands_soi(&self) -> usize;
}

impl Stands for Box_ {
    fn is_turned(&self) -> bool {
        self.turned != 0.0
    }
    fn stands_soi(&self) -> usize {
        self.soi()
    }
}

impl Stands for Block {
    fn is_turned(&self) -> bool {
        turned(self)
    }
    fn stands_soi(&self) -> usize {
        self.soi().unwrap()
    }
}

/// The blocks or boxes in their order from the top, where turned text keeps the places it holds and stands in them in
/// stream order: it has no line at the page's heights to be read by. The names slanted over the columns of a matrix
/// start on one line and end at heights of their lengths, and in a cell of four of them, »Lise Croteau« stood before
/// »Patrick Pouyanné«.
pub fn turned_in_stream<T: Stands>(mut items: Vec<Rec<T>>) -> Vec<Rec<T>> {
    let places: Vec<usize> = (0..items.len()).filter(|&i| items[i].r().is_turned()).collect();
    let sorted = py::sorted_by_key(places.iter().map(|&i| items[i].clone()), |x| x.r().stands_soi());
    for (i, x) in places.into_iter().zip(sorted) {
        items[i] = x;
    }
    items
}

/// The blocks of the groups whose places in stream count (in_stream), each as (soi, group), sorted.
fn stream_groups(groups: &[Vec<Blk>]) -> Vec<(usize, usize)> {
    let mut group: Vec<(usize, usize)> = groups.iter().enumerate()
        .flat_map(|(i, g)| g.iter().flat_map(move |b| in_stream(b).into_iter().map(move |c| (soi_of(&c), i)))).collect();
    group.sort();
    group
}

/// How many times stream jumps back to an earlier group: the blocks in stream order, and each time the next one stands
/// in a group before the previous one's. Column by column, stream on a page of two panels jumps back once (both
/// headings, then the left panel's items, then the right panel's), row by row many times. Only the blocks whose place
/// in stream counts (counted).
pub fn inverted(groups: &[Vec<Blk>]) -> usize {
    let group = stream_groups(groups);
    group.windows(2).filter(|p| p[1].1 < p[0].1).count()
}

/// How many blocks stream writes out of place against the groups: the blocks that must be taken out before stream reads
/// the groups one after the other - all the blocks, less the most that stream writes in the groups' order (the longest
/// run, not necessarily consecutive, whose groups never go back). A footer that stream writes last, under the left
/// layout column, is one block out of place against the layout columns; a table's header row that stream writes after
/// the body is the header's blocks out of place against the rows, while against its columns stream goes back in every
/// row. Only the blocks whose place in stream counts (counted).
pub fn out_of_place(groups: &[Vec<Blk>]) -> usize {
    let group: Vec<usize> = stream_groups(groups).into_iter().map(|(_, i)| i).collect();
    // ends[k]: the smallest last group of a run of k + 1 that never goes back
    let mut ends: Vec<usize> = vec![];
    for g in &group {
        let k = ends.partition_point(|e| e <= g);
        if k == ends.len() {
            ends.push(*g);
        } else {
            ends[k] = *g;
        }
    }
    group.len() - ends.len()
}
