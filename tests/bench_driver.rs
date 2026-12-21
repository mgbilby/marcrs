//! The benchmark driver, exercised on every task it claims to support.
//!
//! The claim in the README is the thing being tested: a task listed as
//! supported has to produce a file, and a conversion has to come back to
//! where it started.

use std::path::{Path, PathBuf};
use std::process::Command;

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join("marcrs-bench-driver");
    std::fs::create_dir_all(&dir).expect("scratch directory");
    dir
}

fn drive(task: &str, input: &Path, output_name: &str) -> PathBuf {
    let output = scratch().join(output_name);
    let status = Command::new(env!("CARGO_BIN_EXE_bench-driver"))
        .args([task, &input.display().to_string(), &output.display().to_string()])
        .status()
        .expect("running bench-driver");
    assert!(status.success(), "{task} failed");
    output
}

#[test]
fn counts_the_records_in_a_file() {
    let out = drive("t1_count", &data("sample_utf8.mrc"), "count.txt");
    assert_eq!(std::fs::read_to_string(out).unwrap(), "3\n");
}

#[test]
fn extracts_one_line_per_record() {
    let out = drive("t2_extract", &data("sample_utf8.mrc"), "extract.tsv");
    let text = std::fs::read_to_string(out).unwrap();
    assert_eq!(text.lines().count(), 3);
    let first = text.lines().next().unwrap();
    let (title, subjects) = first.split_once('\t').expect("a tab per line");
    assert!(title.ends_with("and the river :"), "{title:?}");
    assert_eq!(subjects, "Rivers|Cities and towns|Rivers.");
    // A record with no 650 still gets its line, with an empty second column.
    assert!(text.lines().nth(2).unwrap().ends_with('\t'));
}

#[test]
fn profiles_tags_and_subfield_codes() {
    let out = drive("t3_frequency", &data("sample_utf8.mrc"), "frequency.tsv");
    let text = std::fs::read_to_string(out).unwrap();
    assert!(text.contains("001\t3\n"), "control fields count by bare tag");
    assert!(text.contains("245a\t3\n"), "subfields count by tag and code");
    // Sorted by token under a binary collation.
    let tokens: Vec<&str> = text.lines().map(|l| l.split('\t').next().unwrap()).collect();
    let mut sorted = tokens.clone();
    sorted.sort_unstable();
    assert_eq!(tokens, sorted);
}

#[test]
fn converts_to_marcxml_and_back_again() {
    let xml = drive("t4_to_xml", &data("sample_utf8.mrc"), "collection.xml");
    let text = std::fs::read_to_string(&xml).unwrap();
    assert_eq!(text.matches("<record>").count(), 3);
    let back = drive("w4_xml_to_iso", &xml, "from_xml.mrc");
    assert_eq!(
        std::fs::read(back).unwrap(),
        std::fs::read(data("sample_utf8.mrc")).unwrap(),
        "MARCXML and back should reproduce the file byte for byte"
    );
}

#[test]
fn converts_to_breaker_text_and_back_again() {
    let mrk = drive("w1_break", &data("sample_utf8.mrc"), "collection.mrk");
    let text = std::fs::read_to_string(&mrk).unwrap();
    assert_eq!(text.matches("=LDR  ").count(), 3);
    let back = drive("w2_make", &mrk, "from_mrk.mrc");
    assert_eq!(
        std::fs::read(back).unwrap(),
        std::fs::read(data("sample_utf8.mrc")).unwrap(),
        "breaker text and back should reproduce the file byte for byte"
    );
}

#[test]
fn filters_english_monographs() {
    let out = drive("t5_filter", &data("sample_utf8.mrc"), "filtered.mrc");
    let bytes = std::fs::read(out).unwrap();
    // One of the three sample records is a monograph with 008/35-37 eng.
    assert_eq!(marcrs::count_records(&bytes), 1);
}

#[test]
fn converts_marc8_to_utf8() {
    let out = drive("w5_marc8", &data("sample_marc8.mrc"), "utf8.mrc");
    let bytes = std::fs::read(out).unwrap();
    assert_eq!(bytes[9], b'a', "Leader/09 should now say UTF-8");
    let record = marcrs::parse_record(&bytes, marcrs::Encoding::Auto).unwrap();
    assert!(record.subfield("245", 'a').unwrap().contains('\u{e9}'));
}

#[test]
fn refuses_a_task_it_does_not_have() {
    let status = Command::new(env!("CARGO_BIN_EXE_bench-driver"))
        .args(["t9_invented", "in", "out"])
        .status()
        .expect("running bench-driver");
    assert_eq!(status.code(), Some(2), "an unsupported task exits 2");
}
