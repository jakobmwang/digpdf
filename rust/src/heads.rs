//! The head rows of a table (head_rows): told by how the rows look and by what stands in them, where the page
//! shows it - and nowhere else.
use crate::glyphs::BOLD;
use crate::maps::IndexMap;
use crate::parts::{BoxEdges, Edges, Rw};
use crate::records::Value;
use crate::tables::Field;
use crate::unicode;

/// What a row of a table shows of itself (head_rows).
struct Shown {
    /// its cells that hold text: (the slot it begins in, the slots it covers, its text without tags)
    cells: Vec<(usize, usize, String)>,
    /// all its letters and digits are set bold
    bold: bool,
    /// its letters are capitals
    caps: bool,
    /// the fill most of its letters stand on, None on the paper
    fill: Option<(u32, u32, u32)>,
    /// most of its letters stand on a ground of no one colour (word_fills)
    mixed: bool,
    /// the face most of its letters are set in, its name up to its style (»Arial« of »Arial-BoldMT«)
    face: Option<String>,
    /// the colour most of its letters have
    colour: (i64, i64, i64),
    /// its first cell is a list's marker alone (write::list_marker)
    marked: bool,
}

/// A cell's text without its tags and marks, a line break as a space.
pub fn plain(t: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in t.chars() {
        match c {
            '<' => {
                tag = true;
                out.push(' ');
            }
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// What the row shows, or None where it has no letter and no digit: an empty row, a row of signs only.
fn shown_of(row: &Rw, fields: &[Field]) -> Option<Shown> {
    let mut cells: Vec<(usize, usize, String)> = vec![];
    for (k, f) in fields.iter().enumerate() {
        if let Field::Text(t) = f {
            let t = plain(t);
            if !t.trim().is_empty() {
                let cols = 1 + fields[k + 1..].iter().take_while(|f| **f == Field::Left).count();
                cells.push((k, cols, t));
            }
        }
    }
    if !cells.iter().any(|c| c.2.chars().any(unicode::isalnum)) {
        return None;
    }
    let (mut letters, mut bold) = (0i64, 0i64);
    let mut faces: IndexMap<String, i64> = IndexMap::default();
    let mut colours: IndexMap<(u32, u32, u32), i64> = IndexMap::default();
    let mut grounds: IndexMap<Value, i64> = IndexMap::default();
    for cell in &row.r().cells {
        for x in &cell.r().boxes {
            for w in &x.r().words {
                let w = w.r();
                let Some(raw) = &w.raw else { continue };
                let raw = raw.r();
                let mut n = 0;
                for ((face, _, looks, colour), k) in raw.styles.iter().flatten() {
                    n += k;
                    if looks & BOLD != 0 {
                        bold += k;
                    }
                    *faces.entry(family(face)).or_default() += k;
                    *colours.entry(colour.unwrap_or((0, 0, 0))).or_default() += k;
                }
                letters += n;
                if let Some(ground) = raw.style.as_ref().and_then(|st| st.get("background-color")) {
                    let all: i64 = ground.values().sum();
                    for (g, m) in ground {
                        if *m != 0 && all != 0 {
                            *grounds.entry(g.clone()).or_default() += n * m / all;
                        }
                    }
                }
            }
        }
    }
    let most = |m: &IndexMap<Value, i64>| m.iter().max_by_key(|(_, n)| **n).map(|(v, _)| v.clone());
    let ground = most(&grounds);
    let text: String = cells.iter().map(|c| c.2.as_str()).collect();
    // capitals say something where letters with a case are most of what the row says, four of them at least: not
    // a few Latin letters in a script without case, not »A | B | C«
    let (upper, lower) = (text.chars().filter(|c| c.is_uppercase()).count(), text.chars().filter(|c| c.is_lowercase()).count());
    let said = text.chars().filter(|c| unicode::isalnum(*c)).count();
    let marked = row.r().cells.iter().find(|c| c.has_boxes()).is_some_and(|c| {
        c.r().boxes.len() == 1 && c.r().boxes[0].r().words.len() == 1 && crate::write::list_marker(&c.r().boxes[0].r().words[0])
    });
    Some(Shown {
        cells,
        bold: letters > 0 && bold == letters,
        caps: lower == 0 && upper >= 4 && 2 * upper >= said,
        fill: match ground { Some(Value::Colour(c)) => Some(c), _ => None },
        mixed: matches!(ground, Some(Value::Bool(true))),
        face: faces.iter().max_by_key(|(_, n)| **n).map(|(f, _)| f.clone()),
        colour: colours.iter().max_by_key(|(_, n)| **n).map_or((0, 0, 0), |(c, _)| (c.0 as i64, c.1 as i64, c.2 as i64)),
        marked,
    })
}

/// How far two colours stand apart and are one to a row's look, the three channels' differences together: a tint
/// of a fill a shade off, a black and a rich black. The measure the rule was tried with (head_rows).
const ONE_COLOUR: i64 = 60;

/// Two colours are one (ONE_COLOUR).
fn one(c: (i64, i64, i64), d: (i64, i64, i64)) -> bool {
    (c.0 - d.0).abs() + (c.1 - d.1).abs() + (c.2 - d.2).abs() <= ONE_COLOUR
}

/// The cell holds a number: three in five of its letters and digits, or more, are digits (»1,234«, »12.5%«,
/// »Q1 2024« - not »March 2012«, »FY24«).
pub fn number(t: &str) -> bool {
    let digits = t.chars().filter(|c| c.is_numeric()).count();
    digits > 0 && 5 * digits >= 3 * t.chars().filter(|c| unicode::isalnum(*c)).count()
}

/// A face's family: its name up to its style (»Arial« of »Arial-BoldMT«, »Times« of »Times-Roman«), without the
/// words at its end that name a weight, a slant or a maker's cut (»TimesNewRoman« of »TimesNewRomanPSMT« and of
/// »TimesNewRomanPS-BoldMT«), in lower case.
pub fn family(face: &str) -> String {
    const STYLE: [&str; 16] = ["semibold", "demibold", "condensed", "regular", "oblique", "italic", "medium", "roman", "light", "black",
                               "heavy", "bold", "book", "psmt", "ps", "mt"];
    let mut name = face.split(['-', ',']).next().unwrap_or("").to_lowercase();
    while let Some(w) = STYLE.iter().find(|w| name.len() > w.len() && name.ends_with(**w)) {
        name.truncate(name.len() - w.len());
    }
    name
}

/// The rows of a table that are its head, by their place among the rows given: a mark of how they look, never of what
/// the words mean (head rows are to be told as well as they can be, that sets them apart from all the other rows in a
/// way those do not differ from each other; not from the row beside them alone, for rows come in patterns).
///
/// A row with no letter and no digit is passed over. A row that names no column cannot be a head row: its one
/// cell begins in the table's first column of text, or lies over all its columns - a title read into the table, a
/// section's row, a list's title - or it is a list's marker and one text beside it, with columns after the two: »f) |
/// Finance costs« over the rows of its group. At the top such rows are passed over; further down, the first of them ends the
/// head; and they are no rows to compare with. The head is the longest run of rows from the first that names
/// columns, with two rows that name columns under it at least, where
///
///   - every row of it has a look that no row under it has: all its letters bold, its letters capitals, a fill
///     it stands on, the family of the face it is set in, the colour of its letters; or
///   - it is words over numbers: right of the first column of text its cells hold no number (number), and the
///     rows under it with two cells there or more, two such rows at least, hold numbers in most of them; or
///   - it stands over its rule (head rows may be marked without a look of their own, where the mark is well founded): a
///     rule from its left to its right under each cell of its last row right of the stub, two at least, under no such
///     cells of the two rows under it - where rules stand under every row, the rule under the head says no more than
///     the others - and the first such rule from the top: the head ends at its rule, and a rule under the amounts of
///     »Revenue | $ 84,065« under it is no head's. The stub is empty over its last row, which may hold the unit. And
///     its cells name the columns of numbers under them: each of its cells right of the stub over a column of numbers
///     (number), two at least, is written as none of them (shape), one such cell at least. A year over amounts is a
///     name - »(In millions) | 2018 | 2017 | 2016« over »$ 7,726«, »1,375« and »524«, »1994 | 1997 | 2003« between a
///     thick rule over it and a thin one under it. A row of amounts is a row where one under it is written as it is:
///     »Net Income | $1,994 | …« over a rule over the comprehensive income's »(1,234)«. And what has no number under it
///     says nothing: the prices of oil, gas and liquids over »TOTAL (per Boe)« alone, a row of dollar signs and dashes,
///     items of a list over a rule, a row of amounts over a footnote with »70%« in its sentence; or
///   - it names the years of its columns: one row of it has right of the stub two cells at least that name a year
///     (yeared), and else words, the stub is empty over every other row of it, and each row of it is written as none of
///     the numbers under it (shape) - »(Dollars in millions) | 2008 | 2007 | Change« over »$4,181.7«, with one rule under
///     the whole of it or none. A column with a value of four digits and no separator tells nothing: it is written as
///     the year is; or
///   - it is words or years over numbers column by column: each cell of it right of the stub stands over two values at
///     least, most of them numbers and none written as the cell is, while other columns may hold words. The stub is
///     empty over all of it (»| Page« over a table of contents), or one row of it is in the stub and has a rule under
///     it (»State | Number of Stores«), or that row is words over numbers. »Expected life | 6 years | 5 years« under
///     the years is a row of values.
///
/// Over one row alone that names columns, a head is told by that row (over_one_row): »Year Ended December 31,« and
/// »2013 | 2012 | 2011« over »Restructuring charge | $12 | $99 | $19«.
///
/// A head so told goes on down to the first row with anything in the table's first column of text - the stub, where the
/// rows from there have their labels, most of them and two at least, the heading over a group of rows among them: the lines of a head that leaves the stub empty
/// stand over the labels, also where they are set like the body (»Total | Index: | Annual«, »Dec. 2008 = 100 | growth«,
/// »rates (%)« and the columns' numbers »1 2 3 … 9« under the bold »Total | MFIs | …«). The stub alone tells no head:
/// an empty first cell begins many a body (twelve tables without a head among the 213 below). A first column of ticks
/// (»√«) or of a list's dashes holds no labels.
///
/// The size is not asked: a size of its own sets few heads apart and many rows that are none - a note, a mark, a
/// cell over several lines. Nothing else is marked: no head further down, no first column of labels.
///
/// Measured on 213 tables of the test documents looked at on their pages (103 with a head), before the last two of
/// these ways, column by column and over one row, were added: this marks 75, 69 with all
/// their head rows, 4 with some, 2 wrongly, and misses 28; of 40 marked tables drawn from the rest of the test
/// documents, 32 were right, 3 had some of their head rows and 5 were wrong - most of them no tables, or a line read
/// into the table above its head. The looks alone mark 50, 4 and 1; words over numbers alone 39, 6 and 1.
pub fn head_rows(rows: &[(Rw, Vec<Field>)], horizontals: &[crate::drawing::Rule]) -> Vec<usize> {
    let shown: Vec<Option<Shown>> = rows.iter().map(|(r, f)| shown_of(r, f)).collect();
    let said: Vec<usize> = (0..rows.len()).filter(|&i| shown[i].is_some()).collect();
    let of = |i: usize| shown[i].as_ref().unwrap();
    let width = rows.iter().map(|(_, f)| f.len()).max().unwrap_or(0);
    let Some(first) = said.iter().map(|&i| of(i).cells[0].0).min() else { return vec![] };
    let names = |i: usize| {
        let c = &of(i).cells;
        !(c.len() == 1 && (c[0].0 == first || c[0].1 >= width))
            && !(c.len() == 2 && of(i).marked && c[0].0 == first && c[1].0 == first + 1 && c[1].0 + 1 < width)
    };
    let Some(p) = said.iter().position(|&i| names(i)) else { return vec![] };
    let end = said[p..].iter().position(|&i| !names(i)).map_or(said.len(), |k| p + k);
    // the stub: the rows over the first row with anything in the table's first column of text, where the rows
    // from there have their labels there - a letter or a digit - most of them, two at least: not a column of ticks
    // or of the dashes of a list
    let in_stub = |i: usize| of(i).cells.iter().any(|c| c.0 == first);
    let label = |i: usize| of(i).cells.iter().any(|c| c.0 == first && c.2.chars().any(unicode::isalnum));
    let stubbed = said[p..said.len().min(end + 1)].iter().position(|&i| in_stub(i)).map(|k| p + k);
    let by_stub: Vec<usize> = match stubbed {
        Some(e) if e > p => {
            let under: Vec<usize> = said[e..].iter().copied().filter(|&i| names(i) || in_stub(i)).collect();
            let labelled = under.iter().filter(|&&i| label(i)).count();
            // over the heading of a group: no row of the head is written as most of the values under it are (shape)
            let values = e == end && said[p..e].iter().any(|&i| {
                let told = told_of(&of, i, &under, first);
                2 * told.iter().filter(|(mine, theirs)| 2 * theirs.iter().filter(|t| *t == mine).count() > theirs.len()).count() > told.len()
            });
            if labelled >= 2 && 2 * labelled >= under.len() && !values { said[p..e].to_vec() } else { vec![] }
        }
        _ => vec![],
    };
    let ruled = ruled_rows(rows, horizontals, first, false);
    let by_look = head_by_look(&said, p, end, &names, &of, first, &ruled);
    // the rows the stub adds end before one text alone where another stands alone under it in the same column, the stub
    // empty too: »PART I«, and further down »PART II«, are headings of groups
    let alone = |i: usize| !in_stub(i) && of(i).cells.len() == 1 && !number(&of(i).cells[0].2);
    let group = |k: usize| alone(by_stub[k]) && said[p + k + 1..].iter().any(|&j| !by_stub.contains(&j) && alone(j) && of(j).cells[0].0 == of(by_stub[k]).cells[0].0);
    let ends = (by_look.len()..by_stub.len()).find(|&k| group(k)).unwrap_or(by_stub.len());
    let head = if !by_look.is_empty() && ends > by_look.len() { by_stub[..ends].to_vec() } else { by_look };
    to_its_rule(head, &said, rows, &of, first, &ruled_rows(rows, horizontals, first, true))
}

/// The end of a head that is told already, moved to the rule drawn under its last row (head_rows). `head` is what the
/// rows told without this. An empty head stays empty.
///
///   - Rows under it are head rows too, down to a row with a rule under each of its cells right of the stub, two at
///     least, where none of their cells is written as the numbers under it are (told_of, two numbers at least), and the
///     row under the rule has no such rule: »Range of Exercise Prices | Number of Shares | ...« under »SARs Outstanding | SARs Exercisable«. A
///     row with numbers other than years, most of them alone under a cell of the head, is a row of values.
///   - The rows at the end of the head with one cell each, in one column and left of all the numbers of the table, under
///     such a rule, stand over none of the numbers. They name rows, and are no head rows: »ASSETS« under »2009 | 2008«.
fn to_its_rule<'a>(mut head: Vec<usize>, said: &[usize], rows: &[(Rw, Vec<Field>)], of: &dyn Fn(usize) -> &'a Shown, first: usize, ruled: &[usize]) -> Vec<usize> {
    let Some(&last) = head.last() else { return head };
    let right = |i: usize| of(i).cells.iter().filter(|c| c.0 > first && c.2.chars().any(unicode::isalnum)).collect::<Vec<_>>();
    if let Some(k) = head.iter().position(|&i| ruled[i] >= 2) {
        let numbers = said.iter().filter(|i| !head.contains(i)).flat_map(|&i| {
            rows[i].0.r().cells.iter().filter(|c| c.has_boxes() && number(&crate::tables::cell_text(c))).map(|c| c.x()).collect::<Vec<_>>()
        }).fold(f64::INFINITY, f64::min);
        let group = |i: usize| of(i).cells.len() == 1 && of(i).cells[0].1 == 1 && numbers.is_finite()
            && rows[i].0.r().cells.iter().filter(|c| c.has_boxes()).all(|c| c.rt() < numbers);
        if let Some(n) = (k + 1..head.len()).find(|&n| ruled[head[n - 1]] >= 2 && head[n..].iter().all(|&i| group(i))) {
            head.truncate(n);
            return head;
        }
    }
    let at = said.iter().position(|&i| i == last).unwrap();
    for n in at + 1..said.len() {
        let i = said[n];
        let under: Vec<usize> = said[n + 1..].to_vec();
        let told = told_of(of, i, &under, first);
        let c = right(i);
        // a number is a name where the numbers under it, two at least, are written otherwise: »12-31-13« over »9,347«
        let numbers = c.iter().filter(|x| number(&x.2) && !yeared(&x.2)).count();
        let named = c.iter().filter(|x| number(&x.2) && !yeared(&x.2)).filter(|x| told.iter().any(|(mine, _)| *mine == shape(&x.2))).count();
        // and where the head over it does not name most of them singly: under »2020 | 2019 | 2018«, one to a column,
        // »$ 2,444 | $ 2,440 | $ 1,951« are values, under »Incremental Change« over two columns »10% | 25%« are names
        let own_name = |x: &(usize, usize, String)| head.iter().any(|&h| of(h).cells.iter().any(|y| {
            y.0 <= x.0 && x.0 < y.0 + y.1 && y.2.chars().any(unicode::isalnum) && c.iter().filter(|z| y.0 <= z.0 && z.0 < y.0 + y.1).count() == 1
        }));
        let valued = 2 * c.iter().filter(|x| number(&x.2) && !yeared(&x.2) && own_name(x)).count() > numbers;
        if c.is_empty() || named < numbers || valued || told.iter().any(|(mine, theirs)| theirs.contains(mine)) {
            break;
        }
        if ruled[i] >= 2 {
            if under.first().is_some_and(|&j| ruled[j] < 2) && !told.is_empty() {
                head.extend(&said[at + 1..=n]);
            }
            break;
        }
    }
    head
}

/// How each cell of row i right of the stub that has a letter or a digit is written (shape), with how the numbers of its
/// column in the rows given are, where they are two at least.
fn told_of<'a>(of: &dyn Fn(usize) -> &'a Shown, i: usize, under: &[usize], first: usize) -> Vec<(String, Vec<String>)> {
    of(i).cells.iter().filter(|c| c.0 > first && !shape(&c.2).is_empty()).map(|c| {
        let theirs: Vec<String> = under.iter().filter_map(|&j| of(j).cells.iter().find(|d| d.0 == c.0 && number(&d.2)).map(|d| shape(&d.2))).collect();
        (shape(&c.2), theirs)
    }).filter(|(_, theirs)| theirs.len() >= 2).collect()
}

/// The cell names a year: one of its words is a year, or years apart from each other (tables::years), alone or with
/// letters or a mark at it - »2016«, »'000 2024«, »Oct. 30, 2004«, »2022E«, »2017 (a)«, »2014 vs. 2013«.
pub fn yeared(t: &str) -> bool {
    t.split_whitespace().any(|w| crate::tables::years(w.trim_matches(|c: char| !c.is_ascii_digit())))
}

/// The rows given are a head over the one row of values under them, j (head_rows): the stub is empty over all of them
/// and holds j's label, most of j's other cells are numbers, two at least, and over each of them stands a cell of the
/// head. The head's cells are words or years, none written as a value under it is (shape).
fn over_one_row<'a>(run: &[usize], j: usize, of: &dyn Fn(usize) -> &'a Shown, first: usize) -> bool {
    let row = &of(j).cells;
    let values: Vec<_> = row.iter().filter(|c| c.0 > first && c.2.chars().any(unicode::isalnum)).collect();
    let numbers = values.iter().filter(|c| number(&c.2)).count();
    let over = |c: &(usize, usize, String), d: &(usize, usize, String)| c.0 <= d.0 && d.0 < c.0 + c.1;
    row.iter().any(|c| c.0 == first && c.2.chars().any(unicode::isalpha))
        && numbers >= 2 && 2 * numbers > values.len()
        && values.iter().all(|d| run.iter().any(|&i| of(i).cells.iter().any(|c| over(c, d))))
        && run.iter().all(|&i| of(i).cells.iter().all(|c| {
            c.0 > first && (!number(&c.2) || yeared(&c.2)) && values.iter().all(|d| !over(c, d) || shape(&c.2) != shape(&d.2))
        }))
}

