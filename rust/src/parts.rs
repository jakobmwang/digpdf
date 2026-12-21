//! The parts of a page's reading order: a row of blocks side by side (Row), rows whose gutters recur (Table,
//! merge), a slot a cell covers (Covered: LEFT, UP), and what regions_of gives - a block, a row or a table (Part).
//! And short ways to ask a block or a box for its edges (Edges, BoxEdges).
use crate::blocks::{Block, Blk};
use crate::geometry::overlaps;
use crate::layout::{Box_, Bx};
use crate::py;
use crate::records::{next_id, Id, Rec};

/// A block's edges (x, r, top, bottom, soi), asked of the record.
pub trait Edges {
    fn x(&self) -> f64;
    /// Block.r: its right edge
    fn rt(&self) -> f64;
    fn top(&self) -> f64;
    fn bottom(&self) -> f64;
    fn soi(&self) -> Option<usize>;
    fn has_boxes(&self) -> bool;
}

impl Edges for Blk {
    fn x(&self) -> f64 {
        self.r().x()
    }
    fn rt(&self) -> f64 {
        self.r().r()
    }
    fn top(&self) -> f64 {
        self.r().top()
    }
    fn bottom(&self) -> f64 {
        self.r().bottom()
    }
    fn soi(&self) -> Option<usize> {
        self.r().soi()
    }
    fn has_boxes(&self) -> bool {
        !self.r().boxes.is_empty()
    }
}

/// A box's edges (x, r, baseline, lh, top, soi, line.id), asked of the record.
pub trait BoxEdges {
    fn x(&self) -> f64;
    fn rt(&self) -> f64;
    fn baseline(&self) -> f64;
    fn lh(&self) -> f64;
    fn top(&self) -> f64;
    fn soi(&self) -> usize;
    fn line_id(&self) -> u64;
}

impl BoxEdges for Bx {
    fn x(&self) -> f64 {
        self.r().x()
    }
    fn rt(&self) -> f64 {
        self.r().r()
    }
    fn baseline(&self) -> f64 {
        self.r().baseline()
    }
    fn lh(&self) -> f64 {
        self.r().lh()
    }
    fn top(&self) -> f64 {
        self.r().top()
    }
    fn soi(&self) -> usize {
        self.r().soi()
    }
    fn line_id(&self) -> u64 {
        self.r().line().id()
    }
}

/// Blocks side by side at the same height, left to right.
#[derive(Clone, Debug)]
pub struct Row {
    pub cells: Vec<Blk>,
    /// the record's own (identical)
    pub id: u64,
}

impl Id for Row {
    fn id(&self) -> u64 {
        self.id
    }
}

pub type Rw = Rec<Row>;

impl Row {
    /// A row of these cells, with its own id.
    pub fn new(cells: Vec<Blk>) -> Rw {
        Rec::new(Row { cells, id: next_id() })
    }
    pub fn gutters(&self) -> Vec<(f64, f64)> {
        self.cells.windows(2).map(|p| (p[0].rt(), p[1].x())).collect()
    }
}

/// A slot of a table that a cell over several columns or rows covers: LEFT is covered by the cell to its left, UP by
/// the cell above it. It holds no text of its own: the cell that covers it says so, with its colspan and rowspan
/// (table_of). Its mark is how it stands where rows are compared cell for cell (head_again): no letter or digit, so it
/// says nothing. In a grid's slots: a cell (Cell), nothing (Empty, None), or covered.
#[derive(Clone, Debug)]
pub enum Slot {
    Cell(Blk),
    Empty,
    Left,
    Up,
}

impl Slot {
    /// `bool(slot)`: a cell; not None, nor a covered slot.
    pub fn is_cell(&self) -> bool {
        matches!(self, Slot::Cell(_))
    }
    /// `slot is None`
    pub fn is_none(&self) -> bool {
        matches!(self, Slot::Empty)
    }
    pub fn cell(&self) -> Option<&Blk> {
        if let Slot::Cell(b) = self { Some(b) } else { None }
    }
}

/// Rows above one another whose gutters recur. A gutter is the intersection of the gaps that have confirmed it.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub rows: Vec<Rw>,
    pub gutters: Vec<(f64, f64)>,
    /// the rows are the passes of one band (passes): they go on in the table they stand in
    pub passes: bool,
    /// in a grid (grid_cells): per row, per column the cell that begins there, or None
    pub slots: Option<Vec<Vec<Slot>>>,
    /// in a grid (grid_cells): the x of its column lines, from the left
    pub columns: Option<Vec<f64>>,
    /// in a grid (grid_cells): the columns its slots keep, by their left line in columns
    pub used: Option<Vec<usize>>,
    /// the table is a part of one that an image stands across (read::split_at_images): its rows go on from the rows
    /// over the image, or on in the rows under it
    pub cut: bool,
}

pub type Tb = Rec<Table>;

impl Table {
    /// A table of its first row, with that row's gutters.
    pub fn of(r: Rw, passes: bool) -> Tb {
        let gutters = r.r().gutters();
        Rec::new(Table { rows: vec![r], gutters, passes, ..Default::default() })
    }
    pub fn add(&mut self, r: Rw) {
        let g = r.r().gutters();
        self.rows.push(r);
        self.gutters = merge(&self.gutters, &g);
    }
}

/// What regions_of gives: a block, a row or a table.
#[derive(Clone, Debug)]
pub enum Part {
    Block(Blk),
    Row(Rw),
    Table(Tb),
}

impl Part {
    pub fn is_row(&self) -> bool {
        matches!(self, Part::Row(_))
    }
    pub fn table(&self) -> Option<&Tb> {
        if let Part::Table(t) = self { Some(t) } else { None }
    }
    pub fn block(&self) -> Option<&Blk> {
        if let Part::Block(b) = self { Some(b) } else { None }
    }
    pub fn row(&self) -> Option<&Rw> {
        if let Part::Row(r) = self { Some(r) } else { None }
    }
}

/// New gutters added: one that hits one of the old ones narrows it to the intersection; one that hits none is
/// added; one that hits several is an empty cell and changes nothing.
pub fn merge(gutters: &[(f64, f64)], new_ones: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = gutters.to_vec();
    for &(lo, hi) in new_ones {
        let hit: Vec<usize> = (0..out.len()).filter(|&i| overlaps(lo, hi, out[i].0, out[i].1)).collect();
        if hit.is_empty() {
            out.push((lo, hi));
        } else if hit.len() == 1 {
            let (a, b) = out[hit[0]];
            out[hit[0]] = (py::max(a, lo), py::min(b, hi));
        }
    }
    out
}

/// A block of these boxes (Block(boxes=...)).
pub fn block_of(boxes: Vec<Bx>) -> Blk {
    Rec::new(Block::new(boxes))
}

/// A copy of the block with these boxes, every other field as it is, and an id of its own (dataclasses.replace).
pub fn replaced(b: &Blk, boxes: Vec<Bx>) -> Blk {
    let old = b.r().clone();
    Rec::new(Block { boxes, id: next_id(), ..old })
}

/// The box's style as it is compared: its size and the set of (bold, italic) its words have, as
/// bits (bold, italic) -> 1 << (2 * bold + italic).
pub fn style_key(x: &Box_) -> (Option<i64>, u8) {
    let (size, looks) = x.style();
    (size, looks.iter().fold(0u8, |m, (b, i)| m | 1 << (2 * (*b as u8) + *i as u8)))
}
