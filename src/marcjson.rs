//! MARC-in-JSON: the community shape, plus the FOLIO envelopes around it.
//!
//! The shape is one object per record — a `leader` string and a `fields`
//! array — where each field is a **one-member object** keyed by its tag. A
//! control field's value is a string; a data field's is an object with
//! `ind1`, `ind2` and a `subfields` array of one-member objects keyed by
//! subfield code. Everything about a MARC record that is ordered stays
//! ordered because JSON arrays are, and the one-member-object convention is
//! what lets a tag repeat.
//!
//! A file may hold one record object, an array of them, or a sequence of
//! them separated by whitespace or newlines (NDJSON). Each object may
//! additionally sit inside a FOLIO source-record envelope: `parsedRecord`,
//! then `content`, are unwrapped until a `fields` array is in hand. FOLIO
//! sometimes stores that content as a JSON *string* rather than an object;
//! that is unwrapped too, which is one place this reader accepts input the
//! extension's does not.
//!
//! A whole FOLIO response is an envelope of its own: an object carrying
//! none of `fields`, `parsedRecord` or `content`, but a `sourceRecords` or
//! `records` array, is a collection, and its elements are the records.

use crate::json::{self, Reader, Value};
use crate::record::{Field, MarcError, Record, Result, Subfield};
use crate::unicode;

fn error<T>(why: impl Into<String>) -> Result<T> {
    Err(MarcError::Malformed(format!("marcjson: {}", why.into())))
}

/// Read every record in `text`.
pub fn parse(text: &str) -> Result<Vec<Record>> {
    let mut reader = Reader::new(text);
    let mut records = Vec::new();
    let mut saw_a_value = false;
    while let Some(value) = reader.next_value() {
        let value = match value {
            Ok(value) => value,
            Err(err) => return error(format!("malformed JSON: {err}")),
        };
        saw_a_value = true;
        match value {
            Value::Array(items) => {
                for item in items {
                    if item.as_object().is_none() {
                        return error("array element is not an object");
                    }
                    records.push(parse_record(&item)?);
                }
            }
            Value::Object(_) => match collection(&value) {
                Some(items) => {
                    for item in items {
                        if item.as_object().is_none() {
                            return error("collection element is not an object");
                        }
                        records.push(parse_record(item)?);
                    }
                }
                None => records.push(parse_record(&value)?),
            },
            _ => return error("top-level value is neither an object nor an array"),
        }
    }
    if !saw_a_value {
        return error("empty input");
    }
    Ok(records)
}

/// The records of a FOLIO collection response, if that is what this is.
///
/// Only an object carrying none of the record-shaped keys can be one; an
/// object that already has `fields` is a record whatever else it holds.
fn collection(value: &Value) -> Option<&[Value]> {
    if value.get("fields").is_some()
        || value.get("parsedRecord").is_some()
        || value.get("content").is_some()
    {
        return None;
    }
    ["sourceRecords", "records"]
        .into_iter()
        .find_map(|name| value.get(name).and_then(Value::as_array))
}

/// Unwrap any envelope and read the record inside it.
pub fn parse_record(value: &Value) -> Result<Record> {
    let unwrapped;
    let mut current = value;
    // At most two envelopes deep, and only while there is no `fields` yet.
    for name in ["parsedRecord", "content"] {
        if current.get("fields").is_some() {
            break;
        }
        match current.get(name) {
            Some(Value::Object(_)) => current = current.get(name).unwrap(),
            Some(Value::String(text)) => {
                // FOLIO may keep the record as a JSON string.
                match json::parse_one(text) {
                    Ok(parsed) => {
                        unwrapped = parsed;
                        current = &unwrapped;
                        break;
                    }
                    Err(err) => return error(format!("{name} is not JSON: {err}")),
                }
            }
            _ => {}
        }
    }

    let leader = current
        .get("leader")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut chars: Vec<char> = leader.chars().collect();
    chars.truncate(24);
    while chars.len() < 24 {
        chars.push(' ');
    }
    let mut record = Record::new(chars.into_iter().collect::<String>());

    let Some(fields) = current.get("fields").and_then(Value::as_array) else {
        return error("record has no \"fields\" array");
    };
    for entry in fields {
        let Some(members) = entry.as_object() else {
            return error("field entry is not an object");
        };
        if members.len() != 1 {
            return error("field entry is not a one-member object");
        }
        let (tag, content) = &members[0];
        let control_tag = tag.as_str() < "010";
        match content {
            Value::String(text) => {
                if !control_tag {
                    return error(format!(
                        "field {tag} carries a string but is not a control tag"
                    ));
                }
                record.fields.push(Field::control(tag, unicode::nfc(text)));
            }
            Value::Object(_) => {
                if control_tag {
                    return error(format!("control field {tag} carries an object, not a string"));
                }
                record.fields.push(parse_data_field(tag, content)?);
            }
            _ => return error(format!("field {tag} is neither a string nor an object")),
        }
    }
    Ok(record)
}

