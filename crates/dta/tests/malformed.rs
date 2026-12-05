//! Crafted files whose header fields are consistent but whose contents
//! would make the reader do far more work, or hold far more memory, than
//! the file's size justifies. Each is an error, or is read with work and
//! memory in proportion to the file.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use dta::{write, Bytes, Column, Dataset, Options, Reader, Source, StorageType, ValueLabel, ValueLabelSet, Values, WriteVariable};

fn written(data: &Dataset) -> Vec<u8> {
    let mut bytes = Vec::new();
    write(data, &mut bytes).unwrap();
    bytes
}

fn empty_dataset<'a>() -> Dataset<'a> {
    Dataset {
        nobs: 0,
        label: String::new(),
        timestamp: String::new(),
        variables: vec![],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    }
}

fn find(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).position(|w| w == needle).unwrap()
}

#[test]
fn value_labels_sharing_one_long_text_are_not_copied_once_each() {
    // A set of n labels, each 3 bytes and a NUL; then every offset points
    // at 0 and the NULs are overwritten, so each label would be the whole
    // text pool: n * 4n bytes from a table of 12n.
    let n = 4000;
    let mut data = empty_dataset();
    data.value_labels = vec![ValueLabelSet {
        name: "big".into(),
        labels: (0..n).map(|i| ValueLabel { value: i as f64, missing: 0, text: "abc".into() }).collect(),
    }];
    let mut bytes = written(&data);
    // Release 118: <lbl>, length (4), name (129), padding (3), then the
    // table: count, text length, offsets, values, text.
    let table = find(&bytes, b"<lbl>") + 5 + 4 + 129 + 3;
    let offs = table + 8;
    bytes[offs..offs + 4 * n].fill(0);
    let txt = offs + 8 * n;
    bytes[txt..txt + 4 * n - 1].fill(b'x');
    let file_len = bytes.len();
    let mut r = Reader::open(Bytes(bytes), Options::default()).unwrap();
    if let Ok(sets) = r.value_labels() {
        let total: usize = sets.iter().flat_map(|s| &s.labels).map(|l| l.text.len()).sum();
        assert!(total <= 4 * file_len, "{total} bytes of label text from a {file_len}-byte file");
    }
}

/// A file of no variables that claims `nobs` rows: nothing in it bounds
/// the count, since its rows take no bytes.
fn no_variables(nobs: u64) -> Vec<u8> {
    let mut bytes = written(&empty_dataset());
    let at = find(&bytes, b"<N>") + 3;
    let order = &bytes[find(&bytes, b"<byteorder>") + 11..][..3];
    let n = if order == b"LSF" { nobs.to_le_bytes() } else { nobs.to_be_bytes() };
    bytes[at..at + 8].copy_from_slice(&n);
    bytes
}

#[test]
fn rows_of_no_variables_are_not_read_a_chunk_at_a_time() {
    // A 538-byte file can claim 2^64 rows: read chunk by chunk, reading
    // no columns of them would take hours.
    let nobs = 1u64 << 40;
    let mut r = Reader::open(Bytes(no_variables(nobs)), Options::default()).unwrap();
    assert_eq!(r.metadata().nobs, nobs);
    let mut calls = 0;
    let n = r.read_chunks(&[], 0, nobs, None, |_, _| {
        calls += 1;
        Ok(())
    });
    assert_eq!(n.unwrap(), nobs);
    assert!(calls <= 1, "{calls} chunks of no columns");
    assert_eq!(r.read_chunks(&[], 0, nobs, Some(1 << 20), |_, _| Ok(())).unwrap(), nobs);
}

/// A file in memory that counts the bytes read from it.
struct Counted {
    bytes: Vec<u8>,
    read: Arc<AtomicU64>,
}

impl Source for Counted {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> dta::Result<()> {
        self.read.fetch_add(buf.len() as u64, Ordering::Relaxed);
        Bytes(&self.bytes[..]).read_at(offset, buf)
    }
}

/// A strL variable of `n` distinct 100-byte values, its records stored in
/// the order `order` gives (the writer's record `order(i)` in place i).
fn strls_in_order(n: usize, order: impl Fn(usize) -> usize) -> (Vec<u8>, Vec<String>) {
    let values: Vec<String> = (0..n).map(|i| format!("{i:0100}")).collect();
    let mut bytes = {
        let mut data = empty_dataset();
        data.nobs = n;
        data.variables = vec![WriteVariable {
            name: "s".into(),
            storage: StorageType::StrL,
            format: String::new(),
            label: String::new(),
            value_labels: String::new(),
            values: Values::StrLs(Box::new(|i| (values[i].as_bytes(), false))),
        }];
        written(&data)
    };
    let start = find(&bytes, b"<strls>") + 7;
    let end = find(&bytes, b"</strls>");
    let size = (end - start) / n;
    assert_eq!(size * n, end - start, "records of one size");
    let records = bytes[start..end].to_vec();
    for i in 0..n {
        let from = order(i) * size;
        bytes[start + i * size..start + (i + 1) * size].copy_from_slice(&records[from..from + size]);
    }
    (bytes, values)
}

#[test]
fn strls_stored_out_of_order_are_not_read_over_and_over() {
    // Records were read in shared windows of up to 1 MiB from the one a
    // row needs onward; with the records in reverse (or any scattered)
    // order, each row read a new window, mostly of records read before:
    // some 3,700 times the file.
    let n = 8000;
    let orders: [(&str, Box<dyn Fn(usize) -> usize>); 2] = [("reversed", Box::new(move |i| n - 1 - i)), ("shuffled", Box::new(move |i| i * 4099 % n))];
    for (what, order) in orders {
        let (bytes, values) = strls_in_order(n, order);
        let file_len = bytes.len() as u64;
        let count = Arc::new(AtomicU64::new(0));
        let mut r = Reader::open(Counted { bytes, read: count.clone() }, Options::default()).unwrap();
        let cols = r.read(&[0], 0, n as u64).unwrap();
        let Column::Strings { bytes: text, ends, .. } = &cols[0] else { panic!("a string column") };
        for (i, v) in values.iter().enumerate() {
            let from = if i == 0 { 0 } else { ends[i - 1] };
            assert_eq!(&text[from..ends[i]], v.as_bytes(), "{what} row {i}");
        }
        // Some 4 MiB of shared reads are allowed before they must pay.
        let read = count.load(Ordering::Relaxed);
        assert!(read <= 16 * file_len, "{what}: read {read} bytes of a {file_len}-byte file");
    }
}
