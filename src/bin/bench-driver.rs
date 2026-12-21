//! The benchmark driver: the pure-Rust reference implementation, run as a
//! program so a harness can time it.
//!
//! A library is not a program, so the Python companion's `benchmarks/run.py`
//! cannot invoke this crate the way it invokes a command-line tool. It runs
//! this binary instead, found through `MARCRS_BIN`, with the same three
//! arguments every other runner gets:
//!
//! ```text
//! bench-driver <task> <input> <output>
//! ```
//!
//! It writes the task's output file and exits nonzero on failure. A task it
//! cannot perform exits 2 with a message saying so, rather than writing
//! something that looks like a result: a gap in the table is a finding, and
//! faking one would make every other number less trustworthy.
//!
//! Nothing here loads DuckDB. This is the side of the comparison that does
//! the work itself; `bench-rsmarcduck` is the side that asks the extension.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use marcrs::{breaker, iso2709, marcxml, MarcError, Record};

const TASKS: &[(&str, &str)] = &[
    ("t1_count", "full-file record count"),
    ("t2_extract", "245$a and every 650$a per record, tab-separated"),
    ("t3_frequency", "tag/subfield frequency profile"),
    ("t4_to_xml", "ISO 2709 to MARCXML"),
    ("t5_filter", "English monographs back to ISO 2709"),
    ("w1_break", "ISO 2709 to mnemonic text"),
    ("w2_make", "mnemonic text to ISO 2709"),
    ("w4_xml_to_iso", "MARCXML to ISO 2709"),
    ("w5_marc8", "MARC-8 to UTF-8, ISO 2709 at both ends"),
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        eprintln!("usage: bench-driver <task> <input> <output>\n\ntasks:");
        for (name, what) in TASKS {
            eprintln!("  {name:<14} {what}");
        }
        return ExitCode::from(2);
    }
    let (task, input, output) = (&args[0], Path::new(&args[1]), Path::new(&args[2]));
    if !TASKS.iter().any(|(name, _)| name == task) {
        eprintln!("bench-driver: unsupported task {task:?}");
        return ExitCode::from(2);
    }
    match run(task, input, output) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("bench-driver: {task}: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(task: &str, input: &Path, output: &Path) -> Result<(), Failure> {
    match task {
        "t1_count" => count(input, output),
        "t2_extract" => extract(input, output),
        "t3_frequency" => frequency(input, output),
        "t4_to_xml" => to_xml(input, output),
        "t5_filter" => filter(input, output),
        "w1_break" => to_breaker(input, output),
        "w2_make" => from_breaker(input, output),
        "w4_xml_to_iso" => from_xml(input, output),
        "w5_marc8" => marc8_to_utf8(input, output),
        _ => unreachable!("the task list is checked before this point"),
    }
}

// ---------------------------------------------------------------- tasks ---

/// Task 1: how many records the file holds.
///
/// Counted structurally, by record terminator, which is what every other
/// system's count has to agree with.
fn count(input: &Path, output: &Path) -> Result<(), Failure> {
    let mut file = open(input)?;
    let mut buffer = vec![0u8; 1 << 22];
    let mut records = 0usize;
    loop {
        let read = file.read(&mut buffer).map_err(Failure::from)?;
        if read == 0 {
            break;
        }
        records += iso2709::count_records(&buffer[..read]);
    }
    let mut out = writer(output)?;
    writeln!(out, "{records}")?;
    out.flush().map_err(Failure::from)
}

/// Task 2: one line per record — the first 245$a, then every 650$a joined
/// with `|`. Tabs and newlines inside a value become spaces so that line
/// counts are comparable across systems.
fn extract(input: &Path, output: &Path) -> Result<(), Failure> {
    let mut out = writer(output)?;
    for record in iso_records(input) {
        let record = record?;
        let title = flatten(record.subfield("245", 'a').unwrap_or(""));
        let subjects = record
            .subfields("650", 'a')
            .map(flatten)
            .collect::<Vec<_>>()
            .join("|");
        writeln!(out, "{title}\t{subjects}")?;
    }
    out.flush().map_err(Failure::from)
}

fn flatten(value: &str) -> String {
    value.replace(['\t', '\n'], " ")
}

/// Task 3: how often each tag and subfield code occurs.
///
/// One token per row of the flat subfield projection: a control field
/// contributes its bare tag, a data field one `tag||code` token per
/// subfield. A data field with no subfields contributes nothing, which is
/// what the flat projection does. The output is sorted by token under a
/// binary collation, and compared between systems byte for byte.
fn frequency(input: &Path, output: &Path) -> Result<(), Failure> {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for record in iso_records(input) {
        let record = record?;
        for field in &record.fields {
            if field.is_control() {
                *counts.entry(field.tag.clone()).or_default() += 1;
            } else {
                for subfield in &field.subfields {
                    let mut token = String::with_capacity(field.tag.len() + 1);
                    token.push_str(&field.tag);
                    token.push(subfield.code);
                    *counts.entry(token).or_default() += 1;
                }
            }
        }
    }
    let mut out = writer(output)?;
    for (token, n) in counts {
        writeln!(out, "{token}\t{n}")?;
    }
    out.flush().map_err(Failure::from)
}

