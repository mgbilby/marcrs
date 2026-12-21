# Fixtures

Small MARC files this crate's tests read. They were copied from the marc21
DuckDB extension's `test/data/`, which is where they were built, and they
are kept here so `cargo test` needs nothing outside this repository.

| file | what it is |
|---|---|
| `lying_leader.mrc` | a record whose leader length and base address disagree with its directory |
| `malformed.mrc` | damaged records: the reader is expected to refuse them one at a time |
| `multiscript_marc8.mrc` | MARC-8 with escape designations into several LC sets |
| `odd_fields.mrc` | fields with no subfields, unusual indicators, and data before the first delimiter |
| `sample.json` | the same three records as MARC-in-JSON |
| `sample.mrk` | the same three records as breaker text |
| `sample.xml` | the same three records as MARCXML |
| `sample_alma_bib.xml` | one MARCXML record inside an Alma bib envelope |
| `sample_folio_collection.json` | a FOLIO `sourceRecords` collection response |
| `sample_folio_srs.json` | one record inside a FOLIO source-record-storage envelope |
| `sample_koha.xml` | one MARCXML record as Koha exports it |
| `sample_marc8.mrc` | a MARC-8 record, Leader/09 blank |
| `sample_multiscript.mrc` | a UTF-8 record carrying several scripts |
| `sample_oai.xml` | an OAI-PMH ListRecords response, deleted-record stub included |
| `sample_sru.xml` | an SRU searchRetrieve response |
| `sample_utf8.mrc` | three UTF-8 records, Leader/09 `a` |
| `sample_worldshare.xml` | one MARCXML record inside a WorldShare envelope |
| `truncated.mrc` | a record cut off mid-field |
