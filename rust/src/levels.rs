//! The levels of a document's headings, found from the document as a whole.
//!
//! Nine properties show how the headings are arranged in a hierarchy: their size, bold type, the PDF's outline, the levels H1
//! to H6 of its structure tree, their numbers (3, 3.2, 3.2.1), whether they have a number, centring, italic type and capitals. None of them is right
//! in every document, so each is used only under a condition:
//!
//!   - Size, then bold type: a larger heading is above a smaller one, and a bold one above one of its size that is not.
//!     A size within LARGER of the largest one of its group is the same size, except for the document's title. In a
//!     document of several pages, a style seldom used forms a level only where it stands above smaller headings, if a
//!     style of these is used more than once (classes_that_count): the largest text of a document, one word on its
//!     eighth page with nothing under it, does not.
//!   - Outline and structure tree: only for the headings they identify and those of the same style, and only if they give
//!     these at least two levels that sizes and numbers seldom contradict (trusted), or, for the outline, a size of its
//!     own at each depth (sized). Many files tag every heading H2, or tag paragraphs as headings. The outline is used
//!     before the structure tree, unless the tree can be used too, gives its headings the same order and has more
//!     headings (continues).
//!   - Numbers: 3.2 is below 3. Other kinds, such as A. or (a), are below the kind under whose headings they start again
//!     (numbering).
//!   - Centring: between headings of the same size and weight, if the centred ones stand above the others
//!     (centring_counts).
//!   - Italic type: between headings that are otherwise alike, if an upright one comes first. If an italic one does, but
//!     is not the document's first heading: if only the upright ones have numbers, or the italic ones have letters in
//!     brackets, such as (a), and the upright ones numbers such as 3.
//!   - Capitals: between headings that are otherwise alike, if all the numbered ones are in capitals and left-aligned: the
//!     left-aligned ones in lowercase letters are then below them. "C. Comparison" is below "V. DISCUSSION" in the same way,
//!     if Roman numerals or whole numbers are only on headings in capitals and letters on the others. Headings in capitals can also be above others of the
//!     same weight that are a little larger, if some stand directly above one of these and none directly below; not
//!     those that a table or an image follows.
//!   - Having a number: between headings that are otherwise alike, if some with a number stand directly above some without
//!     ("Note 5. Debt" above "Term loans"). PART II is above Item 5 and 29. above (c) in the same way, and a title directly
//!     above the numbered ones is above them all (places).
//!
//! The outline, or else the structure tree, or else the numbers give the order of the headings they identify; numbers with
//! equally many parts, such as 3.2 and 4.1, usually have the same place in it. The other headings of the same style
//! belong with these, and each other style is placed among them by its size, weight, centring, slant and capitals. The level of a
//! heading is then how deep headings of its kind stand below others in the document (depths): a style with few headings
//! below it does not push all smaller headings one level down. Where all headings stand on one page, the level is the
//! place of the heading's style in this order.
use crate::heads::{Sect, IMAGE, LARGER, LIST, PRE, SHORT, TABLE, TEXT, VISUAL};
use crate::maps::{HashMap, HashSet, IndexMap};
use crate::outline::Entry;
use std::collections::{BTreeMap, VecDeque};

/// How far a centred heading's middle can be from the middle of its column, and how far each of its ends must at
/// least be from the column's edge, on the grid of 1000.
const MIDDLE: i64 = 15;
const INSET: i64 = 30;
/// An italic heading can have this many upright letters and digits, such as its number or the mark of a note.
const MARK: usize = 3;
/// Capitals look larger than lowercase letters of the same size: a heading in capitals can still be above one in lowercase
/// letters whose size is up to this many times its own.
const CAPITALS: f64 = 1.125;
/// Two headings begin at the same place: within this much of the grid.
const SAME_PLACE: i64 = 5;
/// A line of running text has at least this many letters and digits.
const LONG: usize = 40;

/// Added to the value of a letter or a Roman numeral, this makes the first part of A.1 and II.1 come after the numbers of
/// the text. A number with more parts than PARTS is ignored.
const APPENDIX: usize = 1000;
const PARTS: usize = 9;

/// The relative ranks of headings that look the same, by their type of number (place_of), the highest first. TITLE is a heading without a number directly above
/// a numbered one, SUBTITLE one between a word and a number and a number: Annex 7, Emergency procedures, 1. Alarm. LEAD is one
/// between a number and the first letter: 1. Accounting policies, Significant policies, (a) Accounts payable.
const TITLE: usize = 0;
const PART: usize = 1;
const WORD: usize = 2;
const SUBTITLE: usize = 3;
const NUMBER: usize = 4;
const LEAD: usize = 5;
const LETTER: usize = 6;
const PLAIN: usize = 7;

/// The order of a style by what the page shows: its size (0 the largest), then not bold, not centred, italic, not in
/// capitals. The last three are false for all headings where they do not count. Headings in capitals that are above others a
/// little larger have the size of these. The last value is its place among the headings that look the same (places).
type Rank = (usize, bool, bool, bool, bool, usize);

/// The kind of a heading's number, by its form and, for numbers such as 3.2.1, its depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    /// 3, 3.2, A.1, II.1: with the number of its parts
    Decimal(usize),
    Roman,
    Letter,
    SmallLetter,
    /// 1) without a bracket before it
    Closed,
    InBrackets,
    LetterInBrackets,
    Chinese,
    ChineseInBrackets,
    /// 第三章, 第三节: with the last character
    ChineseUnit(char),
}

/// What gives the depths of headings: the outline or the structure tree, with the depth of each heading it identifies, or the
/// headings' numbers.
enum Source {
    Outline(Vec<Option<usize>>),
    Tags(Vec<Option<usize>>),
    Numbers,
}

/// What is known of a heading.
struct Heading {
    page: usize,
    /// its size's place among the sizes of the headings, 0 the largest
    size: usize,
    drawn: f64,
    bold: bool,
    /// None: it nearly fills its column, so that its place does not say whether it is centred, or it is the centred title
    /// of a table or an image (OnPage::centred)
    centred: Option<bool>,
    /// where its line begins, on the grid of 1000 from the left, or from the right where the page is read from there
    left: i64,
    /// no text appears above it on its page but headings and short or single lines (OnPage::text_from)
    at_top: bool,
    italic: bool,
    /// its first line is in capitals (in_capitals)
    capitals: bool,
    /// the heading before it ends above it on the same page, with nothing between them
    follows: bool,
    /// a table or an image comes next on its page, so that it can be the title of that
    titles: bool,
    number: Option<(Form, Vec<usize>)>,
    /// it begins with a number, or with a word and a number: NOTE 3, PART II, Appendix A
    counted: bool,
    /// its relative rank by the type of its number (place_of)
    place: usize,
    /// it begins with a word in lowercase letters, as the second line of a heading does
    lowercase: bool,
}

/// The levels of the headings `found`, in the document's order, each given as its page and its place in the page's
/// sections: 1 is the highest.
pub fn levels(pages: &[Vec<Option<Sect>>], found: &[(usize, usize)], outline: &[Entry]) -> Vec<usize> {
    let sects: Vec<&Sect> = found.iter().map(|&(p, i)| pages[p][i].as_ref().unwrap()).collect();
    let headings = headings_of(pages, found, &sects);
    let ranks = ranks_of(&headings);
    let numbers = numbering(&headings);
    let (outline, tags) = (in_outline(found, &sects, outline), in_tags(&sects));
    let named = if (trusted(&outline, &headings) || sized(&outline, &headings)) && !(continues(&tags, &outline) && trusted(&tags, &headings)) {
        Source::Outline(outline)
    } else if trusted(&tags, &headings) {
        Source::Tags(tags)
    } else {
        Source::Numbers
    };
    let classes = classes_of(&headings, &ranks, named, &numbers);
    if headings.iter().all(|h| h.page == headings[0].page) {
        // one page shows too little of how its styles are used: their order says it
        return classes.iter().map(|c| c.0 + 1).collect();
    }
    let counted = classes_that_count(&classes, &headings);
    let mut levels = depths(&counted, &classes, &headings);
    // a heading that is the only one of its class and does not form a level stands directly below the one above it
    let mut used: HashMap<usize, usize> = HashMap::default();
    classes.iter().for_each(|c| *used.entry(c.0).or_default() += 1);
    for i in (0..levels.len()).filter(|&i| counted[i] != classes[i].0 && used[&classes[i].0] == 1) {
        if let Some(above) = levels[..i].iter().rev().find(|l| **l < levels[i]) {
            levels[i] = above + 1;
        }
    }
    levels
}

