//! A read that ends before the last row indexes only the strLs its rows
//! need (ADR 0064). It gives what a read with the whole index gives, or
//! an error, whatever order the strLs are stored in and whatever was read
//! before it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use dta::{write, Bytes, Column, Dataset, ErrorKind, Options, Reader, Source, StorageType, Values, WriteVariable, SKIPPED};

/// What a source was asked for, and what to do to its reads.
#[derive(Default)]
struct Log {
    reads: Vec<(u64, u64)>,
    /// Fail this read, counted from 0.
    fail: Option<usize>,
    /// Fill this read with zeros.
    blank: Option<usize>,
}

impl Log {
    fn bytes(&self) -> u64 {
        self.reads.iter().map(|r| r.1).sum()
    }
}

struct Watched {
    bytes: Arc<Vec<u8>>,
    log: Arc<Mutex<Log>>,
}

impl Source for Watched {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> dta::Result<()> {
        let mut log = self.log.lock().unwrap();
        log.reads.push((offset, buf.len() as u64));
        let k = Some(log.reads.len() - 1);
        if log.fail == k {
            return Err(std::io::Error::other("dropped").into());
        }
        Bytes(&self.bytes[..]).read_at(offset, buf)?;
        if log.blank == k {
            buf.fill(0);
        }
        Ok(())
    }
}

fn watched(bytes: &Arc<Vec<u8>>) -> (Reader<Watched>, Arc<Mutex<Log>>) {
    let log = Arc::new(Mutex::new(Log::default()));
    let r = Reader::open(Watched { bytes: bytes.clone(), log: log.clone() }, Options::default()).unwrap();
    *log.lock().unwrap() = Log::default();
    (r, log)
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }
}

type Value = (Vec<u8>, bool);

/// Rows of two strL variables, columns 1 and 2: `a`, a text of its own in
/// most rows, and `b`, mostly from a small pool, some of it binary.
fn values(n: usize, len: usize) -> [Vec<Value>; 2] {
    let a = (0..n).map(|i| (if i % 7 == 3 { vec![] } else { format!("row {i} {}", "x".repeat(len + i % 50)).into_bytes() }, false)).collect();
    let pool: Vec<Value> = (0..9u8).map(|i| (vec![i + 1; 40 + 20 * i as usize], i % 3 == 1)).collect();
    let b = (0..n).map(|i| if i % 5 == 0 { (format!("b{i}").into_bytes(), false) } else { pool[i * i % 9].clone() }).collect();
    [a, b]
}

fn file(values: &[Vec<Value>; 2]) -> Vec<u8> {
    let variable = |name: &str, storage, values| WriteVariable {
        name: name.into(),
        storage,
        format: String::new(),
        label: String::new(),
        value_labels: String::new(),
        values,
    };
    let strl = |k: usize| Values::StrLs(Box::new(move |i| (values[k][i].0.as_slice(), values[k][i].1)));
    let data = Dataset {
        nobs: values[0].len(),
        label: String::new(),
        timestamp: String::new(),
        variables: vec![
            variable("id", StorageType::Double, Values::numbers_by_row(|i| (i as f64, 0))),
            variable("a", StorageType::StrL, strl(0)),
            variable("b", StorageType::StrL, strl(1)),
        ],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    };
    let mut bytes = Vec::new();
    write(&data, &mut bytes).unwrap();
    bytes
}

/// Where each record of a release 118 little-endian file starts, and the
/// section's end.
fn records(bytes: &[u8]) -> (Vec<usize>, usize) {
    let find = |needle: &[u8]| bytes.windows(needle.len()).position(|w| w == needle).unwrap();
    let (mut at, end) = (find(b"<strls>") + 7, find(b"</strls>"));
    let mut starts = Vec::new();
    while at < end {
        starts.push(at);
        at += 20 + u32::from_le_bytes(bytes[at + 16..at + 20].try_into().unwrap()) as usize;
    }
    (starts, end)
}

fn id_of(bytes: &[u8], at: usize) -> (u32, u64) {
    (u32::from_le_bytes(bytes[at + 3..at + 7].try_into().unwrap()), u64::from_le_bytes(bytes[at + 7..at + 15].try_into().unwrap()))
}

fn set_id(bytes: &mut [u8], at: usize, (v, o): (u32, u64)) {
    bytes[at + 3..at + 7].copy_from_slice(&v.to_le_bytes());
    bytes[at + 7..at + 15].copy_from_slice(&o.to_le_bytes());
}

