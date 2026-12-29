//! Every part the component holds has its notice in `script/notices`, which the image carries.

use std::collections::BTreeSet;

use super::built;

const LIST: &str = include_str!("../../../../../script/notices/README.md");
/// What each shared library of the component comes from, as the list names it.
const LIBRARIES: [(&str, &str); 8] = [
    ("libpython3.15.so", "CPython"),
    ("libcomponentize_py_runtime.so", "componentize-py's runtime"),
    (
        "libcomponentize_py_bindings.so",
        "componentize-py's runtime",
    ),
    ("libc.so", "wasi-libc"),
    ("libdl.so", "wasi-libc"),
    ("libwasi-emulated-getpid.so", "wasi-libc"),
    ("libwasi-emulated-process-clocks.so", "wasi-libc"),
    ("libwasi-emulated-signal.so", "wasi-libc"),
];
/// What each part inside those libraries is known by in their bytes.
const INSIDE: [(&str, &str); 7] = [
    ("mpd_qadd", "libmpdec"),
    ("mimalloc", "mimalloc"),
    ("Hacl_", "HACL"),
    ("XML_", "libexpat"),
    ("SQLite format 3", "SQLite"),
    ("adler32", "zlib"),
    ("TZif", "tzdata"),
];
/// Where the path of a Rust crate's source starts, in the messages of its panics.
const CRATES: &[u8] = b"/registry/src/";

fn component() -> Vec<u8> {
    std::fs::read(built().join("script.wasm")).unwrap()
}

/// Where `text` ends, each time it is in `bytes`.
fn ends_of<'a>(bytes: &'a [u8], text: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    let ends = bytes.windows(text.len()).enumerate();
    ends.filter(move |(_, found)| *found == text)
        .map(|(at, _)| at + text.len())
}

/// The name that ends at `end`, when it is a library's: WebAssembly writes a name after its length.
fn library(bytes: &[u8], end: usize) -> Option<String> {
    (6..64).find_map(|length| {
        let start = end.checked_sub(length)?;
        let written = usize::from(*bytes.get(start.checked_sub(1)?)?) == length;
        let name = str::from_utf8(&bytes[start..end]).ok()?;
        (written && name.starts_with("lib") && !name.contains(' ')).then(|| name.to_owned())
    })
}

#[test]
fn every_library_of_the_component_has_its_notice() {
    let bytes = component();
    let found: BTreeSet<String> = ends_of(&bytes, b".so")
        .filter_map(|end| library(&bytes, end))
        .collect();
    let known = LIBRARIES.map(|(library, _)| library.to_owned());
    assert_eq!(found, BTreeSet::from(known));
    for (_, part) in LIBRARIES {
        assert!(LIST.contains(part), "{part} has no notice");
    }
}

#[test]
fn every_part_inside_the_libraries_has_its_notice() {
    let bytes = component();
    for (known_by, part) in INSIDE {
        assert!(
            ends_of(&bytes, known_by.as_bytes()).next().is_some(),
            "{part} is gone"
        );
        assert!(LIST.contains(part), "{part} has no notice");
    }
}

#[test]
fn every_rust_crate_of_the_component_has_its_notice() {
    let bytes = component();
    let crates: BTreeSet<String> = ends_of(&bytes, CRATES)
        .filter_map(|end| {
            let path = bytes[end..].split(|byte| *byte == b'/').nth(1)?;
            let (name, _version) = str::from_utf8(path).ok()?.rsplit_once('-')?;
            Some(name.to_owned())
        })
        .collect();
    assert!(crates.contains("pyo3"), "{crates:?}");
    let list = LIST.to_lowercase();
    for name in crates {
        // `pyo3-ffi` is a crate of PyO3's own.
        assert!(
            list.contains(name.trim_end_matches("-ffi")),
            "{name} has no notice"
        );
    }
}

#[test]
fn every_notice_the_list_names_is_there() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/script/notices");
    let rows = LIST.lines().filter(|line| line.starts_with("| ")).skip(1);
    for row in rows {
        let file = row.rsplit_once("](").unwrap().1.trim_end_matches(") |");
        let notice = std::fs::read_to_string(format!("{folder}/{file}")).unwrap();
        assert!(notice.len() > 300, "{file} is no notice");
    }
}
