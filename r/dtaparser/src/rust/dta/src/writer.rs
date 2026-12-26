//! Writes release 118, little-endian, in one front-to-back pass.
//!
//! A first pass over the data checks every value fits its storage type
//! and sizes string variables and strLs. With every section's size then
//! known, the map is written up front with its final offsets, and the
//! rows are built into a buffer of about 8 MiB at a time, a slab of rows
//! at a time and column by column within it. Nothing holds a second copy
//! of the data.

use std::cmp::Reverse;
use std::collections::{hash_map::Entry, BinaryHeap, HashMap, HashSet};
use std::io::Write;

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::error::{Error, ErrorKind, Result};
use crate::threads::panic_message;
use crate::missing::{self, DOUBLE_MISSING, FLOAT_MISSING, LONG_MISSING};
use crate::reader::{Characteristic, ValueLabelSet};
use crate::types::StorageType;

/// One variable's values, read by row as the writer needs them.
pub enum Values<'a> {
    /// Values and missing codes a block of rows at a time: called with
    /// the block's first row and buffers of the block's length (at most
    /// [`BLOCK`] rows), it fills each row's value and missing code (0, or
    /// 1 to 27 for `.` to `.z`). See [`Values::numbers_by_row`].
    Numbers(Box<FillNumbers<'a>>),
    /// UTF-8 text.
    Strings(Box<dyn Fn(usize) -> &'a [u8] + 'a>),
    /// strLs, each UTF-8 text or, where the flag is true, binary bytes.
    StrLs(Box<dyn Fn(usize) -> (&'a [u8], bool) + 'a>),
}

/// A [`Values::Numbers`] fill: first row, values, missing codes.
pub type FillNumbers<'a> = dyn Fn(usize, &mut [f64], &mut [u8]) + Sync + 'a;

/// The most rows a [`Values::Numbers`] fill is asked for at once.
pub const BLOCK: usize = 1024;

impl<'a> Values<'a> {
    /// Numbers given a row at a time: `get(row)` is the row's value and
    /// missing code. `get` is inlined into the block loop, so this costs
    /// one dynamic call per block, not per row.
    pub fn numbers_by_row(get: impl Fn(usize) -> (f64, u8) + Sync + 'a) -> Self {
        Values::Numbers(Box::new(move |first, values, codes| {
            for (i, (v, c)) in values.iter_mut().zip(codes.iter_mut()).enumerate() {
                (*v, *c) = get(first + i);
            }
        }))
    }

    /// A string row's bytes and whether they are binary.
    fn string(&self, row: usize) -> (&'a [u8], bool) {
        match self {
            Values::Strings(get) => (get(row), false),
            Values::StrLs(get) => get(row),
            Values::Numbers(_) => (&[], false),
        }
    }
}

pub struct WriteVariable<'a> {
    pub name: String,
    /// The storage type of a numeric variable. String variables are
    /// sized by the writer: strN for the longest value up to 2045 bytes,
    /// strL beyond that or for [`Values::StrLs`].
    pub storage: StorageType,
    /// Display format; empty for the default of the storage type.
    pub format: String,
    pub label: String,
    /// Name of the value label set to attach; empty for none.
    pub value_labels: String,
    pub values: Values<'a>,
}

pub struct Dataset<'a> {
    pub nobs: usize,
    pub label: String,
    /// Such as `28 Oct 2026 14:38`, or empty.
    pub timestamp: String,
    pub variables: Vec<WriteVariable<'a>>,
    pub value_labels: Vec<ValueLabelSet>,
    /// Notes are the `_dta` characteristics `note0` (their count) and
    /// `note1`, `note2`, ...
    pub characteristics: Vec<Characteristic>,
    /// Indices of the variables the data is sorted by. Only the leading
    /// keys the rows follow are written.
    pub sort_order: Vec<usize>,
}

const NAME_LEN: usize = 129;
const FORMAT_LEN: usize = 57;
const VAR_LABEL_LEN: usize = 321;
const STRN_MAX: usize = 2045;

/// How to write. The defaults suit every caller; the hidden fields are
/// for tests.
#[derive(Debug, Clone, Copy)]
pub struct WriteOptions {
    /// Worker threads: 0 for the default (see [`crate::threads`]), 1 to
    /// write on the calling thread alone.
    pub threads: usize,
    /// Writes of fewer bytes of numbers than this stay on one thread.
    #[doc(hidden)]
    pub parallel_bytes: usize,
    /// Test only: a worker panics on this slab.
    #[doc(hidden)]
    pub panic_on_slab: Option<usize>,
    /// Rows are built this many bytes at a time (at least one row).
    #[doc(hidden)]
    pub block_bytes: usize,
    /// Within a block, rows are filled column by column this many bytes
    /// at a time (at least one row), so a slab stays in cache.
    #[doc(hidden)]
    pub slab_bytes: usize,
}

impl Default for WriteOptions {
    /// With `DTA_TEST_SMALL_CHUNKS=1` in the environment, blocks and
    /// slabs are tiny and every write may go parallel (see [`Options`]).
    ///
    /// [`Options`]: crate::Options
    fn default() -> Self {
        let small = crate::threads::small_for_tests();
        WriteOptions {
            threads: 0,
            parallel_bytes: if small { 0 } else { 16 << 20 },
            block_bytes: if small { 4096 } else { 8 << 20 },
            slab_bytes: if small { 512 } else { 256 << 10 },
            panic_on_slab: None,
        }
    }
}

/// Write `data` as release 118.
pub fn write(data: &Dataset, out: impl Write) -> Result<()> {
    write_with(data, out, &WriteOptions::default())
}

/// [`write`] with options.
pub fn write_with(data: &Dataset, out: impl Write, options: &WriteOptions) -> Result<()> {
    let mut out = std::io::BufWriter::with_capacity(1 << 16, out);
    // Parallel only for enough numbers to share out.
    let numeric_bytes: usize = data
        .variables
        .iter()
        .filter(|v| matches!(v.values, Values::Numbers(_)))
        .map(|v| v.storage.width())
        .sum::<usize>()
        .saturating_mul(data.nobs);
    let threads = if numeric_bytes >= options.parallel_bytes { crate::threads::resolve(options.threads) } else { 1 };
    let mut plan = Plan::new(data, threads)?;
    plan.write(data, &mut out, options, threads)?;
    out.flush()?;
    Ok(())
}

