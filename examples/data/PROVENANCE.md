# Borrowed sample data

These files are copies from the `marc21` DuckDB extension, so that a recipe
here and the same recipe in that project's `docs/RECIPES.md` run on the same
bytes and their outputs can be compared directly.

| file | from | bytes | sha256 |
|---|---|---:|---|
| `unimarc.mrc` | [`mgbilby/duckdb-marc21`](https://github.com/mgbilby/duckdb-marc21) `test/data/unimarc.mrc` at `4ec8924` (marc21 2.0.1.1) | 256 | `a46da46f313761c49383bfd3ff1560f1242f71c976f70e0e235196da6b490563` |
| `linkage_880.mrc` | same repository, `test/data/edge/linkage_880.mrc` at `4ec8924` | 309 | `c9a4ac1971dfc35cade542afe3ce3e0b0aaa8890a8dba4639b04580c47383c86` |

Both are MIT, copyright the extension's author, and are data rather than code
— the distilled point of borrowing them is comparability, not reuse.

The rest of `tests/data/` is likewise a copy of that project's fixtures; see
the README. `unimarc.mrc` and `linkage_880.mrc` live here rather than there
because they are the two samples the recipes below work through, and a reader
following a recipe should not have to hunt for its input.
