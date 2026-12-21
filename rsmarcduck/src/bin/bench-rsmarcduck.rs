//! The other side of the benchmark: the same nine tasks, done by the
//! extension through the wrapper.
//!
//! Same command line as `bench-driver`, so the harness can point
//! `MARCRS_BIN` at either and compare like with like:
//!
//! ```text
//! bench-rsmarcduck <task> <input> <output>
//! ```
//!
//! Where the extension is found is [`wrapper::Options::from_env`]'s
//! business: `MARC21_EXTENSION_PATH` for a local build, the community
//! repository otherwise.
//!
//! Two things are worth knowing about how this is written.
//!
//! The record count goes through the wrapper's own reader builder, so the
//! parameterized path really is exercised end to end. Everything else is a
//! `COPY ... TO` statement, because the point of those tasks is the
//! *extension's* writers — its MARCXML, its mnemonic text, its ISO 2709 —
//! and no amount of Rust in between would be measuring them.
//!
//! `COPY ... TO` takes a file path as a SQL literal and not as a bound
//! parameter, so the paths in those statements are quoted rather than
//! bound. That is a property of the statement, not a shortcut: the library
//! side of the wrapper binds everything it can.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use rsmarcduck::{self, read_marc};

const TASKS: &[&str] = &[
    "t1_count",
    "t2_extract",
    "t3_frequency",
    "t4_to_xml",
    "t5_filter",
    "w1_break",
    "w2_make",
    "w4_xml_to_iso",
    "w5_marc8",
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        eprintln!(
            "usage: bench-rsmarcduck <task> <input> <output>\n\ntasks: {}",
            TASKS.join(", ")
        );
        return ExitCode::from(2);
    }
    let (task, input, output) = (args[0].as_str(), Path::new(&args[1]), Path::new(&args[2]));
    if !TASKS.contains(&task) {
        eprintln!("bench-rsmarcduck: unsupported task {task:?}");
        return ExitCode::from(2);
    }
    match run(task, input, output) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("bench-rsmarcduck: {task}: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(task: &str, input: &Path, output: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let connection = wrapper::connect()?;
    if task == "t1_count" {
        // Bound, so the path goes in as it stands -- quoting it here would
        // corrupt it. The quoting below is for SQL literals only.
        let records = read_marc(input.display().to_string()).count(&connection)?;
        let mut file = std::fs::File::create(output)?;
        writeln!(file, "{records}")?;
        return Ok(());
    }
    let statement = copy_statement(task, &literal(input), &literal(output));
    connection.execute_batch(&statement)?;
    Ok(())
}

/// A path as DuckDB wants it inside a SQL string literal: forward slashes,
/// and single quotes doubled.
///
/// Only for the `COPY ... TO` statements, whose file names are literals and
/// cannot be bound. A path that is bound goes in exactly as it stands.
fn literal(path: &Path) -> String {
    path.display().to_string().replace('\\', "/").replace('\'', "''")
}

fn copy_statement(task: &str, input: &str, output: &str) -> String {
    let tsv = "(FORMAT csv, DELIMITER '\\t', HEADER false, QUOTE '', ESCAPE '')";
    let iso = "(FORMAT marc, ENCODING 'utf8')";
    match task {
        "t2_extract" => format!(
            "COPY (SELECT \
               regexp_replace(coalesce(marc_subfield(fields, '245', 'a'), ''), '[\\t\\n]', ' ', 'g') AS title, \
               regexp_replace(coalesce(array_to_string(marc_subfields(fields, '650', 'a'), '|'), ''), '[\\t\\n]', ' ', 'g') AS subjects \
             FROM read_marc('{input}')) TO '{output}' {tsv}"
        ),
        "t3_frequency" => format!(
            "COPY (SELECT tag || coalesce(code, '') AS token, count(*) AS n \
             FROM read_marc_subfields('{input}') GROUP BY token ORDER BY token) \
             TO '{output}' {tsv}"
        ),
        "t4_to_xml" => format!(
            "COPY (SELECT leader, fields FROM read_marc('{input}')) \
             TO '{output}' (FORMAT marcxml)"
        ),
        "t5_filter" => format!(
            "COPY (SELECT leader, fields FROM read_marc('{input}') \
             WHERE substr(leader, 8, 1) = 'm' \
               AND substr(marc_control_field(fields, '008'), 36, 3) = 'eng') \
             TO '{output}' {iso}"
        ),
        "w1_break" => format!(
            "COPY (SELECT leader, fields FROM read_marc('{input}')) TO '{output}' (FORMAT mrk)"
        ),
        "w2_make" => format!(
            "COPY (SELECT leader, fields FROM marc_readnestedbreaker('{input}')) TO '{output}' {iso}"
        ),
        "w4_xml_to_iso" => format!(
            "COPY (SELECT leader, fields FROM marc_readnestedxml('{input}')) TO '{output}' {iso}"
        ),
        "w5_marc8" => format!(
            "COPY (SELECT leader, fields FROM read_marc('{input}', encoding := 'marc8')) \
             TO '{output}' {iso}"
        ),
        other => unreachable!("task {other} is checked before this point"),
    }
}
