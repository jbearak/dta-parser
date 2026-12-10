//! String columns as the wasm module hands them to JavaScript (plan 0008
//! S1, S2): either dictionary codes plus the values first seen in this
//! call, or plain text with UTF-16 ends, so JavaScript makes each string
//! with one `decode` per call and a `substring` per value.


/// Rows a column must have shown before the half-distinct rule applies
/// (ADR 0011).
const MIN_ROWS: u64 = 65_536;
use std::collections::HashMap;

/// A strL id with no code yet (`Dict::by_id`).
const NO_CODE: u32 = u32::MAX;
/// Most bytes of distinct values a dictionary holds.
const MAX_VALUE_BYTES: usize = 16 << 20;
/// Longest probe sequence before the values count as colliding more than
/// chance allows (wasm has no random hash keys, so a crafted file could
/// aim for collisions; it then only loses the dictionary).
const MAX_PROBE: usize = 128;

/// UTF-16 code units of valid UTF-8: one per byte that starts a
/// character, and one more for each four-byte character.
pub fn utf16_len(bytes: &[u8]) -> usize {
    bytes.iter().map(|&b| if b & 0xC0 == 0x80 { 0 } else if b >= 0xF0 { 2 } else { 1 }).sum()
}

/// `a == b`, without a call to memcmp for the short values most string
/// columns hold (wasm's memcmp is a plain loop behind a call).
#[inline]
fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    if a.len() <= 16 {
        let word = |s: &[u8], from: usize| {
            let mut w = [0u8; 8];
            let end = s.len().min(from + 8);
            if from < end {
                w[..end - from].copy_from_slice(&s[from..end]);
            }
            u64::from_le_bytes(w)
        };
        return word(a, 0) == word(b, 0) && word(a, 8) == word(b, 8);
    }
    a == b
}

fn hash(bytes: &[u8]) -> u64 {
    const K: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut h = bytes.len() as u64;
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        h = (h.rotate_left(26) ^ u64::from_le_bytes(c.try_into().unwrap_or_default())).wrapping_mul(K);
    }
    let rest = chunks.remainder();
    if !rest.is_empty() {
        let mut w = [0u8; 8];
        w[..rest.len()].copy_from_slice(rest);
        h = (h.rotate_left(26) ^ u64::from_le_bytes(w)).wrapping_mul(K);
    }
    h ^ (h >> 32)
}


/// One column's dictionary over one read: distinct values in order of
/// first appearance.
#[derive(Default)]
pub struct Dict {
    /// Open addressing: 0 is empty, else the value's code plus 1.
    slots: Vec<u32>,
    hashes: Vec<u64>,
    /// The values' bytes, end to end, and each one's end.
    bytes: Vec<u8>,
    ends: Vec<usize>,
    /// Values handed to JavaScript so far.
    sent: usize,
    rows: u64,
    pub gave_up: bool,
    /// For a strL column read with ids (`Reader::identify_strls`): the
    /// code of each strL id met, so a row repeating a strL, which comes
    /// with no bytes, is coded without hashing its text.
    /// Indexed by id (ids are dense, one per strL in the file, so this
    /// takes four bytes a strL at most); `NO_CODE` where none is yet.
    by_id: Vec<u32>,
    /// `by_id` as a map instead, once an id is too far past the rows
    /// seen for a vector up to it to stay in proportion to them.
    by_id_map: Option<HashMap<u64, u32>>,
    /// A strL column whose values outgrew the dictionary, or that holds a
    /// binary strL: it codes each strL by id alone, no longer by text
    /// (`code_ids`).
    by_id_only: bool,
    /// Values handed to JavaScript so far by `code_ids`.
    total: u32,
}

/// A call's new binary values (see `Strings::Coded`).
#[derive(Default)]
pub struct Binary {
    pub new_binary: Vec<u8>,
    /// Where each binary value is in the call's column bytes: start and
    /// end, so JavaScript copies it from there.
    pub binary_ranges: Vec<u32>,
}

