//! The writer, the part of it a box's text needs: a word as it is written out (text_of), and with how it looks
//! (looks_of, styled, looked); a formula's words in stream order (formula_line), a line with math built in it
//! (built_line), a formula's number (numbered); an image's and hidden text's HTML (Img, HiddenText).
use crate::geometry::overlaps;
use crate::glyphs::{BOLD, ITALIC, STRIKE, SUB, SUP, UNDERLINE};
use crate::layout::{built_piece, Box_, Bx, Wd, Word};
use crate::records::{identical, RawWord, W};
use crate::unicode;
use crate::maps::{HashMap, HashSet};

/// Hidden text (Hidden): the ways it is hidden, joined with + in the order of HIDDEN_TYPES, its box on the grid -
/// not held to the page; none where the file gives it no place, as a Word paragraph has none - and its text as an
/// attribute's value. A section of its own, <div hidden …></div>; on a
/// line and in a chart's region, <span hidden …></span>.
#[derive(Clone, Debug, PartialEq)]
pub struct HiddenText {
    pub types: String,
    pub box_: Option<GridBox>,
    pub text: String,
}

/// A box on the grid (box_on_grid): x0, y0, x1, y1.
pub type GridBox = (i64, i64, i64, i64);

/// A region inside a paragraph: lines that cannot be read as they stand, <span data-visual> with the box around
/// them on the grid where they have a place (a chart in a Word paragraph has none).
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub box_: Option<GridBox>,
    pub lines: Vec<String>,
}

/// A table. `groups` holds its rows in groups as (box or None, rows); a group with a box is a data-visual region and is
/// written as <tbody data-visual>. A row holds its cells from left to right as (text, colspan, rowspan). `heads` lists
/// the header rows (head_rows) by their index among all rows; their cells are written as <th>.
#[derive(Clone, Debug, PartialEq)]
pub struct Cells {
    pub groups: Vec<(Option<GridBox>, Vec<Vec<(String, usize, usize)>>)>,
    pub heads: Vec<usize>,
}

/// A list: <ol> where ordered, with its first number as start, else <ul>; its items, each (value or None, marker
/// or None, lines): an item of an <ol> whose number is not the one before plus one has it as its value, an item of a
/// <ul> its marker as written before its text, or none where every item begins with the same plain bullet.
#[derive(Clone, Debug, PartialEq)]
pub struct Items {
    pub ordered: bool,
    pub start: Option<i64>,
    pub items: Vec<(Option<i64>, Option<String>, Vec<String>)>,
}

/// A code block, <pre>: its lines as the page has them, the spaces counted in cells, and the marks of the hidden
/// text in it, which stand after the block.
#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub lines: Vec<String>,
    pub marks: Vec<HiddenText>,
}

/// An image as it is written (img_html): its box on the grid where it has a place on its page; the SHA-256 of each
/// image it is made of, as the file stores it, in the order the file draws them - images that touch are one
/// (images_of) - so `digpdf FILE <sha256>` gives each of them as a file of its own; the ways it is hidden, joined with
/// + (empty where it shows); and its alternative text where the file gives one.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Image {
    pub box_: Option<GridBox>,
    pub sha256: Vec<String>,
    pub hidden: String,
    pub alt: Option<String>,
}

impl crate::dump::Dump for Image {
    /// As a step's dump says it: its box, its SHA-256s, the ways it is hidden and its alternative text.
    fn dump(&self, out: &mut String) {
        (self.box_, self.sha256.clone(), self.hidden.clone(), self.alt.clone()).dump(out)
    }
}

/// An image (Image) as <img>: hidden with data-hidden where it does not show, its box as data-bbox, its images'
/// SHA-256s as data-sha256 (one after the other, a space between), and its alternative text as alt.
pub fn img_html(x: &Image) -> String {
    let mut tag = String::from("<img");
    if !x.hidden.is_empty() {
        tag += &format!(" hidden data-hidden=\"{}\"", x.hidden);
    }
    if let Some((a, b, c, d)) = x.box_ {
        tag += &format!(" data-bbox=\"{a},{b},{c},{d}\"");
    }
    if !x.sha256.is_empty() {
        tag += &format!(" data-sha256=\"{}\"", x.sha256.join(" "));
    }
    if let Some(a) = x.alt.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        tag += &format!(" alt=\"{}\"", escape(a).replace('"', "&quot;"));
    }
    tag + ">"
}