fn wholly(n: usize, s: &Sect) -> bool {
    s.said > 0 && 10 * n >= 9 * s.said
}

/// Whether at most one letter in twenty is lowercase, and there is a capital.
fn in_capitals(t: &str) -> bool {
    let (upper, lower) = (t.chars().filter(|c| c.is_uppercase()).count(), t.chars().filter(|c| c.is_lowercase()).count());
    upper > 0 && 20 * lower <= upper + lower
}

fn headings_of(pages: &[Vec<Option<Sect>>], found: &[(usize, usize)], sects: &[&Sect]) -> Vec<Heading> {
    // the sizes, the largest first, each with the largest one that counts as the same
    let mut sizes: Vec<f64> = sects.iter().map(|s| s.drawn).collect();
    sizes.sort_by(|a, b| b.total_cmp(a));
    let mut largest: Vec<f64> = vec![];
    for z in sizes {
        if largest.last().is_none_or(|l| z * LARGER <= *l) {
            largest.push(z);
        }
    }
    // a title is of a size of its own also where it is only a little larger than the other headings: by half a point,
    // when the difference is rounded to that
    let half = |z: f64| (2.0 * z).round() as i64;
    let mut of_size: HashMap<i64, usize> = HashMap::default();
    sects.iter().for_each(|s| *of_size.entry(half(s.drawn)).or_default() += 1);
    let title = sects.len() > 1 && sects[1..].iter().zip(&found[1..]).all(|(s, at)| {
        let smaller = half(sects[0].drawn - s.drawn);
        // a larger one on a later page that is the only heading of its size, such as "Thank you" on the last page, does
        // not keep the first one from being the title
        smaller > 0 || smaller < 0 && at.0 > found[0].0 && of_size[&half(s.drawn)] == 1
    });
    let places: HashSet<(usize, usize)> = found.iter().copied().collect();
    let mut on_pages: HashMap<usize, OnPage> = HashMap::default();
    let placed: Vec<(Option<bool>, bool)> = found.iter().map(|&(p, i)| {
        let on = on_pages.entry(p).or_insert_with(|| OnPage::of(p, &pages[p], &places));
        (on.centred(&pages[p], i), on.text_from >= pages[p][i].as_ref().unwrap().box_.1)
    }).collect();
    let title = title && placed[0].1 && found[0].0 == 0;
    let mut last: Option<(Form, Vec<usize>)> = None;
    let mut appendix: Option<usize> = None;
    let mut out: Vec<Heading> = found.iter().zip(sects).zip(&placed).enumerate().map(|(k, ((&(p, i), s), &(centred, at_top)))| {
        let number = number_of(&s.text, last.as_ref(), appendix);
        last = number.clone().or(last.take());
        appendix = number.as_ref().map(|(_, v)| v[0]).filter(|v| *v > APPENDIX).or(appendix);
        Heading {
            page: p,
            size: largest.iter().rposition(|l| s.drawn <= *l).unwrap_or(0) + (title && !std::ptr::eq(*s, sects[0])) as usize,
            drawn: s.drawn,
            bold: crate::heads::boldly(s),
            centred,
            left: if s.mirror { 1000 - s.box_.2 } else { s.box_.0 },
            at_top,
            italic: s.italic > s.said - s.italic && s.said - s.italic <= MARK,
            follows: k > 0 && found[k - 1].0 == p && sects[k - 1].box_.3 <= s.box_.1 + SAME_PLACE && pages[p][found[k - 1].1 + 1..i].iter().all(|t| t.is_none()),
            titles: pages[p][i + 1..].iter().flatten().next().is_some_and(|t| [TABLE, VISUAL, IMAGE].contains(&t.kind)),
            capitals: s.text.lines().map(str::trim).find(|l| !l.is_empty()).is_some_and(in_capitals),
            counted: number.is_some() || word_and_number(&s.text),
            place: place_of(&s.text, number.as_ref().map(|n| n.0)),
            lowercase: s.text.split_whitespace().next().is_some_and(|w| w.len() > 1 && w.chars().all(char::is_lowercase)),
            number,
        }
    }).collect();
    // a letter after a word is its number, as in Appendix A, only if the first letter or two letters in order stand after that word
    // in the document, if nothing or a sign follows it, or if it is I, V or X, which can be a Roman numeral: "RNAV T Route" and "Mode C (FAR 91.215)" have no number
    let lettered: Vec<Option<(String, u8, bool)>> = sects.iter().map(|s| {
        let mut words = s.text.lines().next().unwrap_or("").split_whitespace();
        let (word, second) = (words.next()?, words.next()?);
        let letter = second.trim_end_matches(|c: char| !c.is_alphanumeric());
        (letter.len() == 1 && letter.as_bytes()[0].is_ascii_uppercase()).then(|| (word.to_lowercase(), letter.as_bytes()[0], letter != second || words.next().is_none()))
    }).collect();
    let letters: HashSet<(&str, u8)> = lettered.iter().flatten().map(|(w, l, _)| (w.as_str(), *l)).collect();
    for (h, own) in out.iter_mut().zip(&lettered) {
        if let Some((word, letter, closed)) = own {
            let near = |l: u8| letters.contains(&(word.as_str(), l));
            if [PART, WORD].contains(&h.place) && !closed && !near(b'A') && !near(letter - 1) && !near(letter + 1) && !["I", "V", "X"].contains(&(*letter as char).to_string().as_str()) {
                h.place = PLAIN;
            }
        }
    }
    // a heading that begins where the left-aligned headings of its size and weight do is one of them, also when it ends
    // about as far from the right edge
    let begin: HashSet<(usize, bool, i64)> = out.iter().filter(|h| h.centred == Some(false)).map(|h| (h.size, h.bold, h.left)).collect();
    for h in &mut out {
        if (-SAME_PLACE..=SAME_PLACE).any(|d| begin.contains(&(h.size, h.bold, h.left + d))) {
            h.centred = Some(false);
        }
    }
    out
}

/// Whether the section is running text: a list, code, or a paragraph of more than SHORT lines. Where the lines are
/// widely spaced each is a section of its own: a line of LONG letters with another one next to it that begins at about
/// the same place.
fn runs_on(page: &[Option<Sect>], i: usize) -> bool {
    let line = |j: usize| page.get(j).and_then(|t| t.as_ref()).filter(|t| t.kind == TEXT && t.said >= LONG);
    match page[i].as_ref() {
        Some(t) if t.kind == TEXT && t.lines <= SHORT => line(i).is_some_and(|t| {
            [i.wrapping_sub(1), i + 1].into_iter().filter_map(line).any(|o| (o.box_.0 - t.box_.0).abs() <= MIDDLE)
        }),
        Some(t) => [TEXT, LIST, PRE].contains(&t.kind),
        None => false,
    }
}

/// What the places of a page's headings are measured against.
struct OnPage {
    /// the running text, each with its place in the page's sections
    running: Vec<(usize, (i64, i64, i64, i64))>,
    /// where the text and the tables of the page begin and end, from left to right
    whole: (i64, i64),
    /// the lower edge of the highest text of LONG letters that is not a heading and not a line by itself, such as a
    /// running head; i64::MAX where the page has none
    text_from: i64,
}

