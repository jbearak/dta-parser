//! `write_file` and the writer's refusals: a failed write leaves the file
//! that was there, and nothing beside it; data is never written that
//! readers would put under the wrong name or label.

use std::fs;
use std::path::{Path, PathBuf};

use dta::{write, write_file, Bytes, Dataset, ErrorKind, Options, Reader, StorageType, ValueLabel, ValueLabelSet, Values, WriteOptions, WriteVariable};

fn dataset<'a>(values: &'a [f64], names: &[&str]) -> Dataset<'a> {
    Dataset {
        nobs: values.len(),
        label: String::new(),
        timestamp: String::new(),
        variables: names
            .iter()
            .map(|&name| WriteVariable {
                name: name.into(),
                storage: StorageType::Byte,
                format: String::new(),
                label: String::new(),
                value_labels: String::new(),
                values: Values::numbers_by_row(move |i| (values[i], 0)),
            })
            .collect(),
        value_labels: vec![],
        characteristics: vec![],
        sort_order: vec![],
    }
}

/// A new, empty directory for one test.
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dta-write-file-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn entries(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

fn first_value(path: &Path) -> f64 {
    let mut r = Reader::open(Bytes(fs::read(path).unwrap()), Options::default()).unwrap();
    match &r.read(&[0], 0, 1).unwrap()[0] {
        dta::Column::Numbers { values, .. } => values[0],
        _ => panic!("numbers"),
    }
}

#[test]
fn a_failed_write_leaves_the_file_that_was_there() {
    // The file was created (so emptied) before the data was checked, and
    // removed when the check failed: the old file was lost.
    let d = dir("failed");
    let path = d.join("x.dta");
    fs::write(&path, b"precious").unwrap();
    let err = write_file(&path, &dataset(&[1000.0], &["x"]), &WriteOptions::default()).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Invalid, "{err}");
    assert_eq!(fs::read(&path).unwrap(), b"precious");
    assert_eq!(entries(&d), ["x.dta"], "no staging file is left");
    // A write that succeeds replaces it.
    write_file(&path, &dataset(&[7.0], &["x"]), &WriteOptions::default()).unwrap();
    assert_eq!(first_value(&path), 7.0);
    assert_eq!(entries(&d), ["x.dta"]);
}

#[cfg(unix)]
#[test]
fn links_are_followed_and_permissions_kept() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let d = dir("links");
    let target = d.join("target.dta");
    fs::write(&target, b"old").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
    let link = d.join("link.dta");
    symlink("target.dta", &link).unwrap();
    write_file(&link, &dataset(&[3.0], &["x"]), &WriteOptions::default()).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "the link stays a link");
    assert_eq!(first_value(&target), 3.0);
    assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o640);
    // A dangling link: the file it names is made.
    let dangling = d.join("dangling.dta");
    symlink("made.dta", &dangling).unwrap();
    write_file(&dangling, &dataset(&[4.0], &["x"]), &WriteOptions::default()).unwrap();
    assert_eq!(first_value(&d.join("made.dta")), 4.0);
    // A directory is refused, not replaced.
    let sub = d.join("sub.dta");
    fs::create_dir(&sub).unwrap();
    let err = write_file(&sub, &dataset(&[1.0], &["x"]), &WriteOptions::default()).unwrap_err();
    assert!(err.to_string().contains("is a directory"), "{err}");
    assert!(sub.is_dir());
    assert_eq!(entries(&d), ["dangling.dta", "link.dta", "made.dta", "sub.dta", "target.dta"]);
    // A device is written to, not replaced.
    write_file("/dev/null", &dataset(&[1.0], &["x"]), &WriteOptions::default()).unwrap();
    assert!(!fs::metadata("/dev/null").unwrap().is_file());
}

