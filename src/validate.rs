//! Structural validation: what a record must satisfy to be MARC 21.
//!
//! Deliberately separate from the record model.  The model accepts anything
//! a file can contain, because a reader that cannot represent a damaged
//! record cannot report on one; validation is where the rules live, and it
//! reports rather than rejects, so a caller decides whether an issue is
//! fatal.
//!
//! This is *structural* checking — leader shape, tag shape, indicator and
//! subfield-code sanity, control-field consistency.  It is not Avram
//! rulepack validation: those rules depend on the cataloguing code and the
//! format (bibliographic, authority, holdings), and the extension carries
//! them.  What is here is what can be decided from the record alone.

use std::fmt;

use crate::record::Record;

/// How serious an issue is.  `Error` means the record breaks the standard;
/// `Warning` means it is legal but usually a mistake.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Error,
}

/// One finding, naming the field it came from where there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub severity: Severity,
    /// Index into `Record::fields`, when the issue belongs to one field.
    pub field: Option<usize>,
    /// The field's tag, when the issue belongs to one field.
    pub tag: Option<String>,
    pub message: String,
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        match (&self.tag, self.field) {
            (Some(tag), Some(index)) => write!(f, "{level} field {index} ({tag}): {}", self.message),
            _ => write!(f, "{level}: {}", self.message),
        }
    }
}

const RECORD_TYPE_CODES: &str = "abcdefgijkmoprt";
const BIB_LEVEL_CODES: &str = "abcdimns";
const ENCODING_CODES: &str = " a";

/// Every issue in `record`, in field order, with leader issues first.
pub fn validate(record: &Record) -> Vec<Issue> {
    let mut issues = Vec::new();
    validate_leader(record, &mut issues);
    validate_fields(record, &mut issues);
    issues
}

/// Whether `record` has no `Error`-severity issue.  Warnings do not count.
pub fn is_valid(record: &Record) -> bool {
    validate(record)
        .iter()
        .all(|i| i.severity == Severity::Warning)
}

fn validate_leader(record: &Record, issues: &mut Vec<Issue>) {
    let leader = &record.leader;
    let chars: Vec<char> = leader.chars().collect();
    if chars.len() != 24 {
        issues.push(leader_issue(
            Severity::Error,
            format!("leader is {} characters, not 24", chars.len()),
        ));
    }
    if chars.len() >= 5 && !chars[..5].iter().all(|c| c.is_ascii_digit()) {
        issues.push(leader_issue(
            Severity::Error,
            "leader/00-04 is not a five-digit record length".to_string(),
        ));
    }
    if let Some(code) = chars.get(6) {
        if !RECORD_TYPE_CODES.contains(*code) {
            issues.push(leader_issue(
                Severity::Warning,
                format!("leader/06 type of record `{code}` is not a MARC 21 code"),
            ));
        }
    }
    if let Some(code) = chars.get(7) {
        if !BIB_LEVEL_CODES.contains(*code) {
            issues.push(leader_issue(
                Severity::Warning,
                format!("leader/07 bibliographic level `{code}` is not a MARC 21 code"),
            ));
        }
    }
    if let Some(code) = chars.get(9) {
        if !ENCODING_CODES.contains(*code) {
            issues.push(leader_issue(
                Severity::Warning,
                format!("leader/09 `{code}` is neither blank (MARC-8) nor `a` (UTF-8)"),
            ));
        }
    }
}

