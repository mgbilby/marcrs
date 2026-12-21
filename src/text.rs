//! Plain text: a record as a leader line and one line per field.
//!
//! The shape is the one `marcr` calls its text format, so the two can be
//! compared line for line:
//!
//! ```text
//! 00000nam a2200000 a 4500
//! 001 ocm00000001
//! 245 10 $a A title / $c an author.
//! ```
//!
//! - the first line is the leader, as text;
//! - a control field is `tag`, one space, its value;
//! - a data field is `tag`, one space, two indicators, then one
//!   `" $code value"` run per subfield;
//! - there is no escaping, so a subfield value containing `" $"` followed by
//!   a character cannot be round-tripped.  That is a property of the format,
//!   not of this reader, and it is why breaker text — which does escape —
//!   is the mnemonic format to prefer when fidelity matters.

use std::fmt::Write as _;

use crate::record::{Field, Record, Subfield};
use crate::record::Result;

/// Render one record as text, ending each line with `\n`.
pub fn write_record(record: &Record) -> String {
    let mut out = String::with_capacity(record.leader.len() + 64 * record.fields.len());
    out.push_str(&record.leader);
    out.push('\n');
    for field in &record.fields {
        match &field.control_value {
            Some(value) if field.is_control() => {
                let _ = writeln!(out, "{} {}", field.tag, value);
            }
            _ => {
                let _ = write!(out, "{} {}{} ", field.tag, field.ind1, field.ind2);
                for (i, subfield) in field.subfields.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    let _ = write!(out, "${} {}", subfield.code, subfield.value);
                }
                out.push('\n');
            }
        }
    }
    out
}

/// Render many records, one after another.
pub fn write_collection(records: &[Record]) -> String {
    let mut out = String::new();
    for record in records {
        out.push_str(&write_record(record));
    }
    out
}

/// Parse text into records.  A leading blank line ends nothing; every line
/// after a leader belongs to that record, and a line that is neither a
/// leader nor a field is an error naming its line number.
pub fn parse(text: &str) -> Result<Vec<Record>> {
    let mut records = Vec::new();
    let mut current: Option<Record> = None;
    for (index, raw) in text.lines().enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if line.is_empty() {
            continue;
        }
        let looks_like_leader = line
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false)
            && !line.contains('$')
            && line.len() >= 20;
        if looks_like_leader {
            if let Some(finished) = current.take() {
                records.push(finished);
            }
            current = Some(Record::new(line));
            continue;
        }
        let record = match current.as_mut() {
            Some(record) => record,
            None => {
                return Err(crate::record::MarcError::Malformed(format!(
                    "line {}: field before any leader",
                    index + 1
                )))
            }
        };
        record.fields.push(parse_field(line, index + 1)?);
    }
    if let Some(finished) = current {
        records.push(finished);
    }
    Ok(records)
}

fn parse_field(line: &str, line_no: usize) -> Result<Field> {
    let (tag, rest) = line
        .split_once(' ')
        .ok_or_else(|| malformed(line_no, "expected `tag value`"))?;
    if tag.len() != 3 {
        return Err(malformed(line_no, "tag is not three characters"));
    }
    if tag < "010" {
        return Ok(Field::control(tag, rest));
    }
    let indicators: Vec<char> = rest.chars().take(2).collect();
    if indicators.len() < 2 {
        return Err(malformed(line_no, "data field has no indicators"));
    }
    let body = rest
        .char_indices()
        .nth(2)
        .map(|(i, _)| &rest[i..])
        .unwrap_or("")
        .trim_start_matches(' ');
    let mut field = Field::data(tag, indicators[0], indicators[1]);
    if !body.is_empty() {
        if !body.starts_with('$') {
            return Err(malformed(line_no, "expected `$code value`"));
        }
        for chunk in body.split(" $") {
            let chunk = chunk.strip_prefix('$').unwrap_or(chunk);
            let mut chars = chunk.chars();
            let code = chars
                .next()
                .ok_or_else(|| malformed(line_no, "empty subfield"))?;
            let value = chars.as_str().strip_prefix(' ').unwrap_or(chars.as_str());
            field.subfields.push(Subfield::new(code, value));
        }
    }
    Ok(field)
}

fn malformed(line_no: usize, what: &str) -> crate::record::MarcError {
    crate::record::MarcError::Malformed(format!("line {line_no}: {what}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Record {
        let mut record = Record::new("00000nam a2200000 a 4500");
        record.fields.push(Field::control("001", "ocm00000001"));
        record.fields.push(
            Field::data("245", '1', '0')
                .with('a', "A title /")
                .with('b', "a subtitle ;")
                .with('c', "an author."),
        );
        record
            .fields
            .push(Field::data("650", ' ', '0').with('a', "Cataloging."));
        record
    }

    #[test]
    fn writes_the_documented_shape() {
        let text = write_record(&sample());
        assert_eq!(
            text,
            "00000nam a2200000 a 4500\n001 ocm00000001\n245 10 $a A title / $b a subtitle ; $c an author.\n650  0 $a Cataloging.\n"
        );
    }

    #[test]
    fn round_trips_a_record() {
        let text = write_record(&sample());
        let back = parse(&text).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0], sample());
    }

    #[test]
    fn round_trips_a_collection() {
        let records = [sample(), sample()];
        let back = parse(&write_collection(&records)).unwrap();
        assert_eq!(back, records);
    }

    #[test]
    fn keeps_values_containing_spaces() {
        let mut record = Record::new("00000nam a2200000 a 4500");
        record.fields.push(
            Field::data("520", ' ', ' ')
                .with('a', "A study of MARC 21 in practice, with examples."),
        );
        let back = parse(&write_record(&record)).unwrap();
        assert_eq!(back[0], record);
    }

    #[test]
    fn a_field_without_subfields_still_has_indicators() {
        let mut record = Record::new("00000nam a2200000 a 4500");
        record.fields.push(Field::data("500", '1', '2'));
        let back = parse(&write_record(&record)).unwrap();
        assert_eq!(back[0].fields[0].ind1, '1');
        assert_eq!(back[0].fields[0].ind2, '2');
        assert!(back[0].fields[0].subfields.is_empty());
    }

    #[test]
    fn rejects_a_field_before_a_leader() {
        assert!(parse("245 10 $a Orphan.\n").is_err());
    }

    #[test]
    fn rejects_a_bad_tag() {
        let err = parse("00000nam a2200000 a 4500\n24 10 $a x\n").unwrap_err();
        assert!(format!("{err}").contains("tag"));
    }

    #[test]
    fn documents_the_unescaped_dollar_in_value() {
        let mut record = Record::new("00000nam a2200000 a 4500");
        record
            .fields
            .push(Field::data("500", ' ', ' ').with('a', "cost $5 each"));
        let back = parse(&write_record(&record)).unwrap();
        assert_ne!(back[0], record);
    }
}
