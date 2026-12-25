//! dtaparser's bridge from R to the dta core.
//!
//! Rust never calls an R function that can raise an error: allocation,
//! building strings and setting attributes go through the C shims in
//! init.c, which turn an R error into a status. A failing shim makes us
//! return `Fail::R`, dropping everything we hold, and init.c then
//! resumes R's error. Every object is stored into an R object that is
//! already reachable (a list element or an attribute) as soon as it is
//! made, so nothing here needs PROTECT.

use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::hash::{BuildHasher, BuildHasherDefault, Hasher};
use std::panic::{catch_unwind, AssertUnwindSafe};

use dta::{
    missing, Characteristic, Column, Dataset, Encoding, FileSource, Options, Reader, StorageType, ValueLabel,
    ValueLabelSet, Values, Variable, WriteOptions, WriteVariable,
};


type Sexp = *mut c_void;

const STRSXP: c_int = 16;
const REALSXP: c_int = 14;
const VECSXP: c_int = 19;
const INTSXP: c_int = 13;
const LGLSXP: c_int = 10;

extern "C" {
    // R functions that cannot raise an error.
    fn REAL(x: Sexp) -> *mut f64;
    fn VECTOR_ELT(x: Sexp, i: isize) -> Sexp;
    fn SET_VECTOR_ELT(x: Sexp, i: isize, v: Sexp) -> Sexp;
    fn STRING_ELT(x: Sexp, i: isize) -> Sexp;
    fn R_CHAR(x: Sexp) -> *const c_char;
    fn Rf_xlength(x: Sexp) -> isize;
    fn TYPEOF(x: Sexp) -> c_int;
    fn INTEGER(x: Sexp) -> *mut c_int;
    fn LOGICAL(x: Sexp) -> *mut c_int;
    static R_NaString: Sexp;
    // The shims in init.c; each returns 0, or 1 if R raised an error.
    fn dtaparser_alloc_elt(parent: Sexp, i: isize, kind: c_int, n: isize, out: *mut Sexp) -> c_int;
    fn dtaparser_alloc_attr(x: Sexp, name: *const c_char, kind: c_int, n: isize, out: *mut Sexp) -> c_int;
    fn dtaparser_set_attr(x: Sexp, name: *const c_char, value: Sexp) -> c_int;
    fn dtaparser_set_strings(x: Sexp, first: isize, bytes: *const u8, ends: *const usize, n: isize) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn dtaparser_packed_elt(
        parent: Sexp,
        i: isize,
        nbytes: isize,
        n: isize,
        rows: isize,
        has_na: c_int,
        out: *mut Sexp,
        bytes: *mut Sexp,
        ends: *mut Sexp,
        codes: *mut Sexp,
    ) -> c_int;
    fn RAW(x: Sexp) -> *mut u8;
    fn dtaparser_interrupted() -> c_int;
    // strings.c: a packed column's parts, without making R strings.
    fn dtaparser_packed_parts(x: Sexp, bytes: *mut Sexp, ends: *mut Sexp, codes: *mut Sexp) -> c_int;
}

/// Why a call failed: our own message, or an R error waiting in init.c.
enum Fail {
    Message(String),
    R,
}

type Res<T> = Result<T, Fail>;

impl From<dta::Error> for Fail {
    fn from(e: dta::Error) -> Self {
        Fail::Message(e.to_string())
    }
}

fn status(code: c_int) -> Res<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(Fail::R)
    }
}

/// A new vector, stored as element `i` of the list `parent`.
fn alloc_elt(parent: Sexp, i: usize, kind: c_int, n: usize) -> Res<Sexp> {
    let mut out = std::ptr::null_mut();
    status(unsafe { dtaparser_alloc_elt(parent, i as isize, kind, n as isize, &mut out) })?;
    Ok(out)
}

/// A packed string column (see strings.c), as element `i` of the list
/// `parent`, holding the gathered strings.
fn packed_elt(parent: Sexp, i: usize, s: &Strings) -> Res<Sexp> {
    let (mut x, mut b, mut e, mut c) =
        (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
    let n = s.ends.len();
    let codes = s.codes();
    let rows = codes.map_or(-1, |c| c.len() as isize);
    status(unsafe {
        dtaparser_packed_elt(
            parent,
            i as isize,
            s.bytes.len() as isize,
            n as isize,
            rows,
            s.has_na as c_int,
            &mut x,
            &mut b,
            &mut e,
            &mut c,
        )
    })?;
    unsafe {
        if !s.bytes.is_empty() {
            slice_mut(RAW(b), s.bytes.len()).copy_from_slice(&s.bytes);
        }
        for (d, &end) in slice_mut(REAL(e), n).iter_mut().zip(&s.ends) {
            *d = end as f64;
        }
        if let Some(codes) = codes {
            slice_mut(INTEGER(c), codes.len()).copy_from_slice(codes);
        }
    }
    Ok(x)
}

/// A new vector, attached to `x` as attribute `name`.
fn alloc_attr(x: Sexp, name: &CStr, kind: c_int, n: usize) -> Res<Sexp> {
    let mut out = std::ptr::null_mut();
    status(unsafe { dtaparser_alloc_attr(x, name.as_ptr(), kind, n as isize, &mut out) })?;
    Ok(out)
}

/// Fill `x[first..]` with strings given as bytes and end offsets. A
/// string longer than R allows (2^31 - 1 bytes) is an error: C takes the
/// length as an int, which would wrap.
fn set_strings(x: Sexp, first: usize, bytes: &[u8], ends: &[usize]) -> Res<()> {
    let mut from = 0;
    for &end in ends {
        if end - from > i32::MAX as usize {
            return Err(Fail::Message(format!("a text of {} bytes is longer than R allows", end - from)));
        }
        from = end;
    }
    status(unsafe { dtaparser_set_strings(x, first as isize, bytes.as_ptr(), ends.as_ptr(), ends.len() as isize) })
}

fn set_strs<S: AsRef<str>>(x: Sexp, v: &[S]) -> Res<()> {
    let mut bytes = Vec::new();
    let mut ends = Vec::with_capacity(v.len());
    for s in v {
        bytes.extend_from_slice(s.as_ref().as_bytes());
        ends.push(bytes.len());
    }
    set_strings(x, 0, &bytes, &ends)
}

fn strings_elt<S: AsRef<str>>(parent: Sexp, i: usize, v: &[S]) -> Res<()> {
    let x = alloc_elt(parent, i, STRSXP, v.len())?;
    set_strs(x, v)
}

fn doubles_elt(parent: Sexp, i: usize, v: &[f64]) -> Res<()> {
    let x = alloc_elt(parent, i, REALSXP, v.len())?;
    unsafe { slice_mut(REAL(x), v.len()) }.copy_from_slice(v);
    Ok(())
}

fn string_attr(x: Sexp, name: &CStr, value: &str) -> Res<()> {
    let a = alloc_attr(x, name, STRSXP, 1)?;
    set_strs(a, &[value])
}

/// A list of `names.len()` elements, named, as element `i` of `parent`.
fn named_list(parent: Sexp, i: usize, names: &[&str]) -> Res<Sexp> {
    let x = alloc_elt(parent, i, VECSXP, names.len())?;
    let n = alloc_attr(x, c"names", STRSXP, names.len())?;
    set_strs(n, names)?;
    Ok(x)
}

/// R's NA_real_: a NaN whose low word is 1954.
const NA_BITS: u64 = 0x7ff0_0000_0000_07a2;

/// The R double for a value and its missing code: `.` is NA_real_, and
/// `.a` to `.z` are NA_real_ with the letter in bits 32 to 39, the
/// layout haven's `tagged_na()` uses.
fn r_double(value: f64, code: u8) -> f64 {
    match code {
        0 => value,
        missing::SYSTEM => f64::from_bits(NA_BITS),
        _ => f64::from_bits(NA_BITS | (((b'a' + code - 2) as u64) << 32)),
    }
}

/// # Safety
/// `s` is NULL or a NUL-terminated string.
unsafe fn c_str(s: *const c_char) -> Option<String> {
    (!s.is_null()).then(|| CStr::from_ptr(s).to_string_lossy().into_owned())
}

/// A path's bytes as they are: a lossy `String` would name another file
/// when they are not UTF-8.
///
/// # Safety
/// `s` is NULL or a NUL-terminated string.
unsafe fn c_path(s: *const c_char) -> std::path::PathBuf {
    if s.is_null() {
        return std::path::PathBuf::new();
    }
    let s = CStr::from_ptr(s);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::OsStr::from_bytes(s.to_bytes()).into()
    }
    #[cfg(not(unix))]
    {
        s.to_string_lossy().into_owned().into()
    }
}

