//! read_page: the order - one flow, and everything goes through all of it. Its first part, the page's
//! blocks with the footer and the running head marked, is page_blocks, which the stage binary writes as its step
//! "bands"; read_page goes on from there.
use crate::bands::{bands_of, turned};
use crate::blocks::{blocks_of, set_in_rules, Blk};
use crate::boundaries::boundaries_of;
use crate::charts::{bar_charts, charts_of, legends_of};
use crate::drawing::{Drawing, Rule};
use crate::figures::figures_of;
use crate::formulas::formulas_of;
use crate::garbled::{formula_rows, fraction_bars, mark_garbled};
use crate::glyphs::Own;
use crate::hidden::WIDE;
use crate::layout::{boxes_of, built_of, gaps_of, lines_of, page_words, runs_of, word_gap_em, Ln, Run, Wd};
use crate::links::Link;
use crate::pdfium::{Document, Page};
use crate::py;
use crate::records::{identical, one_of};
use crate::turned::turned_blocks;
use crate::charts::text_box;
use crate::grids::grid_tables;
use crate::parts::{Edges, Part};
use crate::regions::regions_of;
use crate::tables::{head_again, in_grids, singles};
use crate::unicode;
use crate::maps::IndexMap;
use crate::maps::HashMap;

/// What read_page has read when the page's blocks stand, with the footer and the running head marked (page_blocks):
/// the words, the page's glyph width and height, the drawn things and the hidden words (page_words), the math built in
/// lines, the runs and the lines, the fraction bars, the blocks and the turned text in the page's margin. The lines
/// (and the turned text's, keep) are held here: a box holds its line only weakly.
pub struct Reading {
    pub words: Vec<Wd>,
    pub unit: f64,
    pub h: f64,
    pub drawing: Drawing,
    pub hidden_words: Vec<Wd>,
    pub hosts: IndexMap<u64, Wd>,
    pub runs: Vec<Run>,
    pub lines: Vec<Ln>,
    pub bars: Vec<Rule>,
    pub blocks: Vec<Blk>,
    pub margin: Vec<Blk>,
    pub keep: Vec<Ln>,
    /// the line numbers taken out of the lines, each with the box of its line's text and its place (line_numbers)
    pub numbers: Vec<(crate::layout::Bx, u64, crate::blocks::Place)>,
    /// the boxes of the page's parts set straight (page::parts_set_straight), in the page's reading direction: each is
    /// read as a page of its own (page_parts)
    pub parts: Vec<(f64, f64, f64, f64)>,
}

/// The part set straight a box stands in (Reading.parts): the first whose box holds its middle.
fn part_of(parts: &[(f64, f64, f64, f64)], k: (f64, f64, f64, f64)) -> Option<usize> {
    let (x, y) = ((k.0 + k.2) / 2.0, (k.1 + k.3) / 2.0);
    parts.iter().position(|p| p.0 <= x && x <= p.2 && p.1 <= y && y <= p.3)
}

/// read_page up to the page's blocks, with the footer and the running head marked (the code is read_page's, as it
/// stands there). A scan (scanned) is read with its OCR layer as its text, as read_page reads it.
pub fn page_blocks(doc: &Document, n: usize, page: &Page, links: &[Link], own: Option<&Own>) -> Reading {
    let rd = page_blocks_as(doc, n, page, links, own, true, false);
    if scanned(&rd, page) { page_blocks_as(doc, n, page, links, own, true, true) } else { rd }
}

