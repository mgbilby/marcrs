//! `marcrs` — convert, count, query and validate MARC files.
//!
//! ```text
//! marcrs convert <in> <out> [--tags 245,650]
//! marcrs count   <in>
//! marcrs query   <in> <expression>
//! marcrs validate <in>
//! ```
//!
//! The format of each side is taken from its extension — `.mrc`/`.marc`,
//! `.xml`, `.json`/`.ndjson`, `.mrk`, `.seq`, `.txt` — and a trailing `.gz`
//! or `.zst` is read as compressed input when the crate is built with those
//! features. Nothing is inferred from content except compression, which is
//! detected by magic bytes.
//!
//! Exit status: `0` on success, `1` when the file could not be read or a
//! record failed, `2` on a usage error. `validate` exits `1` when any issue
//! of `Error` severity is found, so it can gate a pipeline.

use std::io::Write as _;
use std::process::ExitCode;

use marcrs::record::{MarcError, Record, Result};
use marcrs::{alephseq, breaker, iso2709, marcjson, marcxml, text, unimarc, validate};

/// What a path says its contents are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Iso2709,
    MarcXml,
    MarcJson,
    Breaker,
    AlephSeq,
    Text,
}

impl Format {
    fn of(path: &str) -> Option<Format> {
        let stripped = strip_compression_suffix(path);
        let extension = stripped.rsplit_once('.')?.1.to_ascii_lowercase();
        Some(match extension.as_str() {
            "mrc" | "marc" => Format::Iso2709,
            "xml" => Format::MarcXml,
            "json" | "ndjson" => Format::MarcJson,
            "mrk" => Format::Breaker,
            "seq" => Format::AlephSeq,
            "txt" | "text" => Format::Text,
            _ => return None,
        })
    }

}

/// `1 record`, `2 records` — the summaries are read by people.
fn count_of(n: usize, singular: &str) -> String {
    if n == 1 {
        format!("{n} {singular}")
    } else {
        format!("{n} {singular}s")
    }
}

fn strip_compression_suffix(path: &str) -> &str {
    for suffix in [".gz", ".zst", ".zstd"] {
        if let Some(stripped) = path.strip_suffix(suffix) {
            return stripped;
        }
    }
    path
}

fn read_input(path: &str) -> std::result::Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    marcrs::compress::decompress(&bytes).map_err(|e| format!("{path}: {e}"))
}

/// What a file yielded: the records it could parse, and the ones it could not.
///
/// ISO 2709 is parsed per record, so one damaged record costs one record and
/// the loader says which. The text formats parse whole, so a syntax error
/// there is fatal for the file.
struct Loaded {
    records: Vec<Record>,
    failures: Vec<(usize, MarcError)>,
}

fn read_records(path: &str, bytes: &[u8]) -> Result<Loaded> {
    let format =
        Format::of(path).ok_or_else(|| MarcError::Malformed(format!("{path}: unknown extension")))?;
    let mut loaded = Loaded {
        records: Vec::new(),
        failures: Vec::new(),
    };
    match format {
        Format::Iso2709 => {
            for (index, record) in iso2709::read_records(bytes, iso2709::Encoding::Auto).enumerate() {
                match record {
                    Ok(record) => loaded.records.push(record),
                    Err(error) => loaded.failures.push((index + 1, error)),
                }
            }
            // UNIMARC leaves Leader/09 undefined and declares its character
            // sets in 100$a, so MARC 21's auto-detection decodes a UTF-8
            // UNIMARC file as MARC-8 and mangles it. If the file looks like
            // UNIMARC, read it the way UNIMARC says to.
            let unimarc_file = !loaded.records.is_empty()
                && loaded
                    .records
                    .iter()
                    .filter(|r| unimarc::Unimarc::new(r).looks_like_unimarc())
                    .count()
                    * 2
                    > loaded.records.len();
            if unimarc_file && std::str::from_utf8(bytes).is_ok() {
                loaded.records.clear();
                for record in unimarc::read_records(bytes) {
                    match record {
                        Ok(record) => loaded.records.push(record),
                        Err(error) => loaded.failures.push((loaded.records.len() + 1, error)),
                    }
                }
                eprintln!("marcrs: {path}: read as UNIMARC (100$a declares the character sets)");
            }
        }
        Format::MarcXml => loaded.records = marcxml::parse(&as_text(path, bytes)?)?,
        Format::MarcJson => loaded.records = marcjson::parse(&as_text(path, bytes)?)?,
        Format::Breaker => loaded.records = breaker::parse(&as_text(path, bytes)?)?,
        Format::AlephSeq => loaded.records = marcrs::alephseq::parse(&as_text(path, bytes)?)?,
        Format::Text => loaded.records = text::parse(&as_text(path, bytes)?)?,
    }
    Ok(loaded)
}