/// With no `encoding`, labels are read with `Auto` and string values
/// as Windows-1252 (the core's defaults); an encoding given is used for both.
fn open(path: &std::path::Path, encoding: Option<String>, threads: usize) -> Res<Reader<FileSource>> {
    let defaults = Options { threads, ..Options::default() };
    let options = match encoding {
        Some(name) => {
            let e = Encoding::from_name(&name).ok_or_else(|| Fail::Message(format!("unknown encoding \"{name}\"")))?;
            Options { encoding: e, label_encoding: e, ..defaults }
        }
        None => defaults,
    };
    let shown = path.display();
    let source = FileSource::open(path).map_err(|e| Fail::Message(format!("{shown}: {e}")))?;
    let reader = Reader::open(source, options).map_err(|e| Fail::Message(format!("{shown}: {e}")))?;
    // R counts rows in doubles, which hold whole numbers exactly to 2^53.
    if reader.metadata().nobs > 1 << 53 {
        return Err(Fail::Message(format!("{shown}: {} rows are more than R can count", reader.metadata().nobs)));
    }
    Ok(reader)
}

/// Run `f`; 0 if it succeeded, 1 with a message in `err`, 2 if an R
/// error waits in init.c. A panic becomes a message.
fn guard(err: *mut c_char, err_len: usize, f: impl FnOnce() -> Res<()>) -> c_int {
    let message = match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => return 0,
        Ok(Err(Fail::R)) => return 2,
        Ok(Err(Fail::Message(m))) => m,
        Err(_) => "internal error in dtaparser".to_string(),
    };
    // Messages can quote a file's names: control characters are escaped.
    // A message cut to fit `err` is cut between characters.
    let message = dta::printable(&message);
    let bytes = message.as_bytes();
    let mut n = bytes.len().min(err_len.saturating_sub(1));
    while !message.is_char_boundary(n) {
        n -= 1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), err as *mut u8, n);
        *err.add(n) = 0;
    }
    1
}

/// The header, descriptors, notes, value label sets and characteristics
/// (all of them, notes included) of a file, as
/// element 0 of `holder`.
///
/// # Safety
/// The pointers come from init.c.
#[no_mangle]
pub unsafe extern "C" fn dtaparser_meta(
    path: *const c_char,
    encoding: *const c_char,
    holder: Sexp,
    err: *mut c_char,
    err_len: usize,
) -> c_int {
    let path = c_path(path);
    let encoding = c_str(encoding);
    guard(err, err_len, || {
        let mut reader = open(&path, encoding, 1)?;
        let notes = reader.notes()?;
        let chars = reader.characteristics()?;
        let sets = reader.value_labels()?;
        let meta = reader.metadata();
        let vars = &meta.variables;
        let names = [
            "release", "nobs", "label", "timestamp", "names", "storage", "formats", "var_labels", "label_sets",
            "sort_order", "notes", "value_labels", "characteristics",
        ];
        let out = named_list(holder, 0, &names)?;
        doubles_elt(out, 0, &[meta.release as f64])?;
        doubles_elt(out, 1, &[meta.nobs as f64])?;
        strings_elt(out, 2, &[&meta.label])?;
        strings_elt(out, 3, &[&meta.timestamp])?;
        strings_elt(out, 4, &vars.iter().map(|v| v.name.as_str()).collect::<Vec<_>>())?;
        strings_elt(out, 5, &vars.iter().map(|v| v.storage.name()).collect::<Vec<_>>())?;
        strings_elt(out, 6, &vars.iter().map(|v| v.format.as_str()).collect::<Vec<_>>())?;
        strings_elt(out, 7, &vars.iter().map(|v| v.label.as_str()).collect::<Vec<_>>())?;
        strings_elt(out, 8, &vars.iter().map(|v| v.value_labels.as_str()).collect::<Vec<_>>())?;
        doubles_elt(out, 9, &meta.sort_order.iter().map(|&i| (i + 1) as f64).collect::<Vec<_>>())?;
        strings_elt(out, 10, &notes)?;
        let set_names: Vec<&str> = sets.iter().map(|s| s.name.as_str()).collect();
        let list = named_list(out, 11, &set_names)?;
        for (i, set) in sets.iter().enumerate() {
            let entry = named_list(list, i, &["codes", "texts"])?;
            let codes: Vec<f64> = set.labels.iter().map(|l| r_double(l.value, l.missing)).collect();
            doubles_elt(entry, 0, &codes)?;
            strings_elt(entry, 1, &set.labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>())?;
        }
        let list = named_list(out, 12, &["variable", "name", "value"])?;
        strings_elt(list, 0, &chars.iter().map(|c| c.variable.as_str()).collect::<Vec<_>>())?;
        strings_elt(list, 1, &chars.iter().map(|c| c.name.as_str()).collect::<Vec<_>>())?;
        strings_elt(list, 2, &chars.iter().map(|c| c.value.as_str()).collect::<Vec<_>>())?;
        Ok(())
    })
}

/// How `dtaparser_read` builds columns, from its `mode` argument.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// 0: plain R types, dates as numbers.
    Plain,
    /// 1: dtatools' columns (`set_attributes`).
    Stata,
    /// 2: plain R types, dates as `Date` and `POSIXct`.
    PlainDates,
}

/// What an R numeric column holds. Doubles of every kind keep `.a` to
/// `.z` in the payload (`r_double`).
#[derive(Clone, Copy)]
enum Kind {
    /// Integers, every missing value NA. Plain mode only, until a chunk
    /// holds `.a` to `.z` (`promote`).
    Integer,
    /// Doubles.
    Double,
    /// Days since 1970, class `Date`.
    Date,
    /// Seconds since 1970, class `POSIXct` in UTC.
    DateTime,
}

/// Days from 1960-01-01, where Stata counts from, to 1970-01-01.
const DAYS_1960_TO_1970: f64 = 3653.0;