/// page_blocks, with the line numbers taken out of the lines (line_numbers) or, not numbered, left in them, and the
/// OCR layer read as the page's text where the page is a scan (page_words).
pub fn page_blocks_as(doc: &Document, n: usize, page: &Page, links: &[Link], own: Option<&Own>, numbered: bool, scan: bool) -> Reading {
    let (words, unit, h, drawing, hidden_words) = page_words(doc, n, page, links, own, scan);
    crate::repeats::mark(&words, page, drawing.direction, drawing.mirror);
    crate::repeats::mark(&hidden_words, page, drawing.direction, drawing.mirror);
    let hosts = built_of(&words, &drawing);
    for w in &words {
        if hosts.contains_key(&w.id()) {
            w.r().raw.as_ref().unwrap().w().built = Some(true);
        }
    }
    // a part of the page set straight (page::parts_set_straight) is read as a page of its own: its words in lines,
    // boxes and blocks of their own, and the page's in theirs - set straight, the lines of a minute laid at 0.8 degrees
    // on a poster stood at the heights of the column beside it, and were read with it
    let parts: Vec<(f64, f64, f64, f64)> = page.parts.iter().map(|p| {
        let k = p.3;
        let pts = crate::geometry::rotate(&[(k.0, k.1), (k.0, k.3), (k.2, k.1), (k.2, k.3)], drawing.direction);
        crate::frame::mirrored((py::min_of(pts.iter().map(|q| q.0)), py::min_of(pts.iter().map(|q| q.1)),
                                py::max_of(pts.iter().map(|q| q.0)), py::max_of(pts.iter().map(|q| q.1))), drawing.mirror)
    }).collect();
    let mut groups: Vec<Vec<Wd>> = vec![vec![]; parts.len() + 1];
    for w in &words {
        let k = { let w = w.r(); (w.x, w.y, w.r, w.y + w.lh) };
        groups[part_of(&parts, k).map_or(0, |i| i + 1)].push(w.clone());
    }
    groups.retain(|g| !g.is_empty());
    let mut runs: Vec<Run> = vec![];
    let mut group_lines: Vec<Vec<Ln>> = vec![];
    for g in &groups {
        let rs = runs_of(g);
        group_lines.push(lines_of(&rs, Some(&hosts)));
        runs.extend(rs);
    }
    let all: Vec<Ln> = group_lines.iter().flatten().cloned().collect();
    crate::scripts::scripts_of(&all);
    for l in &all {
        gaps_of(l);
    }
    let verticals: Vec<Rule> = drawing.verticals.iter().chain(&drawing.hidden).copied().collect();
    for ls in &group_lines {
        boundaries_of(ls, &verticals, &drawing.horizontals, &drawing.shapes, None);
    }
    for l in &all {
        boxes_of(l);
    }
    let bars = fraction_bars(&words, &drawing.horizontals);
    for ls in group_lines.iter_mut() {
        formula_rows(ls, &bars);
    }
    let lines: Vec<Ln> = group_lines.iter().flatten().cloned().collect();
    mark_garbled(&lines);
    let mut keep = vec![];
    let up: Vec<Wd> = runs.iter().filter(|r| r.words[0].r().degrees != 0.0).flat_map(|r| r.words.clone()).collect();
    let mut rotated = turned_blocks(&up, &drawing, word_gap_em(&lines), &mut keep);
    let mut formulas: Vec<Blk> = vec![];
    let mut numbers = vec![];
    let mut blocks: Vec<Blk> = vec![];
    for ls in &group_lines {
        let fs = formulas_of(ls, h, &bars);
        let between: Vec<Vec<crate::layout::Bx>> = fs.iter().map(|f| f.r().boxes.clone()).collect();
        if numbered {
            numbers.extend(crate::blocks::line_numbers(ls, &drawing, &between));
        }
        blocks.extend(blocks_of(ls, &drawing.horizontals, &between));
        formulas.extend(fs);
    }
    blocks.extend(formulas.iter().cloned());
    set_in_rules(&blocks, &drawing.horizontals);
    // turned text in the page's margin - to the left or the right of all the page's other text and drawings - is a
    // stamp or a tab beside the page, not the name of the rows beside it nor a figure's label: a preprint's arXiv stamp
    // up the margin stood in a row with the abstract, »Public Disclosure Authorized« in one with the authors, and in a
    // band of its own it came between »9 Beth Israel« and »Deaconess Medical Center«. It stands beside all of the page,
    // and is read after it. The drawings - curves and images, not the boxes and fills a page is laid out on - are the
    // page's too: the last year under a chart reaches further right than the text (»2021«)
    let mut margin: Vec<Blk> = vec![];
    if !blocks.is_empty() {
        let drawn: Vec<(f64, f64, f64, f64)> = drawing.curves.iter().map(|k| (k.0, k.1, k.2, k.3)).chain(drawing.images.iter().copied()).collect();
        let x0 = py::min_of(blocks.iter().map(|b| b.r().x()).chain(drawn.iter().map(|k| k.0)));
        let x1 = py::max_of(blocks.iter().map(|b| b.r().r()).chain(drawn.iter().map(|k| k.2)));
        margin = rotated.iter().filter(|bl| bl.r().r() <= x0 || bl.r().x() >= x1).cloned().collect();
        rotated.retain(|bl| !one_of(bl, &margin));
    }
    // a formula that stands inside a figure is one of its labels (the formulas in the panels of figure 2)
    let (blocks, used) = figures_of(&blocks, &drawing, h, &rotated);
    let rest: Vec<Blk> = rotated.iter().filter(|bl| !one_of(bl, &used)).cloned().collect();
    let (blocks, used) = charts_of(&blocks, &drawing, h, &rest);
    let mut blocks = bar_charts(&blocks, &drawing.fill);
    let rest: Vec<Blk> = rest.iter().filter(|bl| !one_of(bl, &used)).cloned().collect();
    // turned text on a fill of its own - one that holds no other text - reaches over the fill: the fill is its cell, as
    // a cell's fill is its box (table_rows). The name of a group of rows stands centred on the panel beside them, and
    // »Ejerskab og tilslutning«, shorter than its three rows, reached up into the second only
    let centres: Vec<(crate::layout::Bx, (f64, f64))> = blocks.iter().chain(&rest)
        .flat_map(|b| b.r().boxes.iter().map(|x| {
            let r = x.r();
            (x.clone(), ((r.x() + r.r()) / 2.0, (r.baseline() + r.top()) / 2.0))
        }).collect::<Vec<_>>()).collect();
    for bl in &rest {
        let (bx, br, bb, bt) = { let b = bl.r(); (b.x(), b.r(), b.bottom(), b.top()) };
        let own: Vec<&crate::drawing::FillBox> = drawing.fill.iter().filter(|f| {
            f.0 - h <= bx && br <= f.2 + h && f.1 - h <= bb && bt <= f.3 + h
                && !centres.iter().any(|(x, c)| f.0 <= c.0 && c.0 <= f.2 && f.1 <= c.1 && c.1 <= f.3 && !one_of(x, &bl.r().boxes))
        }).collect();
        if let Some(f) = py::min_by_key(own, |f| (f.2 - f.0) * (f.3 - f.1)) {
            bl.w().reach = Some((f.1, f.3));
        }
    }
    blocks.extend(rest);
    // the footer and the running head are the page's own lines - not a part's set straight
    let plain: Vec<Blk> = blocks.iter().filter(|b| !turned(&b.r()) && part_of(&parts, { let b = b.r(); (b.x(), b.bottom(), b.r(), b.top()) }).is_none()).cloned().collect();
    let in_any = |b: &Blk, cs: &[Blk]| cs.iter().any(|c| identical(Some(b), Some(c)));
    let one_line = |b: &Blk| { let b = b.r(); b.boxes.len() == 1 && b.frame.is_none() };
    let word_sois = |bs: &[Blk]| -> Vec<usize> {
        bs.iter().flat_map(|b| b.r().boxes.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().soi).collect::<Vec<_>>()).collect::<Vec<_>>()).collect()
    };
    let others = |not: &[Blk]| -> Vec<Blk> { plain.iter().filter(|b| !in_any(b, not)).cloned().collect() };
    // the page's footer: its lowest band, when it is lines and stream writes all of it before everything else on the
    // page - under everything and first in stream, it stands apart from what is above it, also where it shares a gutter
    // with it (regions_of). Each layout column's part of it is in it: »56 | DANMARKS NATIONALBANK ANNUAL REPORT 2022«
    // and »DANMARKS NATIONALBANK ANNUAL REPORT 2022 | 57« on the two pages of a spread. A footer is lines, as a title
    // is: a band of paragraphs is the body - the two layout columns of a law text whose running head stream writes last
    // chain into one band, the page's lowest
    if !plain.is_empty() {
        let low = bands_of(&plain).pop().unwrap();
        let rest: Vec<usize> = others(&low).iter().flat_map(|b| b.r().boxes.iter().map(|x| x.r().soi()).collect::<Vec<_>>()).collect();
        if !rest.is_empty() && low.iter().all(one_line) && word_sois(&low).into_iter().max().unwrap() < rest.iter().copied().min().unwrap() {
            for b in &low {
                b.w().footer = true;
            }
        }
    }
    // the page's running head, the same upside down: its highest band, when stream writes all of it after everything
    // else on the page but its footer - the lowest band, lines - over everything and last in stream, it stands apart
    // from what is under it, also where it shares a gutter with it (regions_of): »17. december 2019. | 2 | Nr. 1538.«
    // over the two layout columns of a law text, and the tabs of the page's navigation, each over two or three lines,
    // that stream writes after the body and before the footer »Non-Financial Statement 2025 | 153« - they were the
    // first row of the KPI table under them
    if !plain.is_empty() {
        let b_ = bands_of(&plain);
        let high = b_[0].clone();
        let foot: Vec<Blk> = if b_.len() > 1 && b_[b_.len() - 1].iter().all(one_line) { b_[b_.len() - 1].clone() } else { vec![] };
        let both: Vec<Blk> = high.iter().chain(&foot).cloned().collect();
        let rest = word_sois(&others(&both));
        if !rest.is_empty() && high.iter().all(|b| b.r().frame.is_none())
            && word_sois(&high).into_iter().min().unwrap() > rest.iter().copied().max().unwrap() {
            for b in &high {
                b.w().header = true;
            }
            // a page whose running head stream writes after the body writes its footer after that, last of all: the
            // footer »Non-Financial Statement 2025 | 241« under the tabs and the body, which stood as the last row of
            // the table above it. Without a running head written after the body, the lowest band written last is the
            // last row of a table that stream writes from the top
            if !foot.is_empty() && word_sois(&foot).into_iter().min().unwrap() > word_sois(&others(&foot)).into_iter().max().unwrap() {
                for b in &foot {
                    b.w().footer = true;
                }
            }
        }
        // and where stream writes it first, as it writes a footer first, it stands apart from what is under it by its
        // air: lines, farther above the band under them than WIDE times their height - »Corporate Governance |
        // Vergütungsbericht 2025« over the table of the board's pay, »ModaLens: image sensitivity in report-conditioned
        // medical VLMs | 22« over a table at the top of the page stood as the tables' first rows. A title written first
        // over the text under it stands nearer
        else if !rest.is_empty() && b_.len() > 1 && high.iter().all(one_line)
            && word_sois(&high).into_iter().max().unwrap() < rest.iter().copied().min().unwrap()
            && py::min_of(high.iter().map(|b| b.r().bottom())) - py::max_of(b_[1].iter().map(|b| b.r().top()))
                > WIDE * py::max_of(high.iter().flat_map(|b| b.r().boxes.iter().map(|x| x.r().lh()).collect::<Vec<_>>())) {
            for b in &high {
                b.w().header = true;
            }
        }
    }
    // and the page's footer written last stands apart by its air as well, where no running head is written after the
    // body: lines, written after everything else on the page, farther below the band over them than WIDE times their
    // height, and farther than the page's bands stand from each other by more than their height - »3496—VOLUME 44A,
    // AUGUST 2013 | METALLURGICAL AND MATERIALS TRANSACTIONS A«, 24.8 pt under the two layout columns of a paper whose
    // bands stand 1.7 to 11 pt apart, made them a table of two rows. The last row of a table that stream writes from
    // the top stands as near as its rows stand to each other: the last entry of a table of contents set 29 pt apart
    if !plain.is_empty() && !plain.iter().any(|b| b.r().footer) {
        let b_ = bands_of(&plain);
        let foot = b_[b_.len() - 1].clone();
        let rest = word_sois(&others(&foot));
        // band a over band b
        let air = |a: &[Blk], b: &[Blk]| py::min_of(a.iter().map(|x| x.r().bottom())) - py::max_of(b.iter().map(|x| x.r().top()));
        let lhs: Vec<f64> = foot.iter().flat_map(|b| b.r().boxes.iter().map(|x| x.r().lh()).collect::<Vec<_>>()).collect();
        let lh = if lhs.is_empty() { 0.0 } else { py::max_of(lhs) };
        let apart: Vec<f64> = if b_.len() >= 2 { (0..b_.len() - 2).map(|k| air(&b_[k], &b_[k + 1])).collect() } else { vec![] };
        if !rest.is_empty() && b_.len() > 1 && foot.iter().all(one_line)
            && word_sois(&foot).into_iter().min().unwrap() > rest.iter().copied().max().unwrap()
            && air(&b_[b_.len() - 2], &foot) > py::max(WIDE * lh, if apart.is_empty() { 0.0 } else { py::median(apart.iter().copied()) + lh }) {
            for b in &foot {
                b.w().footer = true;
            }
        }
    }
    // and the page's lines that stand on other pages too, in the same words at the same height (repeats::mark), are its
    // own at its edges, whatever order stream writes them in: its highest band, where all of it repeats, is its running
    // head, and its lowest bands, as far up as all of them repeat, its footer - »Consolidated Financial Statements of
    // the Nestlé Group 2025 | 165« was the last row of the table over it, and the two lines of a footer the last two. A
    // line that repeats beside one that does not is no edge's: a cell of a table that goes on from page to page beside
    // a value, »上期发生额« in a table's head. And a running head or a footer is short, as a running head is (heads::SHORT
    // lines at most): more lines that repeat at the foot of a page are a page shown again, the agenda of a deck before
    // each of its parts, its items each on a line of their own
    //
    // Where the highest band holds the text's first lines as well, the blocks in it that repeat and begin over the
    // text - their first line wholly over the first line of each block in the band that does not repeat - are the
    // running head beside it: »19. november 2025 | Side 2 af 6« beside the text's first two lines. And the same at the
    // foot: the blocks in the lowest band that repeat and end under the text beside them are its footer. A block that
    // repeats and counts the pages (Repeat.counts) is the page's own where it stands beside the text as well: »5.
    // november 2025 | Side 3 af 3« beside the first item of a list was the list's third column. It stands beyond the
    // page's text, where none of it stands over or under it: the number of a table, one on each page, stands over the
    // table (its title beside it). The cell of a table that goes on from page to page does not count them. And a block
    // beside it that repeats but for its signs and numbers (repeated_but_signs) is the rest of its line: »Financial
    // Statements - I | 279« over each page of a report, which the page's reading takes as one line
    if plain.iter().any(|b| !repeated(b)) {
        let b_ = bands_of(&plain);
        let lines = |bands: &[Vec<Blk>]| -> usize { bands.iter().map(|bd| bd.iter().map(|b| b.r().boxes.len()).max().unwrap_or(0)).sum() };
        // a block's highest line and its lowest: (its baseline, its top)
        let edge_line = |b: &Blk, high: bool| -> (f64, f64) {
            let b = b.r();
            let x = if high { py::max_by_key(b.boxes.iter(), |x| x.r().baseline()) } else { py::min_by_key(b.boxes.iter(), |x| x.r().baseline()) };
            x.map_or((0.0, 0.0), |x| (x.r().baseline(), x.r().top()))
        };
        // the blocks of a band that repeat and stand beyond the band's other text at the page's edge, beginning over it
        // (high) or ending under it
        let counting = |b: &Blk| b.r().boxes.iter().any(|x| x.r().words.iter().any(|w| w.r().raw.as_ref().is_some_and(|r| r.r().repeats.as_ref().is_some_and(|k| k.counts))));
        let alone = |band: &[Blk]| !band.iter().any(|b| !repeated(b) && repeated_but_signs(b));
        let clear = |b: &Blk| { let (l, r) = (b.r().x(), b.r().r()); !plain.iter().any(|t| !repeated(t) && t.r().x() < r && l < t.r().r()) };
        let beyond = |band: &[Blk], high: bool| -> Vec<Blk> {
            let text: Vec<(f64, f64)> = band.iter().filter(|b| !repeated(b)).map(|b| edge_line(b, high)).collect();
            let alone = alone(band);
            band.iter()
                .filter(|b| repeated(b) && ((alone && counting(b) && clear(b)) || {
                    let (base, top) = edge_line(b, high);
                    text.iter().all(|&(tb, tt)| if high { base > tt } else { top < tb })
                }))
                .cloned()
                .collect()
        };
        // a band whose blocks that repeat stand in the columns of a table drawn on the page is a row of the table, not
        // the page's running head or footer, however much of it repeats: a rule drawn between two of them - a rule, or
        // the side of a box drawn - runs on past the band, down between the page's other text on its two sides under a
        // head (high) or up between it over a foot. The side of a box beside the text is no column's: it runs up from
        // between »ECB Monthly Bulletin March 2012« and »19« beside the box's text, with nothing on its other side. The
        // head row »Forsøgsresultater | … | Jordart - Karakterisering« of the log of each boring in a geotechnical
        // report stands at the same height on each page, in the columns of the log, each drawn as a box from the head
        // down to the log's foot
        let drawn_row = |band: &[Blk], high: bool| -> bool {
            let rep: Vec<&Blk> = band.iter().filter(|b| repeated(b)).collect();
            if rep.len() < 2 {
                return false;
            }
            let top = py::max_of(rep.iter().map(|b| b.top()));
            let bottom = py::min_of(rep.iter().map(|b| b.r().bottom()));
            let sides = drawing.segments.iter().filter(|s| s.3 - s.1 > s.2 - s.0).map(|s| ((s.0 + s.2) / 2.0, s.1, s.3));
            drawing.verticals.iter().copied().chain(sides).any(|(x, lo, hi)| {
                rep.iter().any(|a| a.r().r() <= x) && rep.iter().any(|c| c.r().x() >= x)
                    && !rep.iter().any(|b| b.r().x() < x && x < b.r().r())
                    && lo <= bottom && hi >= top
                    && [true, false].iter().all(|&left| plain.iter().any(|t| {
                        !one_of(t, band) && if left { t.r().r() <= x } else { t.r().x() >= x }
                            && if high { t.top() < bottom && t.top() > lo } else { t.r().bottom() > top && t.r().bottom() < hi }
                    }))
            })
        };
        let head = if drawn_row(&b_[0], true) {
            vec![]
        } else if b_[0].iter().all(repeated) {
            b_[0].clone()
        } else {
            beyond(&b_[0], true)
        };
        if lines(std::slice::from_ref(&head)) <= crate::heads::SHORT {
            for b in &head {
                b.w().header = true;
            }
        }
        // and a band at the foot that begins with a note's mark is a note to the text, as the document's own lines are
        // told (heads::note), however it repeats: »(2) Données TotalEnergies.«, the same note at the same place on five
        // other pages, stood over the footer. So too where it begins with a number that the page's text raises as a
        // script (scripts::scripts_of): the note's number, set where the text refers to the note - »17	The key
        // ingredients in scope for KPI #15 …«, the same note under four pages, its number raised after »key
        // ingredients« in the text over it
        let raised: crate::maps::HashSet<String> = words.iter()
            .filter(|w| w.r().raw.as_ref().is_some_and(|r| r.r().inline.as_ref().is_some_and(|runs| !runs.is_empty() && runs.iter().all(|run| run.1 & crate::glyphs::SUP != 0))))
            .map(|w| w.r().text.trim().to_string())
            .filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))
            .collect();
        let noted = |band: &[Blk]| band.iter().any(|b| {
            let text = b.r().boxes.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().text.clone()).collect::<Vec<_>>()).collect::<Vec<_>>().join(" ");
            crate::heads::note(&text) || text.split_whitespace().next().is_some_and(|first| raised.contains(first))
        });
        let mut k = b_.len();
        while k > 1 && b_[k - 1].iter().all(repeated) && !drawn_row(&b_[k - 1], false) && !noted(&b_[k - 1]) {
            k -= 1;
        }
        let foot: Vec<Blk> = if k < b_.len() {
            b_[k..].iter().flatten().cloned().collect()
        } else if drawn_row(&b_[b_.len() - 1], false) {
            vec![]
        } else {
            beyond(&b_[b_.len() - 1], false)
        };
        let foot_bands: Vec<Vec<Blk>> = if k < b_.len() { b_[k..].to_vec() } else { vec![foot.clone()] };
        if lines(&foot_bands) <= crate::heads::SHORT {
            for b in &foot {
                if !b.r().header {
                    b.w().footer = true;
                }
            }
        }
        // a block that counts the pages and stands alone beyond the page's text, nothing over or under it, is the
        // page's own in whatever band it stands: the running head »12. januar 2026 | Side 3 af 3« beside the rows of a
        // table that goes on from the page before and begins higher than it - its running head where it stands in the
        // page's upper half, its footer in the lower. So too where the blocks over and under it in its stretch across
        // the page all repeat, and the blocks in their stretches, as far as they reach: a column of the page's own
        // beside its text, each of its blocks its running head or its footer by the half it stands in - the date, the
        // case's number, the address and »www.kl.dk | Side 2 af 8« in a column beside the text of each page of a note
        // from KL after its first
        let column = |b: &Blk| -> Vec<Blk> {
            let mut col: Vec<Blk> = vec![b.clone()];
            let mut i = 0;
            while i < col.len() {
                let (l, r) = (col[i].r().x(), col[i].r().r());
                let more: Vec<Blk> = plain.iter().filter(|t| !one_of(t, &col) && t.r().x() < r && l < t.r().r()).cloned().collect();
                col.extend(more);
                i += 1;
            }
            col
        };
        // the page's upper half: over the middle of the page's height (Drawing.page) - h is the height of its glyphs
        let upper = |b: &Blk| b.top() > drawing.page.1 / 2.0;
        for band in &b_ {
            if !alone(band) {
                continue;
            }
            for b in band {
                if !(repeated(b) && counting(b) && !b.r().header && !b.r().footer) {
                    continue;
                }
                let col = column(b);
                if col.iter().all(|c| repeated(c) && !c.r().footer && !c.r().header || one_of(c, std::slice::from_ref(b)))
                    && col.iter().all(|c| c.r().boxes.len() <= crate::heads::SHORT) {
                    for c in &col {
                        if upper(c) {
                            c.w().header = true;
                        } else {
                            c.w().footer = true;
                        }
                    }
                }
            }
        }
    }
    // and a line alone at the page's side, in a fill that runs to the page's edge beside the text, is a tab at the
    // page's edge - the number of the chapter on each of its pages - and the page's own, as a running head is: its
    // running head where it stands in the page's upper half, its footer in the lower. »10« on the green tab at the edge
    // of the pages of a chapter stood as a cell beside the dashes of a list, and the last line of one item went with
    // the next. The fill stands beside the text: none of the page's other text stands in its stretch across the page,
    // as it does in a band across the page's head or on a page set on a ground of colour
    let (w, page_h) = drawing.page;
    let (lo, hi) = if drawing.mirror { (-w, 0.0) } else { (0.0, w) };
    let upper = |b: &Blk| b.top() > page_h / 2.0;
    for b in &plain {
        let tab = drawing.fill.iter().any(|f| {
            (f.0 <= lo + 1.0 || f.2 >= hi - 1.0) && f.0 <= b.r().x() && b.r().r() <= f.2 && f.1 <= b.r().bottom() && b.r().top() <= f.3
                && !plain.iter().any(|t| !one_of(t, std::slice::from_ref(b)) && t.r().x() < f.2 && f.0 < t.r().r())
        });
        if tab && b.r().boxes.len() == 1 && !b.r().header && !b.r().footer {
            if upper(b) {
                b.w().header = true;
            } else {
                b.w().footer = true;
            }
        }
    }
    // a block that counts the pages (Repeat.counts: a number that goes up with them, in one piece with its words),
    // whose words are set larger than all of the page's text - not about its size (heads::SAME_SIZE) - is the page's
    // title, numbered as the pages are, and none of the page's edges, whatever rule above took it for one:
    // »Vielsesritual – nr. 2« set at 36 points over the second of five rituals, one on each page, their text set at 13,
    // and written after the text. A running head that numbers the pages is set in about the size of the page's text:
    // »56240 Federal Register / Vol. 75, …« at 10 points over text at 9. A page's number set large is no title's: »469«
    // at 12 points after »TotalEnergies — Document d'enregistrement universel 2025« at 7.5, in its block on the odd
    // pages, the page's text at 7.5 to 9
    let text_size = plain.iter().filter(|b| !repeated(b))
        .flat_map(|b| b.r().boxes.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().em()).collect::<Vec<_>>()).collect::<Vec<_>>())
        .fold(0.0, f64::max);
    let titled = |b: &Blk| {
        let words = || b.r().boxes.iter().flat_map(|x| x.r().words.clone()).collect::<Vec<_>>().into_iter();
        let counts = words().any(|w| w.r().raw.as_ref().is_some_and(|r| r.r().repeats.as_ref().is_some_and(|k| k.counts)));
        text_size > 0.0 && counts && words().any(|w| w.r().text.chars().any(crate::unicode::isalpha) && crate::heads::SAME_SIZE * w.r().em() > text_size)
    };
    for b in &plain {
        if titled(b) {
            let mut b = b.w();
            b.header = false;
            b.footer = false;
        }
    }
    Reading { words, unit, h, drawing, hidden_words, hosts, runs, lines, bars, blocks, margin, keep, numbers, parts }
}

