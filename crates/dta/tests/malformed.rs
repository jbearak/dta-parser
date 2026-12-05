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