impl Kind {
    fn of(mode: Mode, var: &Variable, labelled: bool) -> Kind {
        if mode == Mode::Stata {
            return Kind::Double;
        }
        if mode == Mode::PlainDates && !labelled {
            // `%td` and `%tc`, left-aligned or not; `%d...` is the old name
            // for `%td`. `%tC` (with leap seconds) stays numbers.
            let f = var.format.strip_prefix('%').unwrap_or("");
            let f = f.strip_prefix('-').unwrap_or(f);
            if f.starts_with("td") || f.starts_with('d') {
                return Kind::Date;
            }
            if f.starts_with("tc") {
                return Kind::DateTime;
            }
        }
        match var.storage {
            StorageType::Byte | StorageType::Int | StorageType::Long => Kind::Integer,
            _ => Kind::Double,
        }
    }

    /// R's type for the column.
    fn sexptype(self) -> c_int {
        if let Kind::Integer = self {
            INTSXP
        } else {
            REALSXP
        }
    }
}

/// Fill rows `first..` of the R vector `x` of kind `kind`.
fn fill(x: Sexp, kind: Kind, first: usize, values: &[f64], missing: &[u8]) {
    if let Kind::Integer = kind {
        fill_ints(Ints(unsafe { INTEGER(x) }), first, values, missing);
        return;
    }
    fill_doubles(Doubles(unsafe { REAL(x) }), kind, first, values, missing);
}

/// The data of a double column, taken on the R thread before a read so
/// that workers can fill it without calling R.
#[derive(Clone, Copy)]
struct Doubles(*mut f64);

/// The data of an integer column, likewise.
#[derive(Clone, Copy)]
struct Ints(*mut c_int);

// SAFETY: workers write disjoint rows (one chunk each) of a vector that
// stays alive and in place for the read. It is reachable from `holder`,
// R moves no vector's data, and an integer column a chunk promotes stays
// in `holder` (with its doubles as its attribute) until the read has
// ended and the workers have joined (see `promote`). R's thread may
// allocate meanwhile (promoting, making strings), but reads only rows
// whose chunks are done.
unsafe impl Send for Doubles {}
unsafe impl Sync for Doubles {}
unsafe impl Send for Ints {}
unsafe impl Sync for Ints {}

/// Where a worker may put a chunk's column.
#[derive(Clone, Copy)]
enum Fill {
    Doubles(Doubles, Kind),
    /// An integer column: chunks without `.a` to `.z`.
    Ints(Ints),
}

/// Fill rows `first..` of the integer column at `x`.
fn fill_ints(x: Ints, first: usize, values: &[f64], missing: &[u8]) {
    // Written through the pointer: the rows are not initialized yet.
    for (i, (&v, &m)) in values.iter().zip(missing).enumerate() {
        // Stata's integer types hold no value outside i32 that is not
        // missing; a chunk holding i32::MIN, R's NA, is promoted first
        // (`needs_doubles`).
        unsafe { x.0.add(first + i).write(if m == 0 { v as i32 } else { i32::MIN }) };
    }
}

/// Fill rows `first..` of the double column at `x` of kind `kind`.
fn fill_doubles(x: Doubles, kind: Kind, first: usize, values: &[f64], missing: &[u8]) {
    let dst = unsafe { slice_mut(x.0.add(first), values.len()) };
    for ((d, &v), &m) in dst.iter_mut().zip(values).zip(missing) {
        *d = match (kind, m) {
            (_, 1..) => r_double(v, m),
            (Kind::Date, _) => v - DAYS_1960_TO_1970,
            // Milliseconds are whole numbers, so the subtraction is exact
            // and the one rounding is the division's: dividing first lost
            // the milliseconds to the size of the seconds since 1960.
            (Kind::DateTime, _) => (v - DAYS_1960_TO_1970 * 86_400_000.0) / 1000.0,
            _ => v,
        };
    }
}

/// Whether a chunk of an integer column holds what an R integer cannot:
/// `.a` to `.z`, or -2,147,483,648, which is R's NA. Stata's longs stop
/// at -2,147,483,647, but a file can hold the number below.
fn needs_doubles(kind: Kind, values: &[f64], missing: &[u8]) -> bool {
    matches!(kind, Kind::Integer)
        && missing.iter().zip(values).any(|(&m, &v)| m > missing::SYSTEM || (m == 0 && v == i32::MIN as f64))
}

/// Doubles with the same values as the plain integer column `x`, whose
/// rows `..first` are filled, so later rows can keep `.a` to `.z`.
/// Returns the new column, an attribute of `x` until the read ends and
/// it takes `x`'s place in `out`: workers may still be filling later
/// chunks of `x`, which must stay alive till then.
fn promote(
    x: Sexp,
    first: usize,
    nobs: usize,
    var: &Variable,
    set: Option<&ValueLabelSet>,
    shared: &mut SharedLabels,
) -> Res<Sexp> {
    // Rows `..first` are done: `rest` sees chunks in row order, each
    // after its worker has finished it. Nothing allocates while they
    // are copied.
    let y = alloc_attr(x, c"dtaparser_promoted", REALSXP, nobs)?;
    let src = unsafe { slice(INTEGER(x), first) };
    let dst = unsafe { slice_mut(REAL(y), first) };
    for (d, &v) in dst.iter_mut().zip(src) {
        *d = if v == i32::MIN { f64::from_bits(NA_BITS) } else { v as f64 };
    }
    set_plain_attributes(y, var, Kind::Double, set, shared)?;
    Ok(y)
}

/// Each value label set's `labels` attribute, made once per read and
/// shared by the columns it labels: a file stores a set once, and many
/// variables naming one large set would otherwise cost a copy each.
/// Every attribute made stays reachable from a column in the read's
/// output (a promoted column gets it before it replaces the integers).
#[derive(Default)]
struct SharedLabels(HashMap<*const ValueLabelSet, Sexp>);

impl SharedLabels {
    /// Set `x`'s `labels` to `set`'s, made by `fill` (given a vector of
    /// the set's length) the first time.
    fn attach(&mut self, x: Sexp, set: &ValueLabelSet, fill: impl FnOnce(Sexp) -> Res<()>) -> Res<()> {
        if let Some(&codes) = self.0.get(&(set as *const _)) {
            return status(unsafe { dtaparser_set_attr(x, c"labels".as_ptr(), codes) });
        }
        let codes = alloc_attr(x, c"labels", REALSXP, set.labels.len())?;
        fill(codes)?;
        self.0.insert(set, codes);
        Ok(())
    }
}