/// The head told by how its rows look or by words over numbers (head_rows): the longest run of rows from p, the
/// first that names columns, up to end.
fn head_by_look<'a>(said: &[usize], p: usize, end: usize, names: &dyn Fn(usize) -> bool, of: &dyn Fn(usize) -> &'a Shown, first: usize, ruled: &[usize]) -> Vec<usize> {
    for n in (1..=end - p).rev() {
        let run = &said[p..p + n];
        let later: Vec<usize> = said[p + n..].iter().copied().filter(|&i| names(i)).collect();
        // two rows under it: under a head that begins with no list's marker, the heading of a group with its marker is
        // one too
        let headings = if run.iter().any(|&i| of(i).marked) { 0 } else { said[p + n..].iter().filter(|&&i| !names(i) && of(i).marked && (of(i).cells.len() > 1 || of(i).cells[0].2.trim().contains(' '))).count() };
        if later.len() + headings < 2 || later.is_empty() {
            if later.len() == 1 && over_one_row(run, later[0], of, first) {
                return run.to_vec();
            }
            continue;
        }
        let all = |f: &dyn Fn(&Shown) -> bool| run.iter().all(|&i| f(of(i)));
        let none = |f: &dyn Fn(&Shown) -> bool| later.iter().all(|&i| !f(of(i)));
        let look = |f: &dyn Fn(&Shown) -> bool| all(f) && none(f);
        // each row of the run against each row under it: the fills, the faces and the colours of the two are not one
        let apart = |f: &dyn Fn(&Shown, &Shown) -> bool| run.iter().all(|&i| later.iter().all(|&j| f(of(i), of(j))));
        let rgb = |c: (u32, u32, u32)| (c.0 as i64, c.1 as i64, c.2 as i64);
        let set_apart = look(&|s| s.bold)
            || look(&|s| s.caps)
            || all(&|s| s.fill.is_some()) && apart(&|a, b| !b.mixed && b.fill.is_none_or(|f| !one(rgb(a.fill.unwrap()), rgb(f))))
            || all(&|s| s.face.is_some()) && apart(&|a, b| a.face != b.face)
            || apart(&|a, b| !one(a.colour, b.colour));
        let right = |i: usize| of(i).cells.iter().filter(|c| c.0 > first && c.2.chars().any(unicode::isalnum)).collect::<Vec<_>>();
        let full: Vec<usize> = later.iter().copied().filter(|&i| right(i).len() >= 2).collect();
        let worded = |i: usize| {
            let c = right(i);
            !c.is_empty() && c.iter().all(|x| !number(&x.2))
        };
        let over_numbers = full.len() >= 2
            && full.iter().all(|&i| {
                let c = right(i);
                2 * c.iter().filter(|x| number(&x.2)).count() > c.len()
            });
        let words_over_numbers = over_numbers && run.iter().all(|&i| worded(i));
        // or its rule: drawn under each cell of the run's last row right of the stub (ruled_rows), the first such
        // rule from the top, under no such row of the two under it, the stub empty over that row, and no cell right
        // of the stub written as the values of its column under it are (shape)
        let last = run[run.len() - 1];
        let in_stub = |i: usize| of(i).cells.iter().any(|c| c.0 == first);
        // one text alone right of the stub: another under it in the same column, and the two head a group of rows each
        let alone = |i: usize| of(i).cells.len() == 1 && !in_stub(i) && !number(&of(i).cells[0].2);
        let named = |i: usize| {
            let told = told_of(of, i, &later, first);
            !told.is_empty() && told.iter().all(|(mine, theirs)| !theirs.contains(mine))
        };
        let rule_under = ruled[last] >= 2 && later.iter().take(2).all(|&j| ruled[j] < 2) && run[..run.len() - 1].iter().all(|&i| !in_stub(i) && ruled[i] < 2)
            && run.iter().all(|&i| named(i));
        // or the years of its columns: a row of the run whose cells right of the stub name years, two at least, or are
        // words, over numbers written otherwise, the stub empty over every other row of the run, or that row words
        // over numbers, under the years two of them at least, and not one a year with a digit in it: one
        // text across the columns is a row's value, and so are »7 years« and »6 years«
        let dated = |i: usize| {
            let c = right(i);
            c.iter().filter(|x| yeared(&x.2)).count() >= 2 && c.iter().all(|x| yeared(&x.2) || !number(&x.2))
        };
        let valued = |i: usize, k: usize| {
            let (c, years) = (right(i), right(k));
            c.len() < 2 || c.iter().all(|x| years.iter().any(|y| y.0 == x.0)) && c.iter().any(|x| x.2.chars().any(|d| d.is_ascii_digit()))
        };
        let years_over = run.iter().any(|&k| dated(k) && run.iter().all(|&i| i == k || !in_stub(i) || over_numbers && worded(i) && (i < k || !valued(i, k)))) && run.iter().all(|&i| named(i));
        // or words or years over numbers, column by column: under each cell right of the stub, two values at least, most
        // of them numbers, and none written as the cell is, the same text again aside (the head repeated further down).
        // The stub is empty over the numbers, or one row of the run is in the stub: with a rule under it and none under
        // the two rows below, or words over numbers, and no row of values under a row of years
        let digit = |t: &str| t.chars().find(|&d| unicode::isalnum(d)).is_some_and(|d| d.is_ascii_digit());
        let over_values = |c: &(usize, usize, String)| {
            let under: Vec<&String> = later.iter().flat_map(|&j| of(j).cells.iter().filter(|d| c.0 <= d.0 && d.0 < c.0 + c.1 && d.2.chars().any(unicode::isalnum)).map(|d| &d.2)).collect();
            under.len() >= 2 && 2 * under.iter().filter(|t| number(t) && !t.trim().ends_with('.')).count() > under.len() && under.iter().all(|t| *t == &c.2 || !number(t) && !digit(&c.2) || shape(t) != shape(&c.2))
        };
        let stubs = run.iter().filter(|&&i| in_stub(i)).count();
        // the last row of the run heads a group: one text alone, a row of values under it, and another text alone further
        // down in its column
        let grouped = |next: usize| alone(last) && said.get(next).is_some_and(|&j| in_stub(j) && right(j).iter().any(|c| number(&c.2) && !yeared(&c.2)))
            && said[next..].iter().any(|&j| alone(j) && of(j).cells[0].0 == of(last).cells[0].0 && of(j).cells[0].2 != of(last).cells[0].2);
        let by_column = run.iter().all(|&i| !right(i).is_empty() && right(i).iter().all(|c| (!number(&c.2) || yeared(&c.2)) && over_values(c)))
            && (stubs == 0 || stubs == 1 && run.iter().all(|&i| {
                !in_stub(i) || (over_numbers && worded(i) && right(i).len() >= 2 || ruled[i] > 0 && later.iter().take(2).all(|&j| ruled[j] == 0))
                    && !(run.iter().any(|&k| k < i && right(k).iter().all(|c| yeared(&c.2))) && right(i).iter().any(|c| !yeared(&c.2) && digit(&c.2)))
            }))
            && !grouped(p + n);
        if set_apart || words_over_numbers || rule_under || years_over || by_column {
            return run.to_vec();
        }
    }
    vec![]
}

/// What a section shows of itself, for the document to tell its headings by (headings): a paragraph of text, a list,
/// a region, a table or a code block (TEXT, LIST, VISUAL, TABLE, PRE; 0 anything else), its box on the grid, its
/// lines, how many letters and digits it has and how many of them are letters, capitals, small letters, bold,
/// underlined, italic and set in a link, the size, the looks and the colour of the style most of its letters are set in
/// (0 where none is drawn), of a paragraph of three lines at most its text, a line a line, whether the page's reading
/// took all of it for the page's running head (running, read_page), and whether its page is read from the right
/// (mirror).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Sect {
    pub kind: u8,
    pub box_: (i64, i64, i64, i64),
    pub lines: usize,
    pub said: usize,
    pub alpha: usize,
    pub upper: usize,
    pub lower: usize,
    pub bold: usize,
    pub underlined: usize,
    pub italic: usize,
    /// its letters and digits that stand in a link (inline_runs' targets)
    pub linked: usize,
    /// its letters and digits the file's own structure tree has under a heading (RawWord.tagged)
    pub tagged: usize,
    /// the level most of these have there, 0 where the tree gives none (tags::heading_content)
    pub level: u8,
    /// the largest size a word of its that has a letter is set in: a line of capitals set small with their first
    /// letters full size is as large as those, not as most of its letters (size)
    pub top: f64,
    pub size: f64,
    /// the size its letters are drawn in, not rounded to half a point: the mean over the letters whose size rounds to
    /// `size`, or to `top` where that is larger and the section is in capitals. 8.7 and 8.8 points are one size, though they round to 8.5 and 9
    pub drawn: f64,
    pub looks: i64,
    pub colour: (u32, u32, u32),
    pub text: String,
    pub running: bool,
    /// the page's running head or its footer, where the page's reading took all of it for the one or the other and
    /// all of its words repeat at the same place on other pages (repeats::mark)
    pub own: Option<Edge>,
    /// the page is read from the right (read_in_mirror): its text begins at the right edge
    pub mirror: bool,
    /// a table with a head row of its own (head_rows): a table that begins there, no part of one that runs on
    pub headed: bool,
    /// its lines run up or down the page set straight, turned a quarter either way: one of them is as high as the
    /// section is wide (line_height)
    pub across: bool,
    /// the glyphs without a character (U+FFFD) of a paragraph that cannot be read: it is a region (VISUAL), but text
    /// stands there, and a title over it is a head over text
    pub unread: usize,
    /// whether the lines of a paragraph of two lines or a few more are centred on each other (lines_centred)
    pub centred: Option<bool>,
}

/// The height of one of the section's lines: its height over its lines, or, where its lines run up or down the page,
/// its width over them. A date turned up the margin at the foot of each page is as high as its letters, not as long as
/// »2025.12«: measured along, the table above it stood within a line of it, and the page's footer was read as its text.
pub fn line_height(s: &Sect) -> f64 {
    let across = if s.across { s.box_.2 - s.box_.0 } else { s.box_.3 - s.box_.1 };
    (across as f64 / s.lines.max(1) as f64).max(1.0)
}

pub const TEXT: u8 = 1;
pub const LIST: u8 = 2;
pub const VISUAL: u8 = 3;
pub const TABLE: u8 = 4;
pub const PRE: u8 = 5;
/// An image: its box alone, so that a title over a picture has something under it (headings); none of the page's
/// text otherwise.
pub const IMAGE: u8 = 6;

/// A heading is short: this many lines at most.
pub const SHORT: usize = 3;
/// A title in bold type MUCH_LARGER than the document's text can have this many lines: the full name of a law.
const LONG_TITLE: usize = 8;
/// The foot of a page begins at this height, in thousandths of the page's height from the top.
const FOOT: i64 = 900;
/// A sentence has at least this many words.
const SENTENCE: usize = 10;
/// A line that ends with a colon and introduces the text below it has at least this many words.
const CLAUSE: usize = 4;
/// The gap between two lines of a paragraph is at most this part of a line's height.
const CLOSE: f64 = 0.5;
/// It is set larger than the text it heads by LARGER at least, and where it is no larger, it is told by its weight
/// or its line only if it is not set smaller than SMALLER of that text.
pub const LARGER: f64 = 1.05;
/// A document has running text if at least one in PROSE of its letters and digits is in it.
const PROSE: usize = 50;
/// Without running text on its pages to compare with, a title in ordinary type is this much larger than the document's text.
const MUCH_LARGER: f64 = 1.3;
const SMALLER: f64 = 0.9;
/// The text it heads has this many letters at least.
const SOME: usize = 10;
/// The text below a line in the style of a heading has this many letters at least: »None.«
const FEW: usize = 4;
/// The same height on two pages: within this much of the grid's 1000.
pub const SAME_HEIGHT: i64 = 25;
/// A style is a heading style, although running text has it too, if there are at least MOSTLY headings in it for each such text.
const MOSTLY: usize = 8;

