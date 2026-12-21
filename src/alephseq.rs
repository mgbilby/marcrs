//! Aleph sequential, the line-per-field export format of Ex Libris Aleph
//! and the shape several ILS migrations arrive in.
//!
//! Every line carries its own record number, so the format needs no record
//! separator: a change of number starts a new record. The header is fixed
//! width — nine digits of record number, a space, three characters of tag,
//! two of indicators, a space, the letter `L`, a space — and everything
//! after it is the field's content, with subfields introduced by `$$`.
//!
//! Two conventions come from Aleph rather than from MARC: `LDR` names the
//! leader, and `^` stands for a blank inside the leader and control fields,
//! because the export cannot carry a trailing space. Content under a data
//! tag that is not in any subfield is dropped, as it is in breaker text:
//! MARC has nowhere to put it.
//!
//! The reader is strict about the header — a line whose columns do not line
//! up is an error, not a guess — because the format's whole safety comes
//! from those fixed positions.

use crate::record::{Field, MarcError, Record, Result, Subfield, DEFAULT_LEADER};
use crate::unicode;

const HEADER_LEN: usize = 17;

fn error<T>(line: usize, why: impl std::fmt::Display) -> Result<T> {
    Err(MarcError::Malformed(format!("aleph: line {line}: {why}")))
}

