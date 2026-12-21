//! Values written as JSON (separators `, ` and `: `, floats as py::repr writes them, ASCII only,
//! `Infinity` and `NaN`): the stage binary writes what the reader has at a step of the reading, one line a page,
//! and the same reading gives the same text.
use crate::maps::IndexMap;

pub trait Dump {
    fn dump(&self, out: &mut String);
}

pub fn to_string<T: Dump + ?Sized>(v: &T) -> String {
    let mut s = String::new();
    v.dump(&mut s);
    s
}

impl Dump for f64 {
    fn dump(&self, out: &mut String) {
        if self.is_nan() {
            out.push_str("NaN")
        } else if self.is_infinite() {
            out.push_str(if *self > 0.0 { "Infinity" } else { "-Infinity" })
        } else {
            out.push_str(&crate::py::repr(*self))
        }
    }
}

impl Dump for f32 {
    fn dump(&self, out: &mut String) {
        (*self as f64).dump(out)
    }
}

macro_rules! dump_int {
    ($($t:ty),*) => {$(
        impl Dump for $t {
            fn dump(&self, out: &mut String) { out.push_str(&self.to_string()) }
        }
    )*};
}
dump_int!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize);

impl Dump for bool {
    fn dump(&self, out: &mut String) {
        out.push_str(if *self { "true" } else { "false" })
    }
}

impl Dump for str {
    fn dump(&self, out: &mut String) {
        out.push('"');
        for c in self.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                ' '..='~' => out.push(c),
                _ => {
                    let mut buf = [0u16; 2];
                    for u in c.encode_utf16(&mut buf) {
                        out.push_str(&format!("\\u{:04x}", u));
                    }
                }
            }
        }
        out.push('"');
    }
}

impl Dump for String {
    fn dump(&self, out: &mut String) {
        self.as_str().dump(out)
    }
}

impl Dump for char {
    fn dump(&self, out: &mut String) {
        self.to_string().dump(out)
    }
}

impl<T: Dump + ?Sized> Dump for &T {
    fn dump(&self, out: &mut String) {
        (**self).dump(out)
    }
}

impl<T: Dump> Dump for Option<T> {
    fn dump(&self, out: &mut String) {
        match self {
            Some(v) => v.dump(out),
            None => out.push_str("null"),
        }
    }
}

impl<T: Dump> Dump for [T] {
    fn dump(&self, out: &mut String) {
        out.push('[');
        for (i, v) in self.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            v.dump(out);
        }
        out.push(']');
    }
}

impl<T: Dump> Dump for Vec<T> {
    fn dump(&self, out: &mut String) {
        self.as_slice().dump(out)
    }
}

impl<T: Dump, const N: usize> Dump for [T; N] {
    fn dump(&self, out: &mut String) {
        self.as_slice().dump(out)
    }
}

macro_rules! dump_tuple {
    ($($n:tt $t:ident),*) => {
        impl<$($t: Dump),*> Dump for ($($t,)*) {
            fn dump(&self, out: &mut String) {
                out.push('[');
                let mut _first = true;
                $( if !_first { out.push_str(", "); } _first = false; self.$n.dump(out); )*
                out.push(']');
            }
        }
    };
}
dump_tuple!(0 A);
dump_tuple!(0 A, 1 B);
dump_tuple!(0 A, 1 B, 2 C);
dump_tuple!(0 A, 1 B, 2 C, 3 D);
dump_tuple!(0 A, 1 B, 2 C, 3 D, 4 E);
dump_tuple!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F);
dump_tuple!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F, 6 G);
dump_tuple!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F, 6 G, 7 H);

/// A key of a dict: JSON's keys are strings, and json.dumps writes a number or a bool as its text.
pub trait Key {
    fn key(&self) -> String;
}

impl Key for String {
    fn key(&self) -> String {
        self.clone()
    }
}
impl Key for &str {
    fn key(&self) -> String {
        self.to_string()
    }
}
macro_rules! key_int {
    ($($t:ty),*) => {$( impl Key for $t { fn key(&self) -> String { self.to_string() } } )*};
}
key_int!(i32, i64, u32, u64, usize);

impl<K: Key, V: Dump> Dump for IndexMap<K, V> {
    fn dump(&self, out: &mut String) {
        out.push('{');
        for (i, (k, v)) in self.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            k.key().as_str().dump(out);
            out.push_str(": ");
            v.dump(out);
        }
        out.push('}');
    }
}

/// A record written as a dict of its fields, in the order given: `obj(&mut out, &[("x", &x), ("y", &y)])`.
pub fn obj(out: &mut String, fields: &[(&str, &dyn Dump)]) {
    out.push('{');
    for (i, (k, v)) in fields.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        k.dump(out);
        out.push_str(": ");
        v.dump(out);
    }
    out.push('}');
}

/// Text already written as JSON, put in as it is.
pub struct Raw(pub String);

impl Dump for Raw {
    fn dump(&self, out: &mut String) {
        out.push_str(&self.0)
    }
}
