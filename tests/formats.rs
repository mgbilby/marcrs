//! The same three records, in four formats, must read the same.
//!
//! `tests/data` holds one small file per format, all carrying the same
//! records. Each reader is checked against the others rather than against a
//! transcript of what it should produce, so a mistake has to be made
//! identically in four places to go unnoticed.

use marcrs::{alephseq, breaker, iso2709, marcjson, marcxml, Record};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|e| panic!("reading fixture {name}: {e}"))
}

fn text(name: &str) -> String {
    String::from_utf8(fixture(name)).expect("fixture is UTF-8")
}

fn from_iso() -> Vec<Record> {
    iso2709::read_records(&fixture("sample_utf8.mrc"), iso2709::Encoding::Auto)
        .map(|r| r.expect("sample_utf8.mrc parses"))
        .collect()
}

/// Compare records field by field. Leaders are excluded: only ISO 2709 has
/// a length and a base address to carry, and the text formats keep the
/// zeroes the record was written with.
fn assert_same_fields(left: &[Record], right: &[Record], what: &str) {
    assert_eq!(left.len(), right.len(), "{what}: record count");
    for (at, (a, b)) in left.iter().zip(right).enumerate() {
        assert_eq!(a.fields, b.fields, "{what}: record {}", at + 1);
    }
}

#[test]
fn marcxml_reads_the_same_records_as_iso2709() {
    assert_same_fields(&marcxml::parse(&text("sample.xml")).unwrap(), &from_iso(), "marcxml");
}

#[test]
fn marc_in_json_reads_the_same_records_as_iso2709() {
    assert_same_fields(&marcjson::parse(&text("sample.json")).unwrap(), &from_iso(), "marcjson");
}

#[test]
fn breaker_reads_the_same_records_as_iso2709() {
    assert_same_fields(&breaker::parse(&text("sample.mrk")).unwrap(), &from_iso(), "breaker");
}

#[test]
fn every_writer_is_the_inverse_of_its_reader() {
    let records = from_iso();

    let xml = marcxml::write_collection(&records);
    assert_same_fields(&marcxml::parse(&xml).unwrap(), &records, "marcxml round trip");

    let json = marcjson::write_collection(&records);
    assert_same_fields(&marcjson::parse(&json).unwrap(), &records, "marcjson round trip");

    let ndjson = marcjson::write_ndjson(&records);
    assert_same_fields(&marcjson::parse(&ndjson).unwrap(), &records, "ndjson round trip");

    let mrk = breaker::write_collection(&records);
    assert_same_fields(&breaker::parse(&mrk).unwrap(), &records, "breaker round trip");

    let mut iso = Vec::new();
    for record in &records {
        iso.extend_from_slice(&iso2709::write_record(record, iso2709::Encoding::Utf8).unwrap());
    }
    let reread: Vec<Record> = iso2709::read_records(&iso, iso2709::Encoding::Auto)
        .map(|r| r.unwrap())
        .collect();
    assert_same_fields(&reread, &records, "iso2709 round trip");

    // And through MARC-8, which is the longest way round: decompose, write
    // marks before their bases, decode, recompose.
    let mut marc8 = Vec::new();
    for record in &records {
        marc8.extend_from_slice(&iso2709::write_record(record, iso2709::Encoding::Marc8).unwrap());
    }
    let reread: Vec<Record> = iso2709::read_records(&marc8, iso2709::Encoding::Auto)
        .map(|r| r.unwrap())
        .collect();
    assert_same_fields(&reread, &records, "marc-8 round trip");
}

#[test]
fn aleph_sequential_carries_the_same_records() {
    // No Aleph fixture ships with the extension, so one is built from the
    // records themselves and read back.
    let records = from_iso();
    let mut text = String::new();
    for (at, record) in records.iter().enumerate() {
        let id = format!("{:09}", at + 1);
        text.push_str(&format!(
            "{id} LDR   L {}\n",
            record.leader.replace(' ', "^")
        ));
        for field in &record.fields {
            if field.is_control() {
                text.push_str(&format!(
                    "{id} {}   L {}\n",
                    field.tag,
                    field.control_value.as_deref().unwrap_or("").replace(' ', "^")
                ));
            } else {
                let mut body = String::new();
                for subfield in &field.subfields {
                    body.push_str(&format!("$${}{}", subfield.code, subfield.value));
                }
                text.push_str(&format!(
                    "{id} {}{}{} L {body}\n",
                    field.tag, field.ind1, field.ind2
                ));
            }
        }
    }
    let parsed = alephseq::parse(&text).unwrap();
    assert_eq!(parsed.len(), records.len());
    for (a, b) in parsed.iter().zip(&records) {
        // Control values had their spaces written as carets and read back.
        assert_eq!(a.fields, b.fields);
        assert_eq!(a.leader, b.leader);
    }
}

/// Reading a fixture and writing it back should reproduce the file, not
/// merely something that reads the same. The fixtures were written by the
/// extension's own writers, so this is the strongest available statement
/// that these writers agree with those: not "equivalent", but the same
/// bytes.
#[test]
fn writing_a_fixture_back_reproduces_it() {
    let mrk = text("sample.mrk");
    assert_eq!(breaker::write_collection(&breaker::parse(&mrk).unwrap()), mrk);

    let json = text("sample.json");
    assert_eq!(marcjson::write_collection(&marcjson::parse(&json).unwrap()), json);

    // MARCXML with one exception: the fixture indents each record by two
    // spaces inside the collection element and the extension's own writer
    // does not, so the comparison is against the fixture dedented.
    let xml = text("sample.xml");
    let dedented: String = xml
        .lines()
        .map(|line| line.strip_prefix("  ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n");
    let ours = marcxml::write_collection(&marcxml::parse(&xml).unwrap());
    assert_eq!(ours.trim_end(), dedented.trim_end());
}
