use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::cursor::{uint, until_nul, ByteOrder, Cursor};
use crate::encoding::Encoding;
use crate::error::{Error, ErrorKind, Result};
use crate::header::{self, text, Layout, Metadata, Sections};
use crate::legacy;
use crate::missing::{self, double_code, float_code, int_code};
use crate::source::{ensure_room, read_vec, SharedSource, Source};
use crate::strl_index::{self, Shape, StrlEntry, StrlIndex};
use crate::threads::panic_message;
use crate::types::StorageType;

/// Options for opening a file. The defaults suit every caller; the
/// hidden fields are for tests.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// How to decode names and string values in files older than
    /// release 118. `Auto` decodes them, in any release, as labels are.
    pub encoding: Encoding,
    /// How to decode the data label, variable labels and value labels:
    /// `Auto` by default, in any release (ADR 0048). Another encoding
    /// applies only before release 118, as `encoding` does.
    pub label_encoding: Encoding,
    /// Worker threads for reads: 0 for the default (see
    /// [`crate::threads`]), 1 to read on the calling thread alone.
    pub threads: usize,
    /// Rows are read and decoded this many bytes at a time.
    #[doc(hidden)]
    pub chunk_bytes: usize,
    /// Reads of fewer bytes than this (selected columns' widths times
    /// rows) stay on one thread.
    #[doc(hidden)]
    pub parallel_bytes: usize,
    /// Test only: the worker reading this chunk panics.
    #[doc(hidden)]
    pub panic_on_chunk: Option<usize>,
    /// Test only: the worker reading chunk `.0` waits `.1` ms first.
    #[doc(hidden)]
    pub delay_chunk: Option<(usize, u64)>,
    /// Longest text, in UTF-16 units, the caller can hold as one string
    /// (the wasm module sets JavaScript's): a longer text strL is a
    /// `TooLarge` error found before its payload is reserved, and a read
    /// with a budget ends before one column's text could pass it.
    #[doc(hidden)]
    pub max_text_units: Option<usize>,
}

impl Default for Options {
    /// With `DTA_TEST_SMALL_CHUNKS=1` in the environment, chunks are
    /// tiny and every read may go parallel, so the bindings' tests
    /// exercise the parallel path on small files.
    fn default() -> Self {
        let small = crate::threads::small_for_tests();
        Options {
            encoding: Encoding::default(),
            label_encoding: Encoding::Auto,
            threads: 0,
            chunk_bytes: if small { 4096 } else { 2 << 20 },
            parallel_bytes: if small { 0 } else { 16 << 20 },
            panic_on_chunk: None,
            delay_chunk: None,
            max_text_units: None,
        }
    }
}

/// The values of one variable over a range of rows.
#[derive(Debug, Clone, PartialEq)]
pub enum Column {
    /// A numeric variable. `values[i]` is NaN where `missing[i]` is not 0
    /// (see [`crate::missing`] for the codes).
    Numbers { values: Vec<f64>, missing: Vec<u8> },
    /// A string variable, as UTF-8: row `i` is `bytes[ends[i-1]..ends[i]]`.
    /// `binary` is empty unless the variable is a strL, where it marks the
    /// rows whose strL is binary rather than text (their bytes are raw).
    /// `ids` is empty unless the reader identifies strLs
    /// ([`Reader::identify_strls`]): then it holds each row's strL id, 0
    /// for the empty strL. A row whose id has [`SKIPPED`] set repeats a
    /// text strL given earlier in the read, and comes with no bytes.
    Strings { bytes: Vec<u8>, ends: Vec<usize>, binary: Vec<bool>, ids: Vec<u64> },
}