/// The style of a document's headings: at least COMMON of them have it.
const COMMON: usize = 3;

/// A label or running head is at the same height on at least one in REPEATED of the pages that have its text, and on two other
/// pages at least.
const REPEATED: usize = 2;
/// The levels a heading can have, as HTML has six: a heading further down has the last.
const RANKS: usize = 6;

impl crate::apart::Wire for Sect {
    fn put(&self, out: &mut Vec<u8>) {
        self.kind.put(out);
        self.box_.put(out);
        (self.lines, self.said, self.alpha, self.upper).put(out);
        (self.lower, self.bold, self.underlined, self.italic).put(out);
        (self.size, self.looks, self.colour).put(out);
        self.drawn.put(out);
        self.text.put(out);
        self.running.put(out);
        self.mirror.put(out);
        self.headed.put(out);
        self.linked.put(out);
        (self.tagged, self.level).put(out);
        self.top.put(out);
        self.across.put(out);
        self.unread.put(out);
        self.centred.map_or(0u8, |c| 1 + c as u8).put(out);
        (match self.own { None => 0u8, Some(Edge::Header) => 1, Some(Edge::Footer) => 2 }).put(out);
    }
    fn get(input: &mut &[u8]) -> Self {
        let kind = u8::get(input);
        let box_ = <(i64, i64, i64, i64)>::get(input);
        let (lines, said, alpha, upper) = <(usize, usize, usize, usize)>::get(input);
        let (lower, bold, underlined, italic) = <(usize, usize, usize, usize)>::get(input);
        let (size, looks, colour) = <(f64, i64, (u32, u32, u32))>::get(input);
        let drawn = f64::get(input);
        let text = String::get(input);
        let (running, mirror) = (bool::get(input), bool::get(input));
        let headed = bool::get(input);
        let linked = usize::get(input);
        let (tagged, level) = <(usize, u8)>::get(input);
        let top = f64::get(input);
        let across = bool::get(input);
        let unread = usize::get(input);
        let centred = u8::get(input).checked_sub(1).map(|c| c == 1);
        let own = match u8::get(input) { 1 => Some(Edge::Header), 2 => Some(Edge::Footer), _ => None };
        Sect { kind, box_, lines, said, alpha, upper, lower, bold, underlined, italic, size, drawn, looks, colour, text, running, own, mirror, headed, linked, tagged, level, top, across, unread, centred }
    }
}

/// What the section with this body, of these boxes, shows of itself (Sect).
/// `box_` stands on the page set straight; `across`: its lines run up or down it (Sect.across).
pub fn shown(body: &[crate::writer::Item], visual: bool, box_: (i64, i64, i64, i64), boxes: &[crate::layout::Bx], across: bool) -> Sect {
    use crate::glyphs::{ITALIC, UNDERLINE};
    use crate::writer::Item;
    let strs = body.iter().filter(|x| matches!(x, Item::Str(_))).count();
    let kind = if visual {
        VISUAL
    } else if body.iter().any(|x| matches!(x, Item::Cells(_))) {
        TABLE
    } else if body.iter().any(|x| matches!(x, Item::Items(_))) {
        LIST
    } else if body.iter().any(|x| matches!(x, Item::Code(_))) {
        PRE
    } else if strs > 0 {
        TEXT
    } else {
        0
    };
    let headed = body.iter().any(|x| matches!(x, Item::Cells(c) if !c.heads.is_empty()));
    let mut s = Sect { kind, box_, lines: strs, headed, across, ..Default::default() };
    type Key = (String, Option<crate::records::F>, i64, Option<(u32, u32, u32)>);
    let mut styles: IndexMap<Key, i64> = IndexMap::default();
    let mut levels: IndexMap<u8, usize> = IndexMap::default();
    let mut drawn: Vec<(f64, i64)> = vec![];
    for x in boxes {
        for w in &x.r().words {
            let w = w.r();
            let Some(raw) = &w.raw else { continue };
            let raw = raw.r();
            // what is typed in a field of a form is no text of the document's: it heads nothing
            if raw.field.is_some() {
                continue;
            }
            // its largest letters: the sizes of its words that have a letter - a page's number set in the text's size
            // beside a name set small is no letter of the line's (»39 CP 2020 ANNUAL REPORT«)
            let worded = w.text.chars().any(unicode::isalpha);
            for (k, n) in raw.styles.iter().flatten() {
                *styles.entry(k.clone()).or_default() += n;
                if worded && *n > 0 {
                    s.top = s.top.max(k.1.map_or(0.0, |f| f.0));
                }
            }
            for (z, n) in raw.style.iter().filter_map(|style| style.get("font-size")).flatten() {
                if let Value::Float(z) = z {
                    drawn.push((z.0, *n));
                }
            }
            for (t, bits, target) in raw.inline.iter().flatten() {
                for c in t.chars().filter(|c| unicode::isalnum(*c)) {
                    s.said += 1;
                    s.linked += target.is_some() as usize;
                    s.tagged += raw.tagged.is_some() as usize;
                    if let Some(level) = raw.tagged {
                        *levels.entry(level).or_default() += 1;
                    }
                    s.alpha += unicode::isalpha(c) as usize;
                    s.upper += c.is_uppercase() as usize;
                    s.lower += c.is_lowercase() as usize;
                    s.bold += (bits & BOLD != 0) as usize;
                    s.underlined += (bits & UNDERLINE != 0) as usize;
                    s.italic += (bits & ITALIC != 0) as usize;
                }
            }
        }
    }
    s.level = crate::py::max_by_key(levels.iter(), |(_, n)| **n).map_or(0, |(level, _)| *level);
    let paragraph = strs > 0 && !body.iter().any(|x| matches!(x, Item::Cells(_) | Item::Items(_) | Item::Code(_)));
    if visual && paragraph {
        s.unread = boxes.iter().flat_map(|x| x.r().words.clone()).map(|w| w.r().text.chars().filter(|&c| c == '\u{fffd}').count()).sum();
    }
    // the style most of its letters are set in, as its class says it (font_of)
    if let Some(((_, size, looks, colour), _)) = crate::py::max_by_key(styles.iter(), |(_, n)| **n) {
        s.size = size.map_or(0.0, |f| f.0);
        s.looks = *looks;
        s.colour = colour.unwrap_or((0, 0, 0));
    }
    let rounded = if s.upper > 0 && s.lower == 0 { s.top.max(s.size) } else { s.size };
    drawn.retain(|(z, _)| crate::words::half_point(Some(*z)) == Some(rounded));
    let letters: i64 = drawn.iter().map(|(_, n)| n).sum();
    s.drawn = if letters > 0 { drawn.iter().map(|(z, n)| z * *n as f64).sum::<f64>() / letters as f64 } else { rounded };
    if kind == TEXT && strs <= LONG_TITLE {
        s.text = body.iter().filter_map(|x| if let Item::Str(t) = x { Some(plain(t)) } else { None }).collect::<Vec<_>>().join("\n");
    }
    if kind == TEXT && strs <= SHORT {
        s.centred = if across { None } else { lines_centred(boxes) };
    }
    s
}

/// Whether the lines of these boxes are centred on each other: Some(true) where they have the same middle and begin at
/// different places, Some(false) where they begin or end at the same place and the other ends differ. None: a single
/// line, lines of one length, or lines placed in another way.
fn lines_centred(boxes: &[crate::layout::Bx]) -> Option<bool> {
    // each line's place down the page, its two ends and its height
    let mut lines: Vec<(f64, f64, f64, f64)> = vec![];
    for b in boxes {
        for w in b.r().words.iter().map(|w| w.r()).filter(|w| !w.text.trim().is_empty()) {
            match lines.iter_mut().find(|l| (l.0 - w.y).abs() < l.3.max(w.lh) / 2.0) {
                Some(l) => *l = (l.0, l.1.min(w.x), l.2.max(w.r), l.3.max(w.lh)),
                None => lines.push((w.y, w.x, w.r, w.lh)),
            }
        }
    }
    if lines.len() < 2 {
        return None;
    }
    let height = lines.iter().map(|l| l.3).fold(0.0, f64::max);
    // how far apart the lines are, measured at the coordinate this returns for each
    let spread = |at: fn(&(f64, f64, f64, f64)) -> f64| {
        let (low, high) = lines.iter().map(at).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
        high - low
    };
    let (begin, middle, end) = (spread(|l| l.1), spread(|l| (l.1 + l.2) / 2.0), spread(|l| l.2));
    let same = height / 4.0;
    if middle <= same && begin > height {
        Some(true)
    } else if begin.min(end) <= same && begin.max(end) > height {
        Some(false)
    } else {
        None
    }
}

/// The round brackets, in Latin and in East Asian text.
const BRACKETS: [char; 4] = ['(', ')', '（', '）'];

/// The marks a quotation can end with.
const QUOTES: [char; 6] = ['"', '”', '“', '’', '»', '«'];

/// Whether a text is a whole sentence: it has at least SENTENCE words, half of them or more begin with a lowercase letter, and
/// it ends with a full stop or another mark that a title does not end with, also before a closing quotation mark. Without that
/// mark it has at least twice as many words, and three in four of them begin with a lowercase letter.
fn whole_sentence(t: &str) -> bool {
    let words = t.split_whitespace().count();
    let lower = t.split_whitespace().filter(|w| w.starts_with(char::is_lowercase)).count();
    let end = t.trim_end().trim_end_matches(QUOTES);
    words >= SENTENCE && 2 * lower >= words && end.ends_with(['.', ';', ',', ':', '—']) || words >= 2 * SENTENCE && 4 * lower >= 3 * words
}

/// Whether a text can be a title. It is not one if it:
///
/// - is a whole sentence (whole_sentence).
/// - begins with a word of two or more lowercase letters, like a line that continues the one before it.
/// - begins with a check box.
/// - is a web address that begins with "www.".
/// - stands in brackets as a whole: it is a note to the title above it, such as "(in thousands)". In a text that is read from
///   the right the first bracket can be the closing one.
fn titled(t: &str) -> bool {
    let words = t.split_whitespace().count();
    let first = t.split_whitespace().next().unwrap_or("");
    !whole_sentence(t) && !(first.chars().count() > 1 && first.chars().all(char::is_lowercase)) && !first.starts_with(['☐', '☑', '☒'])
        && !(words == 1 && first.to_lowercase().starts_with("www."))
        && !(t.trim().starts_with(BRACKETS) && t.trim().ends_with(BRACKETS) && t.matches(BRACKETS).count() == 2)
}

