//! MARCXML (the Library of Congress slim schema) reading and writing.
//!
//! The reader is a small scanner rather than a general XML parser, and it
//! accepts exactly the shapes the slim schema produces: `record`, `leader`,
//! `controlfield`, `datafield` and `subfield`, with namespace prefixes
//! stripped so `marc:record` and `record` are the same element. Anything
//! else — comments, processing instructions, an SRU or OAI-PMH envelope
//! around the records, a schema location attribute — is skipped, which is
//! what makes a harvested response readable without unwrapping it first.
//!
//! One consequence is worth knowing. OAI-PMH wraps each record in a
//! `record` element of its own, so an OAI response yields the MARC records
//! *and* an empty record for every envelope that held one, plus an empty
//! record for each deleted-record stub, which has no MARC in it at all. An
//! empty record contributes no subfields to anything downstream, which is
//! why the shape is harmless, but a caller counting records should count
//! the ones with fields in them.
//!
//! What it does *not* do is validate. There is no DTD or schema processing,
//! no namespace checking and no entity declaration support beyond the five
//! predefined entities and numeric character references. A file that would
//! fail a validator but carries readable records is read; a file that would
//! pass one but nests its elements differently is not.
//!
//! Values come out NFC-normalized, as everywhere else in this crate, so a
//! record read from MARCXML compares equal to the same record read from
//! ISO 2709.

use crate::record::{Field, MarcError, Record, Result, Subfield};
use crate::unicode;