impl Column {
    pub fn len(&self) -> usize {
        match self {
            Column::Numbers { values, .. } => values.len(),
            Column::Strings { ends, .. } => ends.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&mut self) {
        match self {
            Column::Numbers { values, missing } => {
                values.clear();
                missing.clear();
            }
            Column::Strings { bytes, ends, binary, ids } => {
                bytes.clear();
                ends.clear();
                binary.clear();
                ids.clear();
            }
        }
    }

    /// Add `other`'s rows to the end of this column.
    pub fn append(&mut self, other: &Column) {
        match (self, other) {
            (Column::Numbers { values, missing }, Column::Numbers { values: v, missing: m }) => {
                values.extend_from_slice(v);
                missing.extend_from_slice(m);
            }
            (Column::Strings { bytes, ends, binary, ids }, Column::Strings { bytes: b, ends: e, binary: bin, ids: i }) => {
                let base = bytes.len();
                bytes.extend_from_slice(b);
                ends.extend(e.iter().map(|&x| x + base));
                binary.extend_from_slice(bin);
                ids.extend_from_slice(i);
            }
            _ => {}
        }
    }

    /// The bytes of string row `i`.
    pub fn bytes(&self, i: usize) -> &[u8] {
        match self {
            Column::Strings { bytes, ends, .. } => {
                let start = if i == 0 { 0 } else { ends[i - 1] };
                &bytes[start..ends[i]]
            }
            Column::Numbers { .. } => &[],
        }
    }
}

/// One entry of a value label set.
#[derive(Debug, Clone, PartialEq)]
pub struct ValueLabel {
    /// The labelled value; NaN when `missing` is not 0.
    pub value: f64,
    /// The missing code labelled, or 0 for a number.
    pub missing: u8,
    pub text: String,
}

/// A named table of value labels.
#[derive(Debug, Clone, PartialEq)]
pub struct ValueLabelSet {
    pub name: String,
    pub labels: Vec<ValueLabel>,
}

/// A characteristic: a named text attached to the dataset (`variable` is
/// `_dta`) or to a variable.
#[derive(Debug, Clone, PartialEq)]
pub struct Characteristic {
    pub variable: String,
    pub name: String,
    pub value: String,
}

/// Hashes strL ids, which are small and dense (`Reader::strl_id`), with
/// a multiply-and-shift mix: much cheaper than the default hasher, which
/// a read touches once per row, and safe because ids are not of a file's
/// choosing.
#[derive(Default)]
struct IdHasher(u64);

impl Hasher for IdHasher {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.write_u64(b as u64));
    }

    fn write_u64(&mut self, n: u64) {
        let mut h = self.0.rotate_left(5) ^ n;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        self.0 = h ^ (h >> 33);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// The text strLs a column of an identifying read has given, by id: a
/// bit per strL in the file when that takes no more than the read's
/// strL cells (8 bytes a row), else a set.
enum Seen {
    Bits(Vec<u64>),
    Ids(HashSet<u64, BuildHasherDefault<IdHasher>>),
}

impl Seen {
    /// For an index of `strls` strLs and a read of `rows` rows. The bits
    /// are reserved fallibly (wasm traps when out of memory); without
    /// room, a set, which grows only as strLs are met.
    fn new(strls: usize, rows: u64) -> Seen {
        let words = strls / 64 + 1;
        let mut bits = Vec::new();
        if strls as u64 <= rows.saturating_mul(64) && bits.try_reserve_exact(words).is_ok() {
            bits.extend(std::iter::repeat_n(0, words));
            Seen::Bits(bits)
        } else {
            Seen::Ids(HashSet::default())
        }
    }

    fn contains(&self, id: u64) -> bool {
        match self {
            Seen::Bits(bits) => bits.get((id / 64) as usize).is_some_and(|w| w >> (id % 64) & 1 == 1),
            Seen::Ids(set) => set.contains(&id),
        }
    }

    /// Add `id`, given by a call for `rows` rows. The index may have
    /// grown past the bits since `new`; they grow within the same limit.
    fn insert(&mut self, id: u64, rows: u64) {
        let word = (id / 64) as usize;
        if let Seen::Bits(bits) = self {
            if word >= bits.len() {
                if word as u64 <= rows && bits.try_reserve(word + 1 - bits.len()).is_ok() {
                    bits.resize(word + 1, 0);
                } else {
                    let ids = bits.iter().enumerate().flat_map(|(i, w)| (0..64).filter(move |b| w >> b & 1 == 1).map(move |b| i as u64 * 64 + b));
                    *self = Seen::Ids(ids.collect());
                }
            }
        }
        match self {
            Seen::Bits(bits) => {
                if let Some(w) = bits.get_mut(word) {
                    *w |= 1 << (id % 64);
                }
            }
            Seen::Ids(set) => {
                set.insert(id);
            }
        }
    }
}



/// Set in a row's strL id when the row repeats a strL given earlier in
/// the read and so comes without its bytes ([`Reader::identify_strls`]).
pub const SKIPPED: u64 = 1 << 63;

/// strLs shorter than this are given in every row that has them: a
/// repeat then costs at most eight times its cell, no more than keeping
/// track of it would.
const SKIP_MIN: u32 = 64;

/// The bits of 2^333.
const OLD_DOUBLE_MISSING: u64 = (1023 + 333) << 52;

/// The strL section is scanned through a window this large, and the scan
/// starts with one of `FIRST_WINDOW`: the first rows may need no more.
const WINDOW: u64 = 1 << 20;
const FIRST_WINDOW: u64 = 64 << 10;

/// How far the strL section has been scanned, while its index is not
/// whole (`Reader::scan_strls`).
struct Scan {
    /// Where the next record starts.
    pos: u64,
    /// The bytes read last, and where they start.
    window: Vec<u8>,
    window_at: u64,
    /// How many to read next.
    want: u64,
    /// The last payload was longer than `WINDOW`.
    small: bool,
    /// Every record so far comes after the one before it, by observation
    /// and then variable (`strl_index::by_row`).
    ordered: bool,
}

/// strL payloads up to this size are read in batches of neighbours
/// (`Reader::batched`): records at most `BATCH_GAP` bytes apart share a
/// read of at most `BATCH_SPAN` bytes, so a scattered page reads little
/// it does not use.
const BATCH_MAX: usize = 64 << 10;
const BATCH_GAP: u64 = 4 << 10;
const BATCH_SPAN: u64 = 1 << 20;

/// The small strL payloads one call needs, by offset, and the run of the
/// file last read for them; and the bytes read for them so far, and the
/// bytes of those used.
struct Batch {
    plan: Vec<(StrlEntry, u64)>,
    at: u64,
    buf: Vec<u8>,
    read: u64,
    used: u64,
}

/// Parts of strLs a preview needs share a read when they are less than
/// this apart (`Reader::read_shown`). It is the largest power of two with
/// which a strL never costs more than two reads of its own, whether the
/// file is cached (a read is about 1 us, 16 KiB about 1 us) or at 1 ms a
/// read and 10 MB/s; the longer a read takes to start, the more it saves.
const PREVIEW_GAP: u64 = 16 << 10;

/// What a preview shows of the strLs of some rows, read together.
#[derive(Default)]
struct Shown {
    /// Each strL and its key, by offset, and where its bytes start in
    /// `buf`: the first of them, at most the preview's cap, then its last
    /// one. Through an adopted index, its record's header is before them.
    strls: Vec<(StrlEntry, u64, usize)>,
    buf: Vec<u8>,
    /// The entry after the last one found: rows are read in order, so it
    /// is usually the next one asked for.
    next: usize,
}

impl Shown {
    /// Where the bytes of the strL at `offset` start in `buf`.
    fn find(&mut self, offset: u64) -> Option<usize> {
        let i = match self.strls.get(self.next) {
            Some((e, ..)) if e.offset == offset => self.next,
            _ => self.strls.binary_search_by_key(&offset, |(e, ..)| e.offset).ok()?,
        };
        self.next = i + 1;
        Some(self.strls[i].2)
    }
}

/// An open `.dta` file. Opening reads only the header and descriptors;
/// data, value labels, strLs and characteristics are read when asked for.
pub struct Reader<S: Source> {
    source: S,
    meta: Metadata,
    layout: Layout,
    sections: Sections,
    /// Where each variable starts within a row.
    offsets: Vec<usize>,
    row_len: usize,
    /// The strLs indexed so far: all of them once `scan` is None.
    strls: Option<StrlIndex>,
    scan: Option<Scan>,
    /// Whether a 119 file's strL split was chosen (`choose_strl_split`).
    strl_split_known: bool,
    /// The index came from `adopt_strl_index`: check each record's
    /// header as its payload is read.
    adopted: bool,
    /// With `Some(cap)`, reads keep at most `cap` stored bytes of each
    /// string and record each one's full stored length (plan 0008 M5).
    preview: Option<usize>,
    /// Per column read, the stored lengths of the last preview read.
    stored: Vec<Vec<u32>>,
    /// With `Some`, strLs are identified (see [`Reader::identify_strls`]):
    /// per column read, the ids of the text strLs given so far (None
    /// until it gives one).
    strl_ids: Option<Vec<Option<Seen>>>,
    /// Rows the current read asks for, to size a `Seen`.
    read_rows: u64,
    /// A binary strL is an error, found before its payload is read (see
    /// [`Reader::refuse_binary_strls`]).
    no_binary: bool,
    options: Options,
}


impl<S: Source> Reader<S> {
    pub fn open(mut source: S, options: Options) -> Result<Self> {
        let mut first = [0u8; 1];
        source.read_at(0, &mut first)?;
        let parsed = match first[0] {
            b'<' => header::parse_tagged(&mut source, options.encoding, options.label_encoding)?,
            _ => legacy::parse_binary(&mut source, options.encoding, options.label_encoding)?,
        };
        let mut offsets = Vec::with_capacity(parsed.meta.variables.len());
        let mut row_len = 0;
        for v in &parsed.meta.variables {
            offsets.push(row_len);
            row_len += v.storage.width();
        }
        Ok(Reader {
            source,
            meta: parsed.meta,
            layout: parsed.layout,
            sections: parsed.sections,
            offsets,
            row_len,
            strls: None,
            scan: None,
            strl_split_known: false,
            adopted: false,
            preview: None,
            stored: Vec::new(),
            strl_ids: None,
            read_rows: 0,
            no_binary: false,
            options,
        })
    }

    pub fn metadata(&self) -> &Metadata {
        &self.meta
    }

    /// Read `count` rows starting at row `start` of the variables at
    /// `columns` (indices into the variable list, in any order).
    pub fn read(&mut self, columns: &[usize], start: u64, count: u64) -> Result<Vec<Column>> {
        // Check the request before reserving room for it.
        let rows = self.check(columns, start, count)?;
        let mut out: Vec<Column> = columns.iter().map(|&c| self.empty_column(c, rows)).collect::<Result<_>>()?;
        self.read_chunks(columns, start, count, None, |_, chunk| {
            for (all, part) in out.iter_mut().zip(chunk) {
                all.append(part);
            }
            Ok(())
        })?;
        Ok(out)
    }

    /// Like [`Reader::read`], but hands over the rows a chunk at a time
    /// (about 2 MiB decoded each), so a caller can copy them where
    /// they belong without holding a second copy of the whole read.
    /// `f` gets the first row of the chunk, counted from `start`, and one
    /// column per entry of `columns`, in row order.
    ///
    /// With a `budget` in bytes, the read stops after the row at which the
    /// decoded output (values, missing codes, string bytes and offsets,
    /// strL payloads) reaches it, so the caller holds at most the budget
    /// plus one row. Returns how many rows were read.
    pub fn read_chunks(
        &mut self,
        columns: &[usize],
        start: u64,
        count: u64,
        budget: Option<usize>,
        mut f: impl FnMut(usize, &[Column]) -> Result<()>,
    ) -> Result<u64> {
        // A chunk whose rows failed to read comes with `upto` 0; `f` sees
        // only whole chunks, as a serial read gives them.
        let whole = |first, chunk: &[Column], _: &[bool], upto| if upto == chunk.len() { f(first, chunk) } else { Ok(()) };
        self.read_chunks_with(columns, start, count, budget, &|_, _, _| Ok(false), whole, || Ok(()))
    }

    /// [`Reader::read_chunks`] that may decode chunks on worker threads
    /// (see [`Options::threads`]). A worker calls `each(k, first,
    /// column)` for each column of its chunk in order; `each` puts the
    /// column where it belongs and returns `true`, or returns `false` to
    /// leave it to `rest`. The calling thread then calls `rest(first,
    /// chunk, taken, upto)` for the chunks in row order: it handles, in
    /// order, the columns before `upto` that `each` did not take. `upto`
    /// is the column count unless `each` failed at that column, whose
    /// error is returned after `rest` (unless `rest` fails first).
    /// `poll` is called on the calling thread at least once per chunk and
    /// every 100 ms while it waits; an error from it stops the read.
    ///
    /// Reads go to workers only when they are large, have no `budget`,
    /// select no strL and the source can be read from several threads;
    /// otherwise this reads on the calling thread and never calls `each`.
    #[allow(clippy::too_many_arguments)]
    pub fn read_chunks_with(
        &mut self,
        columns: &[usize],
        start: u64,
        count: u64,
        budget: Option<usize>,
        each: &(dyn Fn(usize, usize, &Column) -> Result<bool> + Sync),
        rest: impl FnMut(usize, &[Column], &[bool], usize) -> Result<()>,
        poll: impl FnMut() -> Result<()>,
    ) -> Result<u64> {
        self.read_to(columns, start, count, budget, each, rest, poll, None)
    }

    /// Read as [`Reader::read_chunks`] does, on this thread, but decode
    /// every chunk onto the end of `into` (one column per entry of
    /// `columns`), so no value is copied after decoding: for the wasm
    /// module, where a 500 MB strL decoded into a chunk and then
    /// appended to the call's column would take its memory twice
    /// (plan 0008 M3).
    /// From now on, keep at most `cap` stored bytes of each string or
    /// strL (`None`: whole values), and record each value's full stored
    /// length for [`Reader::stored_lengths`]. A cut ends on a whole
    /// character of the file's encoding. Of a strL's payload it needs
    /// `cap` bytes and the last byte, and reads up to `PREVIEW_GAP` more
    /// where that saves a read (`read_shown`). For the wasm module's
    /// previews (plan 0008 M5).
    #[doc(hidden)]
    pub fn set_preview(&mut self, cap: Option<usize>) {
        self.preview = cap;
    }

    /// The full stored length of each value of column `k` (by position
    /// in the last read's `columns`) from the last preview read: for
    /// strN the bytes before the first NUL, for a text strL its length
    /// less a final NUL, for a binary strL its length.
    #[doc(hidden)]
    pub fn stored_lengths(&self, k: usize) -> &[u32] {
        self.stored.get(k).map_or(&[], Vec::as_slice)
    }

    /// From now on (`true`), give each strL row its strL's id in the
    /// column's `ids`, and give the bytes of a text strL only the first
    /// time a read (every call since this one) meets it in that column:
    /// a later row repeating it comes with no bytes and [`SKIPPED`] set
    /// in its id, and the caller takes its value from that first row by
    /// the id. Rows that repeat one long strL then cost nothing each,
    /// where copying it to every row could turn a file of a megabyte into
    /// gigabytes. Binary strLs, strLs under 64 bytes, and reads with a
    /// preview cap are given in full. Call it again to start a new read;
    /// `false` stops identifying.
    #[doc(hidden)]
    pub fn identify_strls(&mut self, on: bool) {
        self.strl_ids = on.then(Vec::new);
    }

    /// Make a binary strL an error, for a caller that cannot hold one,
    /// found from the strL index before the payload is read: binary
    /// strLs are given in full on every row, so a file repeating a large
    /// one would cost a copy per row of a chunk before the caller could
    /// refuse it.
    #[doc(hidden)]
    pub fn refuse_binary_strls(&mut self, on: bool) {
        self.no_binary = on;
    }

    /// The id of strL `key`: one more than its place in the index, which
    /// stays the same as the index grows (`StrlIndex::position`), so ids
    /// are small, never 0, and not of the file's choosing (sets of them
    /// cannot be made to collide where hashing is not randomised).
    fn strl_id(&self, key: u64) -> u64 {
        self.strls.as_ref().and_then(|index| index.position(key)).map_or(0, |p| p as u64 + 1)
    }

    /// Whether column `k` of an identifying read has given text strL `id`
    /// already, so a row repeating it gets no bytes.
    fn strl_given(&self, k: usize, id: u64) -> bool {
        matches!(self.strl_ids.as_ref().and_then(|seen| seen.get(k)), Some(Some(s)) if s.contains(id))
    }

    /// Whether an identifying read leaves out repeats of `entry`: one
    /// without a preview cap, of a text strL of `SKIP_MIN` bytes or more.
    fn strl_skips(&self, entry: StrlEntry) -> bool {
        !entry.binary
            && entry.len >= SKIP_MIN
            && self.preview.is_none()
            && self.strl_ids.is_some()
    }

    /// Record that column `k` has given text strL `id`.
    fn strl_note(&mut self, k: usize, id: u64) {
        let strls = self.strls.as_ref().map_or(0, StrlIndex::len);
        let rows = self.read_rows;
        if let Some(seen) = self.strl_ids.as_mut() {
            if seen.len() <= k {
                seen.resize_with(k + 1, || None);
            }
            seen[k].get_or_insert_with(|| Seen::new(strls, rows)).insert(id, rows);
        }
    }




    /// The strL index as bytes, for another reader of this file (in
    /// another thread or process) to adopt with
    /// [`Reader::adopt_strl_index`] instead of scanning the strL section
    /// itself (plan 0008 M6). Builds what reads have not of the index.
    #[doc(hidden)]
    pub fn strl_index_bytes(&mut self) -> Result<Vec<u8>> {
        self.scan_strls(None)?;
        let shape = self.shape();
        self.strls.as_ref().map_or(Ok(Vec::new()), |index| index.to_bytes(&shape))
    }

    /// Use an index from [`Reader::strl_index_bytes`] of the same file.
    /// It is checked against this file's size and layout and for
    /// consistency, and each strL's record header is checked against it
    /// as the strL is read; but an index taken from this file before it
    /// was rewritten with the same layout passes, so the caller vouches
    /// that the file has not changed.
    #[doc(hidden)]
    pub fn adopt_strl_index(&mut self, bytes: &[u8]) -> Result<()> {
        let index = StrlIndex::from_bytes(bytes, &self.shape())?;
        self.choose_strl_split(&index)?;
        self.strls = Some(index);
        self.scan = None;
        self.adopted = true;
        Ok(())
    }

    fn shape(&self) -> Shape {
        Shape {
            file_len: self.source.len(),
            release: self.layout.release as u32,
            big_endian: self.meta.byte_order == ByteOrder::Big,
            nobs: self.meta.nobs,
            nvar: self.meta.variables.len() as u64,
            start: self.sections.strls.0,
            end: self.sections.strls.1,
        }
    }

    /// The length of a strL record's header, before its payload.
    fn strl_head_len(&self) -> usize {
        3 + 4 + if self.layout.release == 117 { 4 } else { 8 } + 1 + 4
    }

    /// Append the first `n` bytes of a strL's payload to `into`. Through
    /// an adopted index, the record's header is read with them, in one
    /// read, and must match the index entry.
    fn read_payload(&mut self, (entry, key): (StrlEntry, u64), n: usize, into: &mut Vec<u8>) -> Result<()> {
        let too_large = || Error::new(format!("a strL of {} bytes is too large to read here", entry.len)).of(ErrorKind::TooLarge);
        let at = into.len();
        let head = if self.adopted { self.strl_head_len() } else { 0 };
        // On wasm32 a strL near 4 GiB would wrap these sums.
        let total = head.checked_add(n).ok_or_else(too_large)?;
        let end = at.checked_add(total).ok_or_else(too_large)?;
        into.try_reserve_exact(total).map_err(|_| too_large())?;
        into.resize(end, 0);
        self.source.read_at(entry.offset - head as u64, &mut into[at..])?;
        if self.adopted {
            self.check_head(&into[at..at + head], (entry, key))?;
            into.copy_within(at + head.., at);
            into.truncate(at + n);
        }
        Ok(())
    }

    /// Through an adopted index, a strL record's header (`head`, read from
    /// just before its payload) must match the index entry.
    fn check_head(&self, head: &[u8], (entry, key): (StrlEntry, u64)) -> Result<()> {
        let o_len = head.len() - 12;
        let mut c = Cursor::new(head, entry.offset - head.len() as u64, self.meta.byte_order);
        let found = (|| -> Result<bool> {
            c.tag("GSO")?;
            let v = c.u32()? as u64;
            let o = c.uint(o_len)?;
            let kind = c.u8()?;
            let len = c.u32()?;
            // 129 is binary, 130 text, as when indexing.
            Ok(strl_index::key(v, o) == Some(key) && len == entry.len && kind == if entry.binary { 129 } else { 130 })
        })();
        if !found.unwrap_or(false) {
            return Err(Error::at(entry.offset, "a strL record does not match the adopted strL index (was the file changed?)"));
        }
        Ok(())
    }

    /// Where small payload `found` starts in `batch.buf`, reading it first
    /// if need be, with the payloads after it in `batch.plan` that lie
    /// close enough to share the read.
    fn batched(&mut self, batch: &mut Batch, found: (StrlEntry, u64)) -> Result<usize> {
        let (entry, _) = found;
        let end = entry.offset + entry.len as u64;
        batch.used += entry.len as u64;
        if entry.offset < batch.at || end > batch.at + batch.buf.len() as u64 {
            let head = if self.adopted { self.strl_head_len() as u64 } else { 0 };
            let first = batch.plan.partition_point(|(e, _)| e.offset < entry.offset);
            let start = entry.offset - head;
            let (mut stop, mut last) = (end, first + 1);
            // Records stored out of the order the rows want them would
            // read a window per row, mostly of records read before: once
            // shared reads stop paying, read each record alone.
            let shared = batch.read <= 4 * batch.used + 4 * BATCH_SPAN;
            while let Some(&(e, _)) = batch.plan.get(last).filter(|_| shared) {
                let e_end = e.offset + e.len as u64;
                if e.offset - head > stop + BATCH_GAP || e_end - start > BATCH_SPAN {
                    break;
                }
                stop = stop.max(e_end);
                last += 1;
            }
            let len = (stop - start) as usize;
            batch.buf.clear();
            batch.buf.try_reserve_exact(len).map_err(|_| Error::new(format!("no memory for {len} bytes of strLs")).of(ErrorKind::TooLarge))?;
            batch.buf.resize(len, 0);
            self.source.read_at(start, &mut batch.buf)?;
            batch.at = start;
            batch.read += len as u64;
            if self.adopted {
                for &(e, key) in batch.plan.get(first..last).unwrap_or(&[]) {
                    let at = (e.offset - head - start) as usize;
                    self.check_head(&batch.buf[at..at + head as usize], (e, key))?;
                }
            }
        }
        Ok((entry.offset - batch.at) as usize)
    }

    /// `read_payload`, from `part` if a preview has read it, or from the
    /// batch for a small payload read in full.
    fn fetch(&mut self, batch: &mut Batch, part: Option<&[u8]>, found: (StrlEntry, u64), n: usize, into: &mut Vec<u8>) -> Result<()> {
        if part.is_none() && found.0.len as usize > BATCH_MAX {
            return self.read_payload(found, n, into);
        }
        let from = match part {
            Some(part) => &part[..n],
            None => {
                let at = self.batched(batch, found)?;
                &batch.buf[at..at + n]
            }
        };
        into.try_reserve_exact(n).map_err(|_| Error::new("no memory for a strL").of(ErrorKind::TooLarge))?;
        into.extend_from_slice(from);
        Ok(())
    }

    /// What a preview of `cap` bytes needs of strL `found`, from `shown`:
    /// its first `cap` bytes, or all of a shorter one, then its last byte.
    /// Reads it first if need be, with that of `rest`.
    fn preview_part<'a>(
        &mut self,
        shown: &'a mut Shown,
        cap: usize,
        found: (StrlEntry, u64),
        rest: impl Iterator<Item = (StrlEntry, u64)>,
    ) -> Result<Option<&'a [u8]>> {
        let mut at = shown.find(found.0.offset);
        if at.is_none() {
            self.read_shown(shown, cap, rest)?;
            at = shown.find(found.0.offset);
        }
        let Some(at) = at else { return Ok(None) };
        if self.adopted {
            self.check_head(&shown.buf[at - self.strl_head_len()..at], found)?;
        }
        Ok(Some(&shown.buf[at..=at + cap.min(found.0.len as usize)]))
    }

    /// Read what a preview of `cap` bytes needs of `strls`, up to about
    /// 1 MiB of it: the first `cap` bytes of each, or all of a shorter
    /// one, and a longer text's last byte, to know whether it ends in a
    /// NUL (and so its stored length). A strL that shows more than
    /// `BATCH_MAX` bytes is left out.
    ///
    /// The parts are read in the file's order, whatever the rows' order,
    /// so one call reads no byte twice. Parts less than `PREVIEW_GAP` bytes apart
    /// share a read of at most `BATCH_SPAN` bytes; a longer stretch the
    /// preview does not need is skipped.
    fn read_shown(&mut self, shown: &mut Shown, cap: usize, strls: impl Iterator<Item = (StrlEntry, u64)>) -> Result<()> {
        let no_memory = |_| Error::new("no memory for previews").of(ErrorKind::TooLarge);
        let head = if self.adopted { self.strl_head_len() } else { 0 };
        let take = |e: &StrlEntry| cap.min(e.len as usize);
        let Shown { strls: list, buf, next } = shown;
        list.clear();
        let mut size = 0;
        for (e, key) in strls.filter(|(e, _)| take(e) <= BATCH_MAX) {
            // With its header, so that neighbours shown whole fit a read.
            size += self.strl_head_len() + take(&e) + 1;
            if size > BATCH_SPAN as usize {
                break;
            }
            list.try_reserve(1).map_err(no_memory)?;
            list.push((e, key, 0));
        }
        list.sort_unstable_by_key(|(e, ..)| e.offset);
        list.dedup_by_key(|(e, ..)| e.offset);
        size = 0;
        for (e, _, at) in list.iter_mut() {
            *at = size + head;
            size += head + take(e) + 1;
        }
        buf.clear();
        buf.try_reserve_exact(size).map_err(no_memory)?;
        buf.resize(size, 0);
        *next = 0;
        // Where each part is in the file, its length, and its place in `buf`.
        let mut parts = list
            .iter()
            .flat_map(|(e, _, at)| {
                let n = take(e);
                let last = usize::from(!e.binary && e.len as usize > n);
                [(e.offset - head as u64, head + n, at - head), (e.offset + e.len as u64 - last as u64, last, at + n)]
            })
            .filter(|&(_, n, _)| n > 0)
            .peekable();
        let mut window: Vec<u8> = Vec::new();
        let mut run = Vec::new();
        while let Some(part) = parts.next() {
            let start = part.0;
            let mut stop = start + part.1 as u64;
            run.clear();
            run.push(part);
            while let Some(part) = parts.next_if(|&(from, n, _)| from < stop + PREVIEW_GAP && from + n as u64 - start <= BATCH_SPAN) {
                stop = part.0 + part.1 as u64;
                run.try_reserve(1).map_err(no_memory)?;
                run.push(part);
            }
            let len = (stop - start) as usize;
            if let Some(more) = len.checked_sub(window.len()) {
                window.try_reserve_exact(more).map_err(no_memory)?;
                window.resize(len, 0);
            }
            self.source.read_at(start, &mut window[..len])?;
            for &(from, n, to) in &run {
                let from = (from - start) as usize;
                buf[to..to + n].copy_from_slice(&window[from..from + n]);
            }
        }
        Ok(())
    }

    #[doc(hidden)]
    pub fn read_into(&mut self, columns: &[usize], start: u64, count: u64, budget: Option<usize>, into: &mut [Column]) -> Result<u64> {
        if into.len() != columns.len() {
            return Err(Error::invalid("read_into needs one column per variable read"));
        }
        let none = |_: usize, _: usize, _: &Column| Ok(false);
        self.read_to(columns, start, count, budget, &none, |_, _, _, _| Ok(()), || Ok(()), Some(into))
    }

    /// `read_into` for the rows listed, in their order (repeats allowed):
    /// each run of consecutive rows is one read. Returns how many of
    /// `rows` were read; with a `budget`, the read stops once the columns
    /// hold about that many decoded bytes, as `read_chunks` does.
    #[doc(hidden)]
    pub fn read_rows_into(&mut self, columns: &[usize], rows: &[u64], budget: Option<usize>, into: &mut [Column]) -> Result<usize> {
        if into.len() != columns.len() {
            return Err(Error::invalid("read_rows_into needs one column per variable read"));
        }
        if let Some(&bad) = rows.iter().find(|&&r| r >= self.meta.nobs) {
            return Err(Error::new(format!("row {bad} is past the {} rows in the file", self.meta.nobs)).of(ErrorKind::OutOfRange));
        }
        let held = |into: &[Column]| -> usize {
            into.iter()
                .map(|c| match c {
                    Column::Numbers { values, .. } => values.len() * 9,
                    Column::Strings { bytes, ends, .. } => bytes.len() + ends.len() * 8,
                })
                .sum()
        };
        // Each run's stored lengths (previews), kept across the runs.
        let mut stored: Vec<Vec<u32>> = vec![Vec::new(); if self.preview.is_some() { columns.len() } else { 0 }];
        let mut done = 0;
        while done < rows.len() {
            let room = match budget {
                Some(b) if done > 0 => match b.checked_sub(held(into)) {
                    Some(room) if room > 0 => Some(room),
                    _ => break,
                },
                b => b,
            };
            let start = rows[done];
            let run = rows[done..].iter().zip(start..).take_while(|(r, s)| r == &s).count();
            let n = self.read_to(columns, start, run as u64, room, &|_, _, _| Ok(false), |_, _, _, _| Ok(()), || Ok(()), Some(&mut *into))? as usize;
            if self.preview.is_some() {
                stored.iter_mut().zip(&self.stored).for_each(|(all, run)| all.extend_from_slice(run));
            }
            done += n;
            if n < run {
                break;
            }
        }
        if self.preview.is_some() {
            self.stored = stored;
        }
        Ok(done)
    }

    #[allow(clippy::too_many_arguments)]
    fn read_to(
        &mut self,
        columns: &[usize],
        start: u64,
        count: u64,
        budget: Option<usize>,
        each: &(dyn Fn(usize, usize, &Column) -> Result<bool> + Sync),
        mut rest: impl FnMut(usize, &[Column], &[bool], usize) -> Result<()>,
        mut poll: impl FnMut() -> Result<()>,
        mut into: Option<&mut [Column]>,
    ) -> Result<u64> {
        let count = self.check(columns, start, count)?;
        self.read_rows = count as u64;
        self.stored.clear();
        if self.preview.is_some() {
            self.stored.resize_with(columns.len(), Vec::new);
        }
        if count == 0 {
            return Ok(0);
        }
        // Rows of no columns take no bytes, so nothing bounds their
        // count: a small file can claim 2^64 of them. There is nothing
        // to read.
        if columns.is_empty() {
            return Ok(if budget == Some(0) { 0 } else { count as u64 });
        }
        let has_strls = columns.iter().any(|&c| self.meta.variables[c].storage == StorageType::StrL);
        // A read that reaches the last row indexes every strL first, so a
        // file is never read to its end with damage in its strLs unseen;
        // an earlier one goes only as far as its rows need (`index_rows`).
        // Which way 119 splits its cells takes the whole index.
        if has_strls && (start + count as u64 == self.meta.nobs || self.layout.release == 119) {
            self.scan_strls(None)?;
        }
        let (rows_per_chunk, decoded_row) = self.chunk_rows(columns, budget);
        let threads = if into.is_some() { 1 } else { self.threads_for(columns, count as u64, budget) };
        if threads > 1 {
            if let Some(src) = self.source.shared() {
                let read = ParallelRead {
                    src,
                    decoder: self.decoder(),
                    data: self.sections.data + start * self.row_len as u64,
                    row_len: self.row_len,
                    offsets: columns.iter().map(|&c| self.offsets[c]).collect(),
                    storage: columns.iter().map(|&c| self.meta.variables[c].storage).collect(),
                    count,
                    rows_per_chunk,
                    threads,
                    panic_on: self.options.panic_on_chunk,
                    delay: self.options.delay_chunk,
                };
                return read.run(each, &mut rest, &mut poll).map(|()| count as u64);
            }
        }
        // The chunk's raw rows and their decoding (strL payloads are
        // reserved fallibly as they are read).
        let rows = rows_per_chunk.min(count);
        ensure_room(rows.saturating_mul(self.row_len.saturating_add(decoded_row)).saturating_mul(2))?;
        let mut chunk: Vec<Column> = match into {
            Some(_) => Vec::new(),
            None => columns.iter().map(|&c| self.empty_column(c, rows)).collect::<Result<_>>()?,
        };
        let none_taken = vec![false; columns.len()];
        let decoder = self.decoder();
        let mut refs: Vec<[u8; 8]> = Vec::new();
        let mut buf = vec![0u8; rows_per_chunk.min(count) * self.row_len];
        let mut done = 0;
        let mut used = 0usize;
        // Each column's text so far this call, in decoded bytes (at least
        // its UTF-16 units), against `max_text_units`.
        // Only string columns need looking at row by row.
        let strings: Vec<(usize, usize)> =
            columns.iter().copied().enumerate().filter(|&(_, c)| !self.meta.variables[c].storage.is_numeric()).collect();
        let mut text = vec![0usize; strings.len()];
        let mut text_full = false;
        let mut row_text = Vec::with_capacity(strings.len());
        while done < count {
            let mut n = rows_per_chunk.min(count - done);
            let offset = self.sections.data + (start + done as u64) * self.row_len as u64;
            self.source.read_at(offset, &mut buf[..n * self.row_len])?;
            if has_strls {
                self.index_rows(&buf[..n * self.row_len], columns)?;
            }
            if let Some(budget) = budget {
                // Stop after the row that reaches the budget; strL
                // payload sizes come from the index, before reading them.
                let mut take = 0;
                if strings.is_empty() {
                    // Every row decodes to the same size.
                    take = n.min(budget.saturating_sub(used).div_ceil(decoded_row.max(1)));
                    used = used.saturating_add(take.saturating_mul(decoded_row));
                }
                while !strings.is_empty() && take < n && used < budget {
                    let row = &buf[take * self.row_len..(take + 1) * self.row_len];
                    let mut row_bytes = decoded_row;
                    row_text.clear();
                    for &(k, c) in &strings {
                        row_text.push(match self.meta.variables[c].storage {
                            StorageType::Str(w) => 3 * w as usize,
                            StorageType::StrL => {
                                let cell = <[u8; 8]>::try_from(&row[self.offsets[c]..self.offsets[c] + 8]).unwrap_or_default();
                                let found = self.find_strl(&cell)?;
                                // A strL given in an earlier call or chunk of
                                // an identifying read costs nothing; one first
                                // met in this chunk counts in full each time,
                                // which at worst ends the call early.
                                let repeat = found.is_some_and(|(e, key)| self.strl_skips(e) && self.strl_given(k, self.strl_id(key)));
                                let len = if repeat { 0 } else { found.map_or(0, |(e, _)| e.len as usize) };
                                let len = self.preview.map_or(len, |cap| len.min(cap));
                                // UTF-8 text decodes to its own length
                                // (more only where bytes are invalid);
                                // 117's single-byte text to up to three times.
                                let decoded = if self.meta.encoding == Encoding::Utf8 { len } else { len.saturating_mul(3) };
                                row_bytes = row_bytes.saturating_add(decoded);
                                decoded
                            }
                            _ => 0,
                        });
                    }
                    // A call's first row is always taken; a single value
                    // over the limit is resolve_strls's to refuse.
                    if let Some(max) = self.options.max_text_units {
                        if (done > 0 || take > 0) && text.iter().zip(&row_text).any(|(t, r)| t.saturating_add(*r) > max) {
                            text_full = true;
                            break;
                        }
                    }
                    text.iter_mut().zip(&row_text).for_each(|(t, r)| *t = t.saturating_add(*r));
                    used = used.saturating_add(row_bytes);
                    take += 1;
                }
                n = take;
            }
            let bytes = &buf[..n * self.row_len];
            // Decode onto the end of the caller's columns, or into a
            // cleared chunk handed to `rest`.
            let out: &mut [Column] = match into.as_deref_mut() {
                Some(into) => into,
                None => {
                    chunk.iter_mut().for_each(Column::clear);
                    &mut chunk
                }
            };
            for (k, &c) in columns.iter().enumerate() {
                let cells = Cells { rows: bytes, row_len: self.row_len, offset: self.offsets[c] };
                match self.meta.variables[c].storage {
                    StorageType::StrL => {
                        refs.clear();
                        refs.extend(cells.iter(8).map(|b| <[u8; 8]>::try_from(b).unwrap_or_default()));
                        let stored = self.preview.map(|_| std::mem::take(&mut self.stored[k]));
                        let got = self.resolve_strls(k, c, &refs, &mut out[k], stored);
                        if let Some(stored) = got? {
                            self.stored[k] = stored;
                        }
                    }
                    StorageType::Str(w) if self.preview.is_some() => {
                        let cap = self.preview.unwrap_or(usize::MAX);
                        let enc = self.meta.encoding;
                        let Column::Strings { bytes, ends, .. } = &mut out[k] else { continue };
                        for b in cells.iter(w as usize) {
                            let raw = until_nul(b);
                            self.stored[k].push(raw.len() as u32);
                            enc.decode_into(preview_cut(raw, cap, enc), bytes);
                            ends.push(bytes.len());
                        }
                    }
                    storage => decoder.decode(storage, &cells, &mut out[k]),
                }
            }
            poll()?;
            if into.is_none() {
                rest(done, &chunk, &none_taken, columns.len())?;
            }
            done += n;
            if text_full || budget.is_some_and(|b| used >= b) {
                break;
            }
        }
        Ok(done as u64)
    }

    /// Rows per chunk, and decoded bytes per row (not counting strL
    /// payloads), for a read of `columns`.
    fn chunk_rows(&self, columns: &[usize], budget: Option<usize>) -> (usize, usize) {
        // Text can grow up to 3x when decoded to UTF-8 (a Windows-1252
        // byte, or an invalid byte replaced by U+FFFD).
        let word = std::mem::size_of::<usize>();
        let decoded_row: usize = columns
            .iter()
            .map(|&c| match self.meta.variables[c].storage {
                StorageType::Str(w) => 3 * w as usize + word,
                StorageType::StrL => 1 + word,
                _ => 9,
            })
            .sum();
        // A byte decodes to 9 bytes (a double and a missing code), so size
        // chunks by whichever is larger, the rows or their decoding.
        let widest = self.row_len.max(decoded_row).max(1);
        let mut rows_per_chunk = (self.options.chunk_bytes.max(1) / widest).max(1);
        if let Some(budget) = budget {
            rows_per_chunk = rows_per_chunk.min((budget / decoded_row.max(1)).max(1));
        }
        (rows_per_chunk, decoded_row)
    }

    /// How many threads [`Reader::read_chunks_with`] would use for this
    /// read: 1 unless it is large, has no `budget` and no preview cap
    /// (workers neither cut values nor keep stored lengths), selects no
    /// strL, has rows that fit a chunk, and the source can be read from
    /// several threads. A caller can prepare for workers with it
    /// (dtaparser touches the pages of R vectors first).
    pub fn threads_for(&self, columns: &[usize], count: u64, budget: Option<usize>) -> usize {
        let vars = &self.meta.variables;
        if budget.is_some() || self.preview.is_some() || columns.iter().any(|&c| vars.get(c).is_none_or(|v| v.storage == StorageType::StrL)) {
            return 1;
        }
        let (rows_per_chunk, decoded_row) = self.chunk_rows(columns, budget);
        let selected: usize = columns.iter().map(|&c| vars[c].storage.width()).sum();
        let large = self.row_len.max(decoded_row) <= self.options.chunk_bytes
            && count > rows_per_chunk as u64
            && (selected as u64).saturating_mul(count) >= self.options.parallel_bytes as u64;
        if !large || self.source.shared().is_none() {
            return 1;
        }
        let threads = crate::threads::resolve(self.options.threads);
        // A read of a few columns of wide rows mostly copies rows out of
        // the file; more threads then add more CPU than they save time
        // (wide.dta, five columns: 1.27x the CPU at four threads, 1.12x
        // at two).
        if self.options.threads == 0 && selected * 4 < self.row_len {
            return threads.min(2);
        }
        threads
    }

    fn decoder(&self) -> Decoder {
        Decoder {
            big: self.meta.byte_order == ByteOrder::Big,
            extended: self.layout.extended_missing,
            old_double_missing: self.layout.release <= 105,
            encoding: self.meta.encoding,
        }
    }

    /// The number of rows `count` as a usize, or an error if a column or
    /// a row of the request is not in the file.
    fn check(&self, columns: &[usize], start: u64, count: u64) -> Result<usize> {
        let nvar = self.meta.variables.len();
        if let Some(&bad) = columns.iter().find(|&&c| c >= nvar) {
            return Err(Error::new(format!("there is no variable {bad}; the file has {nvar}")).of(ErrorKind::OutOfRange));
        }
        if start.checked_add(count).is_none_or(|end| end > self.meta.nobs) {
            return Err(Error::new(format!(
                "rows {start} to {} are past the {} rows in the file",
                start.saturating_add(count),
                self.meta.nobs
            ))
            .of(ErrorKind::OutOfRange));
        }
        usize::try_from(count).map_err(|_| Error::new("too many rows for one read").of(ErrorKind::TooLarge))
    }

    /// A column with room for `rows`, so decoding a chunk never regrows
    /// it; reserved fallibly, as a whole read's columns can be more than
    /// memory holds (or, on wasm32, than a `Vec` can be).
    fn empty_column(&self, c: usize, rows: usize) -> Result<Column> {
        fn room<T>(rows: usize) -> Result<Vec<T>> {
            let mut v = Vec::new();
            v.try_reserve_exact(rows).map_err(|_| Error::new(format!("no memory for {rows} rows")).of(ErrorKind::TooLarge))?;
            Ok(v)
        }
        Ok(if self.meta.variables[c].storage.is_numeric() {
            Column::Numbers { values: room(rows)?, missing: room(rows)? }
        } else {
            Column::Strings { bytes: Vec::new(), ends: room(rows)?, binary: Vec::new(), ids: Vec::new() }
        })
    }

    /// The (variable, observation) a strL cell points to, with the
    /// variable number in the first `v_len` bytes.
    fn strl_key(&self, cell: &[u8; 8], v_len: usize) -> (u64, u64) {
        let order = self.meta.byte_order;
        (uint(&cell[..v_len], order), uint(&cell[v_len..], order))
    }

    /// The strL entry a cell points to; None for the empty reference.
    /// The strL entry a cell points to, and its key; None for the empty
    /// reference.
    fn strl_entry(&self, cell: &[u8; 8]) -> Result<Option<(StrlEntry, u64)>> {
        let key = self.strl_key(cell, self.layout.strl_v_len);
        if key == (0, 0) {
            return Ok(None);
        }
        let index = self.strls.as_ref().ok_or_else(|| Error::new("strLs not indexed"))?;
        let get = |(v, o): (u64, u64)| strl_index::key(v, o).and_then(|k| index.get(k).map(|e| (e, k)));
        // haven 2.5.5 writes 119 cells with the 118 split (ADR 0005;
        // choose_strl_split).
        let fall_back = self.layout.release == 119 && !self.strl_split_known;
        let found = get(key).or_else(|| fall_back.then(|| get(self.strl_key(cell, 2))).flatten());
        match found {
            Some(e) => Ok(Some(e)),
            None => Err(Error::new(format!(
                "a strL refers to variable {} observation {}, which the strL section lacks",
                key.0, key.1
            ))),
        }
    }

    /// Whether the UTF-8 text strL at `offset` (`len` bytes) decodes to
    /// more than `max` UTF-16 units: read in 1 MiB pieces, so nothing of
    /// its size is reserved. Invalid bytes count as the U+FFFD they become.
    fn text_units(&mut self, offset: u64, len: usize, max: Option<usize>) -> Result<bool> {
        let Some(max) = max else { return Ok(false) };
        let mut piece = Vec::new();
        piece.try_reserve_exact(1 << 20).map_err(|_| Error::new("no memory to check a strL").of(ErrorKind::TooLarge))?;
        let mut units = 0usize;
        let mut carry = 0usize;
        let mut at = 0usize;
        while at < len {
            let n = (len - at).min((1 << 20) - carry);
            piece.resize(carry + n, 0);
            self.source.read_at(offset + at as u64, &mut piece[carry..])?;
            at += n;
            let last = at == len;
            let text = if last { piece.strip_suffix(&[0]).unwrap_or(&piece) } else { &piece[..] };
            let mut kept = 0;
            let mut chunks = text.utf8_chunks().peekable();
            while let Some(chunk) = chunks.next() {
                units += chunk.valid().encode_utf16().count();
                let bad = chunk.invalid();
                if bad.is_empty() {
                    continue;
                }
                // An incomplete character at the end of a piece may be
                // finished by the next one.
                if !last && chunks.peek().is_none() && bad.len() < 4 {
                    kept = bad.len();
                } else {
                    units += 1;
                }
            }
            if units > max {
                return Ok(true);
            }
            let keep_from = piece.len() - kept;
            piece.copy_within(keep_from.., 0);
            carry = kept;
        }
        Ok(units > max)
    }

    /// Resolve strL cells into `out`. With a preview cap, `stored`
    /// collects each value's stored length, and is returned.
    ///
    /// Each distinct strL is read once per call: a cell that repeats one
    /// (files point every copy of a value at one record) copies what was
    /// decoded. `c` is the column's variable. Small payloads are read in
    /// batches of neighbours, and so is what previews show of any payload.
    /// When strLs are identified, a text strL column `k` (by position in
    /// the read) has given before comes with no bytes (`identify_strls`).
    fn resolve_strls(&mut self, k: usize, c: usize, refs: &[[u8; 8]], out: &mut Column, mut stored: Option<Vec<u32>>) -> Result<Option<Vec<u32>>> {
        let Column::Strings { bytes, ends, binary, ids } = out else { return Ok(stored) };
        binary.reserve(refs.len());
        let identifying = self.strl_ids.is_some();
        let skipped = |r: &Self, e: StrlEntry, id: u64| r.strl_skips(e) && r.strl_given(k, id);
        let enc = self.meta.encoding;
        let max_units = self.options.max_text_units;
        let no_memory = || Error::new(format!("no memory to resolve {} strLs", refs.len())).of(ErrorKind::TooLarge);
        let mut found_all = Vec::new();
        found_all.try_reserve_exact(refs.len()).map_err(|_| no_memory())?;
        // Each row's strL id (0 for none), once.
        let mut row_ids = Vec::new();
        row_ids.try_reserve_exact(refs.len()).map_err(|_| no_memory())?;
        for cell in refs {
            let found = self.find_strl(cell)?;
            if self.no_binary && found.is_some_and(|(e, _)| e.binary) {
                return Err(Error::new(format!("{} holds binary strLs, which this reader does not read", self.meta.variables[c].name)));
            }
            row_ids.push(found.map_or(0, |(_, key)| self.strl_id(key)));
            found_all.push(found);
        }
        let mut batch = Batch { plan: Vec::new(), at: 0, buf: Vec::new(), read: 0, used: 0 };
        // A preview that cuts a value reads through `shown` instead; one
        // that cuts none reads as a full read does.
        let cuts = self.preview.filter(|&cap| found_all.iter().flatten().any(|(e, _)| e.len as usize > cap));
        let mut shown = Shown::default();
        if cuts.is_none() {
            batch.plan.try_reserve_exact(refs.len()).map_err(|_| no_memory())?;
            batch.plan.extend(
                found_all.iter().zip(&row_ids).filter_map(|(f, &id)| f.filter(|f| f.0.len as usize <= BATCH_MAX && !skipped(self, f.0, id))),
            );
        }
        if identifying {
            ids.try_reserve(refs.len()).map_err(|_| no_memory())?;
        }
        batch.plan.sort_unstable_by_key(|(e, _)| e.offset);
        batch.plan.dedup_by_key(|(e, _)| e.offset);
        // Each value decoded so far: its bytes in `bytes`, stored length
        // and kind.
        let mut done: HashMap<u64, (usize, usize, usize, bool), BuildHasherDefault<IdHasher>> = HashMap::default();
        done.try_reserve(refs.len()).map_err(|_| no_memory())?;
        let mut payload = Vec::new();
        for (row, (&found, &id)) in found_all.iter().zip(&row_ids).enumerate() {
            let mut is_binary = false;
            let mut stored_len = 0usize;
            // Given already in this read: the caller has its value.
            let skip = found.is_some_and(|f| skipped(self, f.0, id));
            if identifying {
                ids.push(if skip { id | SKIPPED } else { id });
            }
            if skip {
                ends.push(bytes.len());
                binary.push(false);
                continue;
            }
            if let Some(&(from, to, len, kind)) = done.get(&id).filter(|_| found.is_some()) {
                bytes.try_reserve_exact(to - from).map_err(|_| no_memory())?;
                bytes.extend_from_within(from..to);
                if let Some(stored) = stored.as_mut() {
                    stored.push(len as u32);
                }
                ends.push(bytes.len());
                binary.push(kind);
                continue;
            }
            let at = bytes.len();
            if let Some(found) = found {
                let entry = found.0;
                let len = entry.len as usize;
                is_binary = entry.binary;
                stored_len = len;
                let part = match cuts {
                    Some(cap) if len.min(cap) <= BATCH_MAX => {
                        // This strL and those not met yet of the rows after it.
                        let rest = found_all[row..].iter().zip(&row_ids[row..]);
                        let rest = rest.filter_map(|(f, id)| f.filter(|_| !done.contains_key(id)));
                        self.preview_part(&mut shown, cap, found, rest)?
                    }
                    _ => None,
                };
                if let Some(cap) = cuts.filter(|&cap| len > cap) {
                    // A preview of a longer value: its first `cap` bytes,
                    // and for text its last byte, to know whether it ends
                    // in a NUL (and so its stored length).
                    let mut last = 0;
                    let first = match part {
                        Some(part) => {
                            last = part[cap];
                            &part[..cap]
                        }
                        None => {
                            payload.clear();
                            self.read_payload(found, cap, &mut payload)?;
                            if !is_binary {
                                self.source.read_at(entry.offset + len as u64 - 1, std::slice::from_mut(&mut last))?;
                            }
                            &payload[..]
                        }
                    };
                    if is_binary {
                        bytes.extend_from_slice(first);
                    } else {
                        stored_len = len - usize::from(last == 0);
                        let raw = if stored_len > cap { back_up(first, enc) } else { &first[..stored_len] };
                        bytes.try_reserve_exact(enc.decoded_len(raw).saturating_mul(3)).map_err(|_| Error::new("no memory for a preview").of(ErrorKind::TooLarge))?;
                        enc.decode_into(raw, bytes);
                    }
                    if let Some(stored) = stored.as_mut() {
                        stored.push(stored_len as u32);
                    }
                    ends.push(bytes.len());
                    binary.push(is_binary);
                    if done.len() < done.capacity() {
                        done.insert(id, (at, bytes.len(), stored_len, is_binary));
                    }
                    continue;
                }
                // A strL can declare up to 4 GiB; in wasm that may not fit,
                // which must be an error, not a trap. Room is reserved for
                // exactly what the value needs.
                let too_large = || Error::new(format!("a strL of {len} bytes is too large to read here")).of(ErrorKind::TooLarge);
                if is_binary || enc == Encoding::Utf8 {
                    if !is_binary && max_units.is_some_and(|max| len > max) && self.text_units(entry.offset, len, max_units)? {
                        return Err(Error::new(format!("a strL of {len} bytes is longer than one string can be here")).of(ErrorKind::TooLarge));
                    }
                    // Straight into the column: no copy.
                    self.fetch(&mut batch, part, found, len, bytes)?;
                    if !is_binary {
                        // Text strLs end with a NUL.
                        if bytes.last() == Some(&0) && bytes.len() > at {
                            bytes.pop();
                        }
                        stored_len = bytes.len() - at;
                        if std::str::from_utf8(&bytes[at..]).is_err() {
                            // Rare: invalid bytes become U+FFFD, as everywhere,
                            // in room reserved fallibly for exactly that.
                            let raw = &bytes[at..];
                            let size: usize = raw.utf8_chunks().map(|c| c.valid().len() + if c.invalid().is_empty() { 0 } else { 3 }).sum();
                            let mut fixed = Vec::new();
                            fixed.try_reserve_exact(size).map_err(|_| too_large())?;
                            for chunk in raw.utf8_chunks() {
                                fixed.extend_from_slice(chunk.valid().as_bytes());
                                if !chunk.invalid().is_empty() {
                                    fixed.extend_from_slice("\u{FFFD}".as_bytes());
                                }
                            }
                            bytes.truncate(at);
                            bytes.try_reserve_exact(fixed.len()).map_err(|_| too_large())?;
                            bytes.extend_from_slice(&fixed);
                        }
                    }
                } else {
                    payload.clear();
                    self.fetch(&mut batch, part, found, len, &mut payload)?;
                    let text = payload.strip_suffix(&[0]).unwrap_or(&payload);
                    stored_len = text.len();
                    // Single-byte (or `Auto`) text: at most one UTF-16 unit a byte.
                    if max_units.is_some_and(|max| text.len() > max) {
                        return Err(Error::new(format!("a strL of {len} bytes is longer than one string can be here")).of(ErrorKind::TooLarge));
                    }
                    bytes.try_reserve_exact(enc.decoded_len(text)).map_err(|_| too_large())?;
                    enc.decode_into(text, bytes);
                }
                if done.len() < done.capacity() {
                    done.insert(id, (at, bytes.len(), stored_len, is_binary));
                }
                if self.strl_skips(entry) {
                    self.strl_note(k, id);
                }

            }
            if let Some(stored) = stored.as_mut() {

                stored.push(stored_len as u32);
            }
            ends.push(bytes.len());
            binary.push(is_binary);
        }
        Ok(stored)
    }

    /// Whether the index holds every strL of the file.
    fn strls_whole(&self) -> bool {
        self.strls.is_some() && self.scan.is_none()
    }

    /// Index the strLs that the cells of `rows`, in `columns`, point to.
    ///
    /// Writers store strLs in order of observation, then variable, and a
    /// cell points to its own row's strL or to an earlier one's, so the
    /// first rows need only the start of the section (ADR 0064). What is
    /// not found that way takes the whole scan (`find_strl`).
    fn index_rows(&mut self, rows: &[u8], columns: &[usize]) -> Result<()> {
        if self.strls_whole() {
            return Ok(());
        }
        let mut last = None;
        for &c in columns.iter().filter(|&&c| self.meta.variables[c].storage == StorageType::StrL) {
            for cell in (Cells { rows, row_len: self.row_len, offset: self.offsets[c] }).iter(8) {
                let (v, o) = self.strl_key(&<[u8; 8]>::try_from(cell).unwrap_or_default(), self.layout.strl_v_len);
                last = last.max(strl_index::key(v, o).filter(|&key| key != 0).map(strl_index::by_row));
            }
        }
        if last.is_some() {
            self.scan_strls(last)?;
        }
        Ok(())
    }

    /// `strl_entry`, after the whole scan if the strLs indexed so far
    /// lack the one `cell` points to.
    fn find_strl(&mut self, cell: &[u8; 8]) -> Result<Option<(StrlEntry, u64)>> {
        let found = self.strl_entry(cell);
        if found.is_err() && !self.strls_whole() {
            self.scan_strls(None)?;
            return self.strl_entry(cell);
        }
        found
    }

    /// Take the scan of the strL section on from where it stopped: to its
    /// end, or, with `last`, while records come in the order of `by_row`,
    /// to the first record past `last` in it. That record shows that the
    /// lengths before it are right.
    ///
    /// After a failed read, the next call goes on from there. After any
    /// other error the next one starts again, and no memory is held.
    fn scan_strls(&mut self, last: Option<u64>) -> Result<()> {
        if self.strls_whole() {
            return Ok(());
        }
        let start = self.sections.strls.0;
        let mut index = self.strls.take().unwrap_or_default();
        let mut scan = self.scan.take().unwrap_or(Scan {
            pos: start,
            window: Vec::new(),
            window_at: start,
            want: FIRST_WINDOW,
            small: false,
            ordered: true,
        });
        let done = self.scan_records(&mut index, &mut scan, last);
        match &done {
            Ok(true) => {
                drop(scan);
                // Two strLs with one id would show one's text in the
                // other's cells, so `finish` rejects the file.
                index.finish(start)?;
                self.choose_strl_split(&index)?;
                self.strls = Some(index);
            }
            Ok(false) => {
                index.use_part();
                (self.strls, self.scan) = (Some(index), Some(scan));
            }
            Err(e) if e.kind == ErrorKind::Io => (self.strls, self.scan) = (Some(index), Some(scan)),
            Err(_) => {}
        }
        done.map(|_| ())
    }

    /// `scan_strls`' pass, through a window of up to 1 MiB, recording
    /// where each entry's payload is. Payloads themselves are read only
    /// when asked for. Returns whether it reached the section's end.
    fn scan_records(&mut self, index: &mut StrlIndex, scan: &mut Scan, last: Option<u64>) -> Result<bool> {
        let end = self.sections.strls.1;
        let o_len = if self.layout.release == 117 { 4 } else { 8 };
        let head_len = self.strl_head_len();
        let mut before = index.last().map(strl_index::by_row);
        while scan.pos < end {
            if last.is_some() && before > last && scan.ordered {
                return Ok(false);
            }
            let pos = scan.pos;
            if end - pos < head_len as u64 {
                return Err(Error::at(pos, "truncated strL entry"));
            }
            if pos + head_len as u64 > scan.window_at + scan.window.len() as u64 {
                // After a payload longer than the window, the next entries
                // are likely large too: read a small window, not a megabyte
                // of payload, to find each one's header (plan 0008 M5's
                // previews). The first window is modest too: the first
                // entry may be large.
                let want = if scan.small { 4096 } else { scan.want };
                scan.window = read_vec(&mut self.source, pos, (end - pos).min(want))?;
                scan.window_at = pos;
                scan.want = if last.is_some() { (scan.want * 2).min(WINDOW) } else { WINDOW };
            }
            let at = (pos - scan.window_at) as usize;
            let mut c = Cursor::new(&scan.window[at..at + head_len], pos, self.meta.byte_order);
            c.tag("GSO")?;
            let v = c.u32()?;
            let o = c.uint(o_len)?;
            let kind = c.u8()?;
            let len = c.u32()?;
            let payload = pos + head_len as u64;
            if payload + len as u64 > end {
                return Err(Error::at(pos, "strL entry runs past the strL section"));
            }
            let binary = match kind {
                129 => true,
                130 => false,
                _ => return Err(Error::at(pos, format!("unknown strL type {kind}"))),
            };
            let Some(key) = strl_index::key(v as u64, o) else {
                return Err(Error::at(pos, format!("strL variable {v} observation {o} is out of range")));
            };
            let row = Some(strl_index::by_row(key));
            scan.ordered &= before < row;
            before = row;
            index.push(key, StrlEntry { offset: payload, len, binary })?;
            scan.small = len as u64 >= WINDOW;
            scan.pos = payload + len as u64;
        }
        Ok(true)
    }

    /// Release 119 cells split their 8 bytes 3 and 5, but haven 2.5.5
    /// writes them 2 and 6, as in 118 (ADR 0005). Some cells read either
    /// way: row 256's under 2 and 6 is row 1's under 3 and 5. So the
    /// split is chosen once for the file: by the cell where the first
    /// strL was stored, which names that strL under one split only, or
    /// else by the first cell in the first 255 rows that only one split
    /// finds. Where neither decides, a cell is read 2 and 6 only where 3
    /// and 5 finds nothing.
    fn choose_strl_split(&mut self, index: &StrlIndex) -> Result<()> {
        if self.layout.release != 119 {
            return Ok(());
        }
        let Some((v, o)) = index.first() else { return Ok(()) };
        let found = |r: &Self, cell: &[u8; 8], v_len: usize| {
            let (v, o) = r.strl_key(cell, v_len);
            strl_index::key(v, o).is_some_and(|k| index.get(k).is_some())
        };
        let decide = |r: &mut Self, three: bool, two: bool| match (three, two) {
            (true, false) | (false, true) => {
                r.layout.strl_v_len = if three { 3 } else { 2 };
                r.strl_split_known = true;
                true
            }
            _ => false,
        };
        let c = v.wrapping_sub(1) as usize;
        if v >= 1 && c < self.meta.variables.len() && self.meta.variables[c].storage == StorageType::StrL && o >= 1 && o <= self.meta.nobs {
            let mut cell = [0u8; 8];
            self.source.read_at(self.sections.data + (o - 1) * self.row_len as u64 + self.offsets[c] as u64, &mut cell)?;
            let names = |v_len| self.strl_key(&cell, v_len) == (v, o);
            let (three, two) = (names(3), names(2));
            if decide(self, three, two) {
                return Ok(());
            }
        }
        let cols: Vec<usize> = (0..self.meta.variables.len())
            .filter(|&c| self.meta.variables[c].storage == StorageType::StrL)
            .collect();
        ensure_room(self.row_len)?;
        let mut row = vec![0u8; self.row_len];
        for i in 0..self.meta.nobs.min(255) {
            self.source.read_at(self.sections.data + i * self.row_len as u64, &mut row)?;
            for &c in &cols {
                let cell: [u8; 8] = row[self.offsets[c]..self.offsets[c] + 8].try_into().unwrap();
                let (three, two) = (found(self, &cell, 3), found(self, &cell, 2));
                if decide(self, three, two) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Every value label set in the file, in file order.
    pub fn value_labels(&mut self) -> Result<Vec<ValueLabelSet>> {
        let (start, end) = self.sections.value_labels;
        let section = read_vec(&mut self.source, start, end - start)?;
        // Each label costs at most its 8 bytes of offset and value, as a
        // `ValueLabel`, and its text decoded (three times its bytes).
        ensure_room(section.len().saturating_mul(8))?;
        let sets = self.label_sets(&section, start, self.layout.name_len);
        // Release 108 tables name their set in 9 bytes, as pandas,
        // readstata13 and ReadStat (writer, and reader since dev 69d8f91)
        // have it. Released ReadStat read 33, so a file written to match
        // that is read too.
        let mut sets = match sets {
            Err(e) if self.layout.release == 108 => self.label_sets(&section, start, 33).map_err(|_| e)?,
            sets => sets?,
        };
        // A variable with no value labels names the set "", so a set of
        // that name would label every such variable. It labels none.
        sets.retain(|s| !s.name.is_empty());
        Ok(sets)
    }

    /// The value label sets in `section` (which starts at byte `start`),
    /// with set names `name_len` bytes long.
    fn label_sets(&self, section: &[u8], start: u64, name_len: usize) -> Result<Vec<ValueLabelSet>> {
        let mut c = Cursor::new(section, start, self.meta.byte_order);
        let enc = self.meta.encoding;
        let release = self.layout.release;
        let mut sets = Vec::new();
        while c.remaining() > 0 {
            if release <= 105 {
                sets.push(self.old_label_set(&mut c)?);
                continue;
            }
            if release >= 117 {
                c.tag("<lbl>")?;
            }
            let at = c.offset();
            let len = usize::try_from(c.i32()?).map_err(|_| Error::at(at, "negative value label table length"))?;
            let name = text(c.bytes(name_len)?, enc);
            c.skip(3)?;
            let table = c.bytes(len)?;
            sets.push(ValueLabelSet { name, labels: self.label_table(table, c.offset() - len as u64)? });
            if release >= 117 {
                c.tag("</lbl>")?;
            }
        }
        Ok(sets)
    }

    /// The layout of releases 105 and earlier: a count, a name, then the
    /// values (i16) and 8-byte texts.
    fn old_label_set(&self, c: &mut Cursor) -> Result<ValueLabelSet> {
        let n = c.u16()? as usize;
        let name = text(c.bytes(9)?, self.meta.encoding);
        c.skip(1)?;
        let values: Vec<i16> = (0..n).map(|_| c.i16()).collect::<Result<_>>()?;
        let mut labels = Vec::with_capacity(n);
        for v in values {
            labels.push(ValueLabel { value: v as f64, missing: 0, text: text(c.bytes(8)?, self.meta.label_encoding) });
        }
        Ok(ValueLabelSet { name, labels })
    }

    /// The modern (108+) table: count, text length, text offsets, values, text.
    fn label_table(&self, table: &[u8], base: u64) -> Result<Vec<ValueLabel>> {
        let mut c = Cursor::new(table, base, self.meta.byte_order);
        let n = c.i32()?;
        let text_len = c.i32()?;
        let (Ok(n), Ok(text_len)) = (usize::try_from(n), usize::try_from(text_len)) else {
            return Err(Error::at(base, "negative count in a value label table"));
        };
        if n.checked_mul(8).and_then(|x| x.checked_add(8 + text_len)) != Some(table.len()) {
            return Err(Error::at(base, "value label table size does not add up"));
        }
        let offs: Vec<i32> = (0..n).map(|_| c.i32()).collect::<Result<_>>()?;
        let vals: Vec<i32> = (0..n).map(|_| c.i32()).collect::<Result<_>>()?;
        let txt = c.bytes(text_len)?;
        let mut labels = Vec::with_capacity(n);
        // Offsets may point into one another's text, so each label could
        // be the whole pool: n copies of it. Labels may share text, but
        // together they take no more bytes than the table, so the text
        // read (and scanned for its NUL) stays in proportion to the file.
        let mut room = table.len();
        for (off, val) in offs.into_iter().zip(vals) {
            let Some(rest) = usize::try_from(off).ok().and_then(|o| txt.get(o..)) else {
                return Err(Error::at(base, "value label text offset out of range"));
            };
            let rest = &rest[..rest.len().min(room + 1)];
            // A label ends at a NUL. Only an offset at the pool's end may
            // go without one: that label is empty.
            let len = match rest.iter().position(|&b| b == 0) {
                Some(len) => len,
                None if rest.is_empty() => 0,
                None => return Err(Error::at(base, "value label text does not end")),
            };
            if len > room {
                return Err(Error::at(base, "value label texts are longer than their table"));
            }
            room -= len;
            // Before 113 only the type's maximum is missing, as in `decode`.
            let first = if self.layout.extended_missing { missing::LONG_MISSING } else { i32::MAX };
            let code = int_code(val as i64, first as i64, self.layout.extended_missing);
            // No writer labels `.`: a damaged table that does labels
            // nothing, so the npm and R packages agree (ADR 0061).
            if code == missing::SYSTEM {
                continue;
            }
            labels.push(ValueLabel {
                value: if code == 0 { val as f64 } else { f64::NAN },
                missing: code,
                text: text(rest, self.meta.label_encoding),
            });
        }
        Ok(labels)
    }

    /// Every characteristic, in file order. Notes are among them.
    pub fn characteristics(&mut self) -> Result<Vec<Characteristic>> {
        let (start, end) = self.sections.characteristics;
        let section = read_vec(&mut self.source, start, end - start)?;
        ensure_room(section.len().saturating_mul(4))?;
        let mut c = Cursor::new(&section, start, self.meta.byte_order);
        let name_len = self.layout.name_len;
        let enc = self.meta.encoding;
        let release = self.layout.release;
        let mut out = Vec::new();
        while c.remaining() > 0 {
            let len = if release >= 117 {
                c.tag("<ch>")?;
                c.u32()? as usize
            } else {
                // Records of (type, length, body); type 1 is a characteristic.
                let kind = c.u8()?;
                let len = if release >= 110 { c.i32()? as usize } else { c.i16()? as usize };
                if kind != 1 {
                    c.skip(len)?;
                    continue;
                }
                len
            };
            let at = c.offset();
            let body = c.bytes(len)?;
            if len < 2 * name_len {
                return Err(Error::at(at, "characteristic too short"));
            }
            out.push(Characteristic {
                variable: text(&body[..name_len], enc),
                name: text(&body[name_len..2 * name_len], enc),
                value: text(&body[2 * name_len..], enc),
            });
            if release >= 117 {
                c.tag("</ch>")?;
            }
        }
        Ok(out)
    }

    /// The dataset's notes in order: the `_dta` characteristics `note1`,
    /// `note2`, ... (`note0` holds their count and is not a note). A
    /// note's number has no leading zero and may be of any length.
    pub fn notes(&mut self) -> Result<Vec<String>> {
        let mut notes: Vec<(String, String)> = self
            .characteristics()?
            .into_iter()
            .filter(|ch| ch.variable == "_dta" && is_note(&ch.name))
            .map(|ch| (ch.name, ch.value))
            .collect();
        // Numbers without leading zeros sort as numbers by length, then text.
        notes.sort_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        Ok(notes.into_iter().map(|(_, v)| v).collect())
    }
}

/// Whether a `_dta` characteristic's name is a note's: `note` and a
/// number from 1, without a leading zero.
fn is_note(name: &str) -> bool {
    name.strip_prefix("note").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty() && !n.starts_with('0'))
}

/// What decoding a cell needs to know about the file.
#[derive(Clone, Copy)]
struct Decoder {
    big: bool,
    extended: bool,
    /// Releases 105 and earlier also wrote 2^333 for a missing double.
    old_double_missing: bool,
    encoding: Encoding,
}

impl Decoder {
    fn decode(&self, storage: StorageType, cells: &Cells, out: &mut Column) {
        let big = self.big;
        let ext = self.extended;
        // Before 113 each integer type's single missing value is its maximum.
        let (byte_first, int_first, long_first) = if ext {
            (missing::BYTE_MISSING as i64, missing::INT_MISSING as i64, missing::LONG_MISSING as i64)
        } else {
            (i8::MAX as i64, i16::MAX as i64, i32::MAX as i64)
        };
        match (storage, out) {
            (StorageType::Str(w), Column::Strings { bytes, ends, .. }) => {
                let enc = self.encoding;
                for b in cells.iter(w as usize) {
                    enc.decode_into(until_nul(b), bytes);
                    ends.push(bytes.len());
                }
            }
            (storage, Column::Numbers { values, missing }) => {
                match storage {
                    StorageType::Byte => numbers(cells, 1, values, missing, |b| {
                        let v = b[0] as i8 as i64;
                        (v as f64, int_code(v, byte_first, ext))
                    }),
                    StorageType::Int => numbers(cells, 2, values, missing, |b| {
                        let a = [b[0], b[1]];
                        let v = if big { i16::from_be_bytes(a) } else { i16::from_le_bytes(a) } as i64;
                        (v as f64, int_code(v, int_first, ext))
                    }),
                    StorageType::Long => numbers(cells, 4, values, missing, |b| {
                        let a = [b[0], b[1], b[2], b[3]];
                        let v = if big { i32::from_be_bytes(a) } else { i32::from_le_bytes(a) } as i64;
                        (v as f64, int_code(v, long_first, ext))
                    }),
                    StorageType::Float => numbers(cells, 4, values, missing, |b| {
                        let a = [b[0], b[1], b[2], b[3]];
                        let bits = if big { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) };
                        (f32::from_bits(bits) as f64, float_code(bits, ext))
                    }),
                    StorageType::Double => {
                        // Releases 105 and earlier also wrote 2^333 for missing.
                        let old_missing = self.old_double_missing.then_some(OLD_DOUBLE_MISSING);
                        numbers(cells, 8, values, missing, |b| {
                            let a: [u8; 8] = b.try_into().unwrap_or_default();
                            let bits = if big { u64::from_be_bytes(a) } else { u64::from_le_bytes(a) };
                            let code = if Some(bits) == old_missing { missing::SYSTEM } else { double_code(bits, ext) };
                            (f64::from_bits(bits), code)
                        })
                    }
                    StorageType::Str(_) | StorageType::StrL => {}
                }
            }
            _ => {}
        }
    }
}

