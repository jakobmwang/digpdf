//! Fonts: the weight and the slant a font's program gives itself (os2_weight, program_italic, font_programs).
use crate::pdfium::{Page, R};
use crate::py;
use crate::maps::IndexMap;

/// usWeightClass of an sfnt font program (TrueType, OpenType): the designer's weight, 400 regular, 700 bold. None for
/// a font without the table (Type 1, a bare CFF) or a value off the 100-1000 scale.
pub fn os2_weight(data: &[u8]) -> Option<i64> {
    if !(data.starts_with(b"\x00\x01\x00\x00") || data.starts_with(b"OTTO") || data.starts_with(b"true")) || data.len() < 12 {
        return None;
    }
    let u16_at = |k: usize| u16::from_be_bytes([data[k], data[k + 1]]) as usize;
    let u32_at = |k: usize| u32::from_be_bytes([data[k], data[k + 1], data[k + 2], data[k + 3]]) as usize;
    let n = u16_at(4);
    for i in 0..n {
        if 28 + 16 * i > data.len() {
            break;
        }
        let at = 12 + 16 * i;
        let (tag, off, ln) = (&data[at..at + 4], u32_at(at + 8), u32_at(at + 12));
        if tag == b"OS/2" && ln >= 6 && off + 6 <= data.len() {
            let w = u16_at(off + 4) as i64;
            return if (100..=1000).contains(&w) { Some(w) } else { None };
        }
    }
    None
}

/// An sfnt font program says it is italic both by its style and by its slant: fsSelection's ITALIC bit (bit 0) in its
/// OS/2 table, and an italic angle other than 0 in its post table. Either alone is said of upright glyphs: the font
/// »Barcode 3 of 9 by request« sets the bit on bars drawn upright, at angle 0, and »KhmerOSSiemreap« gives the angle 9
/// to the upright script of a table and calls itself regular. False for a program without the tables (Type 1, a bare
/// CFF).
pub fn program_italic(data: &[u8]) -> bool {
    let tables = sfnt_tables(data);
    tables.get(b"OS/2").and_then(|t| be16(t, 62)).is_some_and(|f| f & 1 != 0)
        && tables.get(b"post").and_then(|t| be32(t, 4)).is_some_and(|a| a != 0)
}

/// What the embedded font programs on a page say of themselves, by the name pdfium gives the fonts' glyphs: the
/// weight of every font whose descriptor weight is off the 100-1000 scale (os2_weight), and the fonts that are
/// italic (program_italic).
#[derive(Default)]
pub struct Programs {
    pub weights: IndexMap<String, i64>,
    pub italic: crate::maps::HashSet<String>,
}

/// The font programs embedded for the page's text (Programs). A font pdfium calls "CIDFont+F3" with a descriptor weight
/// of 3392-4140 (a Word print-to-PDF path) says nothing by name or by weight, and the reader saw every bold label and
/// heading set in it as the body's face; the font program says 700 and "Arial Bold". In one sample, 20 of 147 documents
/// set their bold in such fonts. Word's italic is said the same way: »CIDFont+F5« has italic angle 0 and no italic flag
/// in its descriptor, and its program says italic and gives the angle -12, so labels set in it ran on into the
/// paragraphs under them. Text inside form XObjects is walked too. Nothing new is depended on: pdfium hands over the
/// font's bytes, the OS/2 and post tables are read at fixed offsets.
pub fn font_programs(page: &Page) -> Programs {
    let mut out: IndexMap<String, (Option<i64>, bool)> = IndexMap::default();
    fn walk(objects: &[R::FPDF_PAGEOBJECT], out: &mut IndexMap<String, (Option<i64>, bool)>) {
        for &o in objects {
            let t = unsafe { R::FPDFPageObj_GetType(o) };
            if t == R::FPDF_PAGEOBJ_FORM {
                let n = unsafe { R::FPDFFormObj_CountObjects(o) };
                let inner: Vec<_> = (0..n.max(0)).map(|i| unsafe { R::FPDFFormObj_GetObject(o, i as _) }).collect();
                walk(&inner, out);
                continue;
            }
            if t != R::FPDF_PAGEOBJ_TEXT {
                continue;
            }
            let f = unsafe { R::FPDFTextObj_GetFont(o) };
            let k = unsafe { R::FPDFFont_GetBaseFontName(f, std::ptr::null_mut(), 0) };
            let mut buf = vec![0u8; if k == 0 { 1 } else { k }];
            unsafe { R::FPDFFont_GetBaseFontName(f, buf.as_mut_ptr() as *mut _, buf.len()) };
            let name = py::utf8_ignore(&buf);
            let name = name.trim_end_matches('\0').to_string();
            if out.contains_key(&name) {
                continue;
            }
            out.insert(name.clone(), (None, false));
            let mut size: usize = 0;
            if unsafe { R::FPDFFont_GetFontData(f, std::ptr::null_mut(), 0, &mut size) } == 0 || size == 0 {
                continue;
            }
            let mut data = vec![0u8; size];
            unsafe { R::FPDFFont_GetFontData(f, data.as_mut_ptr(), data.len(), &mut size) };
            let w = unsafe { R::FPDFFont_GetWeight(f) };
            // the descriptor's weight stands where it is on the scale (weight_of)
            out.insert(name, (if (100..=1000).contains(&w) { None } else { os2_weight(&data) }, program_italic(&data)));
        }
    }
    let n = unsafe { R::FPDFPage_CountObjects(page.raw) };
    let top: Vec<_> = (0..n.max(0)).map(|i| unsafe { R::FPDFPage_GetObject(page.raw, i) }).collect();
    walk(&top, &mut out);
    let mut programs = Programs::default();
    for (name, (weight, italic)) in out {
        if italic {
            programs.italic.insert(name.clone());
        }
        if let Some(w) = weight {
            programs.weights.insert(name, w);
        }
    }
    programs
}