/// Plain mode's attributes, in the order `vctrs::new_vctr()` gives them:
/// `labels` on a labelled column (the codes in code order, `.a` to `.z`
/// tagged, named by their text; see `code_order`), then `label_set` when
/// the set is not named after the column, `label` when there is
/// one, `format` when a numeric column's display format says more than
/// the default (`plain_format`), and the class: `dtaparser_labelled` on
/// a labelled column, which R would otherwise copy the column to set,
/// or that of a date or datetime.
fn set_plain_attributes(x: Sexp, var: &Variable, kind: Kind, set: Option<&ValueLabelSet>, shared: &mut SharedLabels) -> Res<()> {
    if let Some(set) = set {
        shared.attach(x, set, |codes| {
            let labels = code_order(&set.labels);
            let values: Vec<f64> = labels.iter().map(|l| r_double(l.value, l.missing)).collect();
            unsafe { slice_mut(REAL(codes), values.len()) }.copy_from_slice(&values);
            // An empty set's codes have no names, as R's subsetting leaves them.
            if !labels.is_empty() {
                let texts = alloc_attr(codes, c"names", STRSXP, labels.len())?;
                set_strs(texts, &labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>())?;
            }
            Ok(())
        })?;
        // save_dta() names a set after its column unless told otherwise,
        // so columns sharing a set would come back with one set each.
        if set.name != var.name {
            string_attr(x, c"label_set", &set.name)?;
        }
    }
    if !var.label.is_empty() {
        string_attr(x, c"label", &var.label)?;
    }
    if let Some(format) = plain_format(var, kind) {
        string_attr(x, c"format", format)?;
    }
    match (kind, set) {
        (Kind::Date, _) => string_attr(x, c"class", "Date")?,
        (Kind::DateTime, _) => {
            let class = alloc_attr(x, c"class", STRSXP, 2)?;
            set_strs(class, &["POSIXct", "POSIXt"])?;
            string_attr(x, c"tzone", "UTC")?;
        }
        (_, Some(_)) => {
            let class = alloc_attr(x, c"class", STRSXP, 2)?;
            set_strs(class, &["dtaparser_labelled", "vctrs_vctr"])?;
        }
        _ => {}
    }
    Ok(())
}

/// Value labels in code order, as R's `in_code_order()` puts them:
/// numbers ascending, then `.`, then `.a` to `.z` by letter; ties keep
/// the file's order.
fn code_order(labels: &[ValueLabel]) -> Vec<&ValueLabel> {
    let mut out: Vec<&ValueLabel> = labels.iter().collect();
    out.sort_by(|a, b| match (a.missing, b.missing) {
        (0, 0) => a.value.partial_cmp(&b.value).unwrap_or(std::cmp::Ordering::Equal),
        (m, n) => m.cmp(&n),
    });
    out
}

/// A numeric column's display format, unless it says no more than the
/// default: a general format `%w.0g` (Stata's defaults are `%8.0g` to
/// `%12.0g` by storage type, and `compress` keeps the old one), or `%td`
/// on a `Date` and `%tc` on a `POSIXct`. Most columns have such a format
/// and stay plain vectors without the attribute. String columns have
/// none: the writer sets their width, and so their format, from the
/// values.
fn plain_format(var: &Variable, kind: Kind) -> Option<&str> {
    if !var.storage.is_numeric() {
        return None;
    }
    let f = var.format.as_str();
    let default = match kind {
        Kind::Date => f == "%td",
        Kind::DateTime => f == "%tc",
        _ => is_general(f),
    };
    (!default).then_some(f)
}

/// Whether `f` is a general format `%w.0g` or `%-w.0g`.
fn is_general(f: &str) -> bool {
    let f = f.strip_prefix('%').unwrap_or("");
    let f = f.strip_prefix('-').unwrap_or(f);
    f.strip_suffix(".0g").is_some_and(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()))
}

/// The attributes dtatools' `read_dta` documents: `label` and `format` on
/// every column; `storage`, `labels`, `label_set` and class `dta_num` on
/// numeric ones. Set here rather than in R so R does not copy the
/// column to change them.
fn set_attributes(x: Sexp, var: &Variable, set: Option<&ValueLabelSet>, shared: &mut SharedLabels) -> Res<()> {
    if !var.label.is_empty() {
        string_attr(x, c"label", &var.label)?;
    }
    string_attr(x, c"format", &var.format)?;
    if var.storage.is_numeric() {
        string_attr(x, c"storage", &var.storage.name())?;
        if let Some(set) = set {
            shared.attach(x, set, |codes| {
                let values: Vec<f64> = set.labels.iter().map(|l| r_double(l.value, l.missing)).collect();
                unsafe { slice_mut(REAL(codes), values.len()) }.copy_from_slice(&values);
                let texts = alloc_attr(codes, c"names", STRSXP, set.labels.len())?;
                set_strs(texts, &set.labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>())
            })?;
            string_attr(x, c"label_set", &set.name)?;
        }
        string_attr(x, c"class", "dta_num")?;
    }
    Ok(())
}