/// How many of the sort keys, from the first, the rows are sorted by.
/// A sort order kept from a file whose rows were then reordered would
/// tell readers the data is sorted when it is not, so it ends at the
/// first key whose order a pair of rows breaks. Numbers come before `.`,
/// then `.a` to `.z`, compared as stored (a float rounded); strings sort
/// by their bytes.
fn sorted_keys(data: &Dataset) -> usize {
    let keys = &data.sort_order;
    let mut limit = keys.len();
    if data.nobs < 2 {
        return limit;
    }
    let mut values = vec![[0f64; BLOCK]; limit];
    let mut codes = vec![[0u8; BLOCK]; limit];
    // Blocks of rows that overlap by one, so each pair of neighbours
    // falls in one block.
    let mut first = 0;
    while limit > 0 && first + 1 < data.nobs {
        let n = BLOCK.min(data.nobs - first);
        for j in 0..limit {
            if let Values::Numbers(fill) = &data.variables[keys[j]].values {
                fill(first, &mut values[j][..n], &mut codes[j][..n]);
            }
        }
        for i in 1..n {
            for j in 0..limit {
                let order = match &data.variables[keys[j]].values {
                    Values::Numbers(_) => match (codes[j][i - 1], codes[j][i]) {
                        (0, 0) if data.variables[keys[j]].storage == StorageType::Float => {
                            (values[j][i - 1] as f32).partial_cmp(&(values[j][i] as f32)).unwrap_or(std::cmp::Ordering::Equal)
                        }
                        (0, 0) => values[j][i - 1].partial_cmp(&values[j][i]).unwrap_or(std::cmp::Ordering::Equal),
                        (a, b) => a.cmp(&b),
                    },
                    v => v.string(first + i - 1).0.cmp(v.string(first + i).0),
                };
                match order {
                    std::cmp::Ordering::Less => break,
                    std::cmp::Ordering::Equal => continue,
                    std::cmp::Ordering::Greater => {
                        limit = j;
                        break;
                    }
                }
            }
        }
        first += n - 1;
    }
    limit
}

/// A strL's bytes and whether they are binary.
type StrlText<'a> = (&'a [u8], bool);

/// What the first pass learns.
struct Plan<'a> {
    types: Vec<StorageType>,
    row_len: usize,
    strl_bytes: u64,
    /// For each strL variable (empty for others), the first row holding
    /// each distinct text: identical texts share one strL entry. Keys
    /// borrow the caller's data, so this costs a table entry per
    /// distinct text and nothing per row. The table hashes with std's
    /// random keys: texts can be chosen so that a fixed hash gives them
    /// one value, and each would then be compared with all the others.
    strl_first: Vec<HashMap<StrlText<'a>, usize>>,
    /// For each strL variable, the rows whose text is written to the
    /// strL section (the first of each distinct text), in order.
    strl_rows: Vec<Vec<usize>>,
    /// For each strL variable (None for others), the texts seen last.
    recent: Vec<Option<RecentTexts>>,
    value_labels: Vec<u8>,
    characteristics: Vec<u8>,
    /// How many of the sort keys the rows follow (see `sorted_keys`).
    sorted: usize,
}

