## Overview

| crate | version | downloads (2026-12-21) | last release | licence | deps | wasm32 | MSRV | ISO 2709 | MARCXML | MARC-in-JSON | breaker `.mrk` | Aleph | MARC-8 | NFC/NFD | tests |
|---|---|---:|---|---|---:|---|---|---|---|---|---|---|---|---|---:|
| **marcrs** | 0.1.1 | 2 | 2026-12-21 | MIT | **0 (2 optional)** | yes | 1.87 | read+write | read+write | read+write | read+write | read+write | **all 12 sets** | yes | 183 (188 all-features) |
| `marc21` | 0.8.0 | 1,328 | 2026-12-18 | EUPL-1.2 | 7 | only `--no-default-features` | 1.93 | read+write, gzip/zstd | — | — | — | — | none | no | 166 |
| `marc-rs` | 2.0.0 | 7,880 | 2026-12-14 | MIT OR Apache-2.0 | 10 | yes | — | read+write | read+write | — | — | — | ANSEL + 3 Greek symbols, rest U+FFFD | yes | 107 |
| `marctk` | 0.8.0 | 10,654 | 2026-12-02 | Apache-2.0 | 2 | yes | — | read+write | read+write | — | read+write | — | none | no | 43 |
| `marcr` | 0.5.2 | 162 | 2026-10-22 | MIT OR Apache-2.0 | 3 | yes | 1.88 | read+write | read+write | read+write | read+write | — | none | no | 62 |
| `marc` | 3.1.1 | 49,654 | 2023-09-05 | MIT/Apache-2.0 | 0 | yes | — | read+write | **write only** | — | — | — | none, Leader/09 detected | no | 21 |

## Feature Comparison

| feature | marc | marctk | marc-rs | marc21 | marcr | marcrs |
|---|:--:|:--:|:--:|:--:|:--:|:--:|
| Aleph sequential, read | — | — | — | — | — | ✅ |
| Aleph sequential, write | — | — | — | — | — | ✅ |
| Breaker `.mrk`, read | — | ✅ | — | — | ✅ | ✅ |
| Breaker `.mrk`, write | — | ✅ | — | — | ✅ | ✅ |
| CLI converter binary | — | ✅ | ✅ | — | ✅ | ✅ |
| Crosswalks (MODS/DC/BIBFRAME) | — | — | — | — | — | external\* |
| Damaged input, per-record errors | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Envelopes: FOLIO SRS and collection JSON | — | — | — | — | — | ✅ |
| Envelopes: OAI-PMH, SRU, ILS exports | — | — | — | — | — | ✅ |
| gzip input | — | — | — | ✅ | — | ✅ |
| ISO 2709, read | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| ISO 2709, write | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| MARC-8 decode: ANSEL (Latin) | — | — | ✅ | — | — | ✅ |
| MARC-8 decode: Arabic | — | — | — | — | — | ✅ |
| MARC-8 decode: Cyrillic | — | — | — | — | — | ✅ |
| MARC-8 decode: EACC (CJK) | — | — | — | — | — | ✅ |
| MARC-8 decode: Greek | — | — | partial | — | — | ✅ |
| MARC-8 decode: Hebrew | — | — | — | — | — | ✅ |
| MARC-8 decode: subscripts, superscripts | — | — | ✅ | — | — | ✅ |
| MARC-8 encode | — | — | partial | — | — | ✅ |
| MARC-in-JSON, read | — | — | — | — | ✅ | ✅ |
| MARC-in-JSON, write | — | — | — | — | ✅ | ✅ |
| MARCspec addressing | — | — | — | — | — | ✅ |
| MARCXML, read | — | ✅ | ✅ | — | ✅ | ✅ |
| MARCXML, write | ✅ | ✅ | ✅ | — | ✅ | ✅ |
| Matcher / query DSL | — | — | — | ✅ | — | ✅ |
| NFC normalisation | — | — | ✅ | — | — | ✅ |
| NFD output | — | — | — | — | — | ✅ |
| Parallel scanning | — | — | — | — | yes (feature) | ✅ |
| Plain text, read and write | — | — | — | — | ✅ | ✅ |
| Record editing (add, change, delete fields) | ✅ | ✅ | — | — | — | ✅ |
| Record model: UNIMARC | — | — | ✅ | — | — | ✅ |
| Streaming iterator | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Structural validation | — | — | partial | — | — | ✅ |
| UNIMARC, write | — | — | — | — | — | ✅ |
| zstd input | — | — | — | ✅ | — | ✅ |
| Zero required dependencies | ✅ | — | — | — | — | ✅ |

\* The crosswalks are XSLT, not code in this crate. They are published with
[marc21-duckdb](https://github.com/mgbilby/duckdb-marc21/tree/v2.0.1/xslt) and
catalogued in its `xslt/registry.tsv`; any XSLT processor runs them over this
crate's MARCXML output, and nothing is copied or linked in
([RECIPES.md](RECIPES.md#10-crosswalks-run-from-outside-the-crate)).