/// The columns at 0-based `cols`, all rows, as element 0 of `holder`
/// (a list), from row `skip` (0-based), at most `n_max` rows, built as
/// `mode` says (see `Mode`). Checks for Ctrl-C between chunks.
///
/// # Safety
/// The pointers come from init.c; `cols` holds `ncols` ints.
#[no_mangle]
pub unsafe extern "C" fn dtaparser_read(
    path: *const c_char,
    cols: *const c_int,
    ncols: isize,
    skip: f64,
    n_max: f64,
    encoding: *const c_char,
    mode: c_int,
    threads: c_int,
    holder: Sexp,
    err: *mut c_char,
    err_len: usize,
) -> c_int {
    let path = c_path(path);
    let encoding = c_str(encoding);
    let cols = slice(cols, ncols.max(0) as usize).to_vec();
    guard(err, err_len, || {
        let mode = match mode {
            0 => Mode::Plain,
            1 => Mode::Stata,
            2 => Mode::PlainDates,
            _ => return Err(Fail::Message("internal: unknown read mode".into())),
        };
        let cols: Vec<usize> = cols
            .iter()
            .map(|&i| usize::try_from(i).map_err(|_| Fail::Message("negative column index".into())))
            .collect::<Res<_>>()?;
        let mut reader = open(&path, encoding, threads.max(0) as usize)?;
        // Rows repeating a strL come by its id, not with a copy of it each.
        reader.identify_strls(true);
        // R holds no binary strLs: refuse one before it is read, not
        // after a chunk has copied it to each row (`Strings::gather`).
        reader.refuse_binary_strls(true);
        let sets = reader.value_labels()?;
        let meta = reader.metadata().clone();
        // The rows wanted, clamped to the file (R checked they are >= 0).
        let start = (skip as u64).min(meta.nobs);
        let count = if n_max.is_finite() { (n_max as u64).min(meta.nobs - start) } else { meta.nobs - start };
        let nobs = usize::try_from(count).map_err(|_| Fail::Message("too many rows".into()))?;
        let out = alloc_elt(holder, 0, VECSXP, cols.len())?;
        let limits = DictLimits::from_env();
        // Each set by name, the first of a name as a search would find.
        let mut by_name: HashMap<&str, &ValueLabelSet> = HashMap::default();
        for s in &sets {
            by_name.entry(s.name.as_str()).or_insert(s);
        }
        let mut shared = SharedLabels::default();
        let mut targets = Vec::with_capacity(cols.len());
        for (k, &c) in cols.iter().enumerate() {
            let var = meta.variables.get(c).ok_or_else(|| Fail::Message(format!("there is no column {}", c + 1)))?;
            // Numeric columns are filled in place; string columns gather
            // their text here and become packed columns after the read.
            let target = if var.storage.is_numeric() {
                let mut set = by_name.get(var.value_labels.as_str()).copied();
                // A set that labels only missing values does not stop a
                // date being a date in plain mode, and is dropped there.
                let labelled = set.is_some_and(|s| s.labels.iter().any(|l| l.missing == 0));
                let kind = Kind::of(mode, var, labelled);
                if matches!(kind, Kind::Date | Kind::DateTime) {
                    set = None;
                }
                let x = alloc_elt(out, k, kind.sexptype(), nobs)?;
                match mode {
                    Mode::Stata => set_attributes(x, var, set, &mut shared)?,
                    _ => set_plain_attributes(x, var, kind, set, &mut shared)?,
                }
                Target::Numbers(x, kind, set)
            } else if var.storage == StorageType::StrL {
                Target::Strings(Strings::by_id(limits, nobs))
            } else {
                Target::Strings(Strings::new(limits, nobs))
            };
            targets.push((target, var));
        }
        // Double columns are filled by the reader's workers; integer
        // columns (which may need promoting, an R allocation) and strings
        // on this thread.
        let fills: Vec<Option<Fill>> = targets
            .iter()
            .map(|(t, _)| match t {
                Target::Numbers(x, Kind::Integer, _) => Some(Fill::Ints(Ints(unsafe { INTEGER(*x) }))),
                Target::Numbers(x, kind, _) => Some(Fill::Doubles(Doubles(unsafe { REAL(*x) }), *kind)),
                _ => None,
            })
            .collect();
        // When workers fill them, touch each page of the numeric columns
        // here first: page faults taken by several threads at once cost
        // more CPU in the kernel than the same faults taken by one
        // (wide.dta at four threads: 1.24x the CPU of one thread without
        // this, 1.08x with it).
        let parallel = reader.threads_for(&cols, count, None) > 1;
        for fill in fills.iter().flatten().filter(|_| parallel) {
            match *fill {
                // Through the pointer: the vectors are not initialized yet.
                Fill::Doubles(x, _) => (0..nobs).step_by(512).for_each(|i| unsafe { x.0.add(i).write(0.0) }),
                Fill::Ints(x) => (0..nobs).step_by(1024).for_each(|i| unsafe { x.0.add(i).write(0) }),
            }
        }
        // A chunk of an integer column that holds `.a` to `.z` is left to
        // `rest`, which promotes the column (an R allocation).
        let each = |k: usize, first: usize, column: &Column| {
            Ok(match (fills[k], column) {
                (Some(Fill::Doubles(x, kind)), Column::Numbers { values, missing }) => {
                    fill_doubles(x, kind, first, values, missing);
                    true
                }
                // Only when `parallel`, which is also when `rest` keeps a
                // promoted column's integers alive: `threads_for` asks the
                // system how many processors are free, so the reader's own
                // call could differ from this one.
                (Some(Fill::Ints(x)), Column::Numbers { values, missing })
                    if parallel && !needs_doubles(Kind::Integer, values, missing) =>
                {
                    fill_ints(x, first, values, missing);
                    true
                }
                _ => false,
            })
        };
        let poll = || {
            if unsafe { dtaparser_interrupted() } != 0 {
                return Err(dta::Error::new("interrupted"));
            }
            Ok(())
        };
        // A failure inside the chunk callback, kept so an R error stays one.
        let mut failed: Option<Fail> = None;
        let result = reader.read_chunks_with(&cols, start, count, None, &each, |first, chunk, taken, upto| {
            for (k, ((target, var), column)) in targets.iter_mut().zip(chunk).enumerate().take(upto) {
                if taken[k] {
                    // A worker filled the integer column; once promoted,
                    // the doubles that replace it need the rows too.
                    if let (Target::Numbers(x, Kind::Double, _), Some(Fill::Ints(_)), Column::Numbers { values, missing }) =
                        (target, fills[k], column)
                    {
                        fill(*x, Kind::Double, first, values, missing);
                    }
                    continue;
                }
                let step = match (target, column) {
                    (Target::Numbers(x, kind, set), Column::Numbers { values, missing }) => {
                        let promoted = if needs_doubles(*kind, values, missing) {
                            promote(*x, first, nobs, var, *set, &mut shared).map(|y| {
                                // Without `parallel`, `each` never fills
                                // integers, so nothing writes `x` again:
                                // let R free it now.
                                if !parallel {
                                    unsafe { SET_VECTOR_ELT(out, k as isize, y) };
                                }
                                *x = y;
                                *kind = Kind::Double;
                            })
                        } else {
                            Ok(())
                        };
                        promoted.map(|()| fill(*x, *kind, first, values, missing))
                    }
                    (Target::Strings(s), Column::Strings { bytes, ends, binary, ids }) => {
                        s.gather(&var.name, bytes, ends, binary, ids)
                    }
                    _ => Err(Fail::Message("internal: column kinds differ".into())),
                };
                if let Err(fail) = step {
                    failed = Some(fail);
                    return Err(dta::Error::new("stopped"));
                }
            }
            Ok(())
        }, poll);
        match (result, failed) {
            (_, Some(fail)) => return Err(fail),
            (Err(e), None) => return Err(e.into()),
            (Ok(_), None) => {}
        }
        for (k, (target, var)) in targets.into_iter().enumerate() {
            // A promoted column takes its integers' place; nothing
            // allocates between here and the read's end.
            if let Target::Numbers(x, ..) = target {
                if x != unsafe { VECTOR_ELT(out, k as isize) } {
                    unsafe { SET_VECTOR_ELT(out, k as isize, x) };
                }
            }
            if let Target::Strings(mut s) = target {
                if let Some(d) = &mut s.dict {
                    d.table = HashMap::default();
                    d.next = Vec::new();
                }
                let x = packed_elt(out, k, &s)?;
                drop(s);
                match mode {
                    Mode::Stata => set_attributes(x, var, None, &mut shared)?,
                    _ => set_plain_attributes(x, var, Kind::Double, None, &mut shared)?,
                }
            }
        }
        Ok(())
    })
}

/// Where a column read by `dtaparser_read` goes.
enum Target<'a> {
    /// The R vector it fills, what it holds, and its value labels.
    Numbers(Sexp, Kind, Option<&'a ValueLabelSet>),
    /// The strings gathered so far.
    Strings(Strings),
}

/// When a string column stops building a dictionary (see `Strings`).
#[derive(Clone, Copy)]
struct DictLimits {
    /// Rows seen before the share of distinct values is judged.
    window: usize,
    /// The most distinct values a dictionary may hold.
    limit: usize,
}

impl DictLimits {
    /// The defaults, or smaller values from `DTAPARSER_DICT_WINDOW` and
    /// `DTAPARSER_DICT_LIMIT`, which the tests set.
    fn from_env() -> Self {
        let get = |name: &str, default: usize| {
            std::env::var(name).ok().and_then(|v| v.parse().ok()).map_or(default, |v: usize| v.min(default))
        };
        DictLimits { window: get("DTAPARSER_DICT_WINDOW", 65_536), limit: get("DTAPARSER_DICT_LIMIT", i32::MAX as usize) }
    }
}

/// A string column's text as it is read. While `dict` is set, `bytes`
/// and `ends` hold the distinct values in order of first appearance and
/// `dict.codes` each row's index among them, so R will make one string
/// per distinct value. A column whose values are mostly distinct gives
/// the dictionary up: `bytes` and `ends` then hold every row's value.
///
/// A missing row (`.dta` strings have none) has code
/// `NA` (`i32::MIN`). Without a dictionary, `bytes` and `ends` then hold
/// the present rows' values and `nas` a code per row, once one is
/// missing.
struct Strings {
    bytes: Vec<u8>,
    ends: Vec<usize>,
    dict: Option<Dict>,
    limits: DictLimits,
    /// The column's row count, to reserve per-row vectors once.
    rows: usize,
    nas: Option<Vec<i32>>,
    has_na: bool,
    /// A strL column: each strL's code by its id. Rows repeating a strL
    /// come without its bytes (`identify_strls`), so the column is coded
    /// by id and never gives its dictionary up. A strL met for the first
    /// time is looked up by its text, hashed with random keys (so a file
    /// cannot make texts collide): two strLs of one text share a code,
    /// and the values stay distinct, as dtatools' `tab()` needs.
    ids: Option<(HashMap<u64, u32, BuildHasherDefault<Mixed>>, RandomState)>,
}

