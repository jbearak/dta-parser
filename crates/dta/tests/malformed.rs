//! Crafted files whose header fields are consistent but whose contents
//! would make the reader do far more work, or hold far more memory, than
//! the file's size justifies. Each is an error, or is read with work and
//! memory in proportion to the file.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use dta::{write, Bytes, Column, Dataset, Options, Reader, Source, StorageType, ValueLabel, ValueLabelSet, Values, WriteVariable, SKIPPED};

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
    // Record i in place (a * i + b) % n.
    for (what, a, b) in [("reversed", n - 1, n - 1), ("shuffled", 4099, 0)] {
        let (bytes, values) = strls_in_order(n, |i| (a * i + b) % n);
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

/// A strL variable whose rows cycle through `values`, each stored once
/// (the writer points every repeat at one record).
fn repeated_strls(values: &[Vec<u8>], n: usize) -> Vec<u8> {
    let mut data = empty_dataset();
    data.nobs = n;
    data.variables = vec![WriteVariable {
        name: "s".into(),
        storage: StorageType::StrL,
        format: String::new(),
        label: String::new(),
        value_labels: String::new(),
        values: Values::StrLs(Box::new(move |i| (values[i % values.len()].as_slice(), false))),
    }];
    written(&data)
}

#[test]
fn identified_strls_give_a_repeated_strl_once_per_read() {
    // Rows repeating one long strL: copied to each row, a file of about a
    // megabyte took dtaparser 7.7 GB. Identified, each strL's bytes come
    // once per read, across chunks and calls, and later rows by id.
    let values = vec![vec![b'a'; 100_000], b"short".to_vec(), vec![b'b'; 50_000]];
    let n = 3000;
    let bytes = repeated_strls(&values, n);
    let options = Options { chunk_bytes: 4096, ..Options::default() };
    let mut r = Reader::open(Bytes(bytes), options).unwrap();
    // As dtaparser reads: chunk by chunk.
    r.identify_strls(true);
    let mut given = 0usize;
    let mut first: std::collections::HashMap<u64, Vec<u8>> = Default::default();
    let mut rows = 0;
    r.read_chunks(&[0], 0, n as u64, None, |at, chunk| {
        let Column::Strings { ends, ids, .. } = &chunk[0] else { panic!("a string column") };
        assert_eq!(ids.len(), ends.len());
        for (i, &id) in ids.iter().enumerate() {
            let value = chunk[0].bytes(i);
            given += value.len();
            let want = &values[(at + i) % values.len()];
            let (skipped, id) = (id & SKIPPED != 0, id & !SKIPPED);
            // A strL under 64 bytes comes in every row.
            assert_eq!(skipped, first.contains_key(&id) && want.len() >= 64, "row {}", at + i);
            if skipped {
                assert!(value.is_empty(), "row {} repeats a strL but has bytes", at + i);
                assert_eq!(&first[&id], want);
            } else {
                assert_eq!(value, &want[..]);
                first.insert(id, value.to_vec());
            }
        }
        rows += ends.len();
        Ok(())
    })
    .unwrap();
    assert_eq!(rows, n);
    assert_eq!(given, 100_000 + 50_000 + 5 * (n / 3));
    // As the wasm module reads: calls with a budget, one read. The budget
    // counts a repeat as nothing, so a call is not cut to a row or two.
    r.identify_strls(true);
    let mut into = vec![Column::Strings { bytes: vec![], ends: vec![], binary: vec![], ids: vec![] }];
    let mut calls = 0;
    let mut done = 0;
    while done < n as u64 {
        into[0].clear();
        done += r.read_into(&[0], done, n as u64 - done, Some(200_000), &mut into).unwrap();
        calls += 1;
    }
    assert!(calls <= 3, "{calls} calls");
    // A new read gives each strL's bytes again.
    r.identify_strls(true);
    into[0].clear();
    r.read_into(&[0], 0, 3, None, &mut into).unwrap();
    r.identify_strls(true);
    into[0].clear();
    r.read_into(&[0], 3, 3, None, &mut into).unwrap();
    for (i, v) in values.iter().enumerate() {
        assert_eq!(into[0].bytes(i), &v[..]);
    }
    // Not identified: every row has its bytes, as before.
    r.identify_strls(false);
    let cols = r.read(&[0], 0, 6).unwrap();
    let Column::Strings { ids, .. } = &cols[0] else { panic!("a string column") };
    assert!(ids.is_empty());
    for i in 0..6 {
        assert_eq!(cols[0].bytes(i), &values[i % 3][..]);
    }
}

/// Counts the source's reads.
struct Calls {
    bytes: Vec<u8>,
    calls: Arc<AtomicU64>,
}

impl Source for Calls {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> dta::Result<()> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Bytes(&self.bytes[..]).read_at(offset, buf)
    }
}