/// A picture's or a chart's place among the page's parts: (its first part, the part after its last, its frame).
pub type Picture = (usize, usize, Option<(f64, f64, f64, f64)>);

/// read_page's parts in their reading order, with a picture's and a chart's text read inside it (page_parts): the
/// parts, and the places of the pictures and of the charts among them.
pub struct Parts {
    pub parts: Vec<Part>,
    pub pictures: Vec<Picture>,
    pub charts: Vec<Picture>,
}

/// read_page from the page's blocks to its parts in reading order: the tables in a grid in place of what the distances
/// read of them, two tables side by side cut apart (framed_apart) and then each cut where its head comes again - the
/// head of the balance sheet comes again over the cash flow statement under it on the left of a page, which the two
/// sides together do not show -, the turned text in the margin after the page, and a picture's and a chart's text read
/// as text inside it (the code is read_page's, as it stands there).
pub fn page_parts(rd: &Reading) -> Parts {
    // a part of the page set straight is read as a page of its own, and stands in the page's layout as one block, its
    // box (as a picture does, figures_of): the minute laid on the poster stands between the heading over it and the
    // section under it, which without it were one table
    let mut own: Vec<Vec<Blk>> = vec![vec![]; rd.parts.len() + 1];
    for b in &rd.blocks {
        own[part_of(&rd.parts, { let b = b.r(); (b.x(), b.bottom(), b.r(), b.top()) }).map_or(0, |i| i + 1)].push(b.clone());
    }
    let mut blocks = own[0].clone();
    let mut held: HashMap<u64, Vec<Blk>> = HashMap::default();
    for (i, k) in rd.parts.iter().enumerate() {
        // a part read as one block is a block of the page: »S. 1/1« set at -1 degree in the last cell of a drawing's
        // title block, which as a part of its own broke the table's last row
        if own[i + 1].len() <= 1 {
            blocks.extend(own[i + 1].iter().cloned());
            continue;
        }
        let mut bs: Vec<crate::layout::Bx> = own[i + 1].iter().flat_map(|e| e.r().boxes.clone()).collect();
        bs.sort_by_key(|b| b.r().soi());
        let b: Blk = crate::records::Rec::new(crate::blocks::Block { frame: Some(*k), blocks: Some(own[i + 1].clone()), ..crate::blocks::Block::new(bs) });
        held.insert(b.id(), own[i + 1].clone());
        blocks.push(b);
    }
    let mut ps = blocks_parts(rd, &blocks, &held, true);
    split_at_images(&mut ps, &rd.drawing, rd.h);
    ps
}