/// Read every record in `text`.
pub fn parse(text: &str) -> Result<Vec<Record>> {
    let mut records = Vec::new();
    let mut current: Option<Record> = None;
    let mut current_id = String::new();
    let mut have_leader = false;

    for (index, raw_line) in text.split('\n').enumerate() {
        let number = index + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.trim_matches(|c| c == ' ' || c == '\t').is_empty() {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        if chars.len() < HEADER_LEN {
            return error(number, "line is shorter than the 17-column field header");
        }
        if !chars[..9].iter().all(|c| c.is_ascii_digit()) {
            return error(number, "record number is not nine digits");
        }
        if chars[9] != ' ' || chars[15] != ' ' || chars[16] != 'L' {
            return error(number, "malformed field header (expected \"<id> <tag+inds> L \")");
        }
        if chars.len() > HEADER_LEN && chars[17] != ' ' {
            return error(number, "missing space after 'L'");
        }
        let id: String = chars[..9].iter().collect();
        let tag: String = chars[10..13].iter().collect();
        let indicators: Vec<char> = chars[13..15].to_vec();
        let content: String = if chars.len() > 18 {
            chars[18..].iter().collect()
        } else {
            String::new()
        };

        if current.is_none() || id != current_id {
            if let Some(mut record) = current.take() {
                if !have_leader {
                    record.leader = DEFAULT_LEADER.to_string();
                }
                records.push(record);
            }
            current_id = id;
            current = Some(Record::new(String::new()));
            have_leader = false;
        }
        let record = current.as_mut().expect("a record was just started");

        if tag == "LDR" {
            let mut leader: Vec<char> = content.replace('^', " ").chars().collect();
            leader.truncate(24);
            while leader.len() < 24 {
                leader.push(' ');
            }
            record.leader = leader.into_iter().collect();
            have_leader = true;
            continue;
        }
        if !tag.chars().all(|c| c.is_ascii_alphanumeric()) {
            return error(number, format!("bad tag \"{tag}\""));
        }
        if tag.as_str() < "010" {
            record
                .fields
                .push(Field::control(tag, unicode::nfc(&content.replace('^', " "))));
        } else {
            let mut field = Field::data(tag, indicators[0], indicators[1]);
            for part in content.split("$$").skip(1) {
                let mut part_chars = part.chars();
                if let Some(code) = part_chars.next() {
                    field.subfields.push(Subfield {
                        code,
                        value: unicode::nfc(&part_chars.collect::<String>()),
                    });
                }
            }
            record.fields.push(field);
        }
    }
    if let Some(mut record) = current {
        if !have_leader {
            record.leader = DEFAULT_LEADER.to_string();
        }
        records.push(record);
    }
    Ok(records)
}

/// Serialize `records` as Aleph sequential text.
pub fn write_records(records: &[Record]) -> Result<String> {
    let mut out = String::new();
    for record in records {
        out.push_str(&write_record(record)?);
    }
    Ok(out)
}

/// Serialize one record as Aleph sequential lines.
///
/// The nine-column record number is the digits of `001`, left-padded with
/// zeros, because the format has no other place for a system number: a record
/// whose `001` carries none, or more than nine, is refused rather than
/// renumbered. Blanks in the leader and in control fields are written as `^`,
/// as the export cannot carry a trailing space. Data-field values are written
/// verbatim, so a literal `^` inside one stays a caret: only the leader and
/// the control fields read it back as a blank.
pub fn write_record(record: &Record) -> Result<String> {
    let number = record_number(record)?;
    let mut out = String::new();
    out.push_str(&line(
        &number,
        "LDR",
        "  ",
        &blanks_to_carets(&record.leader),
    ));
    for field in &record.fields {
        if field.tag.as_str() < "010" {
            let Some(value) = &field.control_value else {
                return Err(MarcError::Malformed(format!(
                    "aleph: control field {} holds no value",
                    field.tag
                )));
            };
            out.push_str(&line(&number, &field.tag, "  ", &blanks_to_carets(value)));
            continue;
        }
        let mut content = String::new();
        for subfield in &field.subfields {
            content.push_str("$$");
            content.push(subfield.code);
            content.push_str(&subfield.value);
        }
        let indicators: String = [field.ind1, field.ind2].into_iter().collect();
        out.push_str(&line(&number, &field.tag, &indicators, &content));
    }
    Ok(out)
}

fn line(number: &str, tag: &str, indicators: &str, content: &str) -> String {
    format!("{number} {tag}{indicators} L {content}\n")
}

fn blanks_to_carets(value: &str) -> String {
    value.replace(' ', "^")
}

fn record_number(record: &Record) -> Result<String> {
    let digits: String = record
        .control_number()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return Err(MarcError::Malformed(
            "aleph: 001 holds no digits for the nine-column record number".to_string(),
        ));
    }
    if digits.len() > 9 {
        return Err(MarcError::Malformed(format!(
            "aleph: the digits of 001 ({digits}) do not fit nine columns"
        )));
    }
    Ok(format!("{digits:0>9}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "\
000000001 LDR   L 00000nam^a2200000^a^4500\n\
000000001 001   L ocm1\n\
000000001 24510 L $$aTitle /$$cSomeone.\n\
000000002 001   L ocm2\n\
000000002 650 0 L $$aSubject.\n";

    #[test]
    fn splits_records_on_a_change_of_number() {
        let records = parse(TWO).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].control_number(), Some("ocm1"));
        assert_eq!(records[1].control_number(), Some("ocm2"));
    }

    #[test]
    fn reads_the_leader_with_carets_for_blanks() {
        let records = parse(TWO).unwrap();
        assert_eq!(records[0].leader, "00000nam a2200000 a 4500");
    }

    #[test]
    fn reads_indicators_and_double_dollar_subfields() {
        let records = parse(TWO).unwrap();
        let field = records[0].fields_with_tag("245").next().unwrap();
        assert_eq!((field.ind1, field.ind2), ('1', '0'));
        assert_eq!(field.subfield('c'), Some("Someone."));
        let field = records[1].fields_with_tag("650").next().unwrap();
        assert_eq!((field.ind1, field.ind2), (' ', '0'));
    }

    #[test]
    fn a_record_with_no_leader_line_gets_the_default() {
        let records = parse("000000002 001   L ocm2\n").unwrap();
        assert_eq!(records[0].leader, DEFAULT_LEADER);
    }

    #[test]
    fn drops_data_tag_content_outside_any_subfield() {
        let records = parse("000000001 245   L loose text$$aTitle\n").unwrap();
        let field = &records[0].fields[0];
        assert_eq!(field.subfields.len(), 1);
        assert_eq!(field.subfield('a'), Some("Title"));
    }

    #[test]
    fn refuses_a_header_whose_columns_do_not_line_up() {
        assert!(parse("00000001 001   L x\n").is_err()); // eight digits
        assert!(parse("000000001 001   X x\n").is_err()); // not an L
        assert!(parse("000000001 001   Lx\n").is_err()); // no space after L
        assert!(parse("000000001 001 L\n").is_err()); // too short
        assert!(parse("000000001 2$5   L $$aTitle\n").is_err()); // bad tag
    }

    #[test]
    fn skips_blank_lines() {
        assert_eq!(parse("\n   \n000000001 001   L x\n").unwrap().len(), 1);
    }

    #[test]
    fn writes_what_it_reads() {
        let records = parse(TWO).unwrap();
        let text = write_records(&records).unwrap();
        assert_eq!(text.lines().next(), Some("000000001 LDR   L 00000nam^a2200000^a^4500"));
        assert_eq!(text.lines().nth(1), Some("000000001 001   L ocm1"));
        assert_eq!(text.lines().nth(2), Some("000000001 24510 L $$aTitle /$$cSomeone."));
        let again = parse(&text).unwrap();
        assert_eq!(again.len(), 2);
        assert_eq!(again[0].leader, records[0].leader);
        assert_eq!(again[0].control_number(), Some("ocm1"));
        assert_eq!(again[0].subfield("245", 'a'), Some("Title /"));
        assert_eq!(again[1].subfield("650", 'a'), Some("Subject."));
    }

    #[test]
    fn pads_the_record_number_to_nine_columns() {
        let mut record = Record::new(DEFAULT_LEADER);
        record.fields.push(Field::control("001", "ocm1"));
        let text = write_record(&record).unwrap();
        assert_eq!(text.lines().nth(1), Some("000000001 001   L ocm1"));
    }

    #[test]
    fn refuses_a_record_with_no_number_or_too_many_digits() {
        let mut record = Record::new(DEFAULT_LEADER);
        assert!(write_record(&record).is_err());
        record.fields.push(Field::control("001", "1234567890"));
        assert!(write_record(&record).is_err());
    }

    #[test]
    fn a_caret_in_a_data_value_stays_a_caret() {
        let mut record = Record::new(DEFAULT_LEADER);
        record.fields.push(Field::control("001", "1"));
        record
            .fields
            .push(Field::data("245", '1', '0').with('a', "a^b"));
        let records = parse(&write_record(&record).unwrap()).unwrap();
        assert_eq!(records[0].subfield("245", 'a'), Some("a^b"));
    }

    #[test]
    fn refuses_a_control_tag_that_holds_subfields() {
        let mut record = Record::new(DEFAULT_LEADER);
        record.fields.push(Field::control("001", "1"));
        record
            .fields
            .push(Field::data("005", ' ', ' ').with('a', "x"));
        assert!(write_record(&record).is_err());
    }
}
