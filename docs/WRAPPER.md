# The extension wrapper — design

The marc21 DuckDB extension carried a design note for thin language
wrappers, written when the plan was a `pip` package and a CRAN package.
This repository owns the Rust one, and this page is that note with the
Python and R specifics thrown away and the philosophy kept.

## What a wrapper is for

A thin entry point, so that someone with a `.mrc` file gets to query
results without learning DuckDB's extension mechanics. Deliberately
shallow: every capability stays in the extension's SQL surface, and the
wrapper removes exactly two chores — the `INSTALL`/`LOAD` incantation, and
the string-building around the table functions.

## The rules it is built to

| rule | why |
|---|---|
| bound parameters, never interpolation | a file called `it's here.mrc` is not exotic, and a tag can arrive from a web form; the one exception is `LOAD` and `COPY ... TO`, which take a literal and not a parameter, and the path there is quote-doubled |
| no per-function bindings | the extension has around a hundred scalar functions, all reachable in SQL; generated Rust shims for them would only lag the extension |
| only the arguments the caller gave are passed | the extension's defaults are better than any this crate could repeat, and sending `encoding := 'utf8'` because something had to be sent would override a decision the extension makes from Leader/09 |
| the connection is a real `duckdb::Connection` | callers compose with the whole `duckdb` crate — prepared statements, Arrow, appenders, transactions — and with other extensions, for free, and nothing here has to be kept in step with it |
| the wrapper is feature-blind about versions | which extension version a user has is chosen by their DuckDB version, not by this crate; a wrapper that knew about unreleased SQL surface would break for everyone else |

## What Rust changes

Two of the original design's decisions do not survive the language, and
one is new.

**No lazy relation.** The Python sketch returned a
`duckdb.DuckDBPyRelation` so that `LIMIT` and projection pushdown still
worked and materialization was the caller's choice. The `duckdb` crate has
no equivalent value: a `Statement` borrows its connection and `Rows`
borrows the statement, so nothing that owns a running query can be handed
back. [`Read`](../rsmarcduck/src/read.rs) therefore offers three ways to get
the same laziness:

| method | what it gives back |
|---|---|
| `arrow` | the result as Arrow record batches |
| `count` | the row count, computed as `SELECT count(*)`, without materializing anything |
| `create_table` | the rows in a table, so a file is read once and queried many times |
| `params` | the values to bind, in placeholder order |
| `query` | the rows, inside a closure, with the statement alive around it |
| `query_select` | the same, over a projection of the caller's choosing |
| `select` | the statement text for a projection of the caller's choosing |
| `sql` | the statement text, `SELECT * FROM` the call |

`select` is the pushdown story: the projection is the caller's SQL, the
reader's own arguments stay bound, and the extension sees one statement.

**A local build has to work.** The original assumed
`INSTALL marc21 FROM community`. Benchmarking a development build of the
extension against this crate's own reader means loading a binary from a
path — which needs unsigned extensions allowed, which is a database-level
setting that can only be chosen before the connection is opened. That is
why [`connect_with`](../rsmarcduck/src/lib.rs) takes the options rather than a
ready connection, and why `MARC21_EXTENSION_PATH` is read before anything
is opened.

**The crate split is new.** Python and R packages have runtime
dependencies as a matter of course. The reference implementation does not
want one: it is the reason the repository exists, and it must stay
buildable and testable with nothing fetched. So the wrapper is a separate
crate, `rsmarcduck`, whose sole dependency is `duckdb`. A feature flag on
one crate would have left the dependency one line away from being turned
on; a workspace member cannot be reached from the reference crate at all.

## Why the wrapper lives beside the reference implementation

The extension's note argued the wrappers belonged outside the extension's
own repository — different release cadences, different toolchains, and a
clean-room story that is simplest when the extension repository holds
exactly the extension. All of that still holds, and this is one of those
outside repositories.

It does *not* follow that the wrapper needs a repository of its own. It
lives here, next to the reference implementation, because the two are the
two halves of one comparison: extension-wrapped Rust against pure Rust,
same machine, same corpus, same tasks. Keeping them in one place means the
benchmark harness points `MARCRS_BIN` at one build tree, and the two
binaries it can run — `bench-driver` and `bench-rsmarcduck` — come out of the
same `cargo build`.

They stay visibly apart inside it, in separate modules with separate
dependencies and a feature flag between them, because a benchmark of two
things that quietly share code measures nothing.