// The names TeX gives the glyphs of its math fonts - CMSY, CMEX, MSAM, MSBM and their heirs (Latin Modern, txfonts,
// pxfonts, Libertine's math) - which are not in the Adobe Glyph List pdfium reads names by: the character each stands
// for. A big delimiter or operator is named for its size after its base, and a wide accent for its width (TEX_SIZE).
const TEX_GLYPHS: &str = "
    bardbl:2016 vextendsingle:7C vextenddouble:2016 negationslash:338 mapsto:21A6 mapstochar:21A6 owner:220B
    angbracketleft:27E8 angbracketright:27E9 floorleft:230A floorright:230B ceilingleft:2308 ceilingright:2309
    llbracket:27E6 rrbracket:27E7 dblbracketleft:27E6 dblbracketright:27E7 similarequal:2243
    colonequal:2254 nequal:2260 nelement:2209 prime:2032 square:25A1 Box:25A1 squaresolid:25A0 bigcircle:25EF
    circlecopyrt:25EF lessorequalslant:2A7D greaterorequalslant:2A7E lessorsimilar:2272 greaterorsimilar:2273
    subsetnoteql:228A supersetnoteql:228B precedesequal:2AAF forces:22A9 defines:225C check:2713 lscript:2113
    planckover2pi:210F planckover2pi1:210F vector:20D7 vec:20D7 dotacc:2D9 anticlockwise:21BA clockwise:21BB
    archrightdown:21B7 arrowvert:23D0 shortrightarrow:2192 arrowhookleft:21AA arrowhookright:21A9
    unionsq:2294 unionmulti:228E circledot:2299
    parenlefttp:239B parenleftex:239C parenleftbt:239D parenrighttp:239E parenrightex:239F parenrightbt:23A0
    bracketlefttp:23A1 bracketleftex:23A2 bracketleftbt:23A3 bracketrighttp:23A4 bracketrightex:23A5
    bracketrightbt:23A6 bracelefttp:23A7 braceleftmid:23A8 braceleftbt:23A9 braceex:23AA bracerighttp:23AB
    bracerightmid:23AC bracerightbt:23AD integraltp:2320 integralbt:2321 integralex:23AE radicalbt:23B7
    bracehtipdownleft:23DE bracehtipdownright:23DE bracehtipupleft:23DF bracehtipupright:23DF";
const TEX_BASES: &str = "
    parenleft:28 parenright:29 bracketleft:5B bracketright:5D braceleft:7B braceright:7D angbracketleft:27E8
    angbracketright:27E9 floorleft:230A floorright:230B ceilingleft:2308 ceilingright:2309 slash:2F backslash:5C
    radical:221A summation:2211 product:220F coproduct:2210 integral:222B contintegral:222E union:22C3
    intersection:22C2 logicaland:22C0 logicalor:22C1 circleplus:2A01 circlemultiply:2A02 circledot:2A00
    unionsq:2A06 unionmulti:2A04 hat:2C6 tilde:2DC";
/// x the font size: the unit a file writes its glyph widths in, a thousandth of the font size.
pub const EM_UNIT: f64 = 0.001;

fn tex_table(src: &'static str) -> IndexMap<&'static str, char> {
    src.split_whitespace().map(|p| {
        let (n, u) = p.split_once(':').unwrap();
        (n, char::from_u32(u32::from_str_radix(u, 16).unwrap()).unwrap())
    }).collect()
}

fn tex_glyphs() -> &'static IndexMap<&'static str, char> {
    static T: std::sync::OnceLock<IndexMap<&'static str, char>> = std::sync::OnceLock::new();
    T.get_or_init(|| tex_table(TEX_GLYPHS))
}

fn tex_bases() -> &'static IndexMap<&'static str, char> {
    static T: std::sync::OnceLock<IndexMap<&'static str, char>> = std::sync::OnceLock::new();
    T.get_or_init(|| tex_table(TEX_BASES))
}

fn tex_size() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"(big|Big|bigg|Bigg|text|display|wide|wider|widest)\d*$").unwrap())
}

/// The character a glyph's name says, where pdfium cannot tell: TeX's names (TEX_GLYPHS; a sized one by its base,
/// »parenleftbigg« is »(«, »summationtext« is »∑«, »hatwide« is »ˆ«), and a ligature named by its letters joined by
/// »_« (»f_i.liga« is »fi«), as the Adobe Glyph List has it. What follows a full stop is a variant of the glyph
/// (»summationtext.1«). None for every other name: pdfium reads the Adobe Glyph List's names itself, and a name made
/// of a number (»C101«, »g18«) says nothing.
pub fn glyph_char(name: Option<&str>) -> Option<String> {
    let name = name.unwrap_or("").split('.').next().unwrap();
    if let Some(c) = tex_glyphs().get(name) {
        return Some(c.to_string());
    }
    if let Some(m) = tex_size().find(name) {
        if let Some(c) = tex_bases().get(&name[..m.start()]) {
            return Some(c.to_string());
        }
    }
    let parts: Vec<&str> = name.split('_').collect();
    if parts.len() > 1 && parts.iter().all(|p| py::len(p) == 1 && crate::unicode::str_isalpha(p)) {
        return Some(parts.concat());
    }
    None
}

/// What reading a font program raises: what glyph_names catches (an index, a key, a struct, a value, a division) -
/// and a type, which it does not, and which fails the page.
#[derive(Debug)]
pub enum Bad {
    Caught,
    Type,
}

type Got<T> = Result<T, Bad>;

/// A number in a CFF DICT or a charstring: an int or a float, as Python has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    pub fn f(self) -> f64 {
        match self {
            Num::Int(i) => i as f64,
            Num::Float(x) => x,
        }
    }
    /// The number as an index: a float raises TypeError in Python.
    fn index(self) -> Got<i64> {
        match self {
            Num::Int(i) => Ok(i),
            Num::Float(_) => Err(Bad::Type),
        }
    }
    fn add(self, o: Num) -> Num {
        match (self, o) {
            (Num::Int(a), Num::Int(b)) => Num::Int(a + b),
            _ => Num::Float(self.f() + o.f()),
        }
    }
    fn le(self, o: f64) -> bool {
        self.f() <= o
    }
}