/// What a call hands JavaScript for one string column.
pub enum Strings {
    /// Codes for every row of the call, and the values first seen in it
    /// (the text values' UTF-8 bytes, and cumulative UTF-16 ends, one per
    /// value). Not `distinct` once a strL column codes by strL alone
    /// (`Dict::code_ids`): then two codes may share a text. A strL column
    /// may have binary values among the new ones: `new_binary` then
    /// marks them (1 a value; empty when none is), and they are not in
    /// `new_bytes` but at `binary_ranges` in the column's own bytes; they
    /// add nothing to the UTF-16 ends.
    Coded { codes: Vec<u32>, new_bytes: Vec<u8>, new_utf16: Vec<u32>, distinct: bool, binary: Binary },
    /// Every row: text bytes with cumulative UTF-16 ends. With binary
    /// rows, `text` is a copy of the text rows alone; JavaScript takes
    /// the binary rows from the column's own bytes, by its byte ends, so
    /// a large binary strL is not copied.
    /// `utf16` is None when the call's text is all ASCII: its byte ends
    /// are its UTF-16 ends.
    Plain { text: Option<Vec<u8>>, utf16: Option<Vec<u32>> },
}

impl Dict {
    fn find_or_add(&mut self, value: &[u8]) -> Option<u32> {
        if self.slots.len() < 2 * (self.ends.len() + 1) && !self.grow() {
            return None;
        }
        let h = hash(value);
        let mask = self.slots.len() - 1;
        let mut i = (h >> 32) as usize & mask;
        for _ in 0..MAX_PROBE {
            match self.slots[i] {
                0 => {
                    let code = self.ends.len();
                    if self.bytes.len() + value.len() > MAX_VALUE_BYTES
                        || code >= i32::MAX as usize
                        || self.bytes.try_reserve(value.len()).is_err()
                        || self.ends.try_reserve(1).is_err()
                        || self.hashes.try_reserve(1).is_err()
                    {
                        return None;
                    }
                    self.bytes.extend_from_slice(value);
                    self.ends.push(self.bytes.len());
                    self.hashes.push(h);
                    self.slots[i] = code as u32 + 1;
                    return Some(code as u32);
                }
                s => {
                    let code = (s - 1) as usize;
                    if self.hashes[code] == h && same(self.value(code), value) {
                        return Some(code as u32);
                    }
                }
            }
            i = (i + 1) & mask;
        }
        None
    }

    fn value(&self, code: usize) -> &[u8] {
        let start = if code == 0 { 0 } else { self.ends[code - 1] };
        &self.bytes[start..self.ends[code]]
    }

    /// Double the table (or make its first); false if memory is short.
    fn grow(&mut self) -> bool {
        let size = (self.slots.len() * 2).max(1024);
        let mut slots = Vec::new();
        if slots.try_reserve_exact(size).is_err() {
            return false;
        }
        slots.resize(size, 0u32);
        let mask = size - 1;
        for (code, &h) in self.hashes.iter().enumerate() {
            let mut i = (h >> 32) as usize & mask;
            while slots[i] != 0 {
                i = (i + 1) & mask;
            }
            slots[i] = code as u32 + 1;
        }
        self.slots = slots;
        true
    }

    /// Code the rows of a call (`bytes` split at `ends`; `binary` true
    /// for binary strLs), or None if the column gives the dictionary up
    /// during it, after which it stays plain for the read.
    pub fn code(&mut self, bytes: &[u8], ends: &[usize], binary: &[bool]) -> Option<(Vec<u32>, Vec<u8>, Vec<u32>)> {
        if self.gave_up {
            return None;
        }
        let mut codes = Vec::new();
        if codes.try_reserve_exact(ends.len()).is_err() {
            self.gave_up = true;
            return None;
        }
        let mut start = 0;
        for (i, &end) in ends.iter().enumerate() {
            self.rows += 1;
            let code = if binary.get(i).copied().unwrap_or(false) { None } else { self.find_or_add(&bytes[start..end]) };
            let Some(code) = code else {
                self.gave_up = true;
                return None;
            };
            if self.rows >= MIN_ROWS && self.ends.len() as u64 * 2 > self.rows {
                self.gave_up = true;
                return None;
            }
            codes.push(code);
            start = end;
        }
        let from = if self.sent == 0 { 0 } else { self.ends[self.sent - 1] };
        let new_bytes = self.bytes[from..].to_vec();
        let mut new_utf16 = Vec::with_capacity(self.ends.len() - self.sent);
        let mut units = 0u32;
        for code in self.sent..self.ends.len() {
            units += utf16_len(self.value(code)) as u32;
            new_utf16.push(units);
        }
        self.sent = self.ends.len();
        Some((codes, new_bytes, new_utf16))
    }

