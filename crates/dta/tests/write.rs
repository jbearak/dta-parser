//! The writer's output reads back as written, and is laid out as haven
//! lays out the same data: reading haven's 118 fixture and writing it
//! again gives haven's file back, byte for byte. pandas' file comes back
//! identical up to the data; pandas writes an empty strL as a
//! (0, 0) reference with no entry, where haven (and we) write an entry.

use std::fs;
use std::path::Path;

use dta::{write, Bytes, Column, Dataset, Options, Reader, StorageType, Values, WriteVariable};

fn fixture(name: &str) -> Vec<u8> {
    fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../compat/fixtures").join(name)).unwrap()
}

/// Read `bytes` and write it again with the same metadata.
fn rewrite(bytes: Vec<u8>, timestamp: &str) -> Vec<u8> {
    let mut reader = Reader::open(Bytes(bytes), Options::default()).unwrap();
    let meta = reader.metadata().clone();
    let all: Vec<usize> = (0..meta.variables.len()).collect();
    let columns = reader.read(&all, 0, meta.nobs).unwrap();
    let variables = meta
        .variables
        .iter()
        .zip(&columns)
        .map(|(v, c)| WriteVariable {
            name: v.name.clone(),
            storage: v.storage,
            format: v.format.clone(),
            label: v.label.clone(),
            value_labels: v.value_labels.clone(),
            values: match c {
                Column::Numbers { values, missing } => Values::numbers_by_row(move |i| (values[i], missing[i])),
                Column::Strings { .. } => Values::Strings(Box::new(move |i| c.bytes(i))),
            },
        })
        .collect();
    let data = Dataset {
        nobs: meta.nobs as usize,
        label: meta.label.clone(),
        timestamp: timestamp.into(),
        variables,
        value_labels: reader.value_labels().unwrap(),
        characteristics: reader.characteristics().unwrap(),
        sort_order: meta.sort_order.clone(),
    };
    let mut out = Vec::new();
    write(&data, &mut out).unwrap();
    out
}

#[test]
fn rewriting_a_118_file_gives_it_back() {
    for (name, whole) in [("haven_118.dta", true), ("pandas_118_le.dta", false)] {
        let mut original = fixture(name);
        let reader = Reader::open(Bytes(original.clone()), Options::default()).unwrap();
        let stamp = reader.metadata().timestamp.clone();
        let mut ours = rewrite(original.clone(), &stamp);
        if !whole {
            // Up to the data, whose strL cells differ for empty strings.
            let cut = |b: &[u8]| {
                let at = b.windows(6).position(|w| w == b"<data>").unwrap();
                let mut kept = b[..at].to_vec();
                // The map's last four offsets (strls onward) follow from the strL sizes.
                let map = b.windows(5).position(|w| w == b"<map>").unwrap() + 5;
                kept.drain(map + 10 * 8..map + 14 * 8);
                kept
            };
            original = cut(&original);
            ours = cut(&ours);
        }
        if ours != original {
            let at = ours.iter().zip(&original).position(|(a, b)| a != b).unwrap_or(ours.len().min(original.len()));
            panic!(
                "{name}: differs from byte {at} (ours {} bytes, theirs {}):\nours   {:?}\ntheirs {:?}",
                ours.len(),
                original.len(),
                String::from_utf8_lossy(&ours[at.saturating_sub(40)..(at + 40).min(ours.len())]),
                String::from_utf8_lossy(&original[at.saturating_sub(40)..(at + 40).min(original.len())]),
            );
        }
    }
}

#[test]
fn every_fixture_round_trips() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../compat/fixtures");
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "dta") {
            continue;
        }
        let bytes = fs::read(&path).unwrap();
        let written = rewrite(bytes.clone(), "28 Oct 2026 14:38");
        let mut a = Reader::open(Bytes(bytes), Options::default()).unwrap();
        let mut b = Reader::open(Bytes(written), Options::default()).unwrap();
        let (ma, mb) = (a.metadata().clone(), b.metadata().clone());
        assert_eq!(mb.release, 118);
        assert_eq!(ma.nobs, mb.nobs);
        assert_eq!(ma.label, mb.label);
        for (va, vb) in ma.variables.iter().zip(&mb.variables) {
            assert_eq!((&va.name, &va.format, &va.label, &va.value_labels), (&vb.name, &vb.format, &vb.label, &vb.value_labels));
            if va.storage.is_numeric() {
                assert_eq!(va.storage, vb.storage, "{}", va.name);
            }
        }
        let all: Vec<usize> = (0..ma.variables.len()).collect();
        let (ca, cb) = (a.read(&all, 0, ma.nobs).unwrap(), b.read(&all, 0, mb.nobs).unwrap());
        for (x, y) in ca.iter().zip(&cb) {
            match (x, y) {
                (Column::Numbers { values: v1, missing: m1 }, Column::Numbers { values: v2, missing: m2 }) => {
                    assert_eq!(m1, m2, "{path:?}");
                    for ((p, q), m) in v1.iter().zip(v2).zip(m1) {
                        assert!(*m != 0 || p == q, "{path:?}: {p} became {q}");
                    }
                }
                _ => assert_eq!(x, y, "{path:?}"),
            }
        }
        // Debug strings, since a missing code's value is NaN.
        assert_eq!(format!("{:?}", a.value_labels().unwrap()), format!("{:?}", b.value_labels().unwrap()));
        assert_eq!(a.characteristics().unwrap(), b.characteristics().unwrap());
    }
}

