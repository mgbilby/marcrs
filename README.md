# marcrs

[![crates.io](https://img.shields.io/crates/v/marcrs.svg)](https://crates.io/crates/marcrs)
[![Documentation](https://docs.rs/marcrs/badge.svg)](https://docs.rs/marcrs)
[![ci](https://github.com/mgbilby/marcrs/actions/workflows/ci.yml/badge.svg)](https://github.com/mgbilby/marcrs/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 1.87+](https://img.shields.io/badge/rust-1.87%2B-orange.svg)](#rust-version-support)

Read, write, query, validate and edit MARC 21 records in pure Rust — a library
and a command-line tool.

- **Seven formats in, seven back out.** ISO 2709, MARCXML, MARC-in-JSON,
  breaker text, plain text, Aleph sequential and UNIMARC are all read and
  written; the first five round-trip byte for byte. MARC-8 ⇄ UTF-8 over all 12
  Library of Congress sets, NFC out by default and NFD on request.
- **Works on the record, not just the file.** A typed `Record`/`Field`/`Subfield`
  you can edit, a query language over tags and leader positions, MARCspec
  addressing (`2XX`, `245{1,0}$a-c`, `245[0]$a`, `LDR/05-07`), structural
  validation with severities, and named-field views for UNIMARC.
- **A library or one binary.** `marcrs` offers `convert`, `count`, `query`,
  `validate` and `select`; gzip and zstd are opt-in features and nothing else is
  required to build it. It compiles for `wasm32`, and a damaged record costs one
  record rather than the file.

**Status: 0.1.1.** There is no crosswalk code here: MODS, Dublin Core, BIBFRAME
and the national-dialect sheets are XSLT, published with
[marc21-duckdb](https://github.com/mgbilby/duckdb-marc21/tree/v2.0.1/xslt) and
run by any XSLT processor over this crate's MARCXML
([RECIPES.md](RECIPES.md#10-crosswalks-run-from-outside-the-crate)). Nor are
there Avram rulepacks or Z39.50, OAI-PMH and SRU clients: those need the
cataloguing code or a network, and this crate deliberately has neither. How it
compares with the other MARC crates on crates.io is in
[COMPARISON.md](COMPARISON.md).

## Usage

```toml
[dependencies]
marcrs = "0.1"
```

```rust
use marcrs::{iso2709, marcxml, Encoding};

fn main() -> Result<(), marcrs::MarcError> {
    let bytes = std::fs::read("bibs.mrc").expect("bibs.mrc");

    let mut records = Vec::new();
    for record in iso2709::read_records(&bytes, Encoding::Auto) {
        records.push(record?); // a bad record costs that record
    }

    for record in &records {
        println!(
            "{} {}",
            record.control_number().unwrap_or("?"),
            record.subfield("245", 'a').unwrap_or("(untitled)")
        );
    }

    std::fs::write("bibs.xml", marcxml::write_collection(&records)).expect("write");
    Ok(())
}
```

`Encoding::Auto` follows Leader/09 — `a` is UTF-8, anything else MARC-8 — and
`Encoding::Marc8` / `Encoding::Utf8` override it. Every format has the same
shape: `marcxml::parse`, `marcjson::parse`, `breaker::parse`, `text::parse` and
`alephseq::parse` take text and return `Vec<Record>`, and the matching
`write_record` / `write_collection` take it back — `alephseq::write_records` and
`unimarc::write_record` included, the latter writing UTF-8 ISO 2709 with
Leader/09 blank and the character sets declared in 100$a. Editing lives on `Record` and
`Field` — `add_field`, `insert_field`, `remove_fields`, `set_control_field`,
`Field::set_subfield`, `Field::set_indicators` — and
[the API documentation](https://docs.rs/marcrs) covers the rest, including
`query`, `marcspec`, `validate` and the UNIMARC view.

## Command-line tool

```sh
cargo install marcrs --bin marcrs
```

```sh
marcrs select bibs.mrc '001,245$a'
```

```text
001	245$a
ocm00000001	Łódź and the river :
ocm00000002	日本の歴史 /
ocm00000003	The empty record.
marcrs: 3 rows, 0 unreadable
```

`select` writes TSV: one row per record, one column per MARCspec expression or
query selector, a repeated value joined by ` | `. The other commands:

| command | what it does |
|---|---|
| `marcrs convert in out` | read one format, write another; `--tags 245,650` keeps only those, `--unimarc` writes UNIMARC |
| `marcrs count in` | records read, and one line per record it could not read |
| `marcrs query in '<expr>'` | record number and `001` for each match |
| `marcrs select in '245$a,650$a'` | TSV, as above; any MARCspec, e.g. `2XX$a,LDR/05-07` |
| `marcrs validate in` | structural issues, per record |

The format of each side comes from its extension — `.mrc`, `.marc`, `.xml`,
`.json`, `.ndjson`, `.mrk`, `.seq`, `.txt` — and a `.gz` or `.zst` suffix is
decompressed when the matching feature is on. The exit status is 0 on success,
1 when input could not be read or is structurally invalid, and 2 for a usage
error, so `count` and `validate` can gate a pipeline. Worked examples with real
output, one per command, are in [RECIPES.md](RECIPES.md).

## Cargo features

- `gzip` (off): reading gzip containers, through `flate2` with its Rust backend.
  Adds `compress::gunzip`, `compress::gzip` and the CLI's `.gz` suffix.
- `zstd` (off): reading zstd containers, through `ruzstd`. Adds
  `compress::unzstd` and the CLI's `.zst` suffix. There is no zstd writer.

Both are pure Rust and build on `wasm32`. `compress::decompress` sniffs the
magic bytes, so a caller with both features on need not say which container it
was handed — and a misnamed file still reads. Neither feature is reachable
unless asked for; `cargo build` with no features fetches nothing.

## Formats

| format | read | write |
|---|:--:|:--:|
| ISO 2709 (`.mrc`) | ✅ | ✅ |
| MARCXML, LC slim schema — OAI-PMH, SRU, Koha, Alma, WorldShare envelopes | ✅ | ✅ |
| MARC-in-JSON — single, array, NDJSON, FOLIO SRS and collection | ✅ | ✅ |
| Breaker / MARCMaker (`.mrk`) | ✅ | ✅ |
| Flexible / plain text (`.txt`) | ✅ | ✅ |
| Aleph sequential (`.seq`) | ✅ | ✅ |
| UNIMARC | ✅ | ✅ |
| MARC-8 ⇄ UTF-8, NFC or NFD | ✅ | ✅ |
| gzip container (`.gz`), by magic bytes | ✅ | ✅ |
| zstd container (`.zst`), by magic bytes | ✅ | — |

Addressing is MARCspec — `2XX`, `245{1,0}$a-c`, `245[0]$a`, `LDR/05-07` — which
`select` and `marcspec::Spec` take.

Aleph sequential is written with the digits of `001` as its nine-column system
number, and refused when `001` has none or more than nine. UNIMARC is written as
UTF-8 ISO 2709 — Leader/09 blank, `22` indicators, the `4500` entry map, and
`100$a/26-27` declaring ISO 10646 — and refuses MARC-8, which UNIMARC does not
define; `marcrs convert bibs.xml out.mrc --unimarc` does it from the CLI, and a
`.mrc` that looks like UNIMARC is read back as one.

Both containers are features, off by default: gzip writes as well as reads
(`compress::gzip`), zstd reads only.

## Rust version support

The minimum supported Rust version is **1.87**. It is not chosen for comfort:
`ruzstd` declares that floor, and since the `zstd` feature would otherwise be
unbuildable at the crate's own MSRV, the MSRV is set to the highest any feature
needs. CI runs the suite on 1.87, on stable and on the pinned 1.93.0, all with
`--all-features`, so no configuration is left above the floor. The pin in
`rust-toolchain.toml` is for reproducible development and is not shipped in the
published crate.

## Development

```sh
cargo test                  # 164 tests, nothing fetched
cargo test --all-features   # 169, with both decoders
```

Two tables are too large to write by hand, so both are generated by a committed
script and checked in:

```sh
python3 tools/gen_marc8_tables.py tools/lc/codetables.xml --check src/marc8/tables.rs
python3 tools/gen_unicode_tables.py --from-python --expect-version 14.0.0
```

Each generator takes `--check PATH` instead of writing, and exits non-zero when
the committed file is not exactly what it produces, so a drifted table cannot
pass unnoticed; CI runs the MARC-8 check against the committed copy of LC's
file. The fixtures under `tests/data/` and the two samples under `examples/data/`
are borrowed from the `marc21` DuckDB extension, where they were built, and
their provenance is recorded in [tests/data/README.md](tests/data/README.md) and
[examples/data/PROVENANCE.md](examples/data/PROVENANCE.md).

## See also

- [RECIPES.md](RECIPES.md) — nine worked questions, each beside the SQL that
  answers it in the DuckDB extension.
- [COMPARISON.md](COMPARISON.md) — feature and coverage tables against the other
  MARC crates on crates.io, built from their published artefacts.
- [docs/PARITY.md](docs/PARITY.md) — the same record model in C++ and Rust, what
  the extension does that this crate does not, and the benchmark drivers.

## License

Licensed under the [MIT license](LICENSE).

The MARC-8 tables in `src/marc8/tables.rs` are generated from the Library of
Congress's published [`codetables.xml`](https://www.loc.gov/marc/specifications/codetables.xml),
a US Government work, and the Unicode tables in `src/unicode/tables.rs` from the
Unicode Character Database version 14.0.0; the committed copies and their
hashes are recorded in [tools/lc/PROVENANCE.md](tools/lc/PROVENANCE.md). Borrowed
test data keeps its own licence, noted beside it in
[tests/data/README.md](tests/data/README.md) and
[examples/data/PROVENANCE.md](examples/data/PROVENANCE.md).