/// Task 4: the whole file as one MARCXML collection.
fn to_xml(input: &Path, output: &Path) -> Result<(), Failure> {
    let mut out = writer(output)?;
    out.write_all(
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
          <collection xmlns=\"http://www.loc.gov/MARC21/slim\">\n",
    )?;
    for record in iso_records(input) {
        out.write_all(marcxml::write_record(&record?).as_bytes())?;
        out.write_all(b"\n")?;
    }
    out.write_all(b"</collection>\n")?;
    out.flush().map_err(Failure::from)
}

/// Task 5: monographs in English, written back as ISO 2709.
///
/// Leader/07 is `m` and 008/35-37 is `eng`. A record with no 008, or one
/// too short to carry a language, is not selected — the same rule every
/// other system's runner applies.
fn filter(input: &Path, output: &Path) -> Result<(), Failure> {
    let mut out = writer(output)?;
    for record in iso_records(input) {
        let record = record?;
        if wanted(&record) {
            out.write_all(&iso2709::write_record(&record, iso2709::Encoding::Utf8)?)?;
        }
    }
    out.flush().map_err(Failure::from)
}

fn wanted(record: &Record) -> bool {
    if record.bib_level() != Some('m') {
        return false;
    }
    let Some(fixed) = record.control_field("008") else {
        return false;
    };
    fixed.chars().skip(35).take(3).collect::<String>() == "eng"
}

/// Task W1: the whole file as breaker text.
fn to_breaker(input: &Path, output: &Path) -> Result<(), Failure> {
    let mut out = writer(output)?;
    let mut first = true;
    for record in iso_records(input) {
        if !first {
            out.write_all(b"\n")?;
        }
        first = false;
        out.write_all(breaker::write_record(&record?).as_bytes())?;
    }
    out.flush().map_err(Failure::from)
}

/// Task W2: breaker text back to ISO 2709.
fn from_breaker(input: &Path, output: &Path) -> Result<(), Failure> {
    let mut out = writer(output)?;
    for chunk in Segments::breaker(open(input)?) {
        for record in breaker::parse(&text(chunk?)?)? {
            out.write_all(&iso2709::write_record(&record, iso2709::Encoding::Utf8)?)?;
        }
    }
    out.flush().map_err(Failure::from)
}

/// Task W4: MARCXML back to ISO 2709.
fn from_xml(input: &Path, output: &Path) -> Result<(), Failure> {
    let mut out = writer(output)?;
    for chunk in Segments::xml(open(input)?) {
        for record in marcxml::parse(&text(chunk?)?)? {
            out.write_all(&iso2709::write_record(&record, iso2709::Encoding::Utf8)?)?;
        }
    }
    out.flush().map_err(Failure::from)
}

/// Task W5: MARC-8 in, UTF-8 out, ISO 2709 at both ends.
///
/// The encoding is forced rather than read from Leader/09, so the whole
/// character path is timed whatever the corpus declares.
fn marc8_to_utf8(input: &Path, output: &Path) -> Result<(), Failure> {
    let mut out = writer(output)?;
    for chunk in Segments::iso(open(input)?) {
        let record = iso2709::parse_record(&chunk?, iso2709::Encoding::Marc8)?;
        out.write_all(&iso2709::write_record(&record, iso2709::Encoding::Utf8)?)?;
    }
    out.flush().map_err(Failure::from)
}

// --------------------------------------------------------------- plumbing ---

fn open(path: &Path) -> Result<File, Failure> {
    File::open(path).map_err(|err| Failure::Io(format!("{}: {err}", path.display())))
}

fn writer(path: &Path) -> Result<BufWriter<File>, Failure> {
    let file =
        File::create(path).map_err(|err| Failure::Io(format!("{}: {err}", path.display())))?;
    Ok(BufWriter::with_capacity(1 << 20, file))
}

fn text(bytes: Vec<u8>) -> Result<String, Failure> {
    String::from_utf8(bytes).map_err(|_| Failure::Io("input is not valid UTF-8".to_string()))
}

