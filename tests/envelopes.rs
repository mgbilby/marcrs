//! Records arrive wrapped: harvested from OAI-PMH, searched over SRU,
//! exported by an ILS, stored by FOLIO. A reader that needed the wrapper
//! stripped first would be a reader nobody could point at a real response.

use marcrs::{marcjson, marcxml, Record};

fn text(name: &str) -> String {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {path}: {e}"))
}

/// Records with fields in them. An envelope element that happens to be
/// called `record` contributes an empty one, and empty ones are not
/// records.
fn substantive(records: Vec<Record>) -> Vec<Record> {
    records.into_iter().filter(|r| !r.fields.is_empty()).collect()
}

fn titles(records: &[Record]) -> Vec<&str> {
    records
        .iter()
        .filter_map(|record| record.subfield("245", 'a'))
        .collect()
}

#[test]
fn reads_an_oai_pmh_listrecords_response() {
    let records = substantive(marcxml::parse(&text("sample_oai.xml")).unwrap());
    assert_eq!(records.len(), 2, "the deleted-record stub is not a record");
    assert_eq!(titles(&records), ["OAI record one", "OAI record three"]);
    assert_eq!(records[0].control_number(), Some("oai-1"));
    assert_eq!(records[1].control_number(), Some("oai-3"));
}

#[test]
fn reads_an_sru_searchretrieve_response() {
    let records = substantive(marcxml::parse(&text("sample_sru.xml")).unwrap());
    assert_eq!(titles(&records), ["SRU record one", "SRU record two"]);
}

#[test]
fn reads_ils_exports_whatever_they_wrap_the_record_in() {
    for (name, title) in [
        ("sample_alma_bib.xml", "Alma envelope record /"),
        ("sample_koha.xml", "Koha biblio record /"),
        ("sample_worldshare.xml", "WorldShare metadata record /"),
    ] {
        let records = substantive(marcxml::parse(&text(name)).unwrap());
        assert_eq!(records.len(), 1, "{name}");
        assert_eq!(records[0].subfield("245", 'a'), Some(title), "{name}");
    }
}

#[test]
fn reads_a_folio_source_record() {
    let records = marcjson::parse(&text("sample_folio_srs.json")).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].control_number(), Some("in00000000404"));
    assert_eq!(records[0].subfield("245", 'a'), Some("FOLIO source record /"));
}

#[test]
fn reads_a_folio_collection_response() {
    let records = marcjson::parse(&text("sample_folio_collection.json")).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(titles(&records), ["FOLIO record one", "FOLIO record two"]);
    assert_eq!(records[1].control_number(), Some("folio-2"));
}

#[test]
fn an_unwrapped_record_writes_back_out_as_plain_marcxml() {
    let records = substantive(marcxml::parse(&text("sample_koha.xml")).unwrap());
    let plain = marcxml::write_collection(&records);
    assert!(!plain.contains("koha"), "the envelope should not survive");
    assert_eq!(marcxml::parse(&plain).unwrap(), records);
}