#[cfg(unix)]
#[test]
fn a_file_in_a_directory_that_takes_no_new_files_is_written_in_place() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("readonly");
    let path = d.join("x.dta");
    fs::write(&path, b"precious").unwrap();
    fs::set_permissions(&d, fs::Permissions::from_mode(0o555)).unwrap();
    // Data that cannot be written leaves the file alone; data that can
    // replaces it in place.
    let failed = write_file(&path, &dataset(&[1000.0], &["x"]), &WriteOptions::default());
    let kept = fs::read(&path).unwrap();
    let written = write_file(&path, &dataset(&[5.0], &["x"]), &WriteOptions::default());
    let value = written.as_ref().ok().map(|_| first_value(&path));
    let listed = entries(&d);
    fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(failed.is_err());
    assert_eq!(kept, b"precious");
    written.unwrap();
    assert_eq!(value, Some(5.0));
    assert_eq!(listed, ["x.dta"]);
}

#[test]
fn duplicate_names_are_refused() {
    // Readers find a variable or a label set by name: a second of one
    // name puts data or labels under the wrong variable.
    let mut out = Vec::new();
    let err = write(&dataset(&[1.0], &["a", "b", "a"]), &mut out).unwrap_err();
    assert!(err.to_string().contains("two variables are named a"), "{err}");
    // Names differing in case are different names, as in Stata.
    write(&dataset(&[1.0], &["a", "A"]), &mut Vec::new()).unwrap();
    let set = |text: &str| ValueLabelSet {
        name: "lab".into(),
        labels: vec![ValueLabel { value: 1.0, missing: 0, text: text.into() }],
    };
    let mut data = dataset(&[1.0], &["a"]);
    data.value_labels = vec![set("first"), set("second")];
    let err = write(&data, &mut Vec::new()).unwrap_err();
    assert!(err.to_string().contains("two value label sets are named lab"), "{err}");
}

#[test]
fn a_nul_in_a_format_or_the_timestamp_is_refused() {
    // Readers stop these fields at a NUL: "%3s\0tail" read back as "%3s".
    let mut data = dataset(&[1.0], &["a"]);
    data.variables[0].format = "%9.0g\0tail".into();
    let err = write(&data, &mut Vec::new()).unwrap_err();
    assert!(err.to_string().contains("has a NUL"), "{err}");
    let mut data = dataset(&[1.0], &["a"]);
    data.timestamp = "abc\0def".into();
    let err = write(&data, &mut Vec::new()).unwrap_err();
    assert!(err.to_string().contains("has a NUL"), "{err}");
}

#[test]
fn a_label_of_a_missing_code_past_z_is_refused() {
    // Code 28 and up are no missing value; they wrapped the label's value.
    let set = |missing: u8| ValueLabelSet {
        name: "lab".into(),
        labels: vec![ValueLabel { value: f64::NAN, missing, text: "x".into() }],
    };
    let mut data = dataset(&[1.0], &["a"]);
    data.value_labels = vec![set(27)];
    write(&data, &mut Vec::new()).unwrap();
    for missing in [28, 255] {
        data.value_labels = vec![set(missing)];
        let err = write(&data, &mut Vec::new()).unwrap_err();
        assert!(err.to_string().contains("past .z"), "{err}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_followed_as_the_filesystem_does_and_a_read_only_file_stays_unwritten() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let d = dir("dotdot");
    // alias -> real/sub, so alias/.. is real, not d.
    // inner exists only under real, so a file staged in d/inner fails.
    fs::create_dir_all(d.join("real/sub")).unwrap();
    fs::create_dir_all(d.join("real/inner")).unwrap();
    symlink("real/sub", d.join("alias")).unwrap();
    symlink("alias/../inner/t.dta", d.join("out.dta")).unwrap();
    write_file(d.join("out.dta"), &dataset(&[2.0], &["x"]), &WriteOptions::default()).unwrap();
    assert_eq!(first_value(&d.join("real/inner/t.dta")), 2.0);
    assert!(!d.join("inner").exists());
    // A file one may not write, in a directory one may.
    let ro = d.join("ro.dta");
    fs::write(&ro, b"keep").unwrap();
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o444)).unwrap();
    assert!(write_file(&ro, &dataset(&[1.0], &["x"]), &WriteOptions::default()).is_err());
    assert_eq!(fs::read(&ro).unwrap(), b"keep");
}
