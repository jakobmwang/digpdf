//! The reader's records: what it reads and marks, shared and changed where they are changed -
//! a Rec is a reference to one (Rc<RefCell<T>>), read with .r() and changed with .w(). Each has its own id from one
//! counter (IDS), and a record is the same as another only by its id (identical).
//! A field that is not set is None (Option).
use crate::hidden::Ways;
use std::cell::{Cell, Ref, RefCell, RefMut};
use crate::maps::IndexMap;
use std::rc::Rc;

thread_local! {
    static IDS: Cell<u64> = const { Cell::new(0) };
}

/// The next id of the one counter all records take theirs from (IDS).
pub fn next_id() -> u64 {
    IDS.with(|c| {
        let v = c.get();
        c.set(v + 1);
        v
    })
}

/// A record: shared by reference, changed in place.
pub struct Rec<T>(Rc<RefCell<T>>);

impl<T> Rec<T> {
    pub fn new(v: T) -> Rec<T> {
        Rec(Rc::new(RefCell::new(v)))
    }
    pub fn r(&self) -> Ref<'_, T> {
        self.0.borrow()
    }
    pub fn w(&self) -> RefMut<'_, T> {
        self.0.borrow_mut()
    }
}

/// A record held without holding it: a box's line, which holds its boxes. Got back as the record while the record
/// is held elsewhere.
pub struct WeakRec<T>(std::rc::Weak<RefCell<T>>);

impl<T> Rec<T> {
    pub fn downgrade(&self) -> WeakRec<T> {
        WeakRec(Rc::downgrade(&self.0))
    }
}

impl<T> WeakRec<T> {
    pub fn get(&self) -> Rec<T> {
        Rec(self.0.upgrade().expect("a record no longer held"))
    }
}

impl<T> Clone for WeakRec<T> {
    fn clone(&self) -> Self {
        WeakRec(self.0.clone())
    }
}

impl<T> std::fmt::Debug for WeakRec<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WeakRec")
    }
}

impl<T> Clone for Rec<T> {
    fn clone(&self) -> Self {
        Rec(self.0.clone())
    }
}

/// A record with an id.
pub trait Id {
    fn id(&self) -> u64;
}

impl<T: Id> Rec<T> {
    pub fn id(&self) -> u64 {
        self.r().id()
    }
}

/// a and b are one and the same record, told by its id - or both are None. Where a record lives says nothing: two
/// boxes with the same words are two boxes, and a copy (replace) is a record of its own. A record is equal only to
/// itself (eq=False): records are not compared field by field.
pub fn identical<T: Id>(a: Option<&Rec<T>>, b: Option<&Rec<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.id() == b.id(),
        _ => false,
    }
}

/// The record x is one of the records xs (identical).
pub fn one_of<T: Id>(x: &Rec<T>, xs: &[Rec<T>]) -> bool {
    let id = x.id();
    xs.iter().any(|y| y.id() == id)
}

/// The place of the record x in the list xs, told by its id (identical) - as list.index, an error (a panic) if it
/// is not in it.
pub fn place_in<T: Id>(xs: &[Rec<T>], x: &Rec<T>) -> usize {
    let id = x.id();
    xs.iter().position(|y| y.id() == id).expect("the record is not in the list")
}