/// Every record of an ISO 2709 file, one at a time.
fn iso_records(path: &Path) -> impl Iterator<Item = Result<Record, Failure>> {
    let file = open(path);
    let mut error = None;
    let segments = match file {
        Ok(file) => Some(Segments::iso(file)),
        Err(err) => {
            error = Some(err);
            None
        }
    };
    error
        .into_iter()
        .map(Err)
        .chain(segments.into_iter().flatten().map(|chunk| {
            let chunk = chunk?;
            iso2709::parse_record(&chunk, iso2709::Encoding::Auto).map_err(Failure::from)
        }))
}

/// A file cut into records without holding more than one of them in memory
/// beyond the read buffer.
///
/// Every task here streams. The corpus is a million records and the point
/// of the exercise is how fast a system reads MARC, not how much memory a
/// machine has: a driver that read the whole file first would report the
/// file size as its peak resident set and hide the difference.
struct Segments<R: Read> {
    source: R,
    buffer: Vec<u8>,
    start: usize,
    finished: bool,
    kind: Kind,
}

#[derive(Clone, Copy)]
enum Kind {
    /// Ends at the record terminator.
    Iso,
    /// Ends at a closing `record` element, whatever its namespace prefix.
    Xml,
    /// Ends where the next `=LDR` line begins.
    Breaker,
}

impl<R: Read> Segments<R> {
    fn iso(source: R) -> Segments<R> {
        Segments::new(source, Kind::Iso)
    }

    fn xml(source: R) -> Segments<R> {
        Segments::new(source, Kind::Xml)
    }

    fn breaker(source: R) -> Segments<R> {
        Segments::new(source, Kind::Breaker)
    }

    fn new(source: R, kind: Kind) -> Segments<R> {
        Segments {
            source,
            buffer: Vec::new(),
            start: 0,
            finished: false,
            kind,
        }
    }

    /// Where the segment starting at `self.start` ends, if all of it is in
    /// the buffer yet.
    fn boundary(&self) -> Option<usize> {
        let window = &self.buffer[self.start..];
        match self.kind {
            Kind::Iso => window
                .iter()
                .position(|&b| b == iso2709::RECORD_TERMINATOR)
                .map(|at| self.start + at + 1),
            Kind::Xml => {
                let needle = b"record>";
                let mut from = 0;
                while let Some(at) = find(&window[from..], needle) {
                    let hit = from + at;
                    // A closing tag: the nearest '<' before it is followed
                    // by '/'. An opening <record> is not a boundary, and
                    // neither is the word in a comment.
                    if let Some(lt) = window[..hit].iter().rposition(|&b| b == b'<') {
                        if window.get(lt + 1) == Some(&b'/') {
                            return Some(self.start + hit + needle.len());
                        }
                    }
                    from = hit + needle.len();
                }
                None
            }
            // The record ends where the next one's leader line begins. The
            // current record's own leader line is at index 0, with no
            // newline before it, so the search starts past it.
            Kind::Breaker if window.is_empty() => None,
            Kind::Breaker => find(&window[1..], b"\n=LDR").map(|at| self.start + at + 2),
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

impl<R: Read> Iterator for Segments<R> {
    type Item = Result<Vec<u8>, Failure>;

    fn next(&mut self) -> Option<Result<Vec<u8>, Failure>> {
        loop {
            if let Some(end) = self.boundary() {
                let segment = self.buffer[self.start..end].to_vec();
                self.start = end;
                return Some(Ok(segment));
            }
            if self.finished {
                if self.start < self.buffer.len() {
                    let segment = self.buffer[self.start..].to_vec();
                    self.start = self.buffer.len();
                    // A trailing fragment of whitespace is the end of the
                    // file, not a record.
                    if segment.iter().any(|b| !b.is_ascii_whitespace()) {
                        return Some(Ok(segment));
                    }
                }
                return None;
            }
            // Drop what has already been handed out before reading more.
            if self.start > 0 {
                self.buffer.drain(..self.start);
                self.start = 0;
            }
            let mark = self.buffer.len();
            self.buffer.resize(mark + (1 << 20), 0);
            match self.source.read(&mut self.buffer[mark..]) {
                Ok(0) => {
                    self.buffer.truncate(mark);
                    self.finished = true;
                }
                Ok(read) => self.buffer.truncate(mark + read),
                Err(err) => {
                    self.buffer.truncate(mark);
                    self.finished = true;
                    return Some(Err(Failure::from(err)));
                }
            }
        }
    }
}

/// Anything that can stop a task.
enum Failure {
    Io(String),
    Marc(MarcError),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Io(what) => f.write_str(what),
            Failure::Marc(err) => write!(f, "{err}"),
        }
    }
}

impl From<io::Error> for Failure {
    fn from(err: io::Error) -> Failure {
        Failure::Io(err.to_string())
    }
}

impl From<MarcError> for Failure {
    fn from(err: MarcError) -> Failure {
        Failure::Marc(err)
    }
}