struct Dict {
    codes: Vec<i32>,
    /// Recently seen values by their quick hash's top bits: a hit skips
    /// the table (most rows, when there are few distinct values).
    front: Vec<Front>,
    /// A value's hash to the newest entry with that hash; `next` chains
    /// to older entries with the same hash (`NONE` ends a chain).
    table: HashMap<u64, u32, BuildHasherDefault<Mixed>>,
    next: Vec<u32>,
    /// Random keys for `table`'s hashes. Unkeyed, the quick hash can be
    /// inverted: a file could hold many values whose hashes differ but
    /// fall in one bucket, and each would be probed past the others.
    keys: RandomState,
}

const NONE: u32 = u32::MAX;
/// R's `NA_integer_`.
const NA_INTEGER: i32 = i32::MIN;

/// A front cache slot: a dictionary index, and for a value of at most
/// eight bytes its bytes as a word, so a hit needs no other memory.
#[derive(Clone, Copy)]
struct Front {
    index: u32,
    len: u32,
    word: u64,
}
/// The longest chain a lookup may walk; a longer one (only a file built
/// to make values collide) makes the column give up its dictionary.
const MAX_CHAIN: usize = 32;
/// Slots in `Dict::front`.
const FRONT: usize = 4096;

impl Strings {
    fn new(limits: DictLimits, rows: usize) -> Self {
        // No more front slots than rows: a file of many string variables
        // and few rows would otherwise take 64 KiB a variable.
        let front = FRONT.min(rows.next_power_of_two().max(1));
        let dict = Dict { codes: Vec::with_capacity(rows), front: vec![Front { index: NONE, len: 0, word: 0 }; front], table: HashMap::default(), next: Vec::new(), keys: RandomState::new() };
        Strings { bytes: Vec::new(), ends: Vec::new(), dict: Some(dict), limits, rows, nas: None, has_na: false, ids: None }
    }

    /// A strL column, coded by strL id.
    fn by_id(limits: DictLimits, rows: usize) -> Self {
        let dict = Dict { codes: Vec::with_capacity(rows), front: Vec::new(), table: HashMap::default(), next: Vec::new(), keys: RandomState::new() };
        Strings { bytes: Vec::new(), ends: Vec::new(), dict: Some(dict), limits, rows, nas: None, has_na: false, ids: Some((HashMap::default(), RandomState::new())) }
    }

    /// A code per row, when the column has them: its dictionary's, or
    /// without one, once a row is missing.
    fn codes(&self) -> Option<&[i32]> {
        match &self.dict {
            Some(d) => Some(&d.codes),
            None => self.nas.as_deref(),
        }
    }

    fn value(&self, i: usize) -> &[u8] {
        let from = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.bytes[from..self.ends[i]]
    }

    fn push(&mut self, v: &[u8]) {
        self.bytes.extend_from_slice(v);
        self.ends.push(self.bytes.len());
        if let Some(nas) = &mut self.nas {
            nas.push(self.ends.len() as i32 - 1);
        }
    }

    /// A missing row.
    fn push_na(&mut self) {
        self.has_na = true;
        match &mut self.dict {
            Some(d) => d.codes.push(NA_INTEGER),
            None => {
                let n = self.ends.len();
                let rows = self.rows;
                self.nas
                    .get_or_insert_with(|| {
                        let mut v = Vec::with_capacity(rows);
                        v.extend(0..n as i32);
                        v
                    })
                    .push(NA_INTEGER);
            }
        }
    }

    /// Append a chunk, checking that R can hold every value. `ids` is
    /// each row's strL id for a strL column, else empty.
    fn gather(&mut self, name: &str, bytes: &[u8], ends: &[usize], binary: &[bool], ids: &[u64]) -> Res<()> {
        if binary.iter().any(|&b| b) {
            return Err(Fail::Message(format!("{name} holds binary strLs, which dtaparser does not read")));
        }
        if bytes.contains(&0) {
            return Err(Fail::Message(format!("{name} holds a string with an embedded nul, which R cannot hold")));
        }
        if let Some((mut by_id, keys)) = self.ids.take() {
            let result = self.gather_ids(name, bytes, ends, ids, &mut by_id, &keys);
            self.ids = Some((by_id, keys));
            return result;
        }
        let mut from = 0;
        for (k, &end) in ends.iter().enumerate() {
            if end - from > i32::MAX as usize {
                return Err(Fail::Message(format!("{name} holds a string longer than R allows")));
            }
            if self.dict.is_none() {
                // Plain: the rest of the chunk in one copy.
                let base = self.bytes.len() - from;
                for (j, &e) in ends[k..].iter().enumerate() {
                    let start = if k + j == 0 { 0 } else { ends[k + j - 1] };
                    if e - start > i32::MAX as usize {
                        return Err(Fail::Message(format!("{name} holds a string longer than R allows")));
                    }
                    self.ends.push(base + e);
                }
                self.bytes.extend_from_slice(&bytes[from..]);
                return Ok(());
            }
            let v = &bytes[from..end];
            from = end;
            if !self.add_coded(v) {
                self.push(v);
            }
        }
        Ok(())
    }

    /// `gather` for a strL column, coded by strL id.
    fn gather_ids(
        &mut self,
        name: &str,
        bytes: &[u8],
        ends: &[usize],
        ids: &[u64],
        by_id: &mut HashMap<u64, u32, BuildHasherDefault<Mixed>>,
        keys: &RandomState,
    ) -> Res<()> {
        if ids.len() != ends.len() {
            return Err(Fail::Message(format!("internal: {name} came without its strL ids")));
        }
        let mut from = 0;
        for (&id, &end) in ids.iter().zip(ends) {
            let v = &bytes[from..end];
            from = end;
            // Ids are small and dense: mixed, they key the table. A row
            // repeating a strL (`SKIPPED`) is always found.
            let id = mix(id & !dta::SKIPPED);
            let code = match by_id.get(&id) {
                Some(&code) => code,
                None => {
                    if v.len() > i32::MAX as usize {
                        return Err(Fail::Message(format!("{name} holds a string longer than R allows")));
                    }
                    let hash = keys.hash_one(v);
                    let code = match self.lookup(v, hash) {
                        Some(Some(code)) => code,
                        // A new text (or, past all odds, a chain too long
                        // to walk: then the text is kept twice).
                        found => {
                            let code = self.ends.len();
                            if code >= i32::MAX as usize {
                                return Err(Fail::Message(format!("{name} holds more distinct strLs than R can count")));
                            }
                            self.bytes.extend_from_slice(v);
                            self.ends.push(self.bytes.len());
                            let d = self.dict.as_mut().expect("a dictionary");
                            if found.is_some() {
                                d.next.push(d.table.insert(hash, code as u32).unwrap_or(NONE));
                            } else {
                                d.next.push(NONE);
                            }
                            code as u32
                        }
                    };
                    by_id.insert(id, code);
                    code
                }
            };
            self.dict.as_mut().expect("a dictionary").codes.push(code as i32);
        }
        Ok(())
    }

