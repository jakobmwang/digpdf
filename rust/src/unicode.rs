//! Python's unicodedata and its str predicates and case mappings, as Python 3.12 has them (Unicode 15.0, tables in
//! unidata.rs): category, bidirectional, combining, east_asian_width, decomposition, decimal, name, lookup,
//! normalize, and isalpha, isdigit, isupper ... of a character and of a str.
use crate::unidata::*;
use crate::maps::HashMap;
use std::sync::OnceLock;

fn run(c: char) -> &'static (u32, u8, u8, u8, u8, u16) {
    let u = c as u32;
    if u < 0x10000 {
        return &RUNS[plane()[u as usize] as usize];
    }
    let k = RUNS.partition_point(|r| r.0 <= u);
    &RUNS[k - 1]
}

/// The run of each character of Unicode's first plane, its place in RUNS, found once rather than searched for at
/// each look-up.
fn plane() -> &'static [u16] {
    static P: OnceLock<Vec<u16>> = OnceLock::new();
    P.get_or_init(|| {
        let mut out = vec![0u16; 0x10000];
        let mut k = 0;
        for u in 0..0x10000u32 {
            while k + 1 < RUNS.len() && RUNS[k + 1].0 <= u {
                k += 1;
            }
            out[u as usize] = k as u16;
        }
        out
    })
}

fn flag(c: char, name: &str) -> bool {
    let k = FLAGS.iter().position(|f| *f == name).unwrap();
    run(c).5 & (1 << k) != 0
}

/// unicodedata.category(c)
pub fn category(c: char) -> &'static str {
    CATS[run(c).1 as usize]
}

/// unicodedata.bidirectional(c)
pub fn bidirectional(c: char) -> &'static str {
    BIDIS[run(c).2 as usize]
}

/// unicodedata.combining(c): its canonical combining class.
pub fn combining(c: char) -> u8 {
    run(c).3
}

/// unicodedata.east_asian_width(c)
pub fn east_asian_width(c: char) -> &'static str {
    EAWS[run(c).4 as usize]
}

/// unicodedata.decomposition(c): "" where it has none.
pub fn decomposition(c: char) -> &'static str {
    match DECOMPOSITION.binary_search_by_key(&(c as u32), |d| d.0) {
        Ok(k) => DECOMPOSITION[k].1,
        Err(_) => "",
    }
}

/// unicodedata.decimal(c), None where it has none.
pub fn decimal(c: char) -> Option<u8> {
    DECIMAL.binary_search_by_key(&(c as u32), |d| d.0).ok().map(|k| DECIMAL[k].1)
}

fn names() -> &'static (Vec<&'static str>, HashMap<&'static str, u32>) {
    static N: OnceLock<(Vec<&'static str>, HashMap<&'static str, u32>)> = OnceLock::new();
    N.get_or_init(|| {
        let v: Vec<&str> = NAMES.split_terminator('\n').collect();
        let by = v.iter().zip(NAME_CODES.iter()).map(|(n, c)| (*n, *c)).collect();
        (v, by)
    })
}

/// unicodedata.name(c, None)
pub fn name(c: char) -> Option<String> {
    let u = c as u32;
    if let Ok(k) = NAME_CODES.binary_search(&u) {
        return Some(names().0[k].to_string());
    }
    NAME_RANGES.iter().find(|r| r.0 <= u && u <= r.1).map(|r| format!("{}{:04X}", r.2, u))
}

/// unicodedata.name(c, default)
pub fn name_or(c: char, default: &str) -> String {
    name(c).unwrap_or_else(|| default.to_string())
}

/// unicodedata.lookup(name): None where Python raises KeyError (its name aliases and named sequences are not here).
pub fn lookup(n: &str) -> Option<char> {
    if let Some(&c) = names().1.get(n) {
        return char::from_u32(c);
    }
    for r in NAME_RANGES.iter() {
        if let Some(hex) = n.strip_prefix(r.2) {
            if let Ok(u) = u32::from_str_radix(hex, 16) {
                if r.0 <= u && u <= r.1 && format!("{}{:04X}", r.2, u) == n {
                    return char::from_u32(u);
                }
            }
        }
    }
    None
}

pub fn isalpha(c: char) -> bool {
    flag(c, "isalpha")
}
pub fn isdecimal(c: char) -> bool {
    flag(c, "isdecimal")
}
pub fn isdigit(c: char) -> bool {
    flag(c, "isdigit")
}
pub fn isnumeric(c: char) -> bool {
    flag(c, "isnumeric")
}
pub fn isalnum(c: char) -> bool {
    flag(c, "isalnum")
}
pub fn isupper(c: char) -> bool {
    flag(c, "isupper")
}
pub fn islower(c: char) -> bool {
    flag(c, "islower")
}
/// `c.istitle()` of the one character as a str (an upper case letter is a title).
pub fn istitle(c: char) -> bool {
    flag(c, "istitle")
}
/// A title case letter (category Lt): Python's Py_UNICODE_ISTITLE, which str.isupper and str.islower ask.
fn titlecase(c: char) -> bool {
    category(c) == "Lt"
}
pub fn isprintable(c: char) -> bool {
    flag(c, "isprintable")
}
pub fn isspace(c: char) -> bool {
    flag(c, "isspace")
}

