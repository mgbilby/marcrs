//! A small JSON reader and string writer, enough for MARC-in-JSON.
//!
//! The crate has no required dependencies, so this is here rather than pulled in.
//! It is deliberately minimal and has one property a general-purpose JSON
//! library usually does not: **object members keep their order**. MARC-in-
//! JSON encodes a field as a one-member object and a subfield as another,
//! and the order of the subfields inside a field is part of the record. A
//! parser that stored members in a hash map would quietly reorder them.
//!
//! Numbers are parsed but never used by the MARC readers, which want
//! strings; they are kept so that an envelope carrying, say, a record count
//! parses instead of failing.

use std::fmt::Write as _;

/// One JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    /// Members in the order they were written.
    Object(Vec<(String, Value)>),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, Value)]> {
        match self {
            Value::Object(members) => Some(members),
            _ => None,
        }
    }

    /// The first member with this name, if the value is an object.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.as_object()?
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }
}

/// What went wrong, and how far in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub message: String,
    pub offset: usize,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at byte {}", self.message, self.offset)
    }
}

/// A reader over one text, which may hold several values in sequence.
///
/// MARC-in-JSON files come as a single object, an array of them, or one
/// object per line, so the reader hands back one value at a time and lets
/// the caller decide what a second one means.
pub struct Reader<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(text: &'a str) -> Reader<'a> {
        Reader { text, pos: 0 }
    }

    /// How far the reader has got, in bytes.
    pub fn offset(&self) -> usize {
        self.pos
    }

    /// The next value, or `None` at the end of the text.
    pub fn next_value(&mut self) -> Option<Result<Value, Error>> {
        self.skip_whitespace();
        if self.pos >= self.text.len() {
            return None;
        }
        Some(self.value())
    }

    fn error<T>(&self, message: &str) -> Result<T, Error> {
        Err(Error {
            message: message.to_string(),
            offset: self.pos,
        })
    }

    fn skip_whitespace(&mut self) {
        while let Some(c) = self.peek() {
            if c == ' ' || c == '\t' || c == '\n' || c == '\r' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<char> {
        self.text[self.pos..].chars().next()
    }

    fn eat(&mut self, want: &str) -> bool {
        if self.text[self.pos..].starts_with(want) {
            self.pos += want.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self) -> Result<Value, Error> {
        self.skip_whitespace();
        match self.peek() {
            Some('{') => self.object(),
            Some('[') => self.array(),
            Some('"') => Ok(Value::String(self.string()?)),
            Some('t') if self.eat("true") => Ok(Value::Bool(true)),
            Some('f') if self.eat("false") => Ok(Value::Bool(false)),
            Some('n') if self.eat("null") => Ok(Value::Null),
            Some(c) if c == '-' || c.is_ascii_digit() => self.number(),
            Some(_) => self.error("unexpected character"),
            None => self.error("unexpected end of input"),
        }
    }

    fn object(&mut self) -> Result<Value, Error> {
        self.pos += 1; // '{'
        let mut members = Vec::new();
        self.skip_whitespace();
        if self.eat("}") {
            return Ok(Value::Object(members));
        }
        loop {
            self.skip_whitespace();
            if self.peek() != Some('"') {
                return self.error("expected a member name");
            }
            let name = self.string()?;
            self.skip_whitespace();
            if !self.eat(":") {
                return self.error("expected ':' after a member name");
            }
            let value = self.value()?;
            members.push((name, value));
            self.skip_whitespace();
            if self.eat(",") {
                continue;
            }
            if self.eat("}") {
                return Ok(Value::Object(members));
            }
            return self.error("expected ',' or '}'");
        }
    }

    fn array(&mut self) -> Result<Value, Error> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.eat("]") {
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.skip_whitespace();
            if self.eat(",") {
                continue;
            }
            if self.eat("]") {
                return Ok(Value::Array(items));
            }
            return self.error("expected ',' or ']'");
        }
    }

    fn string(&mut self) -> Result<String, Error> {
        self.pos += 1; // '"'
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return self.error("unterminated string");
            };
            self.pos += c.len_utf8();
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let Some(escape) = self.peek() else {
                        return self.error("unterminated escape");
                    };
                    self.pos += escape.len_utf8();
                    match escape {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => out.push(self.unicode_escape()?),
                        _ => return self.error("unknown escape"),
                    }
                }
                _ => out.push(c),
            }
        }
    }

    /// A `\uXXXX` escape, joining a surrogate pair when one follows.
    fn unicode_escape(&mut self) -> Result<char, Error> {
        let first = self.hex4()?;
        if (0xD800..0xDC00).contains(&first) {
            if self.text[self.pos..].starts_with("\\u") {
                let mark = self.pos;
                self.pos += 2;
                let second = self.hex4()?;
                if (0xDC00..0xE000).contains(&second) {
                    let cp = 0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00);
                    return char::from_u32(cp).ok_or_else(|| Error {
                        message: "invalid surrogate pair".to_string(),
                        offset: self.pos,
                    });
                }
                self.pos = mark; // not a pair after all
            }
            // A lone surrogate is not a character; keep the text readable.
            return Ok(char::REPLACEMENT_CHARACTER);
        }
        if (0xDC00..0xE000).contains(&first) {
            return Ok(char::REPLACEMENT_CHARACTER);
        }
        char::from_u32(first).ok_or_else(|| Error {
            message: "invalid character escape".to_string(),
            offset: self.pos,
        })
    }

    fn hex4(&mut self) -> Result<u32, Error> {
        if self.pos + 4 > self.text.len() {
            return self.error("truncated \\u escape");
        }
        let digits = &self.text[self.pos..self.pos + 4];
        match u32::from_str_radix(digits, 16) {
            Ok(value) => {
                self.pos += 4;
                Ok(value)
            }
            Err(_) => self.error("bad \\u escape"),
        }
    }

    fn number(&mut self) -> Result<Value, Error> {
        let start = self.pos;
        self.eat("-");
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_digit() || c == '.' || c == 'e' || c == 'E' || c == '+' || c == '-')
        {
            self.pos += 1;
        }
        match self.text[start..self.pos].parse::<f64>() {
            Ok(value) => Ok(Value::Number(value)),
            Err(_) => self.error("bad number"),
        }
    }
}

