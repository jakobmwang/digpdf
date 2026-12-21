//! The file: the PDF as pdfium opens it (opened), and why one cannot be read (Unreadable).
use crate::pdfium::{Document, R};
use std::rc::Rc;

/// Why a file cannot be read at all: said in a line on stderr.
#[derive(Debug, Clone)]
pub struct Unreadable(pub String);

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What opened gives: the document (None for a PDF without pages), the bytes it is read from, and whether pdfium
/// repaired the file to open it.
pub struct Opened {
    pub doc: Option<Document>,
    pub data: Rc<Vec<u8>>,
    /// pdfium could not read the file by the file's own table of its objects, and made one of its own from what it
    /// found in the file (Document::by_its_table): the file is damaged, and it is read as pdfium repaired it
    pub repaired: bool,
}

/// The PDF at path as pdfium opens it. The reader does not repair a file and does not look for damage in one: what
/// there is to say of a file's state, pdfium says.
/// - pdfium opens the file by the file's own table of its objects: it is read as it is.
/// - pdfium opens it, but could not use that table and made one of its own from what it found in the file - a file
///   cut short, or one whose table is wrong: the file is damaged, and it is read as pdfium repaired it
///   (Opened::repaired; a line on stderr says so). What is read of such a file is pdfium's reading of its bytes,
///   right or not: of a file cut short an earlier state, or less.
/// - pdfium does not open it: Unreadable says why - it cannot be opened, a password protects it, pdfium does not
///   know its encryption, it is empty or no PDF, or it is damaged.
/// The document is None for a PDF without pages - one pdfium read by its own table; a damaged file that pdfium
/// finds no page in is damaged, and cannot be read.
pub fn opened(path: &std::path::Path) -> Result<Opened, Unreadable> {
    opened_from(path, bytes_of(path)?)
}

/// The bytes of the file at path, or why it cannot be opened.
pub fn bytes_of(path: &std::path::Path) -> Result<Vec<u8>, Unreadable> {
    std::fs::read(path).map_err(|e| Unreadable(format!("{} cannot be opened: {}", path.display(), strerror(&e))))
}

/// The PDF whose bytes are data, as opened opens the file at path: where there are no files - in WebAssembly (web) -
/// the bytes are handed over, and path is the name the file is said by.
pub fn opened_from(path: &std::path::Path, data: Vec<u8>) -> Result<Opened, Unreadable> {
    let data = Rc::new(data);
    let code = match Document::open(data.clone()) {
        Ok(doc) => {
            let repaired = !doc.by_its_table();
            return Ok(Opened { doc: Some(doc), data, repaired });
        }
        Err(e) => e.err_code.unwrap_or(0) as i32,
    };
    if code == R::FPDF_ERR_PASSWORD {
        return Err(Unreadable(format!("{} is protected by a password, and cannot be read without it", path.display())));
    }
    if code == R::FPDF_ERR_SECURITY {
        return Err(Unreadable(format!("{} is encrypted in a way pdfium cannot read", path.display())));
    }
    if code == R::FPDF_ERR_SUCCESS {
        // pdfium opened it and found no page in it
        return match Document::pageless(&data) {
            Some(true) => Ok(Opened { doc: None, data, repaired: false }),
            _ => Err(Unreadable(format!("{} is damaged, and no page of it can be read", path.display()))),
        };
    }
    if data.is_empty() {
        return Err(Unreadable(format!("{} is empty", path.display())));
    }
    if find(&data, b"%PDF").is_none() && object_at(&data, 0).is_none() {
        return Err(Unreadable(format!("{} is not a PDF", path.display())));
    }
    Err(Unreadable(format!("{} is damaged, and cannot be read", path.display())))
}

/// PDF_SPACE: a byte of white space in a PDF (ISO 32000-1, 7.2.2).
fn sp(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

fn find(data: &[u8], sub: &[u8]) -> Option<usize> {
    data.windows(sub.len()).position(|w| w == sub)
}

/// The number of ASCII digits, held to i64 (Python's int has no bound).
fn int(b: &[u8]) -> i64 {
    crate::py::int_digits(std::str::from_utf8(b).unwrap_or("0"))
}

/// `»n g obj«` at i: the first number, a whole run of at most 10 digits that no digit, point or sign stands before,
/// white space, a run of at most 5 digits, white space, and `obj` with no letter after it. (start, end, n, g)
fn numbered_at(data: &[u8], i: usize) -> Option<(usize, usize, i64, i64)> {
    if !data[i].is_ascii_digit() || i > 0 && (data[i - 1].is_ascii_digit() || b".+-".contains(&data[i - 1])) {
        return None;
    }
    let n_ = data.len();
    let mut j = i;
    while j < n_ && data[j].is_ascii_digit() {
        j += 1;
    }
    let l1 = j - i;
    if l1 > 10 {
        return None;
    }
    let k = j;
    while j < n_ && sp(data[j]) {
        j += 1;
    }
    if j == k {
        return None;
    }
    let a2 = j;
    while j < n_ && data[j].is_ascii_digit() {
        j += 1;
    }
    let l2 = j - a2;
    if l2 == 0 || l2 > 5 {
        return None;
    }
    let k = j;
    while j < n_ && sp(data[j]) {
        j += 1;
    }
    if j == k || !data[j..].starts_with(b"obj") {
        return None;
    }
    let e = j + 3;
    if e < n_ && data[e].is_ascii_alphabetic() {
        return None;
    }
    Some((i, e, int(&data[i..i + l1]), int(&data[a2..a2 + l2])))
}

/// OBJECT.search(data, pos): »n g obj« from pos on.
fn object_at(data: &[u8], pos: usize) -> Option<(usize, usize, i64, i64)> {
    (pos..data.len()).find_map(|i| numbered_at(data, i))
}

/// Python's `e.strerror` of an OSError: the C library's text for its errno.
pub fn strerror(e: &std::io::Error) -> String {
    let s = e.to_string();
    // Rust writes "No such file or directory (os error 2)"; Python's strerror is the text alone
    match s.rfind(" (os error ") {
        Some(k) => s[..k].to_string(),
        None => s,
    }
}

/// SHA-256 of the bytes (FIPS 180-4), in lowercase hex: the stamp of the file a document was read from.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
        0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
        0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
        0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
        0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    // the message, a 1 bit, zeros to 56 bytes in the last block, and its length in bits
    let mut tail = data[data.len() / 64 * 64..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_be_bytes());
    for block in data[..data.len() / 64 * 64].chunks_exact(64).chain(tail.chunks_exact(64)) {
        let mut w = [0u32; 64];
        for (i, c) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            (hh, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(t2));
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// The image of the file, as lopdf reads it (pdf), whose data as the file stores it has the SHA-256 sha: the first
/// image stream with that data. None where there is none: an image in a page's content, »BI … ID … EI«, is no
/// object of its own.
pub fn image_stream<'a>(pdf: &'a lopdf::Document, sha: &str) -> Option<&'a lopdf::Stream> {
    pdf.objects.values().find_map(|o| match o {
        lopdf::Object::Stream(s) if matches!(s.dict.get(b"Subtype"), Ok(lopdf::Object::Name(n)) if n == b"Image")
            && sha256_hex(&s.content) == sha => Some(s),
        _ => None,
    })
}
