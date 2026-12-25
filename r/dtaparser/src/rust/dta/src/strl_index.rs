//! Where each strL's payload is (plan 0008 M1): four parallel arrays
//! sorted by key, about 20 bytes a strL. A `HashMap` took 106 to 130,
//! so tens of millions of strLs filled wasm's 4 GiB. An index of only a
//! file's first strLs (ADR 0064) is in the file's order instead.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::error::{Error, ErrorKind, Result};

/// Largest variable number and observation a key holds: `v < 2^24`,
/// `o < 2^40`, which every release's cells fit (117: 4 + 4 bytes, but
/// variable numbers are small; 118: 2 + 6; 119: 3 + 5).
const V_BITS: u32 = 24;
const O_BITS: u32 = 40;

/// The key of strL (`v`, `o`), or None if it does not fit.
pub(crate) fn key(v: u64, o: u64) -> Option<u64> {
    (v < 1 << V_BITS && o < 1 << O_BITS).then_some((v << O_BITS) | o)
}

/// Orders keys by observation, then variable: how writers store strLs.
pub(crate) fn by_row(key: u64) -> u64 {
    key.rotate_left(V_BITS)
}

/// One strL's place in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StrlEntry {
    pub offset: u64,
    pub len: u32,
    pub binary: bool,
}

#[derive(Debug, Default)]
pub(crate) struct StrlIndex {
    keys: Vec<u64>,
    offsets: Vec<u64>,
    lens: Vec<u32>,
    /// Bit `i` set: entry `i` is binary.
    binary: Vec<u64>,
    /// Lookups use the index before it holds every strL (`use_part`): the
    /// entries are in the file's order, and that is by row (`by_row`).
    part: bool,
    /// Where each entry was before `finish` sorted them, if lookups had
    /// begun by then: `position` keeps the answers it gave.
    places: Vec<u32>,
    /// The entry found last for each variable (by its number modulo 8):
    /// rows are read in order, so the next one asked for is usually the
    /// one after it, or the same again.
    found: [AtomicUsize; 8],
}

fn too_large() -> Error {
    Error::new("the strL index does not fit in memory here").of(ErrorKind::TooLarge)
}

/// What an exported index records of its file, which an adopting reader
/// must match (plan 0008 M6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shape {
    pub file_len: u64,
    pub release: u32,
    pub big_endian: bool,
    pub nobs: u64,
    pub nvar: u64,
    /// The strL section's first byte and the byte after its last.
    pub start: u64,
    pub end: u64,
}

const MAGIC: &[u8; 8] = b"DTASTRLX";
const VERSION: u32 = 1;
/// Magic, version and reserved word, then the shape, then the count.
const HEAD: usize = 8 + 4 + 4 + 8 + 4 + 4 + 8 + 8 + 8 + 8 + 8;

fn mismatch(what: &str) -> Error {
    Error::new(format!("the strL index does not belong to this file: {what}"))
}

impl StrlIndex {
    /// Add an entry, in file order. Fails only for lack of memory.
    #[inline] // once a strL in a scan: 15% of one in R, where it was a call
    pub fn push(&mut self, key: u64, entry: StrlEntry) -> Result<()> {
        let i = self.keys.len();
        if self.keys.try_reserve(1).is_err()
            || self.offsets.try_reserve(1).is_err()
            || self.lens.try_reserve(1).is_err()
            || (i % 64 == 0 && self.binary.try_reserve(1).is_err())
        {
            return Err(too_large());
        }
        self.keys.push(key);
        self.offsets.push(entry.offset);
        self.lens.push(entry.len);
        if i % 64 == 0 {
            self.binary.push(0);
        }
        if entry.binary {
            self.binary[i / 64] |= 1 << (i % 64);
        }
        Ok(())
    }

    fn is_binary(&self, i: usize) -> bool {
        self.binary[i / 64] >> (i % 64) & 1 == 1
    }

    fn entry(&self, i: usize) -> StrlEntry {
        StrlEntry { offset: self.offsets[i], len: self.lens[i], binary: self.is_binary(i) }
    }

    /// Look strLs up before every one is added. At each lookup until
    /// `finish`, each entry must come after the one before it in the
    /// order of `by_row`.
    pub fn use_part(&mut self) {
        self.part = true;
    }

    /// The key added last, while the entries are in the file's order.
    pub fn last(&self) -> Option<u64> {
        self.keys.last().copied()
    }

