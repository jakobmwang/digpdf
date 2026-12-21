//! Raised and lowered text (scripts_of): the words of a line that stand as scripts on the word beside them - a
//! footnote mark, an exponent, a unit's power, an ordinal's ending, a chemical index.
use crate::glyphs::{NOISE, SUB, SUP};
use crate::layout::{Ln, Word};

/// A script is set smaller than the word it stands on: between SMALLEST and SMALLER of its size. Over SMALLER, text
/// of two sizes stands side by side as often as a script on its base (the marks at 0.85 to 0.97 of their base
/// looked at were 11 scripts and 13 not); under SMALLEST the larger one is a drop cap, a big number or the text a
/// ruby stands over.
const SMALLER: f64 = 0.9;
const SMALLEST: f64 = 0.45;
/// It stands off its base's baseline, measured in the base's size: raised by RAISED at least - smaller text raised
/// less is set in the middle of its line, a sign or a centred label - lowered by LOWERED at least, or by LOWERED_CUT
/// where it is cut from its base's own word (the »2« of »CO2« is lowered a twentieth in some files), and by FAR at
/// most: further off it stands on another line.
const RAISED: f64 = 0.2;
const LOWERED: f64 = 0.1;
const LOWERED_CUT: f64 = 0.025;
const FAR: f64 = 0.75;
/// It stands by its base, the air between them measured in the base's size: from OVER, where it is set in over the
/// base's end, to AIR, and to NEAR where stream does not write the two one after the other.
const OVER: f64 = -0.5;
const AIR: f64 = 1.0;
const NEAR: f64 = 0.5;

/// (3) The scripts of each line marked: SUP or SUB on every run of the word (inline_runs), written as <sup> and <sub>
/// (raised and lowered text is written under certain conditions, the conditions found from the test documents).
///
/// A word S is a script of B, the word before it or after it on its line, where both are drawn and stand upright (an
/// OCR layer's baselines are its engine's guesses: of its places that pass everything else, half are jitter), S is
/// set smaller (SMALLEST, SMALLER), stands off B's baseline (RAISED, LOWERED, LOWERED_CUT, FAR) and by it (OVER, AIR,
/// NEAR). Raised it is a superscript, lowered a subscript, also where its base comes after it: the mark before a
/// number in a cell (»²39,818,449«), the isotope's number (»¹³C«). Of two words it could stand on, it stands on the
/// one it is cut from, then on the nearer one, then on the one before it.
///
/// Not the line going on beside something larger: where S stands on the line's own baseline, and the word on its
/// other side stands on that baseline in S's size after a space, B is the odd one - a big bullet, a number or a
/// letter set large before the line's text - and S is the text. So too where B is a sign, no letter and no digit,
/// set larger than the text it stands in, and that text goes on on S's baseline in S's size beside S or beside B,
/// word by word, to the line's end or to air, with nothing in another size or on another baseline in it.
///
/// Measured over the test documents, on the words whose baseline differs from their neighbour's and that are the
/// smaller of the two: 138,494 places, of which the conditions take 50,020 on 2,530 pages; 35,046 of them are cut from
/// their base's word with nothing between. Of 589 places looked at on the page, 317 scripts are taken and 48 left, 12
/// that are none are taken and 221 left.
pub fn scripts_of(lines: &[Ln]) {
    for l in lines {
        let l = l.r();
        let own = l.ref_.r().y;
        let words: Vec<std::cell::Ref<Word>> = l.words.iter().map(|w| w.r()).collect();
        let mut found: Vec<(usize, i64)> = vec![];
        for k in 0..words.len() {
            let s = &words[k];
            // (how it is cut from it, the air to it, it stands before S) -> the bit
            let mut best: Option<((bool, f64, bool), i64)> = None;
            for (j, before) in [(k.checked_sub(1), true), (Some(k + 1).filter(|&j| j < words.len()), false)] {
                let Some(j) = j else { continue };
                let b = &words[j];
                let Some((cut, air, bit)) = stands_on(s, b, before) else { continue };
                // the line going on beside something larger
                let far = if before { words.get(k + 1) } else { k.checked_sub(1).map(|i| &words[i]) };
                let tol = NOISE * s.em();
                // a word that stands on S's baseline in S's size, written apart from S's side of it
                let level = |f: &Word, after: bool| {
                    let spaced = if after { spaced_after(s, f) } else { spaced_after(f, s) };
                    (f.y - s.y).abs() <= tol && (f.em() - s.em()).abs() <= tol && spaced
                };
                if (s.y - own).abs() <= tol && far.is_some_and(|f| level(f, before)) {
                    continue;
                }
                // a sign set larger than the text it stands in: B has no letter and no digit, and the line goes on in
                // S's size on S's baseline beside S or beside B, word by word with no more air between them than a
                // script has to its base (AIR), to the line's end or to air - nothing in another size or on another
                // baseline stands in it, else it is a script set apart as S is (»13, 36«, »R |V|×|V|«, »∆ i τ =«) - a
                // degree sign set large between »75« and »F«, a bullet before the line's first word; not a mark in the
                // cell beside, across the air between two columns (»–¹ | –¹«)
                let alnum = |f: &Word| f.text.chars().any(crate::unicode::isalnum);
                let at = |f: &Word| alnum(f) && (f.y - s.y).abs() <= tol && (f.em() - s.em()).abs() <= tol;
                let beside = |a: &Word, f: &Word, up: bool| (if up { f.x - a.r } else { a.x - f.r }) <= AIR * s.em();
                let step = |i: usize, up: bool| if up { Some(i + 1).filter(|&i| i < words.len()) } else { i.checked_sub(1) };
                let text_from = |from: usize, up: bool| {
                    let (mut prev, mut i, mut n) = (from, step(from, up), 0);
                    while let Some(x) = i {
                        let f = &words[x];
                        if !beside(&words[prev], f, up) {
                            break;
                        }
                        if !at(f) {
                            return false;
                        }
                        n += 1;
                        prev = x;
                        i = step(x, up);
                    }
                    n > 0
                };
                let spaced_s = step(k, before).is_some_and(|i| level(&words[i], before));
                if !alnum(b) && (spaced_s && text_from(k, before) || text_from(j, !before)) {
                    continue;
                }
                let key = (cut, -air.abs(), before);
                if best.as_ref().is_none_or(|(k0, _)| key > *k0) {
                    best = Some((key, bit));
                }
            }
            if let Some((_, bit)) = best {
                found.push((k, bit));
            }
        }
        drop(words);
        for (k, bit) in found {
            let w = l.words[k].r();
            if let Some(raw) = &w.raw {
                if let Some(runs) = raw.w().inline.as_mut() {
                    for r in runs.iter_mut() {
                        r.1 |= bit;
                    }
                }
            }
        }
    }
}