/// A table does not run on across an image: an image that stands between two of its rows, wholly under the one and over
/// the other, and reaches over all of its gutters, ends the table, and the rows under the image are a table of their
/// own - the screenshot between the fifth and the sixth item of a list stood after all eight of them, the list written
/// as one. In a table that is a list in its shape, a mark alone or nothing in the first column of each row, an image
/// that stands under the items' text and reaches past its last gutter does too: the photo of the microphone, set in
/// under the text of item 2, stood after item 3. The images are those the page shows (images_of). A table drawn as a
/// grid (Table.slots) is one by its rules and stays one, and an image no taller than the page's glyphs is a rule drawn
/// as an image, which a table has between its rows: the line under »All tasks« in a table, 3 pt high.
fn split_at_images(ps: &mut Parts, drawing: &Drawing, h: f64) {
    let images = shown_images(drawing, h);
    if images.is_empty() {
        return;
    }
    let mut n = 0;
    while n < ps.parts.len() {
        let cut = ps.parts[n].table().filter(|t| t.r().slots.is_none() && !t.r().gutters.is_empty()).and_then(|t| {
            let t = t.r();
            let lo = py::min_of(t.gutters.iter().map(|g| g.0));
            let hi = py::max_of(t.gutters.iter().map(|g| g.1));
            // its first column holds a mark alone or nothing in each row: the table is a list in its shape
            let listed = t.rows.iter().all(|r| r.r().cells.iter().filter(|c| c.rt() <= lo).all(|c| {
                let words: Vec<Wd> = c.r().boxes.iter().flat_map(|b| b.r().words.clone()).collect();
                words.is_empty() || words.len() == 1 && crate::boundaries::is_bullet(&words[0].r())
            }));
            (1..t.rows.len()).find(|&k| {
                let over = py::min_of(t.rows[k - 1].r().cells.iter().map(|c| c.r().bottom()));
                let under = py::max_of(t.rows[k].r().cells.iter().map(|c| c.top()));
                // the images between the two rows, those side by side that touch as one: a row of video frames, each an
                // image of its own between the rules that part them, stands across the table as one image does
                let between: Vec<crate::paint::Box4> = images.iter().copied().filter(|b| b.3 - b.1 > h && b.3 <= over && b.1 >= under).collect();
                crate::drawing::tiles(&between, h, &[], &[]).iter().any(|b| (b.0 <= lo || listed) && b.2 >= hi)
            })
        });
        if let Some(k) = cut {
            // each half keeps the table's gutters: its columns are the table's, and it is a part of the table cut by
            // the image (Table.cut). A half of one row is a row, as regions_of gives one - no table of one row - but
            // where a mark alone stands in its first column (boundaries::is_bullet), an item of the list the image
            // stands in: »الشكل | 7«, the caption under a figure, is a row, »4. | Der skal være en klar aftale …« the
            // list's fourth item
            let halves: Vec<Vec<Part>> = {
                let t = ps.parts[n].table().unwrap().r();
                let first = py::min_of(t.gutters.iter().map(|g| g.0));
                let marked = |r: &crate::parts::Rw| r.r().cells.iter().filter(|c| c.rt() <= first).any(|c| {
                    let words: Vec<Wd> = c.r().boxes.iter().flat_map(|b| b.r().words.clone()).collect();
                    words.len() == 1 && crate::boundaries::is_bullet(&words[0].r())
                });
                let half = |rows: &[crate::parts::Rw]| -> Vec<Part> {
                    if rows.len() == 1 && !marked(&rows[0]) {
                        return vec![Part::Row(rows[0].clone())];
                    }
                    vec![Part::Table(crate::records::Rec::new(crate::parts::Table {
                        rows: rows.to_vec(), gutters: t.gutters.clone(), passes: t.passes, cut: true, ..Default::default()
                    }))]
                };
                vec![half(&t.rows[..k]), half(&t.rows[k..])]
            };
            let (a, b) = (halves[0].len(), halves[1].len());
            ps.parts.splice(n..n + 1, halves.into_iter().flatten());
            for x in ps.pictures.iter_mut().chain(ps.charts.iter_mut()) {
                if x.0 > n {
                    x.0 += a + b - 1;
                }
                if x.1 > n {
                    x.1 += a + b - 1;
                }
            }
            n += a - 1;
        }
        n += 1;
    }
}