fn byte(d: &[u8], i: i64) -> Got<u8> {
    py::at(d, i).ok_or(Bad::Caught)
}

fn unpack_u16(b: &[u8]) -> Got<i64> {
    if b.len() != 2 { Err(Bad::Caught) } else { Ok(u16::from_be_bytes([b[0], b[1]]) as i64) }
}

/// A CFF INDEX at offset o: its items, and the offset after it.
pub fn cff_index(d: &[u8], o: i64) -> Got<(Vec<Vec<u8>>, i64)> {
    let n = unpack_u16(py::slice(d, o, o + 2))?;
    if n == 0 {
        return Ok((vec![], o + 2));
    }
    let s = byte(d, o + 2)? as i64;
    let offs: Vec<i64> = (0..n + 1).map(|i| {
        py::slice(d, o + 3 + i * s, o + 3 + (i + 1) * s).iter().fold(0i64, |a, &b| a.wrapping_mul(256).wrapping_add(b as i64))
    }).collect();
    let base = o + 2 + (n + 1) * s;
    Ok(((0..n as usize).map(|i| py::slice(d, base + offs[i], base + offs[i + 1]).to_vec()).collect(), base + offs[n as usize]))
}

/// A number in a CFF DICT or a charstring at offset i: its value and the offset after it, or None for an operator.
pub fn charstring_number(b: &[u8], i: i64, t2: bool) -> Got<(Option<Num>, i64)> {
    let v = byte(b, i)? as i64;
    if v == 28 {
        let s = py::slice(b, i + 1, i + 3);
        if s.len() != 2 {
            return Err(Bad::Caught);
        }
        return Ok((Some(Num::Int(i16::from_be_bytes([s[0], s[1]]) as i64)), i + 3));
    }
    if v < 32 {
        return Ok((None, i));
    }
    if v <= 246 {
        return Ok((Some(Num::Int(v - 139)), i + 1));
    }
    if v <= 250 {
        return Ok((Some(Num::Int((v - 247) * 256 + byte(b, i + 1)? as i64 + 108)), i + 2));
    }
    if v <= 254 {
        return Ok((Some(Num::Int(-(v - 251) * 256 - byte(b, i + 1)? as i64 - 108)), i + 2));
    }
    let s = py::slice(b, i + 1, i + 5);
    if s.len() != 4 {
        return Err(Bad::Caught);
    }
    let x = i32::from_be_bytes([s[0], s[1], s[2], s[3]]) as f64;
    Ok((Some(Num::Float(x / if t2 { 65536.0 } else { 1.0 })), i + 5))
}

/// A CFF DICT: operator -> operands (escaped operators as 1200 + the second byte).
pub fn cff_dict(b: &[u8]) -> Got<IndexMap<i64, Vec<Num>>> {
    let mut out = IndexMap::default();
    let mut ops: Vec<Num> = vec![];
    let mut i = 0i64;
    while i < b.len() as i64 {
        let v = byte(b, i)?;
        if v == 29 {
            let s = py::slice(b, i + 1, i + 5);
            if s.len() != 4 {
                return Err(Bad::Caught);
            }
            ops.push(Num::Int(i32::from_be_bytes([s[0], s[1], s[2], s[3]]) as i64));
            i += 5;
        } else if v == 30 {
            let mut digits = String::new();
            i += 1;
            let nib = |k: u8| "0123456789.EE?-".as_bytes()[k as usize] as char;
            loop {
                let x = byte(b, i)?;
                let (hi, lo) = (x >> 4, x & 0xF);
                i += 1;
                if hi == 0xF {
                    break;
                }
                digits.push(nib(hi));
                if hi == 0xC {
                    digits.push('-');
                }
                if lo == 0xF {
                    break;
                }
                digits.push(nib(lo));
                if lo == 0xC {
                    digits.push('-');
                }
            }
            let t = digits.replace("E-", "e-").replace('E', "e");
            if t.is_empty() {
                ops.push(Num::Float(0.0)); // float(0)
            } else {
                ops.push(Num::Float(py_float(&t).ok_or(Bad::Caught)?));
            }
        } else if v <= 21 {
            let key = if v == 12 { 1200 + byte(b, i + 1)? as i64 } else { v as i64 };
            out.insert(key, std::mem::take(&mut ops));
            i += if v == 12 { 2 } else { 1 };
        } else {
            let (n, j) = charstring_number(b, i, false)?;
            if let Some(n) = n {
                ops.push(n);
            }
            i = j.max(i + 1);
        }
    }
    Ok(out)
}

/// `float(s)` of a number written in digits, a point, an exponent and signs - None where Python raises ValueError.
fn py_float(s: &str) -> Option<f64> {
    let ok = !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || ".eE+-".contains(c));
    if !ok {
        return None;
    }
    let (mant, exp) = match s.find(['e', 'E']) {
        Some(k) => (&s[..k], Some(&s[k + 1..])),
        None => (s, None),
    };
    let mant_ok = {
        let m = mant.strip_prefix(['+', '-']).unwrap_or(mant);
        let parts: Vec<&str> = m.split('.').collect();
        parts.len() <= 2 && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())) && m.chars().any(|c| c.is_ascii_digit())
    };
    let exp_ok = exp.is_none_or(|e| {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        !e.is_empty() && e.chars().all(|c| c.is_ascii_digit())
    });
    if !mant_ok || !exp_ok {
        return None;
    }
    s.parse().ok()
}

/// A CFF glyph's advance, from its charstring: the width stands as an extra first operand before the first operator
/// that clears the stack, else it is the default.
pub fn type2_width(cs: &[u8], default: Num, nominal: Num) -> Got<Option<Num>> {
    let mut ops: Vec<Num> = vec![];
    let mut i = 0i64;
    while i < cs.len() as i64 {
        let (n, j) = charstring_number(cs, i, true)?;
        if let Some(n) = n {
            ops.push(n);
            i = j;
            continue;
        }
        let (v, k) = (cs[i as usize], ops.len());
        let extra = match v {
            1 | 3 | 18 | 19 | 20 | 23 => k % 2 == 1, // stems, and hint masks after implied ones
            21 => k > 2,                             // rmoveto
            4 | 22 => k > 1,                         // vmoveto, hmoveto
            14 => k == 1 || k == 5,                  // endchar
            _ => return Ok(None),
        };
        return Ok(Some(if extra { nominal.add(ops[0]) } else { default }));
    }
    Ok(None)
}

