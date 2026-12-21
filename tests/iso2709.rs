//! ISO 2709 against the fixtures in `tests/data`.

use marcrs::iso2709::{self, Encoding};
use marcrs::record::MarcError;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|e| panic!("reading fixture {name}: {e}"))
}

fn records(name: &str) -> Vec<marcrs::Record> {
    iso2709::read_records(&fixture(name), Encoding::Auto)
        .map(|r| r.unwrap_or_else(|e| panic!("parsing {name}: {e}")))
        .collect()
}

#[test]
fn reads_the_utf8_sample() {
    let data = fixture("sample_utf8.mrc");
    assert_eq!(iso2709::count_records(&data), 3);
    let recs = records("sample_utf8.mrc");
    assert_eq!(recs.len(), 3);

    assert_eq!(recs[0].control_number(), Some("ocm00000001"));
    assert_eq!(recs[0].control_field("003"), Some("OCoLC"));
    assert_eq!(
        recs[0].subfield("245", 'a'),
        Some("\u{141}\u{f3}d\u{17a} and the river :")
    );
    assert_eq!(recs[0].subfield("100", 'a'), Some("M\u{fc}ller, Anna,"));
    assert_eq!(
        recs[0].subfields("650", 'a').collect::<Vec<_>>(),
        ["Rivers", "Cities and towns", "Rivers."]
    );
    let f245 = recs[0].fields_with_tag("245").next().unwrap();
    assert_eq!((f245.ind1, f245.ind2), ('1', '0'));

    assert_eq!(recs[1].subfield("880", '6'), Some("245-01"));
    assert_eq!(recs[2].subfield("245", 'a'), Some("The empty record."));
}

#[test]
fn values_arrive_composed() {
    // Whatever the file holds, a value comes out in NFC, so a comparison
    // against a composed literal succeeds.
    for rec in records("sample_utf8.mrc") {
        for field in &rec.fields {
            for sf in &field.subfields {
                assert_eq!(
                    sf.value,
                    marcrs::unicode::nfc(&sf.value),
                    "value {:?} is not NFC",
                    sf.value
                );
            }
        }
    }
}

#[test]
fn round_trips_every_fixture_record() {
    for name in ["sample_utf8.mrc", "sample_multiscript.mrc"] {
        for rec in records(name) {
            let bytes = iso2709::write_record(&rec, Encoding::Utf8).unwrap();
            let again = iso2709::parse_record(&bytes, Encoding::Auto).unwrap();
            assert_eq!(again.fields, rec.fields, "{name} round trip");
            // Only the recomputed positions may differ: 00-04 (length),
            // 09 (encoding) and 12-16 (base address).
            assert_eq!(&again.leader[5..9], &rec.leader[5..9]);
            assert_eq!(&again.leader[10..12], &rec.leader[10..12]);
            assert_eq!(&again.leader[17..24], &rec.leader[17..24]);
        }
    }
}

#[test]
fn reads_a_marc8_record_by_its_leader() {
    let recs = records("sample_marc8.mrc");
    assert_eq!(recs.len(), 1);
    // Leader/09 is blank, so the values are MARC-8 and decode to composed
    // Latin letters.
    assert_eq!(recs[0].leader.chars().nth(9), Some(' '));
    let title = recs[0].subfield("245", 'a').unwrap();
    assert!(title.contains('\u{e9}'), "expected a composed acute in {title:?}");
}

#[test]
fn decodes_multiscript_marc8() {
    let recs = records("multiscript_marc8.mrc");
    assert!(!recs.is_empty());
    let mut scripts = String::new();
    for rec in &recs {
        for field in &rec.fields {
            for sf in &field.subfields {
                scripts.push_str(&sf.value);
            }
        }
    }
    // Escape designations should have produced characters well outside
    // Latin-1; a decoder that ignored them would produce none.
    assert!(
        scripts.chars().any(|c| c as u32 > 0x0400),
        "no non-Latin characters decoded from {scripts:?}"
    );
    assert!(
        !scripts.contains('\u{1b}'),
        "an escape sequence survived into the text"
    );
}

#[test]
fn believes_the_directory_when_the_leader_lies() {
    let recs = records("lying_leader.mrc");
    assert_eq!(recs.len(), 1);
    assert!(recs[0].fields.iter().any(|f| f.tag == "245"));
}

#[test]
fn reads_odd_but_legal_fields() {
    let recs = records("odd_fields.mrc");
    assert!(!recs.is_empty());
}

#[test]
fn refuses_damaged_records_without_losing_the_file() {
    let data = fixture("malformed.mrc");
    let results: Vec<_> = iso2709::read_records(&data, Encoding::Auto).collect();
    assert!(results.len() > 1, "the file should hold several records");
    assert!(
        results.iter().any(|r| r.is_err()),
        "the malformed fixture should produce at least one error"
    );
    // Every error names its reason rather than being a bare string.
    for result in &results {
        if let Err(err) = result {
            assert!(!matches!(err, MarcError::Malformed(_)), "{err}");
        }
    }
}

#[test]
fn a_truncated_record_is_an_error_not_a_panic() {
    let data = fixture("truncated.mrc");
    let results: Vec<_> = iso2709::read_records(&data, Encoding::Auto).collect();
    assert!(!results.is_empty());
}

#[test]
fn the_structural_count_agrees_with_the_parser_on_good_input() {
    for name in ["sample_utf8.mrc", "sample_marc8.mrc", "sample_multiscript.mrc"] {
        let data = fixture(name);
        assert_eq!(
            iso2709::count_records(&data),
            iso2709::read_records(&data, Encoding::Auto)
                .filter(|r| r.is_ok())
                .count(),
            "{name}"
        );
    }
}

#[test]
fn round_trips_a_marc8_record_through_marc8() {
    for name in ["sample_marc8.mrc", "multiscript_marc8.mrc", "sample_multiscript.mrc"] {
        for rec in records(name) {
            let bytes = iso2709::write_record(&rec, Encoding::Marc8).unwrap();
            assert_eq!(bytes[9], b' ', "{name}: Leader/09 should say MARC-8");
            let again = iso2709::parse_record(&bytes, Encoding::Auto).unwrap();
            assert_eq!(again.fields, rec.fields, "{name} MARC-8 round trip");
        }
    }
}
