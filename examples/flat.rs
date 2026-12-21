//! Print the flat subfield projection of a MARC file, as tab-separated
//! lines, so it can be diffed against another implementation's.
//!
//! ```sh
//! cargo run --release --example flat -- bibs.mrc > rust.tsv
//! ```
//!
//! The format is chosen by the file's extension: `.mrc` and `.marc` are
//! ISO 2709, `.xml` is MARCXML, `.json` and `.ndjson` are MARC-in-JSON,
//! `.mrk` is breaker text, and `.seq` is Aleph sequential. A second
//! argument restricts the output to a comma-separated list of tags.
//!
//! Columns, in order: record number, control number, leader, field number,
//! tag, first indicator, second indicator, subfield number, subfield code,
//! value. This is the shape the extension's `read_marc_subfields()`
//! produces, which is the point — the two outputs should be the same file.

use std::io::{BufWriter, Write};
use std::process::ExitCode;

use marcrs::{alephseq, breaker, flat, iso2709, marcjson, marcxml, Record};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.len() > 2 {
        eprintln!("usage: flat <file> [tag,tag,...]");
        return ExitCode::from(2);
    }
    let tags: Option<Vec<&str>> = args.get(1).map(|list| list.split(',').collect());

    let bytes = match std::fs::read(&args[0]) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("flat: {}: {err}", args[0]);
            return ExitCode::FAILURE;
        }
    };
    let records = match read(&args[0], &bytes) {
        Ok(records) => records,
        Err(err) => {
            eprintln!("flat: {}: {err}", args[0]);
            return ExitCode::FAILURE;
        }
    };

    let stdout = std::io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    for (index, record) in records.iter().enumerate() {
        for row in flat::rows(record, index + 1, tags.as_deref()) {
            if writeln!(out, "{}", row.to_tsv()).is_err() {
                return ExitCode::FAILURE;
            }
        }
    }
    let _ = out.flush();
    ExitCode::SUCCESS
}

fn read(name: &str, bytes: &[u8]) -> Result<Vec<Record>, String> {
    let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let text = || String::from_utf8(bytes.to_vec()).map_err(|_| "not valid UTF-8".to_string());
    let records = match extension.as_str() {
        "mrc" | "marc" => {
            let mut records = Vec::new();
            for (index, result) in iso2709::read_records(bytes, iso2709::Encoding::Auto).enumerate() {
                match result {
                    Ok(record) => records.push(record),
                    // A damaged record is reported and skipped: the point
                    // of the projection is comparing what did read.
                    Err(err) => eprintln!("flat: record {}: {err}", index + 1),
                }
            }
            records
        }
        "xml" => marcxml::parse(&text()?).map_err(|e| e.to_string())?,
        "json" | "ndjson" => marcjson::parse(&text()?).map_err(|e| e.to_string())?,
        "mrk" => breaker::parse(&text()?).map_err(|e| e.to_string())?,
        "seq" => alephseq::parse(&text()?).map_err(|e| e.to_string())?,
        other => return Err(format!("no reader for a .{other} file")),
    };
    Ok(records)
}