fn as_text(path: &str, bytes: &[u8]) -> Result<String> {
    String::from_utf8(bytes.to_vec())
        .map_err(|e| MarcError::Malformed(format!("{path}: not UTF-8 ({e})")))
}

fn write_records(
    path: &str,
    records: &[Record],
    tags: Option<&[String]>,
    unimarc: bool,
) -> Result<()> {
    let format =
        Format::of(path).ok_or_else(|| MarcError::Malformed(format!("{path}: unknown extension")))?;
    let filtered: Vec<Record> = match tags {
        Some(tags) => records.iter().map(|r| keep_tags(r, tags)).collect(),
        None => records.to_vec(),
    };
    let body = match format {
        Format::Iso2709 if unimarc => {
            let mut out = Vec::new();
            for record in &filtered {
                out.extend(unimarc::write_record(record)?);
            }
            out
        }
        Format::Iso2709 => {
            let mut out = Vec::new();
            for record in &filtered {
                out.extend(iso2709::write_record(record, iso2709::Encoding::Auto)?);
            }
            out
        }
        Format::MarcXml => marcxml::write_collection(&filtered).into_bytes(),
        Format::MarcJson => marcjson::write_collection(&filtered).into_bytes(),
        Format::Breaker => breaker::write_collection(&filtered).into_bytes(),
        Format::AlephSeq => alephseq::write_records(&filtered)?.into_bytes(),
        Format::Text => text::write_collection(&filtered).into_bytes(),
    };
    std::fs::write(path, body).map_err(|e| MarcError::Malformed(format!("{path}: {e}")))
}

fn keep_tags(record: &Record, tags: &[String]) -> Record {
    let mut kept = Record::new(record.leader.clone());
    kept.fields = record
        .fields
        .iter()
        .filter(|f| tags.iter().any(|t| t == &f.tag))
        .cloned()
        .collect();
    kept
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("marcrs: {message}");
            ExitCode::from(1)
        }
    }
}

fn run(args: &[String]) -> std::result::Result<ExitCode, String> {
    let command = match args.first() {
        Some(command) => command.as_str(),
        None => return Ok(usage()),
    };
    match command {
        "convert" => convert(&args[1..]),
        "count" => count(&args[1..]),
        "query" => query(&args[1..]),
        "validate" => validate_file(&args[1..]),
        "select" => select(&args[1..]),
        "-h" | "--help" | "help" => {
            usage();
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!("unknown command `{other}` (try --help)")),
    }
}

fn usage() -> ExitCode {
    eprintln!(
        "marcrs — MARC 21 files\n\
         \n\
         marcrs convert <in> <out> [--tags 245,650] [--unimarc]   read one format, write another\n\
         marcrs count <in>                            records, and how many failed\n\
         marcrs query <in> <expression>               matching record numbers and 001\n\
         marcrs validate <in>                         structural issues; exit 1 on errors\n\
         marcrs select <in> <col,col,...>             TSV: one row per record, one column per spec\n\
         \n\
         Formats by extension: .mrc .marc .xml .json .ndjson .mrk .seq .txt\n\
         --unimarc writes ISO 2709 as UNIMARC.\n\
         Compressed input (.gz, .zst) needs the `gzip` / `zstd` features.\n\
         Query syntax: \\`marcrs help\\` in the README; e.g. '245$a ~ \"catalog\" and 650 exists'"
    );
    ExitCode::from(2)
}