/// A thing in a section's body (item_html): a line's text as it is, a Region of lines, a table (Cells), a list
/// (Items), a code block (Code), an image where it stands in the reading order (Img, images_of), and hidden text
/// (HiddenText).
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Str(String),
    Region(Region),
    Cells(Cells),
    Items(Items),
    Code(Code),
    Img(Image),
    Hidden(HiddenText),
}

/// A section of a page (write). It is written as a <div>, or as a <p> if it holds only lines of text (html_of). `box_`
/// is the bounding box of its glyphs on the grid (data-bbox), or None if the file gives the section no position on its
/// page, as with a Word paragraph. `style` is the CSS of the style that most of its letters use (font_of); the document
/// turns it into a class. `visual` is true for a data-visual region. `body` is the content, one item per line: a line
/// of text (as HTML), a Region of lines, a table (Cells), a list (Items), a code block (Code), an image (Img) or hidden
/// text (HiddenText).
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub box_: Option<GridBox>,
    pub style: Option<String>,
    pub visual: bool,
    pub body: Vec<Item>,
    /// what it shows of itself, for the document to tell its headings by (headings)
    pub shown: crate::heads::Sect,
    /// Set if all of the section's text comes from a scan's OCR layer: the box, on the grid, of the image the text is
    /// assumed to be read from (data-ocr). page_html wraps the sections of one image in one data-ocr element.
    pub ocr: Option<GridBox>,
}

/// What write gives: a Section, an Img, a HiddenText, or a box or a field nothing is typed in of a form that stands on
/// no line (Field: its field's box and what it writes, ☒, ☐ or <span data-field></span>).
#[derive(Clone, Debug, PartialEq)]
pub enum Sec {
    Section(Section),
    Img(Image),
    Hidden(HiddenText),
    Field(GridBox, String),
}

/// Hidden text (HiddenText) as an empty element with its text in an attribute: <span hidden data-hidden="types"
/// data-bbox="x0,y0,x1,y1" data-text="text"></span> on a line, <div hidden …></div> as a section of its own; no
/// data-bbox where it has no box.
pub fn hidden_html(x: &HiddenText, tag: &str) -> String {
    let bx = x.box_.map(|(a, b, c, d)| format!(" data-bbox=\"{a},{b},{c},{d}\"")).unwrap_or_default();
    format!("<{tag} hidden data-hidden=\"{}\"{bx} data-text=\"{}\"></{tag}>", x.types, x.text)
}

/// A thing in a section's body in HTML: a line as it is, an image's <img>, and hidden text as it stands on a line,
/// <span hidden>.
pub fn item_html(x: &Item) -> String {
    match x {
        Item::Str(s) => s.clone(),
        Item::Region(r) => {
            let bx = r.box_.map(|(a, b, c, d)| format!(" data-bbox=\"{a},{b},{c},{d}\"")).unwrap_or_default();
            format!("<span data-visual{bx}>{}</span>", r.lines.join("\n"))
        }
        Item::Cells(c) => cells_html(c),
        Item::Items(i) => items_html(i),
        Item::Code(c) => {
            let mut v = vec![format!("<pre>{}</pre>", c.lines.iter().map(|t| escape(t)).collect::<Vec<_>>().join("\n"))];
            v.extend(c.marks.iter().map(|m| item_html(&Item::Hidden(m.clone()))));
            v.join("\n")
        }
        Item::Img(x) => img_html(x),
        Item::Hidden(h) => hidden_html(h, "span"),
    }
}

/// Writes a table (Cells) as HTML: a <table> with a <tr> for each row and a <td> for each cell, or a <th> in a header
/// row. A cell that covers more than its own slot gets colspan and rowspan, and a region of rows is a
/// <tbody data-visual> with its box.
pub fn cells_html(x: &Cells) -> String {
    let cell = |tag: &str, (text, cols, down): &(String, usize, usize)| {
        format!("<{tag}{}{}>{}</{tag}>", if *cols > 1 { format!(" colspan=\"{cols}\"") } else { String::new() },
                if *down > 1 { format!(" rowspan=\"{down}\"") } else { String::new() }, text)
    };
    let n = std::cell::Cell::new(0usize);
    let rows = |trs: &Vec<Vec<(String, usize, usize)>>| trs.iter().map(|tr| {
        let tag = if x.heads.contains(&n.get()) { "th" } else { "td" };
        n.set(n.get() + 1);
        format!("<tr>{}</tr>", tr.iter().map(|c| cell(tag, c)).collect::<String>())
    }).collect::<Vec<_>>().join("\n");
    let groups: Vec<String> = x.groups.iter().map(|(bx, trs)| match bx {
        Some((a, b, c, d)) => format!("<tbody data-visual data-bbox=\"{a},{b},{c},{d}\">\n{}\n</tbody>", rows(trs)),
        None => rows(trs),
    }).collect();
    format!("<table>\n{}\n</table>", groups.join("\n"))
}