impl OnPage {
    fn of(p: usize, page: &[Option<Sect>], headings: &HashSet<(usize, usize)>) -> OnPage {
        let all = || page.iter().enumerate().filter_map(|(i, t)| Some((i, t.as_ref()?)));
        // a text higher than it is wide, such as the tab of a chapter at the page's edge, does not say where the text ends
        let upright = |t: &Sect| t.kind == TEXT && t.box_.2 - t.box_.0 >= t.box_.3 - t.box_.1;
        let text = all().filter(|(_, t)| [LIST, TABLE, PRE, VISUAL].contains(&t.kind) || upright(t));
        OnPage {
            running: all().filter(|(i, _)| runs_on(page, *i)).map(|(i, t)| (i, t.box_)).collect(),
            whole: text.fold((1000, 0), |(l, r), (_, t)| (l.min(t.box_.0), r.max(t.box_.2))),
            text_from: all().filter(|(i, t)| t.said >= LONG && (t.kind != TEXT || t.lines > 1 || runs_on(page, *i)) && !headings.contains(&(p, *i))).map(|(_, t)| t.box_.3).min().unwrap_or(i64::MAX),
        }
    }

    /// Whether the section is centred in its column, the running text of the page that shares its width, or over all of
    /// the page's text and tables.
    ///
    /// None: it nearly fills the column or is wider, so that a centred line and a left-aligned one would both stand there,
    /// or it is the centred title of a table or an image.
    fn centred(&self, page: &[Option<Sect>], i: usize) -> Option<bool> {
        let s = page[i].as_ref().unwrap();
        let next = page[i + 1..].iter().flatten().next().filter(|t| t.box_.1 >= s.box_.1);
        // the title of a table or an image, such as Figure 4, is centred over that, and is not above the page's headings
        let title = next.is_some_and(|t| [TABLE, VISUAL, IMAGE].contains(&t.kind)) && word_and_number(&s.text);
        s.centred.or_else(|| self.line_centred(s, i, next)).filter(|&centred| !(centred && title))
    }

    /// The same for a section whose lines do not say it (Sect.centred): by its place on the page.
    fn line_centred(&self, s: &Sect, i: usize, next: Option<&Sect>) -> Option<bool> {
        // a line that begins where the text under it begins and ends elsewhere is left-aligned, also where a picture
        // beside it moves it towards the middle of the column
        let under = next.filter(|t| t.kind == TEXT);
        let (begin, end): (fn(&Sect) -> i64, fn(&Sect) -> i64) = match s.mirror {
            true => (|t| t.box_.2, |t| t.box_.0),
            false => (|t| t.box_.0, |t| t.box_.2),
        };
        if under.is_some_and(|t| (begin(t) - begin(s)).abs() <= SAME_PLACE && (end(t) - end(s)).abs() > 2 * MIDDLE) {
            return Some(false);
        }
        let running = || self.running.iter().filter(|(j, _)| *j != i).map(|(_, b)| b);
        // the nearest running text below it or above it, and the running text of about the same width on the page
        let near = crate::py::min_by_key(running().filter(|b| b.2.min(s.box_.2) > b.0.max(s.box_.0)), |b| {
            if b.1 >= s.box_.1 { b.1 - s.box_.3 } else { s.box_.1 - b.3 }.max(0)
        });
        let column = near.map(|n| {
            running().filter(|b| 10 * (b.2.min(n.2) - b.0.max(n.0)) >= 8 * (b.2 - b.0).max(n.2 - n.0))
                .fold((n.0, n.2), |(l, r), b| (l.min(b.0), r.max(b.2)))
        });
        let air: Vec<(i64, i64)> = column.into_iter().chain([self.whole]).map(|(left, right)| (s.box_.0 - left, right - s.box_.2))
            .filter(|(before, after)| (before - after).abs() <= 2 * MIDDLE).collect();
        match air.iter().any(|(before, after)| *before >= INSET && *after >= INSET) {
            true => Some(true),
            false => air.is_empty().then_some(false),
        }
    }
}

/// The number a heading's text begins with: its form and its value, a value for each part of 3.2.1. A single letter such
/// as V can be a Roman numeral too: it is read as the one that comes next after `last`, the form and the values of the
/// number before it, if one of them does, and otherwise as a Roman numeral. `appendix` is the first value of the last number like A.1 or II.1.
pub fn number_of(text: &str, last: Option<&(Form, Vec<usize>)>, appendix: Option<usize>) -> Option<(Form, Vec<usize>)> {
    let text = text.lines().next()?.trim().trim_start_matches('§').trim_start();
    let c: Vec<char> = text.chars().collect();
    let chinese = |t: &[char]| -> Option<usize> {
        let digit = |x: char| "一二三四五六七八九".chars().position(|d| d == x).map(|n| n + 1);
        match t {
            [x] if *x == '十' => Some(10),
            [x] => digit(*x),
            ['十', x] => digit(*x).map(|n| 10 + n),
            [x, '十'] => digit(*x).map(|n| 10 * n),
            [x, '十', y] => Some(10 * digit(*x)? + digit(*y)?),
            _ => None,
        }
    };
    if c.first() == Some(&'第') {
        let n = c.iter().take(6).position(|x| "章节節条條编編部".contains(*x))?;
        let value = chinese(&c[1..n]).or_else(|| c[1..n].iter().collect::<String>().trim().parse().ok())?;
        return Some((Form::ChineseUnit(c[n]), vec![value]));
    }
    if let Some(n) = c.iter().take(4).position(|x| *x == '、').filter(|n| *n > 0) {
        if let Some(value) = chinese(&c[..n]) {
            return Some((Form::Chinese, vec![value]));
        }
        return c[..n].iter().collect::<String>().parse().ok().map(|v| (Form::Decimal(1), vec![v]));
    }
    if matches!(c.first(), Some('(' | '（')) {
        let n = c.iter().take(6).position(|x| matches!(x, ')' | '）'))?;
        if let Some(value) = chinese(&c[1..n]) {
            return Some((Form::ChineseInBrackets, vec![value]));
        }
        return match &c[1..n] {
            [x] if x.is_ascii_lowercase() => Some((Form::LetterInBrackets, vec![*x as usize - 'a' as usize + 1])),
            t if t.len() <= 2 => t.iter().collect::<String>().parse().ok().map(|v| (Form::InBrackets, vec![v])),
            _ => None,
        };
    }
    let n = c.iter().position(|x| x.is_whitespace() || *x == ')').unwrap_or(c.len());
    // a number alone, or before another number, is not a heading number; 1.2 before "2026 budget", a number with a dot
    // before a word with a letter in it, such as "3D", and 1.2.3 alone are
    let rest: String = c[n..].iter().collect::<String>().trim_start_matches(')').trim().to_string();
    let titled = |x: char| x.is_alphanumeric() && !x.is_numeric() || "\"'“”‘«»„(".contains(x);
    let year = c[..n].contains(&'.') && !c[..n].ends_with(&['.']) && rest.chars().take_while(|x| x.is_ascii_digit()).count() == 4
        && rest.chars().skip(4).find(|x| !x.is_whitespace()).is_some_and(titled);
    let digit_in_word = c[..n].contains(&'.') && rest.split_whitespace().next().is_some_and(|w| w.chars().any(char::is_alphabetic));
    let alone = rest.is_empty() && c[..n].split(|x| *x == '.').filter(|t| !t.is_empty()).count() > 2;
    if !rest.chars().next().is_some_and(titled) && !year && !digit_in_word && !alone {
        return None;
    }
    let ends = c.get(n) == Some(&')') || c.get(n) == Some(&'\t') || n > 0 && c[n - 1] == '.';
    let token: String = c[..n].iter().collect::<String>().trim_end_matches('.').to_string();
    let parts: Vec<&str> = token.split('.').collect();
    let value = |t: &str| t.parse::<usize>().ok().filter(|_| t.len() <= 2 && t.chars().all(|x| x.is_ascii_digit()) && (t == "0" || !t.starts_with('0')));
    let letter = |t: &str| match t.as_bytes() {
        [b] if b.is_ascii_uppercase() => Some((b - b'A') as usize + 1),
        _ => None,
    };
    if parts.len() > PARTS {
        return None;
    }
    // I.1 is the first section of part I, but after the heading I of an appendix, or after H.1, it is one of appendix I
    let lettered = |v: usize| last.is_some_and(|(form, l)| *form == Form::Letter && l[0] == v)
        || appendix.is_some_and(|a| a == APPENDIX + v || a + 1 == APPENDIX + v);
    let part = |t: &str| letter(t).filter(|v| lettered(*v)).or_else(|| roman(t)).or_else(|| letter(t)).filter(|_| parts.len() > 1).map(|v| APPENDIX + v);
    let first = value(parts[0]).or_else(|| part(parts[0]));
    if parts.len() == 1 && c.get(n) == Some(&')') {
        return value(&token).map(|v| (Form::Closed, vec![v]));
    }
    if let Some(first) = first {
        let more: Option<Vec<usize>> = parts[1..].iter().map(|t| value(t)).collect();
        return more.map(|m| (Form::Decimal(parts.len()), std::iter::once(first).chain(m).collect()));
    }
    if parts.len() > 1 || !ends {
        return None;
    }
    let next = |form: Form, v: usize| last.is_some_and(|(f, l)| *f == form && l[l.len() - 1] + 1 == v);
    match (letter(&token), roman(&token)) {
        (Some(l), Some(r)) if next(Form::Roman, r) || !(next(Form::Letter, l) || token != "I" && next(Form::Letter, l - 1)) => Some((Form::Roman, vec![r])),
        (Some(l), _) => Some((Form::Letter, vec![l])),
        (None, Some(r)) => Some((Form::Roman, vec![r])),
        (None, None) => match token.as_bytes() {
            [b] if b.is_ascii_lowercase() => Some((Form::SmallLetter, vec![(b - b'a') as usize + 1])),
            _ => None,
        },
    }
}

