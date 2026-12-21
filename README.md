# marcrs

MARC 21 in pure Rust: ISO 2709, MARCXML, MARC-in-JSON, breaker text and Aleph
sequential, with **full MARC-8 decoding** and **no dependencies in the default
build**.

```toml
[dependencies]
marcrs = "0.1"
```

```rust
use marcrs::{iso2709, marcxml, Encoding, Record};

let bytes = std::fs::read("bibs.mrc")?;
for record in iso2709::read_records(&bytes, Encoding::Auto) {
    match record {
        Ok(record) => {
            let title = record.subfield("245", 'a').unwrap_or("(untitled)");
            println!("{} {title}", record.control_number().unwrap_or("?"));
        }
        Err(error) => eprintln!("unreadable record: {error}"),
    }
}
```

Values come out **NFC-normalised** from every reader, so a record read from
MARC-8 ISO 2709 compares equal to the same record read from MARCXML, and each
writer is the inverse of its reader.

## Why this one

MARC-8 is not an encoding, it is a family of ISO 2022 code sets reached by
escape sequences: Latin, Cyrillic, Greek, Hebrew, Arabic, and EACC (CJK) in the
same file. Most Rust MARC readers either ignore it or decode the non-Latin sets
to `U+FFFD`, which does not fail — it destroys the data quietly. `marcrs`
carries the Library of Congress tables: all 12 code sets, including EACC's 15,739 codes,
in both directions.

The rest follows from what a library should cost you:

| property | how |
|---|---|
| No dependencies in the default build | `[dependencies]` is empty; the two decompressors are opt-in features and nothing else adds one |
| No `unsafe` | nothing in `src/` needs it; the library touches no filesystem, network or process |
| wasm32-clean | `cargo check --target wasm32-unknown-unknown` passes, features included |
| gzip and zstd input | `features = ["gzip", "zstd"]`, both pure Rust and wasm32-clean |
| MSRV 1.87, built on 1.93.0 | the pin is for reproducible development; 1.87 is tested on CI, not declared and hoped for, and every feature builds at the floor |
| Damaged input is first class | one typed error per record, iteration continues; a lying leader costs one record, not the file |

