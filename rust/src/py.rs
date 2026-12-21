//! The reader's own way where Rust does a thing otherwise without a word. Each helper is what CPython
//! 3.12 does - the definitions the reader's rules were made with - and a rule calls it at every place
//! it does the thing: a Rust method of the same name gives another answer on some inputs, and no compiler error
//! says so.

/// `round(x)`: to the nearest whole number, a half to the even one (Rust's `round` takes a half away from 0).
pub fn round(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// `round(x)` kept as a float, where a rule goes on with it as one.
pub fn roundf(x: f64) -> f64 {
    x.round_ties_even()
}

/// `round(x, n)`: CPython rounds the exact binary value to n decimals, a half to the even one, and reads the
/// decimal back - as Rust's formatting to n decimals does (exact too), never `(x * 10^n).round() / 10^n`.
pub fn round_to(x: f64, n: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let s = format!("{:.*}", n, x);
    let y: f64 = s.parse().unwrap();
    // -0.0 stays -0.0, as CPython keeps the sign of what it rounds
    if y == 0.0 { 0.0f64.copysign(x) } else { y }
}

/// `sum(xs)` of floats: Python 3.12 sums with Neumaier's compensation, so a long sum comes out otherwise than adding
/// one after the other. The compensation is added at the end only where it is a number other than 0.
pub fn sum(xs: impl IntoIterator<Item = f64>) -> f64 {
    let (mut f, mut c) = (0.0f64, 0.0f64);
    for x in xs {
        let t = f + x;
        if f.abs() >= x.abs() { c += (f - t) + x } else { c += (x - t) + f }
        f = t;
    }
    if c != 0.0 && c.is_finite() { f + c } else { f }
}

/// `statistics.median(xs)` of floats: the middle of them sorted, or the mean of the two middle ones. Sorted as Python
/// sorts, stably by `<`: -0.0 and 0.0 are one value and keep their order. An empty list raises in Python: here a panic.
pub fn median(xs: impl IntoIterator<Item = f64>) -> f64 {
    let mut v: Vec<f64> = xs.into_iter().collect();
    assert!(!v.is_empty(), "no median for no data");
    sort_floats(&mut v);
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// Floats sorted as Python sorts them: stably, by `<`.
pub fn sort_floats(v: &mut [f64]) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
}

/// `a // b` of floats: CPython's floor division is made from fmod, and so `1 // 0.1 == 9.0` where floor(1 / 0.1) is
/// 10. A division by 0 raises in Python: here a panic.
pub fn floordiv(a: f64, b: f64) -> f64 {
    divmod(a, b).0
}

/// `a % b` of floats: CPython's, with the sign of b.
pub fn rem(a: f64, b: f64) -> f64 {
    divmod(a, b).1
}

/// CPython's float_divmod.
pub fn divmod(vx: f64, wx: f64) -> (f64, f64) {
    assert!(wx != 0.0, "float divmod()");
    let mut m = vx % wx; // C's fmod
    let mut div = (vx - m) / wx;
    if m != 0.0 {
        if (wx < 0.0) != (m < 0.0) {
            m += wx;
            div -= 1.0;
        }
    } else {
        m = 0.0f64.copysign(wx);
    }
    let floordiv = if div != 0.0 {
        let mut f = div.floor();
        if div - f > 0.5 {
            f += 1.0;
        }
        f
    } else {
        0.0f64.copysign(vx / wx)
    };
    (floordiv, m)
}

/// `a // b` of ints: rounded down, also for a negative divisor (Rust's `/` cuts toward 0, `div_euclid` differs for
/// a negative divisor).
pub fn floordiv_int(a: i64, b: i64) -> i64 {
    let q = a / b;
    if a % b != 0 && ((a < 0) != (b < 0)) { q - 1 } else { q }
}

/// `a % b` of ints: with the sign of b.
pub fn rem_int(a: i64, b: i64) -> i64 {
    let r = a % b;
    if r != 0 && ((r < 0) != (b < 0)) { r + b } else { r }
}

/// `math.hypot(x, y)`: CPython's own (vector_norm, exact to the last bit), not the C library's.
pub fn hypot(x: f64, y: f64) -> f64 {
    let (x, y) = (x.abs(), y.abs());
    let max = x.max(y);
    if max.is_infinite() {
        return max;
    }
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    vector_norm(&mut [x, y], max)
}

fn vector_norm(vec: &mut [f64], max: f64) -> f64 {
    if max == 0.0 || vec.len() <= 1 {
        return max;
    }
    let max_e = frexp_exp(max);
    if max_e < -1023 {
        for v in vec.iter_mut() {
            *v /= f64::MIN_POSITIVE;
        }
        return f64::MIN_POSITIVE * vector_norm(vec, max / f64::MIN_POSITIVE);
    }
    let scale = ldexp(1.0, -max_e);
    let (mut csum, mut frac1, mut frac2) = (1.0f64, 0.0f64, 0.0f64);
    for &v in vec.iter() {
        let x = v * scale;
        let (hi, lo) = dl_mul(x, x);
        let (shi, slo) = dl_fast_sum(csum, hi);
        csum = shi;
        frac1 += lo;
        frac2 += slo;
    }
    let mut h = (csum - 1.0 + (frac1 + frac2)).sqrt();
    let (hi, lo) = dl_mul(-h, h);
    let (shi, slo) = dl_fast_sum(csum, hi);
    csum = shi;
    frac1 += lo;
    frac2 += slo;
    let x = csum - 1.0 + (frac1 + frac2);
    h += x / (2.0 * h);
    h / scale
}

fn dl_fast_sum(a: f64, b: f64) -> (f64, f64) {
    let x = a + b;
    (x, (a - x) + b)
}

fn dl_mul(x: f64, y: f64) -> (f64, f64) {
    let z = x * y;
    (z, libm::fma(x, y, -z))
}

/// The exponent frexp gives: x = m * 2^e with 0.5 <= |m| < 1.
fn frexp_exp(x: f64) -> i32 {
    if x == 0.0 || !x.is_finite() {
        return 0;
    }
    let bits = x.to_bits();
    let e = ((bits >> 52) & 0x7ff) as i32;
    if e == 0 {
        // subnormal: scale up first
        return frexp_exp(x * 2f64.powi(64)) - 64;
    }
    e - 1022
}

fn ldexp(x: f64, e: i32) -> f64 {
    let mut x = x;
    let mut e = e;
    while e > 1000 {
        x *= 2f64.powi(1000);
        e -= 1000;
    }
    while e < -1000 {
        x *= 2f64.powi(-1000);
        e += 1000;
    }
    x * 2f64.powi(e)
}

/// `math.degrees(x)`: x times 180 / pi, as CPython has it.
pub fn degrees(x: f64) -> f64 {
    x * (180.0 / std::f64::consts::PI)
}

/// `math.radians(x)`: x times pi / 180, as CPython has it.
pub fn radians(x: f64) -> f64 {
    x * (std::f64::consts::PI / 180.0)
}

/// `repr(x)` and `str(x)` of a float, as Python writes it: the shortest digits that read back as x, in a point
/// notation from 1e-4 up to under 1e16 (with `.0` where it is whole), else as `1e-05`, `1.5e+16`.
pub fn repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    // the fewest digits that read back as x, and of those the nearest to x - a tie to the even digit, as Python
    // has it, where Rust's shortest form takes the larger: 595.2000122070312, not ...313
    let short = format!("{:e}", x); // "-1.2345e-5", "1e0"
    let n = short.split_once('e').unwrap().0.chars().filter(|c| c.is_ascii_digit()).count();
    let near = format!("{:.*e}", n - 1, x);
    let e = if near.parse::<f64>().unwrap() == x { near } else { short };
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let (sign, mant) = if let Some(m) = mant.strip_prefix('-') { ("-", m) } else { ("", mant) };
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let decpt = exp + 1; // x = 0.d1d2... * 10^decpt
    let n = digits.len() as i32;
    if -4 < decpt && decpt <= 16 {
        let s = if decpt <= 0 {
            format!("0.{}{}", "0".repeat((-decpt) as usize), digits)
        } else if decpt >= n {
            format!("{}{}.0", digits, "0".repeat((decpt - n) as usize))
        } else {
            format!("{}.{}", &digits[..decpt as usize], &digits[decpt as usize..])
        };
        format!("{}{}", sign, s)
    } else {
        let m = if n == 1 { digits.clone() } else { format!("{}.{}", &digits[..1], &digits[1..]) };
        let x = decpt - 1;
        format!("{}{}e{}{:02}", sign, m, if x < 0 { '-' } else { '+' }, x.abs())
    }
}