/// A glyph as words_in_stream reads it from pdfium's text page, and as the readers after it mark it. A field that is
/// not set is None. A line break pdfium gives has its character only; a glyph that stands for an ink box being
/// measured has its loose box only. A glyph is equal only to itself (eq=False): to the glyph with its id.
#[derive(Clone, Debug, Default)]
pub struct Glyph {
    /// the character it is read as
    pub c: Option<String>,
    /// pdfium's character code for it
    pub code: Option<i64>,
    /// pdfium generated it: a space or a line break that is no glyph of the file
    pub r#gen: Option<bool>,
    /// pdfium's mark for a hyphenation, read as »-«
    pub bind: Option<bool>,
    /// its index in pdfium's text page
    pub i: Option<i64>,
    /// the reasons it cannot be seen (hidden_glyphs); None where it can
    pub hidden: Option<Ways>,
    /// it is presumed to be an OCR layer's, the text of the image it lies on (hidden_glyphs); None where not
    pub ocr: Option<bool>,
    /// its box: left, bottom, right, top; not set for a line break
    pub l: Option<f64>,
    pub b: Option<f64>,
    pub r: Option<f64>,
    pub t: Option<f64>,
    /// the point it is set at
    pub ox: Option<f64>,
    pub oy: Option<f64>,
    /// its angle, in degrees, against the reading direction
    pub a: Option<f64>,
    /// it draws ink (is_drawn)
    pub drawn: Option<bool>,
    /// the text object it is drawn by
    pub obj: Option<usize>,
    /// its font
    pub face: Option<usize>,
    /// pdfium has no character for its code
    pub unmapped: Option<bool>,
    /// the character the glyph is where that is not c: its name's (named_char), a letter and its mark as one
    /// (marks_on_letters)
    pub shown: Option<String>,
    /// its loose box: the font's advance, ascent and descent
    pub lk: Option<(f64, f64, f64, f64)>,
    /// the size it is drawn in
    pub size: Option<f64>,
    /// its size along the baseline
    pub along: Option<f64>,
    /// the link it lies in
    pub uri: Option<String>,
    pub colour: Option<(u32, u32, u32)>,
    pub family: Option<String>,
    /// how it is drawn: BOLD, ITALIC (looks)
    pub look: i64,
    pub font: Option<String>,
    pub weight: Option<i64>,
    pub italic: Option<bool>,
    /// its loose box's left and right, and its height (its em)
    pub ll: Option<f64>,
    pub lr: Option<f64>,
    pub lh: Option<f64>,
    /// it draws ink, in a monospace font
    pub mono: Option<bool>,
    /// it draws ink, in no font whose glyphs on the page have different widths
    pub even: Option<bool>,
    /// the extra air between the letters of its line, in ems
    pub tracking: Option<f64>,
    /// its line is spaced out letter by letter
    pub spaced_out: Option<bool>,
    /// the air to the next letter of a word spaced out
    pub spaced: Option<f64>,
    /// it is one of more than three full stops in a row (without_dots)
    pub dot: bool,
    /// its own angle, where it stands upright in a line down the page (down_the_page)
    pub upright: Option<f64>,
    /// it stands alone, in no line down the page (down_the_page)
    pub alone: Option<bool>,
    /// it was turned into a line down the page (down_the_page)
    pub turned_in: Option<bool>,
    /// a caseless letter of a script not written on its page (foreign_letters)
    pub foreign: Option<bool>,
    /// its font's glyphs are not in reading order (unordered_fonts)
    pub unordered: Option<bool>,
    /// its shape is not the character's it is given (glyphs_unlike)
    pub unlike: Option<bool>,
    /// an accent set on the letter before it (marks_on_letters)
    pub accent: Option<bool>,
    /// the field of a form it is typed in: its place in Page.fields (drawn_page)
    pub field: Option<usize>,
    /// that field is a comb (Field.comb)
    pub comb: Option<bool>,
    /// it stands under a heading of the file's own structure tree: the heading's level (tags::heading_content)
    pub tagged: Option<u8>,
    /// the record's own (identical)
    pub id: u64,
}

impl Glyph {
    /// A glyph with every field not set, and its own id - write `Glyph { c: ..., ..Glyph::new() }`.
    pub fn new() -> Glyph {
        Glyph { id: next_id(), ..Default::default() }
    }
    /// `replace(g, ...)`: a copy, a record of its own - write `Glyph { l: ..., ..g.copy() }`.
    pub fn copy(&self) -> Glyph {
        Glyph { id: next_id(), ..self.clone() }
    }
    /// c, which every glyph but one that stands for an ink box has.
    pub fn ch(&self) -> &str {
        self.c.as_deref().expect("a glyph without a character")
    }
    /// `bool(ch.hidden)`: it is hidden some way.
    pub fn is_hidden(&self) -> bool {
        self.hidden.is_some_and(|h| !h.is_empty())
    }
    /// Its box (l, b, r, t), which every glyph but a line break has.
    pub fn bx(&self) -> (f64, f64, f64, f64) {
        (self.l.unwrap(), self.b.unwrap(), self.r.unwrap(), self.t.unwrap())
    }
    /// Its loose box (lk).
    pub fn lk(&self) -> (f64, f64, f64, f64) {
        self.lk.expect("a glyph without a loose box")
    }
    /// Its angle (a), which every glyph but a line break has.
    pub fn a(&self) -> f64 {
        self.a.expect("a glyph without an angle")
    }
}