    /// Add a row through the dictionary; false if the dictionary was
    /// given up, leaving the row to be added plain.
    fn add_coded(&mut self, v: &[u8]) -> bool {
        let word = if v.len() <= 8 { short_word(v) } else { 0 };
        let quick = quick_hash(v, word);
        // The front's size is a power of two: take that many top bits.
        let bits = self.dict.as_ref().expect("a dictionary").front.len().trailing_zeros();
        let slot = quick.wrapping_mul(0x9e37_79b9_7f4a_7c15).checked_shr(64 - bits).unwrap_or(0) as usize;
        let cached = self.dict.as_ref().expect("a dictionary").front[slot];
        let short = v.len() <= 8;
        if cached.index != NONE
            && cached.len as usize == v.len()
            && (if short { cached.word == word } else { self.value(cached.index as usize) == v })
        {
            self.dict.as_mut().expect("a dictionary").codes.push(cached.index as i32);
            return true;
        }
        let entry = |index: u32| Front { index, len: v.len() as u32, word };
        let hash = self.dict.as_ref().expect("a dictionary").keys.hash_one(quick);
        let found = match self.lookup(v, hash) {
            Some(found) => found,
            None => {
                self.give_up();
                return false;
            }
        };
        let d = self.dict.as_mut().expect("a dictionary");
        if let Some(index) = found {
            d.front[slot] = entry(index);
            d.codes.push(index as i32);
            return true;
        }
        // A new distinct value.
        let (rows, distinct) = (d.codes.len() + 1, self.ends.len() + 1);
        if distinct > self.limits.limit || (rows >= self.limits.window && distinct * 2 > rows) {
            self.give_up();
            return false;
        }
        let index = self.ends.len() as u32;
        d.next.push(d.table.insert(hash, index).unwrap_or(NONE));
        d.front[slot] = entry(index);
        d.codes.push(index as i32);
        self.push(v);
        true
    }

    /// The dictionary index of `v`: `Some(None)` if it is new, `None` if
    /// the chain to walk is too long.
    fn lookup(&self, v: &[u8], hash: u64) -> Option<Option<u32>> {
        let d = self.dict.as_ref().expect("a dictionary");
        let mut at = d.table.get(&hash).copied().unwrap_or(NONE);
        for _ in 0..=MAX_CHAIN {
            if at == NONE {
                return Some(None);
            }
            if self.value(at as usize) == v {
                return Some(Some(at));
            }
            at = d.next[at as usize];
        }
        None
    }

    /// Replace the dictionary by every row's value, written out plain.
    fn give_up(&mut self) {
        let d = self.dict.take().expect("a dictionary");
        let mut plain = Strings {
            bytes: Vec::new(),
            ends: Vec::with_capacity(self.rows),
            dict: None,
            limits: self.limits,
            rows: self.rows,
            nas: None,
            has_na: false,
            ids: None,
        };

        for &c in &d.codes {
            if c == NA_INTEGER {
                plain.push_na();
            } else {
                plain.push(self.value(c as usize));
            }
        }
        self.bytes = plain.bytes;
        self.ends = plain.ends;
        self.nas = plain.nas;
    }
}

/// `n` elements at `p`, or none when `n` is 0: R gives an empty vector's
/// data as the address 1, which is not aligned, and a slice must be even
/// when it is empty.
///
/// # Safety
/// When `n` is not 0, `p` points to `n` elements that outlive the slice.
unsafe fn slice<'a, T>(p: *const T, n: usize) -> &'a [T] {
    if n == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(p, n)
    }
}

/// `slice`, mutable.
///
/// # Safety
/// As `slice`, and nothing else refers to the elements meanwhile.
unsafe fn slice_mut<'a, T>(p: *mut T, n: usize) -> &'a mut [T] {
    if n == 0 {
        &mut []
    } else {
        std::slice::from_raw_parts_mut(p, n)
    }
}

/// A quick hash of a value, eight bytes at a time (multiply and rotate,
/// as rustc's FxHash, like the writer's). Its low bits are weak; `mix`
/// it for a table, or take its top bits after a multiply.
/// `word` is `short_word(v)` when `v` is at most eight bytes.
fn quick_hash(v: &[u8], word: u64) -> u64 {
    let mut h = v.len() as u64;
    let mut add = |w: u64| h = (h.rotate_left(5) ^ w).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    if v.len() <= 8 {
        add(word);
        return h;
    }
    let mut chunks = v.chunks_exact(8);
    for c in &mut chunks {
        add(u64::from_le_bytes(c.try_into().unwrap_or_default()));
    }
    add(short_word(chunks.remainder()));
    h
}

/// The bytes of `v` (at most eight) as a little-endian word, zero-padded:
/// two values of one length are equal exactly when their words are.
fn short_word(v: &[u8]) -> u64 {
    let n = v.len();
    let u16_at = |i: usize| u16::from_le_bytes([v[i], v[i + 1]]) as u64;
    let u32_at = |i: usize| u32::from_le_bytes([v[i], v[i + 1], v[i + 2], v[i + 3]]) as u64;
    match n {
        0 => 0,
        1 => v[0] as u64,
        2 => u16_at(0),
        3 => u16_at(0) | (v[2] as u64) << 16,
        // Two overlapping reads; the overlap holds the same bytes.
        4..=7 => u32_at(0) | u32_at(n - 4) << (8 * (n - 4)),
        _ => u64::from_le_bytes([v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7]]),
    }
}

/// MurmurHash3's 64-bit finalizer: every bit of the result depends on
/// every bit of `h`.
fn mix(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^ (h >> 33)
}

/// A hasher for keys that are already hashes.
#[derive(Default)]
struct Mixed(u64);

impl Hasher for Mixed {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 << 8) | b as u64;
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// The missing code of an R double: 0 for a number, 1 for `.` (NA_real_
/// or any other NaN), 2 to 27 for a tagged `.a` to `.z`.
fn r_code(x: f64) -> u8 {
    if !x.is_nan() {
        return 0;
    }
    let bits = x.to_bits();
    let tag = ((bits >> 32) & 0xff) as u8;
    if bits as u32 == 1954 && tag.is_ascii_lowercase() {
        tag - b'a' + 2
    } else {
        missing::SYSTEM
    }
}

/// The bytes of element `i` of a character vector; `""` for `NA`. R
/// strings hold no NUL. The writer checks they are UTF-8.
///
/// # Safety
/// `x` is a character vector with more than `i` elements, alive for 'a.
unsafe fn r_string<'a>(x: Sexp, i: usize) -> &'a [u8] {
    let s = STRING_ELT(x, i as isize);
    if s == R_NaString {
        b""
    } else {
        // R keeps each string's length, so no strlen over long texts.
        slice(R_CHAR(s) as *const u8, Rf_xlength(s).max(0) as usize)
    }
}

