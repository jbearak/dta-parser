//! Crafted files whose header fields are consistent but whose contents
//! would make the reader do far more work, or hold far more memory, than
//! the file's size justifies. Each is an error, or is read with work and
//! memory in proportion to the file.

use dta::{write, Bytes, Dataset, Options, Reader, ValueLabel, ValueLabelSet};

fn written(data: &Dataset) -> Vec<u8> {
    let mut bytes = Vec::new();
    write(data, &mut bytes).unwrap();
    bytes
}

fn empty_dataset() -> Dataset<'static> {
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
    for i in 0..n {
        bytes[offs + 4 * i..offs + 4 * i + 4].fill(0);
    }
    let txt = offs + 8 * n;
    bytes[txt..txt + 4 * n - 1].fill(b'x');
    let file_len = bytes.len();
    let mut r = Reader::open(Bytes(bytes), Options::default()).unwrap();
    match r.value_labels() {
        Err(_) => {}
        Ok(sets) => {
            let total: usize = sets.iter().flat_map(|s| &s.labels).map(|l| l.text.len()).sum();
            assert!(total <= 4 * file_len, "{total} bytes of label text from a {file_len}-byte file");
        }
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
    // A 538-byte file of 2^60 rows: read chunk by chunk, it would take
    // hours to read no columns.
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