/// Type 1's encryption undone (eexec with r 55665, a charstring with r 4330).
pub fn type1_decrypt(b: &[u8], r: u32) -> Vec<u8> {
    let mut r = r;
    let mut out = Vec::with_capacity(b.len());
    for &x in b {
        out.push(x ^ (r >> 8) as u8);
        r = ((x as u32 + r) * 52845 + 22719) & 0xFFFF;
    }
    out
}

/// A font program's names: {code: (name, advance in em, or None where the program has no such glyph)}.
pub type ProgramNames = IndexMap<i64, (String, Option<f64>)>;

/// The names a simple font's own program gives the glyphs of its codes, with each glyph's advance in em:
/// {code: (name, advance)}: a CFF font's own encoding with the names of its own strings - a name from CFF's standard
/// strings is in the Adobe Glyph List, which pdfium reads itself - or a Type 1 font's encoding in its clear text
/// (»dup 54 /lessorequalslant put«), the advance from the glyph's charstring. Nothing for a CID font, a font in a
/// predefined encoding, or a program that cannot be read. The advance is None where the program has no such glyph.
/// A program read wrong so that Python raises a TypeError fails the page, as there (a panic).
pub fn glyph_names(data: &[u8]) -> ProgramNames {
    match glyph_names_or(data) {
        Ok(v) => v,
        Err(Bad::Caught) => IndexMap::default(),
        Err(Bad::Type) => panic!("TypeError in glyph_names"),
    }
}