/// `bool(x)` of a field that is a float or None: set, and not 0 (NaN is true, as in Python).
pub fn truthy(x: Option<f64>) -> bool {
    x.is_some_and(|v| v != 0.0)
}

/// `bool(x)` of a field that is a bool or None.
pub fn yes(x: Option<bool>) -> bool {
    x == Some(true)
}

impl Id for Glyph {
    fn id(&self) -> u64 {
        self.id
    }
}

pub type G = Rec<Glyph>;

/// A float as the key of a dict or a set, as Python holds it: equal where the floats are equal (0.0 and -0.0 are one
/// key). A NaN is never a key here.
#[derive(Clone, Copy, Debug)]
pub struct F(pub f64);

impl PartialEq for F {
    fn eq(&self, other: &F) -> bool {
        self.0 == other.0
    }
}
impl Eq for F {}
impl std::hash::Hash for F {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        (self.0 + 0.0).to_bits().hash(h)
    }
}

/// A value of a word's style (word_style): a font's name or its style, a size, a weight, a colour, a yes or no, or
/// None.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Value {
    None,
    Str(String),
    Float(F),
    Int(i64),
    Bool(bool),
    Colour((u32, u32, u32)),
}

/// How a word's glyphs look, as CSS: {property: Counter of values} (word_style).
pub type Style = IndexMap<&'static str, IndexMap<Value, i64>>;
/// How its letters and digits are set, counted: {(face, size, looks, colour): letters} (glyph_styles).
pub type Styles = IndexMap<(String, Option<F>, i64, Option<(u32, u32, u32)>), i64>;
/// Its runs: [(text, bits, target)] (inline_runs).
pub type Inline = Vec<(String, i64, Option<String>)>;

/// A glyph of a word as a decoration measures it (word_decorations): its left and right, the left and right of its
/// advance, the bottom and top of its ink, the bytes of its word's runs' text it writes (inline_runs), whether it is
/// a letter or digit, and how it looks (its colour and look bits).
#[derive(Clone, Debug)]
pub struct GlyphSpan {
    pub l: f64,
    pub r: f64,
    pub al: f64,
    pub ar: f64,
    pub b: f64,
    pub t: f64,
    pub bytes: usize,
    pub alnum: bool,
    pub colour: Option<(u32, u32, u32)>,
    pub look: i64,
}