impl<'a> Plan<'a> {
    /// Check `data` and size its strings. Numeric columns are checked by
    /// `threads` threads (the caller among them) while the caller checks
    /// the string columns. The error returned is the one a check of each
    /// variable in turn (its metadata, then its values in row order)
    /// would meet first.
    fn new(data: &Dataset<'a>, threads: usize) -> Result<Plan<'a>> {
        let k = data.variables.len();
        if k > 32767 {
            return Err(Error::invalid(format!("release 118 holds at most 32,767 variables, not {k}")));
        }
        check_text("the data label", &data.label, 80, 320)?;
        // Two variables of one name would put one's data, labels and
        // characteristics under the other wherever a reader looks a name
        // up. Names differing in case are distinct, as in Stata.
        let mut names: HashSet<&str> = HashSet::with_capacity(k);
        if let Some(v) = data.variables.iter().find(|v| !names.insert(v.name.as_str())) {
            return Err(Error::invalid(format!("two variables are named {}", v.name)));
        }
        if data.sort_order.iter().any(|&s| s >= k) {
            return Err(Error::invalid("the sort order names a variable that does not exist"));
        }
        // The list has room for each variable once and its terminator:
        // a repeat would push the terminator out and cut the order short.
        let mut sorted = HashSet::with_capacity(data.sort_order.len());
        if let Some(&s) = data.sort_order.iter().find(|&&s| !sorted.insert(s)) {
            return Err(Error::invalid(format!("the sort order names {} twice", data.variables[s].name)));
        }
        let mut errors: Vec<Option<Error>> = data.variables.iter().map(|v| check_metadata(v).err()).collect();
        // What workers may see of each numeric column: no string closure,
        // which need not be Sync.
        let numeric: Vec<(usize, &FillNumbers, &str, StorageType)> = data
            .variables
            .iter()
            .enumerate()
            .filter_map(|(i, v)| match &v.values {
                Values::Numbers(fill) if errors[i].is_none() => Some((i, &**fill, v.name.as_str(), v.storage)),
                _ => None,
            })
            .collect();
        let nobs = data.nobs;
        let mut strings: Vec<Option<StringPlan<'a>>> = (0..k).map(|_| None).collect();
        let next = AtomicUsize::new(0);
        // Take numeric columns until none is left; each result is
        // (variable, its first error).
        let check_next = || {
            let mut found = Vec::new();
            loop {
                let j = next.fetch_add(1, Ordering::Relaxed);
                let Some(&(i, fill, name, storage)) = numeric.get(j) else { return found };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check_numbers(name, storage, fill, nobs)))
                    .unwrap_or_else(|p| Err(Error::new(format!("{name}: {}", panic_message(&*p))).of(ErrorKind::Internal)));
                if let Err(e) = result {
                    found.push((i, e));
                }
            }
        };
        let numeric_errors = std::thread::scope(|scope| {
            let workers: Vec<_> = (1..threads)
                .filter(|_| numeric.len() > 1)
                .filter_map(|_| std::thread::Builder::new().spawn_scoped(scope, check_next).ok())
                .collect();
            let mut spare = RecentTexts::SPARE;
            for (i, v) in data.variables.iter().enumerate() {
                if errors[i].is_none() && !matches!(v.values, Values::Numbers(_)) {
                    match plan_strings(i, v, data.nobs, &mut spare) {
                        Ok(plan) => strings[i] = Some(plan),
                        Err(e) => errors[i] = Some(e),
                    }
                }
            }
            let mut found = check_next();
            for w in workers {
                // check_next catches panics, so a worker returns.
                found.extend(w.join().unwrap_or_default());
            }
            found
        });
        for (i, e) in numeric_errors {
            errors[i] = Some(e);
        }
        if let Some(e) = errors.into_iter().flatten().next() {
            return Err(e);
        }
        let mut types = Vec::with_capacity(k);
        let mut strl_bytes = 0u64;
        let mut strl_first = Vec::with_capacity(k);
        let mut strl_rows = Vec::with_capacity(k);
        let mut recent = Vec::with_capacity(k);
        for (v, plan) in data.variables.iter().zip(strings) {
            match plan {
                Some(p) => {
                    types.push(p.storage);
                    strl_bytes += p.strl_bytes;
                    strl_first.push(p.strl_first);
                    strl_rows.push(p.strl_rows);
                    recent.push(p.recent);
                }
                None => {
                    types.push(v.storage);
                    strl_first.push(HashMap::default());
                    strl_rows.push(Vec::new());
                    recent.push(None);
                }
            }
        }
        let row_len = types.iter().map(|t| t.width()).sum();
        Ok(Plan {
            types,
            row_len,
            strl_bytes,
            strl_first,
            strl_rows,
            recent,
            value_labels: value_labels(&data.value_labels)?,
            characteristics: characteristics(&data.characteristics)?,
            sorted: sorted_keys(data),
        })
    }

    fn write(&mut self, data: &Dataset, out: &mut impl Write, options: &WriteOptions, threads: usize) -> Result<()> {
        let k = data.variables.len();
        let nobs = data.nobs as u64;

        let mut head = Vec::new();
        head.extend_from_slice(b"<stata_dta><header><release>118</release><byteorder>LSF</byteorder><K>");
        head.extend_from_slice(&(k as u16).to_le_bytes());
        head.extend_from_slice(b"</K><N>");
        head.extend_from_slice(&nobs.to_le_bytes());
        head.extend_from_slice(b"</N><label>");
        head.extend_from_slice(&(data.label.len() as u16).to_le_bytes());
        head.extend_from_slice(data.label.as_bytes());
        head.extend_from_slice(b"</label><timestamp>");
        let stamp = data.timestamp.as_bytes();
        if stamp.len() > 255 || stamp.contains(&0) {
            return Err(Error::invalid("the timestamp is too long or has a NUL"));
        }
        head.push(stamp.len() as u8);
        head.extend_from_slice(stamp);
        head.extend_from_slice(b"</timestamp></header>");

        // Section offsets, in the order the map lists them.
        let k64 = k as u64;
        let map_at = head.len() as u64;
        let types_at = map_at + 5 + 14 * 8 + 6;
        let names_at = types_at + 16 + 2 * k64 + 17;
        let sort_at = names_at + 10 + NAME_LEN as u64 * k64 + 11;
        let formats_at = sort_at + 10 + 2 * (k64 + 1) + 11;
        let vl_names_at = formats_at + 9 + FORMAT_LEN as u64 * k64 + 10;
        let labels_at = vl_names_at + 19 + NAME_LEN as u64 * k64 + 20;
        let chars_at = labels_at + 17 + VAR_LABEL_LEN as u64 * k64 + 18;
        let data_at = chars_at + 17 + self.characteristics.len() as u64 + 18;
        let strls_at = data_at + 6 + nobs * self.row_len as u64 + 7;
        let vl_at = strls_at + 7 + self.strl_bytes + 8;
        let end_tag_at = vl_at + 14 + self.value_labels.len() as u64 + 15;
        let end = end_tag_at + 12;

        head.extend_from_slice(b"<map>");
        for offset in [
            0, map_at, types_at, names_at, sort_at, formats_at, vl_names_at, labels_at, chars_at, data_at,
            strls_at, vl_at, end_tag_at, end,
        ] {
            head.extend_from_slice(&offset.to_le_bytes());
        }
        head.extend_from_slice(b"</map><variable_types>");
        for t in &self.types {
            head.extend_from_slice(&t.code_117().to_le_bytes());
        }
        head.extend_from_slice(b"</variable_types><varnames>");
        for v in &data.variables {
            field(&mut head, &v.name, NAME_LEN);
        }
        head.extend_from_slice(b"</varnames><sortlist>");
        for i in 0..=k {
            let entry = data.sort_order[..self.sorted].get(i).map_or(0, |&s| s as u16 + 1);
            head.extend_from_slice(&entry.to_le_bytes());
        }
        head.extend_from_slice(b"</sortlist><formats>");
        for (v, t) in data.variables.iter().zip(&self.types) {
            let format = if v.format.is_empty() { default_format(*t) } else { v.format.clone() };
            field(&mut head, &format, FORMAT_LEN);
        }
        head.extend_from_slice(b"</formats><value_label_names>");
        for v in &data.variables {
            field(&mut head, &v.value_labels, NAME_LEN);
        }
        head.extend_from_slice(b"</value_label_names><variable_labels>");
        for v in &data.variables {
            field(&mut head, &v.label, VAR_LABEL_LEN);
        }
        head.extend_from_slice(b"</variable_labels><characteristics>");
        head.extend_from_slice(&self.characteristics);
        head.extend_from_slice(b"</characteristics><data>");
        debug_assert_eq!(head.len() as u64, data_at + 6);
        out.write_all(&head)?;

        // Taken, so the tables are freed before the strLs are written.
        let recent = std::mem::take(&mut self.recent);
        self.write_rows(data, out, options, threads, recent)?;

        out.write_all(b"</data><strls>")?;
        self.write_strls(data, out)?;
        out.write_all(b"</strls><value_labels>")?;
        out.write_all(&self.value_labels)?;
        out.write_all(b"</value_labels></stata_dta>")?;
        Ok(())
    }

    fn write_rows(
        &self,
        data: &Dataset,
        out: &mut impl Write,
        options: &WriteOptions,
        threads: usize,
        mut recent: Vec<Option<RecentTexts>>,
    ) -> Result<()> {
        if self.row_len == 0 || data.nobs == 0 {
            return Ok(());
        }
        let block_rows = (options.block_bytes / self.row_len).max(1);
        let slab_rows = (options.slab_bytes / self.row_len).max(1);
        // A row longer than a block makes blocks of one row, past the
        // memory bound two blocks in flight would keep: write serially.
        if threads > 1 && self.row_len <= options.block_bytes && data.nobs > block_rows {
            return self.write_rows_parallel(data, out, options, threads, block_rows, slab_rows, &mut recent);
        }
        // Every byte of a row is written each time (values, string
        // padding, strL references), so the buffer is zeroed only once.
        let mut buf = vec![0u8; block_rows.min(data.nobs) * self.row_len];
        let mut scratch = Scratch::default();
        let numbers = Numbers::of(data, &self.types);
        let mut row = 0;
        while row < data.nobs {
            let n = block_rows.min(data.nobs - row);
            let block = &mut buf[..n * self.row_len];
            for (k, slab) in block.chunks_mut(slab_rows * self.row_len).enumerate() {
                let first = row + k * slab_rows;
                self.fill_strings(data, slab, first, &mut recent);
                fill_numbers(&numbers, slab, self.row_len, first, &mut scratch);
            }
            out.write_all(block)?;
            row += n;
        }
        Ok(())
    }

    /// `write_rows` with workers. Per block: the caller fills each
    /// slab's string cells and hands the slab over; workers fill the
    /// handed-over slabs' numeric cells; meanwhile the caller writes the
    /// previous block. A slab is written by the caller, then by one
    /// worker, never by both at once.
    #[allow(clippy::too_many_arguments)]
    fn write_rows_parallel(
        &self,
        data: &Dataset,
        out: &mut impl Write,
        options: &WriteOptions,
        threads: usize,
        block_rows: usize,
        slab_rows: usize,
        recent: &mut [Option<RecentTexts>],
    ) -> Result<()> {
        let row_len = self.row_len;
        let block_len = block_rows * row_len;
        let slab_len = slab_rows * row_len;
        let mut bufs = [vec![0u8; block_len], vec![0u8; block_len]];
        let shared = Shared::default();
        // Only the numeric fills cross to workers; they are Sync.
        let numbers = Numbers::of(data, &self.types);
        std::thread::scope(|scope| -> Result<()> {
            let guard = StopOnDrop(&shared);
            let workers = (0..threads)
                .filter_map(|_| {
                    std::thread::Builder::new()
                        .spawn_scoped(scope, || shared.work(&numbers, row_len, options.panic_on_slab))
                        .ok()
                })
                .count();
            if workers == 0 {
                drop(guard);
                return Err(Error::new("could not start a writer thread").of(ErrorKind::Internal));
            }
            let mut row = 0;
            let mut block_no = 0;
            let mut pending: Option<usize> = None;
            while row < data.nobs {
                let n = block_rows.min(data.nobs - row);
                let buf = &mut bufs[block_no % 2];
                let base = buf.as_mut_ptr();
                let slabs = n.div_ceil(slab_rows);
                shared.start(SlabSource { base: Pointer(base), first: row, slab_rows, slab_len, len: n * row_len }, slabs);
                for k in 0..slabs {
                    let start = k * slab_len;
                    let end = ((k + 1) * slab_len).min(n * row_len);
                    // SAFETY: slab k is not yet handed over, so no worker
                    // touches it, and slabs do not overlap.
                    let slab = unsafe { std::slice::from_raw_parts_mut(base.add(start), end - start) };
                    self.fill_strings(data, slab, row + k * slab_rows, recent);
                    shared.hand_over();
                }
                if let Some(len) = pending.take() {
                    out.write_all(&bufs[(block_no + 1) % 2][..len])?;
                }
                shared.wait_done()?;
                pending = Some(n * row_len);
                row += n;
                block_no += 1;
            }
            if let Some(len) = pending {
                out.write_all(&bufs[(block_no + 1) % 2][..len])?;
            }
            drop(guard);
            Ok(())
        })
    }

    /// The string and strL cells of the rows in `slab`, the first of
    /// which is row `first`.
    fn fill_strings(&self, data: &Dataset, slab: &mut [u8], first: usize, recent: &mut [Option<RecentTexts>]) {
        let row_len = self.row_len;
        let mut offset = 0;
        for (j, (v, t)) in data.variables.iter().zip(&self.types).enumerate() {
            match (&v.values, *t) {
                (Values::Numbers(_), _) => {}
                (values, StorageType::StrL) => {
                    // A reference to (variable, observation), 2 + 6 bytes.
                    let cache = recent[j].as_mut().expect("strL variables have a cache");
                    for (r, row) in slab.chunks_exact_mut(row_len).enumerate() {
                        let s = values.string(first + r);
                        let first_row = cache.get(s).unwrap_or_else(|slot| {
                            let f = self.strl_first[j][&s];
                            cache.put(slot, s, f);
                            f
                        });
                        let cell = &mut row[offset..offset + 8];
                        cell[..2].copy_from_slice(&(j as u16 + 1).to_le_bytes());
                        cell[2..].copy_from_slice(&(first_row as u64 + 1).to_le_bytes()[..6]);
                    }
                }
                (values, StorageType::Str(w)) => {
                    for (r, row) in slab.chunks_exact_mut(row_len).enumerate() {
                        let s = values.string(first + r).0;
                        let cell = &mut row[offset..offset + w as usize];
                        cell[..s.len()].copy_from_slice(s);
                        cell[s.len()..].fill(0);
                    }
                }
                _ => unreachable!("the plan gives strings a string type"),
            }
            offset += t.width();
        }
    }

    /// The strL entries in order of observation, then of variable, as
    /// every other writer orders them: haven 2.5.5 reads some strLs of a
    /// file ordered otherwise as empty strings. Each variable's rows are
    /// already in order, so a heap with one entry per strL variable
    /// merges them, and an entry is never written after a later row's.
    fn write_strls(&self, data: &Dataset, out: &mut impl Write) -> Result<()> {
        // (row, variable, position in that variable's rows), smallest first.
        let mut next: BinaryHeap<Reverse<(usize, usize, usize)>> = self
            .strl_rows
            .iter()
            .enumerate()
            .filter_map(|(j, rows)| rows.first().map(|&r| Reverse((r, j, 0))))
            .collect();
        while let Some(Reverse((r, j, k))) = next.pop() {
            if let Some(&after) = self.strl_rows[j].get(k + 1) {
                next.push(Reverse((after, j, k + 1)));
            }
            let (s, binary) = data.variables[j].values.string(r);
            let mut head = Vec::with_capacity(20);
            head.extend_from_slice(b"GSO");
            head.extend_from_slice(&(j as u32 + 1).to_le_bytes());
            head.extend_from_slice(&(r as u64 + 1).to_le_bytes());
            // Binary is stored as is; text ends with a NUL.
            head.push(if binary { 129 } else { 130 });
            head.extend_from_slice(&(s.len() as u32 + !binary as u32).to_le_bytes());
            out.write_all(&head)?;
            out.write_all(s)?;
            if !binary {
                out.write_all(&[0])?;
            }
        }
        Ok(())
    }
}