/// The headings among a document's sections, each with its level in the document, from 1, the highest, to RANKS
/// (levels::levels): for every page, for every section, the level or None.
///
/// A heading is a short paragraph (SHORT lines at most) set apart from the document's text, that stands over what it
/// heads, and that is told by where it stands more than by how it looks - the looks alone are as often a cell, a
/// running head, a label or a caption. Its first line has no tab in it, except after a number, or a word and a
/// number, before its title (aired), and it is one of four (a mark must hold, and what a document shows as a whole -
/// what its pages repeat - tells more than the one section under a line):
///
/// The document's text is that of its paragraphs. Where the document has no running text - no paragraph of more than
/// SHORT lines, no list, no code block - its paragraphs and tables are measured together too, and that size is used
/// where it is smaller: the paragraphs of a page of tables may be little more than its titles, and the titles would be
/// measured against themselves. A head over text must then be LARGER than that size, bold or not: bold text in the size
/// of the tables may be a label, an option or a word such as »Note:«.
///
///   - A head over text. The section under it - the next one in the reading order that shares some of its width and
///     begins no higher - is a paragraph, a list or a code block of SOME letters, set no smaller than the size most of
///     the document's letters are set in, and it is set apart from that text: LARGER, or in capitals, or - not set
///     smaller than SMALLER of it - all bold or all underlined, where that text is not (all: nine in ten of its letters
///     and digits). A line that is neither bold, underlined nor in capitals is LARGER than the running text of the
///     document too: a plain paragraph in the size of the text is no head over a table's title or a note set smaller.
///     It stands alone: no section in its look (size, weight, slant, ink) begins beside it on its first
///     line - a row of cells, of names, of labels - unless each of them heads running text of its own, a paragraph of
///     more than SHORT lines or a list, and stands over it as a whole (over_whole): the heads of a folder's columns,
///     where a row of names over their addresses heads none, nor do the two ends of a running head over a page's two
///     columns.
///   - The page's title: the text set largest on the page - larger than all its other text, its tables' too, but its
///     running head and footer (edges) - and LARGER than the document's text, with something under it, an image too,
///     from which it stands apart as a head over text does. A size stands apart from text: a line that is neither bold,
///     underlined nor in capitals is larger than the running text the document has, its paragraphs of more than SHORT
///     lines and its lists - on a page of tables the one sentence over a table is its largest text and no title. And it
///     heads something: running text, a table or a figure - a picture or a short line under it, a subtitle or a date,
///     is enough only where no running text is read before it on the page, on a cover or at the page's top: under the
///     page's text it is a quotation over a photo or a name over a title (»First Financial doesn't seem like a bank
///     …«). A slide's title over a picture or a lone bullet, a statement's over its table.
///   - A head over a table or a figure, in a style the document vouches for: one in which a head over text stands
///     somewhere in the document, and in which it sets no running text. It is set apart from the document's text and
///     from the table's, and stands over the table as a whole (over_whole) - a table that begins there, with a head row
///     of its own (Sect.headed): a part of a table that runs on has none, and the bold line over it is the table's own
///     row, a group's label the table's reading left out (»Debt Summary:« under the column heads, »CURRENT ASSETS«).
///   - A heading directly above another heading, also where that one has fewer than SOME letters (»NOTE 6. GOODWILL AND
///     INTANGIBLE ASSETS« over »Goodwill«). It is larger than that heading, or bold where that heading is not. Or it
///     looks the same: at least as large, as bold and in the same colour, and it is bold, underlined or in capitals
///     (»PART II« over »ITEM 5. MARKET FOR REGISTRANT'S COMMON EQUITY«). A link in blue over a black heading does not look
///     the same (»Table of Contents«). A line that looks the same is not a heading where the distance to that heading is
///     more than twice the distance to the text above it (the last line of a paragraph, set in bold type), or where its
///     text is not that of a title (titled).
///
/// And where the file says of itself what its headings are (the file's own tags may be heard, as long as the other
/// signals keep their weight), a section it tags as a heading - nine in ten of its letters and digits under an H or H1
/// to H6 of its structure tree (tags::heading_content) - is one where its look sets it apart from the document's text,
/// whatever stands under it: another heading, the cells of a form, a picture, a head beside it (»1.7. Virtuelle møder
/// som alternativ til udvalgsmøder« over »1.7.1. Generelt«, »Part G - Suspension of FEHB« in its grey band). The tag
/// stands in for where the section stands, never for how it looks: a writer tags paragraphs of running text as headings
/// too - of 130 sections tagged so that the four ways had not marked, each looked at on its page, 83 were headings and
/// 38 were not, most of them whole paragraphs set as the text is. And the file is heard only where its tags have shown
/// themselves: most of the sections it tags as headings are headings by the four ways. A form whose every bold sentence
/// is tagged as a heading is not heard (16 of its 51 tagged sections are headings by the page). As a word against a
/// heading the tags say nothing: a paragraph's tag (P) stands on headings set bold by hand, a table's cell (TD) on
/// every section of a page laid out in a table, a list's item (LBody) on a heading numbered as a list is, and what is
/// marked as the page's own (Artifact) on a statement's title set in the page's head.
///
/// And a link is no head over what stands under it: a section that is a link, all of it (nine in ten of its letters and
/// digits), points to where something stands - »Table of Contents« over every page of a 10-K, a web address on a line
/// of its own, »Gå til Familieretshuset.dk«, the parts of a report's index. It is no head over text, none over a table
/// or a figure and none over a heading. The page's title is told by its size, not by where it stands, and stays one
/// where it links to the page's own place on the web (»5.8: Naming Molecular (Covalent) Compounds«). A heading set
/// smaller that is itself a link is lost with the links (»1st Readings Policy Summary Presentation«): where a link
/// leads is not read.
///
/// And it is no small line in the page's head (can a line close to the page's head, be a heading at all, whether or not
/// it is known as the running head?): where nothing but short lines begins over it on the page, it is set smaller than
/// the text under it and than the document's text, and stands apart from the text under it by a line of its, it is the
/// page's own - a running head, a tab at the page's edge, the name of the journal - also on a page cut from its
/// document, which has no other pages to show its running head by (»12 CHAKRABORTY & SARKAR«, »LABORATORY CORPORATION
/// OF AMERICA« over the page's title). Its size is that of its largest letters: capitals set small after a first letter
/// of the text's size are a heading's (»15. ANALYSING THE FLOW«). A small label right over the title it belongs to has
/// no air under it and is not asked (»KPI #11«). And where the document sets a head over text in the line's style down
/// a page, under the page's head, the line is one of those headings that begins its page. A running head set as large
/// as the text is not told so: 13 of 20 looked at were, and so were 41 headings that begin their page.
///
/// And it is no item of a list: a line with a bullet before it on its line - a mark that only says an item begins,
/// which the page's reading left a section of its own, the nearest thing before the line - is the item, however it is
/// set: the first level of a slide's bullets over its second, »● Sales and Operating Income (Loss) –« over the item's
/// own text. A sign that is no bullet says nothing: the »§« set large before a law's title.
///
/// And it is no running head: its text does not stand at the same height on two other pages - but, for the page's
/// title, on pages that are this page shown again, the section under it the same there in its place and its letters, as
/// a deck's agenda slide before each of its parts (»Overblik«, margins knows the same): a label that each page repeats
/// over the same value is none (»Adresse professionnelle :«). What the page's reading takes for its running head
/// (Sect.running, read_page) heads none of the page's text where a heading in a style ranked over its own stands under
/// it on the page - the page's own title - and is no title, no head over a table and none over a heading at all.
///     A page cut from its document has no other pages to show its running head by: »HALLIBURTON COMPANY | NOTES TO
///     CONSOLIDATED FINANCIAL STATEMENTS« over »NOTE 6. RECEIVABLES …«, the link »Table of Contents« over »Patents and
///     Licenses«. Where it stands is not enough, nor where stream writes it: a page's title is as often written after
///     its text, or first over wide air, and the headings under it are its own, set smaller - »DIRECTORS' STATUTORY
///     REPORT« over »Directors' Meetings«.
///
/// Measured on 167 pages of 144 test documents looked at as images (353 headings that are sections of their own, 571
/// sections that look like one and are none): a head over text marks 198 headings and 38 sections that are none (a
/// running head on a page cut from its document, a cell, a form's question, a table's title), against 174 and 153 for
/// »larger than the body« and 224 and 154 for »bold, underlined or capitals, and short«; of 60 marked sections on other
/// pages, 54 were headings. A colour or a fill of its own adds as many wrong marks as headings, and is not asked.
/// Measured again on the same pages: the other three and the two exceptions mark 34 headings more and 6 sections that
/// are none; any one of »larger than the body«, »in a style marked elsewhere« or »over a table« alone marks as many
/// sections that are none as headings. Of 1,074 heads over a table or a figure in a vouched style, each looked at on
/// its page, 938 were headings and 120 none; over a table with a head row of its own 546 and 21, over one without 334
/// and 86 - the table's own row labels. Ranked by size, weight, capitals, underline and slant, 112 of 118 pairs of
/// marked headings of two levels in one document stood in the right order; by size and weight alone a document has few
/// ranks, so the levels are found from more than these (levels).
pub fn headings(pages: &[Vec<Option<Sect>>], edges: &[Vec<Option<Edge>>], outline: &[crate::outline::Entry]) -> Vec<Vec<Option<usize>>> {
    let grey = |c: (u32, u32, u32)| c.0.max(c.1).max(c.2) - c.0.min(c.1).min(c.2) <= 5;
    let ink = |c: (u32, u32, u32)| if grey(c) { None } else { Some(c) };
    let wholly = |n: usize, s: &Sect| s.said > 0 && 10 * n >= 9 * s.said;
    let caps = |s: &Sect| s.upper >= 2 && 20 * s.lower <= s.upper + s.lower && 2 * (s.upper + s.lower) >= s.said;
    let half = |z: f64| (2.0 * z).round() as i64;
    let sect = |p: usize, i: usize| pages[p][i].as_ref().unwrap();
    // the size most of the document's letters are set in
    let most = |kinds: &[u8]| -> f64 {
        let mut sizes: IndexMap<(i64, i64), usize> = IndexMap::default();
        for s in pages.iter().flatten().flatten().filter(|s| kinds.contains(&s.kind) && s.size > 0.0) {
            *sizes.entry((half(s.size), s.looks)).or_default() += s.said;
        }
        crate::py::max_by_key(sizes.iter(), |(_, n)| **n).map_or(0.0, |((z, _), _)| *z as f64 / 2.0)
    };
    let paragraphs = most(&[TEXT]);
    // running text: a paragraph of more than SHORT lines, a list, a code block; and the size most of the document's
    // running text is set in
    let long = |t: &Sect| t.kind == LIST || t.kind == PRE || t.kind == TEXT && t.lines > SHORT;
    let mut running_sizes: IndexMap<i64, usize> = IndexMap::default();
    for s in pages.iter().flatten().flatten().filter(|s| s.size > 0.0 && long(s)) {
        *running_sizes.entry(half(s.size)).or_default() += s.said;
    }
    // two notes in 50 pages of tables are not the document's running text
    let said: usize = pages.iter().flatten().flatten().map(|s| s.said).sum();
    let enough = PROSE * running_sizes.values().sum::<usize>() >= said;
    let prose = crate::py::max_by_key(running_sizes.iter(), |(_, n)| **n).filter(|_| enough).map_or(0.0, |(z, _)| *z as f64 / 2.0);
    // the paragraphs of a document without running text may be little more than its titles, and a title would be measured
    // against itself: paragraphs and tables are measured together, and that size is used where it is smaller
    let with_tables = if prose <= 0.0 { most(&[TEXT, TABLE]) } else { paragraphs };
    let by_tables = with_tables < paragraphs;
    let body = if by_tables { with_tables } else { paragraphs };
    // a title of more lines than other headings have: in bold type much larger than the text
    let long_title = |s: &Sect| s.kind == TEXT && s.lines > SHORT && s.lines <= LONG_TITLE && prose > 0.0 && s.size >= MUCH_LARGER * body.max(prose) && wholly(s.bold, s);
    let runs_on = |t: &Sect| long(t) && !long_title(t);
    // where a short paragraph's text stands, page by page
    let mut places: crate::maps::HashMap<String, Vec<(usize, usize)>> = Default::default();
    for (p, secs) in pages.iter().enumerate() {
        for (i, s) in secs.iter().enumerate() {
            let Some(s) = s.as_ref().filter(|s| s.kind == TEXT && s.lines <= SHORT) else { continue };
            let k = unnumbered(&s.text);
            if k.chars().count() >= 3 {
                places.entry(k).or_default().push((p, i));
            }
        }
    }
    let wide = |a: &Sect, b: &Sect| a.box_.2.min(b.box_.2) - a.box_.0.max(b.box_.0) > 0;
    // a line in brackets, all of it: a note to the title above it, such as "(in thousands)"
    let bracketed = |s: &Sect| s.kind == TEXT && s.lines == 1 && {
        let x = s.text.trim();
        x.starts_with(['(', '（', '[']) && x.find([')', '）', ']']).is_some_and(|k| x[k..].chars().count() == 1)
    };
    // a date, a code or a reference: after its section number it has at least five digits, more digits than letters, and either no word,
    // "PCT/US2001/012345", or two numbers next to each other in a line not much larger than the text, "May 8, 2024". "2012"
    // and "2013 versus 2012" can be headings
    let coded = |s: &Sect| {
        let text = s.text.split('\t').filter(|x| !number_part(x)).collect::<Vec<_>>().join(" ");
        let text = text.trim();
        let text = text.split_once(' ').filter(|(first, _)| crate::tables::section_number(first).is_some()).map_or(text, |(_, rest)| rest);
        let (digits, letters) = text.chars().fold((0, 0), |(d, l), c| (d + c.is_numeric() as usize, l + c.is_alphabetic() as usize));
        let word = |w: &str| w.chars().count() > 3 || w.chars().count() > 1 && w.chars().any(char::is_lowercase);
        let next_to_each_other = || {
            let gaps: Vec<&str> = text.split(|c: char| c.is_numeric()).collect();
            gaps.len() > 2 && gaps[1..gaps.len() - 1].iter().any(|g| !g.is_empty() && g.chars().all(|c| c == ',' || c.is_whitespace()))
        };
        digits > 4 && digits > letters
            && (!text.split(|c: char| !c.is_alphabetic()).any(word) || s.size < MUCH_LARGER * body && next_to_each_other())
    };
    // the last line of a sentence begins with a word in lowercase letters and ends with a full stop: "maintenance payments."
    let rest = |s: &Sect| s.text.trim_end().ends_with('.') && !s.text.trim_end().ends_with("..")
        && s.text.split_whitespace().next().is_some_and(|w| w.chars().count() > 1 && w.trim_end_matches('.').chars().all(char::is_lowercase));
    // a line in the size of the text that ends with a slash goes on in the next line: "Postnummer og postdistrikt /" above
    // "Postal code and district", the name of one field in two languages
    let half_line = |s: &Sect| s.size < LARGER * body && s.text.trim_end().ends_with('/');
    // a sentence in large type beside or within the text, such as a quotation: the title of a law has no full stop at its end
    let quoted = |s: &Sect| whole_sentence(&s.text) && s.text.trim_end().trim_end_matches(QUOTES).ends_with('.');
    // the number of a paragraph alone, "I.3.3", is no heading, and neither is a line in brackets
    let short = |s: &Sect| s.kind == TEXT && s.size > 0.0 && s.said >= 2 && s.alpha > 0 && (s.lines <= SHORT || long_title(s) && !quoted(s)) && !bracketed(s) && !coded(s) && !rest(s) && !half_line(s)
        && !crate::tables::section_number(&s.text).is_some_and(|ns| ns.len() > 1);
    // a link (at least nine in ten of its letters) or a web address: it is not a heading because of what is below it
    let address = |t: &str| !t.contains(char::is_whitespace) && (t.contains("://") || t.contains('@') || t.starts_with("www."));
    let linked = |s: &Sect| wholly(s.linked, s) || address(s.text.trim());
    // the section under it, an image too where any
    let under = |p: usize, i: usize, any: bool| -> Option<usize> {
        let (secs, s) = (&pages[p], sect(p, i));
        // the number of a paragraph alone, "1.", "(1)" or "I.3.3": its text is a section of its own
        let alone = |t: &Sect| t.kind == TEXT && t.lines == 1 && {
            let x = t.text.trim();
            x.strip_prefix('(').and_then(|x| x.strip_suffix(')')).or(x.strip_suffix('.')).is_some_and(|n| (1..=2).contains(&n.len()) && n.chars().all(|c| c.is_ascii_digit()))
                || crate::tables::section_number(x).is_some_and(|ns| ns.len() > 1)
        };
        // the next section, not in bold, right below it and so far indented that it begins to the right of a short heading: "Fonts"
        let indented = |j: usize| j == i + 1 && s.lines == 1 && {
            let t = sect(p, j);
            let (right, below) = (if s.mirror { s.box_.0 - t.box_.2 } else { t.box_.0 - s.box_.2 }, t.box_.1 - s.box_.3);
            t.lines > 1 && t.kind != IMAGE && !boldly(t) && right >= 0 && right as f64 <= 2.0 * line_height(s) && below >= -1 && below as f64 <= 1.5 * line_height(s)
        };
        let is = |j: usize| secs[j].as_ref().is_some_and(|t| (any || t.kind != IMAGE) && (wide(t, s) || indented(j)) && !alone(t));
        (i + 1..secs.len()).find(|&j| is(j) && sect(p, j).box_.1 >= s.box_.1)
            .or_else(|| crate::py::min_by_key((0..secs.len()).filter(|&j| j != i && is(j) && sect(p, j).box_.1 >= s.box_.3 - 1), |&j| sect(p, j).box_.1))
    };
    // the date below a title, in the same style as the title: "DECEMBER 31, 2006, 2005 AND 2004"
    let dated = |s: &Sect, t: &Sect| t.kind == TEXT && t.lines == 1 && half(t.size) == half(s.size) && t.looks == s.looks && coded(t);
    // the section under it, below a line in brackets or a date
    let past_note = |p: usize, i: usize| under(p, i, false).and_then(|j| if bracketed(sect(p, j)) || dated(sect(p, i), sect(p, j)) { under(p, j, false) } else { Some(j) });
    let weighty = |s: &Sect| boldly(s) || wholly(s.underlined, s) || caps(s) && capital_word(&s.text);
    // the size of its largest letters, if it is in capitals: small capitals are set smaller than the text around them, and so is
    // most of the line (»II.6 RESPONSABILITÉ«)
    let set = |s: &Sect| if caps(s) { s.size.max(s.top) } else { s.size };
    // it can be a heading above text that is set a little smaller than the document's: »Abstract«, »REFERENCES«. A line in
    // capitals that ends with a full stop and is not bold can be the last one of a reference: »NAACL.«
    let over_smaller = |s: &Sect| weighty(s) && titled(&s.text) && (boldly(s) || !s.text.trim_end().ends_with('.'));
    // set apart from the section under it
    let apart = |s: &Sect, t: &Sect| {
        let sized = t.size > 0.0;
        sized && s.size >= LARGER * t.size
            || caps(s) && capital_word(&s.text) && !caps(t)
            || !(sized && set(s) < SMALLER * t.size)
                && (boldly(s) && !(t.looks & BOLD != 0 || wholly(t.bold, t)) || wholly(s.underlined, s) && !wholly(t.underlined, t))
    };
    // set larger than the document's text. A size stands apart from text: a line that is neither bold, underlined nor
    // in capitals is larger than the running text the document has - on a page of tables the one sentence over a table
    // is its largest text, with no running text to compare it with (»The following table explains each field in this display.«) - unless it
    // is MUCH_LARGER than the text of the tables (»Jahresbilanz zum 31. Dezember 2024«)
    let larger = |s: &Sect| body > 0.0 && s.size >= LARGER * body && (weighty(s) || prose > 0.0 && s.size >= LARGER * prose 
        || s.size >= MUCH_LARGER * body && titled(&s.text) && !s.text.trim_end().ends_with([':', '：', '.', '。', ',', ';']));
    // set apart from the document's text: larger, or by its weight where it is not set smaller than SMALLER of it
    let apart_body = |s: &Sect| larger(s) || body > 0.0 && set(s) >= SMALLER * body && weighty(s);
    let line = line_height;
    // the sections in its look beside it on its first line
    let beside = |p: usize, i: usize| -> Vec<usize> {
        let s = sect(p, i);
        (0..pages[p].len()).filter(|&j| j != i && pages[p][j].as_ref().is_some_and(|u| {
            u.size > 0.0 && !wide(u, s) && ((u.box_.1 - s.box_.1).abs() as f64) <= 0.5 * line(s) && half(u.size) == half(s.size)
                && u.looks == s.looks && ink(u.colour) == ink(s.colour)
        })).collect()
    };
    // its text at its height on two other pages - for the page's title (again), pages that are not this page shown again
    let repeats = |p: usize, i: usize, again: bool| -> bool {
        let s = sect(p, i);
        let k = unnumbered(&s.text);
        if k.chars().count() < 3 {
            return false;
        }
        let next = |q: usize, j: usize| under(q, j, true).map(|u| (sect(q, u).box_, sect(q, u).said));
        let same = |a: Option<((i64, i64, i64, i64), usize)>, b: Option<((i64, i64, i64, i64), usize)>| match (a, b) {
            (Some((x, n)), Some((y, m))) => n == m && [x.0 - y.0, x.1 - y.1, x.2 - y.2, x.3 - y.3].iter().all(|d| d.abs() <= SAME_HEIGHT),
            _ => false,
        };
        let mine = next(p, i);
        let others: crate::maps::HashSet<usize> = places.get(&k).into_iter().flatten()
            .filter(|&&(q, j)| q != p && (sect(q, j).box_.1 - s.box_.1).abs() <= SAME_HEIGHT && !(again && same(mine, next(q, j)))).map(|&(q, _)| q).collect();
        // a heading that many sections of a document have, such as "Treatment", stands at any height, and by chance at the same one
        // on some of its pages. A text that ends with a colon is a label, such as "Adresse professionnelle :"
        let on: crate::maps::HashSet<usize> = places.get(&k).into_iter().flatten().map(|&(q, _)| q).collect();
        others.len() >= 2 && (s.text.trim_end().ends_with([':', '：']) || REPEATED * (others.len() + 1) >= on.len())
    };
    // it is an item of a list: the section nearest before it on its first line - left of it, right of it on a page read
    // from the right - is a bullet alone, a mark that only says an item begins (plain_bullet), which the page's reading
    // left a section of its own
    let item = |p: usize, i: usize| -> bool {
        let s = sect(p, i);
        // what stands on its first line: any section that reaches into it, a paragraph of the column before it too -
        // the dash of that column's list is no bullet of a heading beside the column (»Autres immobilisations
        // corporelles«)
        let (top, foot) = (s.box_.1 as f64, s.box_.1 as f64 + line(s));
        let on_line = |u: &Sect| (u.box_.1 as f64) < foot && u.box_.3 as f64 > top;
        let before = |u: &Sect| if s.mirror { u.box_.0 >= s.box_.2 - 1 } else { u.box_.2 <= s.box_.0 + 1 };
        let near = |j: &usize| if s.mirror { -sect(p, *j).box_.0 } else { sect(p, *j).box_.2 };
        crate::py::max_by_key((0..pages[p].len()).filter(|&j| j != i && pages[p][j].as_ref().is_some_and(|u| u.kind != IMAGE && before(u) && on_line(u))), near)
            .is_some_and(|j| {
                let u = sect(p, j);
                let middle = (u.box_.1 + u.box_.3) as f64 / 2.0;
                u.kind == TEXT && u.lines == 1 && top <= middle && middle <= foot && crate::write::plain_bullet(u.text.trim())
            })
    };
    // it stands in the page's head: nothing but short lines begins over it on the page
    let in_head = |p: usize, i: usize| -> bool {
        let s = sect(p, i);
        let over = |u: &Sect| u.box_.1 < s.box_.1 && [TEXT, LIST, TABLE, PRE].contains(&u.kind);
        !(0..pages[p].len()).any(|j| j != i && edges[p][j].is_none() && pages[p][j].as_ref().is_some_and(|u| over(u) && !(u.kind == TEXT && u.lines <= SHORT)))
    };
    // a line among others: it stands as close to the line above it and the line below it as the lines of a text to each other,
    // and it is not bold, underlined or larger than the text, such as the entry "PPRC" of an index, or code follows, such as after a command in
    // bold type
    let among = |p: usize, i: usize| -> bool {
        let s = sect(p, i);
        if s.across || s.lines != 1 {
            return false;
        }
        let near = |gap: i64| gap >= -1 && gap as f64 <= CLOSE * line_height(s);
        let next_to = |above: bool| pages[p].iter().enumerate().filter(|&(j, _)| j != i).filter_map(|(_, u)| u.as_ref())
            .find(|u| u.kind != IMAGE && wide(u, s) && near(if above { s.box_.1 - u.box_.3 } else { u.box_.1 - s.box_.3 }));
        let (Some(above), Some(below)) = (next_to(true), next_to(false)) else { return false };
        below.kind == PRE || !boldly(s) && !wholly(s.underlined, s) && s.size < LARGER * body.max(prose) && !caps(above)
    };
    // the caption of a figure, such as "Figure 3.4: Medication for psychosomatic symptoms": a word and a number right below
    // an image or a figure higher than a few lines, and at least half a line further from the section below it
    let below_figure = |p: usize, i: usize| -> bool {
        let s = sect(p, i);
        let number = s.text.trim_start().trim_start_matches(char::is_alphabetic).trim_start_matches([' ', '.', '\u{a0}']).starts_with(|c: char| c.is_ascii_digit());
        if s.size >= LARGER * body || !crate::levels::word_and_number(&s.text) || !number {
            return false;
        }
        let above = crate::py::max_by_key((0..pages[p].len()).filter(|&j| j != i && pages[p][j].as_ref().is_some_and(|u| wide(u, s) && u.box_.1 < s.box_.1)), |&j| sect(p, j).box_.3);
        let Some(u) = above.map(|j| sect(p, j)).filter(|u| [IMAGE, VISUAL].contains(&u.kind) && (u.box_.3 - u.box_.1) as f64 > SHORT as f64 * line(s)) else { return false };
        let gap = (s.box_.1 - u.box_.3) as f64;
        gap >= -1.0 && gap <= line(s) && under(p, i, false).is_some_and(|j| (sect(p, j).box_.1 - s.box_.3) as f64 >= gap + CLOSE * line(s))
    };
    // a paragraph begins beside it on its own line and goes on below it: it is that paragraph's first words, such as "FIG. 3:"
    // before the text of the caption
    let begins_text = |p: usize, i: usize| -> bool {
        let s = sect(p, i);
        !s.across && s.lines == 1 && pages[p].iter().enumerate().any(|(j, u)| j != i && u.as_ref().is_some_and(|u| {
            u.kind == TEXT && u.lines > 1 && wide(u, s) && ((u.box_.1 - s.box_.1).abs() as f64) <= 0.5 * line(s)
                && s.size < LARGER * u.size && !(boldly(s) && boldly(u))
                && if s.mirror { u.box_.0 < s.box_.0 } else { u.box_.2 > s.box_.2 }
        }))
    };
    // it is the last line of the paragraph above it: the paragraph does not end with a full stop or a colon, and
    // the line is as close to it as the lines of a paragraph are to each other and ends with a full stop, a comma, a semicolon or a
    // closing bracket without an opening one in the line, such as "(summary data)." and "“Consultant”)", or begins with a lowercase letter
    let last_line = |p: usize, i: usize| -> bool {
        let s = sect(p, i);
        let x = s.text.trim();
        let opened = x.matches(['(', '（']).count() < x.matches([')', '）']).count();
        let ends = x.ends_with(['.', ',', ';']) || opened && x.ends_with([')', '）']) || x.starts_with(char::is_lowercase);
        !s.across && s.lines == 1 && ends && !numbered_line(x) && !crate::levels::word_and_number(x) && pages[p].iter().enumerate().any(|(j, u)| j != i && u.as_ref().is_some_and(|u| {
            let gap = (s.box_.1 - u.box_.3) as f64;
            [TEXT, LIST].contains(&u.kind) && u.lines > 1 && u.alpha >= SOME && u.size < LARGER * body && s.size < LARGER * u.size && wide(u, s)
                && u.box_.2 - u.box_.0 > s.box_.2 - s.box_.0 && gap >= -2.0 && gap <= CLOSE * line(s)
                && !u.text.trim_end().trim_end_matches(['"', '”', '’', '»', ')', ']']).ends_with(['.', ':', ';', '!', '?', '。', '：', '；', '…'])
        }))
    };
    // it heads text, but for what the page's head and the document's styles say of it
    let heads = |p: usize, i: usize| -> bool {
        let Some(s) = pages[p][i].as_ref().filter(|s| short(s)) else { return false };
        let Some(t) = under(p, i, false).filter(|&j| !bracketed(sect(p, j)) && !dated(s, sect(p, j)) || bracketed(sect(p, j)) && sect(p, j).alpha >= SOME).or_else(|| past_note(p, i)).map(|j| sect(p, j)) else { return false };
        // measured against that smaller size, its weight alone is not enough: it is set larger too
        let set_apart = if by_tables { weighty(s) && s.size >= LARGER * body || s.size >= LARGER * paragraphs } else { weighty(s) || s.size >= LARGER * prose.max(body) };
        // a sentence set a little larger than the text below it is text: "The following table explains each field on this display."
        // A line with a colon at its end is one if it has CLAUSE words: "The following display appears:", but not "Related Courses:"
        let end = s.text.trim_end();
        let sentence = !weighty(s) && s.size < MUCH_LARGER * body && (end.ends_with(['.', '。']) || end.ends_with([':', '：']) && end.split_whitespace().count() >= CLAUSE);
        // text, or a paragraph of text that cannot be read
        // a few letters are enough below a number and a title in bold type: "None." below "Item 9. Changes in and ..."
        let numbered = numbered_line(&s.text) || crate::levels::word_and_number(&s.text) && s.text.split_whitespace().count() > 2;
        let some = if boldly(s) && numbered { FEW } else { SOME };
        ([TEXT, LIST, PRE].contains(&t.kind) && t.alpha >= some || t.unread >= SOME) && !(t.size > 0.0 && body > 0.0 && t.size < body && !(over_smaller(s) && runs_on(t) && t.size >= SMALLER * body))
            && apart(s, t) && set_apart && !sentence && !among(p, i) && !below_figure(p, i) && !begins_text(p, i) && !last_line(p, i) && !aired(&s.text) && !repeats(p, i, false) && !item(p, i) && !linked(s)
    };
    let style = |s: &Sect| (half(s.size), s.looks, ink(s.colour), boldly(s), caps(s));
    // the styles the document sets a head over text in down a page, under the page's head
    let mut shown: crate::maps::HashSet<_> = Default::default();
    for (p, secs) in pages.iter().enumerate() {
        for i in 0..secs.len() {
            if secs[i].is_some() && !in_head(p, i) && heads(p, i) {
                shown.insert(style(sect(p, i)));
            }
        }
    }
    // it is a small line in the page's head: its largest letters are set smaller than SMALLER of the text under it and
    // of the document's text - a line in the text's own size over a subheading set larger is not small (»VERMERK ÜBER
    // DIE PRÜFUNG DES KONZERNABSCHLUSSES UND DES KONZERNLAGEBERICHTS« over »Prüfungsurteile«) - and a line of the text
    // under it of air or more lies between the two: a heading in small capitals stands right over its text (»OFFICE
    // FURNITURE«). And the document sets no head over text in its style down a page: where it does, the line is one of
    // them that begins its page
    let small_head = |p: usize, i: usize| -> bool {
        let s = sect(p, i);
        if !in_head(p, i) || shown.contains(&style(s)) {
            return false;
        }
        let Some(t) = under(p, i, false).map(|j| sect(p, j)) else { return false };
        let text = if t.size > 0.0 { t.size } else { body };
        text > 0.0 && s.top < SMALLER * text && s.top < SMALLER * body && (t.box_.1 - s.box_.3) as f64 >= line(t)
    };
    // it heads text: all of a head over text but what stands beside it
    let heads_text = |p: usize, i: usize| -> bool { heads(p, i) && !small_head(p, i) };
    // it stands over what it heads as a whole: from the edge its lines begin at - the left one, the right one on a page
    // read from the right - or centred on it, within its own line's height on the grid. Over a table, a head over some
    // of its columns is the table's own, a group head the table's reading left out (»Years ended December 31« over the
    // years); over a column of text, the far end of a running head stands at the column's other edge (»2014 Form 10-K«)
    let over_whole = |s: &Sect, t: &Sect| {
        let begins = if s.mirror { s.box_.2 as f64 >= t.box_.2 as f64 - line(s) } else { s.box_.0 as f64 <= t.box_.0 as f64 + line(s) };
        begins || ((s.box_.0 + s.box_.2 - t.box_.0 - t.box_.2).abs() as f64) <= 2.0 * line(s)
    };
    // text beside it on its first line, and the section below reaches below both: it is the label of a row
    let label = |p: usize, i: usize| pages[p].iter().flatten().any(|u| {
        let s = sect(p, i);
        u.kind == TEXT && !wide(u, s) && ((u.box_.1 - s.box_.1).abs() as f64) <= 0.5 * line(s) && under(p, i, false).is_some_and(|j| wide(u, sect(p, j)))
    });
    let over_text = |p: usize, i: usize| -> bool {
        if !heads_text(p, i) || label(p, i) {
            return false;
        }
        let row = beside(p, i);
        if row.is_empty() {
            return true;
        }
        // each of the row heads running text of its own, and stands over it as a whole
        let mine = under(p, i, false);
        // or a paragraph of at least two lines that ends with a full stop
        let sentence = |t: &Sect| t.kind == TEXT && t.lines > 1 && t.text.trim_end().ends_with(['.', '。']) && t.text.split_whitespace().count() >= SENTENCE;
        let whole = |h: usize, t: Option<usize>| t.is_some_and(|t| (runs_on(sect(p, t)) || sentence(sect(p, t))) && over_whole(sect(p, h), sect(p, t)));
        whole(i, mine) && row.iter().all(|&j| heads_text(p, j) && under(p, j, false) != mine && whole(j, under(p, j, false)))
    };
    let mut found: Vec<(usize, usize)> = vec![];
    let mut vouched: crate::maps::HashSet<_> = Default::default();
    for (p, secs) in pages.iter().enumerate() {
        for i in 0..secs.len() {
            if over_text(p, i) {
                found.push((p, i));
                vouched.insert(style(sect(p, i)));
            }
        }
    }
    // the styles that at least COMMON headings above text have that are not a word and a number, such as "Table 1. Scheme funding"
    let named: crate::maps::HashSet<_> = {
        let mut counts: crate::maps::HashMap<_, usize> = Default::default();
        for s in found.iter().map(|&(p, i)| sect(p, i)).filter(|s| !crate::levels::word_and_number(&s.text)) {
            *counts.entry(style(s)).or_insert(0) += 1;
        }
        counts.into_iter().filter(|(_, n)| *n >= COMMON).map(|(its, _)| its).collect()
    };
    // a style the document sets running text in vouches for nothing
    for s in pages.iter().flatten().flatten().filter(|s| s.size > 0.0 && runs_on(s)) {
        vouched.remove(&style(s));
    }
    // it can be a heading. A letter in brackets and a title, »(c)<tab>Impairment«, can be one in the style of a heading above
    // text in the document
    let can = |p: usize, i: usize| pages[p][i].as_ref().is_some_and(|s| short(s) && (!aired(&s.text) || lettered_title(&s.text) && boldly(s) && vouched.contains(&style(s))))
        && edges[p][i].is_none() && !item(p, i) && !small_head(p, i) && !below_figure(p, i) && !begins_text(p, i) && !last_line(p, i);
    // and it does not stand apart at the top of the page, where a running head does
    let own = |p: usize, i: usize| can(p, i) && !sect(p, i).running;
    // nothing in the same style is beside it, or what is beside it is the title of another column of the page: the style is that of a
    // heading above text in the document, and each of them stands above a section of its own that reaches below none of the
    // others
    let alone = |p: usize, i: usize| -> bool {
        let row = beside(p, i);
        if row.is_empty() {
            return true;
        }
        // an amount, »27,8 G$«, and an author with the mark of a note, »Jane Doe∗«, are no titles
        let t = sect(p, i).text.trim();
        if !titled(t) || sect(p, i).alpha < 4 || !numbered_line(t) && !t.starts_with(|c: char| c.is_alphabetic() || "(（§»“\"".contains(c)) || t.ends_with(['∗', '†', '‡', '*']) {
            return false;
        }
        let whole = |h: usize| under(p, h, false).filter(|&t| over_whole(sect(p, h), sect(p, t)));
        let Some(mine) = whole(i) else { return false };
        // or both are bold and much larger than the document's text, such as the titles of two pages shown side by side
        let much_larger = body > 0.0 && sect(p, i).size >= MUCH_LARGER * body && boldly(sect(p, i));
        (vouched.contains(&style(sect(p, i))) || much_larger) && row.iter().all(|&j| !wide(sect(p, j), sect(p, mine)) && whole(j).is_some_and(|t| t != mine && !wide(sect(p, i), sect(p, t))))
    };
    // the styles of the titles directly above a table or a figure that do not begin with a word and a number: at least COMMON of them
    let unnumbered: crate::maps::HashSet<_> = {
        let mut counts: crate::maps::HashMap<_, usize> = Default::default();
        for (p, secs) in pages.iter().enumerate() {
            for s in (0..secs.len()).filter(|&i| own(p, i) && under(p, i, false).is_some_and(|j| [TABLE, VISUAL].contains(&sect(p, j).kind))).map(|i| sect(p, i)) {
                if vouched.contains(&style(s)) && !crate::levels::word_and_number(&s.text) {
                    *counts.entry(style(s)).or_insert(0) += 1;
                }
            }
        }
        counts.into_iter().filter(|(_, n)| *n >= COMMON).map(|(its, _)| its).collect()
    };
    // a head over a table or a figure. `headed`: the table must have a header row
    let over_table = |p: usize, i: usize, headed: bool| -> bool {
        let s = sect(p, i);
        if headed && !apart_body(s) || linked(s) {
            return false;
        }
        // a line in brackets below it is a note to the title: »(Points d'indemnité par jour de retard)«
        let note = |j: usize| { let u = sect(p, j); u.kind == TEXT && u.lines <= SHORT && u.alpha > 0 && u.text.trim_start().starts_with(['(', '（']) };
        let Some(t) = under(p, i, false).and_then(|j| if note(j) { under(p, j, false) } else { Some(j) }).map(|j| sect(p, j)) else { return false };
        // the title of a table or a figure, set smaller than the document's text: »Table 1. Scheme funding«. It is a heading if other
        // tables or figures have titles in the same style without a word and a number: »SCOPE 1 AND 2 EMISSIONS«
        if s.size < body && !(vouched.contains(&style(s)) && unnumbered.contains(&style(s))) && crate::levels::word_and_number(&s.text) && s.text.split_whitespace().count() > 2
            && !s.text.split_whitespace().nth(1).is_some_and(|w| w.len() >= 4 && w.chars().all(|c| c.is_ascii_digit())) {
            return false;
        }
        (t.kind == TABLE && (t.headed || !headed) && apart(s, t) && (over_whole(s, t) || !headed && (weighty(s) && s.size >= LARGER * t.size || numbered_line(&s.text))) || t.kind == VISUAL && (t.size <= 0.0 || apart(s, t)))
            && alone(p, i) && !repeats(p, i, false)
    };
    let mut marked: crate::maps::HashSet<(usize, usize)> = found.iter().copied().collect();
    for (p, secs) in pages.iter().enumerate() {
        for i in 0..secs.len() {
            if marked.contains(&(p, i)) || !can(p, i) {
                continue;
            }
            let s = sect(p, i);
            // the page's title: also where a running head stands, if it is bold or in capitals: underlined
            // alone it is a link there (»Table of Contents«)
            let title = || {
                if !larger(s) || s.running && !(boldly(s) || caps(s)) {
                    return false;
                }
                // a sentence set in the largest type of a page of tables: »The following is a reconciliation of additions to
                // property, plant and equipment to total capital expenditures:«
                if !weighty(s) && s.text.trim_end().ends_with([':', '：', '.', '。', ',', ';']) {
                    return false;
                }
                if secs.iter().enumerate().any(|(j, u)| j != i && edges[p][j].is_none() && u.as_ref().is_some_and(|u| [TEXT, LIST, TABLE].contains(&u.kind) && u.alpha > 0 && u.size >= s.size
                    // after a heading of the same size it can still be a title, but not beside it in the page's head: »2020 No. 124 | LOCAL GOVERNMENT, ENGLAND |
                    // The Local Government (Structural Changes) ... Regulations 2020«
                    && !(j < i && (u.box_.3 <= s.box_.1 + 1 || u.box_.1 >= s.box_.3 - 1 || !in_head(p, i)) && half(u.size) == half(s.size) && short(u) && (weighty(u) || marked.contains(&(p, j)))))) {
                    return false;
                }
                if whole_sentence(&s.text) && !numbered_line(&s.text) {
                    return false;
                }
                let Some(t) = under(p, i, true).map(|j| sect(p, j)) else { return false };
                // a line at the edge of the page with nothing but the page's number below it
                if s.running && t.kind == TEXT && t.lines == 1 && t.alpha == 0 && t.box_.1 >= FOOT {
                    return false;
                }
                // it heads something: running text, a table or a figure. A picture or a short line under it - a
                // subtitle, a date - is enough where no running text is read before it on the page, on a cover or at
                // the page's top: under the page's text it is a quotation over a photo, a name over a title
                // The title of a table or a figure below it, "Table 11. Prompts for the files", belongs to that table
                let caption = weighty(s) && t.kind == TEXT && t.lines <= SHORT && crate::levels::word_and_number(&t.text)
                    && under(p, i, true).and_then(|j| under(p, j, true)).is_some_and(|j| [VISUAL, TABLE, IMAGE].contains(&sect(p, j).kind));
                let heads = [VISUAL, TABLE].contains(&t.kind) || runs_on(t) || caption;
                if !heads && (0..i).any(|j| edges[p][j].is_none() && secs[j].as_ref().is_some_and(|u| runs_on(u))) {
                    return false;
                }
                // the title of a form can begin to the right of the table's left edge: it is much larger, with no text above it
                let first = s.size >= MUCH_LARGER * t.size && !secs.iter().enumerate().any(|(j, u)| j != i && u.as_ref().is_some_and(|u| u.alpha > 0 && u.box_.1 < s.box_.1));
                (t.kind != TABLE || over_whole(s, t) || first) && (t.kind == IMAGE || t.kind == VISUAL || t.size <= 0.0 || apart(s, t)) && !repeats(p, i, true)
            };
            if title() || own(p, i) && (vouched.contains(&style(sect(p, i))) && over_table(p, i, true) || heads_text(p, i) && alone(p, i)) {
                found.push((p, i));
                marked.insert((p, i));
            }
        }
    }
    // the styles of running text. A style that headings have is not one because one of them is as long as a paragraph
    let prose_styles: crate::maps::HashSet<_> = {
        let mut texts: crate::maps::HashMap<_, usize> = Default::default();
        for s in pages.iter().flatten().flatten().filter(|s| s.size > 0.0 && runs_on(s)) {
            *texts.entry(style(s)).or_insert(0) += 1;
        }
        let mut heads: crate::maps::HashMap<_, usize> = Default::default();
        for &(p, i) in &found {
            *heads.entry(style(sect(p, i))).or_insert(0) += 1;
        }
        texts.into_iter().filter(|(its, n)| MOSTLY * n > heads.get(its).copied().unwrap_or(0)).map(|(its, _)| its).collect()
    };
    // headings that are found from the headings found before them: each step of the loop goes through the document, and the
    // loop ends when none of them finds another. The steps run first with the visual features alone, and then with the headings
    // tagged in the file too, if more than half of those have been found already
    for heard in [false, true] {
        if heard {
            // the sections the file tags as headings, and whether its tags have shown themselves: most of them stand
            // on what the page shows as a heading
            let told: Vec<(usize, usize)> = (0..pages.len()).flat_map(|p| (0..pages[p].len()).map(move |i| (p, i)))
                .filter(|&(p, i)| pages[p][i].as_ref().is_some_and(|s| wholly(s.tagged, s))).collect();
            if 2 * told.iter().filter(|k| marked.contains(*k)).count() <= told.len() {
                break;
            }
            for &(p, i) in &told {
                if !marked.contains(&(p, i)) && own(p, i) && apart_body(sect(p, i)) && !linked(sect(p, i)) && !repeats(p, i, false) {
                    found.push((p, i));
                    marked.insert((p, i));
                }
            }
        }
        loop {
            let before = found.len();
            for (p, secs) in pages.iter().enumerate() {
                for i in 0..secs.len() {
                    if marked.contains(&(p, i)) || !own(p, i) || !apart_body(sect(p, i)) || linked(sect(p, i)) {
                        continue;
                    }
                    let s = sect(p, i);
                    let Some(j) = past_note(p, i).filter(|&j| marked.contains(&(p, j))) else { continue };
                    let t = sect(p, j);
                    // A sentence in ordinary type is the page's introduction, not a heading: "This chapter describes the structure of the Group."
                    let introduction = !weighty(s) && s.text.split_whitespace().count() >= SENTENCE && s.text.trim_end().ends_with(['.', '。']);
                    let outranks = !introduction && (s.size >= LARGER * t.size || half(s.size) >= half(t.size) && boldly(s) && !wholly(t.bold, t));
                    // Or it looks like that heading: at least as large, bold if that heading is bold, in the same colour (all greys count as one), and
                    // bold, underlined or in capitals. The distance to that heading is at most twice the distance to the
                    // text above it: otherwise it may be the last line of a paragraph, set in bold type. A line above it that is
                    // larger, or a line's height away, and looks like a heading itself is not such a paragraph
                    let alike = half(s.size) >= half(t.size) && weighty(s) && titled(&s.text) && boldly(s) == wholly(t.bold, t) && ink(s.colour) == ink(t.colour)
                        && !(0..secs.len()).any(|k| k != i && !marked.contains(&(p, k)) && edges[p][k].is_none() && secs[k].as_ref().is_some_and(|u| {
                            u.kind != IMAGE && wide(u, s) && !(short(u) && weighty(u) && (u.size >= LARGER * s.size || (s.box_.1 - u.box_.3) as f64 >= line(s))) && u.box_.1 < s.box_.1 && 2 * (s.box_.1 - u.box_.3).max(0) < t.box_.1 - s.box_.3
                        }));
                    // or the heading below it has no number, or begins a numbering of its own: »(1)« below »1.«
                    let numbered = s.size >= SMALLER * t.size && weighty(s) && titled(&s.text) && numbered_line(&s.text)
                        && t.text.split_whitespace().next().is_some_and(|w| begins_numbering(w) || !w.contains(|c: char| c.is_ascii_digit()))
                        && t.text.split_whitespace().next() != s.text.split_whitespace().next();
                    // or both look the same and are numbered in different ways: "VIII. Capital market" above "3. Amounts outstanding"
                    let first_digit = |u: &Sect| u.text.split_whitespace().next().is_some_and(|w| w.contains(|c: char| c.is_ascii_digit()));
                    let chapter = larger(s) && style(s) == style(t) && numbered_line(&s.text) && numbered_line(&t.text) && !first_digit(s) && first_digit(t);
                    if (outranks || alike || numbered || chapter) && !(body > 0.0 && t.size < body && !((weighty(s) || larger(s)) && (if caps(s) { set(t) } else { t.size }) >= SMALLER * body)) && alone(p, i) && !repeats(p, i, false) {
                        found.push((p, i));
                        marked.insert((p, i));
                    }
                }
            }
            // a subtitle: larger than the document's text, bold, underlined or in capitals, directly below a heading that is
            // larger, and above a table, a figure or running text (»Safer Routes to School« under »Minutes«). A line in brackets
            // is a note to the title, such as »(in thousands)«
            for (p, secs) in pages.iter().enumerate() {
                for i in 1..secs.len() {
                    if marked.contains(&(p, i)) || !own(p, i) {
                        continue;
                    }
                    let s = sect(p, i);
                    if !larger(s) || !weighty(s) || linked(s) || !titled(&s.text) || s.text.trim_start().starts_with(['(', '（']) {
                        continue;
                    }
                    let title = (0..i).rev().find(|&j| secs[j].is_some()).filter(|&j| marked.contains(&(p, j))).map(|j| sect(p, j));
                    let below = under(p, i, true).map(|j| sect(p, j));
                    if title.is_some_and(|t| t.size >= LARGER * s.size && t.box_.3 <= s.box_.1 && wide(t, s)) && below.is_some_and(|t| [TABLE, VISUAL].contains(&t.kind) || runs_on(t))
                        && alone(p, i) && !repeats(p, i, false) {
                        found.push((p, i));
                        marked.insert((p, i));
                    }
                }
            }
            // a line set apart from the text, or a line of its own without a number or a colon, above a figure or a table, with or
            // without a header row. Its style is that
            // of a heading above another one of the page (»Balance as at 31 March 2024« below »Balance as at 31 March 2025«) or of a
            // heading above text in the document, or the line begins with a number (»1 SUBMITTED BY«). A style that running text
            // is set in does not count. A line that ends with a comma is part of a column heading: »Years Ending December 31,«
            for (p, secs) in pages.iter().enumerate() {
                let styles: crate::maps::HashSet<_> = (0..secs.len())
                    .filter(|&i| marked.contains(&(p, i)) && past_note(p, i).is_some_and(|j| [TABLE, VISUAL].contains(&sect(p, j).kind)))
                    .map(|i| style(sect(p, i))).collect();
                for i in 0..secs.len() {
                    if marked.contains(&(p, i)) || !own(p, i) {
                        continue;
                    }
                    let (s, its) = (sect(p, i), style(sect(p, i)));
                    // right on the rows of a table without a header row, below a table as wide as that one with a header row: it is a
                    // row of a table that was divided
                    let near = |a: i64, b: i64| ((a - b).abs() as f64) <= line(s);
                    let between = (0..i).rev().find(|&j| secs[j].is_some()).map(|j| sect(p, j)).zip(under(p, i, false).map(|j| sect(p, j)))
                        .is_some_and(|(a, b)| a.kind == TABLE && b.kind == TABLE && a.headed && !b.headed && (b.box_.1 - s.box_.3) as f64 <= 0.5 * line(s) && near(a.box_.0, b.box_.0) && near(a.box_.2, b.box_.2));
                    if label(p, i) || between {
                        continue;
                    }
                    if (apart_body(s) || s.lines == 1 && !numbered_line(&s.text) && !s.text.trim_end().ends_with([':', '：'])) && titled(&s.text) && !s.text.trim_end().ends_with(',') && !prose_styles.contains(&its)
                        && (styles.contains(&its) || vouched.contains(&its) || numbered_line(&s.text)) && over_table(p, i, false) {
                        found.push((p, i));
                        marked.insert((p, i));
                    }
                }
            }
            // in the style of a heading above text in the document, and below it is a passage of a few letters (»None.« below
            // »Item 1B. Unresolved Staff Comments«) or is set smaller than the document's text, such as a list of references. If the
            // line below is neither a sentence nor running text, the heading begins with a number, or it is bold and much larger than
            // the document's text, such as the title above a picture with the names of its parts
            for (p, secs) in pages.iter().enumerate() {
                for i in 0..secs.len() {
                    if marked.contains(&(p, i)) || !own(p, i) {
                        continue;
                    }
                    let (s, its) = (sect(p, i), style(sect(p, i)));
                    if !apart_body(s) || !titled(&s.text) || s.text.trim_end().ends_with(',') || prose_styles.contains(&its) || !vouched.contains(&its) || linked(s) {
                        continue;
                    }
                    let much_larger = s.size >= MUCH_LARGER * body && boldly(s);
                    // right above an image as wide as the heading or wider: "SALES BY REGION" above its charts
                    let above_image = weighty(s) && named.contains(&its) && !s.text.trim_end().ends_with(['.', '。', ':', '：']) && !crate::levels::word_and_number(&s.text) && under(p, i, true).map(|j| sect(p, j)).is_some_and(|t| {
                        t.kind == IMAGE && t.box_.2 - t.box_.0 >= s.box_.2 - s.box_.0 && over_whole(s, t) && (t.box_.1 - s.box_.3) as f64 <= 2.0 * line(s)
                    });
                    if above_image && !label(p, i) && alone(p, i) && !repeats(p, i, false) {
                        found.push((p, i));
                        marked.insert((p, i));
                        continue;
                    }
                    let Some(t) = under(p, i, much_larger).map(|j| sect(p, j)).filter(|t| [TEXT, LIST, PRE].contains(&t.kind) || much_larger) else { continue };
                    let sentence = t.text.trim_end().ends_with(['.', '。'])
                        || t.text.trim_end().ends_with([':', '：']) && t.text.split_whitespace().count() >= SENTENCE;
                    // a line between the heading and its table or chart: "U.S. customary units to International System of Units"
                    let above_table = t.kind == TEXT && t.lines == 1 && under(p, i, false).and_then(|j| under(p, j, false)).is_some_and(|j| [TABLE, VISUAL].contains(&sect(p, j).kind));
                    // the name of a field in a form: "Full name:" below "Information about parent 1"
                    let field = larger(s) && boldly(s) && t.text.trim_end().ends_with([':', '：']);
                    if (much_larger && (t.size <= 0.0 || apart(s, t)) || t.alpha >= FEW && !weighty(t) && apart(s, t) && (runs_on(t) || sentence || above_table || field || numbered_line(&s.text))) && !label(p, i) && alone(p, i) && !repeats(p, i, false) {
                        found.push((p, i));
                        marked.insert((p, i));
                    }
                }
            }
            // its number is the one before or after that of a heading in its style: "6.1 Absolute Maximum Ratings" before "6.2 ESD
            // Ratings". A larger one can stand above another heading of about its size: "36. Financial instruments" above "1. Policy"
            let number = |p: usize, i: usize| crate::levels::number_of(&sect(p, i).text, None, None);
            let numbered: crate::maps::HashSet<_> = found.iter().filter_map(|&(p, i)| number(p, i).map(|n| (style(sect(p, i)), n))).collect();
            for (p, secs) in pages.iter().enumerate() {
                for i in 0..secs.len() {
                    if marked.contains(&(p, i)) || !own(p, i) {
                        continue;
                    }
                    let (s, its) = (sect(p, i), style(sect(p, i)));
                    let next_to = || number(p, i).is_some_and(|(form, values)| [1, -1].iter().any(|d| {
                        let mut other = values.clone();
                        let last = other.len() - 1;
                        let Some(v) = other[last].checked_add_signed(*d) else { return false };
                        other[last] = v;
                        numbered.contains(&(its, (form, other)))
                    }));
                    if (weighty(s) || larger(s)) && titled(&s.text) && !s.text.trim_end().ends_with(',') && !prose_styles.contains(&its) && !linked(s)
                        && under(p, i, false).is_some_and(|j| larger(s) && marked.contains(&(p, j)) || apart(s, sect(p, j))) && next_to() && !label(p, i) && alone(p, i) && !repeats(p, i, false) {
                        found.push((p, i));
                        marked.insert((p, i));
                    }
                }
            }
            // a heading at the bottom of a page or a column, whose text should be on the next one: it has the style of a heading above
            // text in the document, and nothing but a running footer, if anything, below it. It begins with a number, or it stands below
            // running text, at that text's left edge, no further from it than another heading in its style from the text above
            // that heading: a footer stands further away
            let above = |p: usize, i: usize| (0..pages[p].len()).filter(|&j| j != i && edges[p][j].is_none() && pages[p][j].as_ref().is_some_and(|u| {
                wide(u, sect(p, i)) && u.box_.1 < sect(p, i).box_.1
            })).max_by_key(|&j| sect(p, j).box_.3);
            // the page's last line, away from the text above it at the bottom of the page
            let foot = |p: usize, j: usize| {
                let u = sect(p, j);
                u.running || edges[p][j].is_some() || u.kind == TEXT && u.lines == 1 && u.box_.1 >= FOOT && under(p, j, true).is_none()
                    && above(p, j).is_none_or(|k| (u.box_.1 - sect(p, k).box_.3) as f64 >= line(u))
            };
            // the styles that are underlined, and the ones that are not: a footer can be underlined where no heading is
            let lines_under: crate::maps::HashSet<_> = found.iter().map(|&(p, i)| (style(sect(p, i)), wholly(sect(p, i).underlined, sect(p, i)))).collect();
            let mut distances: crate::maps::HashMap<_, i64> = Default::default();
            // how many headings of a style begin with a number, and how many do not
            let mut numbers: crate::maps::HashMap<_, (usize, usize)> = Default::default();
            for &(p, i) in &found {
                let n = numbers.entry(style(sect(p, i))).or_insert((0, 0));
                if numbered_line(&sect(p, i).text) { n.0 += 1 } else { n.1 += 1 }
                if let Some(u) = above(p, i).map(|j| sect(p, j)).filter(|u| runs_on(u)) {
                    let d = distances.entry(style(sect(p, i))).or_insert(0);
                    *d = (*d).max(sect(p, i).box_.1 - u.box_.3);
                }
            }
            for (p, secs) in pages.iter().enumerate() {
                for i in 0..secs.len() {
                    if marked.contains(&(p, i)) || !own(p, i) || under(p, i, true).is_some_and(|j| !foot(p, j)) {
                        continue;
                    }
                    let (s, its) = (sect(p, i), style(sect(p, i)));
                    let digits = s.text.chars().filter(char::is_ascii_digit).count();
                    let follows = || digits < s.alpha && !s.text.trim_start().starts_with(['(', '（']) && !label(p, i) && above(p, i).map(|j| sect(p, j)).is_some_and(|u| {
                        [TEXT, LIST, PRE].contains(&u.kind) && (!weighty(u) || numbered_line(&u.text)) && over_whole(s, u) && numbers.get(&its).is_none_or(|n| n.0 <= n.1)
                            && (s.box_.1 - u.box_.3) as f64 <= distances.get(&its).map_or(2.0 * line(s), |&d| d as f64 + 0.5 * line(s))
                    });
                    if weighty(s) && titled(&s.text) && !s.text.trim_end().ends_with(',') && !prose_styles.contains(&its) && vouched.contains(&its)
                        && (numbered_line(&s.text) || lines_under.contains(&(its, wholly(s.underlined, s))) && follows())
                        && !linked(s) && alone(p, i) && !repeats(p, i, false) {
                        found.push((p, i));
                        marked.insert((p, i));
                    }
                }
            }
            if found.len() == before {
                break;
            }
        }
    }
    found.sort();
    let found: Vec<(usize, usize, (i64, bool))> = found.into_iter().map(|(p, i)| (p, i, (-half(sect(p, i).size), !boldly(sect(p, i))))).collect();
    // a running head heads none of the page's text where a heading in a style ranked over its own stands under it
    let outranked: Vec<bool> = found.iter().map(|&(p, i, k)| {
        let s = pages[p][i].as_ref().unwrap();
        s.running && found.iter().any(|&(q, j, l)| q == p && l < k && pages[q][j].as_ref().unwrap().box_.1 >= s.box_.3)
    }).collect();
    let found: Vec<(usize, usize, (i64, bool))> = found.into_iter().zip(outranked).filter(|(_, o)| !o).map(|(f, _)| f).collect();
    let found: Vec<(usize, usize)> = found.into_iter().map(|(p, i, _)| (p, i)).collect();
    let mut out: Vec<Vec<Option<usize>>> = pages.iter().map(|secs| vec![None; secs.len()]).collect();
    for (&(p, i), level) in found.iter().zip(crate::levels::levels(pages, &found, outline)) {
        out[p][i] = Some(level.min(RANKS));
    }
    out
}