#[test]
fn text_with_a_nul_is_an_error() {
    for text in ["a\0b", &format!("{}\0", "x".repeat(3000))] {
        let data = Dataset {
            nobs: 1,
            label: String::new(),
            timestamp: String::new(),
            variables: vec![WriteVariable {
                name: "s".into(),
                storage: StorageType::Str(1),
                format: String::new(),
                label: String::new(),
                value_labels: String::new(),
                values: Values::Strings(Box::new(move |_| text.as_bytes())),
            }],
            value_labels: vec![],
            characteristics: vec![],
            sort_order: vec![],
        };
        let err = write(&data, Vec::new()).unwrap_err();
        assert!(err.message.contains("without NULs"), "{err}");
    }
}

fn one_column(storage: StorageType, value: f64) -> dta::Result<Vec<u8>> {
    let data = Dataset {
        nobs: 1,
        label: String::new(),
        timestamp: String::new(),
        variables: vec![WriteVariable {
            name: "x".into(),
            storage,
            format: String::new(),
            label: String::new(),
            value_labels: String::new(),
            values: Values::numbers_by_row(move |_| (value, 0)),
        }],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    };
    let mut out = Vec::new();
    write(&data, &mut out).map(|_| out)
}

#[test]
fn values_outside_the_storage_type_are_errors() {
    assert!(one_column(StorageType::Byte, 100.0).is_ok());
    assert!(one_column(StorageType::Byte, 101.0).is_err());
    assert!(one_column(StorageType::Byte, 1.5).is_err());
    assert!(one_column(StorageType::Int, -32768.0).is_err());
    assert!(one_column(StorageType::Long, 2_147_483_621.0).is_err());
    assert!(one_column(StorageType::Float, 1e39).is_err());
    assert!(one_column(StorageType::Double, f64::NAN).is_err());
    assert!(one_column(StorageType::Double, f64::INFINITY).is_err());
    // The largest values below the missing range are fine; the next are not.
    assert!(one_column(StorageType::Float, f32::from_bits(0x7eff_ffff) as f64).is_ok());
    assert!(one_column(StorageType::Float, -(f32::from_bits(0x7eff_ffff) as f64)).is_ok());
    assert!(one_column(StorageType::Float, f32::from_bits(0x7f00_0000) as f64).is_err());
    assert!(one_column(StorageType::Double, f64::from_bits(0x7fdf_ffff_ffff_ffff)).is_ok());
    assert!(one_column(StorageType::Double, f64::from_bits(0x7fe0_0000_0000_0000)).is_err());
}

#[test]
fn binary_strls_read_back_as_binary() {
    let rows: [(&[u8], bool); 5] =
        [(b"text", false), (b"\0\xff\x01", true), (b"text", true), (b"", false), (b"\0\xff\x01", true)];
    let data = Dataset {
        nobs: rows.len(),
        label: String::new(),
        timestamp: String::new(),
        variables: vec![WriteVariable {
            name: "s".into(),
            storage: StorageType::StrL,
            format: String::new(),
            label: String::new(),
            value_labels: String::new(),
            values: Values::StrLs(Box::new(move |i| rows[i])),
        }],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    };
    let mut out = Vec::new();
    write(&data, &mut out).unwrap();
    let mut reader = Reader::open(Bytes(out), Options::default()).unwrap();
    assert_eq!(reader.metadata().variables[0].storage, StorageType::StrL);
    let column = &reader.read(&[0], 0, rows.len() as u64).unwrap()[0];
    let Column::Strings { binary, .. } = column else { panic!("not strings") };
    for (i, &(bytes, is_binary)) in rows.iter().enumerate() {
        assert_eq!((column.bytes(i), binary[i]), (bytes, is_binary), "row {i}");
    }
}

#[test]
fn two_strls_with_one_id_are_an_error() {
    let rows: [(&[u8], bool); 3] = [(b"first", false), (b"second", false), (b"third", false)];
    let data = Dataset {
        nobs: rows.len(),
        label: String::new(),
        timestamp: String::new(),
        variables: vec![WriteVariable {
            name: "s".into(),
            storage: StorageType::StrL,
            format: String::new(),
            label: String::new(),
            value_labels: String::new(),
            values: Values::StrLs(Box::new(move |i| rows[i])),
        }],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    };
    let mut out = Vec::new();
    write(&data, &mut out).unwrap();
    Reader::open(Bytes(out.clone()), Options::default()).unwrap().read(&[0], 0, 3).unwrap();
    // Give the third strL the first one's (v, o): 4 + 8 bytes after "GSO".
    let gso: Vec<usize> = out.windows(3).enumerate().filter(|(_, w)| *w == b"GSO").map(|(i, _)| i).collect();
    assert_eq!(gso.len(), 3);
    let id = out[gso[0] + 3..gso[0] + 15].to_vec();
    out[gso[2] + 3..gso[2] + 15].copy_from_slice(&id);
    let err = Reader::open(Bytes(out), Options::default()).unwrap().read(&[0], 0, 3).unwrap_err();
    assert_eq!(err.kind, dta::ErrorKind::Corrupt);
    assert!(err.message.contains("two strLs"), "{err}");
}