/// `"%g" % x`: 6 significant digits, trailing zeros cut, the exponent form below 1e-4 and from 1e6.
pub fn fmt_g(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let p = 6i32;
    let e = format!("{:.*e}", (p - 1) as usize, x); // rounded to 6 digits, as C's printf does
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if exp < -4 || exp >= p {
        let m = strip_zeros(mant);
        format!("{}e{}{:02}", m, if exp < 0 { '-' } else { '+' }, exp.abs())
    } else {
        strip_zeros(&format!("{:.*}", (p - 1 - exp) as usize, x))
    }
}

fn strip_zeros(s: &str) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() }
}

/// `c.isspace()`: Python's whitespace - Rust's (`char::is_whitespace`) and the four separators U+001C to U+001F.
pub fn isspace(c: char) -> bool {
    matches!(c, '\t'..='\r' | '\u{1c}'..='\u{20}' | '\u{85}' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

/// `s.strip()`: without Python's whitespace at either end.
pub fn strip(s: &str) -> &str {
    s.trim_matches(isspace)
}

/// `s.split()`: the pieces between runs of Python's whitespace.
pub fn split(s: &str) -> Vec<&str> {
    s.split(isspace).filter(|p| !p.is_empty()).collect()
}

/// `len(s)`: its characters (code points), not its bytes.
pub fn len(s: &str) -> usize {
    s.chars().count()
}

/// `bytes.decode("utf-8")` that fails as Python's does: None where the bytes are no UTF-8 (lone surrogates
/// included, which Python refuses as well).
pub fn utf8(b: &[u8]) -> Option<String> {
    String::from_utf8(b.to_vec()).ok()
}

/// `bytes.decode("latin-1")`: each byte its own character.
pub fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// `bytes.decode("utf-8", "ignore")`: what is no UTF-8 left out.
pub fn utf8_ignore(b: &[u8]) -> String {
    let mut out = String::new();
    let mut rest = b;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                return out;
            }
            Err(e) => {
                let (good, bad) = rest.split_at(e.valid_up_to());
                out.push_str(std::str::from_utf8(good).unwrap());
                let skip = e.error_len().unwrap_or(bad.len());
                rest = &bad[skip..];
            }
        }
    }
}