/// The caller's handler of a chunk's columns (see [`Reader::read_chunks_with`]).
type Rest<'f> = dyn FnMut(usize, &[Column], &[bool], usize) -> Result<()> + 'f;

/// A read shared out to workers, chunk by chunk (see
/// [`Reader::read_chunks_with`]).
struct ParallelRead<'r> {
    src: &'r dyn SharedSource,
    decoder: Decoder,
    /// Where the first row read starts.
    data: u64,
    row_len: usize,
    /// Each selected column's offset in the row and storage type.
    offsets: Vec<usize>,
    storage: Vec<StorageType>,
    count: usize,
    rows_per_chunk: usize,
    threads: usize,
    panic_on: Option<usize>,
    delay: Option<(usize, u64)>,
}

/// A chunk's buffers, reused from chunk to chunk.
struct ChunkBuf {
    raw: Vec<u8>,
    columns: Vec<Column>,
    taken: Vec<bool>,
}

/// A chunk a worker has finished: its columns, and where `each` or the
/// read failed.
struct Finished {
    buf: ChunkBuf,
    upto: usize,
    error: Option<Error>,
}

#[derive(Default)]
struct ReadState {
    /// The next chunk to take, and how many the caller has used.
    next: usize,
    used: usize,
    finished: BTreeMap<usize, Finished>,
    free: Vec<ChunkBuf>,
    stop: bool,
}