/// Rows that share a text's address are written as rows that each hold a
/// copy are, also where one address has texts of several lengths, or a
/// text and binary bytes.
#[test]
fn strls_sharing_an_address_are_written_as_copies_are() {
    let bytes: Vec<u8> = (0..60_000).map(|i| b'a' + (i / 7 % 26) as u8).collect();
    let row = |r: usize| {
        let k = r * 7919 % 9000;
        let at = k / 6 * 40;
        (&bytes[at..at + 10 + k % 3], k % 6 > 2)
    };
    let copies: Vec<(Vec<u8>, bool)> = (0..40_000).map(row).map(|(s, b)| (s.to_vec(), b)).collect();
    let file = |values: Values| {
        let variable = WriteVariable {
            name: "s".into(),
            storage: StorageType::StrL,
            format: String::new(),
            label: String::new(),
            value_labels: String::new(),
            values,
        };
        let data = Dataset {
            nobs: copies.len(),
            label: String::new(),
            timestamp: String::new(),
            variables: vec![variable],
            value_labels: vec![],
            characteristics: vec![],
            sort_order: vec![],
        };
        let mut out = Vec::new();
        write(&data, &mut out).unwrap();
        out
    };
    let shared = file(Values::StrLs(Box::new(row)));
    assert!(shared == file(Values::StrLs(Box::new(|r| (copies[r].0.as_slice(), copies[r].1)))));
    let mut reader = Reader::open(Bytes(shared), Options::default()).unwrap();
    let column = &reader.read(&[0], 0, copies.len() as u64).unwrap()[0];
    let Column::Strings { binary, .. } = column else { panic!("not strings") };
    for (r, (text, is_binary)) in copies.iter().enumerate() {
        assert_eq!((column.bytes(r), binary[r]), (text.as_slice(), *is_binary), "row {r}");
    }
}

fn strls(values: Vec<String>) -> Vec<u8> {
    let n = values.len();
    let values: &'static [String] = values.leak();
    let data = Dataset {
        nobs: n,
        label: String::new(),
        timestamp: String::new(),
        variables: vec![WriteVariable {
            name: "s".into(),
            storage: StorageType::StrL,
            format: String::new(),
            label: String::new(),
            value_labels: String::new(),
            values: Values::StrLs(Box::new(move |i| (values[i].as_bytes(), false))),
        }],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    };
    let mut out = Vec::new();
    write(&data, &mut out).unwrap();
    out
}

/// plan 0008 M3: with `max_text_units` (the wasm module's JavaScript
/// limit), a longer text strL is TooLarge; its UTF-16 length is counted
/// in 1 MiB pieces, across which three-byte characters split.
#[test]
fn a_text_strl_longer_than_one_string_is_too_large() {
    let value = "€".repeat(700_000) + "😀";
    let units = value.encode_utf16().count();
    let file = strls(vec![value.clone()]);
    for (max, ok) in [(units - 1, false), (units, true)] {
        let options = Options { max_text_units: Some(max), ..Options::default() };
        let got = Reader::open(Bytes(file.clone()), options).unwrap().read(&[0], 0, 1);
        match got {
            Ok(columns) => assert!(ok && columns[0].bytes(0) == value.as_bytes(), "max {max}"),
            Err(e) => assert!(!ok && e.kind == dta::ErrorKind::TooLarge, "max {max}: {e}"),
        }
    }
}

/// A call ends before the row that would take a column's text past
/// `max_text_units`, so JavaScript can decode it as one string; a call's
/// first row is always taken.
#[test]
fn a_budgeted_read_ends_before_its_text_passes_the_limit() {
    let file = strls((0..10).map(|i| format!("{i}").repeat(100)).collect());
    let options = Options { max_text_units: Some(250), ..Options::default() };
    let mut reader = Reader::open(Bytes(file), options).unwrap();
    let mut rows = Vec::new();
    let mut start = 0;
    while start < 10 {
        let n = reader.read_chunks(&[0], start, 10 - start, Some(1 << 20), |_, _| Ok(())).unwrap();
        rows.push(n);
        start += n;
    }
    assert_eq!(rows, [2, 2, 2, 2, 2]);
}

/// plan 0008 M5: previews keep at most `cap` stored bytes, cut on whole
/// characters, decode to a prefix of the full value, and record each
/// value's full stored length; a value was cut exactly when that length
/// passes the cap.
#[test]
fn previews_cut_on_characters_and_record_stored_lengths() {
    let texts = ["", "abc", "€uro€", "😀x", "aaaaaaaaaa", "é", "BADLEADxx", "MALFORMED"];
    let values: &'static [String] = texts.iter().map(|t| t.to_string()).collect::<Vec<_>>().leak();
    let n = values.len();
    let column = |name: &str, storage| WriteVariable {
        name: name.into(),
        storage,
        format: String::new(),
        label: String::new(),
        value_labels: String::new(),
        values: if storage == StorageType::StrL {
            Values::StrLs(Box::new(move |i| (values[i].as_bytes(), false)))
        } else {
            Values::Strings(Box::new(move |i| values[i].as_bytes()))
        },
    };
    let data = Dataset {
        nobs: n,
        label: String::new(),
        timestamp: String::new(),
        variables: vec![column("s", StorageType::Str(12)), column("l", StorageType::StrL)],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    };
    let mut file = Vec::new();
    write(&data, &mut file).unwrap();
    // Make the last values malformed UTF-8 in both columns:
    // "MA\xFF\x80\xE2\x82RMED", and "\xE0\x80ADLEADxx", whose E0 80 is
    // invalid from its second byte (E0 needs A0 to BF), so a cut after it
    // keeps it.
    for at in file.windows(9).enumerate().filter(|(_, w)| *w == b"MALFORMED").map(|(i, _)| i).collect::<Vec<_>>() {
        file[at + 2..at + 6].copy_from_slice(b"\xFF\x80\xE2\x82");
    }
    for at in file.windows(9).enumerate().filter(|(_, w)| *w == b"BADLEADxx").map(|(i, _)| i).collect::<Vec<_>>() {
        file[at..at + 2].copy_from_slice(b"\xE0\x80");
    }
    let full = Reader::open(Bytes(file.clone()), Options::default()).unwrap().read(&[0, 1], 0, n as u64).unwrap();
    for cap in 0..=12usize {
        let mut reader = Reader::open(Bytes(file.clone()), Options::default()).unwrap();
        reader.set_preview(Some(cap));
        let mut cols = vec![
            Column::Strings { bytes: vec![], ends: vec![], binary: vec![], ids: vec![] },
            Column::Strings { bytes: vec![], ends: vec![], binary: vec![], ids: vec![] },
        ];
        reader.read_into(&[0, 1], 0, n as u64, None, &mut cols).unwrap();
        for k in 0..2 {
            let stored = reader.stored_lengths(k);
            for i in 0..n {
                let whole = std::str::from_utf8(full[k].bytes(i)).unwrap();
                let cut = std::str::from_utf8(cols[k].bytes(i)).unwrap();
                let raw_len = values[i].len();
                if i == n - 2 && cap == 2 {
                    assert_eq!(cut, "\u{FFFD}\u{FFFD}", "column {k}: an invalid E0 80 is kept");
                }
                assert_eq!(stored[i] as usize, raw_len, "column {k} row {i} cap {cap}");
                assert!(whole.starts_with(cut), "column {k} row {i} cap {cap}: {cut:?} is not a prefix of {whole:?}");
                assert_eq!(cut != whole, raw_len > cap, "column {k} row {i} cap {cap}: {cut:?} / {whole:?}");
            }
        }
    }
}