/// What the first pass learns about a string variable.
struct StringPlan<'a> {
    storage: StorageType,
    strl_bytes: u64,
    strl_first: HashMap<StrlText<'a>, usize>,
    strl_rows: Vec<usize>,
    /// The strL texts seen last (None for a strN variable).
    recent: Option<RecentTexts>,
}

/// The checks of variable `v` that need none of its values.
fn check_metadata(v: &WriteVariable) -> Result<()> {
    check_name(&v.name)?;
    check_text(&format!("the label of {}", v.name), &v.label, 80, VAR_LABEL_LEN - 1)?;
    if v.format.len() >= FORMAT_LEN || v.format.contains('\0') {
        return Err(Error::invalid(format!("the format of {} is too long or has a NUL", v.name)));
    }
    if !v.value_labels.is_empty() {
        check_name(&v.value_labels)?;
    }
    if matches!(v.values, Values::Numbers(_)) && !v.storage.is_numeric() {
        return Err(Error::invalid(format!("{} has numbers but storage {}", v.name, v.storage.name())));
    }
    Ok(())
}

/// Check the string variable `v`, the `i`th, and choose its storage type.
/// `spare` is what the variables' `RecentTexts` may still grow by.
fn plan_strings<'a>(i: usize, v: &WriteVariable<'a>, nobs: usize, spare: &mut usize) -> Result<StringPlan<'a>> {
    let values = &v.values;
    // Text must be UTF-8 without NULs: readers stop a string at a NUL.
    let check = |(s, binary): (&[u8], bool), row: usize| {
        if !binary && (s.contains(&0) || std::str::from_utf8(s).is_err()) {
            Err(Error::invalid(format!("{} row {} is not UTF-8 text without NULs", v.name, row + 1)))
        } else {
            Ok(())
        }
    };
    let longest = (0..nobs).map(|row| values.string(row).0.len()).max().unwrap_or(0);
    let strl = matches!(values, Values::StrLs(_)) || v.storage == StorageType::StrL;
    let mut plan = StringPlan { storage: StorageType::StrL, strl_bytes: 0, strl_first: HashMap::default(), strl_rows: Vec::new(), recent: None };
    if longest > STRN_MAX || strl {
        if nobs as u64 >= 1 << 48 || i + 1 >= 1 << 16 {
            return Err(Error::invalid("too many rows or variables for strLs in release 118"));
        }
        // Each distinct text is checked and counted once.
        let mut recent = RecentTexts::new();
        for row in 0..nobs {
            let s = values.string(row);
            let Err(slot) = recent.get(s) else { continue };
            let entry = match plan.strl_first.entry(s) {
                Entry::Occupied(e) => {
                    recent.put(slot, s, *e.get());
                    if e.key().0.as_ptr() == s.0.as_ptr() {
                        recent.missed(spare);
                    }
                    continue;
                }
                Entry::Vacant(e) => e,
            };
            check(s, row)?;
            // A strL's length (with a text strL's closing NUL) is 32-bit.
            if !fits_u32(s.0.len() + !s.1 as usize) {
                return Err(Error::invalid(format!("{} row {} is longer than a strL can hold (4 GiB)", v.name, row + 1)));
            }
            plan.strl_bytes += gso_len(s) as u64;
            plan.strl_rows.push(row);
            entry.insert(row);
            recent.put(slot, s, row);
        }
        plan.recent = Some(recent);
    } else {
        for row in 0..nobs {
            check(values.string(row), row)?;
        }
        plan.storage = StorageType::Str(longest.max(1) as u16);
    }
    Ok(plan)
}