/// A word as words_in_stream measures it from its glyphs (word()), and as the readers after it mark it: the raw of a
/// Word. A field that is not set is None.
#[derive(Clone, Debug, Default)]
pub struct RawWord {
    /// its first glyph's left
    pub x: Option<f64>,
    /// the baseline of its first letter
    pub y: Option<f64>,
    pub text: Option<String>,
    pub r: Option<f64>,
    /// the median of its glyphs' heights
    pub lh: Option<f64>,
    /// the median of its glyphs' widths
    pub cw: f64,
    /// it hangs under the point it is set at: a big sign (formulas_of)
    pub hangs: Option<bool>,
    /// a glyph more than WIDE times its size high, with signs only (built_of)
    pub tall: Option<bool>,
    pub link: Option<String>,
    /// it starts a line in stream
    pub sol: Option<bool>,
    /// what separates it from the word before: "line", "layout", "accent", "typed"
    pub brk: Option<String>,
    /// how it was cut from the glyphs around it (pieces)
    pub piece: Option<String>,
    pub font: Option<String>,
    pub family: Option<String>,
    pub weight: Option<i64>,
    pub italic: Option<bool>,
    pub colour: Option<(u32, u32, u32)>,
    /// its angle against the page's reading direction
    pub rot: Option<f64>,
    /// how its glyphs look, as CSS: {property: Counter of values}
    pub style: Option<Style>,
    /// where a line through it stands: half way up from its baseline to the median top of its letters and digits
    pub strike_y: Option<f64>,
    /// its runs (inline_runs)
    pub inline: Option<Inline>,
    /// each of its glyphs in its runs' order (GlyphSpan): a decoration marks the glyphs it lies on (word_decorations)
    pub glyph_spans: Option<Vec<GlyphSpan>>,
    /// the reasons its glyphs cannot be seen
    pub hidden: Option<Ways>,
    /// its glyphs are presumed to be an OCR layer's, the text of the image they lie on; None where not
    pub ocr: Option<bool>,
    pub mono: Option<bool>,
    /// its first glyph's loose left, its last glyph's loose right
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub advance: Option<f64>,
    pub step: Option<f64>,
    pub lead: Option<f64>,
    /// where the digits end before a »)« or »%« that ends it
    pub hung: Option<f64>,
    pub size: Option<f64>,
    /// one of its glyphs draws ink
    pub painted: Option<bool>,
    pub styles: Option<Styles>,
    /// the space glyphs typed before it, and their advance
    pub space: Option<String>,
    pub space_w: f64,
    /// where the spaces typed in a row right before it begin, the first one's advance - also those at the start of
    /// its line, which separate it from no word: an underline may begin there (word_decorations)
    pub typed_from: Option<f64>,
    pub unlike: Option<bool>,
    pub foreign: Option<bool>,
    pub unordered: Option<bool>,
    pub spaced: Option<f64>,
    /// its glyphs' boxes together
    pub box_: Option<(f64, f64, f64, f64)>,
    /// the text objects its glyphs are drawn by
    pub objs: Option<std::collections::BTreeSet<usize>>,
    /// its text as its glyphs' names say it
    pub shown: Option<String>,
    /// the word measured in its own frame, where it is turned against the page (turned_blocks)
    pub turned: Option<W>,
    /// the word a hyphenation joins it to: the one before, the one after (joins)
    pub head: Option<W>,
    pub tail: Option<W>,
    /// a drawn bullet (drawn_bullets)
    pub drawn: Option<bool>,
    /// an image that stands on a line as a glyph (inline_images): its Image, with its box on the grid (box_on_grid)
    pub image: Option<crate::writer::Image>,
    /// its box on the page, where it is read in its own frame (turned_blocks)
    pub page: Option<(f64, f64, f64, f64)>,
    /// the cell of the grid its line is set on (on_grid)
    pub cell: Option<f64>,
    /// a callout on such a line (on_grid)
    pub mark: Option<bool>,
    /// a line's number on such a grid (on_grid)
    pub line_number: Option<bool>,
    /// a sign set as an operator in math (built_of)
    pub operator: Option<bool>,
    /// a piece of math built in two dimensions in a line (built_of)
    pub built: Option<bool>,
    /// written over a covered word, in its place (in_place)
    pub over: Option<bool>,
    /// for a hidden word: the visible words stream writes before and after it
    pub stream_before: Option<W>,
    pub stream_next: Option<W>,
    /// hidden marks written before it and after it (hidden_places)
    pub hidden_before: Option<Vec<crate::writer::HiddenText>>,
    pub hidden_after: Option<Vec<crate::writer::HiddenText>>,
    /// a turned block's text, written with how it looks (turned_blocks)
    pub marked: Option<String>,
    /// the field of a form it is typed in, all of it: its place in Page.fields
    pub field: Option<usize>,
    /// the piece of a line it stands in that stands on other pages too (repeats::mark)
    pub repeats: Option<std::rc::Rc<crate::repeats::Repeat>>,
    /// the file's own structure tree has it under a heading, all of it: the level of its first glyph (Glyph.tagged)
    pub tagged: Option<u8>,
    /// what the boxes and the fields nothing is typed in of a form that stand right before it and right after it on
    /// its line write, from the left (fields_in_lines): ☒, ☐, <span data-field></span>
    pub field_marks: Option<(Vec<String>, Vec<String>)>,
    /// the record's own (identical)
    pub id: u64,
}

impl RawWord {
    /// A word with every field not set, and its own id - write `RawWord { x: ..., ..RawWord::new() }`.
    pub fn new() -> RawWord {
        RawWord { id: next_id(), ..Default::default() }
    }
    /// `replace(w, ...)`: a copy, a record of its own.
    pub fn copy(&self) -> RawWord {
        RawWord { id: next_id(), ..self.clone() }
    }
}

impl Id for RawWord {
    fn id(&self) -> u64 {
        self.id
    }
}

pub type W = Rec<RawWord>;

impl<T> std::fmt::Debug for Rec<T> {
    /// A record by reference: not its fields, which can lead back to it (a word's head and tail).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Rec")
    }
}