/// Parse a text holding exactly one value.
pub fn parse_one(text: &str) -> Result<Value, Error> {
    let mut reader = Reader::new(text);
    let Some(value) = reader.next_value() else {
        return Err(Error {
            message: "empty input".to_string(),
            offset: 0,
        });
    };
    let value = value?;
    if reader.next_value().is_some() {
        return Err(Error {
            message: "trailing data after the value".to_string(),
            offset: reader.offset(),
        });
    }
    Ok(value)
}

/// Write `s` as a JSON string, quotes included.
///
/// Non-ASCII characters are written as themselves: the output is UTF-8, and
/// a catalog record full of `\u` escapes is unreadable for no gain.
pub fn write_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_shapes_marc_in_json_uses() {
        let value = parse_one(r#"{"leader":"x","fields":[{"001":"y"}]}"#).unwrap();
        assert_eq!(value.get("leader").and_then(Value::as_str), Some("x"));
        let fields = value.get("fields").and_then(Value::as_array).unwrap();
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].get("001").and_then(Value::as_str), Some("y"));
    }

    #[test]
    fn keeps_member_order() {
        let value = parse_one(r#"{"z":1,"a":2,"m":3}"#).unwrap();
        let names: Vec<&str> = value
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(names, ["z", "a", "m"]);
    }

    #[test]
    fn reads_escapes_and_surrogate_pairs() {
        let value = parse_one(r#""a\"b\\c\/d\n\tA😀""#).unwrap();
        assert_eq!(value.as_str(), Some("a\"b\\c/d\n\tA\u{1f600}"));
        // A lone surrogate becomes a replacement character rather than an error.
        assert_eq!(parse_one(r#""\uD800""#).unwrap().as_str(), Some("\u{fffd}"));
    }

    #[test]
    fn reads_a_sequence_of_values() {
        let mut reader = Reader::new("{\"a\":1}\n{\"a\":2}\n");
        let mut seen = 0;
        while let Some(value) = reader.next_value() {
            value.unwrap();
            seen += 1;
        }
        assert_eq!(seen, 2);
    }

    #[test]
    fn reports_where_it_gave_up() {
        let err = parse_one("{\"a\":}").unwrap_err();
        assert_eq!(err.offset, 5);
        assert!(parse_one("").is_err());
        assert!(parse_one("{} {}").is_err());
    }

    #[test]
    fn writes_strings_a_reader_can_read_back() {
        let mut out = String::new();
        write_string("a\"b\\c\nd\u{1}e \u{141}", &mut out);
        assert_eq!(out, "\"a\\\"b\\\\c\\nd\\u0001e \u{141}\"");
        assert_eq!(parse_one(&out).unwrap().as_str(), Some("a\"b\\c\nd\u{1}e \u{141}"));
    }
}