/// The file with its records in another order.
fn reordered(bytes: &[u8], order: impl FnOnce(&mut Vec<usize>)) -> Vec<u8> {
    let (starts, end) = records(bytes);
    let mut order_of = starts.clone();
    order(&mut order_of);
    let mut out = bytes[..starts[0]].to_vec();
    for at in order_of {
        let next = starts.iter().copied().find(|&s| s > at).unwrap_or(end);
        out.extend_from_slice(&bytes[at..next]);
    }
    out.extend_from_slice(&bytes[end..]);
    out
}

fn value(column: &Column, i: usize) -> Value {
    let Column::Strings { binary, .. } = column else { panic!("a string column") };
    (column.bytes(i).to_vec(), binary[i])
}

/// `rows` of columns 1 and 2, as `values` has them.
fn assert_rows(got: &[Column], values: &[Vec<Value>; 2], rows: impl Iterator<Item = usize> + Clone, what: &str) {
    for (k, column) in got.iter().enumerate() {
        assert_eq!(column.len(), rows.clone().count(), "{what}");
        for (i, row) in rows.clone().enumerate() {
            assert_eq!(value(column, i), values[k][row], "{what}: column {} row {row}", k + 1);
        }
    }
}

fn empty() -> Vec<Column> {
    (0..2).map(|_| Column::Strings { bytes: vec![], ends: vec![], binary: vec![], ids: vec![] }).collect()
}

#[test]
fn first_rows_read_only_the_strls_they_need() {
    let values = values(20_000, 200);
    let bytes = Arc::new(file(&values));
    let (mut r, log) = watched(&bytes);
    assert_rows(&r.read(&[1, 2], 0, 100).unwrap(), &values, 0..100, "first");
    // The rows, a first window of 64 KiB, and the 100 rows' strLs.
    let first = log.lock().unwrap().bytes();
    assert!(first < 150_000, "{first} bytes read of a file of {}", bytes.len());
    // Page after page scans the section once in all, as a reader that
    // indexes it first does, not once a page.
    let read = |r: &mut Reader<Watched>, log: &Mutex<Log>| {
        for at in (100..20_000).step_by(100) {
            assert_rows(&r.read(&[1, 2], at as u64, 100).unwrap(), &values, at..at + 100, "page");
        }
        let log = log.lock().unwrap();
        (log.bytes(), log.reads.len())
    };
    let pages = read(&mut r, &log);
    let (mut r, log) = watched(&bytes);
    r.strl_index_bytes().unwrap();
    let indexed = read(&mut r, &log);
    assert!(pages.0 <= indexed.0 + 150_000 && pages.1 <= indexed.1 + 8, "bytes and reads: {pages:?}, {indexed:?} with an index");
}

#[test]
fn any_order_of_strls_and_of_reads_gives_the_same_values() {
    let n = 400;
    let values = values(n, 60);
    let ordered = file(&values);
    let mut rng = Rng(1);
    type Order = Box<dyn FnOnce(&mut Vec<usize>)>;
    let by_variable = {
        let bytes = ordered.clone();
        move |s: &mut Vec<usize>| s.sort_by_key(|&at| id_of(&bytes, at))
    };
    let mut shuffle = Rng(7);
    let orders: Vec<(&str, Order)> = vec![
        ("by row", Box::new(|_| ())),
        ("by variable", Box::new(by_variable)),
        ("reversed", Box::new(|s| s.reverse())),
        ("shuffled", Box::new(move |s| (1..s.len()).for_each(|i| s.swap(i, shuffle.below(i + 1))))),
        ("first two swapped", Box::new(|s| s.swap(0, 1))),
        ("last to the middle", Box::new(|s| { let last = s.pop().unwrap(); s.insert(s.len() / 2, last) })),
    ];
    for (what, order) in orders {
        let bytes = Arc::new(reordered(&ordered, order));
        let index = watched(&bytes).0.strl_index_bytes().unwrap();
        for round in 0..40 {
            // Chunks of a few rows, or one.
            let options = Options { chunk_bytes: [600, 1 << 20][round % 2], ..Options::default() };
            let mut r = Reader::open(Bytes(&bytes[..]), options).unwrap();
            for _ in 0..6 {
                let (start, budget) = (rng.below(n), [None, Some(500 + rng.below(20_000))][rng.below(2)]);
                let most = [5, 60, n][rng.below(3)].min(n - start);
                let count = 1 + rng.below(most);
                match rng.below(8) {
                    0 | 1 => assert_rows(&r.read(&[1, 2], start as u64, count as u64).unwrap(), &values, start..start + count, what),
                    2 | 3 => {
                        let rows: Vec<u64> = (0..count).map(|_| rng.below(n) as u64).collect();
                        let mut into = empty();
                        let done = r.read_rows_into(&[1, 2], &rows, budget, &mut into).unwrap();
                        assert_rows(&into, &values, rows[..done].iter().map(|&r| r as usize), what);
                    }
                    4 if round % 4 == 0 => assert_eq!(r.strl_index_bytes().unwrap(), index, "{what}"),
                    // One read of several calls, forward or anywhere: a
                    // row without bytes repeats a strL that the ids given
                    // before, by an index still growing, name.
                    _ => {
                        r.identify_strls(true);
                        let mut met: [HashMap<u64, Value>; 2] = Default::default();
                        let mut at = start;
                        for _ in 0..8 {
                            let mut into = empty();
                            let got = r.read_into(&[1, 2], at as u64, (count.min(n - at)) as u64, budget, &mut into).unwrap() as usize;
                            for (k, column) in into.iter().enumerate() {
                                let Column::Strings { ids, .. } = column else { panic!("a string column") };
                                for (i, &id) in ids.iter().enumerate() {
                                    let want = &values[k][at + i];
                                    if id & SKIPPED != 0 {
                                        assert_eq!(&met[k][&(id & !SKIPPED)], want, "{what}: row {}", at + i);
                                    } else {
                                        assert_eq!(&value(column, i), want, "{what}: row {}", at + i);
                                        assert!(want.0.len() < 64 || want.1 || !met[k].contains_key(&id), "{what}: row {} comes in full again", at + i);
                                        assert_eq!(met[k].entry(id).or_insert(want.clone()), want, "{what}: id {id}");
                                    }
                                }
                            }
                            at = if rng.below(3) == 0 || at + got >= n { rng.below(n) } else { at + got };
                        }
                        r.identify_strls(false);
                    }
                }
            }
        }
    }
}

