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
}
