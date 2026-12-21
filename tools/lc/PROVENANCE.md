# Library of Congress code tables

`codetables.xml` is the Library of Congress's published MARC-8 code table set:

<https://www.loc.gov/marc/specifications/codetables.xml>

- sha256 `3e54ea62d494671cb07b3c931eda76c7f5052b204722bf576038ecbb8fb958c5`
- 2,322,055 bytes, 12 character sets, EACC among them

It is committed here for one reason: `tools/gen_marc8_tables.py --check` can then
verify the generated `src/marc8/tables.rs` against its source **offline**, in CI,
without a network fetch and without trusting a URL that may move. The same bytes
are committed in the extension repository under `audit/data/`, which is how the
C++ decoder and this one are known to be generated from one source rather than
two copies of it.

The file name matters: the header of a generated table records the name of its
input, so it must stay `codetables.xml` for the check to compare equal.

This directory is excluded from the published crate (see `include` in
`Cargo.toml`); the generators themselves ship.