    /// The index holds every strL: sort by key, if the file did not list
    /// strLs in that order; then a key listed twice is an error (`at` is
    /// the strL section's start).
    pub fn finish(&mut self, at: u64) -> Result<()> {
        if !self.keys.windows(2).all(|w| w[0] <= w[1]) {
            self.sort()?;
        }
        self.part = false;
        if let Some(w) = self.keys.windows(2).find(|w| w[0] == w[1]) {
            let (v, o) = (w[0] >> O_BITS, w[0] & ((1 << O_BITS) - 1));
            return Err(Error::at(at, format!("two strLs are both variable {v} observation {o}")));
        }
        Ok(())
    }

    /// Sort the four arrays together by key. Stable, so of equal keys the
    /// first in the file stays first (`finish` then rejects them).
    fn sort(&mut self) -> Result<()> {
        let n = self.keys.len();
        let mut order: Vec<u32> = Vec::new();
        order.try_reserve_exact(n).map_err(|_| too_large())?;
        order.extend(0..n as u32);
        order.sort_by_key(|&i| self.keys[i as usize]);
        let mut keys = Vec::new();
        let mut offsets = Vec::new();
        let mut lens = Vec::new();
        let mut binary = Vec::new();
        if keys.try_reserve_exact(n).is_err()
            || offsets.try_reserve_exact(n).is_err()
            || lens.try_reserve_exact(n).is_err()
            || binary.try_reserve_exact(self.binary.len()).is_err()
        {
            return Err(too_large());
        }
        binary.resize(self.binary.len(), 0u64);
        for (j, &i) in order.iter().enumerate() {
            let i = i as usize;
            keys.push(self.keys[i]);
            offsets.push(self.offsets[i]);
            lens.push(self.lens[i]);
            if self.is_binary(i) {
                binary[j / 64] |= 1 << (j % 64);
            }
        }
        (self.keys, self.offsets, self.lens, self.binary) = (keys, offsets, lens, binary);
        if self.part {
            self.places = order;
        }
        Ok(())
    }