#[derive(Default)]
struct ReadShared {
    state: Mutex<ReadState>,
    /// Workers wait here for room in the window.
    room: Condvar,
    /// The caller waits here for the next chunk.
    arrived: Condvar,
}

impl ReadShared {
    fn lock(&self) -> MutexGuard<'_, ReadState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Stops the workers when dropped, so an early return or a panic on the
/// caller never leaves them waiting.
struct StopReadOnDrop<'s>(&'s ReadShared);

impl Drop for StopReadOnDrop<'_> {
    fn drop(&mut self) {
        self.0.lock().stop = true;
        self.0.room.notify_all();
        self.0.arrived.notify_all();
    }
}

impl ParallelRead<'_> {
    fn chunks(&self) -> usize {
        self.count.div_ceil(self.rows_per_chunk)
    }

    fn new_buf(&self) -> ChunkBuf {
        let rows = self.rows_per_chunk.min(self.count);
        let columns = self
            .storage
            .iter()
            .map(|t| match t {
                StorageType::Str(w) => {
                    // Room for the most a chunk can decode to, so the
                    // buffer never grows past the chunk size.
                    Column::Strings { bytes: Vec::with_capacity(3 * *w as usize * rows), ends: Vec::with_capacity(rows), binary: Vec::new(), ids: Vec::new() }
                }
                _ => Column::Numbers { values: Vec::with_capacity(rows), missing: Vec::with_capacity(rows) },
            })
            .collect();
        ChunkBuf { raw: Vec::with_capacity(rows * self.row_len), columns, taken: vec![false; self.storage.len()] }
    }

    /// Read and decode chunk `n` into `buf`, and hand its columns to `each`.
    fn process(&self, n: usize, mut buf: ChunkBuf, each: &(dyn Fn(usize, usize, &Column) -> Result<bool> + Sync)) -> Finished {
        if let Some((_, ms)) = self.delay.filter(|&(chunk, _)| chunk == n) {
            std::thread::sleep(Duration::from_millis(ms));
        }
        if self.panic_on == Some(n) {
            panic!("test panic on chunk {n}");
        }
        let first = n * self.rows_per_chunk;
        let rows = self.rows_per_chunk.min(self.count - first);
        buf.raw.resize(rows * self.row_len, 0);
        buf.taken.fill(false);
        if let Err(e) = self.src.read_at_shared(self.data + (first * self.row_len) as u64, &mut buf.raw) {
            return Finished { buf, upto: 0, error: Some(e) };
        }
        for ((column, &offset), &storage) in buf.columns.iter_mut().zip(&self.offsets).zip(&self.storage) {
            column.clear();
            self.decoder.decode(storage, &Cells { rows: &buf.raw, row_len: self.row_len, offset }, column);
        }
        for (k, column) in buf.columns.iter().enumerate() {
            match each(k, first, column) {
                Ok(taken) => buf.taken[k] = taken,
                Err(e) => return Finished { upto: k, error: Some(e), buf },
            }
        }
        Finished { upto: buf.columns.len(), error: None, buf }
    }

    /// A worker: take chunks while there are any and room in the window.
    fn work(&self, shared: &ReadShared, each: &(dyn Fn(usize, usize, &Column) -> Result<bool> + Sync)) {
        let window = self.threads + 2;
        loop {
            let (n, buf) = {
                let mut st = shared.lock();
                loop {
                    if st.stop || st.next >= self.chunks() {
                        return;
                    }
                    if st.next < st.used + window {
                        break;
                    }
                    st = shared.room.wait(st).unwrap_or_else(PoisonError::into_inner);
                }
                let n = st.next;
                st.next += 1;
                (n, st.free.pop())
            };
            let buf = buf.unwrap_or_else(|| self.new_buf());
            let finished = catch_unwind(AssertUnwindSafe(|| self.process(n, buf, each))).unwrap_or_else(|p| Finished {
                buf: self.new_buf(),
                upto: 0,
                error: Some(Error::new(format!("a reader thread failed: {}", panic_message(&*p))).of(ErrorKind::Internal)),
            });
            shared.lock().finished.insert(n, finished);
            shared.arrived.notify_one();
        }
    }

    fn run(
        &self,
        each: &(dyn Fn(usize, usize, &Column) -> Result<bool> + Sync),
        rest: &mut Rest,
        poll: &mut dyn FnMut() -> Result<()>,
    ) -> Result<()> {
        let shared = ReadShared::default();
        std::thread::scope(|scope| {
            let _guard = StopReadOnDrop(&shared);
            let workers = (0..self.threads)
                .filter_map(|_| std::thread::Builder::new().spawn_scoped(scope, || self.work(&shared, each)).ok())
                .count();
            for n in 0..self.chunks() {
                let finished = if workers == 0 {
                    // No thread could start: read on this one.
                    self.process(n, shared.lock().free.pop().unwrap_or_else(|| self.new_buf()), each)
                } else {
                    let mut st = shared.lock();
                    loop {
                        if let Some(f) = st.finished.remove(&n) {
                            break f;
                        }
                        let (next, timeout) = shared
                            .arrived
                            .wait_timeout(st, Duration::from_millis(100))
                            .unwrap_or_else(PoisonError::into_inner);
                        st = next;
                        if timeout.timed_out() {
                            drop(st);
                            poll()?;
                            st = shared.lock();
                        }
                    }
                };
                poll()?;
                let Finished { buf, upto, error } = finished;
                let result = rest(n * self.rows_per_chunk, &buf.columns, &buf.taken, upto);
                {
                    let mut st = shared.lock();
                    st.used += 1;
                    st.free.push(buf);
                }
                shared.room.notify_one();
                result?;
                if let Some(e) = error {
                    return Err(e);
                }
            }
            Ok(())
        })
    }
}

