//! The commands in `RECIPES.md`, run against the files they name.
//!
//! These assert the documented output, not the behaviour underneath it —
//! that is the unit tests' job. The point is that a recipe printed in the
//! documentation is a claim about what a user will see, and a claim nobody
//! checks is a claim that rots.

use std::process::Command;

const MANIFEST: &str = env!("CARGO_MANIFEST_DIR");
const BIN: &str = env!("CARGO_BIN_EXE_marcrs");

struct Output {
    stdout: String,
    stderr: String,
    code: Option<i32>,
}

fn marcrs(args: &[&str]) -> Output {
    let out = Command::new(BIN)
        .current_dir(MANIFEST)
        .args(args)
        .output()
        .expect("spawn marcrs");
    Output {
        stdout: String::from_utf8(out.stdout).expect("stdout is UTF-8"),
        stderr: String::from_utf8(out.stderr).expect("stderr is UTF-8"),
        code: out.status.code(),
    }
}

fn fresh_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("marcrs-recipes-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// Recipe 1: `select` — one row per record, repeated subfields joined.
#[test]
fn recipe_1_titles_and_subjects_as_a_table() {
    let out = marcrs(&["select", "tests/data/sample_utf8.mrc", "001,245$a,650$a"]);
    assert_eq!(
        out.stdout,
        "001\t245$a\t650$a\n\
         ocm00000001\tŁódź and the river :\tRivers | Cities and towns | Rivers.\n\
         ocm00000002\t日本の歴史 /\t\n\
         ocm00000003\tThe empty record.\t\n"
    );
    assert_eq!(out.stderr, "marcrs: 3 rows, 0 unreadable\n");
    assert_eq!(out.code, Some(0));
}

/// Recipe 2: `count` — the readable records, the failure, and a non-zero exit.
#[test]
fn recipe_2_triage_a_file_that_will_not_load() {
    let out = marcrs(&["count", "tests/data/truncated.mrc"]);
    assert_eq!(out.stdout, "1\n");
    assert!(out.stderr.contains("record 2: no directory terminator"), "{}", out.stderr);
    assert_eq!(out.stderr.lines().last(), Some("marcrs: 1 of 2 records could not be read"));
    assert_eq!(out.code, Some(1));
}

/// Recipe 3: `validate` — structural issues, per record, and a non-zero exit.
#[test]
fn recipe_3_validate_before_loading() {
    let out = marcrs(&["validate", "tests/data/malformed.mrc"]);
    assert_eq!(
        out.stdout,
        "record 2: error: non-numeric directory entry for tag 001\n"
    );
    assert_eq!(out.stderr, "marcrs: 2 records, 1 error, 0 warnings (MARC 21 rules)\n");
    assert_eq!(out.code, Some(1));
}

/// Recipe 4: every writer is its reader's inverse, byte for byte.
#[test]
fn recipe_4_convert_between_formats() {
    let dir = fresh_dir("convert");
    let original = format!("{MANIFEST}/tests/data/sample_utf8.mrc");
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();

    for name in ["out.xml", "out.mrk", "out.json", "out.txt"] {
        let out = marcrs(&["convert", &original, &path(name)]);
        assert_eq!(out.code, Some(0), "{}: {}", name, out.stderr);
    }

    let out = marcrs(&["convert", &path("out.mrk"), &path("back.mrc")]);
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(
        std::fs::read(path("back.mrc")).expect("read back"),
        std::fs::read(&original).expect("read original"),
        "ISO 2709 -> breaker -> ISO 2709 is not byte-identical"
    );

    let out = marcrs(&["convert", &path("out.xml"), &path("back2.mrc")]);
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(
        std::fs::read(path("back2.mrc")).expect("read back2"),
        std::fs::read(&original).expect("read original"),
        "ISO 2709 -> MARCXML -> ISO 2709 is not byte-identical"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Recipe 5: `query` — the DSL, and one line per match with its position.
#[test]
fn recipe_5_ask_a_question_instead_of_a_where_clause() {
    let out = marcrs(&["query", "tests/data/sample_utf8.mrc", r#"650$a ~ "Rivers""#]);
    assert_eq!(out.stdout, "1\tocm00000001\n");
    assert_eq!(out.stderr, "marcrs: 1 of 3 records matched (0 unreadable)\n");
}

/// Recipe 6: MARC-8 bytes in, NFC text out.
#[test]
fn recipe_6_marc8_in_nfc_out() {
    let out = marcrs(&["select", "tests/data/sample_marc8.mrc", "001,245$a"]);
    assert_eq!(out.stdout, "001\t245$a\nmarc8-0001\tŁódź and the café :\n");
    assert_eq!(out.stderr, "marcrs: 1 row, 0 unreadable\n");
    assert!(
        !out.stdout.contains('\u{00a9}'),
        "MARC-8 was decoded as Latin-1: {}",
        out.stdout
    );
}

/// Recipe 7: UNIMARC, both through the CLI and through the view it documents.
#[test]
fn recipe_7_unimarc_decoded_the_way_unimarc_says() {
    let out = marcrs(&[
        "select",
        "examples/data/unimarc.mrc",
        "001,200$a,200$f,210$a,210$c,210$d",
    ]);
    assert_eq!(
        out.stdout,
        "001\t200$a\t200$f\t210$a\t210$c\t210$d\n\
         UNI0001\tLes canards du Québec\tAmélie Côté\tMontréal\tÉditions du Lac\t2024\n"
    );
    assert!(out.stderr.contains("read as UNIMARC"), "{}", out.stderr);

    let bytes = std::fs::read(format!("{MANIFEST}/examples/data/unimarc.mrc")).expect("read sample");
    let mut records = marcrs::unimarc::read_records(&bytes);
    let record = records.next().expect("one record").expect("parsed");
    let view = marcrs::unimarc::Unimarc::new(&record);
    assert_eq!(view.title(), Some("Les canards du Québec"));
    assert_eq!(view.responsibility(), Some("Amélie Côté"));
    assert_eq!(view.place(), Some("Montréal"));
    assert_eq!(view.publisher(), Some("Éditions du Lac"));
    assert_eq!(view.publication_date(), Some("2024"));
}

/// Recipe 8: 880 linkage fields, resolved link or not, are kept verbatim.
#[test]
fn recipe_8_linked_880_fields_survive() {
    let out = marcrs(&["select", "examples/data/linkage_880.mrc", "001,245$a,880"]);
    assert_eq!(
        out.stdout,
        "001\t245$a\t880\n\
         edge-880-linked\tNihon no rekishi /\t245-01/$1 日本の歴史 / 山田太郎.\n\
         edge-880-dangling\tNo linkage here.\t246-99 孤立した代替表記\n"
    );
}

/// Recipe 9: a compressed container is recognised by its bytes.
///
/// The zstd half needs no compressor — the sample is checked in — so it runs
/// under the `zstd` feature alone. The gzip half makes its own container.
#[test]
fn recipe_9_compressed_input() {
    #[cfg(feature = "zstd")]
    {
        let out = marcrs(&["count", "tests/data/sample_utf8.mrc.zst"]);
        assert_eq!(out.stdout, "3\n", "{}", out.stderr);
        assert_eq!(out.code, Some(0));
    }

    #[cfg(feature = "gzip")]
    {
        let data = std::fs::read(format!("{MANIFEST}/tests/data/sample_utf8.mrc")).expect("read");
        let gz = marcrs::compress::gzip(&data).expect("gzip");
        let dir = fresh_dir("gzip");
        let path = dir.join("in.mrc.gz");
        std::fs::write(&path, gz).expect("write");
        let out = marcrs(&["count", &path.to_string_lossy()]);
        assert_eq!(out.stdout, "3\n", "{}", out.stderr);
        assert_eq!(out.code, Some(0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A misnamed container is still read correctly: the extension is a hint, the
/// magic bytes are the fact.
#[cfg(feature = "gzip")]
#[test]
fn recipe_9_explains_the_misnamed_container() {
    let data = std::fs::read(format!("{MANIFEST}/tests/data/sample_utf8.mrc")).expect("read");
    let dir = fresh_dir("misnamed");
    let path = dir.join("misnamed.mrc");
    std::fs::write(&path, marcrs::compress::gzip(&data).expect("gzip")).expect("write");
    let out = marcrs(&["count", &path.to_string_lossy()]);
    assert_eq!(out.stdout, "3\n", "{}", out.stderr);
    let _ = std::fs::remove_dir_all(&dir);
}
