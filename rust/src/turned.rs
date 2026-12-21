//! Turned text (step 8a): text turned against the page's reading direction, read in its own frame as the
//! page's text is read, and standing on the page as one line, one box, where its glyphs stand (turned_blocks).
use crate::blocks::{blocks_of, Block, Blk};
use crate::boundaries::boundaries_of;
use crate::drawing::{Drawing, Rule};
use crate::frame::mirrored;
use crate::garbled::mark_garbled;
use crate::geometry::{angle, rotate, rotate_box};
use crate::glyphs::NOISE;
use crate::layout::{boxes_of, gaps_of, lines_of, runs_of, Box_, Bx, Line, Ln, Wd, Word};
use crate::py;
use crate::records::{identical, next_id, RawWord, Rec, Styles, Value, W};
use crate::maps::IndexMap;
use crate::maps::{HashMap, HashSet};

/// (8a) Text turned against the page's reading direction - the heads of a table's columns set on their side, a group's
/// name standing up beside its rows, a stamp up the margin, a label slanted under a bar - is read in its own direction:
/// each word in its own frame (raw.turned, words_in_stream), and there as the page's text is read on the page, in runs,
/// lines, boxes and blocks, with the page's drawn rules turned with it where they stand at right angles to it, and with
/// the page's word gap ws (word_gap_em): turned text is set as the page's text is, and its few lines are no measure of
/// it - the names of four groups of rows, two lines in all, gave a word gap of 2.4 em, and four of them were one. Its
/// lines are read at its own line spacing: the page's, measured on the cells of a table over two lines, glued the heads
/// of four narrow columns (»Kote (m)«, »Geologi«, »Prøve«, »Nr.«), and a page whose lines are rows has none. Words
/// whose angles differ by no more than NOISE stand in one frame (the matrix's rounding). Each block then stands on the
/// page where its glyphs stand - as one line, one box with its lines in its text (Box.turned) - and is a block of the
/// page like any other: a label of the figure it stands in (figures_of), a cell of the table it stands in, in the
/// reading order where it stands. Written last on one line, the heads of the table of bonds stood after the page's
/// footer, all of them together.
///
/// keep holds the turned lines: a box holds its line by a weak reference (Box.line), and these lines stand in no
/// list of the page's, so the page keeps them here as long as it keeps their blocks.
pub fn turned_blocks(words: &[Wd], drawing: &Drawing, ws: f64, keep: &mut Vec<Ln>) -> Vec<Blk> {
    let mut groups: Vec<(f64, Vec<Wd>)> = vec![]; // (angle, its words)
    let mut sorted: Vec<&Wd> = words.iter().collect();
    sorted.sort_by_key(|w| w.r().soi);
    for w in sorted {
        let d = w.r().degrees;
        let g = groups.iter_mut().find(|g| angle(d - g.0).abs() < 45.0 && py::tan(py::radians(d - g.0)).abs() <= NOISE);
        match g {
            None => groups.push((d, vec![w.clone()])),
            Some(g) => g.1.push(w.clone()),
        }
    }
    let mut out: Vec<Blk> = vec![];
    for (a, mine) in &groups {
        let a = *a;
        let mut frame: Vec<Wd> = vec![];
        for w in mine {
            let w = w.r();
            let raw = w.raw.as_ref().unwrap().r();
            let t: W = if raw.drawn == Some(true) || raw.image.is_some() {
                // a drawn bullet or an image on the turned line stands in its frame by its box (drawn_bullets,
                // inline_images): it carries its word's keys, and with them that word's measures
                let k = rotate_box(mirrored(raw.box_.unwrap(), drawing.mirror), a);
                Rec::new(RawWord {
                    turned: None,
                    x: Some(k.0),
                    r: Some(k.2),
                    y: Some(k.1),
                    lh: Some(k.3 - k.1),
                    box_: Some(k),
                    start: Some(k.0),
                    end: Some(k.2),
                    rot: Some(0.0),
                    ..raw.copy()
                })
            } else {
                Rec::new(raw.turned.as_ref().unwrap().r().copy())
            };
            t.w().page = raw.box_;
            let tr = t.r();
            frame.push(Rec::new(Word {
                text: tr.text.clone().unwrap_or_default(),
                x: tr.x.unwrap(),
                r: tr.r.unwrap(),
                y: tr.y.unwrap(),
                lh: tr.lh.unwrap(),
                cw: tr.cw,
                soi: w.soi,
                font: w.font.clone(),
                weight: w.weight,
                italic: w.italic,
                colour: w.colour,
                link: w.link.clone(),
                degrees: 0.0,
                raw: Some(t.clone()),
                id: next_id(),
            }));
        }
        let (mut hs, mut vs): (Vec<Rule>, Vec<Rule>) = (vec![], vec![]); // the drawn rules at right angles to the text, turned into its frame
        if py::rem(a, 90.0) == 0.0 {
            let ends = drawing
                .horizontals
                .iter()
                .map(|&(y, x0, x1)| ((x0, y), (x1, y)))
                .chain(drawing.verticals.iter().map(|&(x, y0, y1)| ((x, y0), (x, y1))));
            for (mut p, mut q) in ends {
                if drawing.mirror {
                    // turned text is read as it stands on the page
                    (p, q) = ((-p.0, p.1), (-q.0, q.1));
                }
                let pts = rotate(&[p, q], a);
                let ((x0, y0), (x1, y1)) = (pts[0], pts[1]);
                if (y1 - y0).abs() < (x1 - x0).abs() {
                    hs.push(((y0 + y1) / 2.0, py::min(x0, x1), py::max(x0, x1)));
                } else {
                    vs.push(((x0 + x1) / 2.0, py::min(y0, y1), py::max(y0, y1)));
                }
            }
        }
        let lines = lines_of(&runs_of(&frame), None);
        for l in &lines {
            gaps_of(l);
        }
        boundaries_of(&lines, &vs, &hs, &[], Some(ws));
        for l in &lines {
            boxes_of(l);
        }
        mark_garbled(&lines);
        // a turned line stands on the page as one thing, its boxes with a tab between them where they stand apart: read
        // in the page's direction, the two parts of the stamp up the margin, »arXiv:1706.03762v7« and »[cs.CL] 2 Aug
        // 2023«, stood one over the other, the end first. So the frame's blocks that hold two boxes of a line that
        // stream writes one right after the other are one. Only those: the heads of two tables above each other, each
        // over its column, stand on one line in the frame, with the upper table's rows between them on the page
        let blocks = blocks_of(&lines, &hs, &[]);
        let mut parent: Vec<usize> = (0..blocks.len()).collect();
        fn root(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        let holder: HashMap<u64, usize> = blocks.iter().enumerate().flat_map(|(i, bl)| bl.r().boxes.iter().map(move |x| (x.r().id, i)).collect::<Vec<_>>()).collect();
        for l in &lines {
            let mut mine: Vec<Bx> = l.r().boxes.iter().filter(|x| holder.contains_key(&x.r().id)).cloned().collect();
            mine.sort_by(|p, q| p.r().x().partial_cmp(&q.r().x()).unwrap());
            for (u, v) in mine.iter().zip(mine.iter().skip(1)) {
                let first = v.r().words.iter().map(|w| w.r().soi).min().unwrap();
                let last = u.r().words.iter().map(|w| w.r().soi).max().unwrap();
                if first == last + 1 {
                    let rv = root(&mut parent, holder[&v.r().id]);
                    let ru = root(&mut parent, holder[&u.r().id]);
                    parent[rv] = ru;
                }
            }
        }
        let mut joined: IndexMap<usize, Vec<Bx>> = IndexMap::default();
        for (i, bl) in blocks.iter().enumerate() {
            let r = root(&mut parent, i);
            joined.entry(r).or_default().extend(bl.r().boxes.iter().cloned());
        }
        // a turned block stands on the page as one line - its own lines stand side by side, at no height of the page's:
        // one box, with its lines in its text, a line break between them (a cell writes it <br>, cell_text). Counted as
        // lines of the page, the two lines of a turned head made a band of paragraphs of the table's head
        for xs in joined.values() {
            let mut own: IndexMap<u64, Ln> = IndexMap::default();
            for x in xs {
                let l = x.r().line();
                let id = l.r().id;
                own.entry(id).or_insert(l);
            }
            let mut ls: Vec<Ln> = own.into_values().collect();
            ls.sort_by(|p, q| (-p.r().baseline()).partial_cmp(&-q.r().baseline()).unwrap());
            let mut rows: Vec<Vec<Bx>> = vec![];
            for l in &ls {
                let mut mine: Vec<Bx> =
                    xs.iter().filter(|x| identical(Some(&x.r().line()), Some(l)) && !x.r().text().is_empty()).cloned().collect();
                mine.sort_by(|p, q| p.r().x().partial_cmp(&q.r().x()).unwrap());
                if !mine.is_empty() {
                    rows.push(mine);
                }
            }
            if rows.is_empty() {
                continue;
            }
            let every: Vec<Bx> = rows.iter().flatten().cloned().collect();
            let join = |f: &dyn Fn(&Box_) -> String| {
                rows.iter().map(|mine| mine.iter().map(|x| f(&x.r())).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n")
            };
            let text = join(&|x| x.text());
            let marked = join(&|x| x.written()); // written with how it looks (styled)
            let ks: Vec<(f64, f64, f64, f64)> =
                every.iter().flat_map(|x| x.r().words.iter().map(|w| w.r().raw.as_ref().unwrap().r().page.unwrap()).collect::<Vec<_>>()).collect();
            let k = (
                py::min_of(ks.iter().map(|k| k.0)),
                py::min_of(ks.iter().map(|k| k.1)),
                py::max_of(ks.iter().map(|k| k.2)),
                py::max_of(ks.iter().map(|k| k.3)),
            );
            let mut style: IndexMap<&'static str, IndexMap<Value, i64>> = IndexMap::default();
            let mut styles: Styles = IndexMap::default();
            for x in &every {
                for w in &x.r().words {
                    let raw = w.r().raw.clone().unwrap();
                    let raw = raw.r();
                    for (key, n) in raw.style.iter().flatten() {
                        let c = style.entry(*key).or_default();
                        for (v, m) in n {
                            *c.entry(v.clone()).or_default() += m;
                        }
                    }
                    for (key, m) in raw.styles.iter().flatten() {
                        *styles.entry(key.clone()).or_default() += m;
                    }
                }
            }
            let f = every[0].r().words[0].clone();
            let f = f.r();
            let lh = py::max_of(every.iter().map(|x| x.r().lh()));
            let fraw = f.raw.as_ref().unwrap().r();
            let raw = Rec::new(RawWord {
                text: Some(text.clone()),
                x: Some(k.0),
                r: Some(k.2),
                y: Some(k.1),
                lh: Some(lh),
                box_: Some(k),
                start: Some(k.0),
                end: Some(k.2),
                style: Some(style),
                size: fraw.size,
                font: Some(f.font.clone()),
                weight: fraw.weight,
                italic: Some(f.italic),
                colour: f.colour,
                rot: Some(a),
                brk: fraw.brk.clone(),
                piece: None,
                mono: Some(false),
                inline: Some(vec![]),
                marked: Some(marked),
                styles: Some(styles),
                // the block draws ink where one of its words does: one an OCR layer's words make draws none (data-ocr)
                painted: Some(every.iter().any(|x| x.r().words.iter().any(|w| w.r().painted()))),
                // and it is an OCR layer's where all of its words are (data-ocr)
                ocr: every.iter().all(|x| x.r().words.iter().all(|w| w.r().raw.as_ref().is_some_and(|r| crate::records::yes(r.r().ocr)))).then_some(true),
                ..RawWord::new()
            });
            let p = Rec::new(Word {
                text,
                x: k.0,
                r: k.2,
                y: k.1,
                lh,
                cw: f.cw,
                soi: every.iter().map(|x| x.r().soi()).min().unwrap(),
                font: f.font.clone(),
                weight: f.weight,
                italic: f.italic,
                colour: f.colour,
                link: None,
                degrees: a,
                raw: Some(raw),
                id: next_id(),
            });
            let line = Rec::new(Line { runs: vec![], ref_: p.clone(), words: vec![p.clone()], gaps: vec![], boxes: vec![], glued: HashSet::default(), id: next_id() });
            let b = Rec::new(Box_ {
                words: vec![p],
                line: line.downgrade(),
                formula_box: every.iter().any(|x| x.r().formula_box),
                garbled: every.iter().any(|x| x.r().garbled),
                turned: a,
                id: next_id(),
            });
            line.w().boxes = vec![b];
            out.push(Rec::new(Block::new(line.r().boxes.clone())));
            keep.push(line);
        }
    }
    out
}