fn glyph_names_or(data: &[u8]) -> Got<ProgramNames> {
    if data.first() == Some(&1) {
        let (_, o) = cff_index(data, byte(data, 2)? as i64)?;
        let (tops, o) = cff_index(data, o)?;
        let (strings, _) = cff_index(data, o)?;
        let top = cff_dict(tops.first().ok_or(Bad::Caught)?)?;
        let first = |k: i64, d: Num| -> Got<Num> {
            match top.get(&k) {
                None => Ok(d),
                Some(v) => v.first().copied().ok_or(Bad::Caught),
            }
        };
        if top.contains_key(&1230) || first(16, Num::Int(0))?.le(1.0) || first(15, Num::Int(0))?.le(2.0) {
            return Ok(IndexMap::default());
        }
        let em = first(1207, Num::Float(0.001))?;
        let charstrings = cff_index(data, top.get(&17).ok_or(Bad::Caught)?.first().ok_or(Bad::Caught)?.index()?)?.0;
        let (size, at) = match top.get(&18) {
            None => (Num::Int(0), Num::Int(0)),
            Some(v) if v.len() == 2 => (v[0], v[1]),
            Some(_) => return Err(Bad::Caught),
        };
        let private = if size.f() != 0.0 {
            let (a, s) = (at.index()?, size.index()?);
            cff_dict(py::slice(data, a, a + s))?
        } else {
            IndexMap::default()
        };
        let pfirst = |k: i64| -> Got<Num> {
            match private.get(&k) {
                None => Ok(Num::Int(0)),
                Some(v) => v.first().copied().ok_or(Bad::Caught),
            }
        };
        let (default, nominal) = (pfirst(20)?, pfirst(21)?);
        let mut sids: Vec<i64> = vec![0];
        let mut p = top.get(&15).ok_or(Bad::Caught)?.first().ok_or(Bad::Caught)?.index()?;
        let form = byte(data, p)?;
        p += 1;
        while sids.len() < charstrings.len() {
            let first = unpack_u16(py::slice(data, p, p + 2))?;
            if form == 0 {
                sids.push(first);
                p += 2;
                continue;
            }
            let left = if form == 1 { byte(data, p + 2)? as i64 } else { unpack_u16(py::slice(data, p + 2, p + 4))? };
            p += if form == 1 { 3 } else { 4 };
            sids.extend(first..first + left + 1);
        }
        let ns = strings.len() as i64;
        let glyph = |g: i64| -> Got<Option<(String, Option<f64>)>> {
            if !(g < sids.len() as i64 && 391 <= sids[g as usize] && sids[g as usize] < 391 + ns) {
                return Ok(None);
            }
            let cs = charstrings.get(g as usize).ok_or(Bad::Caught)?;
            let w = type2_width(cs, default, nominal)?;
            Ok(Some((py::latin1(&strings[(sids[g as usize] - 391) as usize]), w.map(|w| w.f() * em.f()))))
        };
        let mut codes: IndexMap<i64, Option<(String, Option<f64>)>> = IndexMap::default();
        let mut p = top.get(&16).ok_or(Bad::Caught)?.first().ok_or(Bad::Caught)?.index()?;
        let form = byte(data, p)?;
        p += 1;
        if form & 0x7F == 0 {
            let n = byte(data, p)? as i64;
            for g in 1..n + 1 {
                codes.insert(byte(data, p + g)? as i64, glyph(g)?);
            }
            p += n + 1;
        } else {
            let mut g = 1i64;
            let n = byte(data, p)? as i64;
            for r in 0..n {
                let (first, left) = (byte(data, p + 1 + 2 * r)? as i64, byte(data, p + 2 + 2 * r)? as i64);
                for c in first..first + left + 1 {
                    codes.insert(c, glyph(g)?);
                    g += 1;
                }
            }
            p += 2 * n + 1;
        }
        if form & 0x80 != 0 {
            let mut byname: IndexMap<&[u8], i64> = IndexMap::default();
            for (g, &s) in sids.iter().enumerate() {
                if 391 <= s && s < 391 + ns {
                    byname.insert(&strings[(s - 391) as usize], g as i64);
                }
            }
            let n = byte(data, p)? as i64;
            for r in 0..n {
                let sid = unpack_u16(py::slice(data, p + 2 + 3 * r, p + 4 + 3 * r))?;
                if 391 <= sid && sid < 391 + ns {
                    if let Some(&g) = byname.get(strings[(sid - 391) as usize].as_slice()) {
                        codes.insert(byte(data, p + 1 + 3 * r)? as i64, glyph(g)?);
                    }
                }
            }
        }
        return Ok(codes.into_iter().filter_map(|(c, n)| n.map(|n| (c, n))).collect());
    }
    if data.starts_with(b"%!") {
        let k = py::find(data, b"eexec");
        let clear = py::latin1(py::slice(data, 0, k));
        let s = py::S;
        let fm = regex::Regex::new(&format!(r"/FontMatrix[{s}]*\[[{s}]*([-\d.eE]+)")).unwrap();
        let em = match fm.captures(&clear) {
            Some(m) => py_float(&m[1]).ok_or(Bad::Caught)?,
            None => 0.001,
        };
        let dup = regex::Regex::new(&format!(r"dup[{s}]+(\d+)[{s}]*/([^{s}/\[\]{{}}()<>]+)[{s}]+put")).unwrap();
        let mut names: IndexMap<i64, String> = IndexMap::default();
        for m in dup.captures_iter(&clear) {
            names.insert(int_of(&m[1]), m[2].to_string());
        }
        let rest = py::slice(data, k + 5, data.len() as i64);
        let start = rest.iter().position(|b| !b"\r\n\t ".contains(b)).unwrap_or(rest.len());
        let mut secret: Vec<u8> = rest[start..].to_vec();
        let hex4 = regex::bytes::Regex::new(r"\A[0-9A-Fa-f]{4}\z").unwrap();
        if hex4.is_match(&secret[..secret.len().min(4)]) {
            let digits: Vec<u8> = secret.iter().copied().filter(|b| b.is_ascii_hexdigit()).collect();
            let even = &digits[..digits.len() / 2 * 2];
            secret = even.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap()).collect();
        }
        let private = py::slice(&type1_decrypt(&secret, 55665), 4, i64::MAX).to_vec();
        let leniv = regex::bytes::Regex::new(r"(?-u)/lenIV\s+(\d+)").unwrap();
        let skip = match leniv.captures(&private) {
            Some(m) => py::int_digits(std::str::from_utf8(&m[1]).unwrap()),
            None => 4,
        };
        let mut widths: IndexMap<String, f64> = IndexMap::default();
        let at = py::find(&private, b"/CharStrings");
        let cs_re = regex::bytes::Regex::new(r"(?-u)/([^\s/\[\]{}()<>]+)\s+(\d+)\s+(?:RD|-\|)\s").unwrap();
        let hay = py::slice(&private, at, i64::MAX);
        let values: Vec<&String> = names.values().collect();
        for m in cs_re.captures_iter(hay) {
            let name = py::latin1(&m[1]);
            if !values.contains(&&name) {
                continue;
            }
            let end = m.get(0).unwrap().end() as i64;
            let len = py::int_digits(std::str::from_utf8(&m[2]).unwrap());
            let raw = py::slice(&private, at + end, (at + end).saturating_add(len));
            let cs = type1_decrypt(raw, 4330);
            let cs = py::slice(&cs, skip, i64::MAX);
            let mut ops: Vec<Num> = vec![];
            let mut i = 0i64;
            while i < cs.len() as i64 {
                let (n, j) = charstring_number(cs, i, false)?;
                let Some(n) = n else { break };
                ops.push(n);
                i = j;
            }
            if i < cs.len() as i64 && cs[i as usize] == 13 && ops.len() >= 2 {
                widths.insert(name, ops[1].f() * em); // hsbw
            } else if i + 1 < cs.len() as i64 && &cs[i as usize..i as usize + 2] == b"\x0c\x07" && ops.len() >= 4 {
                widths.insert(name, ops[2].f() * em); // sbw
            }
        }
        return Ok(names.into_iter().map(|(c, n)| {
            let w = widths.get(&n).copied();
            (c, (n, w))
        }).collect());
    }
    Ok(IndexMap::default())
}

/// `int(s)` of the digits a str pattern's `\d` takes - any of Unicode's decimal digits.
fn int_of(s: &str) -> i64 {
    let ascii: String = s.chars().map(|c| crate::unicode::decimal(c).map(|d| (b'0' + d) as char).unwrap_or(c)).collect();
    py::int_digits(&ascii)
}

/// The names a file gives the codes of its fonts: {SHA-1 of the font's program: (codes, builtin)}.
pub type FileNames = IndexMap<String, (IndexMap<i64, Option<String>>, bool)>;