/// Whether a heading's text begins with a word and a number or a letter, as NOTE 3, PART II and Appendix A do.
pub fn word_and_number(text: &str) -> bool {
    let mut words = text.split(|c: char| c.is_whitespace() || ".:-–—".contains(c)).filter(|w| !w.is_empty());
    let word = words.next().is_some_and(|w| w.chars().count() > 2 && w.chars().all(|c| c.is_alphabetic()));
    let letter = |w: &str| w.len() == 1 && w.as_bytes()[0].is_ascii_uppercase();
    word && words.next().is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit()) || letter(w) || roman(w).is_some())
}

/// The relative rank of a heading among others that look the same, by the type of its number: PART for a word and a Roman numeral
/// (PART II), WORD for another word and number (Item 5), NUMBER for a number such as 3 or 3.2, LETTER for a letter or a
/// number in brackets, such as A. and (c), and PLAIN without a number. A date or a year, such as December 31, 2005 or Fiscal 2023, is no number.
fn place_of(text: &str, form: Option<Form>) -> usize {
    let words: Vec<&str> = text.split_whitespace().take(3).collect();
    let year = |w: &str| w.len() >= 4 && w.chars().take(4).all(|c| c.is_ascii_digit());
    if words.len() == 3 && year(words[2]) && (words[1].ends_with(',') || form.is_some()) {
        return PLAIN;
    }
    let second = text.split(|c: char| c.is_whitespace() || ".:-–—".contains(c)).filter(|w| !w.is_empty()).nth(1);
    match form {
        Some(Form::Letter | Form::SmallLetter | Form::Closed | Form::InBrackets | Form::LetterInBrackets | Form::ChineseInBrackets) => LETTER,
        Some(_) => NUMBER,
        None if !word_and_number(text) || second.is_some_and(year) => PLAIN,
        None if second.is_some_and(|w| roman(w).is_some()) => PART,
        None => WORD,
    }
}

