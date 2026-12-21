# Parity with the DuckDB extension

`marcrs` exists beside [`marc21`](https://github.com/mgbilby/duckdb-marc21),
the DuckDB extension that implements MARC 21 as SQL. The two are separate
implementations of the same record model — one in C++ for a SQL engine, one in
Rust for a program — and this page records what the second covers of the
first's capabilities, so the gap is a list and not an assumption.

The parity claim refers to the extension at **`marc21` 2.0.1.1** (`4ec8924`).
Between `v1.5.6` and that commit no reader this table maps onto changed: the
changes were a buffer-width guard in the C++ writer, Z39.50, and a
compatibility header. Re-syncing is therefore a `git log` check on the
extension's `src/core`, not a port.

| extension capability | reference implementation | status |
|---|---|---|
| call numbers, headings, dedupe keys | — | out of scope: the extension's subject; a second opinion on the *bytes* is what this crate is for |
| cataloging helpers, RDA, 33X generation | — | out of scope: as above |
| crosswalks (MODS, Dublin Core, BIBFRAME) | the extension's `xslt/` sheets, used as published | external: never copied or linked in; `marcrs` writes the MARCXML they read |
| `COPY ... (FORMAT marc)` | `iso2709::write_record` | implemented |
| `COPY ... (FORMAT marcjson)` | `marcjson::write_record`, `write_ndjson` | implemented |
| `COPY ... (FORMAT marcxml)` | `marcxml::write_record`, `write_collection` | implemented |
| `COPY ... (FORMAT mrk)` | `breaker::write_record`, `write_collection` | implemented |
| editing and field surgery | `record::Field` and `Record` methods | implemented |
| gzip and zstd input | `compress::gunzip`, `unzstd` | implemented, opt-in features |
| parallel scans | `iso2709::read_records_parallel` | implemented; `glob` is DuckDB's IO layer, not a MARC question |
| identifier normalization, match keys | — | not yet |
| MARC-8 decoding | `marc8::decode` | implemented |
| MARC-8 encoding | `marc8::encode` | implemented |
| MARCspec addressing | `marcspec::Spec` | implemented: tags, ranges, masks, indicators, subfield ranges, indexes, leader positions; unions, comparison strings and `\$` escapes are refused, not guessed |
| NFC / NFD normalization | `unicode::nfc`, `unicode::nfd` | implemented |
| NFKC / NFKD normalization | — | out of scope: compatibility folding changes what a catalog record says |
| `read_alephseq()` | `alephseq::parse`, `alephseq::write_records` | implemented |
| `read_marc()` | `iso2709::read_records` | implemented |
| `read_marc_breaker()` | `breaker::parse` | implemented |
| `read_marc_subfields()` | `flat::rows` | implemented |
| `read_marcjson()` | `marcjson::parse` | implemented |
| `read_marcxml()` | `marcxml::parse` | implemented |
| `read_microlif()` | — | out of scope: a vendor format with one reader in the world already |
| UNIMARC field semantics | `unimarc::Unimarc`, `unimarc::read_records`, `unimarc::write_record` | implemented from the IFLA specification: reader, writer, field view and structural check, not the format's 4/5/7 blocks |
| structural validation | `validate::validate` | implemented: leader, tags, indicators, subfield codes, control fields, `001` |
| validation rulepacks (Avram) | — | out of scope: needs the cataloging code, which is the extension's subject |
| query and matcher | `query::Query` | implemented as a library DSL, and in the CLI |
| XML schema validation | — | out of scope: the MARCXML reader is a scanner, accepting the shapes the slim schema produces |
| Z39.50, OAI-PMH, SRU clients | — | out of scope: a benchmark that measured a remote server would measure the server. The *responses* do read — see `tests/envelopes.rs` |

The `flat` projection is the shape `read_marc_subfields()` produces, so a whole
file can be read by both implementations and the outputs diffed. Agreeing on a
record model says the readers agree; a row-for-row diff says *where* they stop
agreeing, which is the question worth asking.

```sh
cargo run --release --example flat -- bibs.mrc > rust.tsv
cargo run --release --example flat -- bibs.mrc 245,650 > titles.tsv
```

## Working rule

Every change to parsing or decoding in the extension updates `src/` here in the
same change set, and re-copies the fixtures under `tests/data/` from the
extension's `test/data`. The point of a second reader is that it was written
from the specification and not from the first reader: a fix ported without
re-reading the specification quietly turns it into a copy.

## What is not here

- **Clean-room confirmation.** The similarity and distinctness reports and their
  tooling live in the extension repository under `audit/`, beside the code whose
  independence they evidence.
- **The benchmark harness.** It lives with the Python companion, which owns the
  corpus, the task definitions and the scoring rubric. This repository supplies
  only the two Rust drivers it calls.