What it does **not** do is in the parity table below: no Avram rulepacks, no
crosswalks, no Z39.50 — those belong to the
[DuckDB extension](https://github.com/mgbilby/duckdb-marc21) this crate is
benchmarked against.

**Worked recipes, run against the files in this repository with their real
output, are in [RECIPES.md](RECIPES.md)** — each beside the equivalent SQL, so
the same question can be read in both shapes.

**Comparison with the other MARC crates on crates.io — formats, MARC-8
coverage, dependencies, licences, wasm32 — is in [COMPARISON.md](COMPARISON.md)**,
built from the published `.crate` artefacts rather than from their READMEs.

## Formats

| format | read | write |
|---|:--:|:--:|
| ISO 2709 (`.mrc`) | ✅ | ✅ |
| MARCXML (LC slim, plus OAI-PMH, SRU, Koha, Alma, WorldShare envelopes) | ✅ | ✅ |
| MARC-in-JSON (single, array, NDJSON, FOLIO SRS and collection) | ✅ | ✅ |
| Breaker / MARCMaker (`.mrk`) | ✅ | ✅ |
| Aleph sequential | ✅ | — |
| Flexible / plain text (`.txt`) | ✅ | ✅ |
| UNIMARC | ✅ | — |
| MARC-8 ⇄ UTF-8 | ✅ | ✅ |
| NFC / NFD normalisation | ✅ | ✅ |
| gzip and zstd containers, detected by magic bytes | ✅ | ✅ |

## What is in this repository

Two crates, and the distinction matters:

| directory | what it is |
|---|---|
| `src/` | the **published crate**: MARC 21 in pure Rust, plus the `bench-driver` binary |
| `rsmarcduck/` | the **wrapper**: a thin, unpublished entry point that loads the extension and hands back a `duckdb::Connection` |
| `examples/` | the `flat` projection, for diffing this reader against another |
| `tests/` | the suite and its fixtures |
| `tools/` | the generators for the two tables too large to write by hand |
| `src/bin/marcrs.rs` | the CLI: `convert`, `count`, `query`, `validate`, `select` |

* `src/` reimplements MARC 21 in pure Rust from the specifications, so a third
  implementation can disagree with the C++ when the C++ is wrong.
* `rsmarcduck/` does no MARC processing at all.
* One is an oracle, the other a convenience. Neither is the other's
  implementation.
* They are separate crates in one workspace, not two halves of one crate,
  because each is benchmarked against the other. A comparison between two
  things that quietly share code measures nothing.

| crate | dependencies | published | what enforces it |
|---|---|---|---|
| `marcrs` | none | yes | no optional dependency exists to turn on; `publish` scope excludes `rsmarcduck/` |
| `rsmarcduck` | `duckdb` | **no**, `publish = false` | it cannot be reached from the reference crate at all |

Nothing here ships inside the extension, which stays dependency-free C++.

| repository | language | role |
|---|---|---|
| the extension | C++ | the MARC 21 record model and cataloging semantics as SQL |
| the Python companion | Python | reference implementation, generators, benchmark harness |
| this one | Rust | the Rust-side counterpart of that companion |

## Running the tests

No third-party crates, no build step, nothing fetched:

```sh
cargo test                                    # the reference implementation
cargo test -p rsmarcduck --features bundled   # and the wrapper
```

- The first command builds only `src/`: `default-members` keeps a bare
  `cargo test` on the reference crate, and `-p rsmarcduck` is the only way to
  ask for the wrapper.
- The development toolchain is pinned at **1.93.0** in `rust-toolchain.toml`,
  and the crate's MSRV is **1.87**: CI runs the suite on the pin, on stable and
  on 1.87, so pinning cannot quietly raise the floor for dependants.
  `rust-toolchain.toml` is not shipped in the published crate.
- 1.87 is not a round number chosen for comfort: `ruzstd` declares it, and the
  MSRV is set to the highest its own dependencies demand so that every feature
  builds at the floor instead of some of them above it.
- The second needs a libduckdb. `--features bundled` compiles one from
  source: slow, but needs nothing installed.
- Fixtures under `tests/data/` are copies of the extension's own test data.
- The two samples the recipes work through are borrowed the same way, from the
  same project at the same commit, with their hashes and licence recorded in
  [examples/data/PROVENANCE.md](examples/data/PROVENANCE.md).

| suite | what it covers |
|---|---|
| `tests/bench_driver.rs` | every task the driver claims; two conversions come back byte-identical |
| `tests/envelopes.rs` | what a harvest returns: OAI-PMH with a deleted-record stub, SRU, three library-system exports, both FOLIO JSON shapes |
| `tests/formats.rs` | the four formats cross-checked against each other, then written back |
| `tests/iso2709.rs` | the reader against damaged input |
| `tests/recipes.rs` | the documented recipes, asserted against their printed output |

`tests/formats.rs` is the one worth knowing about:

- The same three records exist there as ISO 2709, MARCXML, MARC-in-JSON and
  breaker text.
- Each reader is checked against the others rather than against a
  transcript, so a mistake has to be made identically four times to pass.
- It also writes each fixture back and compares bytes.

## The reference implementation

| module | what it does |
|---|---|
| `alephseq` | reads Aleph sequential, strict about its fixed-width header |
| `breaker` | reads and writes breaker mnemonic text (`.mrk`), `\` indicators and `{dollar}` escapes included |
| `compress` | gzip and zstd containers, by magic bytes rather than by name |
| `flat` | the one-row-per-subfield projection, for diffing one implementation against another |
| `iso2709` | reads and writes ISO 2709: leader, directory, control and data fields, indicators, subfields |
| `json` | a small JSON reader that keeps object members in order, because MARC-in-JSON needs that |
| `marc8` | MARC-8 to Unicode and back over the full Library of Congress code tables |
| `marcjson` | reads and writes MARC-in-JSON, FOLIO source-record and collection envelopes included |
| `marcxml` | reads and writes MARCXML, the Library of Congress slim schema, envelopes and all |
| `query` | the query language: `245$a ~ "catalog"`, `LDR/06 = a`, booleans |
| `record` | the record model every format reads into, and its editing API |
| `text` | reads and writes the plain-text projection, `$` escapes and all |
| `unimarc` | the UNIMARC view: title, responsibility, imprint, names, subjects |
| `validate` | structural validation with severities, per record |
| `unicode` | UTF-8 decoding and the canonical normalizations (NFC, NFD) |

- Damaged input is a first-class case: the ISO 2709 reader splits on the
  record terminator rather than trusting the leader's length, believes the
  directory over the base address, and returns one typed error per record
  it cannot read while iteration carries on. A lying leader costs one
  record, not the rest of the file.
- `iso2709::count_records` reads no directory at all, so it answers for
  input nothing else can read, and every other reader is checked against it.
- The `flat` projection is the shape the extension's `read_marc_subfields()`
  produces, so a whole file can be read by both and the outputs diffed.
  Agreeing on a record model says the readers agree; a row-for-row diff says
  *where* they stop agreeing, which is the question worth asking.

```sh
cargo run --release --example flat -- bibs.mrc > rust.tsv
cargo run --release --example flat -- bibs.mrc 245,650 > titles.tsv
```

### Parity with the extension

| extension capability | reference implementation | status |
|---|---|---|
| call numbers, headings, dedupe keys | — | out of scope: the extension's subject; a second opinion on the *bytes* is what this crate is for |
| cataloging helpers, RDA, 33X generation | — | out of scope: as above |
| `COPY ... (FORMAT marc)` | `iso2709::write_record` | implemented |
| `COPY ... (FORMAT marcjson)` | `marcjson::write_record`, `write_ndjson` | implemented |
| `COPY ... (FORMAT marcxml)` | `marcxml::write_record`, `write_collection` | implemented |
| `COPY ... (FORMAT mrk)` | `breaker::write_record`, `write_collection` | implemented |
| crosswalks (MODS, Dublin Core, BIBFRAME) | — | out of scope: the extension's subject |
| editing and field surgery | `record::Field` and `Record` methods | implemented |
| gzip and zstd input | `compress::gunzip`, `unzstd` | implemented, opt-in features |
| parallel scans | `iso2709::read_records_parallel` | implemented; `glob` is DuckDB's IO layer, not a MARC question |
| identifier normalization, match keys | — | not yet |
| MARC-8 decoding | `marc8::decode` | implemented |
| MARC-8 encoding | `marc8::encode` | implemented |
| MARCspec addressing | `query::Selector` | partial: `245`, `245$a`, `001`, `LDR/06`; no slices or ranges |
| NFC / NFD normalization | `unicode::nfc`, `unicode::nfd` | implemented |
| NFKC / NFKD normalization | — | out of scope: compatibility folding changes what a catalog record says |
| `read_alephseq()` | `alephseq::parse` | implemented, read only |
| `read_marc()` | `iso2709::read_records` | implemented |
| `read_marc_breaker()` | `breaker::parse` | implemented |
| `read_marc_subfields()` | `flat::rows` | implemented |
| `read_marcjson()` | `marcjson::parse` | implemented |
| `read_marcxml()` | `marcxml::parse` | implemented |
| `read_microlif()` | — | out of scope: a vendor format with one reader in the world already |
| UNIMARC field semantics | `unimarc::Unimarc`, `unimarc::read_records` | implemented from the IFLA specification; structural checks and the field view, not the format's 4/5/7 blocks |
| structural validation | `validate::validate` | implemented: leader, tags, indicators, subfield codes, control fields, 001 |
| validation rulepacks (Avram) | — | out of scope: needs the cataloging code, which is the extension's subject |
| query and matcher | `query::Query` | implemented as a library DSL, and in the CLI |
| XML schema validation | — | out of scope: the MARCXML reader is a scanner, accepting the shapes the slim schema produces |
| Z39.50, OAI-PMH, SRU clients | — | out of scope: a benchmark that measured a remote server would measure the server. The *responses* do read — see `tests/envelopes.rs` |

The parity claim refers to the extension at **`marc21` 2.0.1.1** (`f750726`).
Between `v1.5.6` and that commit the only core changes are a width guard in the
C++ writer and Z39.50; no reader the table maps onto changed, so re-syncing is a
`git log` check on the extension's `src/core`, not a port.

### Generated tables

Two data sets are too large to write by hand and too important to guess
at, so both are generated by a committed script. Nothing is fetched or
parsed at run time.

| table | generator | source |
|---|---|---|
| `src/marc8/tables.rs` | `tools/gen_marc8_tables.py` | the Library of Congress code tables, [`codetables.xml`](https://www.loc.gov/marc/specifications/codetables.xml), sha256 `3e54ea62d494671cb07b3c931eda76c7f5052b204722bf576038ecbb8fb958c5` |
| `src/unicode/tables.rs` | `tools/gen_unicode_tables.py` | the Unicode Character Database, version 14.0.0 — the version the extension pins |

```sh
python3 tools/gen_marc8_tables.py tools/lc/codetables.xml --check src/marc8/tables.rs
python3 tools/gen_unicode_tables.py --from-python --expect-version 14.0.0
```

- Both take `--check PATH` instead of writing, and exit nonzero if the
  committed file is not exactly what they produce, so a drifted table cannot
  pass unnoticed. CI runs the MARC-8 check against `tools/lc/codetables.xml`.
- The header of a generated table names its input file, so `--check` expects the
  source to be called `codetables.xml`. That is why the copy in `tools/lc/`
  keeps LC's filename.
- The Unicode generator also reads `UnicodeData.txt` and
  `CompositionExclusions.txt` straight from the UCD (`--ucd-dir`). The two
  paths agree line for line, which is what says the composition exclusions
  derived behaviourally are the ones the standard lists.
- The MARC-8 mappings come from LC's published table and from nowhere
  else — not from another implementation. `tools/lc/codetables.xml` is that
  file, committed so the check runs offline.

## The wrapper

`rsmarcduck/` is the thin entry point to the extension:

```rust
use rsmarcduck::read_marc_subfields;

let connection = rsmarcduck::connect()?;
let rows = read_marc_subfields("bibs.mrc")
    .tags(["245", "650"])
    .count(&connection)?;
```

- Built from a checkout, and **not published**: it is the only crate here that
  may depend on `duckdb`, and publishing it would put that dependency one
  `Cargo.toml` away from the reader.
- It exists so the extension can be measured from Rust against the
  pure-Rust reference implementation in the same workspace.
- Loading a locally built extension is the first-class path: pass
  `rsmarcduck::Options::from_path(...)` or set `MARC21_EXTENSION_PATH`.
- Full documentation, including why the wrapper lives here and not beside
  the extension: [docs/WRAPPER.md](docs/WRAPPER.md).

| item | what it is |
|---|---|
| `connect()` | an in-memory `duckdb::Connection` with marc21 loaded — a real one, not a wrapper type |
| `connect_path()` | the same, against a database file |
| `connect_with()` | the same, saying where the extension is to be found |
| `is_loaded()` | whether marc21 is loaded into a connection |
| `load()` | load marc21 into a connection you opened yourself |
| `read_alephseq()` | a call to the Aleph sequential reader |
| `read_marc()` | a call to the ISO 2709 reader, one row per record |
| `read_marc_breaker()` | a call to the breaker-text reader |
| `read_marc_subfields()` | a call to the ISO 2709 reader, one row per subfield |
| `read_marcjson()` | a call to the MARC-in-JSON reader |
| `read_marcxml()` | a call to the MARCXML reader |

- Reader builders produce **parameterized** SQL: a path never reaches the
  SQL text.
- There are no per-function bindings for the extension's hundred-odd scalar
  functions. They are reachable in SQL through the connection, and generated
  shims would only lag the extension.
- The extension is found by trying a local build first, then the community
  repository. Loading an unsigned binary needs a setting DuckDB only takes
  before the connection opens, which is why options go to `connect_with`
  rather than to a connection that already exists.

## Benchmarks

The Python companion's `benchmarks/run.py` runs a driver binary called
`<task> <input> <output>`, writing the task's output file and exiting
nonzero on failure. This workspace builds two, which is the whole point:
one is the comparison's pure-Rust side, one its extension side.

| binary | crate | harness variable | what it is |
|---|---|---|---|
| `bench-driver` | `marcrs` | `MARCRS_BIN` | the reference implementation, streaming, doing the work itself |
| `bench-rsmarcduck` | `rsmarcduck` | `RSMARCDUCK_BIN` | the same tasks handed to the extension |

```sh
cargo build --release --bin bench-driver
cargo build --release -p rsmarcduck --features bundled --bin bench-rsmarcduck

MARCRS_BIN=$PWD/target/release/bench-driver \
RSMARCDUCK_BIN=$PWD/target/release/bench-rsmarcduck \
    python3 benchmarks/run.py bench
```

Both perform all nine of the harness's tasks:

| task | what it does |
|---|---|
| `t1_count` | full-file record count |
| `t2_extract` | 245$a and every 650$a per record, tab-separated |
| `t3_frequency` | tag and subfield frequency profile |
| `t4_to_xml` | ISO 2709 to MARCXML |
| `t5_filter` | English monographs back to ISO 2709 |
| `w1_break` | ISO 2709 to mnemonic text |
| `w2_make` | mnemonic text to ISO 2709 |
| `w4_xml_to_iso` | MARCXML to ISO 2709 |
| `w5_marc8` | MARC-8 to UTF-8, ISO 2709 at both ends |

- `bench-rsmarcduck` needs the extension itself, so point
  `MARC21_EXTENSION_PATH` at the local build before running it.
- An unknown task exits 2 rather than writing anything.
- Output formats follow the harness's SQL templates rather than any other
  runner, since the extension is what every other system is compared against.
- `bench-driver` streams every task. The corpus is a million records, and a
  driver that read the whole file first would report the file size as its
  peak resident set and hide the thing being measured.
- The harness's own list decides what actually runs. A task a system cannot
  do must be reported as not applicable, never faked, and the same goes for
  a task the harness has not been told about.

## Working rule

Every change to parsing or decoding in the extension:

- updates `src/` here in the same change set;
- re-copies the fixtures under `tests/data/` from the extension's
  `test/data`.

The point of a second reader is that it was written from the specification
and not from the first reader: a fix ported without re-reading the
specification quietly turns it into a copy.

## What is not here

- **Clean-room confirmation.** The similarity and distinctness reports and
  their tooling live in the extension repository under `audit/`, beside the
  code whose independence they evidence.
- **The benchmark harness.** It lives with the Python companion, which owns
  the corpus, the task definitions and the scoring rubric. This repository
  supplies only the two Rust drivers it calls.

## Licence

MIT. See [LICENSE](LICENSE).