/// The rows of the character vector `x` for the writer. A column
/// dtaparser read and has not made is read from its packed text, so no
/// R string is made and it stays packed; a made one through its plain
/// vector; any other through `STRING_ELT` (init.c materialised it).
///
/// # Safety
/// `x` is a character vector of `nobs` rows, alive for 'a.
unsafe fn string_values<'a>(x: Sexp, nobs: usize) -> Values<'a> {
    let (mut bytes, mut ends, mut codes) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
    match dtaparser_packed_parts(x, &mut bytes, &mut ends, &mut codes) {
        1 => {
            let n = Rf_xlength(ends).max(0) as usize;
            let ends = slice(REAL(ends) as *const f64, n);
            let len = Rf_xlength(bytes).max(0) as usize;
            let text = if len == 0 { &[][..] } else { slice(RAW(bytes) as *const u8, len) };
            let codes = (TYPEOF(codes) == INTSXP).then(|| slice(INTEGER(codes) as *const c_int, nobs));
            Values::Strings(Box::new(move |r| {
                // read_dta wrote the codes and ends, and strings.c the codes
                // of a subset, so they are in range; a missing row is "",
                // as NA is.
                let j = match codes {
                    Some(c) if c[r] == NA_INTEGER => return &[][..],
                    Some(c) => c[r] as usize,
                    None => r,
                };
                let from = if j == 0 { 0 } else { ends[j - 1] as usize };
                &text[from..ends[j] as usize]
            }))
        }
        2 => Values::Strings(Box::new(move |r| unsafe { r_string(bytes, r) })),
        _ => Values::Strings(Box::new(move |r| unsafe { r_string(x, r) })),
    }
}

/// The strings of a character vector save_dta made UTF-8; one that is
/// not (marked "bytes", say) is an error, not "".
///
/// # Safety
/// `x` is a character vector, alive for 'a.
unsafe fn r_strings<'a>(x: Sexp) -> Res<Vec<&'a str>> {
    (0..Rf_xlength(x).max(0) as usize)
        .map(|i| {
            let b = r_string(x, i);
            std::str::from_utf8(b).map_err(|_| Fail::Message(format!("\"{}\" is not UTF-8", String::from_utf8_lossy(b))))
        })
        .collect()
}

/// Write the data frame `spec` describes (see save_dta.R) to `path`.
///
/// # Safety
/// `spec` is the list save_dta builds; `path` a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn dtaparser_write(
    path: *const c_char,
    spec: Sexp,
    threads: c_int,
    err: *mut c_char,
    err_len: usize,
) -> c_int {
    let path = c_path(path);
    guard(err, err_len, || {
        if Rf_xlength(spec) < 13 {
            return Err(Fail::Message("internal: the write spec is too short".into()));
        }
        let elt = |i: isize| unsafe { VECTOR_ELT(spec, i) };
        let (columns, names, storage, formats, labels, label_sets) = (elt(0), elt(1), elt(2), elt(3), elt(4), elt(5));
        let (sets, data_label, timestamp, notes) = (elt(6), elt(7), elt(8), elt(9));
        let (chars, sort_order, rows) = (elt(10), elt(11), elt(12));
        let names = r_strings(names)?;
        let storage = r_strings(storage)?;
        let (formats, labels, label_sets) = (r_strings(formats)?, r_strings(labels)?, r_strings(label_sets)?);
        // nrow(data): a data frame of no columns has rows too.
        let nobs = if TYPEOF(rows) == REALSXP && Rf_xlength(rows) == 1 { *REAL(rows) } else { f64::NAN };
        let count = || Fail::Message("the data frame's row count is not a count".into());
        if !(nobs >= 0.0 && nobs.fract() == 0.0 && nobs < 2f64.powi(53)) {
            return Err(count());
        }
        let nobs = usize::try_from(nobs as u64).map_err(|_| count())?;

        let mut variables = Vec::with_capacity(names.len());
        for (i, name) in names.iter().enumerate() {
            let col = VECTOR_ELT(columns, i as isize);
            if Rf_xlength(col).max(0) as usize != nobs {
                return Err(Fail::Message("columns differ in length".into()));
            }
            let (storage, values) = if TYPEOF(col) == STRSXP {
                (StorageType::Str(1), string_values(col, nobs))
            } else {
                let storage = match storage[i] {
                    "byte" => StorageType::Byte,
                    "int" => StorageType::Int,
                    "long" => StorageType::Long,
                    "float" => StorageType::Float,
                    "double" => StorageType::Double,
                    other => return Err(Fail::Message(format!("{name}: unknown storage type \"{other}\""))),
                };
                // Integers and logicals are read in place; their NA is `.`.
                let values: Values = match TYPEOF(col) {
                    INTSXP | LGLSXP => {
                        let p = if TYPEOF(col) == INTSXP { INTEGER(col) } else { LOGICAL(col) };
                        let x = slice(p, nobs);
                        Values::numbers_by_row(move |r| {
                            if x[r] == c_int::MIN { (f64::NAN, missing::SYSTEM) } else { (x[r] as f64, 0) }
                        })
                    }
                    REALSXP => {
                        let x = slice(REAL(col), nobs);
                        Values::numbers_by_row(move |r| (x[r], r_code(x[r])))
                    }
                    _ => return Err(Fail::Message(format!("{name}: cannot write this column type"))),
                };
                (storage, values)
            };
            variables.push(WriteVariable {
                name: name.to_string(),
                storage,
                format: formats[i].to_string(),
                label: labels[i].to_string(),
                value_labels: label_sets[i].to_string(),
                values,
            });
        }

        let mut value_labels = Vec::new();
        for s in 0..Rf_xlength(sets).max(0) {
            let set = VECTOR_ELT(sets, s);
            let name = r_strings(VECTOR_ELT(set, 0))?.first().copied().unwrap_or("").to_string();
            let codes = VECTOR_ELT(set, 1);
            let codes = slice(REAL(codes), Rf_xlength(codes).max(0) as usize);
            let texts = r_strings(VECTOR_ELT(set, 2))?;
            let labels = codes
                .iter()
                .zip(texts)
                .map(|(&v, t)| ValueLabel { value: v, missing: r_code(v), text: t.to_string() })
                .collect();
            value_labels.push(ValueLabelSet { name, labels });
        }

        let notes = r_strings(notes)?;
        let (char_vars, char_names, char_values) =
            (r_strings(VECTOR_ELT(chars, 0))?, r_strings(VECTOR_ELT(chars, 1))?, r_strings(VECTOR_ELT(chars, 2))?);
        let mut characteristics: Vec<Characteristic> = char_vars
            .iter()
            .zip(&char_names)
            .zip(&char_values)
            .map(|((v, n), x)| Characteristic { variable: v.to_string(), name: n.to_string(), value: x.to_string() })
            .collect();
        if !notes.is_empty() {
            let note = |n: usize, value: &str| Characteristic {
                variable: "_dta".into(),
                name: format!("note{n}"),
                value: value.into(),
            };
            characteristics.push(note(0, &notes.len().to_string()));
            characteristics.extend(notes.iter().enumerate().map(|(i, v)| note(i + 1, v)));
        }

        // 0-based indices; save_dta checked them.
        let sort_order: Vec<usize> = match Rf_xlength(sort_order).max(0) as usize {
            0 => Vec::new(),
            n => slice(INTEGER(sort_order), n).iter().map(|&i| i as usize).collect(),
        };
        let data = Dataset {
            nobs,
            label: r_strings(data_label)?.first().copied().unwrap_or("").to_string(),
            timestamp: r_strings(timestamp)?.first().copied().unwrap_or("").to_string(),
            variables,
            value_labels,
            characteristics,
            sort_order,
        };
        // Written beside the file and renamed over it when whole, so a
        // failed write leaves the file that was there.
        let options = WriteOptions { threads: threads.max(0) as usize, ..WriteOptions::default() };
        dta::write_file(&path, &data, &options).map_err(|e| Fail::Message(format!("{}: {e}", path.display())))?;
        Ok(())
    })
}

