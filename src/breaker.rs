//! Breaker text (`.mrk`), the mnemonic line format MarcEdit reads and
//! writes.
//!
//! One line per field. The line starts `=`, then the three-character tag,
//! then two spaces, then the field: a control field's value as it stands,
//! or two indicator characters followed by `$code` runs. `\` stands for a
//! blank indicator, and `{dollar}` for a literal dollar sign. A record
//! begins at each `=LDR` line, and lines that do not start with `=` — blank
//! lines between records, a comment someone left — are skipped.
//!
//! The format has one hole nothing can patch: a value containing the
//! literal text `{dollar}` cannot round-trip, because the reader turns it
//! into `$` and the format defines no escape for the braces. Writing is
//! otherwise the exact inverse of reading.

use crate::record::{Field, MarcError, Record, Result, Subfield, DEFAULT_LEADER};
use crate::unicode;

/// Read every record in `text`.
pub fn parse(text: &str) -> Result<Vec<Record>> {
    let mut records = Vec::new();
    let mut current: Option<Record> = None;

    for (number, raw_line) in text.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if !line.starts_with('=') {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        if chars.len() < 6 {
            return Err(MarcError::Malformed(format!(
                "breaker: line {}: field line is too short to carry a tag",
                number + 1
            )));
        }
        let tag: String = chars[1..4].iter().collect();
        let rest: String = chars[6..].iter().collect();

        if tag == "LDR" {
            if let Some(record) = current.take() {
                records.push(record);
            }
            let mut leader: Vec<char> = rest.chars().collect();
            leader.truncate(24);
            while leader.len() < 24 {
                leader.push(' ');
            }
            current = Some(Record::new(leader.into_iter().collect::<String>()));
            continue;
        }
        if !tag.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(MarcError::Malformed(format!(
                "breaker: line {}: bad tag \"{tag}\"",
                number + 1
            )));
        }
        let record = current.get_or_insert_with(|| Record::new(DEFAULT_LEADER));
        record.fields.push(parse_field(tag, &rest));
    }
    if let Some(record) = current {
        records.push(record);
    }
    Ok(records)
}

fn parse_field(tag: String, rest: &str) -> Field {
    if tag.as_str() < "010" {
        return Field::control(tag, unescape(rest));
    }
    let mut chars = rest.chars();
    let ind1 = indicator(chars.next());
    let ind2 = indicator(chars.next());
    let mut field = Field::data(tag, ind1, ind2);
    let body: String = chars.collect();
    // Everything before the first `$` belongs to no subfield; a well-formed
    // line has nothing there.
    for part in body.split('$').skip(1) {
        let mut part_chars = part.chars();
        if let Some(code) = part_chars.next() {
            field.subfields.push(Subfield {
                code,
                value: unescape(&part_chars.collect::<String>()),
            });
        }
    }
    field
}

/// `\` in an indicator position means blank; a missing one means blank too.
fn indicator(c: Option<char>) -> char {
    match c {
        Some('\\') | None => ' ',
        Some(c) => c,
    }
}

fn unescape(s: &str) -> String {
    unicode::nfc(&s.replace("{dollar}", "$"))
}

fn escape(s: &str) -> String {
    s.replace('$', "{dollar}")
}

/// One record as breaker text, ending with a newline.
pub fn write_record(record: &Record) -> String {
    let mut out = String::from("=LDR  ");
    out.push_str(&record.leader);
    out.push('\n');
    for field in &record.fields {
        out.push('=');
        out.push_str(&field.tag);
        out.push_str("  ");
        if field.is_control() {
            out.push_str(&escape(field.control_value.as_deref().unwrap_or("")));
        } else {
            out.push(if field.ind1 == ' ' { '\\' } else { field.ind1 });
            out.push(if field.ind2 == ' ' { '\\' } else { field.ind2 });
            for subfield in &field.subfields {
                out.push('$');
                out.push(subfield.code);
                out.push_str(&escape(&subfield.value));
            }
        }
        out.push('\n');
    }
    out
}

/// A whole file: records separated by a blank line, as MarcEdit writes them.
pub fn write_collection(records: &[Record]) -> String {
    let mut out = String::new();
    for (at, record) in records.iter().enumerate() {
        if at > 0 {
            out.push('\n');
        }
        out.push_str(&write_record(record));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "=LDR  00000nam a2200000 a 4500\n\
                       =001  ocm1\n\
                       =245  10$aTitle /$cSomeone.\n\
                       \n\
                       =LDR  00000nam a2200000 a 4500\n\
                       =001  ocm2\n\
                       =650  \\0$aSubject.\n";

    #[test]
    fn reads_records_and_fields() {
        let records = parse(TWO).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].control_number(), Some("ocm1"));
        assert_eq!(records[0].subfield("245", 'c'), Some("Someone."));
        let field = records[1].fields_with_tag("650").next().unwrap();
        assert_eq!((field.ind1, field.ind2), (' ', '0'));
    }

    #[test]
    fn a_backslash_is_a_blank_indicator() {
        let records = parse("=LDR  x\n=100  \\\\$aName\n").unwrap();
        let field = &records[0].fields[0];
        assert_eq!((field.ind1, field.ind2), (' ', ' '));
    }

    #[test]
    fn a_file_with_no_leader_line_still_reads() {
        let records = parse("=245  10$aTitle\n").unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].leader, DEFAULT_LEADER);
    }

    #[test]
    fn unescapes_dollar_signs() {
        let records = parse("=LDR  x\n=020  \\\\$c{dollar}9.99\n").unwrap();
        assert_eq!(records[0].subfield("020", 'c'), Some("$9.99"));
    }

    #[test]
    fn skips_lines_that_are_not_fields() {
        let records = parse("\n# a note\n=LDR  x\n\n=001  y\n").unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].control_number(), Some("y"));
    }

    #[test]
    fn refuses_a_line_that_cannot_be_a_field() {
        assert!(parse("=245\n").is_err());
        assert!(parse("=2 5  10$aTitle\n").is_err());
    }

    #[test]
    fn writing_is_the_inverse_of_reading() {
        let records = parse(TWO).unwrap();
        assert_eq!(parse(&write_collection(&records)).unwrap(), records);
        assert_eq!(write_collection(&records), TWO);
    }

    #[test]
    fn escapes_dollar_signs_on_the_way_out() {
        let mut record = Record::new(DEFAULT_LEADER);
        record.fields.push(Field::data("020", ' ', ' ').with('c', "$9.99"));
        assert!(write_record(&record).contains("$c{dollar}9.99"));
        assert_eq!(parse(&write_record(&record)).unwrap()[0].fields, record.fields);
    }
}