/// A running head is set in about the same size on each page: the smaller at SAME_SIZE of the larger at least (the page
/// numbers of an appendix set a point smaller, 9 against 10 pt).
pub const SAME_SIZE: f64 = 0.8;

/// The marks a note to the text begins with, the mark it explains (not »§«, which begins a law's paragraph).
const NOTE_MARKS: [char; 5] = ['*', '†', '‡', '⁎', '∗'];

/// A text that begins with a note's mark (NOTE_MARKS, alone or in a bracket) or a note's number in a bracket (»(1)«,
/// »(a)«): a note to the text, the mark's explanation, and no part of the page's own (margins).
pub fn note(text: &str) -> bool {
    let start = text.trim_start().trim_start_matches(['(', '[']).trim_start();
    let numbered = text.trim_start().strip_prefix('(').and_then(|t| t.split_once(')'))
        .is_some_and(|(n, _)| (1..=2).contains(&n.chars().count()) && n.chars().all(|c| c.is_alphanumeric()));
    start.starts_with(NOTE_MARKS) || numbered
}

/// What each section of a PDF is taken to be (print::Mark), told from what the sections show (Sect) over the whole
/// document, before it is printed: the page's running heads and footers (margins), and of the rest the headings with
/// their levels (headings), for which the PDF's outline is one source. For every page, for every section, its Mark or None.
pub fn marks(pages: &[crate::print::Page], outline: &[crate::outline::Entry]) -> Vec<Vec<Option<crate::print::Mark>>> {
    use crate::print::Mark;
    let shown: Vec<Vec<Option<Sect>>> = pages.iter().map(|p| p.sections.iter().map(|s| s.2.clone()).collect()).collect();
    let edges = margins(&shown);
    let heads = headings(&shown, &edges, outline);
    edges.iter().zip(&heads).map(|(es, hs)| es.iter().zip(hs).map(|(e, h)| match (e, h) {
        (Some(Edge::Header), _) => Some(Mark::Header),
        (Some(Edge::Footer), _) => Some(Mark::Footer),
        (None, Some(n)) => Some(Mark::Heading(*n)),
        (None, None) => None,
    }).collect()).collect()
}