/// `min(a, b)` of floats: a unless b < a - of -0.0 and 0.0 the first, where Rust's `f64::min` may take either.
pub fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `max(a, b)` of floats: a unless b > a.
pub fn max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// `min(xs)` of floats: the first of the smallest. None raises in Python: here a panic.
pub fn min_of(xs: impl IntoIterator<Item = f64>) -> f64 {
    xs.into_iter().reduce(min).expect("min() arg is an empty sequence")
}

/// `max(xs)` of floats: the first of the largest.
pub fn max_of(xs: impl IntoIterator<Item = f64>) -> f64 {
    xs.into_iter().reduce(max).expect("max() arg is an empty sequence")
}

/// `min(xs, key=f)`: the first item whose key is the smallest (keys compared by `<`).
pub fn min_by_key<T, K: PartialOrd>(xs: impl IntoIterator<Item = T>, mut key: impl FnMut(&T) -> K) -> Option<T> {
    let mut best: Option<(T, K)> = None;
    for x in xs {
        let k = key(&x);
        if best.as_ref().is_none_or(|(_, b)| k < *b) {
            best = Some((x, k));
        }
    }
    best.map(|(x, _)| x)
}

/// `max(xs, key=f)`: the first item whose key is the largest (keys compared by `>`).
pub fn max_by_key<T, K: PartialOrd>(xs: impl IntoIterator<Item = T>, mut key: impl FnMut(&T) -> K) -> Option<T> {
    let mut best: Option<(T, K)> = None;
    for x in xs {
        let k = key(&x);
        if best.as_ref().is_none_or(|(_, b)| k > *b) {
            best = Some((x, k));
        }
    }
    best.map(|(x, _)| x)
}

// The functions of the C library's math (pow, atan2, tan, sin, cos, fma) as the libm crate computes them - musl's math,
// in Rust: the same to the last bit on every system. CPython calls the C library's, and that differs between systems
// (glibc, Windows' msvcrt, macOS) in the last bit; with these, every test document reads as it did with glibc's, though
// the two differ in the last bit of a few thousand calls.

/// `x ** y` of floats (pow), not made a square root where y is 0.5, which can differ in the last bit.
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

/// `math.atan2(y, x)`
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

/// `math.tan(x)`
pub fn tan(x: f64) -> f64 {
    libm::tan(x)
}

/// `math.sin(x)`
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}

/// `math.cos(x)`
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}

/// `v[start:stop]`: a negative end counts from the end, and both are held to the list - never an error.
pub fn slice<T>(v: &[T], start: i64, stop: i64) -> &[T] {
    let n = v.len() as i64;
    let at = |k: i64| if k < 0 { (k + n).max(0) } else { k.min(n) };
    let (a, b) = (at(start), at(stop));
    if b <= a { &v[0..0] } else { &v[a as usize..b as usize] }
}

/// Python's `\s` in a str pattern, as a class to put in a Rust pattern: Python's whitespace (isspace), which Rust's
/// `\s` lacks four of (U+001C to U+001F).
pub const S: &str = r"\t-\r\x1c-\x20\x85\xa0\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}";

/// `b[i]` of bytes: a negative index counts from the end; None where Python raises IndexError.
pub fn at(b: &[u8], i: i64) -> Option<u8> {
    let n = b.len() as i64;
    let k = if i < 0 { i + n } else { i };
    if 0 <= k && k < n { Some(b[k as usize]) } else { None }
}