/// Whether a length fits the format's 32-bit signed length fields.
fn fits_i32(n: usize) -> bool {
    i32::try_from(n).is_ok()
}

/// Whether a length fits the format's 32-bit unsigned length fields.
fn fits_u32(n: usize) -> bool {
    u32::try_from(n).is_ok()
}

/// Bytes a strL takes in the strL section.
fn gso_len((s, binary): (&[u8], bool)) -> usize {
    3 + 4 + 8 + 1 + 4 + s.len() + !binary as usize
}

/// The numeric columns, for workers: each one's fill, storage type and
/// offset in the row.
struct Numbers<'d, 'a>(Vec<(&'d FillNumbers<'a>, StorageType, usize)>);

impl<'d, 'a> Numbers<'d, 'a> {
    fn of(data: &'d Dataset<'a>, types: &[StorageType]) -> Self {
        let mut offset = 0;
        let mut out = Vec::new();
        for (v, &t) in data.variables.iter().zip(types) {
            if let Values::Numbers(fill) = &v.values {
                out.push((&**fill, t, offset));
            }
            offset += t.width();
        }
        Numbers(out)
    }
}

/// A block's buffer, seen by workers through a raw pointer.
#[derive(Clone, Copy)]
struct Pointer(*mut u8);

// SAFETY: workers write only the numeric cells of slabs handed to them,
// one worker per slab, while the caller does not touch those slabs.
unsafe impl Send for Pointer {}
unsafe impl Sync for Pointer {}

/// The block being built: where its slabs are and which rows they hold.
#[derive(Clone, Copy)]
struct SlabSource {
    base: Pointer,
    first: usize,
    slab_rows: usize,
    slab_len: usize,
    len: usize,
}

#[derive(Default)]
struct Shared {
    state: std::sync::Mutex<Progress>,
    /// Workers wait here for a slab.
    slab_ready: std::sync::Condvar,
    /// The caller waits here for the block to be finished.
    block_done: std::sync::Condvar,
}

#[derive(Default)]
struct Progress {
    block: Option<SlabSource>,
    slabs: usize,
    /// Slabs handed over, taken by a worker, and finished.
    ready: usize,
    taken: usize,
    done: usize,
    /// Set when the write ends, for any reason.
    stop: bool,
    /// A worker's panic, as an error.
    failed: Option<Error>,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn start(&self, block: SlabSource, slabs: usize) {
        let mut p = self.lock();
        *p = Progress { block: Some(block), slabs, stop: p.stop, ..Progress::default() };
    }