/// The names the file itself gives the codes of its simple fonts - the /Differences of the font's /Encoding, the
/// encoding the page is drawn by - which pdfium reads but does not hand over: {SHA-1 of the font's program: (codes,
/// builtin)}, codes {code: name}, builtin whether the program's own encoding gives the codes the file does not name
/// (no /Encoding, or one without a /BaseEncoding). The program is the key because it is what pdfium hands over
/// (FPDFFont_GetFontData). Where fonts of the file share a program and name a code differently, or one names it and
/// another leaves it to the program, the code's name is None: which of them a glyph is drawn in is not known. Nothing
/// for a file that cannot be read.
///
/// But no encoding a font can base its own on names a code below 32: a font that does not name such a code in its
/// /Differences leaves it to its program's own encoding, and where that names nothing there either, the font draws no
/// glyph at the code - so a glyph drawn at it is the one the fonts that do name it say. Two »MinionPro-Regular« share a
/// program, one names 26 to 31 »f_i«, »f_f«, »T_h«, »f_l«, »f_t«, »f_f_i« and the other names nothing below 32: the
/// glyphs drawn at 26 to 31 are those ligatures (»a�nity« is »affinity«).
///
/// lopdf reads the file. A damaged file may be read otherwise by another library (qpdf); all the test documents, the
/// damaged ones among them, gave the same output with both.
pub fn file_glyph_names(data: &[u8]) -> FileNames {
    use lopdf::Object;
    let mut fonts: IndexMap<String, Vec<(IndexMap<i64, String>, bool)>> = IndexMap::default();
    let mut programs: IndexMap<String, Vec<u8>> = IndexMap::default();
    let Ok(pdf) = lopdf::Document::load_mem(data) else { return IndexMap::default() };
    let deref = |o: &Object| -> Option<Object> {
        match o {
            Object::Reference(id) => pdf.get_object(*id).ok().cloned(),
            _ => Some(o.clone()),
        }
    };
    for o in pdf.objects.values() {
        let Object::Dictionary(d) = o else { continue };
        if !matches!(d.get(b"Type").ok().and_then(|t| deref(t)), Some(Object::Name(ref n)) if n == b"Font") {
            continue;
        }
        let fd = d.get(b"FontDescriptor").ok().and_then(|t| deref(t));
        let p = match &fd {
            Some(Object::Dictionary(fd)) => [b"FontFile".as_slice(), b"FontFile2", b"FontFile3"].iter()
                .filter_map(|k| fd.get(k).ok().and_then(|t| deref(t))).next(),
            _ => None,
        };
        let Some(Object::Stream(p)) = p else { continue };
        let enc = d.get(b"Encoding").ok().and_then(|t| deref(t));
        let mut codes: IndexMap<i64, String> = IndexMap::default();
        let mut c = 0i64;
        if let Some(Object::Dictionary(e)) = &enc {
            if let Some(Object::Array(diffs)) = e.get(b"Differences").ok().and_then(|t| deref(t)) {
                for x in diffs.iter() {
                    match deref(x) {
                        Some(Object::Name(n)) => {
                            codes.insert(c, String::from_utf8_lossy(&n).into_owned());
                            c += 1;
                        }
                        Some(Object::Integer(i)) => c = i,
                        _ => {}
                    }
                }
            }
        }
        let builtin = enc.is_none() || matches!(&enc, Some(Object::Dictionary(e)) if e.get(b"BaseEncoding").is_err());
        let Ok(program) = p.get_plain_content() else { return IndexMap::default() };
        let key = sha1_smol::Sha1::from(&program).digest().to_string();
        fonts.entry(key.clone()).or_default().push((codes, builtin));
        programs.insert(key, program);
    }
    let mut own: FileNames = IndexMap::default();
    for (key, encs) in &fonts {
        let mut named: IndexMap<i64, Option<String>> = IndexMap::default();
        let mut program: Option<ProgramNames> = None;
        let mut all: Vec<i64> = encs.iter().flat_map(|(codes, _)| codes.keys().copied()).collect();
        all.sort();
        all.dedup();
        for c in all {
            if c < 32 {
                let prog = program.get_or_insert_with(|| glyph_names(&programs[key]));
                let mut n: std::collections::BTreeSet<String> = encs.iter().map(|(codes, _)| {
                    codes.get(&c).filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| prog.get(&c).map(|p| p.0.clone()).unwrap_or_default())
                }).collect();
                n.remove("");
                if !n.is_empty() {
                    named.insert(c, if n.len() == 1 { n.pop_first() } else { None });
                }
                continue;
            }
            let n: std::collections::BTreeSet<Option<String>> = encs.iter().map(|(codes, builtin)| {
                codes.get(&c).cloned().or(if *builtin { Some(String::new()) } else { None })
            }).collect();
            if n != [Some(String::new())].into_iter().collect() {
                named.insert(c, if n.len() == 1 { n.into_iter().next().unwrap() } else { None });
            }
        }
        own.insert(key.clone(), (named, encs.iter().all(|(_, b)| *b)));
    }
    own
}

/// An sfnt font program's tables (TrueType, OpenType): {tag: its bytes}. Empty for any other program; a table that
/// runs past the program's end is left out.
pub fn sfnt_tables(data: &[u8]) -> crate::maps::HashMap<[u8; 4], &[u8]> {
    let mut out = crate::maps::HashMap::default();
    if !(data.starts_with(b"\x00\x01\x00\x00") || data.starts_with(b"OTTO") || data.starts_with(b"true")) || data.len() < 12 {
        return out;
    }
    let n = u16::from_be_bytes([data[4], data[5]]) as usize;
    for i in 0..n {
        let at = 12 + 16 * i;
        let Some(rec) = data.get(at..at + 16) else { break };
        let off = u32::from_be_bytes(rec[8..12].try_into().unwrap()) as usize;
        let ln = u32::from_be_bytes(rec[12..16].try_into().unwrap()) as usize;
        if let Some(t) = data.get(off..off.saturating_add(ln)) {
            out.insert(rec[..4].try_into().unwrap(), t);
        }
    }
    out
}

fn be16(d: &[u8], k: usize) -> Option<usize> {
    Some(u16::from_be_bytes([*d.get(k)?, *d.get(k + 1)?]) as usize)
}

fn be32(d: &[u8], k: usize) -> Option<usize> {
    Some(u32::from_be_bytes([*d.get(k)?, *d.get(k + 1)?, *d.get(k + 2)?, *d.get(k + 3)?]) as usize)
}

/// Each glyph of a TrueType program as it is drawn, by its index: (its outline, the bytes of glyf, and its advance,
/// from hmtx). None for a program without those tables or with one that does not hold.
fn drawn_glyphs<'a>(t: &crate::maps::HashMap<[u8; 4], &'a [u8]>) -> Option<Vec<(&'a [u8], usize)>> {
    let (head, loca, glyf, maxp, hhea, hmtx) = (t.get(b"head")?, t.get(b"loca")?, *t.get(b"glyf")?, t.get(b"maxp")?, t.get(b"hhea")?, t.get(b"hmtx")?);
    let (n, long, metrics) = (be16(maxp, 4)?, be16(head, 50)? == 1, be16(hhea, 34)?);
    let mut out = Vec::with_capacity(n);
    for g in 0..n {
        let (a, b) = if long { (be32(loca, 4 * g)?, be32(loca, 4 * g + 4)?) } else { (2 * be16(loca, 2 * g)?, 2 * be16(loca, 2 * g + 2)?) };
        out.push((glyf.get(a..b)?, be16(hmtx, 4 * g.min(metrics.checked_sub(1)?))?));
    }
    Some(out)
}