/// The images the page shows as images of their own (images_of): not a list's bullets, not tiles of one image, not
/// set in a line of text.
pub fn shown_images(drawing: &Drawing, h: f64) -> Vec<crate::paint::Box4> {
    let shown: Vec<crate::paint::Box4> = drawing.images.iter().copied().filter(|b| !drawing.bullets.contains(b)).collect();
    crate::drawing::tiles(&shown, h, &drawing.horizontals, &drawing.verticals).into_iter().filter(|b| !drawing.inline.contains(b)).collect()
}

/// A block of lines whose words all stand on other pages too (repeats::mark), in no frame.
fn repeated(b: &Blk) -> bool {
    let b = b.r();
    b.frame.is_none() && !b.boxes.is_empty()
        && b.boxes.iter().all(|x| x.r().words.iter().all(|w| w.r().raw.as_ref().is_some_and(|r| r.r().repeats.is_some())))
}

/// A block that is not repeated (repeated) only for its words of signs and of numbers, which pieces compare by no text
/// of theirs (repeats::key): »-« and »I« in »Financial Statements - I«. Each of its other words stands on other pages
/// too, and it has one at least.
fn repeated_but_signs(b: &Blk) -> bool {
    let b = b.r();
    let words = || b.boxes.iter().flat_map(|x| x.r().words.clone());
    let marked = |w: &crate::layout::Wd| w.r().raw.as_ref().is_some_and(|r| r.r().repeats.is_some());
    let text = |w: &crate::layout::Wd| !matches!(crate::repeats::key(&w.r().text).as_str(), "" | "#");
    b.frame.is_none() && words().any(|w| text(&w) && marked(&w)) && words().all(|w| marked(&w) || !text(&w))
}

/// The page's running head and its footer (Block.header, Block.footer, page_blocks) where a block of theirs that
/// repeats (repeated) stands beside the page's text - a block that is neither - in a band with it (bands_of): taken out
/// of the page's blocks, the running head to be read before them and the footer after them, each from the top. In the
/// band they were read after the text's lines beside them, »19. november 2025 | Side 2 af 6« after the paragraph whose
/// first two lines stand beside it. A running head or a footer that is whole bands is read where the page's regions
/// read it (regions_of). The blocks: the running head's, the rest, the footer's.
fn edges_apart(blocks: &[Blk]) -> (Vec<Blk>, Vec<Blk>, Vec<Blk>) {
    let bands = bands_of(blocks);
    let head = |b: &Blk| b.r().header;
    let foot = |b: &Blk| b.r().footer && !b.r().header;
    let text = |b: &Blk| !b.r().header && !b.r().footer;
    let beside = |edge: &dyn Fn(&Blk) -> bool| bands.iter().any(|bd| bd.iter().any(|b| edge(b) && repeated(b)) && bd.iter().any(text));
    let taken = |edge: &dyn Fn(&Blk) -> bool| -> Vec<Blk> {
        if !beside(edge) {
            return vec![];
        }
        py::sorted_by_key(blocks.iter().filter(|b| edge(b)).cloned().collect::<Vec<_>>(), |b| (-b.top(), b.x()))
    };
    let (front, back) = (taken(&head), taken(&foot));
    let rest: Vec<Blk> = blocks.iter().filter(|b| !one_of(b, &front) && !one_of(b, &back)).cloned().collect();
    (front, rest, back)
}

/// The page's parts as the regions read them (regions_of), with the blocks of its running head that they read after the
/// page's text read with the head's first blocks, before the text, and the blocks of its footer that they read before
/// the text read with its last, after it, each in the order the regions read them. A running head that is whole bands
/// stands in the regions, but a gutter between the page's columns that goes up through it parts it: the right half of
/// the tabs over a page in two columns was read with the right column, after the left one, and the footer under the
/// left column before the right one. Only the blocks that stand on other pages too (repeated) are the page's own lines
/// at its edges for sure: a page's highest band that stream writes after its body may be the labels of a chart at the
/// top of the page, »MGG« and »22.4%« over the bars whose title is under them. A row of such blocks is the head's or
/// the footer's too: the footer's second line, »香港特別行政區 政府統計處 | Census and Statistics Department«. The head row of a
/// table that comes again on each of its pages is in the table, and stays there.
fn edges_in_place(parts: Vec<Part>) -> Vec<Part> {
    // a part's blocks: a block's own, a row's cells
    let blocks = |p: &Part| -> Vec<Blk> {
        match p {
            Part::Block(b) => vec![b.clone()],
            Part::Row(r) => r.r().cells.clone(),
            Part::Table(_) => vec![],
        }
    };
    let head = |p: &Part| { let bs = blocks(p); !bs.is_empty() && bs.iter().all(|b| b.r().header && repeated(b)) };
    let foot = |p: &Part| { let bs = blocks(p); !bs.is_empty() && bs.iter().all(|b| b.r().footer && !b.r().header && repeated(b)) };
    let lead = parts.iter().take_while(|p| head(p)).count();
    let tail = parts.iter().rev().take_while(|p| foot(p)).count();
    if lead + tail >= parts.len() {
        return parts;
    }
    let (first, middle, last) = (&parts[..lead], &parts[lead..parts.len() - tail], &parts[parts.len() - tail..]);
    let mut out: Vec<Part> = first.to_vec();
    out.extend(middle.iter().filter(|p| head(p)).cloned());
    out.extend(middle.iter().filter(|p| !head(p) && !foot(p)).cloned());
    out.extend(middle.iter().filter(|p| foot(p)).cloned());
    out.extend(last.iter().cloned());
    out
}