    /// The code of strL `id` in this read, if met (`Some(None)` if not);
    /// None when memory is short.
    fn id_code(&mut self, id: u64) -> Option<Option<u32>> {
        if let Some(map) = &self.by_id_map {
            return Some(map.get(&id).copied());
        }
        // Ids are dense, so a vector serves while it stays within a few
        // words of each row seen; past that, a map.
        let slot = usize::try_from(id).ok()?;
        if slot >= self.by_id.len() {
            let most = (self.rows as usize).saturating_mul(8).saturating_add(4096);
            if slot >= most {
                let mut map = HashMap::new();
                map.try_reserve(self.by_id.iter().filter(|&&c| c != NO_CODE).count() + 1).ok()?;
                map.extend(self.by_id.iter().enumerate().filter(|(_, &c)| c != NO_CODE).map(|(i, &c)| (i as u64, c)));
                self.by_id = Vec::new();
                self.by_id_map = Some(map);
                return Some(None);
            }
            self.by_id.try_reserve(slot + 1 - self.by_id.len()).ok()?;
            self.by_id.resize(slot + 1, NO_CODE);
        }
        Some(match self.by_id[slot] {
            NO_CODE => None,
            code => Some(code),
        })
    }

    /// Record `code` for strL `id`; None when memory is short.
    fn set_id_code(&mut self, id: u64, code: u32) -> Option<()> {
        match &mut self.by_id_map {
            Some(map) => {
                map.try_reserve(1).ok()?;
                map.insert(id, code);
            }
            // `id_code` made room for it.
            None => self.by_id[usize::try_from(id).ok()?] = code,
        }
        Some(())
    }

    /// `code_ids` for a strL column read with ids, else `code` (whose
    /// values are always distinct).
    pub fn code_or_ids(&mut self, bytes: &[u8], ends: &[usize], binary: &[bool], ids: &[u64]) -> Option<Strings> {
        if ids.is_empty() {
            self.code(bytes, ends, binary).map(|(codes, new_bytes, new_utf16)| Strings::Coded {
                codes,
                new_bytes,
                new_utf16,
                distinct: true,
                binary: Binary::default(),
            })
        } else {
            self.code_ids(bytes, ends, binary, ids)
        }
    }

