//! A look inside: what digpdf has at a step of the reading, for each page of a PDF, one line of JSON a page -
//! the same text for the same reading, so two builds can be compared step by step.
//!
//!     stage STEP FILE.pdf [PAGE,PAGE,...]
use digpdf::dump::{obj, to_string, Raw};
use digpdf::{apart, bands, blocks, grids, parts, read, regions, boundaries, charts, drawing, figures, file, formulas, py, turned, garbled, fonts, frame, glyphs, hidden, layout, page, shapes, stream, words};
use digpdf::records::{RawWord, Style, Styles, Value, G, W};
use digpdf::maps::HashMap;
use digpdf::maps::IndexMap;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    digpdf::apart::serve_if_asked();
    if args.len() < 3 {
        eprintln!("usage: stage STEP FILE.pdf [PAGE,PAGE,...] | stage references src/references.bin");
        std::process::exit(2);
    }
    let (step, path) = (args[1].as_str(), args[2].as_str());
    if step == "references" {
        // stage references src/references.bin: the reference shapes drawn with this pdfium, packed for digpdf
        let drawn = digpdf::apart::references();
        std::fs::write(path, digpdf::shapes::packed_references(&drawn)).expect("written");
        println!("{} references", drawn.len());
        return;
    }
    let only: Option<Vec<usize>> = args.get(3).map(|ps| ps.split(',').map(|p| p.parse().expect("a page number")).collect());
    let opened = match file::opened(std::path::Path::new(path)) {
        Ok(o) => o,
        Err(e) => {
            println!("{}", to_string(&vec![("unreadable", e.0)]));
            return;
        }
    };
    let Some(doc) = opened.doc else {
        println!("{}", to_string(&vec![("pages", 0usize)]));
        return;
    };
    let own = glyphs::Own::new(opened.data.clone());
    // each page drawn as the reading draws it, with its repeats (repeats::of_document)
    let repeats = digpdf::repeats::of_document(&doc);
    let drawn = |n: usize| page::drawn_page(&doc, n).map(|(mut pg, links)| {
        pg.repeats = repeats[n].clone();
        (pg, links)
    });
    for n in 0..doc.len() {
        if only.as_ref().is_some_and(|ps| !ps.contains(&(n + 1))) {
            continue;
        }
        let mut out = String::new();
        match step {
            "page" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, links)) => {
                    let shown = page::shown(&pg);
                    obj(&mut out, &[("page", &(n + 1)), ("links", &links), ("box", &shown), ("size", &pg.size()),
                                    ("rotation", &pg.rotation()), ("weights", &fonts::font_programs(&pg).weights)]);
                }
            },
            "hidden" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, _links)) => {
                    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let tp = page::text_page(&pg).expect("the text page");
                        hidden::hidden_glyphs(&doc, n, &pg, &tp)
                    }));
                    match got {
                        Ok((hidden, ocr)) => {
                            let ocr: Vec<usize> = ocr.into_iter().collect();
                            obj(&mut out, &[("page", &(n + 1)), ("hidden", &hidden), ("ocr", &ocr)])
                        }
                        Err(_) => obj(&mut out, &[("page", &(n + 1)), ("failed", &true)]),
                    }
                }
            },
            "glyphs" | "once" | "shapes" | "frame" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, links)) => {
                    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let tp = page::text_page(&pg).expect("the text page");
                        let (hidden, ocr) = hidden::hidden_glyphs(&doc, n, &pg, &tp);
                        let (mut chars, fonts) = glyphs::glyphs_read(&tp, &links, &fonts::font_programs(&pg), Some(&hidden), Some(&own), &ocr);
                        if step != "glyphs" {
                            chars = stream::read_once(chars);
                            stream::coded_fonts(&chars);
                        }
                        if step == "shapes" || step == "frame" {
                            let unlike = |asked: &IndexMap<shapes::AskKey, (String, Vec<i64>)>| {
                                apart::drawn(&doc, n, apart::Ask::Unlike(asked.clone()))
                            };
                            stream::shapes_read(&chars, Some(&unlike));
                        }
                        let mut seen = None;
                        if step == "frame" {
                            let (c, direction, read_down, left, right, mirror) = frame::reading_frame(chars, &tp);
                            chars = c;
                            seen = Some(to_string(&(direction, read_down, left, right, mirror)));
                        }
                        (glyph_dump(&chars), fonts.len(), seen)
                    }));
                    match got {
                        Ok((g, k, seen)) => {
                            out.push_str(&format!("{{\"page\": {}, \"glyphs\": {}, \"fonts\": {}", n + 1, g, k));
                            if let Some(f) = seen {
                                out.push_str(&format!(", \"frame\": {}", f));
                            }
                            out.push('}');
                        }
                        Err(_) => obj(&mut out, &[("page", &(n + 1)), ("failed", &true)]),
                    }
                }
            },
            "words" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, links)) => {
                    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let tp = page::text_page(&pg).expect("the text page");
                        let (hidden, ocr) = hidden::hidden_glyphs(&doc, n, &pg, &tp);
                        let (chars, fonts) = glyphs::glyphs_read(&tp, &links, &fonts::font_programs(&pg), Some(&hidden), Some(&own), &ocr);
                        let chars = stream::read_once(chars);
                        stream::coded_fonts(&chars);
                        let unlike = |asked: &IndexMap<shapes::AskKey, (String, Vec<i64>)>| {
                            apart::drawn(&doc, n, apart::Ask::Unlike(asked.clone()))
                        };
                        stream::shapes_read(&chars, Some(&unlike));
                        let (chars, direction, read_down, left, right, mirror) = frame::reading_frame(chars, &tp);
                        words::grid_fonts(&chars, &fonts);
                        words::line_tracking(&chars);
                        let (ws, widths, heights) = words::words_read(&chars, right, read_down, mirror, left, &fonts);
                        let unit = if widths.is_empty() { 5.0 } else { digpdf::py::median(widths) };
                        let h = if heights.is_empty() { 10.0 } else { digpdf::py::median(heights) };
                        (words_dump(&ws, &chars), to_string(&(unit, h, (direction, mirror))))
                    }));
                    match got {
                        Ok((w, m)) => out.push_str(&format!("{{\"page\": {}, \"words\": {}, \"measures\": {}}}", n + 1, w, m)),
                        Err(_) => obj(&mut out, &[("page", &(n + 1)), ("failed", &true)]),
                    }
                }
            },
            "drawing" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, links)) => {
                    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let (direction, mirror) = {
                            let tp = page::text_page(&pg).expect("the text page");
                            let (hidden, ocr) = hidden::hidden_glyphs(&doc, n, &pg, &tp);
                            let unlike = |asked: &IndexMap<shapes::AskKey, (String, Vec<i64>)>| {
                                apart::drawn(&doc, n, apart::Ask::Unlike(asked.clone()))
                            };
                            let (_, _, _, dm) = words::words_in_stream(&tp, &links, &fonts::font_programs(&pg), Some(&hidden), Some(&own),
                                                                       Some(&unlike), &ocr);
                            dm
                        };
                        drawing_dump(&drawing::drawing_of(&pg, direction, mirror))
                    }));
                    match got {
                        Ok(d) => out.push_str(&format!("{{\"page\": {}, \"drawing\": {}}}", n + 1, d)),
                        Err(_) => obj(&mut out, &[("page", &(n + 1)), ("failed", &true)]),
                    }
                }
            },
            // the page's repeats (repeats::repeats): each piece's key, box on the grid, size and the other pages it
            // stands on (from 1), and the words read in it (repeats::mark)
            "repeats" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, links)) => {
                    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let rd = read::page_blocks(&doc, n, &pg, &links, Some(&own));
                        let reps: Vec<String> = pg.repeats.iter().map(|r| format!("[{}, {}, {}, {}]", to_string(&r.key),
                            to_string(&vec![r.box_.0, r.box_.1, r.box_.2, r.box_.3]), to_string(&(r.size as f64)),
                            to_string(&r.pages.iter().map(|q| *q as usize + 1).collect::<Vec<usize>>()))).collect();
                        let marked: Vec<String> = rd.words.iter().chain(&rd.hidden_words).filter_map(|w| {
                            let w = w.r();
                            let k = w.raw.as_ref().and_then(|r| r.r().repeats.as_ref().map(|x| x.key.clone()))?;
                            Some(format!("[{}, {}]", to_string(&w.text), to_string(&k)))
                        }).collect();
                        format!("{{\"page\": {}, \"repeats\": [{}], \"marked\": [{}]}}", n + 1, reps.join(", "), marked.join(", "))
                    }));
                    match got {
                        Ok(s) => out.push_str(&s),
                        Err(_) => obj(&mut out, &[("page", &(n + 1)), ("failed", &true)]),
                    }
                }
            },
            // the page's repeats alone, without reading the page (repeats::repeats): key, box on the grid, size, the
            // other pages (from 1)
            "repeated" => {
                let reps: Vec<String> = repeats[n].iter().map(|r| format!("[{}, {}, {}, {}]", to_string(&r.key),
                    to_string(&vec![r.box_.0, r.box_.1, r.box_.2, r.box_.3]), to_string(&(r.size as f64)),
                    to_string(&r.pages.iter().map(|q| *q as usize + 1).collect::<Vec<usize>>()))).collect();
                out.push_str(&format!("{{\"page\": {}, \"repeats\": [{}]}}", n + 1, reps.join(", ")));
            }
            // the pieces of the page's lines the light pass reads (repeats::pieces): text, box on the grid, size, line
            "pieces" => {
                let ps: Vec<String> = digpdf::repeats::pieces(&doc, n).iter().map(|p| format!("[{}, {}, {}, {}]", to_string(&p.text),
                    to_string(&vec![p.box_.0, p.box_.1, p.box_.2, p.box_.3]), to_string(&(p.size as f64)), to_string(&(p.line as usize)))).collect();
                out.push_str(&format!("{{\"page\": {}, \"pieces\": [{}]}}", n + 1, ps.join(", ")));
            }
            "page_words" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, links)) => {
                    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let scan = read::scanned(&read::page_blocks_as(&doc, n, &pg, &links, Some(&own), true, false), &pg);
                        let (ws, unit, h, d, hidden) = layout::page_words(&doc, n, &pg, &links, Some(&own), scan);
                        let order: HashMap<usize, i64> = pg.objects(4).iter().enumerate().map(|(i, o)| (o.raw as usize, i as i64)).collect();
                        format!("{{\"page\": {}, \"words\": {}, \"unit\": {}, \"h\": {}, \"drawing\": {}}}", n + 1,
                                layout_words_dump(&ws, &hidden, &|o| order.get(&o).copied().unwrap_or(-1)), to_string(&unit), to_string(&h),
                                drawing_dump(&d))
                    }));
                    match got {
                        Ok(s) => out.push_str(&s),
                        Err(_) => obj(&mut out, &[("page", &(n + 1)), ("failed", &true)]),
                    }
                }
            },
            "lines" | "layout" | "boundaries" | "garbled" | "text" | "blocks" | "formulas" | "turned" | "figures" | "charts" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, links)) => {
                    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let scan = read::scanned(&read::page_blocks_as(&doc, n, &pg, &links, Some(&own), true, false), &pg);
                        let (ws, unit, h, d, hidden) = layout::page_words(&doc, n, &pg, &links, Some(&own), scan);
                        let hosts = layout::built_of(&ws, &d);
                        for w in &ws {
                            if hosts.contains_key(&w.id()) {
                                w.r().raw.as_ref().unwrap().w().built = Some(true);
                            }
                        }
                        let runs = layout::runs_of(&ws);
                        let mut lines = layout::lines_of(&runs, Some(&hosts));
                        for l in &lines {
                            layout::gaps_of(l);
                        }
                        let gap = layout::word_gap_em(&lines);
                        let mut bounds = String::new();
                        if step == "boundaries" || step == "garbled" || step == "text" || step == "blocks" || step == "formulas" || step == "turned" || step == "figures" || step == "charts" {
                            let verticals: Vec<drawing::Rule> = d.verticals.iter().chain(&d.hidden).copied().collect();
                            boundaries::boundaries_of(&lines, &verticals, &d.horizontals, &d.shapes, None);
                            let soi = |w: &layout::Wd| w.r().soi;
                            let ls: Vec<String> = lines.iter().map(|l| {
                                let l = l.r();
                                let mut glued: Vec<usize> = l.words.iter().filter(|w| l.glued.contains(&w.id())).map(soi).collect();
                                glued.sort();
                                let gaps: Vec<String> = l.gaps.iter().map(|g| {
                                    let g = g.r();
                                    to_string(&((g.lo, g.hi, soi(&g.left), soi(&g.right)), (g.wide, g.depth, g.number_depth, g.boundary, g.text_stripe),
                                                (g.grid, g.space, g.group, g.ws)))
                                }).collect();
                                format!("[{}, [{}]]", to_string(&glued), gaps.join(", "))
                            }).collect();
                            let cells: Vec<(usize, Option<f64>, Option<bool>, Option<bool>)> = ws.iter().filter_map(|w| {
                                let raw = w.r().raw.clone().unwrap();
                                let r = raw.r();
                                r.cell.map(|c| (soi(w), Some(c), r.mark, r.line_number))
                            }).collect();
                            let boxes: Vec<String> = lines.iter().map(|l| {
                                let bs = layout::boxes_of(l);
                                let parts: Vec<String> = bs.iter().map(|b| {
                                    let b = b.r();
                                    let (size, mut looks) = b.style();
                                    looks.sort();
                                    to_string(&(b.words.iter().map(soi).collect::<Vec<usize>>(), (b.x(), b.r(), b.baseline(), b.lh(), b.top()),
                                                (b.soi(), b.built(), b.cell(), size, looks)))
                                }).collect();
                                format!("[{}]", parts.join(", "))
                            }).collect();
                            bounds = format!(", \"boundaries\": [{}], \"cells\": {}, \"boxes\": [{}]", ls.join(", "), to_string(&cells), boxes.join(", "));
                            if step == "garbled" || step == "text" || step == "blocks" || step == "formulas" || step == "turned" || step == "figures" || step == "charts" {
                                let bars = garbled::fraction_bars(&ws, &d.horizontals);
                                garbled::formula_rows(&mut lines, &bars);
                                garbled::mark_garbled(&lines);
                                let ls: Vec<String> = lines.iter().map(|l| {
                                    let l = l.r();
                                    let bs: Vec<(Vec<usize>, bool, bool)> = l.boxes.iter().map(|b| {
                                        let b = b.r();
                                        (b.words.iter().map(soi).collect(), b.formula_box, b.garbled)
                                    }).collect();
                                    to_string(&(l.words.iter().map(soi).collect::<Vec<usize>>(), bs))
                                }).collect();
                                bounds = format!(", \"bars\": {}, \"garbled\": [{}]", to_string(&bars), ls.join(", "));
                                if step == "text" {
                                    // each box's text as it is read and as it is written (Box.text, written)
                                    let ts: Vec<Vec<(String, String)>> =
                                        lines.iter().map(|l| l.r().boxes.iter().map(|b| (b.r().text(), b.r().written())).collect()).collect();
                                    bounds += &format!(", \"texts\": {}", to_string(&ts));
                                }
                                if step == "blocks" {
                                    // the boxes glued into blocks (blocks_of), and the rule a line is set in (set_in_rules)
                                    let bls = blocks::blocks_of(&lines, &d.horizontals, &[]);
                                    blocks::set_in_rules(&bls, &d.horizontals);
                                    let at: HashMap<u64, usize> = bls.iter().enumerate().map(|(i, b)| (b.id(), i)).collect();
                                    let parts: Vec<String> = bls.iter().map(|bl| {
                                        let bl = bl.r();
                                        let boxes: Vec<Vec<usize>> = bl.boxes.iter().map(|b| b.r().words.iter().map(soi).collect()).collect();
                                        to_string(&(boxes, bl.shifted.as_ref().map(|s| at[&s.id()]), bl.resized, bl.set_in,
                                                    (bl.x(), bl.r(), bl.top(), bl.bottom(), bl.soi())))
                                    }).collect();
                                    bounds += &format!(", \"blocks\": [{}]", parts.join(", "));
                                }
                                if step == "figures" || step == "charts" {
                                    // read_page's blocks up to the figures (figures_of), the charts (charts_of, bar_charts)
                                    let mut keep = vec![];
                                    let turned: Vec<layout::Wd> = runs.iter().filter(|r| r.words[0].r().degrees != 0.0).flat_map(|r| r.words.clone()).collect();
                                    let mut rotated = turned::turned_blocks(&turned, &d, layout::word_gap_em(&lines), &mut keep);
                                    let fs = formulas::formulas_of(&lines, h, &bars);
                                    let between: Vec<Vec<layout::Bx>> = fs.iter().map(|f| f.r().boxes.clone()).collect();
                                    let mut bls = blocks::blocks_of(&lines, &d.horizontals, &between);
                                    bls.extend(fs.iter().cloned());
                                    blocks::set_in_rules(&bls, &d.horizontals);
                                    let at: HashMap<u64, usize> = rotated.iter().enumerate().map(|(i, b)| (b.id(), i)).collect();
                                    let mut margin: Vec<blocks::Blk> = vec![];
                                    if !bls.is_empty() {
                                        let drawn: Vec<(f64, f64, f64, f64)> = d.curves.iter().map(|k| (k.0, k.1, k.2, k.3)).chain(d.images.iter().copied()).collect();
                                        let x0 = py::min_of(bls.iter().map(|b| b.r().x()).chain(drawn.iter().map(|k| k.0)));
                                        let x1 = py::max_of(bls.iter().map(|b| b.r().r()).chain(drawn.iter().map(|k| k.2)));
                                        margin = rotated.iter().filter(|bl| bl.r().r() <= x0 || bl.r().x() >= x1).cloned().collect();
                                        rotated.retain(|bl| !digpdf::records::one_of(bl, &margin));
                                    }
                                    let (out, used) = figures::figures_of(&bls, &d, h, &rotated);
                                    let sois = |bl: &blocks::Block| bl.boxes.iter().map(|b| b.r().words.iter().map(soi).collect::<Vec<usize>>()).collect::<Vec<_>>();
                                    if step == "figures" {
                                        let parts: Vec<String> = out.iter().map(|bl| {
                                            let bl = bl.r();
                                            let inner = bl.blocks.as_ref().map(|xs| xs.iter().map(|x| (sois(&x.r()), x.r().frame)).collect::<Vec<_>>());
                                            to_string(&(sois(&bl), bl.frame, bl.picture, inner, bl.formula.clone(), bl.set_in))
                                        }).collect();
                                        let used: Vec<usize> = used.iter().map(|b| at[&b.id()]).collect();
                                        let margin: Vec<usize> = margin.iter().map(|b| at[&b.id()]).collect();
                                        bounds += &format!(", \"figures\": [{}], \"used\": {}, \"margin\": {}", parts.join(", "), to_string(&used), to_string(&margin));
                                    } else {
                                        let rest: Vec<blocks::Blk> = rotated.iter().filter(|bl| !digpdf::records::one_of(bl, &used)).cloned().collect();
                                        let (out, used) = charts::charts_of(&out, &d, h, &rest);
                                        let out = charts::bar_charts(&out, &d.fill);
                                        let mut soi_of: HashMap<u64, usize> = ws.iter().map(|w| (w.id(), soi(w))).collect();
                                        for bl in &rotated {
                                            for b in &bl.r().boxes {
                                                for w in &b.r().words {
                                                    soi_of.insert(w.id(), soi(w));
                                                }
                                            }
                                        }
                                        let word_sois = |xs: &[layout::Bx]| xs.iter().map(|x| x.r().words.iter().map(soi).collect::<Vec<usize>>()).collect::<Vec<_>>();
                                        let parts: Vec<String> = out.iter().map(|bl| {
                                            let bl = bl.r();
                                            let axis = bl.axis.as_ref().map(|a| { let mut v: Vec<usize> = a.iter().map(|i| soi_of[i]).collect(); v.sort(); v });
                                            let notes = bl.notes.as_ref().map(|n| bl.blocks.as_ref().unwrap().iter().filter(|x| n.contains(&x.id())).map(|x| sois(&x.r())).collect::<Vec<_>>());
                                            let inner = bl.blocks.as_ref().map(|xs| xs.iter().map(|x| (sois(&x.r()), x.r().frame)).collect::<Vec<_>>());
                                            let bars = bl.bars.as_ref().map(|rows| rows.iter().map(|(l, v)| (word_sois(l), word_sois(v))).collect::<Vec<_>>());
                                            format!("[{}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}]", to_string(&sois(&bl)), to_string(&bl.frame), to_string(&bl.picture),
                                                    to_string(&bl.chart), to_string(&bl.plot), to_string(&axis), to_string(&notes), to_string(&inner), to_string(&bars),
                                                    to_string(&bl.formula), to_string(&bl.set_in))
                                        }).collect();
                                        let used: Vec<usize> = used.iter().map(|b| at[&b.id()]).collect();
                                        bounds += &format!(", \"charts\": [{}], \"used\": {}", parts.join(", "), to_string(&used));
                                    }
                                }
                                if step == "turned" {
                                    // the turned text read in its own frame (turned_blocks): its blocks, their words
                                    let mut keep = vec![];
                                    let turned: Vec<layout::Wd> = runs.iter().filter(|r| r.words[0].r().degrees != 0.0).flat_map(|r| r.words.clone()).collect();
                                    let rotated = turned::turned_blocks(&turned, &d, layout::word_gap_em(&lines), &mut keep);
                                    let parts: Vec<String> = rotated.iter().map(|bl| {
                                        let bs: Vec<String> = bl.r().boxes.iter().map(|b| {
                                            let b = b.r();
                                            to_string(&(b.text(), b.written(), b.formula_box, b.garbled, b.turned, (b.x(), b.r(), b.baseline(), b.lh(), b.top(), b.soi())))
                                        }).collect();
                                        format!("[[{}]]", bs.join(", "))
                                    }).collect();
                                    let ws: Vec<layout::Wd> = rotated.iter().flat_map(|bl| bl.r().boxes.iter().flat_map(|b| b.r().words.clone()).collect::<Vec<_>>()).collect();
                                    bounds += &format!(", \"turned\": [{}], \"turned_words\": {}", parts.join(", "), layout_words_dump(&ws, &[], &|_| -1));
                                }
                                if step == "formulas" {
                                    // the formulas taken out of the lines (formulas_of), then the blocks of the rest
                                    let fs = formulas::formulas_of(&lines, h, &bars);
                                    let between: Vec<Vec<layout::Bx>> = fs.iter().map(|f| f.r().boxes.clone()).collect();
                                    let mut bls = blocks::blocks_of(&lines, &d.horizontals, &between);
                                    bls.extend(fs.iter().cloned());
                                    blocks::set_in_rules(&bls, &d.horizontals);
                                    let at: HashMap<u64, usize> = bls.iter().enumerate().map(|(i, b)| (b.id(), i)).collect();
                                    let sois = |b: &layout::Bx| b.r().words.iter().map(soi).collect::<Vec<usize>>();
                                    let ff: Vec<String> = fs.iter().map(|f| {
                                        let f = f.r();
                                        to_string(&(f.boxes.iter().map(sois).collect::<Vec<_>>(), f.formula.clone(), f.number.as_ref().map(sois)))
                                    }).collect();
                                    let parts: Vec<String> = bls.iter().map(|bl| {
                                        let bl = bl.r();
                                        to_string(&(bl.boxes.iter().map(sois).collect::<Vec<_>>(), bl.shifted.as_ref().map(|s| at[&s.id()]), bl.resized,
                                                    bl.set_in, (bl.x(), bl.r(), bl.top(), bl.bottom(), bl.soi())))
                                    }).collect();
                                    bounds += &format!(", \"formulas\": [{}], \"blocks\": [{}]", ff.join(", "), parts.join(", "));
                                }
                            }
                        }
                        // and the page's words and drawn things, as page_words gives them (as built_of has marked them)
                        let more = if step == "layout" {
                            let order: HashMap<usize, i64> = pg.objects(4).iter().enumerate().map(|(i, o)| (o.raw as usize, i as i64)).collect();
                            format!("\"words\": {}, \"unit\": {}, \"h\": {}, \"drawing\": {}, ",
                                    layout_words_dump(&ws, &hidden, &|o| order.get(&o).copied().unwrap_or(-1)), to_string(&unit), to_string(&h),
                                    drawing_dump(&d))
                        } else {
                            String::new()
                        };
                        let soi = |w: &layout::Wd| w.r().soi;
                        let hs: Vec<(usize, usize)> = hosts.iter().map(|(k, h)| (ws.iter().find(|w| w.id() == *k).map(soi).unwrap(), soi(h))).collect();
                        let ops: Vec<usize> = ws.iter().filter(|w| w.r().raw.as_ref().unwrap().r().operator == Some(true)).map(soi).collect();
                        let rs: Vec<(usize, Vec<usize>)> = runs.iter().map(|r| (r.idx, r.words.iter().map(soi).collect())).collect();
                        let ls: Vec<String> = lines.iter().map(|l| {
                            let l = l.r();
                            let gaps: Vec<(f64, f64, usize, usize, f64)> = l.gaps.iter().map(|g| { let g = g.r(); (g.lo, g.hi, soi(&g.left), soi(&g.right), g.width()) }).collect();
                            let lruns: Vec<(usize, Vec<usize>)> = l.runs.iter().map(|r| (r.idx, r.words.iter().map(soi).collect())).collect();
                            let words: Vec<usize> = l.words.iter().map(soi).collect();
                            let mut s = String::new();
                            obj(&mut s, &[("ref", &soi(&l.ref_)), ("runs", &lruns), ("words", &words), ("gaps", &gaps)]);
                            s
                        }).collect();
                        format!("{{\"page\": {}, {}\"hosts\": {}, \"operators\": {}, \"runs\": {}, \"lines\": [{}], \"word_gap\": {}{}}}", n + 1,
                                more, to_string(&hs), to_string(&ops), to_string(&rs), ls.join(", "), to_string(&gap), bounds)
                    }));
                    match got {
                        Ok(s) => out.push_str(&s),
                        Err(_) => obj(&mut out, &[("page", &(n + 1)), ("failed", &true)]),
                    }
                }
            },
            "bands" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, links)) => {
                    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let rd = read::page_blocks(&doc, n, &pg, &links, Some(&own));
                        format!("{{\"page\": {}, {}}}", n + 1, bands_dump(&rd))
                    }));
                    match got {
                        Ok(s) => out.push_str(&s),
                        Err(_) => obj(&mut out, &[("page", &(n + 1)), ("failed", &true)]),
                    }
                }
            },
            "regions" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, links)) => {
                    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let rd = read::page_blocks(&doc, n, &pg, &links, Some(&own));
                        let d = &rd.drawing;
                        let fields: Vec<(f64, f64, f64, f64)> = d.fields.iter().map(|f| f.0).collect();
                        let grids = grids::grid_tables(&rd.blocks, &d.horizontals, &d.verticals, rd.h, &d.thickness, &d.fill, &d.shown_across(), &fields, &read::shown_images(d, rd.h), d.edges);
                        let gs: Vec<String> = grids.iter().map(|(t, ids, _)| {
                            let mut sois: Vec<usize> = rd.blocks.iter().flat_map(|b| b.r().boxes.clone()).filter(|x| ids.contains(&x.id())).flat_map(|x| x.r().words.iter().map(|w| w.r().soi).collect::<Vec<_>>()).collect();
                            sois.sort();
                            format!("[{}, {}]", table_dump(t), to_string(&sois))
                        }).collect();
                        let parts = if rd.blocks.is_empty() { vec![] } else { regions::regions_of(&rd.blocks, &d.verticals, &d.horizontals, false) };
                        let ps: Vec<String> = parts.iter().map(part_dump).collect();
                        format!("{{\"page\": {}, \"grids\": [{}], \"parts\": [{}]}}", n + 1, gs.join(", "), ps.join(", "))
                    }));
                    match got {
                        Ok(s) => out.push_str(&s),
                        Err(_) => obj(&mut out, &[("page", &(n + 1)), ("failed", &true)]),
                    }
                }
            },
            "parts" => match drawn(n) {
                Err(e) => obj(&mut out, &[("page", &(n + 1)), ("error", &e.what)]),
                Ok((pg, links)) => {
                    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let rd = read::page_blocks(&doc, n, &pg, &links, Some(&own));
                        let ps = read::page_parts(&rd);
                        let parts: Vec<String> = ps.parts.iter().map(part_dump).collect();
                        format!("{{\"page\": {}, \"parts\": [{}], \"pictures\": {}, \"charts\": {}}}", n + 1, parts.join(", "),
                                to_string(&ps.pictures), to_string(&ps.charts))
                    }));
                    match got {
                        Ok(s) => out.push_str(&s),
                        Err(_) => obj(&mut out, &[("page", &(n + 1)), ("failed", &true)]),
                    }
                }
            },
            _ => panic!("no step {}", step),
        }
        println!("{}", out);
    }
}