/// plan 0008 M6: an index exported from one reader reads the same values
/// in another; an index from a file of the same size and layout whose
/// entries point elsewhere is caught as the strLs are read.
#[test]
fn an_adopted_strl_index_reads_the_same_and_mismatches_are_errors() {
    let a = strls(vec!["aa".into(), "bbbb".into(), "€".into()]);
    let b = strls(vec!["bbbb".into(), "aa".into(), "€".into()]);
    assert_eq!(a.len(), b.len());
    let mut first = Reader::open(Bytes(a.clone()), Options::default()).unwrap();
    let index = first.strl_index_bytes().unwrap();
    let expected = first.read(&[0], 0, 3).unwrap();

    let mut second = Reader::open(Bytes(a.clone()), Options::default()).unwrap();
    second.adopt_strl_index(&index).unwrap();
    assert_eq!(second.read(&[0], 0, 3).unwrap(), expected);

    let mut other = Reader::open(Bytes(b), Options::default()).unwrap();
    other.adopt_strl_index(&index).unwrap();
    let err = other.read(&[0], 0, 3).unwrap_err();
    assert_eq!(err.kind, dta::ErrorKind::Corrupt, "{err}");
    for cap in [0, 1, 3, 100] {
        other.set_preview(Some(cap));
        let got = other.read_into(&[0], 0, 3, None, &mut no_strings()).unwrap_err();
        assert_eq!((got.kind, got.to_string()), (err.kind, err.to_string()), "cap {cap}");
    }

    let longer = strls(vec!["aa".into(), "bbbbb".into(), "€".into()]);
    let mut wrong_shape = Reader::open(Bytes(longer), Options::default()).unwrap();
    assert_eq!(wrong_shape.adopt_strl_index(&index).unwrap_err().kind, dta::ErrorKind::Corrupt);

    // A record whose type byte is neither text (130) nor binary (129)
    // does not match a text entry.
    let gso = a.windows(3).position(|w| w == b"GSO").unwrap();
    let mut typed = a.clone();
    assert_eq!(typed[gso + 15], 130);
    typed[gso + 15] = 131;
    let mut odd = Reader::open(Bytes(typed), Options::default()).unwrap();
    odd.adopt_strl_index(&index).unwrap();
    assert_eq!(odd.read(&[0], 0, 3).unwrap_err().kind, dta::ErrorKind::Corrupt);
}