/// `s.isalpha()`: not empty, and every character a letter. So isdigit, isdecimal, isnumeric, isalnum, isspace.
pub fn str_isalpha(s: &str) -> bool {
    !s.is_empty() && s.chars().all(isalpha)
}
pub fn str_isdigit(s: &str) -> bool {
    !s.is_empty() && s.chars().all(isdigit)
}
pub fn str_isdecimal(s: &str) -> bool {
    !s.is_empty() && s.chars().all(isdecimal)
}
pub fn str_isnumeric(s: &str) -> bool {
    !s.is_empty() && s.chars().all(isnumeric)
}
pub fn str_isalnum(s: &str) -> bool {
    !s.is_empty() && s.chars().all(isalnum)
}
pub fn str_isspace(s: &str) -> bool {
    !s.is_empty() && s.chars().all(isspace)
}

/// `s.isupper()`: a cased character, and none lower or title case.
pub fn str_isupper(s: &str) -> bool {
    let mut cased = false;
    for c in s.chars() {
        if islower(c) || titlecase(c) {
            return false;
        }
        cased |= isupper(c);
    }
    cased
}

/// `s.islower()`: a cased character, and none upper or title case.
pub fn str_islower(s: &str) -> bool {
    let mut cased = false;
    for c in s.chars() {
        if isupper(c) || titlecase(c) {
            return false;
        }
        cased |= islower(c);
    }
    cased
}

fn mapped(table: &'static [(u32, &'static str)], s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match table.binary_search_by_key(&(c as u32), |m| m.0) {
            Ok(k) => out.push_str(table[k].1),
            Err(_) => out.push(c),
        }
    }
    out
}

/// `s.lower()`, character by character - but for the final sigma, which Python lowers by its place (ς at a word's
/// end); the reader has no such word.
pub fn lower(s: &str) -> String {
    mapped(&LOWER, s)
}

/// `s.upper()`
pub fn upper(s: &str) -> String {
    mapped(&UPPER, s)
}

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

fn decompose(c: char, compat: bool, out: &mut Vec<char>) {
    let u = c as u32;
    if (S_BASE..S_BASE + S_COUNT).contains(&u) {
        let s = u - S_BASE;
        out.push(char::from_u32(L_BASE + s / N_COUNT).unwrap());
        out.push(char::from_u32(V_BASE + (s % N_COUNT) / T_COUNT).unwrap());
        if s % T_COUNT != 0 {
            out.push(char::from_u32(T_BASE + s % T_COUNT).unwrap());
        }
        return;
    }
    let d = decomposition(c);
    if d.is_empty() || (d.starts_with('<') && !compat) {
        out.push(c);
        return;
    }
    for part in d.split(' ').filter(|p| !p.starts_with('<')) {
        decompose(char::from_u32(u32::from_str_radix(part, 16).unwrap()).unwrap(), compat, out);
    }
}

fn composite(a: char, b: char) -> Option<char> {
    let (a, b) = (a as u32, b as u32);
    if (L_BASE..L_BASE + L_COUNT).contains(&a) && (V_BASE..V_BASE + V_COUNT).contains(&b) {
        return char::from_u32(S_BASE + ((a - L_BASE) * V_COUNT + (b - V_BASE)) * T_COUNT);
    }
    if (S_BASE..S_BASE + S_COUNT).contains(&a) && (a - S_BASE) % T_COUNT == 0 && (T_BASE + 1..T_BASE + T_COUNT).contains(&b) {
        return char::from_u32(a + (b - T_BASE));
    }
    static C: OnceLock<HashMap<(u32, u32), u32>> = OnceLock::new();
    let map = C.get_or_init(|| COMPOSE.iter().map(|&(x, y, z)| ((x, y), z)).collect());
    map.get(&(a, b)).and_then(|&z| char::from_u32(z))
}

/// unicodedata.normalize(form, s): "NFC", "NFKC", "NFD" or "NFKD".
pub fn normalize(form: &str, s: &str) -> String {
    let compat = form == "NFKC" || form == "NFKD";
    let mut d: Vec<char> = vec![];
    for c in s.chars() {
        decompose(c, compat, &mut d);
    }
    // canonical order: each run of marks sorted by its combining class, stably
    let mut i = 0;
    while i < d.len() {
        if combining(d[i]) == 0 {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < d.len() && combining(d[j]) != 0 {
            j += 1;
        }
        d[i..j].sort_by_key(|&c| combining(c));
        i = j;
    }
    if form == "NFD" || form == "NFKD" {
        return d.into_iter().collect();
    }
    // composition: each character with the last starter before it, unless a character between blocks it
    let mut out: Vec<char> = Vec::with_capacity(d.len());
    let mut starter: Option<usize> = None;
    for c in d {
        let cc = combining(c);
        if let Some(si) = starter {
            let last_cc = if out.len() - 1 > si { combining(*out.last().unwrap()) } else { 0 };
            let blocked = out.len() - 1 > si && (last_cc == 0 || last_cc >= cc);
            if !blocked {
                if let Some(x) = composite(out[si], c) {
                    out[si] = x;
                    continue;
                }
            }
        }
        if cc == 0 {
            starter = Some(out.len());
        }
        out.push(c);
    }
    out.into_iter().collect()
}