/// page_parts for the blocks given: the page's, with the turned text in the margin after them (page), or a part's set
/// straight; held: the blocks of each part set straight, by the block that stands for it.
fn blocks_parts(rd: &Reading, blocks: &[Blk], held: &HashMap<u64, Vec<Blk>>, page: bool) -> Parts {
    let (front, blocks, back) = if page { edges_apart(blocks) } else { (vec![], blocks.to_vec(), vec![]) };
    let blocks = &blocks[..];
    let (drawing, h) = (&rd.drawing, rd.h);
    let (verticals, horizontals) = (&drawing.verticals, &drawing.horizontals);
    let fields: Vec<crate::geometry::Box4> = drawing.fields.iter().map(|f| f.0).collect();
    let grids = grid_tables(blocks, horizontals, verticals, h, &drawing.thickness, &drawing.fill, &drawing.shown_across(), &fields, &shown_images(drawing, h), drawing.edges);
    let parts = if blocks.is_empty() { vec![] } else { crate::tables::heads_over(in_grids(singles(regions_of(blocks, verticals, horizontals, false), blocks), &grids), verticals, horizontals, &drawing.fill) };
    // a box drawn around a side is its frame: the straight lines it is drawn with, its top and its bottom, are rules
    // (framed_apart). A line that is a rule already is that one rule
    let thick = crate::drawing::RULE_THICK;
    let mut edges: Vec<Rule> = horizontals.clone();
    edges.extend(drawing.segments.iter().filter(|s| s.2 - s.0 > s.3 - s.1).map(|&(l, b, r, t)| ((b + t) / 2.0, l, r))
        .filter(|e| !horizontals.iter().any(|h| (h.0 - e.0).abs() <= thick && (h.1 - e.1).abs() <= thick && (h.2 - e.2).abs() <= thick)));
    // a head that comes again is cut from the rows over it (head_again) and stands over the rows under it: it is
    // their header (heads_over); a table that continues the one above it is merged with it (tables_continued); in the
    // tables after that, a label that continues in the next row is one cell (labels_joined), and a heading over the first
    // row of its group is a row of its own (headings_apart). Numbered headings are removed from the tables
    // (numbered_heads, item_headings)
    let parts = crate::tables::heads_over(head_again(crate::tables::framed_apart(parts, &edges), verticals, horizontals, &drawing.fill), verticals, horizontals, &drawing.fill);
    let parts = crate::regions::tables_continued(parts, verticals, horizontals, &drawing.fill);
    let parts = crate::tables::item_headings(crate::tables::numbered_heads(crate::tables::headings_apart(crate::tables::labels_joined(parts, horizontals, &drawing.fill), horizontals, &drawing.fill)));
    // a last row of a table, or a single row, that is the first line of the paragraph below it is moved to that paragraph
    let mut parts = crate::tables::titles_apart(crate::tables::lines_apart(crate::tables::first_lines(parts, verticals, horizontals), verticals), verticals, horizontals, &drawing.fill);
    if page {
        parts = edges_in_place(parts);
    }
    // the blocks of the head and of the footer taken apart that are the pieces of one line, each a line side by side in
    // a band, are read as that line, as the regions read a band: the two pieces of a running head, »اتّ ثقبي داء الم |
    // الأفريقي البشري«, stood as two sections where a tab at the page's edge took the head apart, and the next page's
    // head, which stands as one line, was not told the same
    let edge = |bs: Vec<Blk>| -> Vec<Part> {
        let mut out: Vec<Part> = vec![];
        for bd in bands_of(&bs) {
            if bd.len() > 1 && bd.iter().all(|b| b.r().boxes.len() == 1) {
                out.push(Part::Row(crate::parts::Row::new(py::sorted_by_key(bd, |c| c.x()))));
            } else {
                out.extend(py::sorted_by_key(bd, |b| (-b.top(), b.x())).into_iter().map(Part::Block));
            }
        }
        out
    };
    parts.splice(0..0, edge(front));
    parts.extend(edge(back));
    if page {
        parts.extend(py::sorted_by_key(rd.margin.iter().cloned(), |b| (-b.top(), b.x())).into_iter().map(Part::Block));
    }
    // a picture - a figure where nothing is drawn but images - stands as one block in the page's layout, and its text
    // is read as text inside it: the years over their events in the timeline beside a photo, where the stream gives
    // each year after its event and so does a chart (charts_of), whose text is read inside its region: its values with
    // their labels
    let (mut pictures, mut charts, mut flat): (Vec<Picture>, Vec<Picture>, Vec<Part>) = (vec![], vec![], vec![]);
    for d in parts {
        let Some(b) = d.block().cloned() else {
            flat.push(d);
            continue;
        };
        if let Some(inner) = held.get(&b.id()) {
            let p = blocks_parts(rd, inner, &HashMap::default(), false);
            let at = flat.len();
            pictures.extend(p.pictures.iter().map(|x| (x.0 + at, x.1 + at, x.2)));
            charts.extend(p.charts.iter().map(|x| (x.0 + at, x.1 + at, x.2)));
            flat.extend(p.parts);
            continue;
        }
        let (picture, chart, frame) = { let r = b.r(); (r.picture, r.chart, r.frame) };
        let inner_blocks: Vec<Blk> = b.r().blocks.clone().unwrap_or_default();
        if picture && !inner_blocks.is_empty() {
            let inner = singles(regions_of(&inner_blocks, verticals, horizontals, false), &inner_blocks);
            pictures.push((flat.len(), flat.len() + inner.len(), frame));
            flat.extend(inner);
        } else if chart {
            let (plot, notes_ids, axis_ids) = { let r = b.r(); (r.plot.unwrap(), r.notes.clone().unwrap_or_default(), r.axis.clone().unwrap_or_default()) };
            // the chart's title and its unit over it first, as a reader reads them: inside the chart, »Absence due to
            // illness« and »Unit = days« stood after the first year's values. Not the values over the bars, which are
            // read with their labels
            let over: Vec<Blk> = inner_blocks.iter().filter(|c| {
                let r = c.r();
                r.frame.is_none() && !r.boxes.is_empty() && (c.bottom() + c.top()) / 2.0 >= plot.3 && !notes_ids.contains(&c.id())
                    && r.boxes.iter().all(|x| text_box(&x.r()))
                    && !r.boxes.iter().all(|x| x.r().words.first().is_some_and(|w| w.r().text.chars().any(unicode::isdigit)))
            }).cloned().collect();
            // and its axis apart, the rest in bands from the top (regions_of)
            let axis: Vec<Blk> = inner_blocks.iter().filter(|c| {
                let r = c.r();
                r.frame.is_none() && !r.boxes.is_empty() && r.boxes.iter().all(|x| x.r().words.iter().all(|w| axis_ids.contains(&w.id())))
            }).cloned().collect();
            let oa: Vec<Blk> = over.iter().chain(&axis).cloned().collect();
            let notes: Vec<Blk> = inner_blocks.iter().filter(|c| notes_ids.contains(&c.id()) && !one_of(c, &oa)).cloned().collect();
            let oan: Vec<Blk> = oa.iter().chain(&notes).cloned().collect();
            let rest: Vec<Blk> = inner_blocks.iter().filter(|c| !one_of(c, &oan)).cloned().collect();
            let rest = bar_charts(&rest, &drawing.fill);
            let mut inner: Vec<Part> = vec![];
            for part in [&over, &notes, &axis] {
                if !part.is_empty() {
                    inner.extend(singles(regions_of(part, verticals, horizontals, false), part));
                }
            }
            inner.extend(singles(regions_of(&rest, verticals, horizontals, true), &rest));
            pictures.push((flat.len(), flat.len() + inner.len(), frame));
            charts.push(pictures[pictures.len() - 1]);
            flat.extend(inner);
        } else if !picture {
            flat.push(d);
        }
    }
    // and a figure's legend is the figure's
    let (flat, pictures, charts) = legends_of(flat, pictures, charts, drawing, h);
    Parts { parts: flat, pictures, charts }
}