#[test]
fn many_characteristics_before_117_are_found_in_few_reads() {
    // One read per record took seconds a megabyte of empty records.
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../compat/fixtures/haven_114.dta");
    let fixture = std::fs::read(path).unwrap();
    let nvar = u16::from_le_bytes([fixture[4], fixture[5]]) as usize;
    assert_eq!((fixture[0], fixture[1]), (114, 2), "a little-endian 114 file");
    let at = 109 + nvar * (1 + 33 + 49 + 33 + 81) + 2 * (nvar + 1);
    assert_eq!(fixture[at], 0, "no characteristics");
    let mut records = Vec::new();
    for _ in 0..200_000 {
        records.extend_from_slice(&[2, 0, 0, 0, 0]);
    }
    for i in 0..3000 {
        let mut body = vec![0u8; 66];
        body[..5].copy_from_slice(b"_dta\0");
        let name = format!("c{i}");
        body[33..33 + name.len()].copy_from_slice(name.as_bytes());
        body.extend_from_slice(b"text\0");
        records.push(1);
        records.extend_from_slice(&(body.len() as i32).to_le_bytes());
        records.extend_from_slice(&body);
    }
    let bytes = [&fixture[..at], &records[..], &fixture[at..]].concat();
    let calls = Arc::new(AtomicU64::new(0));
    let mut r = Reader::open(Calls { bytes, calls: calls.clone() }, Options::default()).unwrap();
    let opened = calls.load(Ordering::Relaxed);
    assert!(opened < 1000, "{opened} reads to open");
    let chars = r.characteristics().unwrap();
    assert_eq!(chars.len(), 3000);
    assert_eq!((chars[2999].variable.as_str(), chars[2999].name.as_str(), chars[2999].value.as_str()), ("_dta", "c2999", "text"));
    let nobs = r.metadata().nobs;
    let all: Vec<usize> = (0..nvar).collect();
    r.read(&all, 0, nobs).unwrap();
}