/// Every row read alone, by a reader of its own and by one that read the
/// rows before it: right, or an error.
fn right_or_error(bytes: &[u8], values: &[Vec<Value>; 2], what: &str) {
    let mut before = Reader::open(Bytes(bytes), Options::default()).unwrap();
    for (row, wants) in values[0].iter().zip(&values[1]).enumerate() {
        for (c, want) in [(1, wants.0), (2, wants.1)] {
            let mut alone = Reader::open(Bytes(bytes), Options::default()).unwrap();
            let got = [&mut alone, &mut before].map(|r| r.read(&[c], row as u64, 1).ok().map(|got| value(&got[0], 0)));
            for got in got.iter().flatten() {
                assert_eq!(got, want, "{what}: column {c} row {row}");
            }
            assert_eq!(got[0], got[1], "{what}: column {c} row {row} after other reads");
        }
    }
}

#[test]
fn a_damaged_id_never_gives_a_row_anothers_text() {
    // Whichever strL a wrong id names, the records are out of order, or
    // the strL itself is missing, for each row it could mislead.
    let values = values(12, 5);
    let bytes = file(&values);
    let (starts, _) = records(&bytes);
    let mut unseen = 0;
    for &at in &starts {
        for v in 0..5 {
            for o in 0..15 {
                if (v, o) == id_of(&bytes, at) {
                    continue;
                }
                let mut damaged = bytes.clone();
                set_id(&mut damaged, at, (v, o));
                right_or_error(&damaged, &values, &format!("record at {at} as {v}, {o}"));
                let mut r = Reader::open(Bytes(&damaged[..]), Options::default()).unwrap();
                assert!(r.read(&[1, 2], 0, 12).is_err(), "a read of every row sees it");
                unseen += usize::from(r.read(&[1, 2], 0, 1).is_ok());
            }
        }
    }
    assert!(unseen > 0, "damage past a read's rows does not stop it");
}

#[test]
fn a_damaged_length_is_an_error_even_for_the_last_strl_needed() {
    let values = values(8, 5);
    let bytes = file(&values);
    let (starts, end) = records(&bytes);
    for (i, &at) in starts.iter().enumerate() {
        let next = starts.get(i + 1).copied().unwrap_or(end);
        for len in 0..next - at + 30 {
            // A length that ends at a later record swallows the records
            // between, which nothing in the file shows.
            if starts.contains(&(at + 20 + len)) || at + 20 + len == end {
                continue;
            }
            let mut damaged = bytes.clone();
            damaged[at + 16..at + 20].copy_from_slice(&(len as u32).to_le_bytes());
            right_or_error(&damaged, &values, &format!("record {i} with length {len}"));
        }
    }
}