/// The parts in the order their numbered heads give, where the reading puts them out of it: a head is a part's first
/// line (the line of its first box) that begins with a number, »3.« or »12«, and has words after it, set apart from
/// what it heads - the style most of the rest of its piece's letters are set in is none of its own - and the heads of
/// one look (the style most of their letters are set in) with numbers each its own, one after the other (each one more
/// than the one before), are a series. Where stream writes the series' heads in the order of their numbers and the
/// layout's reading does not, the numbers and stream say the same against the geometry, and each head is read in its
/// number's place with its piece: the head's part and the parts after it in the reading that stand under it, from its
/// left edge on (to half a line height), up to the next head of the series. The pieces must follow each other in the
/// reading, one after the other, so that only they move, and a picture or a chart stays within one. On a slide of three
/// panels, »1. DET, ET MENNESKE SER« and »2. DET, PARSEREN UDLEDER« side by side with rules over them and »3. DET,
/// SPROGMODELLEN SVARER« under the first, stream writes the heads 1, 2, 3, and the layout columns read 1, 3, 2: panel
/// 2's code block, legend and conclusion came after panel 3's answers. Two columns of text whose sections run on from
/// the left column into the right read their heads in order, and nothing moves; nor where stream writes a series out of
/// its numbers' order - a column of steps 3 and 4 beside a new list's 1 and 2 - for there the numbers say nothing of
/// the order. Returns the new order (the parts' places in the reading as it was) and the pieces' first parts.
pub fn numbers_order(parts: &[Part], pictures: &[Picture], charts: &[Picture]) -> Option<(Vec<usize>, Vec<usize>)> {
    use crate::layout::Wd;
    use crate::records::Styles;
    type Look = (String, Option<crate::records::F>, i64, Option<(u32, u32, u32)>);
    let words = |d: &Part| -> Vec<Wd> { crate::images::boxes_in(d).iter().flat_map(|x| x.r().words.clone()).collect() };
    let styles = |ws: &[Wd]| -> Styles {
        let mut out = Styles::default();
        for w in ws {
            for (k, n) in w.r().raw.as_ref().and_then(|r| r.r().styles.clone()).unwrap_or_default() {
                *out.entry(k).or_default() += n;
            }
        }
        out
    };
    let most = |s: &Styles| -> Option<Look> { py::max_by_key(s.iter(), |(_, n)| **n).map(|(k, _)| k.clone()) };
    let number = |t: &str| -> Option<u64> {
        let digits = t.strip_suffix('.').unwrap_or(t);
        (!digits.is_empty() && digits.len() <= 3 && digits.chars().all(|c| c.is_ascii_digit())).then(|| digits.parse().ok()).flatten()
    };
    // each part's head line: (its part, its number, its left edge, its top, its line height, its place in stream, its
    // look, its styles, the part's other words)
    struct Head { at: usize, n: u64, left: f64, top: f64, lh: f64, soi: usize, look: Look, line: Styles, rest: Vec<Wd> }
    let mut heads: Vec<Head> = vec![];
    for (at, d) in parts.iter().enumerate() {
        // its first line: the line its first box stands on - not the words that stand highest, an exponent's »2« or a
        // fraction's »1« over a formula's line
        let bs = crate::images::boxes_in(d);
        let Some(first) = bs.first() else { continue };
        let on = first.r().line().id();
        let mut line: Vec<Wd> = bs.iter().filter(|x| x.r().line().id() == on).flat_map(|x| x.r().words.clone()).collect();
        let rest: Vec<Wd> = bs.iter().filter(|x| x.r().line().id() != on).flat_map(|x| x.r().words.clone()).collect();
        line.sort_by(|a, b| a.r().x.total_cmp(&b.r().x));
        let Some(top) = line.iter().max_by(|a, b| (a.r().y + a.r().lh).total_cmp(&(b.r().y + b.r().lh))).cloned() else { continue };
        let (y, lh) = (top.r().y, top.r().lh);
        if line.len() < 2 || line.iter().any(|w| w.r().degrees != 0.0) {
            continue;
        }
        let Some(n) = number(&line[0].r().text) else { continue };
        let st = styles(&line);
        let Some(look) = most(&st) else { continue };
        let left = line[0].r().x;
        let soi = line.iter().map(|w| w.r().soi).min().unwrap();
        heads.push(Head { at, n, left, top: y + lh, lh, soi, look, line: st, rest });
    }
    let mut looks: Vec<Look> = vec![];
    for h in &heads {
        if !looks.contains(&h.look) {
            looks.push(h.look.clone());
        }
    }
    let mut found: Option<(Vec<usize>, Vec<usize>)> = None;
    for look in looks {
        let series: Vec<&Head> = heads.iter().filter(|h| h.look == look).collect();
        let numbers: Vec<u64> = series.iter().map(|h| h.n).collect();
        let mut seen = numbers.clone();
        seen.sort();
        seen.dedup();
        // a series counts on: its numbers one after the other, each one more than the one before - not a running head's
        // page number »89« and a footnote's »1« in the same type
        if series.len() < 2 || seen.len() < series.len() || !seen.windows(2).all(|p| p[1] == p[0] + 1) || numbers.windows(2).all(|p| p[0] < p[1]) {
            continue;
        }
        let mut by_stream: Vec<&&Head> = series.iter().collect();
        by_stream.sort_by_key(|h| h.soi);
        if !by_stream.windows(2).all(|p| p[0].n < p[1].n) {
            continue;
        }
        // each head's piece: its part and the parts after it under it, up to the next head of the series
        let starts: Vec<usize> = series.iter().map(|h| h.at).collect();
        let mut pieces: Vec<(u64, usize, usize)> = vec![];
        let mut apart = true;
        for h in &series {
            let mut end = h.at + 1;
            while end < parts.len() && !starts.contains(&end) {
                let (l, _, _, t) = crate::tables::span_of(&parts[end]);
                if l < h.left - h.lh / 2.0 || t > h.top {
                    break;
                }
                end += 1;
            }
            // set apart from what it heads
            let mut under: Vec<Wd> = h.rest.clone();
            for d in &parts[h.at + 1..end] {
                under.extend(words(d));
            }
            if most(&styles(&under)).is_some_and(|m| h.line.contains_key(&m)) {
                apart = false;
            }
            pieces.push((h.n, h.at, end));
        }
        let mut tiled = pieces.clone();
        tiled.sort_by_key(|p| p.1);
        if !apart || !tiled.windows(2).all(|p| p[0].2 == p[1].1) {
            continue;
        }
        let (s, e) = (tiled[0].1, tiled[tiled.len() - 1].2);
        // a picture or a chart within one piece, or outside them all
        let within = |&(lo, hi, _): &Picture| hi <= s || lo >= e || tiled.iter().any(|p| p.1 <= lo && hi <= p.2);
        if !pictures.iter().chain(charts).all(within) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        let mut order: Vec<usize> = (0..s).collect();
        let mut sorted = pieces.clone();
        sorted.sort();
        for (_, a, z) in sorted {
            order.extend(a..z);
        }
        order.extend(e..parts.len());
        found = Some((order, starts));
    }
    found
}

/// The order - one flow, and everything goes through all of it. The page's sections in the reading order (write).
///
/// Turned text stands on no line of the page's: it is read in its own direction, and its blocks stand on the page
/// where they stand (turned_blocks). The hidden text stands where it stands on the page, in its line or as a section
/// of its own, in marks that say the ways it is hidden (hidden_places, hidden_sections).
pub fn read_page(doc: &Document, n: usize, page: &Page, links: &[Link], own: Option<&Own>) -> Vec<crate::writer::Sec> {
    // the line numbers are taken out of the lines and written in them (line_numbers), where each stands with a line
    // of text that is written as a line - a paragraph's, a heading's; where one does not (a line in a table, a formula,
    // a figure, code), the page is read with the numbers in its lines, and none is lost
    read_page_as(doc, n, page, links, own, true, false).unwrap_or_else(|| read_page_as(doc, n, page, links, own, false, false).unwrap())
}

/// Whether a page read without its OCR layer (scan false) is a scan, so that read_page reads it again with the layer
/// as its text. The page must have an OCR layer (hidden_glyphs), at most three images (touching images count as one,
/// images_of), the images must cover at least half of what the page shows (its visible words and images), and the
/// centre of every hidden word must lie on an image. Everything is measured on the page's 0-1000 grid.
pub fn scanned(rd: &Reading, page: &Page) -> bool {
    let layer = |w: &crate::layout::Wd| w.r().raw.as_ref().is_some_and(|r| crate::records::yes(r.r().ocr));
    if !rd.hidden_words.iter().any(layer) {
        return false;
    }
    let ps = page_parts(rd);
    scanned_with(rd, page, &crate::images::images_of(&rd.drawing, rd.h, &ps.parts, &ps.pictures))
}