/// plan 0008 D6: rows read by index, in any order and with repeats, are
/// the rows a range read gives; a budget stops the read after a prefix of
/// the list; previews keep every row's stored length.
#[test]
fn rows_read_by_index_match_a_range_read() {
    let n = 500;
    let texts: &'static [String] = (0..n).map(|i| "é".repeat(i % 7) + &i.to_string()).collect::<Vec<_>>().leak();
    let data = Dataset {
        nobs: n,
        label: String::new(),
        timestamp: String::new(),
        variables: vec![
            WriteVariable {
                name: "x".into(),
                storage: StorageType::Double,
                format: String::new(),
                label: String::new(),
                value_labels: String::new(),
                values: Values::numbers_by_row(|i| if i % 11 == 3 { (0.0, 2) } else { (i as f64 * 1.5, 0) }),
            },
            WriteVariable {
                name: "s".into(),
                storage: StorageType::Str(20),
                format: String::new(),
                label: String::new(),
                value_labels: String::new(),
                values: Values::Strings(Box::new(move |i| texts[i].as_bytes())),
            },
            WriteVariable {
                name: "l".into(),
                storage: StorageType::StrL,
                format: String::new(),
                label: String::new(),
                value_labels: String::new(),
                values: Values::StrLs(Box::new(move |i| (texts[i].as_bytes(), i % 13 == 0))),
            },
        ],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    };
    let mut file = Vec::new();
    write(&data, &mut file).unwrap();
    let cols = [0, 1, 2];
    let full = Reader::open(Bytes(file.clone()), Options::default()).unwrap().read(&cols, 0, n as u64).unwrap();
    let empty = || {
        vec![
            Column::Numbers { values: vec![], missing: vec![] },
            Column::Strings { bytes: vec![], ends: vec![], binary: vec![], ids: vec![] },
            Column::Strings { bytes: vec![], ends: vec![], binary: vec![], ids: vec![] },
        ]
    };
    let rows: Vec<u64> = [499, 0, 1, 2, 3, 250, 250, 7, 6, 5, 100, 101, 102, 498, 499, 0].into_iter().chain(200..260).collect();
    let mut reader = Reader::open(Bytes(file.clone()), Options::default()).unwrap();
    let mut got = empty();
    assert_eq!(reader.read_rows_into(&cols, &rows, None, &mut got).unwrap(), rows.len());
    let check = |got: &[Column], count: usize| {
        for (j, &r) in rows[..count].iter().enumerate() {
            let r = r as usize;
            let (Column::Numbers { values, missing }, Column::Numbers { values: v, missing: m }) = (&got[0], &full[0]) else { panic!() };
            assert_eq!((values[j].to_bits(), missing[j]), (v[r].to_bits(), m[r]), "row {r}");
            for k in 1..3 {
                assert_eq!(got[k].bytes(j), full[k].bytes(r), "column {k} row {r}");
            }
            let (Column::Strings { binary, .. }, Column::Strings { binary: b, .. }) = (&got[2], &full[2]) else { panic!() };
            assert_eq!(binary[j], b[r], "row {r}");
        }
    };
    check(&got, rows.len());
    // A budget stops after a prefix (at least one row), which reads the same.
    let mut got = empty();
    let count = reader.read_rows_into(&cols, &rows, Some(200), &mut got).unwrap();
    assert!(count >= 1 && count < rows.len(), "{count}");
    assert_eq!(got[0].len(), count);
    check(&got, count);
    // Previews: every row's stored length, across runs.
    reader.set_preview(Some(2));
    let mut got = empty();
    reader.read_rows_into(&cols, &rows, None, &mut got).unwrap();
    for k in 1..3 {
        let stored = reader.stored_lengths(k);
        assert_eq!(stored.len(), rows.len());
        for (j, &r) in rows.iter().enumerate() {
            assert_eq!(stored[j] as usize, texts[r as usize].len(), "column {k} row {r}");
        }
    }
    reader.set_preview(None);
    let err = reader.read_rows_into(&cols, &[3, n as u64], None, &mut empty()).unwrap_err();
    assert_eq!(err.kind, dta::ErrorKind::OutOfRange);
}

/// A source that counts its reads.
struct Counting(Bytes<Vec<u8>>, std::rc::Rc<std::cell::Cell<usize>>);

impl dta::Source for Counting {
    fn len(&self) -> u64 {
        self.0.len()
    }
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> dta::Result<()> {
        self.1.set(self.1.get() + 1);
        self.0.read_at(offset, buf)
    }
}

/// plan 0008 D8: a read resolves each distinct strL once, and reads
/// small neighbouring payloads together, giving the same values (in
/// full, as previews, and through an adopted index) in a few reads.
#[test]
fn strls_are_read_once_and_in_batches() {
    let n = 3000;
    let big = |i: usize| format!("{i}:{}", "x".repeat(100_000));
    let texts: &'static [String] = (0..n)
        // Small values first, then 100 large ones and one large repeat.
        .map(|i| match (i >= n - 300, i % 10) {
            (true, 0 | 3 | 6) => big(i),
            (true, _) => big(7),
            (_, 0..=4) => "shared".to_string(),
            (_, 5) => String::new(),
            _ => format!("é{i}"),
        })
        .collect::<Vec<_>>()
        .leak();
    let data = Dataset {
        nobs: n,
        label: String::new(),
        timestamp: String::new(),
        variables: vec![WriteVariable {
            name: "l".into(),
            storage: StorageType::StrL,
            format: String::new(),
            label: String::new(),
            value_labels: String::new(),
            values: Values::StrLs(Box::new(move |i| (texts[i].as_bytes(), i < n - 300 && i % 10 == 9))),
        }],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    };
    let mut file = Vec::new();
    write(&data, &mut file).unwrap();
    let reads = std::rc::Rc::new(std::cell::Cell::new(0));
    let open = || Reader::open(Counting(Bytes(file.clone()), reads.clone()), Options::default()).unwrap();
    let mut reader = open();
    reader.read(&[0], 0, 1).unwrap(); // builds the index
    let index = reader.strl_index_bytes().unwrap();
    for adopted in [false, true] {
        for cap in [None, Some(3), Some(200_000)] {
            let mut reader = open();
            if adopted {
                reader.adopt_strl_index(&index).unwrap();
            } else {
                reader.read(&[0], 0, 1).unwrap();
            }
            reader.set_preview(cap);
            reads.set(0);
            let mut cols = vec![Column::Strings { bytes: vec![], ends: vec![], binary: vec![], ids: vec![] }];
            reader.read_into(&[0], 0, n as u64, None, &mut cols).unwrap();
            // A read per large value, a few for the rest (3,000 without).
            // The start of a large value a preview cuts shares a read with
            // the end of the one before.
            assert!(reads.get() <= 101 + 10, "{} reads (adopted {adopted}, cap {cap:?})", reads.get());
            let stored = reader.stored_lengths(0);
            for (i, text) in texts.iter().enumerate() {
                let want = match cap {
                    Some(cap) if text.len() > cap => &text.as_bytes()[..cap],
                    _ => text.as_bytes(),
                };
                let got = cols[0].bytes(i);
                if i < n - 300 && i % 10 == 9 {
                    assert_eq!(got, want, "row {i} (adopted {adopted}, cap {cap:?})");
                } else {
                    assert!(text.starts_with(std::str::from_utf8(got).unwrap()) && got.len() <= want.len(), "row {i} (adopted {adopted}, cap {cap:?})");
                    if cap.is_none_or(|c| text.len() <= c) {
                        assert_eq!(got, want, "row {i}");
                    }
                }
                if cap.is_some() {
                    assert_eq!(stored[i] as usize, text.len(), "row {i}");
                }
            }
        }
    }
}