/// Read every `record` element in `text`.
pub fn parse(text: &str) -> Result<Vec<Record>> {
    let mut records = Vec::new();
    let mut record = Record::default();
    let mut in_record = false;
    let mut datafield: Option<Field> = None;
    // The element whose text is being gathered, its key attribute, and the
    // text so far.
    let mut collecting: Option<(String, String)> = None;
    let mut collected = String::new();

    let bytes = text.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        if bytes[pos] != b'<' {
            let next = find(bytes, pos, b"<").unwrap_or(bytes.len());
            if collecting.is_some() {
                collected.push_str(&text[pos..next]);
            }
            pos = next;
            continue;
        }
        // The three things that look like a tag and are not.
        if text[pos..].starts_with("<!--") {
            pos = find(bytes, pos, b"-->").ok_or_else(|| xml_error("unterminated comment"))? + 3;
            continue;
        }
        if text[pos..].starts_with("<![CDATA[") {
            let end = find(bytes, pos, b"]]>").ok_or_else(|| xml_error("unterminated CDATA"))?;
            if collecting.is_some() {
                // CDATA content is literal: no entities to decode in it.
                collected.push_str(&escape_text(&text[pos + 9..end]));
            }
            pos = end + 3;
            continue;
        }
        if matches!(bytes.get(pos + 1), Some(b'!') | Some(b'?')) {
            pos = find(bytes, pos, b">").ok_or_else(|| xml_error("unterminated declaration"))? + 1;
            continue;
        }

        let end = find(bytes, pos, b">").ok_or_else(|| xml_error("unterminated tag"))?;
        let tag = Tag::parse(&text[pos + 1..end]);
        pos = end + 1;

        if tag.closing {
            match collecting.take() {
                Some((element, key)) if element == tag.name => {
                    let value = unicode::nfc(&decode_entities(&collected));
                    collected.clear();
                    match element.as_str() {
                        "leader" => record.leader = value,
                        "controlfield" if in_record => {
                            record.fields.push(Field::control(key, value));
                        }
                        "subfield" => {
                            if let Some(field) = datafield.as_mut() {
                                field.subfields.push(Subfield {
                                    code: one_char(&key),
                                    value,
                                });
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
                other => collecting = other,
            }
            match tag.name.as_str() {
                "datafield" => {
                    if let (true, Some(field)) = (in_record, datafield.take()) {
                        record.fields.push(field);
                    }
                }
                "record" if in_record => {
                    record.leader = fit_leader(&record.leader);
                    records.push(std::mem::take(&mut record));
                    in_record = false;
                }
                _ => {}
            }
            continue;
        }

        match tag.name.as_str() {
            "record" => {
                record = Record::default();
                in_record = true;
            }
            "leader" if !tag.self_closing => {
                collecting = Some(("leader".to_string(), String::new()));
                collected.clear();
            }
            "controlfield" => {
                let key = tag
                    .attribute("tag")
                    .ok_or_else(|| xml_error("controlfield without a tag attribute"))?;
                if tag.self_closing {
                    if in_record {
                        record.fields.push(Field::control(key, ""));
                    }
                } else {
                    collecting = Some(("controlfield".to_string(), key));
                    collected.clear();
                }
            }
            "datafield" => {
                let key = tag
                    .attribute("tag")
                    .ok_or_else(|| xml_error("datafield without a tag attribute"))?;
                datafield = Some(Field::data(
                    key,
                    tag.attribute("ind1").map_or(' ', |v| one_char(&v)),
                    tag.attribute("ind2").map_or(' ', |v| one_char(&v)),
                ));
            }
            "subfield" => {
                let key = tag
                    .attribute("code")
                    .ok_or_else(|| xml_error("subfield without a code attribute"))?;
                if tag.self_closing {
                    if let Some(field) = datafield.as_mut() {
                        field.subfields.push(Subfield {
                            code: one_char(&key),
                            value: String::new(),
                        });
                    }
                } else {
                    collecting = Some(("subfield".to_string(), key));
                    collected.clear();
                }
            }
            _ => {}
        }
    }
    Ok(records)
}

fn xml_error(why: &str) -> MarcError {
    MarcError::Malformed(format!("marcxml: {why}"))
}

fn find(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|at| from + at)
}

/// The first character of `s`, or a space when it is empty — how the slim
/// schema's one-character attributes behave in practice.
fn one_char(s: &str) -> char {
    s.chars().next().unwrap_or(' ')
}

/// A leader is 24 characters: pad a short one, cut a long one.
fn fit_leader(leader: &str) -> String {
    let mut chars: Vec<char> = leader.chars().collect();
    chars.truncate(24);
    while chars.len() < 24 {
        chars.push(' ');
    }
    chars.into_iter().collect()
}

/// One start or end tag, taken apart.
struct Tag<'a> {
    name: String,
    attributes: &'a str,
    closing: bool,
    self_closing: bool,
}

impl<'a> Tag<'a> {
    fn parse(inner: &'a str) -> Tag<'a> {
        let mut inner = inner.trim();
        let closing = inner.starts_with('/');
        if closing {
            inner = inner[1..].trim_start();
        }
        let self_closing = inner.ends_with('/');
        if self_closing {
            inner = inner[..inner.len() - 1].trim_end();
        }
        let split = inner
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(inner.len());
        let (name, attributes) = inner.split_at(split);
        Tag {
            name: local_name(name).to_string(),
            attributes: attributes.trim_start(),
            closing,
            self_closing,
        }
    }

    /// The value of an attribute, matched on its local name, with entities
    /// decoded and invalid UTF-8 already impossible (the input is `&str`).
    fn attribute(&self, want: &str) -> Option<String> {
        let mut rest = self.attributes;
        while let Some(equals) = rest.find('=') {
            let name = rest[..equals].trim_end();
            let name = name
                .rsplit(|c: char| c.is_ascii_whitespace())
                .next()
                .unwrap_or(name);
            let after = rest[equals + 1..].trim_start();
            let quote = after.chars().next()?;
            if quote != '"' && quote != '\'' {
                return None;
            }
            let close = after[1..].find(quote)? + 1;
            if local_name(name) == want {
                return Some(decode_entities(&after[1..close]));
            }
            rest = &after[close + 1..];
        }
        None
    }
}

/// The part of an element or attribute name after its namespace prefix.
fn local_name(name: &str) -> &str {
    match name.rfind(':') {
        Some(at) => &name[at + 1..],
        None => name,
    }
}

/// Resolve the five predefined entities and numeric character references.
/// An entity this reader does not know is left exactly as it was found:
/// silently dropping it would lose text no one can get back.
fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            return out;
        };
        let entity = &rest[1..end];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ if entity.starts_with('#') => match character_reference(&entity[1..]) {
                Some(c) => out.push(c),
                None => out.push(unicode::REPLACEMENT),
            },
            _ => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn character_reference(digits: &str) -> Option<char> {
    let (radix, digits) = match digits.strip_prefix(['x', 'X']) {
        Some(hex) => (16, hex),
        None => (10, digits),
    };
    // A cap keeps an absurd reference from being an arithmetic problem.
    if digits.is_empty() || digits.len() > 8 {
        return None;
    }
    u32::from_str_radix(digits, radix).ok().and_then(char::from_u32)
}

fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

fn escape_attribute(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// One record as a slim-schema `record` element, without a trailing newline.
pub fn write_record(record: &Record) -> String {
    let mut out = String::from("<record>\n  <leader>");
    out.push_str(&escape_text(&record.leader));
    out.push_str("</leader>\n");
    for field in &record.fields {
        if field.is_control() {
            out.push_str("  <controlfield tag=\"");
            out.push_str(&escape_attribute(&field.tag));
            out.push_str("\">");
            out.push_str(&escape_text(field.control_value.as_deref().unwrap_or("")));
            out.push_str("</controlfield>\n");
        } else {
            out.push_str("  <datafield tag=\"");
            out.push_str(&escape_attribute(&field.tag));
            out.push_str("\" ind1=\"");
            out.push_str(&escape_attribute(&field.ind1.to_string()));
            out.push_str("\" ind2=\"");
            out.push_str(&escape_attribute(&field.ind2.to_string()));
            out.push_str("\">\n");
            for subfield in &field.subfields {
                out.push_str("    <subfield code=\"");
                out.push_str(&escape_attribute(&subfield.code.to_string()));
                out.push_str("\">");
                out.push_str(&escape_text(&subfield.value));
                out.push_str("</subfield>\n");
            }
            out.push_str("  </datafield>\n");
        }
    }
    out.push_str("</record>");
    out
}

/// A whole file: the XML declaration, a slim `collection`, and the records.
pub fn write_collection(records: &[Record]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <collection xmlns=\"http://www.loc.gov/MARC21/slim\">\n",
    );
    for record in records {
        out.push_str(&write_record(record));
        out.push('\n');
    }
    out.push_str("</collection>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = r#"<?xml version="1.0"?>
<collection xmlns="http://www.loc.gov/MARC21/slim">
  <record>
    <leader>00000nam a2200000 a 4500</leader>
    <controlfield tag="001">ocm1</controlfield>
    <datafield tag="245" ind1="1" ind2="0">
      <subfield code="a">A &amp; B /</subfield>
      <subfield code="c">Someone.</subfield>
    </datafield>
  </record>
</collection>"#;

    #[test]
    fn reads_a_slim_collection() {
        let records = parse(ONE).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].control_number(), Some("ocm1"));
        assert_eq!(records[0].subfield("245", 'a'), Some("A & B /"));
        let field = records[0].fields_with_tag("245").next().unwrap();
        assert_eq!((field.ind1, field.ind2), ('1', '0'));
    }

    #[test]
    fn strips_namespace_prefixes() {
        let text = r#"<marc:record xmlns:marc="http://www.loc.gov/MARC21/slim">
            <marc:leader>00000nam</marc:leader>
            <marc:datafield tag="100" ind1="1" ind2=" ">
              <marc:subfield code="a">Name</marc:subfield>
            </marc:datafield>
          </marc:record>"#;
        let records = parse(text).unwrap();
        assert_eq!(records[0].subfield("100", 'a'), Some("Name"));
        assert_eq!(records[0].leader.chars().count(), 24);
    }

    #[test]
    fn skips_an_envelope_around_the_records() {
        let text = format!(
            "<searchRetrieveResponse><numberOfRecords>1</numberOfRecords>\
             <records><record><recordData>{ONE}</recordData></record></records>\
             </searchRetrieveResponse>"
        );
        // The envelope's own <record> elements carry no fields; the inner
        // one does, and closes first.
        let records = parse(&text).unwrap();
        assert!(records.iter().any(|r| r.subfield("245", 'a') == Some("A & B /")));
    }

    #[test]
    fn resolves_entities_and_character_references() {
        let text = r#"<record><datafield tag="245" ind1=" " ind2=" ">
            <subfield code="a">&#x141;&#243;d&#x17A; &lt;x&gt; &quot;q&quot; &apos;a&apos; &unknown;</subfield>
          </datafield></record>"#;
        let records = parse(text).unwrap();
        assert_eq!(
            records[0].subfield("245", 'a'),
            Some("\u{141}\u{f3}d\u{17a} <x> \"q\" 'a' &unknown;")
        );
    }

    #[test]
    fn keeps_cdata_literal() {
        let text = r#"<record><datafield tag="500" ind1=" " ind2=" ">
            <subfield code="a"><![CDATA[a < b & c > d]]></subfield>
          </datafield></record>"#;
        let records = parse(text).unwrap();
        assert_eq!(records[0].subfield("500", 'a'), Some("a < b & c > d"));
    }

    #[test]
    fn skips_comments_and_processing_instructions() {
        let text = "<?xml version=\"1.0\"?><!-- <record>not this</record> -->\
                    <record><controlfield tag=\"001\">x</controlfield></record>";
        let records = parse(text).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].control_number(), Some("x"));
    }

    #[test]
    fn accepts_self_closing_and_empty_elements() {
        let text = r#"<record><controlfield tag="005"/>
            <datafield tag="856" ind1="4" ind2="0"><subfield code="u"/></datafield></record>"#;
        let records = parse(text).unwrap();
        assert_eq!(records[0].control_field("005"), Some(""));
        assert_eq!(records[0].subfield("856", 'u'), Some(""));
    }

    #[test]
    fn defaults_missing_indicators_to_blank() {
        let records = parse(r#"<record><datafield tag="500"><subfield code="a">n</subfield></datafield></record>"#).unwrap();
        let field = records[0].fields_with_tag("500").next().unwrap();
        assert_eq!((field.ind1, field.ind2), (' ', ' '));
    }

    #[test]
    fn refuses_a_field_with_no_tag() {
        assert!(parse("<record><datafield><subfield code=\"a\">x</subfield></datafield></record>").is_err());
        assert!(parse("<record><controlfield>x</controlfield></record>").is_err());
        assert!(parse("<record><datafield tag=\"1\"><subfield>x</subfield></datafield></record>").is_err());
    }

    #[test]
    fn writing_is_the_inverse_of_reading() {
        let records = parse(ONE).unwrap();
        let text = write_collection(&records);
        assert_eq!(parse(&text).unwrap(), records);
        assert!(text.contains("A &amp; B /"));
    }

    #[test]
    fn escapes_what_would_break_the_document() {
        let mut record = Record::new("00000nam a2200000 a 4500");
        record
            .fields
            .push(Field::data("500", '"', '<').with('&', "a < b & \"c\""));
        let text = write_record(&record);
        assert!(text.contains("ind1=\"&quot;\""));
        assert!(text.contains("ind2=\"&lt;\""));
        assert!(text.contains("a &lt; b &amp; \"c\""));
        assert_eq!(parse(&text).unwrap()[0].fields, record.fields);
    }
}