fn convert(args: &[String]) -> std::result::Result<ExitCode, String> {
    let mut input = None;
    let mut output = None;
    let mut tags: Option<Vec<String>> = None;
    let mut ignore_errors = false;
    let mut unimarc = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--tags" => {
                let list = rest.next().ok_or("--tags needs a comma-separated list")?;
                tags = Some(list.split(',').map(str::to_string).collect());
            }
            "--ignore-errors" => ignore_errors = true,
            "--unimarc" => unimarc = true,
            other if input.is_none() => input = Some(other.to_string()),
            other if output.is_none() => output = Some(other.to_string()),
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }
    let (input, output) = match (input, output) {
        (Some(input), Some(output)) => (input, output),
        _ => return Ok(usage()),
    };
    let bytes = read_input(&input)?;
    let loaded = read_records(&input, &bytes).map_err(|e| format!("{input}: {e}"))?;
    if !loaded.failures.is_empty() {
        for (index, error) in &loaded.failures {
            eprintln!("marcrs: {input}: record {index}: {error}");
        }
        if !ignore_errors {
            return Err(format!(
                "{input}: {} of {} records could not be read; nothing written (pass --ignore-errors to convert the rest)",
                loaded.failures.len(),
                loaded.failures.len() + loaded.records.len()
            ));
        }
    }
    write_records(&output, &loaded.records, tags.as_deref(), unimarc)
        .map_err(|e| format!("{output}: {e}"))?;
    eprintln!(
        "marcrs: {} records converted{}",
        loaded.records.len(),
        if loaded.failures.is_empty() {
            String::new()
        } else {
            format!(", {} skipped", loaded.failures.len())
        }
    );
    Ok(ExitCode::SUCCESS)
}

fn count(args: &[String]) -> std::result::Result<ExitCode, String> {
    let [input] = args else { return Ok(usage()) };
    let bytes = read_input(input)?;
    let loaded = read_records(input, &bytes).map_err(|e| format!("{input}: {e}"))?;
    println!("{}", loaded.records.len());
    if !loaded.failures.is_empty() {
        for (index, error) in &loaded.failures {
            eprintln!("marcrs: {input}: record {index}: {error}");
        }
        eprintln!(
            "marcrs: {} of {} records could not be read",
            loaded.failures.len(),
            loaded.failures.len() + loaded.records.len()
        );
        return Ok(ExitCode::from(1));
    }
    Ok(ExitCode::SUCCESS)
}

fn query(args: &[String]) -> std::result::Result<ExitCode, String> {
    let (input, expression) = match args {
        [input, expression] => (input, expression),
        _ => return Ok(usage()),
    };
    let query = marcrs::query::Query::parse(expression)
        .map_err(|e| format!("query `{expression}`: {e}"))?;
    let bytes = read_input(input)?;
    let loaded = read_records(input, &bytes).map_err(|e| format!("{input}: {e}"))?;
    let records = &loaded.records;
    let mut matched = 0usize;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for (index, record) in records.iter().enumerate() {
        if query.matches(record) {
            matched += 1;
            let id = record.control_number().unwrap_or("-");
            let _ = writeln!(out, "{}\t{}", index + 1, id);
        }
    }
    eprintln!(
        "marcrs: {matched} of {} matched ({} unreadable)",
        count_of(records.len(), "record"),
        loaded.failures.len()
    );
    Ok(ExitCode::SUCCESS)
}

/// `select`: one row per record, one column per selector, tab-separated.
///
/// A column is any MARCspec expression — `001`, `245$a`, `2XX`, `245{1,4}`,
/// `245[0]`, `LDR/06` — or, where MARCspec has nothing to say, a selector of
/// the query language. A column yields every value it addresses, joined by
/// `" | "`, so a record with three 650$a subjects stays one row. That is the
/// difference from `read_marc_subfields`, which returns one row per subfield;
/// use `convert` for the analytical shape.
fn select(args: &[String]) -> std::result::Result<ExitCode, String> {
    let (input, columns) = match args {
        [input, columns] => (input, columns),
        _ => return Ok(usage()),
    };
    let selectors: Vec<Column> = split_columns(columns)
        .into_iter()
        .map(|spec| Column::parse(spec.trim()).map_err(|e| format!("column `{spec}`: {e}")))
        .collect::<std::result::Result<_, _>>()?;
    let bytes = read_input(input)?;
    let loaded = read_records(input, &bytes).map_err(|e| format!("{input}: {e}"))?;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let header: Vec<String> = selectors.iter().map(Column::show).collect();
    let _ = writeln!(out, "{}", header.join("\t"));
    for record in &loaded.records {
        let row: Vec<String> = selectors
            .iter()
            .map(|column| column.values(record).join(" | "))
            .collect();
        let _ = writeln!(out, "{}", row.join("\t"));
    }
    eprintln!(
        "marcrs: {}, {} unreadable",
        count_of(loaded.records.len(), "row"),
        loaded.failures.len()
    );
    Ok(ExitCode::SUCCESS)
}