    fn hand_over(&self) {
        self.lock().ready += 1;
        self.slab_ready.notify_one();
    }

    /// Wait until every slab of the block is finished.
    fn wait_done(&self) -> Result<()> {
        let mut p = self.lock();
        loop {
            if let Some(e) = p.failed.take() {
                return Err(e);
            }
            if p.done == p.slabs {
                return Ok(());
            }
            if p.stop {
                return Err(Error::new("the write was stopped").of(ErrorKind::Io));
            }
            p = self.block_done.wait(p).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    fn stop(&self) {
        self.lock().stop = true;
        self.slab_ready.notify_all();
        self.block_done.notify_all();
    }

    /// A worker: fill the numeric cells of handed-over slabs until told
    /// to stop.
    fn work(&self, numbers: &Numbers, row_len: usize, panic_on: Option<usize>) {
        let mut scratch = Scratch::default();
        let mut p = self.lock();
        let mut slab_count = 0;
        loop {
            if p.stop {
                return;
            }
            let Some(block) = p.block.filter(|_| p.taken < p.ready) else {
                p = self.slab_ready.wait(p).unwrap_or_else(std::sync::PoisonError::into_inner);
                continue;
            };
            let k = p.taken;
            p.taken += 1;
            drop(p);
            let filled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if panic_on == Some(slab_count) {
                    panic!("test panic on slab {slab_count}");
                }
                let start = k * block.slab_len;
                let end = ((k + 1) * block.slab_len).min(block.len);
                // SAFETY: slab k was handed over and taken by this worker
                // alone; the caller no longer touches it.
                let slab = unsafe { std::slice::from_raw_parts_mut(block.base.0.add(start), end - start) };
                fill_numbers(numbers, slab, row_len, block.first + k * block.slab_rows, &mut scratch);
            }));
            slab_count += 1;
            p = self.lock();
            match filled {
                Ok(()) => p.done += 1,
                Err(payload) => {
                    p.failed = Some(Error::new(format!("a writer thread failed: {}", panic_message(&*payload))).of(ErrorKind::Internal));
                    p.stop = true;
                }
            }
            if p.stop {
                // Wake the other workers to exit, and the caller.
                self.slab_ready.notify_all();
                self.block_done.notify_all();
            } else if p.done == p.slabs {
                self.block_done.notify_all();
            }
        }
    }
}

/// Stops the workers when dropped, so an early return or a panic on the
/// caller never leaves them waiting.
struct StopOnDrop<'s>(&'s Shared);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.stop();
    }
}

/// The numeric cells of the rows in `slab`, the first of which is row
/// `first`.
fn fill_numbers(numbers: &Numbers, slab: &mut [u8], row_len: usize, first: usize, scratch: &mut Scratch) {
    let rows = slab.len() / row_len;
    for &(fill, t, offset) in &numbers.0 {
        let mut done = 0;
        while done < rows {
            let n = BLOCK.min(rows - done);
            let (values, codes) = (&mut scratch.values[..n], &mut scratch.codes[..n]);
            fill(first + done, values, codes);
            encode(&mut slab[done * row_len..(done + n) * row_len], row_len, offset, t, values, codes);
            done += n;
        }
    }
}

/// Buffers for one block of a numeric column.
struct Scratch {
    values: Vec<f64>,
    codes: Vec<u8>,
}

impl Default for Scratch {
    fn default() -> Self {
        Scratch { values: vec![0.0; BLOCK], codes: vec![0; BLOCK] }
    }
}

/// Store `values` and their missing `codes` as storage type `t` at
/// `offset` in each row of `rows` (rows of `row_len` bytes).
fn encode(rows: &mut [u8], row_len: usize, offset: usize, t: StorageType, values: &[f64], codes: &[u8]) {
    fn store<const W: usize>(
        rows: &mut [u8],
        row_len: usize,
        offset: usize,
        values: &[f64],
        codes: &[u8],
        cell: impl Fn(f64, u32) -> [u8; W],
    ) {
        for ((row, &value), &code) in rows.chunks_exact_mut(row_len).zip(values).zip(codes) {
            row[offset..offset + W].copy_from_slice(&cell(value, code as u32));
        }
    }
    // A missing code's step from `.`; codes are 1 to 27 here.
    let step = |code: u32| code.saturating_sub(1);
    match t {
        StorageType::Byte => store(rows, row_len, offset, values, codes, |value, code| {
            let v = if code == 0 { value as i8 } else { missing::BYTE_MISSING + step(code) as i8 };
            [v as u8]
        }),
        StorageType::Int => store(rows, row_len, offset, values, codes, |value, code| {
            let v = if code == 0 { value as i16 } else { missing::INT_MISSING + step(code) as i16 };
            v.to_le_bytes()
        }),
        StorageType::Long => store(rows, row_len, offset, values, codes, |value, code| {
            let v = if code == 0 { value as i32 } else { LONG_MISSING + step(code) as i32 };
            v.to_le_bytes()
        }),
        StorageType::Float => store(rows, row_len, offset, values, codes, |value, code| {
            let bits = if code == 0 { (value as f32).to_bits() } else { FLOAT_MISSING + (step(code) << 11) };
            bits.to_le_bytes()
        }),
        StorageType::Double => store(rows, row_len, offset, values, codes, |value, code| {
            let bits = if code == 0 { value.to_bits() } else { DOUBLE_MISSING + ((step(code) as u64) << 40) };
            bits.to_le_bytes()
        }),
        StorageType::Str(_) | StorageType::StrL => {}
    }
}

/// An error unless every value of the numeric variable `name` (of
/// `nobs` rows, filled by `fill`) fits its storage type; the first bad row is
/// the one reported.
fn check_numbers(name: &str, storage: StorageType, fill: &FillNumbers, nobs: usize) -> Result<()> {
    let mut scratch = Scratch::default();
    let bounds = Bounds::of(storage);
    let mut row = 0;
    while row < nobs {
        let n = BLOCK.min(nobs - row);
        let (values, codes) = (&mut scratch.values[..n], &mut scratch.codes[..n]);
        fill(row, values, codes);
        if let Some(i) = (0..n).find(|&i| !bounds.allows(values[i], codes[i])) {
            return check_value(name, storage, (values[i], codes[i]), row + i);
        }
        row += n;
    }
    Ok(())
}