/// Where a section stands at the page's edge, taken to be the page's own and not its text (margins): its running
/// head over the text, data-header, or its footer under it, data-footer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Header,
    Footer,
}

/// The running heads and footers among a document's sections: for every page, for every section, its Edge or None (the
/// page's running head and footer are told as an attribute, a presumption and no verdict, as a heading is).
///
/// A page's running head is what stands over its text and goes on from page to page, where the text does not: a short
/// paragraph (SHORT lines at most) that stands over all of the page's text but the running head, a line of its own of
/// air between them at least - and under a part of the running head, nearer to it than to the text - and whose text -
/// its numbers set apart by air left out (unnumbered), the page's number - stands in about the same size (SAME_SIZE) at
/// the same height (SAME_HEIGHT, its top) on two other pages of the document, as their running head too, over text that
/// is not the same: the page's text nearest to it does not stand in the same place with as many letters there. A
/// section's title set large where the section begins is no running head where the running head over the section's
/// other pages says the same (»Notes«, »Companies of the Nestlé Group, joint arrangements and associates«). A page's
/// number alone, a number of digits or of the small roman numerals, is the same text on each page. The footer is the
/// same upside down: under all the page's text, at the same height by its foot. An image is none of the page's text: a
/// logo over the running head does not hold it down, nor does a region without words: the logo drawn beside the page
/// number at the foot of a page. A section that is both, alone on its page, is the one of the half it stands in. A
/// paragraph that begins with a note's mark (NOTE_MARKS, alone or in a bracket) or a note's number in a bracket (»(1)«,
/// »(a)«) is a note to the text, the mark's explanation, and no part of the page's own: »(1) La transaction reste
/// soumise …« under four pages of a report.
///
/// What repeats close to the text is the text's: a line chart's labels on the pages of its kind, set under its axis and
/// beside its lines (»15-19 år | 20-29 år | …«), and a table's unit right over the table under the running head (»In
/// millions of CHF«). And what repeats with the text under it is a page shown again: a deck's agenda slide before each
/// of its parts (»Det skal vi igennem«). A note under a table that each of nine pages sets in the same place is the
/// table's (»(*) Chỉ số cân bằng …«): where it stands does not tell it from a footer - the page numbers of a 10-K stand
/// as near under the text, as far from the page's foot - its mark does.
///
/// And a short paragraph that the page's reading took for its running head or its footer, as all of its words repeat at
/// the same place on other pages (Sect.own, repeats::mark), is that where nothing of the page's text stands right under
/// it (over a footer), within a line of air, in the stretch it stands in: the date and »Side 2 af 6« beside the first
/// lines of a letter's text. A chart's number with the chart's title right under it is the chart's, also where the
/// number goes up with the pages: »Chart 4«, »Chart 5« and »Chart 6« on three pages one after the other. And as above,
/// it stands nearer to the rest of the running head (the footer) than to the page's text: the place and the date an
/// auditor's report is signed at, »Raleigh, North Carolina / June 9, 2025«, the same on three pages, stands a line
/// under the signature and two lines over the page's number.
pub fn margins(pages: &[Vec<Option<Sect>>]) -> Vec<Vec<Option<Edge>>> {
    // a region without words is none of the page's text, as an image is
    let pages: Vec<Vec<Option<Sect>>> = pages.iter()
        .map(|secs| secs.iter().map(|s| s.clone().filter(|s| s.kind != IMAGE && !(s.kind == VISUAL && s.text.trim().is_empty()))).collect()).collect();
    let pages = &pages[..];
    // the key each short paragraph is known by from page to page, None where it has none
    let key = |s: &Sect| -> Option<String> {
        if s.kind != TEXT || s.lines > SHORT || s.text.trim().is_empty() || note(&s.text) {
            return None;
        }
        let k = unnumbered(&s.text);
        let numeral = |x: &str| {
            let x = x.trim();
            x.chars().any(|c| c.is_ascii_digit()) || !x.is_empty() && x.chars().all(|c| "ivxIVX".contains(c))
        };
        if k.is_empty() {
            s.text.split('\t').any(numeral).then_some(k)
        } else {
            (k.chars().count() >= 3).then_some(k)
        }
    };
    // two sections are set in about the same size
    let like = |a: &Sect, b: &Sect| a.size.min(b.size) >= SAME_SIZE * a.size.max(b.size);
    let keys: Vec<Vec<Option<String>>> = pages.iter().map(|secs| secs.iter().map(|s| s.as_ref().and_then(key)).collect()).collect();
    let mut by_key: crate::maps::HashMap<&str, Vec<(usize, usize)>> = Default::default();
    for (p, ks) in keys.iter().enumerate() {
        for (i, k) in ks.iter().enumerate() {
            if let Some(k) = k {
                by_key.entry(k.as_str()).or_default().push((p, i));
            }
        }
    }
    // two pages' text nearest to the edge is the same: as many letters and digits, in the same place
    let same = |a: Option<((i64, i64, i64, i64), usize)>, b: Option<((i64, i64, i64, i64), usize)>| match (a, b) {
        (Some((x, n)), Some((y, m))) => n == m && [x.0 - y.0, x.1 - y.1, x.2 - y.2, x.3 - y.3].iter().all(|d| d.abs() <= SAME_HEIGHT),
        _ => false,
    };
    // [over the text, under it]: what is still taken to be the page's own, until nothing more falls away
    let mut on: [Vec<Vec<bool>>; 2] = [0, 1].map(|_| keys.iter().map(|ks| ks.iter().map(|k| k.is_some()).collect()).collect());
    loop {
        let mut changed = false;
        for e in 0..2 {
            // the page's text nearest to the edge: where it stands and how many letters and digits it has
            let first: Vec<Option<((i64, i64, i64, i64), usize)>> = pages.iter().enumerate().map(|(p, secs)| {
                let text = secs.iter().enumerate().filter_map(|(j, u)| u.as_ref().filter(|_| !on[e][p][j]));
                if e == 0 { text.min_by_key(|u| u.box_.1) } else { text.max_by_key(|u| u.box_.3) }.map(|u| (u.box_, u.said))
            }).collect();
            for (p, secs) in pages.iter().enumerate() {
                for (i, s) in secs.iter().enumerate() {
                    if !on[e][p][i] {
                        continue;
                    }
                    let s = s.as_ref().unwrap();
                    // the page's text stands under it (over it), a line of its own of air between them at least: the
                    // rest is the page's own too
                    let line = line_height(s) as i64;
                    let apart = |u: &Sect| if e == 0 { u.box_.1 >= s.box_.3 + line } else { u.box_.3 <= s.box_.1 - line };
                    let mut held = secs.iter().enumerate().any(|(j, u)| j != i && u.as_ref().is_some_and(|u| !apart(u) && !on[e][p][j]));
                    // under a running head (over a footer) it stands nearer to it than to the page's text
                    let air = |u: &Sect| if e == 0 { u.box_.1 - s.box_.3 } else { s.box_.1 - u.box_.3 };
                    let back = |u: &Sect| if e == 0 { s.box_.1 - u.box_.3 } else { u.box_.1 - s.box_.3 };
                    let (mut own, mut text) = (None::<i64>, None::<i64>);
                    for (j, u) in secs.iter().enumerate() {
                        let Some(u) = u.as_ref().filter(|_| j != i) else { continue };
                        if on[e][p][j] && back(u) >= 0 {
                            own = Some(own.map_or(back(u), |a| a.min(back(u))));
                        } else if !on[e][p][j] {
                            text = Some(text.map_or(air(u), |a| a.min(air(u))));
                        }
                    }
                    if let (Some(own), Some(text)) = (own, text) {
                        held |= own > text;
                    }
                    // and its text stands at its height on two other pages, as theirs, over (under) text that is not
                    // this page's
                    let height = |u: &Sect| if e == 0 { u.box_.1 } else { u.box_.3 };
                    let others: crate::maps::HashSet<usize> = by_key[keys[p][i].as_deref().unwrap()].iter()
                        .filter(|&&(q, j)| q != p && on[e][q][j] && (height(pages[q][j].as_ref().unwrap()) - height(s)).abs() <= SAME_HEIGHT
                            && like(pages[q][j].as_ref().unwrap(), s)
                            && !same(first[p], first[q]))
                        .map(|&(q, _)| q).collect();
                    if held || others.len() < 2 {
                        on[e][p][i] = false;
                        changed = true;
                    }
                }
            }
        }
        // and a running head or a footer is short, as the page's reading takes it (read::page_blocks_as): the sections
        // taken for one edge of a page in the stretch of the page's text, side by side on a row or row under row, are
        // SHORT lines at most. More are the page's text shown again: the four paragraphs at the foot of each page of a
        // ritual, six lines under the ritual's text. Beside the text they are not counted: the name of the part and of
        // the chapter, three lines each, one under the other at the side of each page of an ECB Monthly Bulletin
        for e in 0..2 {
            for (p, secs) in pages.iter().enumerate() {
                let text: Vec<&Sect> = secs.iter().enumerate().filter(|&(j, _)| !on[e][p][j]).filter_map(|(_, u)| u.as_ref()).collect();
                let counted: Vec<usize> = secs.iter().enumerate()
                    .filter(|&(i, s)| on[e][p][i] && s.as_ref().is_some_and(|s| text.iter().any(|u| u.box_.0 < s.box_.2 && s.box_.0 < u.box_.2))).map(|(i, _)| i).collect();
                let mut rows: Vec<(i64, i64, usize)> = counted.iter().filter_map(|&i| secs[i].as_ref()).map(|s| (s.box_.1, s.box_.3, s.lines)).collect();
                rows.sort();
                let mut lines = 0;
                let mut row: Option<(i64, usize)> = None;
                for (top, bottom, n) in rows {
                    row = match row {
                        Some((end, most)) if top < end => Some((end.max(bottom), most.max(n))),
                        _ => {
                            lines += row.map_or(0, |r| r.1);
                            Some((bottom, n))
                        }
                    };
                }
                lines += row.map_or(0, |r| r.1);
                if lines > SHORT {
                    for &i in &counted {
                        on[e][p][i] = false;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    // a section of the page's text stands right under it (over a footer), within a line of air, in its stretch, or the
    // page's text in its stretch stands nearer to it than the rest of the running head over it (the footer under it)
    // does (Sect.own). Text beside it is not measured: the chapter's number on a tab at the page's side, half way down
    // the page, has the page's text beside it and none of it in its stretch (»6«)
    let close = |secs: &[Option<Sect>], i: usize, s: &Sect| {
        let head = s.own == Some(Edge::Header);
        let line = line_height(s) as i64;
        let others = || secs.iter().enumerate().filter(move |&(j, _)| j != i).filter_map(|(_, u)| u.as_ref());
        let stretch = |u: &Sect| u.box_.0 < s.box_.2 && s.box_.0 < u.box_.2;
        // it reaches out past all of the page's text on a side, into the page's margin, as a browser's print header
        // does: »01.09.2026, 15.18 | Indbakke – … – Outlook« at 8 points begins left of the mail's text set at 11 right
        // under it
        let text = || others().filter(|u| u.own.is_none());
        let out = text().next().is_some() && (text().all(|u| s.box_.0 < u.box_.0) || text().all(|u| s.box_.2 > u.box_.2));
        let right_under = !out && others().any(|u| {
            u.own.is_none() && stretch(u) && if head {
                u.box_.1 < s.box_.3 + line && u.box_.3 > s.box_.1
            } else {
                u.box_.3 > s.box_.1 - line && u.box_.1 < s.box_.3
            }
        });
        let air = |u: &Sect| if head { u.box_.1 - s.box_.3 } else { s.box_.1 - u.box_.3 };
        let back = |u: &Sect| if head { s.box_.1 - u.box_.3 } else { u.box_.1 - s.box_.3 };
        let own = others().filter(|u| u.own == s.own && back(u) >= 0).map(back).min();
        let text = others().filter(|u| u.own.is_none() && stretch(u)).map(air).min();
        right_under || own.zip(text).is_some_and(|(o, t)| o > t)
    };
    pages.iter().enumerate().map(|(p, secs)| secs.iter().enumerate().map(|(i, s)| match (on[0][p][i], on[1][p][i]) {
        (true, true) => Some(if s.as_ref().unwrap().box_.1 + s.as_ref().unwrap().box_.3 < 1000 { Edge::Header } else { Edge::Footer }),
        (true, false) => Some(Edge::Header),
        (false, true) => Some(Edge::Footer),
        _ => s.as_ref().filter(|s| keys[p][i].is_some() && !close(&pages[p], i, s)).and_then(|s| s.own),
    }).collect()).collect()
}

/// The text has a word of three letters or more that is all capitals.
fn capital_word(t: &str) -> bool {
    t.split(|c: char| !unicode::isalpha(c)).any(|w| w.chars().count() >= 3 && w.chars().all(|c| c.is_uppercase()))
}

/// A part of a line that is only a number, set apart by air: a page's number, a title's.
fn number_part(t: &str) -> bool {
    t.chars().all(|c| c.is_whitespace() || c.is_ascii_digit() || "ivxlcIVXLC.-–/".contains(c))
}

/// The text without the parts that are only a number set apart by air, in lower case, a space between its words.
fn unnumbered(t: &str) -> String {
    let parts: Vec<&str> = t.split('\t').filter(|x| !number_part(x)).collect();
    parts.join(" ").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Whether the text is the number of a section in an appendix: a capital letter, alone or followed by numbers of at most two
/// digits, with a full stop between them: "B", "A.", "B.1", "C.2.3.".
fn lettered_number(t: &str) -> bool {
    let mut parts = t.trim().trim_end_matches('.').split('.');
    parts.next().is_some_and(|l| l.len() == 1 && l.chars().all(|c| c.is_ascii_uppercase()))
        && parts.all(|n| matches!(n.len(), 1 | 2) && n.chars().all(|c| c.is_ascii_digit()))
}

/// Whether nine in ten of a section's letters and digits are bold, or all of them but the number that it begins with.
pub fn boldly(s: &Sect) -> bool {
    s.said > 0 && 10 * s.bold >= 9 * s.said || numbered_line(&s.text)
        && s.bold > 0 && s.bold + s.text.split_whitespace().next().map_or(0, |w| w.chars().filter(|c| c.is_alphanumeric()).count()) >= s.said
}

/// Whether a line begins with a number and a title: "1 SUBMITTED BY", "6.2 ESD Ratings", "B. Other equity",
/// "II.13. Force majeure". Not
/// a line with a year, such as "31 December 2005", and not initials, such as "J. A. Doe".
fn numbered_line(t: &str) -> bool {
    let words: Vec<&str> = t.split_whitespace().collect();
    let year = |w: &str| w.len() == 4 && w.chars().all(|c| c.is_ascii_digit());
    let Some((first, rest)) = words.split_first() else { return false };
    let parts: Vec<&str> = first.trim_end_matches('.').split('.').collect();
    let roman = |x: &str| !x.is_empty() && x.chars().all(|c| "IVX".contains(c));
    let digits = |x: &str| x.chars().all(|c| c.is_ascii_digit());
    let number = parts.iter().all(|x| (1..=2).contains(&x.len()) && digits(x))
        || parts.len() == 1 && first.ends_with('.') && parts[0].len() == 3 && digits(parts[0])
        || (lettered_number(first) || parts.iter().all(|x| roman(x) || (1..=2).contains(&x.len()) && x.chars().all(|c| c.is_ascii_digit()))) && first.contains('.');
    let initial = |w: &str| w.ends_with('.') && w.trim_end_matches('.').chars().count() == 1;
    number && rest.first().is_some_and(|w| w.chars().next().is_some_and(|c| c.is_alphabetic() && !c.is_lowercase()) && !initial(w)) && !rest.iter().any(|w| year(w.trim_matches(|c: char| !c.is_alphanumeric())))
}

/// Whether a number is the first one in a sequence: "1.", "(1)", "A.", "a)", "I.", "1.1.".
pub fn begins_numbering(number: &str) -> bool {
    number.contains(['.', ')']) && matches!(number.split(|c: char| !c.is_alphanumeric()).rfind(|x| !x.is_empty()), Some("1" | "A" | "a" | "I" | "i"))
}

/// Whether the text is a letter or a lowercase Roman numeral in brackets, a tab and a title: "(c)<tab>Impairment", "a)<tab>Leases".
fn lettered_title(t: &str) -> bool {
    let first = t.split('\n').next().unwrap_or("");
    let parts: Vec<&str> = first.split('\t').map(str::trim).filter(|x| !x.is_empty()).collect();
    let [mark, title] = parts[..] else { return false };
    let Some(letters) = mark.strip_suffix(')').map(|m| m.trim_start_matches('(')) else { return false };
    (letters.len() == 1 && letters.chars().all(|c| c.is_ascii_alphabetic()) || !letters.is_empty() && letters.chars().all(|c| "ivx".contains(c)))
        && title.starts_with(char::is_uppercase) && !title.ends_with(['.', ';', ','])
}

/// Whether the first line of the text has a tab in it that does not separate a number from a title. A line with such a
/// tab is not a heading. These are a number and a title:
///
/// - "3.2<tab>Traces", "(2)<tab>Exhibits", "§7.<tab>Regnskab": a number in digits or the Roman numerals I, V and X, with
///   or without brackets or a section sign. "(a)" is not such a number.
/// - "B.1<tab>Training Data", "A<tab>Method": a capital letter, with or without numbers after it
///   (lettered_number).
/// - "Item 1B.<tab>Unresolved Staff Comments", "Appendix A<tab>Definitions": a word followed by a number or a letter,
///   and a title (tables::numbered_heading).
fn aired(t: &str) -> bool {
    let first = t.split('\n').next().unwrap_or("");
    let parts: Vec<&str> = first.split('\t').filter(|x| !x.trim().is_empty()).collect();
    let numbering = |x: &str| {
        let x = x.trim().trim_start_matches('(').trim_start_matches('§').trim_start();
        !x.is_empty() && x.chars().all(|c| c.is_ascii_digit() || "IVXivx.)".contains(c)) && x.chars().any(|c| c.is_ascii_digit() || "IVXivx".contains(c))
            || lettered_number(x)
    };
    let words = |x: &str| x.split_whitespace().map(String::from).collect::<Vec<_>>();
    parts.len() > 1 && !(parts.len() == 2 && (numbering(parts[0]) || crate::tables::numbered_heading(&words(parts[0]), &words(parts[1]))))
}

/// How many cells right of the stub each row has a rule under (head_rows), 0 where one of its cells there has none: a
/// rule from the cell's left to its right, between the row's lowest baseline and the top of the next row - or, where
/// close is asked for, half a line height over its baseline: where lines are set close, the rule stands lower than the
/// top of the line under it.
fn ruled_rows(rows: &[(Rw, Vec<Field>)], horizontals: &[crate::drawing::Rule], first: usize, close: bool) -> Vec<usize> {
    let mut by_y: Vec<crate::drawing::Rule> = horizontals.to_vec();
    by_y.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    let texts = |k: usize| -> Vec<crate::blocks::Blk> {
        rows[k].0.r().cells.iter().filter(|c| c.has_boxes() && !crate::tables::cell_text(c).trim().is_empty()).cloned().collect()
    };
    (0..rows.len()).map(|k| {
        if k + 1 >= rows.len() { return 0; }
        let (a, b) = (texts(k), texts(k + 1));
        if a.is_empty() || b.is_empty() { return 0; }
        let lo = a.iter().flat_map(|c| c.r().boxes.iter().map(|x| x.baseline()).collect::<Vec<_>>()).fold(f64::INFINITY, f64::min);
        let hi = b.iter().flat_map(|c| c.r().boxes.iter().map(|x| if close { x.baseline() + x.lh() / 2.0 } else { x.top() }).collect::<Vec<_>>()).fold(f64::NEG_INFINITY, f64::max);
        let ys: Vec<f64> = horizontals.iter().filter(|r| hi < r.0 && r.0 < lo).map(|r| r.0).collect();
        let stub_x: Option<f64> = {
            let f = &rows[k].1;
            if f.get(first).is_some_and(|x| matches!(x, Field::Text(t) if !plain(t).trim().is_empty())) {
                a.iter().map(|c| c.x()).reduce(f64::min)
            } else { None }
        };
        let right: Vec<&crate::blocks::Blk> = a.iter().filter(|c| stub_x.is_none_or(|x| c.x() > x)).collect();
        let under = right.iter().all(|c| {
            let lh = c.r().boxes.iter().map(|b| b.lh()).fold(0.0, f64::max);
            ys.iter().any(|&y| crate::regions::rule_across(y, c.x(), c.rt(), lh, &by_y).is_some())
        });
        if under { right.len() } else { 0 }
    }).collect()
}

/// The pattern of a cell's text (head_rows): a »9« for each digit, one »a« for each run of letters, and the separators,
/// decimal marks and percent signs as they are. Spaces, currency symbols, brackets, plus signs, minus signs and dashes
/// are left out, and so are the letters directly before a currency symbol followed by a digit: »Cdn$ 13,315« is »9,9«.
/// In a pattern with a comma or a period each run of digits is one »9«, and a space between two digits is written as a
/// comma:
///
/// - »$174,874«, »(283,491)« and »5 162« are »9,9«, »$10,188,331« is »9,9,9« and »86.56« is »9.9«
/// - »56 %« is »99%«, »2012« is »9999«, »524« is »999« and »Fair Value« is »a«
///
/// The pattern of a cell without a letter or a digit, such as a dash, is empty.
fn shape(t: &str) -> String {
    if !t.chars().any(unicode::isalnum) {
        return String::new();
    }
    let mut out = String::new();
    let all: Vec<char> = t.trim().chars().collect();
    for (n, &c) in all.iter().enumerate() {
        if c.is_whitespace() && n > 0 && all[n - 1].is_numeric() && all.get(n + 1).is_some_and(|d| d.is_numeric()) {
            out.push(',');
            continue;
        }
        if unicode::category(c) == "Sc" && n > 0 && all[n - 1].is_alphabetic() && all[n + 1..].iter().find(|d| !d.is_whitespace()).is_some_and(|d| d.is_numeric()) {
            out.pop();
        }
        if c.is_whitespace() || unicode::category(c) == "Sc" || "()[]+-−–—".contains(c) {
            continue;
        }
        let k = if c.is_numeric() { '9' } else if c.is_alphabetic() { 'a' } else { c };
        if !(k == 'a' && out.ends_with(k)) {
            out.push(k);
        }
    }
    if out.contains(',') || out.contains('.') {
        let mut grouped = String::new();
        for c in out.chars() {
            if !(c == '9' && grouped.ends_with('9')) {
                grouped.push(c);
            }
        }
        return grouped;
    }
    out
}