    /// `code` for a strL column read with ids (`Reader::identify_strls`),
    /// whose rows repeating a strL may come without bytes, so it must
    /// stay coded: a strL met before takes its code by id; a new one is
    /// looked up by text while the dictionary holds, and once it would
    /// give up (too many distinct values, too much text, colliding hashes
    /// or a binary strL) takes a new code of its own, and the call's
    /// codes are no longer `distinct`. None only when memory is short.
    pub fn code_ids(&mut self, bytes: &[u8], ends: &[usize], binary: &[bool], ids: &[u64]) -> Option<Strings> {
        let mut codes = Vec::new();
        codes.try_reserve_exact(ends.len()).ok()?;
        let (mut new_bytes, mut new_utf16, mut units) = (Vec::new(), Vec::new(), 0u32);
        let mut bin = Binary::default();
        let mut start = 0;
        for (i, &end) in ends.iter().enumerate() {
            self.rows += 1;
            let is_binary = binary.get(i).copied().unwrap_or(false);
            let id = ids.get(i).copied().unwrap_or(0) & !dta::SKIPPED;
            let code = self.id_code(id)?;
            let code = match code {
                Some(code) => code,
                None => {
                    let value = &bytes[start..end];
                    if is_binary {
                        self.by_id_only = true;
                    }
                    let found = if self.by_id_only { None } else { self.find_or_add(value) };
                    let code = match found {
                        Some(code) if code < self.total => code,
                        _ => {
                            if found.is_none() {
                                self.by_id_only = true;
                            }
                            let code = self.total;
                            if code == NO_CODE {
                                return None;
                            }
                            self.total += 1;
                            new_utf16.try_reserve(1).ok()?;
                            if is_binary || !bin.new_binary.is_empty() {
                                // Flags for the values before the first binary one.
                                bin.new_binary.try_reserve(new_utf16.len() + 1).ok()?;
                                bin.new_binary.resize(new_utf16.len(), 0);
                                bin.new_binary.push(is_binary as u8);
                            }
                            if is_binary {
                                bin.binary_ranges.try_reserve(2).ok()?;
                                bin.binary_ranges.push(u32::try_from(start).ok()?);
                                bin.binary_ranges.push(u32::try_from(end).ok()?);
                            } else {
                                new_bytes.try_reserve(value.len()).ok()?;
                                new_bytes.extend_from_slice(value);
                                units = units.checked_add(u32::try_from(utf16_len(value)).ok()?)?;
                            }
                            new_utf16.push(units);
                            code
                        }
                    };
                    self.set_id_code(id, code)?;
                    code
                }
            };
            if !self.by_id_only && self.rows >= MIN_ROWS && self.ends.len() as u64 * 2 > self.rows {
                self.by_id_only = true;
            }
            codes.push(code);
            start = end;
        }
        Some(Strings::Coded { codes, new_bytes, new_utf16, distinct: !self.by_id_only, binary: bin })
    }
}

/// The plain form of a call's string column, or None if module memory
/// is too short for it (the text rows' copy, when binary rows are left
/// out, can be as large as a strL).
pub fn plain(bytes: &[u8], ends: &[usize], binary: &[bool]) -> Option<Strings> {
    let any_binary = binary.iter().any(|&b| b);
    if !any_binary && bytes.is_ascii() {
        return Some(Strings::Plain { text: None, utf16: None });
    }
    let mut utf16 = Vec::new();
    utf16.try_reserve_exact(ends.len()).ok()?;
    let mut text = None;
    if any_binary {
        let (mut start, mut size) = (0, 0);
        for (i, &end) in ends.iter().enumerate() {
            if !binary[i] {
                size += end - start;
            }
            start = end;
        }
        let mut copy = Vec::new();
        copy.try_reserve_exact(size).ok()?;
        text = Some(copy);
    }
    let (mut start, mut units) = (0, 0u32);
    for (i, &end) in ends.iter().enumerate() {
        let value = &bytes[start..end];
        if !(any_binary && binary[i]) {
            units += if value.is_ascii() { value.len() as u32 } else { utf16_len(value) as u32 };
            if let Some(text) = text.as_mut() {
                text.extend_from_slice(value);
            }
        }
        utf16.push(units);
        start = end;
    }
    Some(Strings::Plain { text, utf16: Some(utf16) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_lengths() {
        assert_eq!(utf16_len("aé€😀".as_bytes()), "aé€😀".encode_utf16().count());
    }

    #[test]
    fn codes_and_new_values() {
        let mut d = Dict::default();
        let (codes, new, utf16) = d.code(b"abba", &[1, 2, 3, 4], &[]).unwrap();
        assert_eq!((codes, new, utf16), (vec![0, 1, 1, 0], b"ab".to_vec(), vec![1, 2]));
        let (codes, new, utf16) = d.code("bcé".as_bytes(), &[1, 2, 4], &[]).unwrap();
        assert_eq!((codes, new, utf16), (vec![1, 2, 3], "cé".as_bytes().to_vec(), vec![1, 2]));
        assert!(d.code(b"x", &[1], &[true]).is_none());
        assert!(d.gave_up);
    }

    #[test]
    fn many_distinct_values_give_up() {
        let mut d = Dict::default();
        let values: Vec<String> = (0..70_000).map(|i| i.to_string()).collect();
        let bytes = values.concat();
        let ends: Vec<usize> = values.iter().scan(0, |e, v| { *e += v.len(); Some(*e) }).collect();
        assert!(d.code(bytes.as_bytes(), &ends, &[]).is_none());
    }
}