fn validate_fields(record: &Record, issues: &mut Vec<Issue>) {
    let mut control_numbers = 0usize;
    for (index, field) in record.fields.iter().enumerate() {
        let mut push = |severity: Severity, message: String| {
            issues.push(Issue {
                severity,
                field: Some(index),
                tag: Some(field.tag.clone()),
                message,
            });
        };
        if field.tag.len() != 3 {
            push(
                Severity::Error,
                format!("tag `{}` is not three characters", field.tag),
            );
        } else if !field.tag.chars().all(|c| c.is_ascii_alphanumeric()) {
            push(
                Severity::Error,
                format!("tag `{}` is not alphanumeric", field.tag),
            );
        }
        if field.tag == "001" {
            control_numbers += 1;
            if field.control_value.as_deref().unwrap_or("").trim().is_empty() {
                push(Severity::Error, "001 carries no control number".to_string());
            }
        }
        if field.is_control() {
            if field.control_value.is_none() {
                push(Severity::Error, "control field has no value".to_string());
            }
            if !field.subfields.is_empty() {
                push(
                    Severity::Error,
                    "control field carries subfields".to_string(),
                );
            }
            if field.ind1 != ' ' || field.ind2 != ' ' {
                push(
                    Severity::Warning,
                    "control field carries indicators".to_string(),
                );
            }
            continue;
        }
        if field.control_value.is_some() {
            push(
                Severity::Error,
                "data field carries a control value".to_string(),
            );
        }
        for indicator in [field.ind1, field.ind2] {
            if !(indicator == ' ' || indicator.is_ascii_alphanumeric()) {
                push(
                    Severity::Error,
                    format!("indicator `{indicator}` is not blank or alphanumeric"),
                );
            }
        }
        if field.subfields.is_empty() {
            push(
                Severity::Warning,
                "data field carries no subfields".to_string(),
            );
        }
        for subfield in &field.subfields {
            if !(subfield.code.is_ascii_lowercase() || subfield.code.is_ascii_digit()) {
                push(
                    Severity::Error,
                    format!("subfield code `{}` is not a-z or 0-9", subfield.code),
                );
            }
            if subfield.value.is_empty() {
                push(
                    Severity::Warning,
                    format!("subfield ${} is empty", subfield.code),
                );
            }
        }
    }
    if control_numbers == 0 {
        issues.push(Issue {
            severity: Severity::Warning,
            field: None,
            tag: Some("001".to_string()),
            message: "record has no 001 control number".to_string(),
        });
    } else if control_numbers > 1 {
        issues.push(Issue {
            severity: Severity::Error,
            field: None,
            tag: Some("001".to_string()),
            message: format!("record carries {control_numbers} 001 fields"),
        });
    }
}

fn leader_issue(severity: Severity, message: String) -> Issue {
    Issue {
        severity,
        field: None,
        tag: None,
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Field;

    fn good() -> Record {
        let mut record = Record::new("00000nam a2200000 a 4500");
        record.fields.push(Field::control("001", "ocm00000001"));
        record
            .fields
            .push(Field::data("245", '1', '0').with('a', "A title /"));
        record
    }

    #[test]
    fn a_clean_record_validates() {
        let issues = validate(&good());
        assert!(issues.is_empty(), "{issues:?}");
        assert!(is_valid(&good()));
    }

    #[test]
    fn a_short_leader_is_an_error() {
        let mut record = good();
        record.leader = "00000nam".to_string();
        let issues = validate(&record);
        assert!(issues.iter().any(|i| i.severity == Severity::Error
            && i.message.contains("not 24")));
        assert!(!is_valid(&record));
    }

    #[test]
    fn a_missing_control_number_is_a_warning() {
        let mut record = good();
        record.remove_fields("001");
        let issues = validate(&record);
        assert!(issues.iter().any(|i| i.severity == Severity::Warning
            && i.message.contains("no 001")));
        assert!(is_valid(&record));
    }

    #[test]
    fn duplicated_control_numbers_are_an_error() {
        let mut record = good();
        record.fields.push(Field::control("001", "ocm00000002"));
        let issues = validate(&record);
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Error && i.message.contains("2 001")));
    }

    #[test]
    fn subfields_in_a_control_field_are_an_error() {
        let mut record = good();
        record.fields[0].subfields.push(crate::record::Subfield::new('a', "x"));
        let issues = validate(&record);
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Error && i.message.contains("control field carries subfields")));
    }

    #[test]
    fn a_bad_subfield_code_is_an_error() {
        let mut record = good();
        record.fields[1].subfields[0].code = 'A';
        let issues = validate(&record);
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Error && i.message.contains("subfield code")));
    }

    #[test]
    fn an_empty_data_field_is_a_warning() {
        let mut record = good();
        record.fields[1].subfields.clear();
        let issues = validate(&record);
        assert!(issues.iter().any(|i| i.severity == Severity::Warning
            && i.message.contains("no subfields")));
        assert!(is_valid(&record));
    }

    #[test]
    fn issues_name_their_field() {
        let mut record = good();
        record.fields[1].subfields[0].code = 'A';
        let rendered = validate(&record)
            .iter()
            .map(|i| format!("{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("error field 1 (245)"), "{rendered}");
    }
}