/// A source that keeps where each read starts and its length.
struct Logged(Bytes<Vec<u8>>, std::rc::Rc<std::cell::RefCell<Vec<(usize, usize)>>>);

impl dta::Source for Logged {
    fn len(&self) -> u64 {
        self.0.len()
    }
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> dta::Result<()> {
        self.1.borrow_mut().push((offset as usize, buf.len()));
        self.0.read_at(offset, buf)
    }
}

fn no_strings() -> Vec<Column> {
    vec![Column::Strings { bytes: vec![], ends: vec![], binary: vec![], ids: vec![] }]
}

/// The previews of a page share reads across less than 16 KiB they do
/// not need, and skip a longer stretch.
#[test]
fn a_preview_reads_across_less_than_16_kib_and_skips_more() {
    let gap = 16 << 10;
    for cap in [0, 10] {
        let texts = vec!["a".repeat(cap + gap - 1), "b".repeat(cap + gap), "c".repeat(3 << 20), "d".into()];
        let file = strls(texts.clone());
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut reader = Reader::open(Logged(Bytes(file.clone()), log.clone()), Options::default()).unwrap();
        reader.strl_index_bytes().unwrap(); // finds the strLs
        reader.set_preview(Some(cap));
        log.borrow_mut().clear();
        let mut cols = no_strings();
        reader.read_into(&[0], 0, 4, None, &mut cols).unwrap();
        for (i, text) in texts.iter().enumerate() {
            assert_eq!(cols[0].bytes(i), &text.as_bytes()[..cap.min(text.len())]);
            assert_eq!(reader.stored_lengths(0)[i] as usize, text.len());
        }
        // Where value i's bytes start, and its last one, a NUL.
        let start = |i: usize| file.windows(3).enumerate().filter(|(_, w)| *w == b"GSO").nth(i).unwrap().0 + 20;
        let last = |i: usize| start(i) + texts[i].len();
        // `cap` bytes of a, b and c; with none, their last bytes alone.
        let from = |i: usize| if cap == 0 { last(i) } else { start(i) };
        let want = [
            (from(0), if cap == 0 { 1 } else { start(1) + cap - start(0) }),
            (last(1), if cap == 0 { 1 } else { start(2) + cap - last(1) }),
            (last(2), last(3) + usize::from(cap == 0 || cap > 1) - last(2)),
        ];
        // The rows, then the strLs.
        assert_eq!(log.borrow()[1..], want, "cap {cap}");
    }
}

/// strLs stored in another order than the rows', and repeated ones, read
/// the same, and short previews of them read no byte twice.
#[test]
fn previews_of_strls_out_of_order_read_each_byte_once() {
    let n = 2000;
    let mut texts: Vec<String> = (0..n)
        .map(|i| match i % 7 {
            0 if i > 0 => "0é".to_string() + &"y".repeat(5000), // each repeats the first
            6 => "é".repeat(i % 5),
            j => format!("{i}é{}", "x".repeat(j * j * 600)),
        })
        .collect();
    let mut file = strls(texts.clone());
    // Row i's cell to row i * 1201 (coprime with n).
    let data = file.windows(6).position(|w| w == b"<data>").unwrap() + 6;
    let cells: Vec<[u8; 8]> = file[data..data + 8 * n].chunks(8).map(|c| c.try_into().unwrap()).collect();
    for (i, cell) in cells.iter().enumerate() {
        let to = i * 1201 % n;
        file[data + 8 * to..][..8].copy_from_slice(cell);
    }
    let before = texts.clone();
    before.into_iter().enumerate().for_each(|(i, text)| texts[i * 1201 % n] = text);

    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let open = || Reader::open(Logged(Bytes(file.clone()), log.clone()), Options::default()).unwrap();
    let index = open().strl_index_bytes().unwrap();
    for adopted in [false, true] {
        for cap in [0usize, 1, 2, 5, 300, 6000, 100_000] {
            let mut reader = open();
            if adopted {
                reader.adopt_strl_index(&index).unwrap();
            } else {
                reader.strl_index_bytes().unwrap();
            }
            reader.set_preview(Some(cap));
            log.borrow_mut().clear();
            let mut cols = no_strings();
            reader.read_into(&[0], 0, n as u64, None, &mut cols).unwrap();
            for (i, text) in texts.iter().enumerate() {
                let mut cut = cap.min(text.len());
                while !text.is_char_boundary(cut) {
                    cut -= 1;
                }
                assert_eq!(cols[0].bytes(i), &text.as_bytes()[..cut], "row {i} (adopted {adopted}, cap {cap})");
                assert_eq!(reader.stored_lengths(0)[i] as usize, text.len(), "row {i} (adopted {adopted}, cap {cap})");
            }
            // Past the rows' own read, a read a MiB of the 9 MB of strLs.
            // Longer previews are read in groups of rows, a MiB shown each.
            let mut reads = log.borrow()[1..].to_vec();
            if cap <= 300 {
                assert!(reads.len() <= 12, "{} reads (adopted {adopted}, cap {cap})", reads.len());
                reads.sort_unstable();
                assert!(reads.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0), "a byte read twice (adopted {adopted}, cap {cap})");
            }
        }
    }
}