/// The first `cap` bytes of a value whose stored bytes are `raw` (all
/// of it if no longer), cut on a whole character (plan 0008 M5).
fn preview_cut(raw: &[u8], cap: usize, enc: Encoding) -> &[u8] {
    if raw.len() <= cap {
        raw
    } else {
        back_up(&raw[..cap], enc)
    }
}

/// A cut-off value's bytes, less a UTF-8 character the cut split: one
/// that starts with a lead byte and has fewer continuation bytes after it
/// than it needs. Invalid bytes are kept, to decode as a full read
/// decodes them, so the cut decodes to a prefix of the whole value.
/// Single-byte encodings never split a character. `Auto` decides a
/// word's encoding from the whole word, so the cut word keeps only its
/// ASCII start, which every reading decodes alike.
fn back_up(cut: &[u8], enc: Encoding) -> &[u8] {
    if enc == Encoding::Auto {
        let start = cut.iter().rposition(|b| b.is_ascii() && !b.is_ascii_alphanumeric()).map_or(0, |i| i + 1);
        return match cut[start..].iter().position(|b| !b.is_ascii()) {
            Some(i) => &cut[..start + i],
            None => cut,
        };
    }
    if enc != Encoding::Utf8 {
        return cut;
    }
    for back in 1..=cut.len().min(3) {
        let at = cut.len() - back;
        let b = cut[at];
        if b & 0xC0 == 0x80 {
            continue;
        }
        let needs = match b {
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => return cut,
        };
        // The second byte's range depends on the lead (no overlong forms,
        // surrogates or code points past U+10FFFF); a sequence already
        // invalid is kept, to decode as a full read decodes it.
        let second = match b {
            0xE0 => 0xA0..=0xBF,
            0xED => 0x80..=0x9F,
            0xF0 => 0x90..=0xBF,
            0xF4 => 0x80..=0x8F,
            _ => 0x80..=0xBF,
        };
        if back > 1 && !second.contains(&cut[at + 1]) {
            return cut;
        }
        return if back < needs { &cut[..at] } else { cut };
    }
    cut
}

/// Append the numbers in `cells` (each `width` bytes, decoded by `f` to a
/// value and missing code) to `values` and `missing`; a missing value's
/// value is NaN.
#[inline]
fn numbers(cells: &Cells, width: usize, values: &mut Vec<f64>, missing: &mut Vec<u8>, f: impl Fn(&[u8]) -> (f64, u8)) {
    let n = cells.rows.len() / cells.row_len.max(1);
    let start = values.len();
    values.resize(start + n, 0.0);
    missing.resize(start + n, 0);
    for ((b, v), m) in cells.iter(width).zip(&mut values[start..]).zip(&mut missing[start..]) {
        let (x, code) = f(b);
        *v = if code == 0 { x } else { f64::NAN };
        *m = code;
    }
}

/// One variable's cells in a run of rows.
struct Cells<'a> {
    rows: &'a [u8],
    row_len: usize,
    offset: usize,
}

impl<'a> Cells<'a> {
    fn iter(&self, width: usize) -> impl Iterator<Item = &'a [u8]> + 'a {
        let offset = self.offset;
        self.rows.chunks_exact(self.row_len).map(move |row| &row[offset..offset + width])
    }
}
