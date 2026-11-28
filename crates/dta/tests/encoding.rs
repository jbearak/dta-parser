//! Labels are decoded with `Encoding::Auto` by default; string values
//! only when asked (ADR 0048). The fixtures are haven's, with label text
//! overwritten in place by bytes in the encodings old files hold.

use std::fs;
use std::path::Path;

use dta::{Bytes, Encoding, Options, Reader};

fn fixture(name: &str) -> Vec<u8> {
    fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../compat/fixtures").join(name)).unwrap()
}

/// Overwrite the text `old` (ending at a NUL, or at the `<` of a tag)
/// with `new`, padded with NULs.
fn patch(bytes: &mut [u8], old: &[u8], new: &[u8]) {
    assert!(new.len() <= old.len());
    let at = (0..bytes.len() - old.len())
        .find(|&i| bytes[i..].starts_with(old) && matches!(bytes[i + old.len()], 0 | b'<'))
        .expect("the text to patch");
    bytes[at..at + old.len()].fill(0);
    bytes[at..at + new.len()].copy_from_slice(new);
}

/// The data label, the label of `count`, the text of the value label
/// "One", and the `text` column.
fn read(bytes: &[u8], options: Options) -> (String, String, String, Vec<String>) {
    let mut reader = Reader::open(Bytes(bytes.to_vec()), options).unwrap();
    let meta = reader.metadata().clone();
    let count = meta.variables.iter().find(|v| v.name == "count").unwrap().label.clone();
    let sets = reader.value_labels().unwrap();
    let one = sets.iter().find(|s| s.name == "count").unwrap().labels[1].text.clone();
    let text = meta.variables.iter().position(|v| v.name == "text").unwrap();
    let column = reader.read(&[text], 0, meta.nobs).unwrap().remove(0);
    let values = (0..column.len()).map(|i| String::from_utf8(column.bytes(i).to_vec()).unwrap()).collect();
    (meta.label, count, one, values)
}

fn patched(name: &str) -> Vec<u8> {
    let mut bytes = fixture(name);
    // DOS code page 850, Windows-1252 and UTF-8 words in one label.
    patch(&mut bytes, b"haven fixture", b"a\xa4o caf\xe9 s\xc3\xad");
    patch(&mut bytes, b"An integer", b"ni\xa4ez a\xa4os");
    patch(&mut bytes, b"One", b"d\xa1a");
    bytes
}

#[test]
fn labels_are_read_with_auto_by_default() {
    for name in ["haven_114.dta", "haven_117.dta", "haven_118.dta"] {
        let (label, count, one, _) = read(&patched(name), Options::default());
        assert_eq!(label, "año café sí", "{name}");
        assert_eq!(count, "niñez años", "{name}");
        assert_eq!(one, "día", "{name}");
    }
}

#[test]
fn string_values_are_read_with_auto_only_when_asked() {
    // haven puts UTF-8 into old releases.
    let bytes = fixture("haven_114.dta");
    let (_, _, _, values) = read(&bytes, Options::default());
    assert_eq!(values[1], "cafÃ©");
    let auto = Options { encoding: Encoding::Auto, ..Options::default() };
    let (_, _, _, values) = read(&bytes, auto);
    assert_eq!(values[1..3], ["café", "中文"]);
    // From 118 too, where values are otherwise read as UTF-8.
    let mut bytes = fixture("haven_118.dta");
    patch(&mut bytes, b"plain", b"caf\xe9");
    let (_, _, _, values) = read(&bytes, Options::default());
    assert_eq!(values[0..3], ["caf\u{fffd}", "café", "中文"]);
    let (_, _, _, values) = read(&bytes, auto);
    assert_eq!(values[0..3], ["café", "café", "中文"]);
}

#[test]
fn an_encoding_given_is_used_for_labels() {
    let bytes = patched("haven_114.dta");
    let w1252 = Options { label_encoding: Encoding::Windows1252, ..Options::default() };
    let (_, count, one, _) = read(&bytes, w1252);
    assert_eq!((count.as_str(), one.as_str()), ("ni¤ez a¤os", "d¡a"));
    // From 118, text is UTF-8 unless auto is asked for.
    let bytes = patched("haven_118.dta");
    let (_, count, _, _) = read(&bytes, w1252);
    assert_eq!(count, "ni\u{fffd}ez a\u{fffd}os");
}

#[test]
fn an_auto_preview_never_reads_a_cut_word_another_way() {
    // DOS code page 850 "étude" in a strN and a strL. Alone, its first
    // byte reads as Windows-1252 "‚", so a preview cut there drops it.
    let mut bytes = fixture("haven_117.dta");
    patch(&mut bytes, b"plain", b"\x82tude");
    patch(&mut bytes, b"short", b"\x82tude");
    let auto = Options { encoding: Encoding::Auto, ..Options::default() };
    let mut reader = Reader::open(Bytes(bytes), auto).unwrap();
    let names: Vec<String> = reader.metadata().variables.iter().map(|v| v.name.clone()).collect();
    let cols = [names.iter().position(|n| n == "text").unwrap(), names.iter().position(|n| n == "big").unwrap()];
    let row = |reader: &mut Reader<Bytes<Vec<u8>>>, k: usize, r: u64| reader.read(&cols[k..=k], r, 1).unwrap()[0].bytes(0).to_vec();
    assert_eq!(row(&mut reader, 0, 0), "étude".as_bytes());
    assert_eq!(row(&mut reader, 1, 1), "étude".as_bytes());
    reader.set_preview(Some(1));
    assert_eq!(row(&mut reader, 0, 0), b"");
    assert_eq!(row(&mut reader, 1, 1), b"");
    reader.set_preview(Some(20));
    assert_eq!(row(&mut reader, 1, 0)[..20], b"long text long text "[..]);
}