/// The columns of a `select` argument, split on the commas that separate
/// them: `{1,0}` and `[0-2]` hold commas of their own.
fn split_columns(text: &str) -> Vec<&str> {
    let mut columns = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (index, byte) in text.bytes().enumerate() {
        match byte {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                columns.push(&text[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    columns.push(&text[start..]);
    columns
}

/// One `select` column: a MARCspec expression when it parses as one, the
/// query language's own selector otherwise.
enum Column {
    Spec(marcrs::marcspec::Spec),
    Query(marcrs::query::Selector),
}

impl Column {
    fn parse(text: &str) -> Result<Column> {
        match marcrs::marcspec::Spec::parse(text) {
            Ok(spec) => Ok(Column::Spec(spec)),
            Err(spec_error) => marcrs::query::Selector::parse(text)
                .map(Column::Query)
                .map_err(|_| spec_error),
        }
    }

    fn show(&self) -> String {
        match self {
            Column::Spec(spec) => spec.to_string(),
            Column::Query(selector) => selector.to_string(),
        }
    }

    fn values(&self, record: &Record) -> Vec<String> {
        match self {
            Column::Spec(spec) => spec.values(record),
            Column::Query(selector) => selector.values(record),
        }
    }
}

fn validate_file(args: &[String]) -> std::result::Result<ExitCode, String> {
    let [input] = args else { return Ok(usage()) };
    let bytes = read_input(input)?;
    let loaded = read_records(input, &bytes).map_err(|e| format!("{input}: {e}"))?;
    let records = &loaded.records;
    let unimarc_input = matches!(
        Format::of(input),
        Some(Format::Iso2709) | Some(Format::Text) | Some(Format::MarcXml) | Some(Format::MarcJson)
    ) && records
        .iter()
        .filter(|r| unimarc::Unimarc::new(r).looks_like_unimarc())
        .count()
        * 2
        > records.len();

    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut errors = 0usize;
    let mut warnings = 0usize;
    for (index, error) in &loaded.failures {
        errors += 1;
        let _ = writeln!(out, "record {index}: error: {error}");
    }
    for (index, record) in records.iter().enumerate() {
        let issues = if unimarc_input {
            unimarc::Unimarc::new(record).check()
        } else {
            validate::validate(record)
        };
        for issue in issues {
            match issue.severity {
                validate::Severity::Error => errors += 1,
                validate::Severity::Warning => warnings += 1,
            }
            let _ = writeln!(out, "record {}: {issue}", index + 1);
        }
    }
    eprintln!(
        "marcrs: {}, {}, {} ({})",
        count_of(records.len(), "record"),
        count_of(errors, "error"),
        count_of(warnings, "warning"),
        if unimarc_input { "UNIMARC rules" } else { "MARC 21 rules" }
    );
    Ok(if errors == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_formats_from_extensions() {
        assert_eq!(Format::of("a.mrc"), Some(Format::Iso2709));
        assert_eq!(Format::of("a.marc"), Some(Format::Iso2709));
        assert_eq!(Format::of("a.xml"), Some(Format::MarcXml));
        assert_eq!(Format::of("a.ndjson"), Some(Format::MarcJson));
        assert_eq!(Format::of("a.mrk"), Some(Format::Breaker));
        assert_eq!(Format::of("a.seq"), Some(Format::AlephSeq));
        assert_eq!(Format::of("a.txt"), Some(Format::Text));
        assert_eq!(Format::of("a.unknown"), None);
    }

    #[test]
    fn sees_through_compression_suffixes() {
        assert_eq!(Format::of("a.mrc.gz"), Some(Format::Iso2709));
        assert_eq!(Format::of("a.xml.zst"), Some(Format::MarcXml));
        assert_eq!(Format::of("a.mrc.zstd"), Some(Format::Iso2709));
    }

    #[test]
    fn tag_filtering_keeps_the_leader_and_named_fields() {
        use marcrs::record::Field;
        let mut record = Record::new("00000nam a2200000 a 4500");
        record.fields.push(Field::control("001", "x"));
        record.fields.push(Field::data("245", '1', '0').with('a', "Title"));
        record.fields.push(Field::data("650", ' ', '0').with('a', "Subject"));
        let kept = keep_tags(&record, &["245".to_string()]);
        assert_eq!(kept.leader, record.leader);
        assert_eq!(kept.fields.len(), 1);
        assert_eq!(kept.fields[0].tag, "245");
    }
}