fn parse_data_field(tag: &str, content: &Value) -> Result<Field> {
    let indicator = |name: &str| -> Result<char> {
        match content.get(name) {
            None | Some(Value::Null) => Ok(' '),
            Some(Value::String(text)) => Ok(text.chars().next().unwrap_or(' ')),
            Some(_) => error(format!("{tag}.{name} is not a string")),
        }
    };
    let mut field = Field::data(tag, indicator("ind1")?, indicator("ind2")?);
    match content.get("subfields") {
        None | Some(Value::Null) => return Ok(field),
        Some(Value::Array(entries)) => {
            for entry in entries {
                let Some(members) = entry.as_object() else {
                    return error(format!("subfield entry in {tag} is not an object"));
                };
                if members.len() != 1 {
                    return error(format!("subfield entry in {tag} is not a one-member object"));
                }
                let (code, value) = &members[0];
                let Some(text) = value.as_str() else {
                    return error(format!("subfield value in {tag} is not a string"));
                };
                field.subfields.push(Subfield {
                    code: code.chars().next().unwrap_or(' '),
                    value: unicode::nfc(text),
                });
            }
        }
        Some(_) => return error(format!("{tag}.subfields is not an array")),
    }
    Ok(field)
}

/// One record as a compact community-shape object.
pub fn write_record(record: &Record) -> String {
    let mut out = String::from("{\"leader\":");
    json::write_string(&record.leader, &mut out);
    out.push_str(",\"fields\":[");
    for (at, field) in record.fields.iter().enumerate() {
        if at > 0 {
            out.push(',');
        }
        out.push('{');
        json::write_string(&field.tag, &mut out);
        out.push(':');
        if field.is_control() {
            json::write_string(field.control_value.as_deref().unwrap_or(""), &mut out);
        } else {
            out.push_str("{\"ind1\":");
            json::write_string(&field.ind1.to_string(), &mut out);
            out.push_str(",\"ind2\":");
            json::write_string(&field.ind2.to_string(), &mut out);
            out.push_str(",\"subfields\":[");
            for (at, subfield) in field.subfields.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                out.push('{');
                json::write_string(&subfield.code.to_string(), &mut out);
                out.push(':');
                json::write_string(&subfield.value, &mut out);
                out.push('}');
            }
            out.push_str("]}");
        }
        out.push('}');
    }
    out.push_str("]}");
    out
}

