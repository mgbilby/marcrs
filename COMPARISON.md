| crate | version | downloads (2026-12-21) | last release | licence | deps | wasm32 | MSRV | ISO 2709 | MARCXML | MARC-in-JSON | breaker `.mrk` | Aleph | MARC-8 | NFC/NFD | tests |
|---|---|---:|---|---|---:|---|---|---|---|---|---|---|---|---|---:|
| **marcrs** | 0.1.0 | — | — | MIT | **0 (2 optional)** | yes | 1.87 | read+write | read+write | read+write | read+write | read only | **all 12 sets** | yes | 164 (169 all-features) |
| `marc` | 3.1.1 | 49,654 | 2023-09-05 | MIT/Apache-2.0 | 0 | yes | — | read+write | **write only** | — | — | — | none, Leader/09 detected | no | 21 |
| `marctk` | 0.8.0 | 10,654 | 2026-12-02 | Apache-2.0 | 2 | yes | — | read+write | read+write | — | read+write | — | none | no | 43 |
| `marc-rs` | 2.0.0 | 7,880 | 2026-12-14 | MIT OR Apache-2.0 | 10 | yes | — | read+write | read+write | — | — | — | ANSEL + 3 Greek symbols, rest U+FFFD | yes | 107 |
| `marc21` | 0.8.0 | 1,328 | 2026-12-18 | EUPL-1.2 | 7 | only `--no-default-features` | 1.93 | read+write, gzip/zstd | — | — | — | — | none | no | 166 |
| `marcr` | 0.5.2 | 162 | 2026-10-22 | MIT OR Apache-2.0 | 3 | yes | 1.88 | read+write | read+write | read+write | read+write | — | none | no | 62 |

| feature | marcrs | marc | marctk | marc-rs | marc21 | marcr |
|---|:--:|:--:|:--:|:--:|:--:|:--:|
| Aleph sequential, read | ✅ | — | — | — | — | — |
| Breaker `.mrk`, read | ✅ | — | ✅ | — | — | ✅ |
| Breaker `.mrk`, write | ✅ | — | ✅ | — | — | ✅ |
| CLI converter binary | ✅ | — | ✅ | ✅ | — | ✅ |
| Crosswalks (MODS/DC/BIBFRAME) | — | — | — | — | — | — |
| Damaged input, per-record errors | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Envelopes: FOLIO SRS and collection JSON | ✅ | — | — | — | — | — |
| Envelopes: OAI-PMH, SRU, ILS exports | ✅ | — | — | — | — | — |
| gzip input | ✅ | — | — | — | ✅ | — |
| ISO 2709, read | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| ISO 2709, write | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| MARC-8 decode: ANSEL (Latin) | ✅ | — | — | ✅ | — | — |
| MARC-8 decode: Arabic | ✅ | — | — | — | — | — |
| MARC-8 decode: Cyrillic | ✅ | — | — | — | — | — |
| MARC-8 decode: EACC (CJK) | ✅ | — | — | — | — | — |
| MARC-8 decode: Greek | ✅ | — | — | partial | — | — |
| MARC-8 decode: Hebrew | ✅ | — | — | — | — | — |
| MARC-8 decode: subscripts, superscripts | ✅ | — | — | ✅ | — | — |
| MARC-8 encode | ✅ | — | — | partial | — | — |
| MARC-in-JSON, read | ✅ | — | — | — | — | ✅ |
| MARC-in-JSON, write | ✅ | — | — | — | — | ✅ |
| MARCspec addressing | — | — | — | — | — | — |
| MARCXML, read | ✅ | — | ✅ | ✅ | — | ✅ |
| MARCXML, write | ✅ | ✅ | ✅ | ✅ | — | ✅ |
| Matcher / query DSL | ✅ | — | — | — | ✅ | — |
| NFC normalisation | ✅ | — | — | ✅ | — | — |
| NFD output | ✅ | — | — | — | — | — |
| Parallel scanning | ✅ | — | — | — | — | yes (feature) |
| Plain text, read and write | ✅ | — | — | — | — | ✅ |
| Record editing (add, change, delete fields) | ✅ | ✅ | ✅ | — | — | — |
| Record model: UNIMARC | ✅ | — | — | ✅ | — | — |
| Streaming iterator | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Structural validation | ✅ | — | — | partial | — | — |
| Zero required dependencies | ✅ | ✅ | — | — | — | — |
| zstd input | ✅ | — | — | — | ✅ | — |