/// strL entries go in order of observation, then of variable, as every
/// other writer writes them (haven 2.5.5 reads some strLs of a file
/// ordered otherwise as empty); each variable's repeated texts still share
/// one entry, and every reference names an entry the file holds.
#[test]
fn strl_entries_are_in_observation_then_variable_order() {
    // Rows of (a, b, c): a repeats, b is empty twice, c is binary once.
    let rows: [[(&[u8], bool); 3]; 5] = [
        [(b"one", false), (b"", false), (b"x", false)],
        [(b"two", false), (b"p", false), (b"\0\x01", true)],
        [(b"one", false), (b"", false), (b"x", false)],
        [(b"three", false), (b"q", false), (b"y", false)],
        [(b"two", false), (b"p", false), (b"z", false)],
    ];
    let strl = |name: &str, j: usize| WriteVariable {
        name: name.into(),
        storage: StorageType::StrL,
        format: String::new(),
        label: String::new(),
        value_labels: String::new(),
        values: Values::StrLs(Box::new(move |i| rows[i][j])),
    };
    let data = Dataset {
        nobs: rows.len(),
        label: String::new(),
        timestamp: String::new(),
        variables: vec![
            WriteVariable {
                name: "id".into(),
                storage: StorageType::Long,
                format: String::new(),
                label: String::new(),
                value_labels: String::new(),
                values: Values::numbers_by_row(|i| (i as f64, 0)),
            },
            strl("a", 0),
            strl("b", 1),
            strl("c", 2),
        ],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    };
    let mut out = Vec::new();
    write(&data, &mut out).unwrap();

    // (variable, observation) of each entry, 1-based, in file order.
    let at = |tag: &[u8]| out.windows(tag.len()).position(|w| w == tag).unwrap();
    let mut i = at(b"<strls>") + 7;
    let mut entries = Vec::new();
    while &out[i..i + 3] == b"GSO" {
        let v = u32::from_le_bytes(out[i + 3..i + 7].try_into().unwrap());
        let o = u64::from_le_bytes(out[i + 7..i + 15].try_into().unwrap());
        let len = u32::from_le_bytes(out[i + 16..i + 20].try_into().unwrap());
        entries.push((v, o));
        i += 20 + len as usize;
    }
    assert_eq!(
        entries,
        [(2, 1), (3, 1), (4, 1), (2, 2), (3, 2), (4, 2), (2, 4), (3, 4), (4, 4), (4, 5)],
    );

    // Each strL cell (4 + 8 + 8 + 8 bytes per row) references an entry.
    let data_at = at(b"<data>") + 6;
    for row in 0..rows.len() {
        for j in 0..3 {
            let cell = &out[data_at + row * 28 + 4 + j * 8..][..8];
            let v = u16::from_le_bytes(cell[..2].try_into().unwrap()) as u32;
            let mut o = [0u8; 8];
            o[..6].copy_from_slice(&cell[2..]);
            let o = u64::from_le_bytes(o);
            assert_eq!(v, j as u32 + 2, "row {row}");
            assert!(o <= row as u64 + 1 && entries.contains(&(v, o)), "row {row} var {v} -> obs {o}");
        }
    }

    let mut reader = Reader::open(Bytes(out), Options::default()).unwrap();
    let columns = reader.read(&[1, 2, 3], 0, rows.len() as u64).unwrap();
    for (j, column) in columns.iter().enumerate() {
        let Column::Strings { binary, .. } = column else { panic!("not strings") };
        for (r, row) in rows.iter().enumerate() {
            assert_eq!((column.bytes(r), binary[r]), row[j], "row {r} var {j}");
        }
    }
}

/// A one-variable strL dataset of `rows`, each (bytes, binary).
fn strl_rows(rows: &'static [(&'static [u8], bool)]) -> Dataset<'static> {
    Dataset {
        nobs: rows.len(),
        label: String::new(),
        timestamp: String::new(),
        variables: vec![WriteVariable {
            name: "s".into(),
            storage: StorageType::StrL,
            format: String::new(),
            label: String::new(),
            value_labels: String::new(),
            values: Values::StrLs(Box::new(move |i| rows[i])),
        }],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    }
}

#[test]
fn a_sort_order_naming_a_variable_twice_is_an_error() {
    // The list holds each variable once and a terminator; a repeat
    // would push the terminator out and cut the order short.
    let mut data = strl_rows(&[(b"a", false)]);
    data.sort_order = vec![0, 0, 0];
    let err = write(&data, &mut Vec::new()).unwrap_err();
    assert!(err.message.contains("names s twice"), "{err}");
    data.sort_order = vec![0];
    write(&data, &mut Vec::new()).unwrap();
}

#[test]
fn a_reader_refusing_binary_strls_stops_before_reading_one() {
    let mut out = Vec::new();
    write(&strl_rows(&[(b"text", false), (b"\x00\x01", true)]), &mut out).unwrap();
    let mut reader = Reader::open(Bytes(out.clone()), Options::default()).unwrap();
    reader.read(&[0], 0, 2).unwrap();
    reader.refuse_binary_strls(true);
    // The text row alone reads; the binary one is an error naming the variable.
    reader.read(&[0], 0, 1).unwrap();
    let err = reader.read(&[0], 0, 2).unwrap_err();
    assert!(err.message.contains("s holds binary strLs"), "{err}");
}