#[test]
fn a_sort_key_named_again_ends_the_sort_list() {
    // A repeat gave a sort order the writers refuse.
    let fixture = |name: &str| std::fs::read(format!("{}/../../compat/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let mut b118 = fixture("haven_118.dta");
    let nvar = u16::from_le_bytes([b118[find(&b118, b"<K>") + 3], b118[find(&b118, b"<K>") + 4]]) as usize;
    assert!(nvar >= 2);
    let at = find(&b118, b"<sortlist>") + 10;
    for (k, v) in [2u16, 1, 2, 0].iter().enumerate() {
        b118[at + 2 * k..at + 2 * k + 2].copy_from_slice(&v.to_le_bytes());
    }
    let r = Reader::open(Bytes(b118), Options::default()).unwrap();
    assert_eq!(r.metadata().sort_order, vec![1, 0]);

    let mut b114 = fixture("haven_114.dta");
    assert_eq!((b114[0], b114[1]), (114, 2), "a little-endian 114 file");
    let nvar = u16::from_le_bytes([b114[4], b114[5]]) as usize;
    let at = 109 + nvar * (1 + 33);
    for (k, v) in [1u16, 1, 2, 0].iter().enumerate() {
        b114[at + 2 * k..at + 2 * k + 2].copy_from_slice(&v.to_le_bytes());
    }
    let r = Reader::open(Bytes(b114), Options::default()).unwrap();
    assert_eq!(r.metadata().sort_order, vec![0]);
}

#[test]
fn a_value_label_without_its_nul_is_an_error() {
    // `Yes\0No\0` with the last NUL damaged read as "No!".
    let mut data = empty_dataset();
    data.value_labels = vec![ValueLabelSet {
        name: "yn".into(),
        labels: vec![
            ValueLabel { value: 1.0, missing: 0, text: "Yes".into() },
            ValueLabel { value: 2.0, missing: 0, text: "No".into() },
        ],
    }];
    let bytes = written(&data);
    let at = find(&bytes, b"Yes\0No\0") + 6;
    let mut damaged = bytes.clone();
    damaged[at] = b'!';
    for (file, ok) in [(bytes, true), (damaged, false)] {
        let mut r = Reader::open(Bytes(file), Options::default()).unwrap();
        assert_eq!(r.value_labels().is_ok(), ok);
    }
}

#[test]
fn a_value_label_set_with_no_name_labels_no_variable() {
    // A variable with no value labels names the set "": a set named ""
    // labelled every such variable.
    let mut data = empty_dataset();
    data.value_labels = vec![
        ValueLabelSet { name: "y".into(), labels: vec![ValueLabel { value: 1.0, missing: 0, text: "One".into() }] },
        ValueLabelSet { name: "z".into(), labels: vec![ValueLabel { value: 2.0, missing: 0, text: "Two".into() }] },
    ];
    let mut bytes = written(&data);
    // Release 118: <lbl>, then the table's length (4) and its name.
    let at = find(&bytes, b"<lbl>") + 5 + 4;
    assert_eq!(&bytes[at..at + 2], b"y\0");
    bytes[at] = 0;
    let mut r = Reader::open(Bytes(bytes), Options::default()).unwrap();
    let names: Vec<String> = r.value_labels().unwrap().into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["z"]);
}

#[test]
fn a_value_label_on_system_missing_is_dropped() {
    // No writer labels `.`. A damaged table that does gives no label, so
    // every reader built on this one shows `.` unlabelled (ADR 0061).
    let mut data = empty_dataset();
    data.value_labels = vec![ValueLabelSet {
        name: "yn".into(),
        labels: vec![
            ValueLabel { value: 1.0, missing: 0, text: "Yes".into() },
            ValueLabel { value: f64::NAN, missing: 2, text: "Skipped".into() },
        ],
    }];
    let mut bytes = written(&data);
    // `.a` is 2147483622 in a release 118 table; `.` is one less.
    let at = find(&bytes, &2147483622i32.to_le_bytes());
    bytes[at..at + 4].copy_from_slice(&2147483621i32.to_le_bytes());
    let mut r = Reader::open(Bytes(bytes), Options::default()).unwrap();
    let sets = r.value_labels().unwrap();
    assert_eq!(sets[0].labels, vec![ValueLabel { value: 1.0, missing: 0, text: "Yes".into() }]);
}

#[test]
fn a_last_characteristic_record_with_a_body_is_an_error() {
    // Before 117 the record of type 0 ends the characteristics. Its
    // length was not read, so a body there was read as the first row.
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../compat/fixtures/haven_114.dta");
    let fixture = std::fs::read(path).unwrap();
    let nvar = u16::from_le_bytes([fixture[4], fixture[5]]) as usize;
    assert_eq!((fixture[0], fixture[1]), (114, 2), "a little-endian 114 file");
    let at = 109 + nvar * (1 + 33 + 49 + 33 + 81) + 2 * (nvar + 1);
    assert_eq!(&fixture[at..at + 5], &[0, 0, 0, 0, 0], "the last record, with no body");
    let bytes = [&fixture[..at], &[0, 4, 0, 0, 0, 99, 0, 0, 0], &fixture[at + 5..]].concat();
    assert!(Reader::open(Bytes(fixture), Options::default()).is_ok());
    assert!(Reader::open(Bytes(bytes), Options::default()).is_err());
}

/// haven 2.5.5 wrote `tests/data/haven_119_rows.dta` from data made here:
/// `txt <- sprintf("r%d", 1:300); txt[1] <- strrep("x", 2046)`, then
/// `haven::write_dta(data.frame(txt = txt), path, version = 15)`, and
/// read it back as `txt`. Its strL cells split 2 and 6, as in 118; row
/// 256's cell, read 3 and 5, is row 1's, so it gave row 1's text.
#[test]
fn haven_119_cells_split_as_118_read_every_row() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/haven_119_rows.dta");
    let bytes = std::fs::read(path).unwrap();
    let expect = |i: usize| if i == 0 { "x".repeat(2046) } else { format!("r{}", i + 1) };
    let mut r = Reader::open(Bytes(bytes.clone()), Options::default()).unwrap();
    let col = &r.read(&[0], 0, 300).unwrap()[0];
    for i in 0..300 {
        assert_eq!(col.bytes(i), expect(i).as_bytes(), "row {i}");
    }
    // A read that starts past the first 255 rows chooses the same way.
    let mut r = Reader::open(Bytes(bytes), Options::default()).unwrap();
    let col = &r.read(&[0], 255, 1).unwrap()[0];
    assert_eq!(col.bytes(0), b"r256");
}

#[test]
fn a_119_cell_read_3_and_5_is_not_retried_2_and_6() {
    // pandas splits 3 and 5. A damaged cell that names row 1's strL only
    // when split 2 and 6 gave row 1's text; the split is the file's.
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../compat/fixtures/pandas_119_le.dta");
    let bytes = std::fs::read(path).unwrap();
    let r = Reader::open(Bytes(bytes.clone()), Options::default()).unwrap();
    let meta = r.metadata();
    assert_eq!(meta.variables[7].storage, StorageType::StrL);
    let row_len: usize = meta.variables.iter().map(|v| v.storage.width()).sum();
    let at = find(&bytes, b"<data>") + 6 + 36;
    let first: [u8; 8] = bytes[at..at + 8].try_into().unwrap();
    assert!(first[3] != 0 && first[4..] == [0; 4], "row 1's cell names a small observation: {first:?}");
    let mut damaged = bytes.clone();
    let cell = &mut damaged[at + row_len..at + row_len + 8];
    cell.copy_from_slice(&[first[0], first[1], first[3], 0, 0, 0, 0, 0]);
    let mut r = Reader::open(Bytes(bytes), Options::default()).unwrap();
    assert!(r.read(&[7], 0, 2).is_ok());
    let mut r = Reader::open(Bytes(damaged), Options::default()).unwrap();
    assert!(r.read(&[7], 0, 2).is_err());
}