/// The numbers a storage type holds.
struct Bounds {
    lo: f64,
    hi: f64,
    integer: bool,
}

impl Bounds {
    fn of(storage: StorageType) -> Bounds {
        let (lo, hi, integer) = match storage {
            StorageType::Byte => (-127.0, 100.0, true),
            StorageType::Int => (-32767.0, 32740.0, true),
            StorageType::Long => (-2_147_483_647.0, 2_147_483_620.0, true),
            // The largest float and double below the bits of `.`.
            StorageType::Float => {
                let max = f32::from_bits(missing::FLOAT_MISSING - 1) as f64;
                (-max, max, false)
            }
            _ => {
                let max = f64::from_bits(missing::DOUBLE_MISSING - 1);
                (-max, max, false)
            }
        };
        Bounds { lo, hi, integer }
    }

    /// Whether a value and missing code can be written.
    #[inline]
    fn allows(&self, value: f64, code: u8) -> bool {
        match code {
            0 => (self.lo..=self.hi).contains(&value) && !(self.integer && value.fract() != 0.0),
            _ => code <= missing::LAST,
        }
    }
}

/// An error unless `value` fits `storage`.
fn check_value(name: &str, storage: StorageType, (value, code): (f64, u8), row: usize) -> Result<()> {
    if code > missing::LAST {
        return Err(Error::invalid(format!("{} row {}: {} is not a missing code", name, row + 1, code)));
    }
    if !Bounds::of(storage).allows(value, code) {
        return Err(Error::invalid(format!(
            "{} row {}: {} does not fit storage type {}",
            name,
            row + 1,
            value,
            storage.name()
        )));
    }
    Ok(())
}

fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.chars().count() <= 32
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c == '_' || c.is_alphanumeric());
    if ok {
        Ok(())
    } else {
        Err(Error::invalid(format!("\"{name}\" is not a valid Stata name")))
    }
}

fn check_text(what: &str, text: &str, max_chars: usize, max_bytes: usize) -> Result<()> {
    if text.chars().count() > max_chars || text.len() > max_bytes || text.contains('\0') {
        return Err(Error::invalid(format!("{what} is longer than {max_chars} characters or has a NUL")));
    }
    Ok(())
}

/// `s`, NUL-padded to `width` bytes. Callers have checked it fits.
fn field(buf: &mut Vec<u8>, s: &str, width: usize) {
    let b = &s.as_bytes()[..s.len().min(width - 1)];
    buf.extend_from_slice(b);
    buf.resize(buf.len() + width - b.len(), 0);
}

fn default_format(t: StorageType) -> String {
    match t {
        StorageType::Byte | StorageType::Int => "%8.0g".into(),
        StorageType::Long => "%12.0g".into(),
        StorageType::Float => "%9.0g".into(),
        StorageType::Double => "%10.0g".into(),
        StorageType::Str(w) => format!("%-{}s", w.min(2045)),
        StorageType::StrL => "%9s".into(),
    }
}

/// The value label section's contents.
fn value_labels(sets: &[ValueLabelSet]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut names: HashSet<&str> = HashSet::with_capacity(sets.len());
    for set in sets {
        check_name(&set.name)?;
        // Readers take one set of a name; which one differs between them.
        if !names.insert(set.name.as_str()) {
            return Err(Error::invalid(format!("two value label sets are named {}", set.name)));
        }
        let mut entries: Vec<(i32, &str)> = Vec::with_capacity(set.labels.len());
        for l in &set.labels {
            let value = match l.missing {
                0 if l.value.fract() == 0.0 && (-2_147_483_647.0..=2_147_483_620.0).contains(&l.value) => {
                    l.value as i32
                }
                0 => return Err(Error::invalid(format!("value label {} in {} is not an integer Stata can label", l.value, set.name))),
                missing::SYSTEM => return Err(Error::invalid(format!("{} labels `.`, which Stata does not allow", set.name))),
                code if code > missing::LAST => {
                    return Err(Error::invalid(format!("{} labels missing code {code}, past .z", set.name)))
                }
                code => LONG_MISSING + (code - 1) as i32,
            };
            check_text(&format!("a label in {}", set.name), &l.text, 32000, 32000)?;
            entries.push((value, &l.text));
        }
        entries.sort_by_key(|&(v, _)| v);
        if entries.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(Error::invalid(format!("{} labels a value twice", set.name)));
        }
        let mut text = Vec::new();
        let mut offsets = Vec::with_capacity(entries.len());
        for (_, t) in &entries {
            offsets.push(text.len() as i32);
            text.extend_from_slice(t.as_bytes());
            text.push(0);
        }
        let n = entries.len();
        let table_len = 8 + 8 * n + text.len();
        // The table's length and text offsets are 32-bit: a longer table
        // would wrap them and point labels at the wrong text.
        if !fits_i32(table_len) {
            return Err(Error::invalid(format!("the labels of {} come to more than 2 GiB", set.name)));
        }
        out.extend_from_slice(b"<lbl>");
        out.extend_from_slice(&(table_len as i32).to_le_bytes());
        field(&mut out, &set.name, NAME_LEN);
        out.extend_from_slice(&[0; 3]);
        out.extend_from_slice(&(n as i32).to_le_bytes());
        out.extend_from_slice(&(text.len() as i32).to_le_bytes());
        for o in &offsets {
            out.extend_from_slice(&o.to_le_bytes());
        }
        for (v, _) in &entries {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&text);
        out.extend_from_slice(b"</lbl>");
    }
    Ok(out)
}

/// The characteristics section's contents.
fn characteristics(chars: &[Characteristic]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for c in chars {
        if c.variable != "_dta" {
            check_name(&c.variable)?;
        }
        check_name(&c.name)?;
        if c.value.contains('\0') {
            return Err(Error::invalid(format!("characteristic {}[{}] has a NUL", c.variable, c.name)));
        }
        if !fits_u32(2 * NAME_LEN + c.value.len() + 1) {
            return Err(Error::invalid(format!("characteristic {}[{}] is longer than 4 GiB", c.variable, c.name)));
        }
        out.extend_from_slice(b"<ch>");
        out.extend_from_slice(&((2 * NAME_LEN + c.value.len() + 1) as u32).to_le_bytes());
        field(&mut out, &c.variable, NAME_LEN);
        field(&mut out, &c.name, NAME_LEN);
        out.extend_from_slice(c.value.as_bytes());
        out.push(0);
        out.extend_from_slice(b"</ch>");
    }
    Ok(out)
}

