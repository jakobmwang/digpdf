//! The hash maps and sets digpdf keeps its things in: std's and indexmap's, with foldhash's hasher. It is seeded anew
//! in each process, as std's is, so no order of a map's keys is fixed that the reading could come to depend on, and
//! it hashes the small keys things are looked up by - an index, a glyph's place, a pair of numbers - several times
//! faster than std's SipHash.
pub type Hasher = foldhash::fast::RandomState;
pub type HashMap<K, V> = std::collections::HashMap<K, V, Hasher>;
pub type HashSet<K> = std::collections::HashSet<K, Hasher>;
pub type IndexMap<K, V> = indexmap::IndexMap<K, V, Hasher>;
pub type IndexSet<K> = indexmap::IndexSet<K, Hasher>;