/// The characters a TrueType program's cmap gives each glyph: {glyph index: code points}, from its Unicode subtables
/// (platform 0, and platform 3 with encoding 1 or 10) in format 4 or 12. None for a program without such a subtable,
/// or with one whose ranges do not rise one after the other, as the format has them - so no subtable is read for more
/// than every character once.
fn unicode_cmap(t: &crate::maps::HashMap<[u8; 4], &[u8]>) -> Option<std::collections::BTreeMap<usize, std::collections::BTreeSet<u32>>> {
    let cmap = *t.get(b"cmap")?;
    let mut out: std::collections::BTreeMap<usize, std::collections::BTreeSet<u32>> = Default::default();
    let mut any = false;
    for k in 0..be16(cmap, 2)? {
        let (platform, encoding, off) = (be16(cmap, 4 + 8 * k)?, be16(cmap, 6 + 8 * k)?, be32(cmap, 8 + 8 * k)?);
        if !(platform == 0 || platform == 3 && (encoding == 1 || encoding == 10)) {
            continue;
        }
        let Some(sub) = cmap.get(off..) else { continue };
        match be16(sub, 0) {
            Some(4) => {
                let seg2 = be16(sub, 6)?;
                let (ends, starts, deltas, ranges) = (14, 16 + seg2, 16 + 2 * seg2, 16 + 3 * seg2);
                let mut next = 0;
                for s in 0..seg2 / 2 {
                    let (end, start, delta, ro) = (be16(sub, ends + 2 * s)?, be16(sub, starts + 2 * s)?, be16(sub, deltas + 2 * s)?, be16(sub, ranges + 2 * s)?);
                    if start < next || end < start {
                        return None;
                    }
                    next = end + 1;
                    for c in start..=end.min(0xFFFE) {
                        let g = if ro == 0 { (c + delta) & 0xFFFF } else {
                            match be16(sub, ranges + 2 * s + ro + 2 * (c - start))? { 0 => 0, g => (g + delta) & 0xFFFF }
                        };
                        if g != 0 {
                            out.entry(g).or_default().insert(c as u32);
                        }
                    }
                }
                any = true;
            }
            Some(12) => {
                let mut next = 0;
                for k in 0..be32(sub, 12)? {
                    let (start, end, first) = (be32(sub, 16 + 12 * k)?, be32(sub, 20 + 12 * k)?, be32(sub, 24 + 12 * k)?);
                    if start < next || end < start || end > 0x10FFFF {
                        return None;
                    }
                    next = end + 1;
                    for c in start..=end {
                        out.entry(first + (c - start)).or_default().insert(c as u32);
                    }
                }
                any = true;
            }
            _ => {}
        }
    }
    any.then_some(out)
}

/// The characters twins give the glyphs of fonts without a map: {SHA-1 of a font's program: {glyph code: character}}.
pub type TwinChars = IndexMap<String, IndexMap<i64, String>>;