/// The word b is written after the word a with something between them: a space or a break, not cut from its word
/// (pieces).
fn spaced_after(a: &Word, b: &Word) -> bool {
    !(b.soi == a.soi + 1 && b.raw.as_ref().is_some_and(|r| r.r().brk.is_none()))
}

/// The word s stands as a script on the word b beside it on its line (before it or after it): whether it is cut
/// from b's word, the air between them in b's size, and SUP or SUB - or None. A word written over a covered word, in
/// its place (in_place), stands on the line and is no script, nor a base; nor is a word typed in a field of a form
/// beside the page's words.
fn stands_on(s: &Word, b: &Word, before: bool) -> Option<(bool, f64, i64)> {
    let plain = |w: &Word| {
        w.degrees == 0.0 && w.raw.as_ref().is_some_and(|r| {
            let r = r.r();
            r.painted != Some(false) && r.image.is_none() && r.drawn != Some(true) && r.hidden.is_none_or(|h| h.is_empty())
                && r.over != Some(true)
        })
    };
    // what is typed in a field of a form is set in the field's own type, on the field's own line: it is no script of
    // the page's words, nor their base (»till <sub>tingsrätten</sub> 2026«)
    let field = |w: &Word| w.raw.as_ref().and_then(|r| r.r().field);
    if !plain(s) || !plain(b) || field(s) != field(b) {
        return None;
    }
    let size = b.em();
    if size <= 0.0 || !(SMALLEST * size <= s.em() && s.em() <= SMALLER * size) {
        return None;
    }
    // cut from its word: stream writes the two one after the other with nothing between
    let (first, second) = if before { (b, s) } else { (s, b) };
    let next = second.soi == first.soi + 1;
    let cut = next && second.raw.as_ref().is_some_and(|r| {
        let r = r.r();
        r.piece.as_deref().is_some_and(|p| !p.is_empty()) && r.brk.is_none()
    });
    let d = (s.y - b.y) / size;
    let bit = if RAISED <= d && d <= FAR {
        SUP
    } else if -FAR <= d && d <= -(if cut { LOWERED_CUT } else { LOWERED }) {
        SUB
    } else {
        return None;
    };
    let air = (if before { s.x - b.r } else { b.x - s.r }) / size;
    let near = (first.soi as i64 - second.soi as i64).abs() == 1;
    if !(OVER <= air && air <= if near { AIR } else { NEAR }) {
        return None;
    }
    Some((cut, air, bit))
}