    /// The index as bytes, for another reader of the same file to adopt
    /// (layout in docs/typescript.md, all little-endian): a 72-byte
    /// header, then the keys (u64), offsets (u64), lengths (u32) and
    /// binary bits (u64 words).
    pub fn to_bytes(&self, shape: &Shape) -> Result<Vec<u8>> {
        let n = self.keys.len();
        let size = HEAD + n * 20 + self.binary.len() * 8;
        let mut out = Vec::new();
        out.try_reserve_exact(size).map_err(|_| too_large())?;
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&shape.file_len.to_le_bytes());
        out.extend_from_slice(&shape.release.to_le_bytes());
        out.extend_from_slice(&u32::from(shape.big_endian).to_le_bytes());
        out.extend_from_slice(&shape.nobs.to_le_bytes());
        out.extend_from_slice(&shape.nvar.to_le_bytes());
        out.extend_from_slice(&shape.start.to_le_bytes());
        out.extend_from_slice(&shape.end.to_le_bytes());
        out.extend_from_slice(&(n as u64).to_le_bytes());
        self.keys.iter().for_each(|k| out.extend_from_slice(&k.to_le_bytes()));
        self.offsets.iter().for_each(|o| out.extend_from_slice(&o.to_le_bytes()));
        self.lens.iter().for_each(|l| out.extend_from_slice(&l.to_le_bytes()));
        self.binary.iter().for_each(|w| out.extend_from_slice(&w.to_le_bytes()));
        Ok(out)
    }

    /// An index exported by `to_bytes`, checked against `shape` and for
    /// consistency: the header matches, the version is known, the arrays
    /// have the stated lengths, keys strictly increase, and each payload
    /// lies inside the strL section, apart from every other. Any failure is a `Corrupt` error.
    pub fn from_bytes(bytes: &[u8], shape: &Shape) -> Result<StrlIndex> {
        let word = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or_default());
        let half = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default());
        if bytes.len() < HEAD || &bytes[..8] != MAGIC {
            return Err(mismatch("it is not a strL index"));
        }
        if half(8) != VERSION {
            return Err(mismatch(&format!("version {} is not known", half(8))));
        }
        let theirs = Shape {
            file_len: word(16),
            release: half(24),
            big_endian: half(28) != 0,
            nobs: word(32),
            nvar: word(40),
            start: word(48),
            end: word(56),
        };
        if theirs != *shape {
            return Err(mismatch("it was made from a file of another size or layout"));
        }
        let n = usize::try_from(word(64)).map_err(|_| mismatch("bad count"))?;
        let words = n.div_ceil(64);
        if n.checked_mul(20).and_then(|x| x.checked_add(HEAD + words * 8)) != Some(bytes.len()) {
            return Err(mismatch("its length does not match its count"));
        }
        let mut index = StrlIndex::default();
        if index.keys.try_reserve_exact(n).is_err()
            || index.offsets.try_reserve_exact(n).is_err()
            || index.lens.try_reserve_exact(n).is_err()
            || index.binary.try_reserve_exact(words).is_err()
        {
            return Err(too_large());
        }
        let (keys, offsets, lens) = (HEAD, HEAD + n * 8, HEAD + n * 16);
        let bits = HEAD + n * 20;
        for i in 0..n {
            let (k, o, l) = (word(keys + i * 8), word(offsets + i * 8), half(lens + i * 4));
            if i > 0 && k <= index.keys[i - 1] {
                return Err(mismatch("its keys are out of order"));
            }
            if o < shape.start || o.checked_add(l as u64).is_none_or(|e| e > shape.end) {
                return Err(mismatch("an entry lies outside the strL section"));
            }
            index.keys.push(k);
            index.offsets.push(o);
            index.lens.push(l);
        }
        // Records never share bytes: two entries that did would let one
        // key be read with another's checked header. Each payload comes
        // after its record's header (GSO, v, o, type, length).
        let head = if shape.release == 117 { 16 } else { 20 };
        let mut order: Vec<usize> = Vec::new();
        order.try_reserve_exact(n).map_err(|_| too_large())?;
        order.extend(0..n);
        order.sort_unstable_by_key(|&i| index.offsets[i]);
        let (offsets, lens) = (&index.offsets, &index.lens);
        let first = order.first().map_or(u64::MAX, |&i| offsets[i]);
        if first < shape.start + head || order.windows(2).any(|w| offsets[w[0]] + lens[w[0]] as u64 + head > offsets[w[1]]) {
            return Err(mismatch("two of its entries overlap"));
        }
        index.binary.extend((0..words).map(|w| word(bits + w * 8)));
        Ok(index)
    }

    /// Which entry `key` is, if it is there.
    fn find(&self, key: u64) -> Option<usize> {
        let found = &self.found[(key >> O_BITS) as usize % 8];
        let last = found.load(Ordering::Relaxed);
        let is = |i: usize| self.keys.get(i) == Some(&key);
        let i = if is(last) {
            return Some(last);
        } else if is(last + 1) {
            last + 1
        } else if !self.part {
            self.keys.binary_search(&key).ok()?
        } else {
            // In the file's order, a variable's strLs have those of the
            // others between them.
            match (last + 2..last + 8).find(|&i| is(i)) {
                Some(i) => i,
                None => self.keys.binary_search_by_key(&by_row(key), |&k| by_row(k)).ok()?,
            }
        };
        found.store(i, Ordering::Relaxed);
        Some(i)
    }

    /// The entry for `key`, if the index has one.
    pub fn get(&self, key: u64) -> Option<StrlEntry> {
        self.find(key).map(|i| self.entry(i))
    }

    /// The (variable, observation) of the strL with the smallest key.
    pub fn first(&self) -> Option<(u64, u64)> {
        self.keys.first().map(|&k| (k >> O_BITS, k & ((1 << O_BITS) - 1)))
    }

    /// How many strLs the index holds.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Where `key` is among the entries, if it is there. The answer stays
    /// the same as the index grows and when it is finished.
    pub fn position(&self, key: u64) -> Option<usize> {
        let i = self.find(key)?;
        Some(self.places.get(i).map_or(i, |&p| p as usize))
    }
}

#[cfg(test)]
mod tests {
    fn shape() -> Shape {
        Shape { file_len: 1000, release: 118, big_endian: false, nobs: 9, nvar: 2, start: 100, end: 900 }
    }