/// A list (Items) in HTML: <ol> with its start where it is not 1 and an item's value where it has one, or <ul> with
/// an item's marker before its text where it has one; an item's lines a line after the other.
pub fn items_html(x: &Items) -> String {
    let mut v: Vec<String> = vec![];
    if x.ordered {
        v.push(format!("<ol{}>", match x.start { Some(s) if s != 1 => format!(" start=\"{s}\""), _ => String::new() }));
        for (val, _, lines) in &x.items {
            v.push(format!("<li{}>{}</li>", val.map(|n| format!(" value=\"{n}\"")).unwrap_or_default(), lines.join("\n")));
        }
        v.push("</ol>".into());
    } else {
        v.push("<ul>".into());
        for (_, m, lines) in &x.items {
            v.push(format!("<li>{}{}</li>", m.as_ref().map(|m| format!("{m} ")).unwrap_or_default(), lines.join("\n")));
        }
        v.push("</ul>".into());
    }
    v.join("\n")
}

/// Writes a section (write) as HTML. A Section is a <div> with its box as data-bbox, its style as its class
/// (named(style)), data-visual if it is a region, and its body inside. It is a <p> instead if it is certainly a plain
/// text block: it is not a region, its body holds only lines of text and hidden text, and at least one line has words.
/// Images, hidden text and form fields inside a line are allowed; a table, list, code block or image as an item of its
/// own is not. An Img is written as an <img>, and a Hidden as a <div hidden>.
pub fn html_of(x: &Sec, named: &mut dyn FnMut(&str) -> String) -> String {
    match x {
        Sec::Img(x) => img_html(x),
        Sec::Hidden(h) => hidden_html(h, "div"),
        Sec::Field((a, b, c, d), t) => format!("<div data-bbox=\"{a},{b},{c},{d}\">{t}</div>"),
        Sec::Section(s) => {
            let bx = s.box_.map(|(a, b, c, d)| format!(" data-bbox=\"{a},{b},{c},{d}\"")).unwrap_or_default();
            let class = match &s.style { Some(st) if !st.is_empty() => format!(" class=\"{}\"", named(st)), _ => String::new() };
            let ocr = s.ocr.map(|(a, b, c, d)| format!(" data-ocr=\"{a},{b},{c},{d}\"")).unwrap_or_default();
            let words = |t: &str| !TAG.replace_all(t, "").trim().is_empty();
            let text = !s.visual && s.body.iter().any(|i| matches!(i, Item::Str(t) if words(t)))
                && s.body.iter().all(|i| matches!(i, Item::Str(_) | Item::Hidden(_)));
            let tag = if text { "p" } else { "div" };
            format!("<{tag}{}{bx}{}{ocr}>{}</{tag}>", if s.visual { " data-visual" } else { "" }, class, body_html(&s.body))
        }
    }
}

/// Matches an HTML tag in a line of text (Item::Str). A line has words if text is left after its tags are removed.
static TAG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"<[^>]*>").unwrap());

/// What stands in a section (Section.body) in HTML, a line after the other.
pub fn body_html(body: &[Item]) -> String {
    body.iter().map(item_html).collect::<Vec<_>>().join("\n")
}

/// Whether a section's body says nothing: it has nothing in it, or one empty line.
pub fn blank(body: &[Item]) -> bool {
    body.is_empty() || body.len() == 1 && matches!(&body[0], Item::Str(s) if s.is_empty())
}