/// Texts seen lately, by address and length. Callers such as R hand over
/// one text many times at the same address, so a row whose text is here
/// skips hashing it. Texts stay put while the writer runs, so the same
/// address and length means the same text.
struct RecentTexts {
    /// Address, length, whether binary, and the first row holding it
    /// (`usize::MAX` for an empty slot). A power of two of them.
    slots: Vec<(usize, usize, bool, usize)>,
    /// Rows hashed since the table last grew though their text, at the
    /// same address, had been here: another text had taken its slot.
    misses: usize,
}

impl RecentTexts {
    const SLOTS: usize = 1024;
    /// Slots that all the variables' tables may grow by, together: 8 MiB.
    const SPARE: usize = 1 << 18;

    fn new() -> Self {
        RecentTexts { slots: vec![(0, 0, false, usize::MAX); Self::SLOTS], misses: 0 }
    }

    /// Long texts, each on pages of its own, have the same low address
    /// bits, so every bit is mixed into the high ones the slot is taken from.
    fn slot(&self, addr: usize, len: usize) -> usize {
        let mixed = (addr as u64 ^ (len as u64).rotate_right(16)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        (mixed >> (64 - self.slots.len().trailing_zeros())) as usize
    }

    /// The first row holding `s`, if `s` was seen here, else its slot.
    fn get(&self, (s, binary): (&[u8], bool)) -> std::result::Result<usize, usize> {
        let slot = self.slot(s.as_ptr() as usize, s.len());
        let (addr, len, b, first) = self.slots[slot];
        if addr == s.as_ptr() as usize && len == s.len() && b == binary && first != usize::MAX {
            Ok(first)
        } else {
            Err(slot)
        }
    }

    /// Keep the first row of `s` in the slot `get` gave.
    fn put(&mut self, slot: usize, (s, binary): (&[u8], bool), first: usize) {
        self.slots[slot] = (s.as_ptr() as usize, s.len(), binary, first);
    }

    /// Count a row whose text a larger table would have held, and grow
    /// once there are many: texts that are all distinct never grow it.
    fn missed(&mut self, spare: &mut usize) {
        self.misses += 1;
        let more = 3 * self.slots.len();
        if self.misses * 4 < self.slots.len() || more > *spare {
            return;
        }
        *spare -= more;
        self.misses = 0;
        let slots = vec![(0, 0, false, usize::MAX); self.slots.len() + more];
        for old in std::mem::replace(&mut self.slots, slots) {
            let k = self.slot(old.0, old.1);
            if old.3 != usize::MAX {
                self.slots[k] = old;
            }
        }
    }
}

#[cfg(test)]
mod length_tests {
    use super::{fits_i32, fits_u32};

    #[test]
    fn lengths_that_would_wrap_their_fields_do_not_fit() {
        // A value label table past 2^31 - 1 bytes wrapped its i32 length
        // and offsets; a strL or characteristic past 2^32 - 1 its u32.
        assert!(fits_i32(i32::MAX as usize) && !fits_i32(i32::MAX as usize + 1));
        assert!(fits_u32(u32::MAX as usize));
        #[cfg(target_pointer_width = "64")]
        assert!(!fits_u32(u32::MAX as usize + 1));
    }
}

#[cfg(test)]
mod recent_tests {
    use super::*;

    /// The plan of a strL variable of `nobs` rows, and how many of the
    /// `texts` its table holds at the end.
    fn planned(texts: &[&[u8]], nobs: usize, at: impl Fn(usize) -> usize, spare: &mut usize) -> (RecentTexts, usize) {
        let v = WriteVariable {
            name: "s".into(),
            storage: StorageType::StrL,
            format: String::new(),
            label: String::new(),
            value_labels: String::new(),
            values: Values::StrLs(Box::new(|row| (texts[at(row)], false))),
        };
        let recent = plan_strings(0, &v, nobs, spare).unwrap().recent.unwrap();
        let held = texts.iter().filter(|t| recent.get((t, false)).is_ok()).count();
        (recent, held)
    }

    #[test]
    fn texts_a_page_apart_are_not_hashed_row_after_row() {
        // Long R strings each start at the same place in a page of their
        // own, and all took the same few slots of the table.
        const PAGE: usize = 8192;
        let mut bytes = vec![b'y'; 1000 * PAGE];
        for (i, page) in bytes.chunks_mut(PAGE).enumerate() {
            page[..4].copy_from_slice(format!("{i:4}").as_bytes());
        }
        let texts: Vec<&[u8]> = bytes.chunks(PAGE).map(|page| &page[..100]).collect();
        let (recent, held) = planned(&texts, 50_000, |row| row % 1000, &mut RecentTexts::SPARE.clone());
        assert!(recent.slots.len() > RecentTexts::SLOTS);
        assert!(held > 900, "{held} of 1000 texts held");
        // With nothing spare the table stays as it was made.
        let (recent, _) = planned(&texts, 50_000, |row| row % 1000, &mut 0);
        assert_eq!(recent.slots.len(), RecentTexts::SLOTS);
    }

    #[test]
    fn only_texts_that_repeat_grow_the_table_and_no_further_than_what_is_spare() {
        let own: Vec<String> = (0..100_000).map(|i| format!("text {i}")).collect();
        let texts: Vec<&[u8]> = own.iter().map(|t| t.as_bytes()).collect();
        let mut spare = RecentTexts::SPARE;
        let (recent, _) = planned(&texts, 100_000, |row| row, &mut spare);
        assert_eq!((recent.slots.len(), spare), (RecentTexts::SLOTS, RecentTexts::SPARE));
        // One text at two addresses is hashed whatever the table's size.
        let copies: Vec<&[u8]> = (0..100_000).map(|i| &texts[i][..4]).collect();
        let (recent, _) = planned(&copies, 100_000, |row| row, &mut spare);
        assert_eq!((recent.slots.len(), spare), (RecentTexts::SLOTS, RecentTexts::SPARE));
        for _ in 0..3 {
            let before = spare;
            let (recent, _) = planned(&texts, 1_000_000, |row| row % 100_000, &mut spare);
            assert_eq!(before - spare, recent.slots.len() - RecentTexts::SLOTS);
        }
        assert!(spare < RecentTexts::SPARE);
    }
}