    #[test]
    fn round_trips_and_rejects_what_does_not_match() {
        let mut index = StrlIndex::default();
        for k in [3u64, 1, 2] {
            index.push(k, StrlEntry { offset: 100 + k * 30, len: k as u32, binary: k == 2 }).unwrap();
        }
        index.finish(0).unwrap();
        let bytes = index.to_bytes(&shape()).unwrap();
        let back = StrlIndex::from_bytes(&bytes, &shape()).unwrap();
        for k in 1..=3 {
            assert_eq!(back.get(k), index.get(k));
        }
        let other = Shape { file_len: 1001, ..shape() };
        assert!(StrlIndex::from_bytes(&bytes, &other).is_err());
        assert!(StrlIndex::from_bytes(&bytes[..bytes.len() - 1], &shape()).is_err());
        let mut version = bytes.clone();
        version[8] = 2;
        assert!(StrlIndex::from_bytes(&version, &shape()).is_err());
        let mut reordered = bytes.clone();
        reordered[HEAD..HEAD + 8].copy_from_slice(&9u64.to_le_bytes());
        assert!(StrlIndex::from_bytes(&reordered, &shape()).is_err());
        let mut outside = bytes.clone();
        outside[HEAD + 24..HEAD + 32].copy_from_slice(&900u64.to_le_bytes());
        assert!(StrlIndex::from_bytes(&outside, &shape()).is_err());
        // Two keys may not share bytes, payload or 20-byte header.
        let mut shared = bytes.clone();
        shared[HEAD + 32..HEAD + 40].copy_from_slice(&130u64.to_le_bytes());
        assert!(StrlIndex::from_bytes(&shared, &shape()).is_err());
        let mut overlapping = bytes.clone();
        overlapping[HEAD + 48..HEAD + 52].copy_from_slice(&11u32.to_le_bytes());
        assert!(StrlIndex::from_bytes(&overlapping, &shape()).is_err());
        let mut touching = bytes.clone();
        touching[HEAD + 48..HEAD + 52].copy_from_slice(&10u32.to_le_bytes());
        assert!(StrlIndex::from_bytes(&touching, &shape()).is_ok());
        let mut headless = bytes.clone();
        headless[HEAD + 24..HEAD + 32].copy_from_slice(&110u64.to_le_bytes());
        assert!(StrlIndex::from_bytes(&headless, &shape()).is_err());
    }

    use super::*;

    fn e(offset: u64) -> StrlEntry {
        StrlEntry { offset, len: offset as u32, binary: offset % 3 == 0 }
    }

    #[test]
    fn finds_in_and_out_of_order() {
        for keys in [vec![1u64, 2, 5, 9, 70], vec![70, 2, 9, 1, 5]] {
            let mut index = StrlIndex::default();
            for &k in &keys {
                index.push(k, e(k * 10)).unwrap();
            }
            index.finish(0).unwrap();
            for &k in &keys {
                assert_eq!(index.get(k), Some(e(k * 10)));
            }
            assert_eq!(index.get(3), None);
            assert_eq!(index.get(1), Some(e(10)));
        }
    }

    #[test]
    fn binary_flags_survive_sorting_past_64_entries() {
        let mut index = StrlIndex::default();
        for k in (0..200u64).rev() {
            index.push(k, e(k)).unwrap();
        }
        index.finish(0).unwrap();
        for k in 0..200 {
            assert_eq!(index.get(k), Some(e(k)), "key {k}");
        }
    }

    #[test]
    fn a_key_twice_is_an_error() {
        let mut index = StrlIndex::default();
        for k in [4u64, 1, 4] {
            index.push(k, e(k)).unwrap();
        }
        assert!(index.finish(0).unwrap_err().message.contains("two strLs"));
    }

    #[test]
    fn a_part_finds_its_entries_and_keeps_their_places() {
        // Variables 1 to 12 of each observation, as writers store them.
        let keys: Vec<u64> = (1..=40).flat_map(|o| (1..=12).map(move |v| key(v, o).unwrap())).collect();
        let mut index = StrlIndex::default();
        for (i, &k) in keys.iter().enumerate() {
            index.push(k, e(i as u64)).unwrap();
            if i % 100 != 99 && i + 1 < keys.len() {
                continue;
            }
            index.use_part();
            for v in 1..=12 {
                for (j, &k) in keys.iter().enumerate().filter(|(_, &k)| k >> O_BITS == v) {
                    let there = j <= i;
                    assert_eq!(index.get(k), there.then(|| e(j as u64)));
                    assert_eq!(index.position(k), there.then_some(j));
                }
            }
        }
        index.finish(0).unwrap();
        assert!(index.keys.is_sorted());
        for (j, &k) in keys.iter().enumerate().rev() {
            assert_eq!((index.get(k), index.position(k)), (Some(e(j as u64)), Some(j)));
        }
    }

    #[test]
    fn keys_pack_and_bound() {
        assert_eq!(key(1, 2), Some((1 << 40) | 2));
        assert_eq!(key(1 << 24, 0), None);
        assert_eq!(key(0, 1 << 40), None);
    }
}