#[test]
fn texts_built_to_share_a_hash_are_written_in_linear_time() {
    // With a multiply-and-rotate hash, flipping the top bit of one word
    // and bit 4 of the next leaves the hash as it was, whatever the
    // starting state. 16 such pairs give 65,536 distinct strLs of one
    // hash, which the writer once compared each with every other.
    const PAIRS: usize = 16;
    let n = 1usize << PAIRS;
    let texts: Vec<Vec<u8>> = (0..n)
        .map(|i| {
            let mut t = Vec::with_capacity(16 * PAIRS);
            for p in 0..PAIRS {
                let flip = (i >> p) & 1 == 1;
                let a: u64 = 0x2121_2121_2121_2121 ^ if flip { 1 << 63 } else { 0 };
                let b: u64 = 0x2121_2121_2121_2121 ^ if flip { 1 << 4 } else { 0 };
                t.extend_from_slice(&a.to_le_bytes());
                t.extend_from_slice(&b.to_le_bytes());
            }
            t
        })
        .collect();
    let rows: Vec<(&[u8], bool)> = texts.iter().map(|t| (t.as_slice(), true)).collect();
    let data = Dataset {
        nobs: n,
        label: String::new(),
        timestamp: String::new(),
        variables: vec![WriteVariable {
            name: "s".into(),
            storage: StorageType::StrL,
            format: String::new(),
            label: String::new(),
            value_labels: String::new(),
            values: Values::StrLs(Box::new(move |i| rows[i])),
        }],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    };
    let start = std::time::Instant::now();
    let mut out = Vec::new();
    write(&data, &mut out).unwrap();
    let took = start.elapsed();
    let mut reader = Reader::open(Bytes(out), Options::default()).unwrap();
    let column = &reader.read(&[0], 0, n as u64).unwrap()[0];
    for (i, t) in texts.iter().enumerate().step_by(997) {
        assert_eq!(column.bytes(i), t.as_slice(), "row {i}");
    }
    // Linear, this takes milliseconds; quadratic, a minute or more.
    assert!(took.as_secs() < 10, "writing took {took:?}");
}

/// The sort order written for rows of `id` (numbers, with missing codes)
/// and `s` (strings), given as sorted by `id` then `s`.
fn written_sort_order(ids: Vec<(f64, u8)>, strings: Vec<&'static str>) -> Vec<usize> {
    written_sort_order_as(StorageType::Double, ids, strings)
}

fn written_sort_order_as(storage: StorageType, ids: Vec<(f64, u8)>, strings: Vec<&'static str>) -> Vec<usize> {
    let data = Dataset {
        nobs: ids.len(),
        label: String::new(),
        timestamp: String::new(),
        variables: vec![
            WriteVariable {
                name: "id".into(),
                storage,
                format: String::new(),
                label: String::new(),
                value_labels: String::new(),
                values: Values::numbers_by_row(move |r| ids[r]),
            },
            WriteVariable {
                name: "s".into(),
                storage: StorageType::Str(1),
                format: String::new(),
                label: String::new(),
                value_labels: String::new(),
                values: Values::Strings(Box::new(move |r| strings[r].as_bytes())),
            },
        ],
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![0, 1],
    };
    let mut out = Vec::new();
    write(&data, &mut out).unwrap();
    Reader::open(Bytes(out), Options::default()).unwrap().metadata().sort_order.clone()
}

#[test]
fn the_sort_order_keeps_only_the_keys_the_rows_follow() {
    // Numbers, then ., then .a to .z; ties broken by the next key.
    assert_eq!(written_sort_order(vec![(1.0, 0), (1.0, 0), (f64::NAN, 1), (f64::NAN, 2)], vec!["b", "c", "a", "a"]), vec![0, 1]);
    assert_eq!(written_sort_order(vec![(-0.0, 0), (0.0, 0)], vec!["b", "a"]), vec![0]);
    // Rows reordered after the sort.
    assert_eq!(written_sort_order(vec![(2.0, 0), (1.0, 0)], vec!["a", "b"]), Vec::<usize>::new());
    assert_eq!(written_sort_order(vec![(f64::NAN, 2), (f64::NAN, 1)], vec!["a", "a"]), Vec::<usize>::new());
    // A float as stored: 1 + 2^-25 rounds to 1, a tie the next key breaks.
    let ids = vec![(1.0, 0), (1.0 + 2f64.powi(-25), 0)];
    assert_eq!(written_sort_order_as(StorageType::Float, ids.clone(), vec!["b", "a"]), vec![0]);
    assert_eq!(written_sort_order(ids, vec!["b", "a"]), vec![0, 1]);
    // Strings by their bytes.
    assert_eq!(written_sort_order(vec![(1.0, 0), (1.0, 0)], vec!["a", "B"]), vec![0]);
    // Rows that straddle two blocks of rows.
    let n = 3000;
    let ids: Vec<(f64, u8)> = (0..n).map(|i| (i as f64, 0)).collect();
    assert_eq!(written_sort_order(ids.clone(), vec!["x"; n]), vec![0, 1]);
    let mut late = ids;
    late.swap(1023, 1024);
    assert_eq!(written_sort_order(late, vec!["x"; n]), Vec::<usize>::new());
}