/// scanned, given the page's images (images_of) when the caller has them already.
fn scanned_with(rd: &Reading, page: &Page, images: &[(usize, (f64, f64, f64, f64), bool)]) -> bool {
    let layer = |w: &crate::layout::Wd| w.r().raw.as_ref().is_some_and(|r| crate::records::yes(r.r().ocr));
    if !rd.hidden_words.iter().any(layer) {
        return false;
    }
    let off = crate::page::box_on_grid(page, rd.drawing.direction, rd.drawing.mirror, false);
    let clip = |b: (i64, i64, i64, i64)| (b.0.max(0), b.1.max(0), b.2.min(1000), b.3.min(1000));
    let on_grid: Vec<(i64, i64, i64, i64)> = images.iter().map(|&(_, b, _)| clip(off(b.0, b.1, b.2, b.3))).collect();
    let shown: Vec<(i64, i64, i64, i64)> = rd.words.iter().map(|w| {
        let k = crate::images::glyphs(&w.r());
        clip(off(k.0, k.1, k.2, k.3))
    }).chain(on_grid.iter().copied()).filter(|b| b.0 < b.2 && b.1 < b.3).collect();
    let area = |b: &(i64, i64, i64, i64)| (b.2 - b.0).max(0) * (b.3 - b.1).max(0);
    let content = (shown.iter().map(|b| b.0).min().unwrap_or(0), shown.iter().map(|b| b.1).min().unwrap_or(0),
                   shown.iter().map(|b| b.2).max().unwrap_or(1000), shown.iter().map(|b| b.3).max().unwrap_or(1000));
    let cover: i64 = on_grid.iter().map(area).sum();
    let held = rd.hidden_words.iter().map(|w| {
        let k = crate::images::glyphs(&w.r());
        let g = off(k.0, k.1, k.2, k.3);
        ((g.0 + g.2) / 2, (g.1 + g.3) / 2)
    }).filter(|&(x, y)| (0..=1000).contains(&x) && (0..=1000).contains(&y))
        .all(|(x, y)| on_grid.iter().any(|b| b.0 <= x && x <= b.2 && b.1 <= y && y <= b.3));
    images.len() <= 3 && 2 * cover >= area(&content) && held
}

/// read_page, with the line numbers taken out of the lines or not (numbered), and the OCR layer read as the page's
/// text or hidden (scan); None where a number taken out was not written.
///
/// A file's OCR layer (hidden_glyphs) is presumed to be the scan's text only on a scan (rather once too seldom than too
/// often): three images or fewer - images that touch are one, as they are placed (images_of) - that together cover at
/// least half of the page without its margins, with all of the hidden text on the page on them. A scan may be laid as
/// two or three images with blank bands between them, and a scanned attachment as an image on a page that is blank
/// under it: the page without its margins is the box of what it shows, its visible words and its images. Measured on
/// the page's grid, 0 to 1000 each way, as the page stands, turned or not. There the page is read again with the layer
/// as its text, read as any text is, and each section of it says the image it is presumed to be read from.
fn read_page_as(doc: &Document, n: usize, page: &Page, links: &[Link], own: Option<&Own>, numbered: bool, scan: bool) -> Option<Vec<crate::writer::Sec>> {
    use crate::images::{drawings_of, empty_fields_of, fields_of, hidden_images_of, hidden_pieces, hidden_places, hidden_sections, images_of, marks_of, Hidden};
    use crate::write::{write, Given};
    let rd = page_blocks_as(doc, n, page, links, own, numbered, scan);
    let ps = page_parts(&rd);
    let mut numbers: crate::maps::HashMap<u64, Vec<(crate::layout::Bx, crate::blocks::Place)>> = crate::maps::HashMap::default();
    for (x, a, p) in &rd.numbers {
        numbers.entry(*a).or_default().push((x.clone(), *p));
    }
    let wrote = std::cell::Cell::new(0usize);
    // the boxes of the page's running head (Sect.running)
    let running: crate::maps::HashSet<u64> = rd.blocks.iter().filter(|b| b.r().header)
        .flat_map(|b| b.r().boxes.iter().map(|x| x.id()).collect::<Vec<_>>()).collect();
    // the boxes of its footer (Sect.own)
    let footing: crate::maps::HashSet<u64> = rd.blocks.iter().filter(|b| b.r().footer && !b.r().header)
        .flat_map(|b| b.r().boxes.iter().map(|x| x.id()).collect::<Vec<_>>()).collect();
    let (drawing, h) = (&rd.drawing, rd.h);
    let images = images_of(drawing, h, &ps.parts, &ps.pictures);
    let empty = empty_fields_of(drawing, h, &ps.parts, &ps.pictures);
    let drawings = drawings_of(drawing, h, &ps.parts, &ps.pictures);
    let marks = marks_of(drawing, h, &ps.parts, &ps.pictures, &drawings);
    // the marks that stand in rows and columns in no table are a drawing of their own (fields_of)
    let fields = fields_of(drawing, h, &ps.parts, &ps.pictures, &marks, &drawings);
    let marks: Vec<_> = marks.into_iter().filter(|&m| !fields.iter().any(|f| crate::charts::inside(m, f.1, 0.0))).collect();
    let drawings = crate::py::sorted_by_key(drawings.into_iter().chain(fields), |d| -d.1 .3);
    let grid = crate::page::box_on_grid(page, drawing.direction, drawing.mirror, true);
    let straight = crate::page::straight_grid(page, drawing.direction, drawing.mirror);
    let off = crate::page::box_on_grid(page, drawing.direction, drawing.mirror, false);
    if !scan && scanned_with(&rd, page, &images) {
        return read_page_as(doc, n, page, links, own, numbered, true);
    }
    let pieces: Vec<Hidden> = hidden_pieces(&rd.hidden_words);
    let (loose, tied) = hidden_places(pieces, &rd.lines, &off);
    // the parts in their numbered heads' order (numbers_order), each thing placed among them - before a part - moved with
    // its part; what stands before a piece's head stood at the end of the piece before it in the reading
    let (order, starts) = numbers_order(&ps.parts, &ps.pictures, &ps.charts).unwrap_or_else(|| ((0..ps.parts.len()).collect(), vec![]));
    let mut new_place = vec![0usize; ps.parts.len()];
    for (k, &i) in order.iter().enumerate() {
        new_place[i] = k;
    }
    let at = |i: usize| -> usize {
        if i >= order.len() {
            i
        } else if i > 0 && starts.contains(&i) {
            new_place[i - 1] + 1
        } else {
            new_place[i]
        }
    };
    let parts: Vec<Part> = order.iter().map(|&i| ps.parts[i].clone()).collect();
    let charts: Vec<Picture> = ps.charts.iter().map(|&(lo, hi, f)| (new_place[lo], new_place[lo] + hi - lo, f)).collect();
    let page_sections = |loose: &[Hidden]| -> Vec<crate::writer::Sec> {
        let hidden: Vec<(usize, crate::writer::HiddenText)> = hidden_sections(loose, &ps.parts, &ps.pictures, h).into_iter().map(|(n, p)| (at(n), p.placed(&off))).collect();
        if ps.parts.is_empty() && images.is_empty() && hidden.is_empty() && drawings.is_empty() && empty.is_empty() {
            return vec![];
        }
        wrote.set(0);
        let hidden_images = hidden_images_of(drawing, h, &ps.parts, &ps.pictures).into_iter().map(|(n, k, x)| (at(n), k, x)).collect();
        write(&parts, &Given { verticals: &drawing.verticals, horizontals: &drawing.horizontals, shown_across: &drawing.shown_across(), fills: &drawing.fill, grid: &grid, straight: &straight, mirror: drawing.mirror,
                               sha256: &drawing.sha256, bullets: &drawing.bullets, hidden_images,
                               images: images.iter().map(|&(n, k, b)| (at(n), k, b)).collect(), hidden,
                               drawings: drawings.iter().map(|&(n, k)| (at(n), k)).collect(),
                               empty: empty.iter().map(|(n, k, t)| (at(*n), *k, t.clone())).collect(), marks: marks.clone(), charts: charts.clone(),
                               numbers: &numbers, wrote: &wrote, running: &running, footing: &footing })
    };
    let sections = page_sections(&loose);
    // a word whose mark is tied to it but that is not written - a formula's, whose line is written before the page
    // is read to its end (formulas_of) - leaves its hidden text to stand on its own, as on no line
    let text = sections.iter().map(|s| crate::writer::html_of(s, &mut |_| String::new())).collect::<Vec<_>>().join("\n");
    let mut lost: Vec<Hidden> = vec![];
    // in the order they were tied
    let mut marks: Vec<&String> = vec![];
    for (m, _) in &tied {
        if !marks.contains(&m) {
            marks.push(m);
        }
    }
    for m in marks {
        let mine: Vec<&Hidden> = tied.iter().filter(|(k, _)| k == m).map(|(_, p)| p).collect();
        let seen = text.matches(m.as_str()).count();
        lost.extend(mine.into_iter().skip(seen).cloned());
    }
    let sections = if lost.is_empty() {
        sections
    } else {
        let mut all = loose.clone();
        all.extend(lost);
        page_sections(&all)
    };
    (wrote.get() == rd.numbers.len()).then_some(sections)
}