/// `bytes.find(sub)`: the first place sub stands, or -1.
pub fn find(b: &[u8], sub: &[u8]) -> i64 {
    if sub.is_empty() {
        return 0;
    }
    b.windows(sub.len()).position(|w| w == sub).map(|k| k as i64).unwrap_or(-1)
}

/// `int(s)` of a string of ASCII digits, as large as it is: held to i64's range, where Python's has none.
pub fn int_digits(s: &str) -> i64 {
    s.parse::<i64>().unwrap_or(if s.starts_with('-') { i64::MIN } else { i64::MAX })
}

/// `statistics.mean(xs)` of floats that are not negative: Python sums them exactly (as fractions) and rounds the
/// mean once, to the nearest float, a half to the even one - where a float sum divided by the count rounds twice. An
/// empty list raises in Python: here a panic. (Every float is a whole number of 2^-1074, so the sum is held as a whole
/// number of them, in 64-bit pieces.)
pub fn mean(xs: impl IntoIterator<Item = f64>) -> f64 {
    const LIMBS: usize = 36; // 2^-1074 to past 2^1024, with room for the carries of a long sum
    let mut sum = [0u64; LIMBS];
    let mut n: u64 = 0;
    for x in xs {
        assert!(x >= 0.0 && x.is_finite(), "mean of a negative or infinite float");
        n += 1;
        if x == 0.0 {
            continue;
        }
        let bits = x.to_bits();
        let (exp, frac) = ((bits >> 52) as i64, bits & ((1u64 << 52) - 1));
        // x = m * 2^(shift - 1074)
        let (m, shift) = if exp == 0 { (frac, 0i64) } else { (frac | (1u64 << 52), exp - 1) };
        let (limb, off) = ((shift / 64) as usize, (shift % 64) as u32);
        let wide = (m as u128) << off;
        let mut carry = 0u128;
        for (k, part) in [wide as u64, (wide >> 64) as u64].into_iter().enumerate() {
            let s = sum[limb + k] as u128 + part as u128 + carry;
            sum[limb + k] = s as u64;
            carry = s >> 64;
        }
        let mut k = limb + 2;
        while carry != 0 {
            let s = sum[k] as u128 + carry;
            sum[k] = s as u64;
            carry = s >> 64;
            k += 1;
        }
    }
    assert!(n > 0, "mean requires at least one data point");
    // q, r = sum // n, sum % n
    let mut q = [0u64; LIMBS];
    let mut r: u128 = 0;
    for k in (0..LIMBS).rev() {
        let cur = (r << 64) | sum[k] as u128;
        q[k] = (cur / n as u128) as u64;
        r = cur % n as u128;
    }
    let bitlen = (0..LIMBS).rev().find(|&k| q[k] != 0).map(|k| 64 * k + 64 - q[k].leading_zeros() as usize).unwrap_or(0);
    let bit = |i: usize| (q[i / 64] >> (i % 64)) & 1;
    // keep 53 significant bits (fewer for a subnormal: as many as there are, in units of 2^-1074)
    let drop = bitlen.saturating_sub(53);
    let mut mant: u64 = 0;
    for i in (drop..bitlen).rev() {
        mant = (mant << 1) | bit(i);
    }
    // round to nearest, a half to even: by the first bit dropped, and whether anything after it (or the remainder) is set
    let up = if drop == 0 {
        2 * r > n as u128 || 2 * r == n as u128 && mant & 1 == 1
    } else {
        let sticky = (0..drop - 1).any(|i| bit(i) == 1) || r != 0;
        bit(drop - 1) == 1 && (sticky || mant & 1 == 1)
    };
    if up {
        mant += 1;
    }
    // mant * 2^(drop - 1074)
    scale(mant, drop as i64 - 1074)
}

/// m * 2^e, exactly where it is a float.
fn scale(m: u64, e: i64) -> f64 {
    // in two steps, so neither factor under- or overflows on its own
    let (a, b) = (e / 2, e - e / 2);
    (m as f64) * 2f64.powi(a as i32) * 2f64.powi(b as i32)
}

/// `xs.sort(key=f)`: stably, by keys compared with `<`, each key computed once (as Python does).
pub fn sort_by_key<T, K: PartialOrd>(xs: &mut Vec<T>, mut key: impl FnMut(&T) -> K) {
    let mut keyed: Vec<(K, T)> = xs.drain(..).map(|x| (key(&x), x)).collect();
    keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    xs.extend(keyed.into_iter().map(|(_, x)| x));
}

/// `sorted(xs, key=f)` (sort_by_key).
pub fn sorted_by_key<T, K: PartialOrd>(xs: impl IntoIterator<Item = T>, key: impl FnMut(&T) -> K) -> Vec<T> {
    let mut v: Vec<T> = xs.into_iter().collect();
    sort_by_key(&mut v, key);
    v
}