/// A whole file as a JSON array of records, one per line.
pub fn write_collection(records: &[Record]) -> String {
    let mut out = String::from("[\n");
    for (at, record) in records.iter().enumerate() {
        out.push_str(&write_record(record));
        if at + 1 < records.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("]\n");
    out
}

/// A whole file as newline-delimited JSON, one record per line.
pub fn write_ndjson(records: &[Record]) -> String {
    let mut out = String::new();
    for record in records {
        out.push_str(&write_record(record));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = r#"{"leader":"00000nam a2200000 a 4500",
        "fields":[{"001":"ocm1"},
                  {"245":{"ind1":"1","ind2":"0","subfields":[{"a":"Title /"},{"c":"Someone."}]}}]}"#;

    #[test]
    fn reads_one_record() {
        let records = parse(ONE).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].control_number(), Some("ocm1"));
        assert_eq!(records[0].subfield("245", 'c'), Some("Someone."));
        assert_eq!(records[0].leader.chars().count(), 24);
    }

    #[test]
    fn reads_an_array_and_a_newline_delimited_sequence() {
        assert_eq!(parse(&format!("[{ONE},{ONE}]")).unwrap().len(), 2);
        assert_eq!(parse(&format!("{ONE}\n{ONE}\n")).unwrap().len(), 2);
    }

    #[test]
    fn unwraps_folio_envelopes() {
        let wrapped = format!(r#"{{"id":"x","parsedRecord":{{"content":{ONE}}}}}"#);
        assert_eq!(parse(&wrapped).unwrap()[0].control_number(), Some("ocm1"));
        let content_only = format!(r#"{{"content":{ONE}}}"#);
        assert_eq!(parse(&content_only).unwrap()[0].control_number(), Some("ocm1"));
    }

    #[test]
    fn unwraps_content_kept_as_a_string() {
        let mut escaped = String::new();
        json::write_string(ONE, &mut escaped);
        let wrapped = format!(r#"{{"parsedRecord":{{"content":{escaped}}}}}"#);
        assert_eq!(parse(&wrapped).unwrap()[0].control_number(), Some("ocm1"));
    }

    #[test]
    fn keeps_repeated_tags_and_subfield_order() {
        let text = r#"{"leader":"","fields":[
            {"650":{"ind1":" ","ind2":"0","subfields":[{"a":"A"},{"z":"B"},{"z":"C"}]}},
            {"650":{"ind1":" ","ind2":"0","subfields":[{"a":"D"}]}}]}"#;
        let record = &parse(text).unwrap()[0];
        assert_eq!(record.fields_with_tag("650").count(), 2);
        let codes: Vec<char> = record.fields[0].subfields.iter().map(|s| s.code).collect();
        assert_eq!(codes, ['a', 'z', 'z']);
    }

    #[test]
    fn defaults_missing_indicators_and_subfields() {
        let text = r#"{"leader":"","fields":[{"500":{}}]}"#;
        let field = &parse(text).unwrap()[0].fields[0];
        assert_eq!((field.ind1, field.ind2), (' ', ' '));
        assert!(field.subfields.is_empty());
    }

    #[test]
    fn unwraps_a_folio_collection_response() {
        let collection = format!(
            r#"{{"sourceRecords":[{{"parsedRecord":{{"content":{ONE}}}}},
                                  {{"parsedRecord":{{"content":{ONE}}}}}],
                 "totalRecords":2}}"#
        );
        assert_eq!(parse(&collection).unwrap().len(), 2);
        let other = format!(r#"{{"records":[{ONE}],"totalRecords":1}}"#);
        assert_eq!(parse(&other).unwrap().len(), 1);
    }

    #[test]
    fn a_record_with_a_records_field_is_still_a_record() {
        // "fields" wins: an object that is a record is not a collection,
        // whatever else it happens to carry.
        let text = r#"{"records":[1,2],"leader":"","fields":[{"001":"x"}]}"#;
        let records = parse(text).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].control_number(), Some("x"));
    }

    #[test]
    fn refuses_shapes_that_are_not_marc_in_json() {
        assert!(parse("").is_err());
        assert!(parse("42").is_err());
        assert!(parse("{}").is_err());
        assert!(parse(r#"{"fields":[{"001":{"ind1":" "}}]}"#).is_err());
        assert!(parse(r#"{"fields":[{"245":"a string"}]}"#).is_err());
        assert!(parse(r#"{"fields":[{"a":1,"b":2}]}"#).is_err());
        assert!(parse(r#"{"fields":[{"245":{"subfields":[{"a":1}]}}]}"#).is_err());
        assert!(parse("{\"fields\":[").is_err());
    }

    #[test]
    fn writing_is_the_inverse_of_reading() {
        let records = parse(ONE).unwrap();
        assert_eq!(parse(&write_record(&records[0])).unwrap(), records);
        assert_eq!(parse(&write_collection(&records)).unwrap(), records);
        assert_eq!(parse(&write_ndjson(&records)).unwrap(), records);
    }

    #[test]
    fn writes_the_compact_community_shape() {
        let records = parse(ONE).unwrap();
        assert!(write_record(&records[0]).starts_with(
            "{\"leader\":\"00000nam a2200000 a 4500\",\"fields\":[{\"001\":\"ocm1\"},"
        ));
    }
}
