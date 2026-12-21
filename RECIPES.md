# Recipes

Worked examples against the files in `examples/data/` and `tests/data/`. Every
output below is what the command actually printed; `tests/recipes.rs` re-runs
them, so a stale block fails the build. Lines beginning `marcrs:` are the
summary the CLI writes to stderr, and the exit status is the one a pipeline
sees.

The SQL beside each recipe is the equivalent from the [`marc21` DuckDB
extension](https://github.com/mgbilby/duckdb-marc21), quoted from its own
recipes, so the same question can be read in both shapes: SQL over table
functions there, a library and a CLI here.

Recipe 10 is the exception to that last sentence: it runs a process outside
`marcrs`, so `tests/recipes.rs` does not re-run it.

## 1. Titles and subjects as a table

```sh
marcrs select tests/data/sample_utf8.mrc '001,245$a,650$a'
```

```text
001	245$a	650$a
ocm00000001	Łódź and the river :	Rivers | Cities and towns | Rivers.
ocm00000002	日本の歴史 /	
ocm00000003	The empty record.	
marcrs: 3 rows, 0 unreadable
```

One row per record; a repeated subfield yields all its values joined by `" | "`.
That is the difference from the extension's `read_marc_subfields`, which returns
one row per subfield — for that shape, `convert` to MARC-in-JSON.

```sql
SELECT control_number, marc_subfield(fields, '245', 'a') AS title
FROM read_marc('test/data/sample_utf8.mrc');
```

## 2. Triage a file that will not load

```sh
marcrs count tests/data/truncated.mrc; echo "exit=$?"
```

```text
1
marcrs: tests/data/truncated.mrc: record 2: no directory terminator
marcrs: 1 of 2 records could not be read
exit=1
```

The readable record is counted, the unreadable one is named with its position,
and the exit status says the file is not clean, so this can gate a pipeline.

```sql
SELECT record_no, error FROM read_marc_raw('test/data/edge/truncated.mrc')
WHERE error IS NOT NULL;
```

## 3. Validate before loading

```sh
marcrs validate tests/data/malformed.mrc; echo "exit=$?"
```

```text
record 2: error: non-numeric directory entry for tag 001
marcrs: 2 records, 1 error, 0 warnings (MARC 21 rules)
exit=1
```

Per record, never aborting on the first bad one. The checks are structural:
leader and tag shape, indicator and subfield-code legality, control-field
consistency, missing or duplicated 001. Avram rulepack validation is the
extension's `marc_validate`, and needs the cataloguing code.

```sql
SELECT marc_validate(leader, fields) FROM read_marc('test/data/malformed.mrc');
```

## 4. Convert between formats

```sh
marcrs convert tests/data/sample_utf8.mrc out.xml     # ISO 2709  -> MARCXML
marcrs convert out.xml out.mrk                        # MARCXML   -> breaker
marcrs convert out.mrk out.json                       # breaker   -> MARC-in-JSON
marcrs convert out.json out.txt                       # JSON      -> text
```

The format of each side comes from its extension: `.mrc`, `.xml`,
`.json`, `.mrk`, `.seq`, `.txt`. Every writer is the inverse of its reader, so
a round trip through any of them is byte-identical:

```sh
marcrs convert tests/data/sample_utf8.mrc out.xml && marcrs convert out.xml back.mrc
cmp tests/data/sample_utf8.mrc back.mrc && echo "byte-identical"
```

```text
byte-identical
```

```sql
COPY (SELECT leader, fields FROM read_marc('in.mrc')) TO 'out.mrc' (FORMAT marc);
COPY (SELECT leader, fields FROM read_marc('in.mrc')) TO 'out.xml' (FORMAT marcxml);
```

## 5. Ask a question instead of writing a WHERE clause

```sh
marcrs query tests/data/sample_utf8.mrc '650$a ~ "Rivers"'
```

```text
1	ocm00000001
marcrs: 1 of 3 records matched (0 unreadable)
```

The query language is deliberately small: `=`, `!=`, `~` (contains), `!~`,
`^=`, `$=`, `exists`, `absent`, `and`, `or`, `not`, parentheses, and the
selectors `245$a`, `245`, `001`, `LDR/06`.

```sql
SELECT control_number FROM read_marc('test/data/sample_utf8.mrc')
WHERE list_contains(marc_subfields(fields, '650', 'a'), 'Rivers');
```

## 6. MARC-8 in, NFC out

```sh
marcrs select tests/data/sample_marc8.mrc '001,245$a'
```

```text
001	245$a
marc8-0001	Łódź and the café :
marcrs: 1 row, 0 unreadable
```

The bytes are MARC-8; the output is NFC Unicode, so a value read from ISO 2709
compares equal to the same value read from MARCXML.

```sql
SELECT marc_subfield(fields, '245', 'a') FROM read_marc('test/data/sample_marc8.mrc');
```

## 7. UNIMARC, decoded the way UNIMARC says

```sh
marcrs select examples/data/unimarc.mrc '001,200$a,200$f,210$a,210$c,210$d'
```

```text
marcrs: examples/data/unimarc.mrc: read as UNIMARC (100$a declares the character sets)
001	200$a	200$f	210$a	210$c	210$d
UNI0001	Les canards du Québec	Amélie Côté	Montréal	Éditions du Lac	2024
marcrs: 1 row, 0 unreadable
```

UNIMARC leaves Leader/09 undefined and declares its character sets in
`100$a/26-29`, so MARC 21's auto-detection reads this file as MARC-8 and yields
`Les canards du Qu©♭bec`. The CLI recognises the dialect and re-reads with
`unimarc::read_records`, which asks the bytes. In the library:

```rust
let mut records = marcrs::unimarc::read_records(&bytes);
let record = records.next().unwrap()?;
let view = marcrs::unimarc::Unimarc::new(&record);
assert_eq!(view.title(), Some("Les canards du Québec"));
assert_eq!(view.publisher(), Some("Éditions du Lac"));
```

The extension needs the same care, stated explicitly:

```sql
SELECT marc_subfield(fields, '200', 'a')
FROM read_marc('test/data/unimarc.mrc', encoding := 'utf8');
```

## 8. Linked 880 fields survive

```sh
marcrs select examples/data/linkage_880.mrc '001,245$a,880'
```

```text
001	245$a	880
edge-880-linked	Nihon no rekishi /	245-01/$1 日本の歴史 / 山田太郎.
edge-880-dangling	No linkage here.	246-99 孤立した代替表記
marcrs: 2 rows, 0 unreadable
```

The vernacular field is kept verbatim, including the second record's dangling
`246-99` link, which a reader that resolved links would silently drop.

## 9. Compressed input

```sh
marcrs count in.mrc.gz; marcrs count in.mrc.zst
```

```text
3
3
```

`gzip -c tests/data/sample_utf8.mrc > in.mrc.gz` and the zstd sample ships as
`tests/data/sample_utf8.mrc.zst`. Compression is a feature:
`cargo build --features gzip,zstd`, both pure Rust. The container is detected
by magic bytes, not by name, so a misnamed `.mrc` is still read correctly.

```sql
SELECT count(*) FROM read_marc('in.mrc.gz');
```

## 10. Crosswalks, run from outside the crate

The crosswalks are XSLT and stay XSLT. They are published with the extension,
fetched when wanted, and never copied into this crate or linked against it.

```sh
git clone --depth 1 --branch v2.0.1 https://github.com/mgbilby/duckdb-marc21 xw
marcrs convert tests/data/sample_utf8.mrc bibs.xml
xsltproc xw/xslt/marcxml-to-mods.xsl bibs.xml > bibs.mods.xml
xsltproc xw/xslt/mods-to-marcxml.xsl bibs.mods.xml > bibs.back.xml
marcrs select bibs.back.xml '001,245$a'
```

```text
001	245$a
ocm00000001	Łódź and the river :
ocm00000002	日本の歴史
ocm00000003	The empty record
marcrs: 3 rows, 0 unreadable
```

`marcxml-to-mods.xsl` takes the slim `collection` written by recipe 4 and emits
a `modsCollection` of three records; `mods-to-marcxml.xsl` brings them back, and
the diacritics and the CJK title survive the round trip because `marcrs` decoded
MARC-8 on the way in. `xw/xslt/registry.tsv` is the catalogue: `MARC=>MODS`,
`MARC=>OAI_DC`, `MARC=>DCTERMS`, `MARC=>BIBFRAME2`, `MARC=>EAD3` and their
reverse directions, plus the national-dialect readers.

The MARC-8 and UTF-8 work stays here — the sheets read the MARCXML this crate
writes, so the character-set crosswalk is not duplicated in XSLT. The step is
deliberately outside the crate: `marcrs` ships no XSLT engine and takes no
dependency on one, so the sheets run in whatever processor you already have.
They are XSLT 1.0, which is why `xsltproc` and a browser engine both run them.

```sql
SELECT (marc_mods_xml(leader, fields)) FROM read_marc('bibs.mrc');
```

## What these recipes cannot show

The extension's recipes go further, and these have no equivalent here: KBART
vendor-file import (`marc_read_kbart`), the Avram rulepack validator, and
harvest-and-write-back against an ILS API. Those want a SQL engine with an HTTP
client. `marcrs` reads, writes, edits, queries and validates records, and does
it with nothing but the standard library.
