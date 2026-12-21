//! The flat subfield projection: one row per subfield.
//!
//! This is the shape the extension's `read_marc_subfields()` produces, and
//! it is here for one reason — so that a whole file can be projected the
//! same way by two implementations and the two outputs diffed. A record
//! model comparison tells you the readers agree; a row-for-row comparison
//! tells you *where* they stop agreeing, which is the question worth asking
//! when they do.
//!
//! The columns, and the rules that are easy to get wrong:
//!
//! | column | control field | data field |
//! |---|---|---|
//! | `code` | absent | the subfield code |
//! | `control_number` | the record's 001 | the record's 001 |
//! | `field_no` | the field's position in the record, from 1 | the same |
//! | `ind1` | absent | the field's first indicator |
//! | `ind2` | absent | the field's second indicator |
//! | `leader` | the record's leader | the record's leader |
//! | `record_no` | the record's position in the file, from 1 | the same |
//! | `subfield_no` | always 1 | the subfield's position in the field, from 1 |
//! | `tag` | the field's tag | the field's tag |
//! | `value` | the whole field value | the subfield's value |
//!
//! A control field contributes exactly one row. A data field contributes
//! one row per subfield — which means **a data field with no subfields
//! contributes nothing**, and a file counted through this projection is not
//! a count of its fields.

use crate::record::{Field, Record};

/// One row of the projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    pub record_no: usize,
    pub control_number: Option<&'a str>,
    pub leader: &'a str,
    pub field_no: usize,
    pub tag: &'a str,
    pub ind1: Option<char>,
    pub ind2: Option<char>,
    pub subfield_no: usize,
    pub code: Option<char>,
    pub value: &'a str,
}

impl Row<'_> {
    /// The row as one tab-separated line, with an absent value written as
    /// an empty column and tabs and newlines inside a value flattened to
    /// spaces so the line stays one line.
    pub fn to_tsv(&self) -> String {
        let one = |c: Option<char>| c.map(String::from).unwrap_or_default();
        [
            self.record_no.to_string(),
            self.control_number.unwrap_or("").to_string(),
            flatten(self.leader),
            self.field_no.to_string(),
            self.tag.to_string(),
            one(self.ind1),
            one(self.ind2),
            self.subfield_no.to_string(),
            one(self.code),
            flatten(self.value),
        ]
        .join("\t")
    }
}

fn flatten(value: &str) -> String {
    value.replace(['\t', '\n', '\r'], " ")
}

/// The rows of one record, which is `record_no` in its file.
///
/// `tags` restricts the projection to those tags; `None` keeps every field.
pub fn rows<'a>(record: &'a Record, record_no: usize, tags: Option<&[&str]>) -> Vec<Row<'a>> {
    let control_number = record.control_number();
    let mut out = Vec::with_capacity(record.fields.len());
    for (index, field) in record.fields.iter().enumerate() {
        if let Some(wanted) = tags {
            if !wanted.contains(&field.tag.as_str()) {
                continue;
            }
        }
        let field_no = index + 1;
        let common = |subfield_no, code, value| Row {
            record_no,
            control_number,
            leader: &record.leader,
            field_no,
            tag: &field.tag,
            ind1: None,
            ind2: None,
            subfield_no,
            code,
            value,
        };
        if field.is_control() {
            out.push(common(1, None, control_value(field)));
        } else {
            for (at, subfield) in field.subfields.iter().enumerate() {
                let mut row = common(at + 1, Some(subfield.code), subfield.value.as_str());
                row.ind1 = Some(field.ind1);
                row.ind2 = Some(field.ind2);
                out.push(row);
            }
        }
    }
    out
}

fn control_value(field: &Field) -> &str {
    field.control_value.as_deref().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Record {
        let mut record = Record::new("00000nam a2200000 a 4500");
        record.fields.push(Field::control("001", "ocm1"));
        record
            .fields
            .push(Field::data("245", '1', '0').with('a', "Title /").with('c', "Someone."));
        record.fields.push(Field::data("999", ' ', ' '));
        record
    }

    #[test]
    fn a_control_field_is_one_row_with_no_code() {
        let record = record();
        let rows = rows(&record, 1, None);
        assert_eq!(rows[0].tag, "001");
        assert_eq!(rows[0].code, None);
        assert_eq!(rows[0].ind1, None);
        assert_eq!(rows[0].subfield_no, 1);
        assert_eq!(rows[0].value, "ocm1");
        assert_eq!(rows[0].control_number, Some("ocm1"));
    }

    #[test]
    fn a_data_field_is_one_row_per_subfield() {
        let record = record();
        let rows = rows(&record, 7, None);
        assert_eq!(rows.len(), 3, "the empty 999 contributes nothing");
        assert_eq!(rows[1].field_no, 2);
        assert_eq!(rows[1].subfield_no, 1);
        assert_eq!(rows[1].code, Some('a'));
        assert_eq!(rows[2].subfield_no, 2);
        assert_eq!(rows[2].code, Some('c'));
        assert_eq!(rows[2].ind1, Some('1'));
        assert_eq!(rows[2].record_no, 7);
    }

    #[test]
    fn field_numbers_count_the_whole_record_not_the_selection() {
        let record = record();
        let rows = rows(&record, 1, Some(&["245"]));
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.field_no == 2));
    }

    #[test]
    fn a_row_writes_itself_as_one_line() {
        let record = record();
        let rows = rows(&record, 1, None);
        assert_eq!(
            rows[1].to_tsv(),
            "1\tocm1\t00000nam a2200000 a 4500\t2\t245\t1\t0\t1\ta\tTitle /"
        );
        // A control field leaves the indicator and code columns empty.
        assert_eq!(
            rows[0].to_tsv(),
            "1\tocm1\t00000nam a2200000 a 4500\t1\t001\t\t\t1\t\tocm1"
        );
    }

    #[test]
    fn values_with_tabs_stay_on_one_line() {
        let mut record = Record::new("");
        record
            .fields
            .push(Field::data("500", ' ', ' ').with('a', "a\tb\nc"));
        assert!(rows(&record, 1, None)[0].to_tsv().ends_with("a b c"));
    }
}