#[test]
fn a_strl_listed_twice_is_an_error_once_a_read_needs_that_far() {
    let n = 1000;
    let values = values(n, 60);
    let bytes = file(&values);
    let (starts, _) = records(&bytes);
    let mut damaged = bytes.clone();
    let twice = starts[starts.len() / 2];
    set_id(&mut damaged, twice, id_of(&bytes, starts[0]));
    let mut r = Reader::open(Bytes(damaged), Options::default()).unwrap();
    // The first of the two is where the file's order puts it.
    assert_rows(&r.read(&[1, 2], 0, 50).unwrap(), &values, 0..50, "before");
    let twice = |r: dta::Result<()>| assert!(r.as_ref().is_err_and(|e| e.message.contains("two strLs")), "{r:?}");
    twice(r.read(&[1, 2], 900, 50).map(drop));
    twice(r.read(&[1, 2], 0, n as u64).map(drop));
    twice(r.read(&[1, 2], n as u64 - 1, 1).map(drop));
    twice(r.strl_index_bytes().map(drop));
    // An error leaves nothing behind that another read would take.
    assert_rows(&r.read(&[1, 2], 0, 50).unwrap(), &values, 0..50, "after");
}

#[test]
fn a_read_of_the_last_row_sees_damage_past_the_strls_it_needs() {
    // The last row repeats earlier rows' strLs; the last record is the
    // row before's, and of no known type.
    let values = values(18, 5);
    let mut bytes = file(&values);
    let last = *records(&bytes).0.last().unwrap();
    assert_eq!(id_of(&bytes, last).1, 17);
    bytes[last + 15] = 77;
    let mut r = Reader::open(Bytes(bytes), Options::default()).unwrap();
    assert_rows(&r.read(&[1, 2], 5, 3).unwrap(), &values, 5..8, "earlier rows");
    for (start, count) in [(17, 1), (16, 1), (0, 18)] {
        let e = r.read(&[1, 2], start, count).unwrap_err();
        assert!(e.message.contains("unknown strL type 77"), "{e}");
    }
}

#[test]
fn a_scan_goes_on_after_a_failed_read_and_starts_again_after_bad_bytes() {
    let n = 20_000;
    let values = values(n, 200);
    let bytes = Arc::new(file(&values));
    let section = records(&bytes).0[0] as u64;
    let mut blanked = 0;
    // Up to a middle page, and to the end.
    for start in [n / 2, n - 100] {
        let rows = start..start + 100;
        let read = |r: &mut Reader<Watched>| r.read(&[1, 2], start as u64, 100);
        let (mut r, log) = watched(&bytes);
        read(&mut r).unwrap();
        let Log { reads, .. } = std::mem::take(&mut *log.lock().unwrap());
        let clean: u64 = reads.iter().map(|r| r.1).sum();
        for (k, &(offset, len)) in reads.iter().enumerate() {
            let (mut r, log) = watched(&bytes);
            log.lock().unwrap().fail = Some(k);
            assert_eq!(read(&mut r).unwrap_err().kind, ErrorKind::Io);
            assert_rows(&read(&mut r).unwrap(), &values, rows.clone(), "retried");
            // The read that failed again, and the rows, but not the
            // windows before it.
            let again = log.lock().unwrap().bytes();
            assert!(again <= clean + (1 << 20) + 200_000, "read {k}: {again} bytes, {clean} without a failure");
            // A window of the scan that is not what the file holds.
            if offset >= section && len >= 64 << 10 {
                let (mut r, log) = watched(&bytes);
                log.lock().unwrap().blank = Some(k);
                assert_eq!(read(&mut r).unwrap_err().kind, ErrorKind::Corrupt);
                assert_rows(&read(&mut r).unwrap(), &values, rows.clone(), "after bad bytes");
                blanked += 1;
            }
        }
    }
    assert!(blanked > 4, "{blanked} windows blanked");
}

#[test]
fn every_release_and_byte_order_reads_windows_as_it_reads_the_whole() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../compat/fixtures");
    let mut seen = Vec::new();
    for path in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "dta")) {
        let bytes = std::fs::read(&path).unwrap();
        let open = || Reader::open(Bytes(&bytes[..]), Options::default()).unwrap();
        let mut whole = open();
        let (meta, n) = (whole.metadata().clone(), whole.metadata().nobs);
        for (c, _) in meta.variables.iter().enumerate().filter(|(_, v)| v.storage == StorageType::StrL) {
            let all = &whole.read(&[c], 0, n).unwrap()[0];
            for start in 0..n {
                for count in 1..=n - start {
                    let got = &open().read(&[c], start, count).unwrap()[0];
                    for i in 0..count as usize {
                        assert_eq!(value(got, i), value(all, start as usize + i), "{} row {}", path.display(), start as usize + i);
                    }
                }
            }
            seen.push((meta.release, format!("{:?}", meta.byte_order)));
        }
    }
    for release in [117, 118, 119] {
        for order in ["Little", "Big"] {
            assert!(seen.iter().any(|(r, o)| *r == release && o == order), "a {release} {order}-endian file");
        }
    }
}