/// What of a section stands in a chart's region, where the chart's sections stand as their bodies, a line after
/// the other, with no section of their own (write): a Section's body where it says something, an image, hidden text
/// (as it stands on a line, item_html).
pub fn in_region(x: &Sec) -> Vec<Item> {
    match x {
        Sec::Img(b) => vec![Item::Img(b.clone())],
        Sec::Hidden(h) => vec![Item::Hidden(h.clone())],
        Sec::Field(_, t) => vec![Item::Str(t.clone())],
        Sec::Section(s) => if blank(&s.body) { vec![] } else { s.body.clone() },
    }
}

/// Written text (styled) without its links' tags: a link's text where the link stands.
pub fn unlinked(t: &str) -> String {
    static LINK_TAG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"<a (?:data-)?href="[^"]*">|</a>"#).unwrap());
    LINK_TAG.replace_all(t, "").into_owned()
}

/// `html.escape(t, False)`: the text's &, < and > as HTML's &amp;, &lt; and &gt;.
pub fn escape(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `set_or(raw.hidden_before, [])` and `set_or(raw.hidden_after, [])`: the hidden marks written before and after it.
fn marks(raw: &RawWord) -> (Vec<HiddenText>, Vec<HiddenText>) {
    (raw.hidden_before.clone().unwrap_or_default(), raw.hidden_after.clone().unwrap_or_default())
}

/// The word as it is written out: a drawn bullet as `•`, and `…` as `...`. A word split by a hyphenation that is glued
/// (joins, in step 1) is written on the first line with the hyphen and the tail (»under-standing«); the tail stands on
/// the next line in the layout but is not written there. The marks of the hidden text that stands before or after it on
/// its line stand with it (hidden_places), unless marks is False. Written (step 10), a glyph pdfium has no map for is
/// the character its name in the font says (named_char), and the text's &, < and > are HTML's &amp;, &lt; and &gt;; the
/// layout is read on its code, as pdfium gives it.
pub fn text_of(w: &Word, marks_: bool, written: bool) -> String {
    let raw = w.raw.as_ref().unwrap().r();
    if raw.head.is_some() {
        return String::new();
    }
    let image = raw.image.clone();
    let shown = |r: &RawWord, text: &str| -> String {
        match &r.shown {
            Some(s) if written && !s.is_empty() => s.clone(),
            _ => text.to_string(),
        }
    };
    let mut t = if raw.drawn == Some(true) && raw.text.as_deref() == Some(crate::drawing::DRAWN_BULLET) {
        "•".to_string()
    } else if let Some(b) = &image {
        item_html(&Item::Img(b.clone()))
    } else {
        shown(&raw, &w.text)
    };
    let mut h: Option<W> = raw.tail.clone();
    while let Some(x) = h {
        let x = x.r();
        t += &shown(&x, x.text.as_deref().unwrap_or(""));
        h = x.tail.clone();
    }
    t = t.replace('…', "...");
    if written && image.is_none() {
        t = escape(&t);
    }
    if !marks_ {
        return t;
    }
    let (before, after) = marks(&raw);
    let (fa, fz) = raw.field_marks.clone().unwrap_or_default();
    let mut parts: Vec<String> = before.into_iter().map(|m| item_html(&Item::Hidden(m))).collect();
    parts.extend(fa);
    parts.push(t);
    parts.extend(fz);
    parts.extend(after.into_iter().map(|m| item_html(&Item::Hidden(m))));
    parts.join(" ")
}

/// A piece of a line as looks_of gives it: its text and how it looks (bits), where it links to and the field of a
/// form it is typed in - or a mark, which has no bits (None) and stands as it is (styled).
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(String, i64, Option<String>, Option<usize>),
    Mark(Item),
}

/// A field of a form nothing is typed in, as it is written (fields_in_lines).
pub const EMPTY_FIELD: &str = "<span data-field></span>";

/// The word as it is written (text_of), in pieces of how its characters look and where they link to: [(text, bits,
/// target)] - the word's runs (inline_runs), and a mark, an image (Img) or hidden text (HiddenText), as (mark, None,
/// None): it stands as it is (styled). A turned word brings its text written in its own frame (turned_blocks).
pub fn looks_of(w: &Word) -> Vec<Piece> {
    let raw = w.raw.as_ref().unwrap().r();
    if raw.head.is_some() {
        return vec![];
    }
    fn runs(raw: &RawWord, text: &str) -> Vec<Piece> {
        let inline = raw.inline.clone().unwrap_or_default();
        let t = match &raw.shown {
            Some(s) if !s.is_empty() => s.clone(),
            _ => text.to_string(),
        };
        if inline.iter().map(|(x, _, _)| x.as_str()).collect::<String>() == t {
            return inline.into_iter().map(|(x, b, u)| Piece::Text(x, b, u, raw.field)).collect();
        }
        vec![Piece::Text(t, 0, raw.link.clone(), raw.field)]
    }
    let mut body: Vec<Piece> = if raw.drawn == Some(true) && raw.text.as_deref() == Some(crate::drawing::DRAWN_BULLET) {
        vec![Piece::Text("•".into(), 0, None, None)]
    } else if let Some(b) = raw.image.clone() {
        vec![Piece::Mark(Item::Img(b))]
    } else if let Some(m) = &raw.marked {
        vec![Piece::Mark(Item::Str(m.clone()))]
    } else {
        runs(&raw, &w.text)
    };
    let mut h: Option<W> = raw.tail.clone();
    while let Some(x) = h {
        let x = x.r();
        body.extend(runs(&x, x.text.as_deref().unwrap_or("")));
        h = x.tail.clone();
    }
    let body: Vec<Piece> = body
        .into_iter()
        .map(|p| match p {
            Piece::Text(t, b, u, f) => Piece::Text(t.replace('…', "..."), b, u, f),
            m => m,
        })
        .collect();
    // all(isinstance(t, str) and not t): a marked text is a str too
    if body.iter().all(|p| match p {
        Piece::Text(t, _, _, _) | Piece::Mark(Item::Str(t)) => t.is_empty(),
        _ => false,
    }) {
        return vec![];
    }
    let (before, after) = marks(&raw);
    let (fa, fz) = raw.field_marks.clone().unwrap_or_default();
    let mut out = vec![];
    for m in before {
        out.push(Piece::Mark(Item::Hidden(m)));
        out.push(Piece::Text(" ".into(), 0, None, None));
    }
    // the boxes and the fields nothing is typed in of a form that stand right before and after it on its line
    // (fields_in_lines)
    for m in fa {
        out.push(Piece::Mark(Item::Str(m)));
        out.push(Piece::Text(" ".into(), 0, None, None));
    }
    out.extend(body);
    for m in fz {
        out.push(Piece::Text(" ".into(), 0, None, None));
        out.push(Piece::Mark(Item::Str(m)));
    }
    for m in after {
        out.push(Piece::Text(" ".into(), 0, None, None));
        out.push(Piece::Mark(Item::Hidden(m)));
    }
    out
}

/// Outermost first: <b><i><u>bold, italic and underlined</u></i></b> (styled), a script innermost.
pub const LOOK_TAGS: [(i64, &str); 6] = [(BOLD, "b"), (ITALIC, "i"), (UNDERLINE, "u"), (STRIKE, "s"), (SUP, "sup"), (SUB, "sub")];

/// A character of a line (styled): a character with its bits, or a mark.
#[derive(Clone, Debug)]
enum Ch {
    C(char, Option<i64>),
    Mark(Item),
}

impl Ch {
    fn is_space(&self) -> bool {
        matches!(self, Ch::C(c, _) if unicode::isspace(*c))
    }
}

/// The pieces of a line (looks_of) written with how they look and where they link to, in HTML: a link as <a
/// href="target">text</a> (page_links), and inside and outside it bold in <b>, italic in <i>, underlined in <u> and
/// struck through in <s> (a price struck out beside the new one), and a word raised or lowered on the word beside it in
/// <sup> or <sub> (scripts_of) - a fact of the page each, carried as it is: no heading, no emphasis read into it. A
/// link is the characters a link annotation lies on, and the spaces and marks between two of them, the link outermost:
/// each stretch of the line, linked or not, closes the looks it opens. A look is a letter's or a digit's. A sign - a
/// comma, a colon, a bracket - looks as the letters on both sides of it do; where they differ, or it stands at a
/// stretch's end, it looks as its own glyph is set, where the letter beside it looks so too: »<b>Note:</b> text« where
/// the colon is set bold, »<b>Note</b>: text« where it is not, »<b>(a) Text.</b>«, never »<b>,</b>«. A space or a mark
/// looks as what stands on both sides of it. Measured on a sample of the test documents: a sign that ends a bold word
/// before a word that is not bold is set bold itself in 200 places and not in 85 (the full stop after a sentence's last
/// word), a bracket that opens before a bold word in 16 and not in 73 - the letter it hangs on does not say it, its own
/// glyph does. Each line closes what it opens, so a paragraph, a cell or a line moved anywhere stays whole. The text's
/// &, < and > are &amp;, &lt; and &gt;, and the target is written as the file gives it (destination). What is typed in
/// a field of a form (Glyph.field) stands in <span data-field>, outside the link and the looks: one span for each field
/// on the line, the spaces between its words in it, as in a link.
pub fn styled(pieces: &[Piece]) -> String {
    let mut chars: Vec<(Ch, Option<String>, Option<usize>)> = vec![]; // (character with its bits, or mark; target; field)
    for p in pieces {
        match p {
            Piece::Mark(m) => chars.push((Ch::Mark(m.clone()), None, None)),
            Piece::Text(t, b, u, f) => chars.extend(t.chars().map(|c| (Ch::C(c, Some(*b)), u.clone(), *f))),
        }
    }
    // a space or a mark lies in a link, and in a field, where the characters on both sides of it lie in the same one
    let solid = |j: usize| matches!(&chars[j].0, Ch::C(c, _) if !unicode::isspace(*c));
    fn lying_in<T: Clone + PartialEq>(n: usize, solid: &dyn Fn(usize) -> bool, of: &dyn Fn(usize) -> Option<T>) -> Vec<Option<T>> {
        (0..n).map(|k| {
            if solid(k) {
                return of(k);
            }
            let a = (0..k).rev().find(|&j| solid(j)).and_then(of);
            let z = (k + 1..n).find(|&j| solid(j)).and_then(of);
            if a == z { a } else { None }
        }).collect()
    }
    let targets: Vec<Option<String>> = lying_in(chars.len(), &solid, &|j| chars[j].1.clone());
    let fields: Vec<Option<usize>> = lying_in(chars.len(), &solid, &|j| chars[j].2);
    let mut out = String::new();
    let mut open: Option<usize> = None;
    let mut k = 0;
    while k < chars.len() {
        let mut j = k;
        while j < chars.len() && targets[j] == targets[k] && fields[j] == fields[k] {
            j += 1;
        }
        // what is typed in a field of a form, outermost: <span data-field>
        if fields[k] != open {
            if open.is_some() {
                out += "</span>";
            }
            if fields[k].is_some() {
                out += "<span data-field>";
            }
            open = fields[k];
        }
        let text = looked(chars[k..j].iter().map(|(c, _, _)| c.clone()).collect());
        match &targets[k] {
            None => out += &text,
            Some(u) => out += &format!("<a {}=\"{}\">{}</a>", if is_code(u) { "data-href" } else { "href" }, destination(u), text),
        }
        k = j;
    }
    if open.is_some() {
        out += "</span>";
    }
    out
}

/// A target that is code and no place - `javascript:`, `vbscript:`, `data:` - and that a browser following the link
/// would run: it is written as `data-href`, and the link has no `href`. The scheme is told as a browser tells it: in
/// upper or lower case, after the spaces and control characters before it. One inside the scheme is written as %09 and
/// the like (destination), and is no scheme to a browser.
fn is_code(target: &str) -> bool {
    let t = target.trim_start_matches(|c: char| c <= ' ').to_ascii_lowercase();
    ["javascript:", "vbscript:", "data:"].iter().any(|s| t.starts_with(s))
}

/// A link's target as the value of its href (styled): as the file gives it, a space and a control character as
/// %20 and the like, and &, <, > and " as HTML's &amp;, &lt;, &gt; and &quot;.
pub fn destination(target: &str) -> String {
    let t: String = target.chars().map(|c| if c == ' ' || (c as u32) < 32 { format!("%{:02X}", c as u32) } else { c.to_string() }).collect();
    escape(&t).replace('"', "&quot;")
}

/// Each sign's bits: those the letters on both sides of it share, and of its own (own, its glyph's) those a letter
/// beside it has - which says it where the two sides differ and at an end. Without its own (a space, a mark): those
/// both sides share, and none at an end.
fn between(bits: &[Option<i64>], own: Option<&[i64]>) -> Vec<i64> {
    let n = bits.len();
    let mut left = vec![None; n];
    let mut right = vec![None; n];
    let mut last = None;
    for k in 0..n {
        left[k] = last;
        if bits[k].is_some() {
            last = bits[k];
        }
    }
    last = None;
    for k in (0..n).rev() {
        right[k] = last;
        if bits[k].is_some() {
            last = bits[k];
        }
    }
    (0..n)
        .map(|k| match (bits[k], left[k], right[k]) {
            (Some(b), _, _) => b,
            (None, Some(a), Some(z)) => a & z | own.map_or(0, |o| o[k] & (a | z)),
            (None, Some(a), None) | (None, None, Some(a)) => own.map_or(0, |o| o[k] & a),
            (None, None, None) => 0,
        })
        .collect()
}

/// A stretch of a line (styled) written with how it looks: [(character or mark, bits, mark)].
fn looked(chars: Vec<Ch>) -> String {
    let mask = BOLD | ITALIC | UNDERLINE | STRIKE | SUP | SUB;
    // a sign's own looks: its glyph's
    let own: Vec<i64> = chars
        .iter()
        .map(|c| match c {
            Ch::C(t, Some(b)) if !unicode::isalnum(*t) && !unicode::isspace(*t) => b & mask,
            _ => 0,
        })
        .collect();
    let chars: Vec<Ch> = chars
        .into_iter()
        .map(|c| match c {
            Ch::C(t, b) => Ch::C(t, if unicode::isalnum(t) { b.map(|b| b & mask) } else { None }),
            m => m,
        })
        .collect();
    let bits_of = |c: &Ch| match c {
        Ch::C(_, b) => *b,
        Ch::Mark(_) => None,
    };
    // a sign looks as the letters beside it and as its own glyph (between), and a space or a mark as the signs and
    // letters beside it: »<b>Yahoo !</b>«
    let mut signs = between(&chars.iter().map(bits_of).collect::<Vec<_>>(), Some(&own));
    // a script is raised or lowered itself, whatever stands beside it: a mark »*«, »†« or »®« on its word
    for (b, o) in signs.iter_mut().zip(&own) {
        *b |= o & (SUP | SUB);
    }
    let looks = between(
        &chars.iter().zip(&signs).map(|(c, b)| if matches!(c, Ch::Mark(_)) || c.is_space() { None } else { Some(*b) }).collect::<Vec<_>>(),
        None,
    );
    let tag = |bit: i64, close: &str| format!("<{close}{}>", LOOK_TAGS.iter().find(|(b, _)| *b == bit).unwrap().1);
    let mut out = String::new();
    let mut held: Vec<i64> = vec![];
    for (c, b) in chars.iter().zip(&looks) {
        // close from the innermost out, down to the first look that ends
        if let Some(i) = held.iter().position(|bit| b & bit == 0) {
            for bit in held[i..].iter().rev() {
                out += &tag(*bit, "/");
            }
            held.truncate(i);
        }
        for (bit, _) in LOOK_TAGS {
            if b & bit != 0 && !held.contains(&bit) {
                out += &tag(bit, "");
                held.push(bit);
            }
        }
        match c {
            Ch::Mark(m) => out += &item_html(m),
            Ch::C(t, _) => out += &escape(&t.to_string()),
        }
    }
    for bit in held.iter().rev() {
        out += &tag(*bit, "/");
    }
    out
}

/// A formula's text with its number where the number stands: after it, or before it when it is set at the left
/// (formulas_of).
pub fn numbered(text: &str, number: Option<&Bx>, boxes: &[Bx], sep: &str, written: bool) -> String {
    let Some(number) = number else { return text.to_string() };
    let t = number.r().text_as(written);
    let left = crate::py::min_of(boxes.iter().filter(|b| !identical(Some(*b), Some(number))).map(|b| b.r().x()));
    if number.r().r() <= left { format!("{t}{sep}{text}") } else { format!("{text}{sep}{t}") }
}

/// The formula's words on one line in stream order, as every region's. TeX writes a formula as it builds it, so stream
/// reads a fraction's numerator before its denominator, a sign's limits from the top and an array row by row (»R i = {
/// +1, yb i = y i , −1, …«) - and each line of a formula over several lines after the one before. Read in stacks from
/// the left, words that overlap in x read from the top, the lines of a formula were woven word by word into one: the
/// three conditions of definition 5 and two lines of a proof full of math, »1. 2. 3. H 1 θ B 1 θ ⊨ ϕ 2 ⊇ H 2 ⊆ B 2 → ϕ
/// 1 θ«.
pub fn formula_line(words: &[Wd], written: bool) -> String {
    let mut ws: Vec<&Wd> = words.iter().collect();
    ws.sort_by_key(|w| w.r().soi);
    ws.iter().map(|w| text_of(&w.r(), true, written)).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A line with math built in two dimensions in it (Box.built): its own words as they stand, and each stretch of the
/// pieces that stream writes one after the other in stream order where the stretch begins - a fraction's numerator
/// before its denominator, a sign's limits from the top (formula_line). Stream writes the line's own words as the file
/// pleases: »For example, consider the equation 3 4x−7 = 3 2x / 3 . To solve for x, …«, whose math stream writes after
/// the sentence, read »consider the equation . To solve for , … 3 4x−7 = 3 2x 3 x«.
pub fn built_line(words: &[Wd], written: bool) -> String {
    let mut pieces: Vec<&Wd> = words.iter().filter(|w| built_piece(&w.r())).collect();
    pieces.sort_by_key(|w| w.r().soi);
    let mut runs: Vec<Vec<Wd>> = vec![];
    for w in pieces {
        match runs.last_mut() {
            Some(run) if w.r().soi == run.last().unwrap().r().soi + 1 => run.push(w.clone()),
            _ => runs.push(vec![w.clone()]),
        }
    }
    let run_of: HashMap<u64, usize> = runs.iter().enumerate().flat_map(|(k, run)| run.iter().map(move |w| (w.r().id, k))).collect();
    // - and a stretch that stream writes right after a word of the line it stands under or over, after that word: the
    // limit under an operator, »y∈R n« under »arg min«, which begins under »arg« and read »arg y∈R n min«
    let own: HashMap<usize, &Wd> = words.iter().filter(|w| !built_piece(&w.r())).map(|w| (w.r().soi, w)).collect();
    let mut after: crate::maps::IndexMap<u64, Vec<usize>> = crate::maps::IndexMap::default();
    for (k, run) in runs.iter().enumerate() {
        let s = run[0].r().soi;
        let lead = if s == 0 { None } else { own.get(&(s - 1)) };
        if let Some(lead) = lead {
            let lead = lead.r();
            let x0 = crate::py::min_of(run.iter().map(|v| v.r().x));
            let x1 = crate::py::max_of(run.iter().map(|v| v.r().r));
            if overlaps(lead.x, lead.r, x0, x1) {
                after.entry(lead.id).or_default().push(k);
            }
        }
    }
    let later: HashSet<usize> = after.values().flatten().copied().collect();
    let mut out: Vec<Wd> = vec![];
    let mut done: HashSet<usize> = HashSet::default();
    for w in words {
        let id = w.r().id;
        match run_of.get(&id) {
            None => {
                out.push(w.clone());
                for &k in after.get(&id).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if done.insert(k) {
                        out.extend(runs[k].iter().cloned());
                    }
                }
            }
            Some(&k) => {
                if !done.contains(&k) && !later.contains(&k) {
                    done.insert(k);
                    out.extend(runs[k].iter().cloned());
                }
            }
        }
    }
    out.iter().map(|w| text_of(&w.r(), true, written)).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
}

/// `box.text_as(written)`: the box's text as it is read (Box.text), or as it is written (Box.written).
pub fn text_as(b: &Box_, written: bool) -> String {
    if b.formula_box {
        return formula_line(&b.words, written);
    }
    // what the box says is read in stream order, what it writes stands as the line does (built_line)
    if b.built() {
        return if written { built_line(&b.words, written) } else { formula_line(&b.words, false) };
    }
    let line = b.line();
    let line = line.r();
    // written, its words stand with how they look (styled) - not a garbled box's, whose glyphs say nothing
    if written && !b.garbled {
        let mut pieces: Vec<Piece> = vec![];
        for w in &b.words {
            let p = looks_of(&w.r());
            if p.is_empty() {
                continue;
            }
            if !pieces.is_empty() {
                pieces.push(Piece::Text(if line.glued.contains(&w.r().id) { "" } else { " " }.into(), 0, None, None));
            }
            pieces.extend(p);
        }
        return styled(&pieces);
    }
    let mut out = String::new();
    for w in &b.words {
        let t = text_of(&w.r(), true, written); // the tail of a hyphenation stands with the word before (text_of)
        if t.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out += if line.glued.contains(&w.r().id) { "" } else { " " };
        }
        out += &t;
    }
    out
}