/// The characters of the glyphs of a font whose program has no map from its glyphs to characters, as a twin in the file
/// says them: {SHA-1 of the font's program (what pdfium hands over, FPDFFont_GetFontData): {glyph code: character}}. A
/// Type0 font with an Identity encoding (Identity-H, Identity-V) and a CIDFontType2 with the Identity CIDToGIDMap draws
/// the glyph whose index is the code. Where its TrueType program has no cmap and the file no ToUnicode, nothing says
/// what a glyph is - pdfium gives the code as the character - but another font of the file with the same face (the
/// descriptor's /FontName without its subset tag, face) can carry a subset of the same font with a cmap: a simple
/// TrueType font that writes some of the text. Word does it (whose body is set in »EAWBBP+Calibri« twice, as a Type0
/// font without a map and as a TrueType font with one, and its bold in »OXUELV+Calibri-Bold« without and
/// »EAWBBP+Calibri-Bold« with: without the twin, every page but the cover reads as glyphs without characters). The twin
/// is a subset of the same font, with the same indices, where the two programs have as many glyphs and every glyph both
/// draw is drawn the same, the same outline and the same advance - at least one: each subset draws only the glyphs its
/// own text needs (the Calibri twins draw 68 glyphs alike, and the Type0 font 27 more, »j«, »H«, »–«, that the twin's
/// cmap still names; a third »Calibri-Bold« of the file, a later Calibri of 6954 glyphs, draws none of the 10 both draw
/// alike). A glyph has the character the twin's cmap gives its index; where it gives several, the first (a space is
/// U+0020 and U+00A0: U+0020), and where twins differ, none. A control character is none, and a ligature of the
/// Alphabetic Presentation Forms is its letters, as pdfium gives one (»fi«); a ligature the cmap does not name (»ti«)
/// has no character. lopdf reads the file, as for file_glyph_names.
pub fn twin_chars(data: &[u8]) -> TwinChars {
    use lopdf::Object;
    let Ok(pdf) = lopdf::Document::load_mem(data) else { return IndexMap::default() };
    let deref = |o: Option<&Object>| -> Option<Object> {
        match o? {
            Object::Reference(id) => pdf.get_object(*id).ok().cloned(),
            o => Some(o.clone()),
        }
    };
    let name = |o: Option<Object>| -> Option<Vec<u8>> { if let Some(Object::Name(n)) = o { Some(n) } else { None } };
    let mut programs: IndexMap<String, Vec<u8>> = IndexMap::default();
    let mut named: IndexMap<Vec<u8>, crate::maps::IndexSet<String>> = IndexMap::default();
    // whether every font with the program draws the glyph whose index is the code
    let mut indexed: IndexMap<String, bool> = IndexMap::default();
    for o in pdf.objects.values() {
        let Object::Dictionary(d) = o else { continue };
        if name(deref(d.get(b"Type").ok())).as_deref() != Some(b"Font") {
            continue;
        }
        let (font, by_index) = match name(deref(d.get(b"Subtype").ok())).as_deref() {
            Some(b"Type0") => {
                let enc = name(deref(d.get(b"Encoding").ok()));
                let Some(Object::Array(a)) = deref(d.get(b"DescendantFonts").ok()) else { continue };
                let Some(Object::Dictionary(cid)) = deref(a.first()) else { continue };
                let identity = match deref(cid.get(b"CIDToGIDMap").ok()) {
                    None => true,
                    Some(Object::Name(n)) => n == b"Identity",
                    _ => false,
                };
                let by_index = matches!(enc.as_deref(), Some(b"Identity-H") | Some(b"Identity-V"))
                    && name(deref(cid.get(b"Subtype").ok())).as_deref() == Some(b"CIDFontType2") && identity;
                (cid, by_index)
            }
            Some(b"TrueType") => (d.clone(), false),
            _ => continue,
        };
        let Some(Object::Dictionary(fd)) = deref(font.get(b"FontDescriptor").ok()) else { continue };
        let Some(Object::Stream(p)) = deref(fd.get(b"FontFile2").ok()) else { continue };
        let Some(font_name) = name(deref(fd.get(b"FontName").ok())) else { continue };
        let Ok(program) = p.get_plain_content() else { continue };
        let key = sha1_smol::Sha1::from(&program).digest().to_string();
        *indexed.entry(key.clone()).or_insert(true) &= by_index;
        named.entry(crate::glyphs::face(Some(&String::from_utf8_lossy(&font_name))).into_bytes()).or_default().insert(key.clone());
        programs.insert(key, program);
    }
    let mut out: TwinChars = IndexMap::default();
    for keys in named.values() {
        for k in keys {
            let tables = sfnt_tables(&programs[k]);
            if !indexed[k] || tables.contains_key(b"cmap") {
                continue;
            }
            let Some(own) = drawn_glyphs(&tables) else { continue };
            let mut chars: std::collections::BTreeMap<usize, Option<u32>> = Default::default();
            for other in keys.iter().filter(|o| *o != k) {
                let t = sfnt_tables(&programs[other]);
                let (Some(map), Some(drawn)) = (unicode_cmap(&t), drawn_glyphs(&t)) else { continue };
                let both: Vec<usize> = (1..own.len().min(drawn.len())).filter(|&g| !own[g].0.is_empty() && !drawn[g].0.is_empty()).collect();
                if drawn.len() != own.len() || both.is_empty() || both.iter().any(|&g| own[g] != drawn[g]) {
                    continue;
                }
                for (g, cs) in map {
                    if g == 0 || g >= own.len() {
                        continue;
                    }
                    let Some(c) = cs.into_iter().find(|&c| c >= 0x20 && !(0x7F..0xA0).contains(&c)) else { continue };
                    let e = chars.entry(g).or_insert(Some(c));
                    if *e != Some(c) {
                        *e = None;
                    }
                }
            }
            let m: IndexMap<i64, String> = chars.into_iter().filter_map(|(g, c)| {
                let c = char::from_u32(c?)?;
                Some((g as i64, if ('\u{fb00}'..='\u{fb06}').contains(&c) { crate::unicode::normalize("NFKC", &c.to_string()) } else { c.to_string() }))
            }).collect();
            if !m.is_empty() {
                out.insert(k.clone(), m);
            }
        }
    }
    out
}

/// The programs of the file's fonts, each with whether every font of the file that draws with it is a simple font -
/// Type1, TrueType, one byte for each code - and none a composite one (Type0), whose code is a CID: {SHA-1 of the
/// program: simple}. pdfium gives a glyph's code as its character where nothing maps the glyph to one
/// (FPDFText_HasUnicodeMapError), and the program is what pdfium hands over of a font (FPDFFont_GetFontData), as for
/// file_glyph_names; its name for a Type0 font is the CIDFont's (»AABNBN+SymbolMT« under »SymbolMT-Identity-H«), and
/// »Symbol« for »YBFKFK+Symbol«. Nothing for a file lopdf cannot read.
pub fn simple_fonts(data: &[u8]) -> IndexMap<String, bool> {
    use lopdf::Object;
    let mut out: IndexMap<String, bool> = IndexMap::default();
    let Ok(pdf) = lopdf::Document::load_mem(data) else { return out };
    let deref = |o: &Object| -> Option<Object> {
        match o {
            Object::Reference(id) => pdf.get_object(*id).ok().cloned(),
            _ => Some(o.clone()),
        }
    };
    let get = |d: &lopdf::Dictionary, k: &[u8]| d.get(k).ok().and_then(|o| deref(o));
    for o in pdf.objects.values() {
        let Object::Dictionary(d) = o else { continue };
        if !matches!(get(d, b"Type"), Some(Object::Name(ref n)) if n == b"Font") {
            continue;
        }
        let (font, simple) = match get(d, b"Subtype") {
            Some(Object::Name(n)) if matches!(n.as_slice(), b"Type1" | b"MMType1" | b"TrueType") => (d.clone(), true),
            Some(Object::Name(n)) if n == b"Type0" => {
                let Some(Object::Array(a)) = get(d, b"DescendantFonts") else { continue };
                let Some(Object::Dictionary(cid)) = a.first().and_then(|o| deref(o)) else { continue };
                (cid, false)
            }
            _ => continue,
        };
        let Some(Object::Dictionary(fd)) = get(&font, b"FontDescriptor") else { continue };
        let Some(Object::Stream(p)) = [b"FontFile".as_slice(), b"FontFile2", b"FontFile3"].iter().find_map(|k| get(&fd, k)) else { continue };
        let Ok(program) = p.get_plain_content() else { continue };
        *out.entry(sha1_smol::Sha1::from(&program).digest().to_string()).or_insert(true) &= simple;
    }
    out
}