/// The value of a Roman numeral in capitals, up to 39.
fn roman(t: &str) -> Option<usize> {
    (1..40).find(|&n| {
        let ones = ["", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX"][n % 10];
        "X".repeat(n / 10) + ones == t
    })
}

/// The rank of each heading's style (Rank).
fn ranks_of(headings: &[Heading]) -> Vec<Rank> {
    let alike = |same: &dyn Fn(&Heading) -> bool| -> Vec<usize> { (0..headings.len()).filter(|&i| same(&headings[i])).collect() };
    let mut out: Vec<Rank> = headings.iter().map(|h| (h.size, !h.bold, false, false, false, 0)).collect();
    let groups: HashSet<(usize, bool)> = headings.iter().map(|h| (h.size, h.bold)).collect();
    for (size, bold) in groups {
        let group = alike(&|h| (h.size, h.bold) == (size, bold));
        let centring = centring_counts(headings, &group);
        for centred in [true, false] {
            let part: Vec<usize> = group.iter().copied().filter(|&i| !centring || (headings[i].centred != Some(false)) == centred).collect();
            // an upright heading comes first, or the upright ones are numbered and the others are not, or they have
            // letters in brackets: (c) can stand on a page before 15, under the 14 of an earlier page
            let numbers = |italic: bool| part.iter().filter(move |&&i| headings[i].italic == italic).filter_map(|&i| headings[i].number.as_ref());
            let counted = numbers(false).next().is_some() && numbers(false).all(|n| matches!(n.0, Form::Decimal(_)));
            let any = |italic: bool| part.iter().any(|&i| headings[i].italic == italic && headings[i].counted);
            // the italic headings that have an upright one directly below them, and the other way round
            let pairs = |italic: bool| part.windows(2).filter(move |w| w[1] == w[0] + 1 && headings[w[1]].follows && headings[w[0]].italic == italic && headings[w[1]].italic != italic)
                .map(|w| (&headings[w[0]], &headings[w[1]]));
            // one without a number directly above one with a number is its title
            let title = pairs(true).any(|(a, b)| b.counted && !a.counted);
            let below = !any(true) && any(false) && !title
                || counted && numbers(true).all(|n| n.0 == Form::LetterInBrackets);
            // the italic ones are not below the upright ones if an italic one is directly above an upright one with a lower place, and
            // no upright one directly above an italic one
            let above = pairs(true).any(|(a, b)| a.place < b.place) && pairs(false).next().is_none();
            let slant = part.first().is_some_and(|&i| !headings[i].italic || i > 0 && below) && !above;
            for &i in &part {
                out[i].2 = centring && !centred;
                out[i].3 = slant && headings[i].italic;
            }
            // all the numbered ones are in capitals and left-aligned. Centred ones give no evidence: "Acknowledgments" can
            // follow "V. CONCLUSIONS", and a title stands above both
            let left = |i: usize| headings[i].centred == Some(false);
            let (counted, others): (Vec<usize>, Vec<usize>) = part.iter().partition(|&&i| headings[i].counted);
            if !counted.is_empty() && counted.iter().all(|&i| headings[i].capitals && left(i)) {
                others.into_iter().for_each(|i| out[i].4 = !headings[i].capitals && left(i));
            }
            // Roman numerals or whole numbers on headings in capitals, and letters on those in lowercase letters: "C. Comparison"
            // before "V. DISCUSSION" on a page is a section of IV
            let of = |capitals: bool, form: fn(&Form) -> bool| {
                let mut numbers = part.iter().filter(|&&i| headings[i].capitals == capitals).filter_map(|&i| headings[i].number.as_ref()).peekable();
                numbers.peek().is_some() && numbers.all(|n| form(&n.0))
            };
            if of(true, |f| matches!(f, Form::Roman | Form::Decimal(1))) && of(false, |f| *f == Form::Letter) {
                part.iter().filter(|&&i| !headings[i].capitals && headings[i].number.is_some()).for_each(|&i| out[i].4 = true);
            }
        }
    }
    // headings in capitals that are a little smaller than others of the same weight in lowercase letters are above them if
    // some stand directly above one of these and none directly below. Those that a table or an image follows keep their
    // place: the titles of tables and images can be in the same style and stand below both
    let mut pairs: BTreeMap<(usize, usize, bool), bool> = BTreeMap::new();
    for w in headings.windows(2).filter(|w| w[1].follows && w[0].bold == w[1].bold && w[0].capitals != w[1].capitals) {
        let (upper, lower) = if w[0].capitals { (&w[0], &w[1]) } else { (&w[1], &w[0]) };
        // the title of a table or an image can stand directly below any heading
        if upper.size > lower.size && lower.drawn <= CAPITALS * upper.drawn && !upper.titles {
            *pairs.entry((upper.size, lower.size, upper.bold)).or_insert(true) &= w[0].capitals;
        }
    }
    // for each style in capitals the largest one it is above, and all those that are below one in capitals
    let mut over: HashMap<(usize, bool), usize> = HashMap::default();
    let mut under: HashSet<(usize, bool)> = HashSet::default();
    for ((upper, lower, bold), _) in pairs.into_iter().filter(|(_, above)| *above) {
        over.entry((upper, bold)).and_modify(|l| *l = lower.min(*l)).or_insert(lower);
        under.insert((lower, bold));
    }
    for (h, rank) in headings.iter().zip(&mut out) {
        if !h.capitals {
            rank.4 |= under.contains(&(h.size, h.bold));
        } else if let Some(&lower) = over.get(&(h.size, h.bold)).filter(|_| !h.titles) {
            *rank = (lower, !h.bold, false, false, false, 0);
        }
    }
    for (i, place) in places(headings, &out).into_iter().enumerate() {
        out[i].5 = place;
    }
    out
}

/// The place of each heading among those of the same rank, 0 the highest.
///
/// Two kinds of headings (place_of) have different places if the higher kind stands directly above the lower one more often
/// than the reverse, and more than once if there are headings on several pages. "Item 4" without text can stand directly
/// above "PART II": the reverse is not counted for PART. A heading that begins with a lowercase letter directly below another one is the rest of
/// that heading, and has its place.
fn places(headings: &[Heading], ranks: &[Rank]) -> Vec<usize> {
    let n = headings.len();
    // whether the heading stands directly below the one before it, and both look the same
    let joined = |i: usize| i > 0 && i < n && headings[i].follows && ranks[i] == ranks[i - 1];
    let mut place: Vec<usize> = headings.iter().map(|h| h.place).collect();
    // its number is the first one in a sequence
    let first = |i: usize| headings[i].number.as_ref().is_some_and(|x| x.1 == [1]);
    for i in (0..n.saturating_sub(1)).rev().filter(|&i| headings[i].place == PLAIN) {
        // the kinds of the headings directly above it
        let above: Vec<usize> = (1..=i).rev().take_while(|&k| joined(k)).map(|k| headings[k - 1].place).collect();
        // a sequence of numbers begins below it, even with text in between
        let begins = ranks[i + 1] == ranks[i] && place[i + 1] == NUMBER && first(i + 1);
        if joined(i + 1) && above.iter().all(|k| *k == PLAIN) && place[i + 1] <= NUMBER {
            place[i] = TITLE;
        } else if above.iter().any(|k| *k != PLAIN) && above.iter().all(|k| *k <= WORD || *k == PLAIN)
            && (joined(i + 1) && [SUBTITLE, NUMBER].contains(&place[i + 1]) || begins) {
            place[i] = SUBTITLE;
        } else if ranks[i + 1] == ranks[i] && (place[i + 1] == LEAD || place[i + 1] == LETTER && first(i + 1)) && (i == 0 || ranks[i - 1] != ranks[i] || headings[i - 1].place <= NUMBER || headings[i - 1].place == PLAIN) {
            place[i] = LEAD;
        }
    }
    // a run of them under a letter belongs to that letter
    for i in 1..n {
        if place[i] == LEAD && ranks[i - 1] == ranks[i] && [LETTER, PLAIN].contains(&place[i - 1]) {
            place[i] = PLAIN;
        }
    }
    for i in 1..n {
        if headings[i].lowercase && headings[i].place == PLAIN && joined(i) {
            place[i] = place[i - 1];
        }
    }
    let several = headings.iter().any(|h| h.page != headings[0].page) as usize;
    let mut groups: IndexMap<Rank, Vec<usize>> = IndexMap::default();
    (0..n).for_each(|i| groups.entry(ranks[i]).or_default().push(i));
    let mut out = vec![0; n];
    for own in groups.values() {
        let mut kinds: Vec<usize> = own.iter().map(|&i| place[i]).collect();
        kinds.sort();
        kinds.dedup();
        let pairs: Vec<(usize, usize)> = own.iter().filter(|&&i| joined(i) || i > 0 && ranks[i] == ranks[i - 1] && place[i - 1] == LEAD && place[i] == LETTER).map(|&i| (place[i - 1], place[i])).collect();
        let mut lower = 0;
        for w in kinds.windows(2) {
            let down = pairs.iter().filter(|(a, b)| *a <= w[0] && *b >= w[1]).count();
            let up = pairs.iter().filter(|(a, b)| *a >= w[1] && *b <= w[0] && *b != PART).count();
            // a single title, with others that look the same but are above no number before it, is one of these: "Special
            // Awareness Training Areas" above "Mode C (FAR 91.215)", after "National Security Area"
            let one_of_many = w[0] == TITLE && down == 1 && own.iter().take_while(|&&i| place[i] != TITLE).any(|&i| place[i] == PLAIN);
            lower += (down > up && down > several && !one_of_many) as usize;
            own.iter().filter(|&&i| place[i] == w[1]).for_each(|&i| out[i] = lower);
        }
    }
    out
}

/// Whether the centred headings of a group of one size and weight are above the others in it: the first one is centred,
/// and the others stand under at least two centred ones, or the document begins with several centred ones, or with one at
/// the top of its page. Headings without a value for `centred` are not counted. One centred "Abstract" that follows an
/// article's authors is not above them, nor are the centred subtitles of a report's parts above the headings in the last
/// part.
fn centring_counts(headings: &[Heading], group: &[usize]) -> bool {
    let group: Vec<usize> = group.iter().copied().filter(|&i| headings[i].centred.is_some()).collect();
    let centred = |i: usize| headings[i].centred == Some(true);
    let first = group.iter().take_while(|&&i| centred(i)).count();
    if first == 0 || first == group.len() {
        return false;
    }
    // the title can still be first if all headings before it are on its page and smaller, or of its size and not bold where
    // it is bold: such a line is the link "Index" in the page header
    let title = &headings[group[0]];
    let begins = headings[..group[0]].iter().all(|h| h.page == title.page && (h.size, !h.bold) > (title.size, !title.bold));
    let title = begins && (first > 1 || title.at_top);
    // "Abstract" under the authors of an article is not above the headings that follow it: the first centred headings are
    // counted only if one of them is the title
    let from = if title { 0 } else { first };
    title || group[from..].windows(2).filter(|w| centred(w[0]) && !centred(w[1])).count() > 1
}

/// The depth of each heading's number, from 0, where the numbers of the document say how its headings are ordered.
///
/// A form of number counts if its values go up from one heading to the next, or start again from 1. The number 3.2 is
/// below 3. Another form is below the form under whose headings it starts again, if it does so more than once or is
/// set smaller or not bold. Fewer than one in four of the numbers can go down or be repeated without starting from 1.
fn numbering(headings: &[Heading]) -> Vec<Option<usize>> {
    type Kind = (Form, Option<(usize, bool)>);
    let numbered: Vec<usize> = (0..headings.len()).filter(|&i| headings[i].number.is_some()).collect();
    let value = |i: usize| &headings[i].number.as_ref().unwrap().1;
    let mut kinds: IndexMap<Kind, Vec<usize>> = IndexMap::default();
    for &i in &numbered {
        kinds.entry((headings[i].number.as_ref().unwrap().0, None)).or_default().push(i);
    }
    let restarts = |is: &[usize]| is.windows(2).filter(|w| value(w[1]) <= value(w[0])).count();
    // the same form can number two kinds of headings, the chapters of a report and the sections of each article in it:
    // they are separated by size and weight where the numbers of each then start again less often
    let mut parted: IndexMap<Kind, Vec<usize>> = IndexMap::default();
    for ((form, _), is) in kinds {
        let mut styles: IndexMap<(usize, bool), Vec<usize>> = IndexMap::default();
        for &i in &is {
            styles.entry((headings[i].size, headings[i].bold)).or_default().push(i);
        }
        if restarts(&is) > styles.values().map(|s| restarts(s)).sum::<usize>() {
            parted.extend(styles.into_iter().map(|(style, is)| ((form, Some(style)), is)));
        } else {
            parted.insert((form, None), is);
        }
    }
    let goes_up = |is: &[usize]| {
        let wrong = is.windows(2).filter(|w| value(w[1]) <= value(w[0]) && *value(w[1]).last().unwrap() != 1).count();
        4 * wrong < is.len()
    };
    parted.retain(|_, is| goes_up(is));
    let kind_of: HashMap<usize, usize> = parted.values().enumerate().flat_map(|(k, is)| is.iter().map(move |&i| (i, k))).collect();
    let forms: Vec<Form> = parted.keys().map(|k| k.0).collect();
    // how often a heading of one kind is the first below a heading of another: 3.1 after 3, A after II
    let mut starts: HashMap<(usize, usize), usize> = HashMap::default();
    let known: Vec<usize> = numbered.into_iter().filter(|i| kind_of.contains_key(i)).collect();
    for w in known.windows(2) {
        let (a, b) = (kind_of[&w[0]], kind_of[&w[1]]);
        let below = match (forms[a], forms[b]) {
            // the first part of A.1 and II.1 is APPENDIX plus the value of its letter or Roman numeral
            (Form::Letter | Form::Roman, Form::Decimal(n)) if n > 1 => value(w[1])[0] == APPENDIX + value(w[0])[0],
            (Form::Decimal(m), Form::Decimal(n)) if n > 1 => m < n && value(w[1]).starts_with(value(w[0])),
            _ => a != b && value(w[1])[..] == [1],
        };
        if below {
            *starts.entry((a, b)).or_default() += 1;
        }
        // 7 after 6.3 shows the same: it is the chapter after the one the section belongs to
        if matches!((forms[a], forms[b]), (Form::Decimal(m), Form::Decimal(1)) if m > 1) && value(w[1])[0] == value(w[0])[0] + 1 {
            *starts.entry((b, a)).or_default() += 1;
        }
    }
    let n = forms.len();
    let style: Vec<(usize, bool)> = parted.values().map(|is| most(is.iter().map(|&i| (headings[i].size, !headings[i].bold))).unwrap()).collect();
    let begins: Vec<usize> = parted.values().map(|is| is[0]).collect();
    let above = |a: usize, b: usize| {
        let of = |a, b| starts.get(&(a, b)).copied().unwrap_or(0);
        match (forms[a], forms[b]) {
            // the numbers 2.1 can be of two kinds, the sections of a report and the parts of a list in one of them: 2.1.1 is below
            // the kind whose numbers it continues
            (Form::Decimal(x), Form::Decimal(y)) if x > 1 && y > 1 => x < y && (of(a, b) > 0 || !(0..n).any(|o| forms[o] == forms[a] && of(o, b) > 0)),
            // a small "1." within a section can have a larger 1.1.1 immediately after it: it is above it only if at least half of its kind are
            (Form::Decimal(_) | Form::Letter | Form::Roman, Form::Decimal(y)) if y > 1 => of(a, b) > of(b, a) && (style[a] <= style[b] || 2 * of(a, b) >= parted[a].len()),
            // the appendices A, B, C after the sections 1, 2, 3 start once too, and look as the sections do
            _ => begins[a] < begins[b] && of(a, b) > of(b, a) && (of(a, b) > 1 || style[a] < style[b]),
        }
    };
    let over: Vec<Vec<usize>> = (0..n).map(|b| (0..n).filter(|&a| above(a, b)).collect()).collect();
    let mut depth = vec![0; n];
    // each pass moves a kind below those above it, until no kind moves
    let mut passes = 0;
    loop {
        let next: Vec<usize> = over.iter().map(|over| over.iter().map(|&a| depth[a] + 1).max().unwrap_or(0)).collect();
        if next == depth {
            break;
        }
        depth = next;
        passes += 1;
        if passes > n {
            // kinds form a cycle, each above the next: the numbers give no evidence
            return vec![None; headings.len()];
        }
    }
    let related: Vec<bool> = (0..n).map(|k| !over[k].is_empty() || over.iter().any(|o| o.contains(&k))).collect();
    (0..headings.len()).map(|i| kind_of.get(&i).filter(|&&k| related[k]).map(|&k| depth[k])).collect()
}

/// The letters and digits of a title in lower case, without a number at its start in digits of any script or in a
/// circle (①).
fn letters(t: &str) -> String {
    let start = t.trim_start().trim_start_matches(|c: char| c.is_numeric() || c.is_whitespace() || ".()§".contains(c));
    start.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// The depth in the outline of each heading whose title matches an entry for its page. Either can also be the beginning of
/// the other: an outline shortens long titles, and contains a document's full title where the page has it in two parts.
fn in_outline(found: &[(usize, usize)], sects: &[&Sect], outline: &[Entry]) -> Vec<Option<usize>> {
    // for each page, the depths of its entries by their titles, each title's in the order of the outline
    let mut on_page: HashMap<usize, BTreeMap<String, VecDeque<usize>>> = HashMap::default();
    for e in outline {
        on_page.entry(e.page).or_default().entry(letters(&e.title)).or_default().push_back(e.depth);
    }
    let mut take = |p: usize, title: &str, whole: bool| {
        let entries = on_page.get_mut(&p)?;
        let entry = if whole {
            Some(title.to_string()).filter(|t| !t.is_empty() && entries.contains_key(t))
        } else {
            // the beginnings of the title of more than 3 letters, the longest first
            let shortest = title.char_indices().nth(4).map_or(title.len(), |(k, _)| k);
            let begins = || title.char_indices().rev().map(|(k, _)| k).take_while(|k| *k >= shortest).map(|k| &title[..k]);
            let longer = entries.range(title.to_string()..).next().map(|(e, _)| e).filter(|e| title.chars().count() > 3 && e.starts_with(title));
            longer.cloned().or_else(|| begins().find(|b| entries.contains_key(*b)).map(|b| b.to_string()))
        }?;
        let depths = entries.get_mut(&entry)?;
        let depth = depths.pop_front();
        if depths.is_empty() {
            entries.remove(&entry);
        }
        depth
    };
    let titles: Vec<(usize, String)> = found.iter().zip(sects).map(|(&(p, _), s)| (p, letters(&s.text))).collect();
    // an entry goes to the heading with its whole title before it goes to one with a part of it
    let mut out: Vec<Option<usize>> = titles.iter().map(|(p, title)| take(*p, title, true)).collect();
    for (depth, (p, title)) in out.iter_mut().zip(&titles) {
        *depth = depth.or_else(|| take(*p, title, false));
    }
    out
}

/// The level H1 to H6 the structure tree gives each heading, if it has at least nine in ten of its letters under one.
fn in_tags(sects: &[&Sect]) -> Vec<Option<usize>> {
    sects.iter().map(|s| Some(s.level as usize).filter(|&l| l > 0 && wholly(s.tagged, s))).collect()
}

/// Whether the depths an outline or a structure tree gives the headings can be used: it gives at least two, and of the
/// headings next to each other with different depths fewer than one in four have the deeper one set larger, and of a
/// heading and the one numbered below it (3 and 3.2) fewer than one in four have the same depth or the wrong order.
fn trusted(depths: &[Option<usize>], headings: &[Heading]) -> bool {
    let known: Vec<(usize, usize)> = depths.iter().enumerate().filter_map(|(i, d)| d.map(|d| (i, d))).collect();
    if !known.windows(2).any(|w| w[0].1 != w[1].1) {
        return false;
    }
    let few = |wrong: usize, all: usize| 4 * wrong < all || wrong == 0;
    let steps = || known.windows(2).filter(|w| w[0].1 != w[1].1);
    let larger = steps().filter(|w| (w[0].1 < w[1].1) == (headings[w[0].0].size > headings[w[1].0].size) && headings[w[0].0].size != headings[w[1].0].size).count();
    let mut below = (0, 0);
    // for each number, the place and the depth of the last heading with it
    let mut numbered: HashMap<&[usize], (usize, usize)> = HashMap::default();
    for &(i, d) in &known {
        let Some((Form::Decimal(n), v)) = &headings[i].number else { continue };
        if let Some((_, over)) = (1..*n).filter_map(|k| numbered.get(&v[..k])).max() {
            below = (below.0 + (d <= *over) as usize, below.1 + 1);
        }
        numbered.insert(v, (i, d));
    }
    few(larger, steps().count()) && few(below.0, below.1)
}

/// Whether the structure tree gives each depth of the outline one level, a lower one the deeper it is, and a level to more
/// headings than the outline has: it then also says where the headings belong that the outline leaves out.
fn continues(tags: &[Option<usize>], outline: &[Option<usize>]) -> bool {
    let mut level_of: BTreeMap<usize, usize> = BTreeMap::new();
    let mut identified = 0;
    for (depth, tag) in outline.iter().zip(tags).filter_map(|(o, t)| o.map(|o| (o, *t))) {
        identified += 1;
        if tag.is_none_or(|t| *level_of.entry(depth).or_insert(t) != t) {
            return false;
        }
    }
    let levels: Vec<usize> = level_of.into_values().collect();
    tags.iter().flatten().count() > identified && levels.windows(2).all(|w| w[0] < w[1])
}

/// Whether each depth the outline gives has at least two headings, three in four of them of one size, another size at
/// each depth. The outline then follows the styles of the document, even when a part's title, alone on its page, is set
/// smaller than the titles of its sections.
fn sized(depths: &[Option<usize>], headings: &[Heading]) -> bool {
    let mut of: IndexMap<usize, Vec<usize>> = IndexMap::default();
    for (h, d) in headings.iter().zip(depths) {
        if let Some(d) = d {
            of.entry(*d).or_default().push(h.size);
        }
    }
    let sizes: HashSet<usize> = of.values().filter_map(|z| most(z.iter().copied())).collect();
    of.len() > 1 && sizes.len() == of.len() && of.values().all(|z| {
        let own = most(z.iter().copied());
        z.len() > 1 && 4 * z.iter().filter(|x| Some(**x) == own).count() >= 3 * z.len()
    })
}

/// The values of the items that have one, by the key of each item.
fn grouped<K: std::hash::Hash + Eq>(items: impl Iterator<Item = (Option<K>, Option<usize>)>) -> HashMap<K, Vec<usize>> {
    let mut out: HashMap<K, Vec<usize>> = HashMap::default();
    for (key, value) in items {
        if let (Some(key), Some(value)) = (key, value) {
            out.entry(key).or_default().push(value);
        }
    }
    out
}

/// The most frequent of the values, the first one of those that are equally frequent.
fn most<T: std::hash::Hash + Eq + Copy>(values: impl Iterator<Item = T>) -> Option<T> {
    let mut n: IndexMap<T, usize> = IndexMap::default();
    for v in values {
        *n.entry(v).or_default() += 1;
    }
    crate::py::max_by_key(n.iter(), |(_, n)| **n).map(|(v, _)| *v)
}

/// The most frequent value for each key.
fn usual<K: std::hash::Hash + Eq>(items: impl Iterator<Item = (Option<K>, Option<usize>)>) -> HashMap<K, usize> {
    grouped(items).into_iter().filter_map(|(k, of)| Some((k, most(of.into_iter())?))).collect()
}

/// The class of each heading, 0 the highest, and whether the outline, the structure tree or the numbers give it: the
/// headings of one depth in `named` or, without it, in `numbers` are a class, with the others of their style, and so are
/// the headings of every other style. A level of the structure tree that has headings of several styles can be several
/// classes.
fn classes_of(headings: &[Heading], ranks: &[Rank], named: Source, numbers: &[Option<usize>]) -> Vec<(usize, bool)> {
    let n = headings.len();
    let (by_tags, by_numbers) = (matches!(named, Source::Tags(_)), matches!(named, Source::Numbers));
    let mut depth: Vec<Option<usize>> = match named {
        Source::Outline(named) | Source::Tags(named) => {
            // 2.5.2 has the level most numbers of three parts have, also where the file gives it another one, and a
            // heading that is not named goes with the named ones that have a number of its depth
            let parts = |i: usize| headings[i].number.as_ref().map(|x| x.0).filter(|f| matches!(f, Form::Decimal(n) if *n > 1));
            let by_parts = usual((0..n).map(|i| (parts(i), named[i])));
            let by_number = usual((0..n).map(|i| (numbers[i], named[i])));
            (0..n).map(|i| {
                parts(i).and_then(|p| by_parts.get(&p).copied()).or(named[i]).or_else(|| numbers[i].and_then(|d| by_number.get(&d).copied()))
            }).collect()
        }
        Source::Numbers if numbers.iter().flatten().collect::<HashSet<_>>().len() > 1 => numbers.to_vec(),
        Source::Numbers => vec![None; n],
    };
    if by_tags {
        // a heading larger than the most frequent size of the nearest level above it is incorrectly tagged
        let size: BTreeMap<usize, usize> = usual((0..n).map(|i| (depth[i], Some(headings[i].size)))).into_iter().collect();
        for i in 0..n {
            let above = depth[i].and_then(|d| size.range(..d).next_back());
            depth[i] = depth[i].filter(|_| above.is_none_or(|(_, z)| headings[i].size >= *z));
        }
    }
    if by_numbers {
        // "2. Gas" within section 1.2.3 can have the number of a chapter. If it is set smaller than the usual size of the headings
        // of its depth, and smaller than the usual size of those of a deeper level, the number does not give its level
        let size: BTreeMap<usize, usize> = usual((0..n).map(|i| (depth[i], Some(headings[i].size)))).into_iter().collect();
        for i in 0..n {
            let small = |d: usize| headings[i].size > size[&d] && size.range(d + 1..).any(|(_, z)| headings[i].size > *z);
            depth[i] = depth[i].filter(|&d| !small(d));
        }
    }
    // the outline and the structure tree specify directly the levels of headings with and without a number
    let place = |i: usize| if by_numbers { ranks[i].5 } else { 0 };
    let style = |i: usize| (headings[i].size, headings[i].bold, headings[i].centred, headings[i].italic, ranks[i].4, place(i));
    let rank = |i: usize| (ranks[i].0, ranks[i].1, ranks[i].2, ranks[i].3, ranks[i].4, place(i));
    // a heading without a number can be the only one with its depth among those that look like it. It keeps that depth
    // where it is their title, a higher one that comes first with the next of them below it, or where it is lower than
    // they are. Otherwise it has their depth: one tagged H1 between several H2, or one larger than the most frequent size of its depth
    let unnumbered = |i: usize| Some(style(i)).filter(|_| headings[i].number.is_none());
    let mut alike: IndexMap<_, Vec<usize>> = IndexMap::default();
    (0..n).for_each(|i| alike.entry(unnumbered(i)).or_default().push(i));
    alike.shift_remove(&None);
    let size_of = usual((0..n).map(|i| (depth[i], Some(headings[i].size))));
    for own in alike.values() {
        let Some(common) = most(own.iter().filter_map(|&i| depth[i])) else { continue };
        let given: Vec<Option<usize>> = own.iter().map(|&i| depth[i]).collect();
        let mut times: HashMap<usize, usize> = HashMap::default();
        given.iter().flatten().for_each(|d| *times.entry(*d).or_default() += 1);
        for (k, &i) in own.iter().enumerate() {
            let Some(d) = given[k].filter(|d| times[d] == 1) else { continue };
            let title = k == 0 && d < common && (i == 0 && headings[i].page == 0 || given.get(1).is_some_and(|g| *g > Some(d)));
            let lower = d > common && headings[i].size >= size_of[&d];
            if !title && !lower {
                depth[i] = Some(common);
            }
        }
    }
    // a heading without a depth has that of its style
    let common = |of: &Vec<usize>| {
        // "References", styled like both 2 and 2.1, is a section like 2, if one in five of the numbers in its style is such
        let highest = of.iter().min().copied().filter(|m| by_numbers && 5 * of.iter().filter(|d| *d == m).count() >= of.len());
        highest.or_else(|| most(of.iter().copied()))
    };
    let of_style: HashMap<_, _> = grouped((0..n).map(|i| (Some(style(i)), depth[i]))).into_iter().map(|(k, of)| (k, common(&of))).collect();
    let of_rank: HashMap<_, _> = grouped((0..n).map(|i| (Some(rank(i)), depth[i]))).into_iter().map(|(k, of)| (k, common(&of))).collect();
    for i in 0..n {
        depth[i] = depth[i].or_else(|| of_style.get(&style(i)).or_else(|| of_rank.get(&rank(i))).copied().flatten());
    }
    // a level the structure tree gives to headings of two sizes, or to bold ones and others, is divided if some headings of
    // the one style stand below several of the other, or if the larger style is that of the first heading and is used once
    // in the level, as a title: many files tag chapters and their sections alike
    let mut depth: Vec<Option<(usize, usize)>> = depth.into_iter().map(|d| d.map(|d| (d, 0))).collect();
    let looks = |i: usize| (headings[i].size, !headings[i].bold);
    for d in depth.iter().flatten().map(|d| d.0).filter(|_| by_tags).collect::<HashSet<_>>() {
        let own: Vec<usize> = (0..n).filter(|&i| depth[i].is_some_and(|x| x.0 == d)).collect();
        let mut styles: Vec<(usize, bool)> = own.iter().map(|&i| looks(i)).collect();
        styles.sort();
        styles.dedup();
        let mut part = 0;
        for w in styles.windows(2) {
            // the headings of the larger style that have one of the smaller style next in this depth
            let over = own.windows(2).filter(|p| looks(p[0]) == w[0] && looks(p[1]) == w[1]).count();
            let title = looks(0) == w[0] && own.iter().filter(|&&i| looks(i) == w[0]).count() == 1;
            part += (over > 1 || title) as usize;
            own.iter().filter(|&&i| looks(i) == w[1]).for_each(|&i| depth[i] = Some((d, part)));
        }
    }
    // the depths in order, each with the rank most of its headings have, no higher than that of the depth above it
    let mut of_depth: Vec<(usize, usize)> = depth.iter().flatten().copied().collect();
    of_depth.sort();
    of_depth.dedup();
    let mut of_ranks: HashMap<(usize, usize), Vec<Rank>> = HashMap::default();
    (0..n).filter_map(|i| Some((depth[i]?, ranks[i]))).for_each(|(d, rank)| of_ranks.entry(d).or_default().push(rank));
    let mut rank_of: HashMap<(usize, usize), Rank> = HashMap::default();
    let mut above: Option<Rank> = None;
    for d in of_depth {
        let own = most(of_ranks[&d].iter().copied()).unwrap();
        let rank = above.map_or(own, |a| a.max(own));
        rank_of.insert(d, rank);
        above = Some(rank);
    }
    let keys: Vec<(Rank, Option<(usize, usize)>)> = (0..n).map(|i| depth[i].map_or((ranks[i], None), |d| (rank_of[&d], Some(d)))).collect();
    let mut order: Vec<_> = keys.clone();
    order.sort();
    order.dedup();
    keys.iter().map(|k| (order.binary_search(k).unwrap(), k.1.is_some())).collect()
}

/// The classes, with those joined to another one that do not form a level. A class known only by its style is a level if
/// it stands above the smaller headings. It does not form a level, and its headings go with the highest class below them
/// that has more than one heading:
///   - if it is used once, after the first page with headings, and a heading of that class comes before it, unless it
///     begins a part of the document: at the top of its page, with a smaller heading next on the same page;
///   - if it is used more often, first after that page, and most of the smaller headings come before it;
///   - if it is used once, on that page under a larger heading, and most of the smaller headings are on later pages: a
///     subtitle on a cover.
/// A class used once whose heading has a number such as 3.2 is a level in any case: the number says that it is a section.
fn classes_that_count(classes: &[(usize, bool)], headings: &[Heading]) -> Vec<usize> {
    let n = classes.len();
    let mut out: Vec<usize> = classes.iter().map(|c| c.0).collect();
    let mut all: Vec<usize> = classes.iter().filter(|c| !c.1).map(|c| c.0).collect();
    all.sort();
    all.dedup();
    for class in all {
        let own: Vec<usize> = (0..n).filter(|&i| out[i] == class).collect();
        let Some(&first) = own.first() else { continue };
        let lower: Vec<usize> = (0..n).filter(|&i| out[i] > class).collect();
        let mut below: Vec<usize> = lower.iter().map(|&i| out[i]).collect();
        below.sort();
        // the highest class below with more than one heading
        let Some(to) = below.windows(2).find(|w| w[0] == w[1]).map(|w| w[0]) else { continue };
        let begins_part = |i: usize| headings[i].at_top && headings.get(i + 1).is_some_and(|h| h.page == headings[i].page && out[i + 1] > class);
        let in_section = |i: usize| matches!(headings[i].number, Some((Form::Decimal(parts), _)) if parts > 1);
        let first_page = |i: usize| headings[i].page == headings[0].page;
        let counts = match (first_page(first), own.len()) {
            (true, 1) => (0..first).all(|i| out[i] > class) || 2 * lower.iter().filter(|&&i| first_page(i)).count() >= lower.len(),
            (true, _) => true,
            (false, 1) => (0..first).all(|i| out[i] != to) || begins_part(first),
            (false, _) => 2 * lower.iter().filter(|&&i| i < first).count() <= lower.len(),
        };
        if counts || own.len() == 1 && in_section(first) {
            continue;
        }
        own.iter().for_each(|&i| out[i] = to);
    }
    out
}

/// The level of each heading from its class: how deep its class stands below others in the document. A heading stands
/// below the nearest one before it of a higher class. Of the headings of a class that stand below another one, some
/// classes have at least half below them, or a fifth, below more than one heading, or the largest share: the class is
/// one level below the lowest of these. A class whose headings stand below no other one is a level below all higher
/// classes. A class is also below every higher class where both are known from the outline, the structure tree or the
/// numbers: 1.1.1 is below 1.1 also where the document has no heading 1.1 before it. A class known only by its style is
/// never above a class before it, of larger headings, that is known by its style too, if the first headings of both
/// differ only in size. `given` holds the classes as they were before classes_that_count, and whether they are known.
fn depths(classes: &[usize], given: &[(usize, bool)], headings: &[Heading]) -> Vec<usize> {
    let mut open: Vec<usize> = vec![];
    // for each class, the headings that its headings stand below
    let mut below: IndexMap<usize, Vec<usize>> = IndexMap::default();
    for (i, class) in classes.iter().enumerate() {
        while open.last().is_some_and(|&o| classes[o] >= *class) {
            open.pop();
        }
        below.entry(*class).or_default().extend(open.last());
        open.push(i);
    }
    let mut order: Vec<usize> = below.keys().copied().collect();
    order.sort();
    let known: HashSet<usize> = classes.iter().zip(given).filter(|(_, k)| k.1).map(|(c, _)| *c).collect();
    let (mut last_known, mut lowest) = (0, 0);
    let mut level: HashMap<usize, usize> = HashMap::default();
    // the first heading of each class that was in it before classes_that_count
    let mut first: HashMap<usize, &Heading> = HashMap::default();
    (0..classes.len()).filter(|&i| given[i].0 == classes[i]).for_each(|i| {
        first.entry(classes[i]).or_insert(&headings[i]);
    });
    // the lowest level of the classes so far that have headings of one style in all but the size
    let mut of_style: HashMap<_, usize> = HashMap::default();
    for class in order {
        let over = &below[&class];
        let mut of: IndexMap<usize, Vec<usize>> = IndexMap::default();
        for &o in over {
            of.entry(classes[o]).or_default().push(o);
        }
        let often = |hs: &Vec<usize>| 2 * hs.len() >= over.len() || 5 * hs.len() >= over.len() && hs.iter().any(|h| *h != hs[0]);
        let most = of.values().map(|hs| hs.len()).max();
        let deepest = of.iter().filter(|(_, hs)| often(hs) || Some(hs.len()) == most).map(|(c, _)| level[c]).max();
        // where they stand below no heading, only their style says where they belong
        let mut own = deepest.unwrap_or(lowest) + 1;
        if known.contains(&class) {
            own = own.max(last_known + 1);
            last_known = own;
        } else if let Some(h) = first.get(&class) {
            let of_style = of_style.entry((h.bold, h.centred, h.italic, h.capitals, h.counted)).or_default();
            own = own.max(*of_style);
            *of_style = own;
        }
        lowest = lowest.max(own);
        level.insert(class, own);
    }
    classes.iter().map(|c| level[c]).collect()
}