/// Glyphs as the stage writes them: dicts of their fields in Glyph's order, without the id; a text object and a font
/// by the order they come in, the hidden ways sorted.
fn glyph_dump(chars: &[G]) -> String {
    let mut objs: IndexMap<usize, usize> = IndexMap::default();
    let mut faces: IndexMap<usize, usize> = IndexMap::default();
    let mut parts = vec![];
    for g in chars {
        let g = g.r();
        let o = g.obj.map(|v| { let k = objs.len(); *objs.entry(v).or_insert(k) });
        let f = g.face.map(|v| { let k = faces.len(); *faces.entry(v).or_insert(k) });
        let mut s = String::new();
        obj(&mut s, &[("c", &g.c), ("code", &g.code), ("gen", &g.r#gen), ("bind", &g.bind), ("i", &g.i), ("hidden", &g.hidden),
                      ("l", &g.l), ("b", &g.b), ("r", &g.r), ("t", &g.t), ("ox", &g.ox), ("oy", &g.oy), ("a", &g.a), ("drawn", &g.drawn),
                      ("obj", &o), ("face", &f), ("unmapped", &g.unmapped), ("shown", &g.shown), ("lk", &g.lk), ("size", &g.size),
                      ("along", &g.along), ("uri", &g.uri), ("colour", &g.colour), ("family", &g.family), ("look", &g.look),
                      ("font", &g.font), ("weight", &g.weight), ("italic", &g.italic), ("ll", &g.ll), ("lr", &g.lr), ("lh", &g.lh),
                      ("mono", &g.mono), ("even", &g.even), ("tracking", &g.tracking), ("spaced_out", &g.spaced_out),
                      ("spaced", &g.spaced), ("dot", &g.dot), ("upright", &g.upright), ("alone", &g.alone), ("turned_in", &g.turned_in),
                      ("foreign", &g.foreign), ("unordered", &g.unordered), ("unlike", &g.unlike), ("accent", &g.accent)]);
        parts.push(s);
    }
    format!("[{}]", parts.join(", "))
}

/// Words as the stage writes them: dicts of their fields in RawWord's order, without the id; their text objects by
/// the order the glyphs come in (sorted), a style's counts as [value, count] pairs, a turned word as a dict of its own,
/// and a word a field points to (head, tail, ...) by its place in the words - "tK" for the turned word of word K.
fn words_dump(ws: &[W], chars: &[G]) -> String {
    let mut objs: IndexMap<usize, usize> = IndexMap::default();
    for g in chars {
        if let Some(o) = g.r().obj {
            let k = objs.len();
            objs.entry(o).or_insert(k);
        }
    }
    let mut refs: HashMap<u64, String> = HashMap::default();
    for (i, w) in ws.iter().enumerate() {
        refs.insert(w.id(), i.to_string());
        if let Some(t) = &w.r().turned {
            refs.insert(t.id(), format!("\"t{}\"", i));
        }
    }
    let of = |x: usize| objs[&x] as i64;
    let parts: Vec<String> = ws.iter().map(|w| word_fields(&w.r(), &of, &refs)).collect();
    format!("[{}]", parts.join(", "))
}

fn value_dump(v: &Value) -> String {
    match v {
        Value::None => "null".into(),
        Value::Str(s) => to_string(s),
        Value::Float(f) => to_string(&f.0),
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => to_string(b),
        Value::Colour(c) => to_string(c),
    }
}

fn style_dump(s: &Style) -> String {
    let parts: Vec<String> = s.iter().map(|(k, c)| {
        let vs: Vec<String> = c.iter().map(|(v, n)| format!("[{}, {}]", value_dump(v), n)).collect();
        format!("[{}, [{}]]", to_string(k), vs.join(", "))
    }).collect();
    format!("[{}]", parts.join(", "))
}

fn styles_dump(s: &Styles) -> String {
    let parts: Vec<String> = s.iter().map(|((f, size, looks, colour), n)| {
        format!("[{}, {}]", to_string(&(f, size.map(|x| x.0), looks, colour)), n)
    }).collect();
    format!("[{}]", parts.join(", "))
}

fn word_fields(w: &RawWord, objs: &dyn Fn(usize) -> i64, refs: &HashMap<u64, String>) -> String {
    let style = w.style.as_ref().map(|s| Raw(style_dump(s)));
    let styles = w.styles.as_ref().map(|s| Raw(styles_dump(s)));
    let os = w.objs.as_ref().map(|o| {
        let mut v: Vec<i64> = o.iter().map(|x| objs(*x)).collect();
        v.sort();
        v
    });
    let turned = w.turned.as_ref().map(|t| Raw(word_fields(&t.r(), objs, refs)));
    let r = |x: &Option<W>| x.as_ref().map(|x| Raw(refs.get(&x.id()).cloned().unwrap_or_else(|| "\"?\"".into())));
    let none: Option<i64> = None;
    let mut s = String::new();
    obj(&mut s, &[("x", &w.x), ("y", &w.y), ("text", &w.text), ("r", &w.r), ("lh", &w.lh), ("cw", &w.cw), ("hangs", &w.hangs),
                  ("tall", &w.tall), ("link", &w.link), ("sol", &w.sol), ("brk", &w.brk), ("piece", &w.piece), ("font", &w.font),
                  ("family", &w.family), ("weight", &w.weight), ("italic", &w.italic), ("colour", &w.colour), ("rot", &w.rot),
                  ("style", &style), ("strike_y", &w.strike_y), ("inline", &w.inline), ("hidden", &w.hidden), ("mono", &w.mono),
                  ("start", &w.start), ("end", &w.end), ("advance", &w.advance), ("step", &w.step), ("lead", &w.lead),
                  ("hung", &w.hung), ("size", &w.size), ("painted", &w.painted), ("styles", &styles), ("space", &w.space),
                  ("space_w", &w.space_w), ("unlike", &w.unlike), ("foreign", &w.foreign), ("unordered", &w.unordered),
                  ("spaced", &w.spaced), ("box", &w.box_), ("objs", &os), ("shown", &w.shown), ("turned", &turned),
                  ("head", &r(&w.head)), ("tail", &r(&w.tail)), ("drawn", &w.drawn), ("image", &w.image), ("page", &w.page),
                  ("cell", &w.cell), ("mark", &w.mark), ("line_number", &w.line_number), ("operator", &w.operator),
                  ("built", &w.built), ("stream_before", &r(&w.stream_before)), ("stream_next", &r(&w.stream_next)),
                  ("hidden_before", &none), ("hidden_after", &none), ("marked", &w.marked)]);
    s
}

fn ground_dump(g: &drawing::Ground) -> Raw {
    Raw(match g {
        drawing::Ground::Paper => "null".into(),
        drawing::Ground::Mixed => "true".into(),
        drawing::Ground::Col(c) => to_string(c),
    })
}

/// The drawn things as the stage writes them: Drawing's fields in order; the dicts by rule as [[horizontal, rule],
/// value] pairs, a rule's objects sorted.
fn drawing_dump(d: &drawing::Drawing) -> String {
    let fill: Vec<(f64, f64, f64, f64, Raw)> = d.fill.iter().map(|f| (f.0, f.1, f.2, f.3, ground_dump(&f.4))).collect();
    let grounds: Vec<(f64, f64, f64, f64, Raw, &drawing::Shape)> = d.grounds.iter().map(|g| (g.0, g.1, g.2, g.3, ground_dump(&g.4), &g.5)).collect();
    let thickness: Vec<((bool, (f64, f64, f64)), f64)> = d.thickness.iter().map(|((h, r), w)| ((*h, (r.0.0, r.1.0, r.2.0)), *w)).collect();
    let seen: Vec<((bool, (f64, f64, f64)), (Option<bool>, (f64, f64, f64, f64), Vec<usize>, Option<(u32, u32, u32, u32)>))> = d.seen.iter()
        .map(|((h, r), (s, k, objs, col))| ((*h, (r.0.0, r.1.0, r.2.0)), (*s, *k, objs.iter().copied().collect(), *col))).collect();
    let mut bullets = d.bullets.clone();
    bullets.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut s = String::new();
    obj(&mut s, &[("horizontals", &d.horizontals), ("verticals", &d.verticals), ("images", &d.images), ("ground", &d.ground),
                  ("shapes", &d.shapes), ("curves", &d.curves), ("fill", &fill), ("grounds", &grounds), ("page", &d.page),
                  ("direction", &d.direction), ("segments", &d.segments), ("thickness", &thickness), ("seen", &seen),
                  ("mirror", &d.mirror), ("hidden", &d.hidden), ("bullets", &bullets), ("inline", &d.inline)]);
    s
}

/// The layout's words as the stage writes them (page_words): each Word's fields, its raw as a dict of its own; the
/// words a raw points to as "wK" (the words), "hK" (the hidden words), "twK"/"thK" (their turned words), and text
/// objects by their place among the page's objects.
fn layout_words_dump(ws: &[layout::Wd], hidden: &[layout::Wd], objs: &dyn Fn(usize) -> i64) -> String {
    let mut refs: HashMap<u64, String> = HashMap::default();
    for (tag, list) in [("w", ws), ("h", hidden)] {
        for (i, w) in list.iter().enumerate() {
            let raw = w.r().raw.clone().unwrap();
            refs.insert(raw.id(), format!("\"{}{}\"", tag, i));
            if let Some(t) = &raw.r().turned {
                refs.insert(t.id(), format!("\"t{}{}\"", tag, i));
            }
        }
    }
    let one = |w: &layout::Wd| {
        let w = w.r();
        let raw = Raw(word_fields(&w.raw.as_ref().unwrap().r(), objs, &refs));
        let mut s = String::new();
        obj(&mut s, &[("text", &w.text), ("x", &w.x), ("r", &w.r), ("y", &w.y), ("lh", &w.lh), ("cw", &w.cw), ("soi", &w.soi),
                      ("font", &w.font), ("weight", &w.weight), ("italic", &w.italic), ("colour", &w.colour), ("link", &w.link),
                      ("degrees", &w.degrees), ("raw", &raw)]);
        s
    };
    let a: Vec<String> = ws.iter().map(one).collect();
    let b: Vec<String> = hidden.iter().map(one).collect();
    format!("{{\"words\": [{}], \"hidden\": [{}]}}", a.join(", "), b.join(", "))
}

/// A block's boxes as the soi of their words.
fn block_sois(bl: &blocks::Block) -> Vec<Vec<usize>> {
    bl.boxes.iter().map(|b| b.r().words.iter().map(|w| w.r().soi).collect()).collect()
}

/// read_page's blocks when the footer and the running head are marked (page_blocks), as the stage writes them: each
/// block's boxes, frame, picture, chart, reach, footer and header; the bands of the blocks (bands_of) by their places;
/// the turned text in the margin.
fn bands_dump(rd: &read::Reading) -> String {
    let parts: Vec<String> = rd.blocks.iter().map(|bl| {
        let b = bl.r();
        to_string(&(block_sois(&b), b.frame, b.picture, b.chart, b.reach, b.footer, b.header))
    }).collect();
    let at: HashMap<u64, usize> = rd.blocks.iter().enumerate().map(|(i, b)| (b.id(), i)).collect();
    let bs: Vec<Vec<usize>> = bands::bands_of(&rd.blocks).iter().map(|g| g.iter().map(|b| at[&b.id()]).collect()).collect();
    let margin: Vec<Vec<Vec<usize>>> = rd.margin.iter().map(|b| block_sois(&b.r())).collect();
    format!("\"blocks\": [{}], \"bands\": {}, \"margin\": {}", parts.join(", "), to_string(&bs), to_string(&margin))
}

/// A table as the stage writes it: its rows' cells (their boxes' words' soi), gutters, passes, and in a grid its slots
/// (a cell, null, "<" for a slot covered from the left, "^" from above), column lines and the columns it keeps.
fn table_dump(t: &parts::Tb) -> String {
    let t = t.r();
    let rows: Vec<Vec<Vec<Vec<usize>>>> = t.rows.iter().map(|r| r.r().cells.iter().map(|c| block_sois(&c.r())).collect()).collect();
    let slots = t.slots.as_ref().map(|s| {
        let rows: Vec<String> = s.iter().map(|row| {
            let v: Vec<String> = row.iter().map(|x| match x {
                parts::Slot::Cell(b) => to_string(&block_sois(&b.r())),
                parts::Slot::Empty => "null".into(),
                parts::Slot::Left => "\"<\"".into(),
                parts::Slot::Up => "\"^\"".into(),
            }).collect();
            format!("[{}]", v.join(", "))
        }).collect();
        Raw(format!("[{}]", rows.join(", ")))
    });
    let mut s = String::new();
    obj(&mut s, &[("t", &rows), ("gutters", &t.gutters), ("passes", &t.passes), ("slots", &slots), ("columns", &t.columns), ("used", &t.used)]);
    s
}

/// A part of the reading order as the stage writes it: a block ({"b": its boxes, "f": its frame}), a row ({"r": its
/// cells}) or a table (table_dump).
fn part_dump(d: &parts::Part) -> String {
    let mut s = String::new();
    match d {
        parts::Part::Block(b) => obj(&mut s, &[("b", &block_sois(&b.r())), ("f", &b.r().frame)]),
        parts::Part::Row(r) => {
            let cells: Vec<Vec<Vec<usize>>> = r.r().cells.iter().map(|c| block_sois(&c.r())).collect();
            obj(&mut s, &[("r", &cells)]);
        }
        parts::Part::Table(t) => s = table_dump(t),
    }
    s
}
