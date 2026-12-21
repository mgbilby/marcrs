//! The record model: a leader and a list of fields, each either a control
//! field carrying one value or a data field carrying two indicators and a
//! list of subfields.
//!
//! Every format in this crate reads into this model and writes out of it,
//! so a round trip through ISO 2709, MARCXML, MARC-in-JSON or breaker text
//! is a matter of pairing one reader with one writer.
//!
//! Deliberately loose about what a record may contain.  Real catalog files
//! carry fields with no subfields, indicators that are not blank or a
//! digit, tags that are not three digits, and leaders shorter than 24
//! characters.  Rejecting them belongs to validation, not to the model: a
//! reader that cannot represent a damaged record cannot report on one
//! either.

use std::fmt;

/// One subfield: a single-character code and its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subfield {
    pub code: char,
    pub value: String,
}

impl Subfield {
    pub fn new(code: char, value: impl Into<String>) -> Self {
        Subfield {
            code,
            value: value.into(),
        }
    }
}

/// One field.  `control_value` is `Some` exactly for control fields; a data
/// field carries indicators and subfields instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub tag: String,
    pub ind1: char,
    pub ind2: char,
    pub subfields: Vec<Subfield>,
    pub control_value: Option<String>,
}

impl Field {
    /// A control field with `tag` and `value`.
    pub fn control(tag: impl Into<String>, value: impl Into<String>) -> Self {
        Field {
            tag: tag.into(),
            ind1: ' ',
            ind2: ' ',
            subfields: Vec::new(),
            control_value: Some(value.into()),
        }
    }

    /// A data field with `tag`, two indicators and no subfields yet.
    pub fn data(tag: impl Into<String>, ind1: char, ind2: char) -> Self {
        Field {
            tag: tag.into(),
            ind1,
            ind2,
            subfields: Vec::new(),
            control_value: None,
        }
    }

    /// Whether this field is a control field.
    ///
    /// The test is the tag's own value, not how the field was built:
    /// anything ordering before `"010"` is a control tag.  That is the rule
    /// MARC 21 states and the one every format in this crate applies, so a
    /// `001` read from MARCXML and a `001` read from ISO 2709 are the same
    /// field.
    pub fn is_control(&self) -> bool {
        self.tag.as_str() < "010"
    }

    /// Append a subfield and return `self`, for building fields inline.
    pub fn with(mut self, code: char, value: impl Into<String>) -> Self {
        self.subfields.push(Subfield::new(code, value));
        self
    }

    /// The first value carried by subfield `code`.
    pub fn subfield(&self, code: char) -> Option<&str> {
        self.subfields
            .iter()
            .find(|sf| sf.code == code)
            .map(|sf| sf.value.as_str())
    }

    /// Every value carried by subfield `code`, in field order.
    pub fn subfield_values(&self, code: char) -> impl Iterator<Item = &str> {
        self.subfields
            .iter()
            .filter(move |sf| sf.code == code)
            .map(|sf| sf.value.as_str())
    }

    /// The first subfield carrying `code`, mutably, for editing in place.
    pub fn subfield_mut(&mut self, code: char) -> Option<&mut Subfield> {
        self.subfields.iter_mut().find(|sf| sf.code == code)
    }

    /// Set subfield `code` to `value`: the first occurrence is replaced in
    /// place and any later occurrence removed, so the field ends with
    /// exactly one.  Returns whether the subfield already existed.
    pub fn set_subfield(&mut self, code: char, value: impl Into<String>) -> bool {
        let value = value.into();
        let mut found = false;
        let mut keep: Vec<Subfield> = Vec::with_capacity(self.subfields.len() + 1);
        for subfield in std::mem::take(&mut self.subfields) {
            if subfield.code == code {
                if !found {
                    keep.push(Subfield::new(code, value.clone()));
                    found = true;
                }
            } else {
                keep.push(subfield);
            }
        }
        if !found {
            keep.push(Subfield::new(code, value));
        }
        self.subfields = keep;
        found
    }

    /// Append a subfield and return whether the field is a data field.  A
    /// control field is left untouched: its value is not a subfield.
    pub fn add_subfield(&mut self, code: char, value: impl Into<String>) -> bool {
        if self.is_control() {
            return false;
        }
        self.subfields.push(Subfield::new(code, value));
        true
    }

    /// Remove every subfield carrying `code`, returning how many went.
    pub fn remove_subfield(&mut self, code: char) -> usize {
        let before = self.subfields.len();
        self.subfields.retain(|sf| sf.code != code);
        before - self.subfields.len()
    }

    /// Set the two indicators of a data field.
    pub fn set_indicators(&mut self, ind1: char, ind2: char) {
        self.ind1 = ind1;
        self.ind2 = ind2;
    }
}

/// A whole record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub leader: String,
    pub fields: Vec<Field>,
}

/// The leader a record gets when a format supplies none (breaker text and
/// Aleph sequential both allow it): a minimal bibliographic leader whose
/// length and base address are rewritten on the way out anyway.
pub const DEFAULT_LEADER: &str = "00000nam a2200000 a 4500";

impl Record {
    pub fn new(leader: impl Into<String>) -> Self {
        Record {
            leader: leader.into(),
            fields: Vec::new(),
        }
    }

    /// The 001 value, the record's own control number.
    pub fn control_number(&self) -> Option<&str> {
        self.control_field("001")
    }

    /// The value of the first control field carrying `tag`.
    pub fn control_field(&self, tag: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|f| f.tag == tag && f.is_control())
            .and_then(|f| f.control_value.as_deref())
    }

    /// Every field carrying `tag`, in record order.
    pub fn fields_with_tag<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a Field> {
        self.fields.iter().filter(move |f| f.tag == tag)
    }

    /// The first value of `tag $code`.
    pub fn subfield<'a>(&'a self, tag: &str, code: char) -> Option<&'a str> {
        self.fields
            .iter()
            .filter(move |f| f.tag == tag)
            .filter(|f| !f.is_control())
            .find_map(|f| f.subfield(code))
    }

    /// Every value of `tag $code`, in record order.
    pub fn subfields<'a>(&'a self, tag: &'a str, code: char) -> impl Iterator<Item = &'a str> {
        self.fields_with_tag(tag)
            .filter(|f| !f.is_control())
            .flat_map(move |f| f.subfield_values(code))
    }

    /// The leader character at 0-based `pos`, counted in characters.
    pub fn leader_pos(&self, pos: usize) -> Option<char> {
        self.leader.chars().nth(pos)
    }

    /// Leader/06, the type-of-record code.
    pub fn record_type(&self) -> Option<char> {
        self.leader_pos(6)
    }

    /// Leader/07, the bibliographic-level code.
    pub fn bib_level(&self) -> Option<char> {
        self.leader_pos(7)
    }

    /// The MARC 21 format the record is in, from Leader/06.
    pub fn format(&self) -> Format {
        Format::from_leader_06(self.record_type())
    }

    /// The character encoding Leader/09 declares.
    pub fn declared_encoding(&self) -> DeclaredEncoding {
        match self.leader_pos(9) {
            Some('a') => DeclaredEncoding::Utf8,
            _ => DeclaredEncoding::Marc8,
        }
    }

    /// The first field tagged `tag`, mutably, for editing in place.
    pub fn field_mut(&mut self, tag: &str) -> Option<&mut Field> {
        self.fields.iter_mut().find(|f| f.tag == tag)
    }

    /// Every field tagged `tag`, mutably, in record order.
    pub fn fields_with_tag_mut<'a>(
        &'a mut self,
        tag: &'a str,
    ) -> impl Iterator<Item = &'a mut Field> + 'a {
        self.fields.iter_mut().filter(move |f| f.tag == tag)
    }

    /// Append a field and return `self`, for building a record inline.
    pub fn with_field(mut self, field: Field) -> Self {
        self.fields.push(field);
        self
    }

    /// Append a field in place.  Field order is the record's order, so a
    /// caller that cares about MARC's tag ordering inserts rather than
    /// appends — see [`Record::insert_field`].
    pub fn add_field(&mut self, field: Field) {
        self.fields.push(field);
    }

    /// Insert a field so the record stays ordered by tag, after any existing
    /// field carrying the same tag.  Returns the index it landed at.
    pub fn insert_field(&mut self, field: Field) -> usize {
        let at = self
            .fields
            .iter()
            .rposition(|f| f.tag.as_str() <= field.tag.as_str())
            .map(|i| i + 1)
            .unwrap_or(0);
        self.fields.insert(at, field);
        at
    }

    /// Remove every field tagged `tag`, returning how many were removed.
    pub fn remove_fields(&mut self, tag: &str) -> usize {
        let before = self.fields.len();
        self.fields.retain(|f| f.tag != tag);
        before - self.fields.len()
    }

    /// Replace the value of a control field, inserting the field if it is
    /// absent.  Returns whether the field already existed.
    pub fn set_control_field(&mut self, tag: &str, value: impl Into<String>) -> bool {
        let value = value.into();
        match self.field_mut(tag) {
            Some(field) => {
                field.control_value = Some(value);
                field.subfields.clear();
                true
            }
            None => {
                self.add_field(Field::control(tag, value));
                false
            }
        }
    }
}

/// The MARC 21 format a record is in, as Leader/06 names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Authority,
    Bibliographic,
    Classification,
    Community,
    Holdings,
}

impl Format {
    /// The format Leader/06 selects.  Anything unrecognised reads as
    /// bibliographic, which is what the code space's unassigned values are
    /// reserved for and what the overwhelming majority of records are.
    pub fn from_leader_06(code: Option<char>) -> Format {
        match code {
            Some('z') => Format::Authority,
            Some('u') | Some('v') | Some('x') | Some('y') => Format::Holdings,
            Some('q') => Format::Community,
            Some('w') => Format::Classification,
            _ => Format::Bibliographic,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Format::Authority => "authority",
            Format::Bibliographic => "bibliographic",
            Format::Classification => "classification",
            Format::Community => "community",
            Format::Holdings => "holdings",
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What Leader/09 says the record's data is encoded in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclaredEncoding {
    Marc8,
    Utf8,
}

impl DeclaredEncoding {
    pub fn as_str(self) -> &'static str {
        match self {
            DeclaredEncoding::Marc8 => "marc8",
            DeclaredEncoding::Utf8 => "utf8",
        }
    }
}

impl fmt::Display for DeclaredEncoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Anything a reader can refuse a record for.
///
/// One variant per reason rather than one string, so a caller counting
/// damaged records can tell a truncated file from a lying directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarcError {
    /// A record shorter than the 24-byte leader.
    ShortRecord { len: usize },
    /// The directory has no terminator, so its length is unknowable.
    NoDirectoryTerminator,
    /// A directory whose length is not a whole number of 12-byte entries.
    RaggedDirectory { len: usize },
    /// A directory entry whose length or offset is not decimal digits.
    NonNumericDirectoryEntry { tag: String },
    /// A field the directory places past the end of the record.
    FieldOutOfRange { tag: String },
    /// A data field with no room for its two indicators.
    ShortDataField { tag: String },
    /// Anything a text or JSON format refuses, with its own explanation.
    Malformed(String),
}

impl fmt::Display for MarcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MarcError::ShortRecord { len } => {
                write!(f, "record is {len} bytes, shorter than the 24-byte leader")
            }
            MarcError::NoDirectoryTerminator => f.write_str("no directory terminator"),
            MarcError::RaggedDirectory { len } => {
                write!(f, "directory length {len} is not a multiple of 12")
            }
            MarcError::NonNumericDirectoryEntry { tag } => {
                write!(f, "non-numeric directory entry for tag {tag}")
            }
            MarcError::FieldOutOfRange { tag } => {
                write!(f, "field {tag} extends past the end of the record")
            }
            MarcError::ShortDataField { tag } => {
                write!(f, "data field {tag} is shorter than its indicators")
            }
            MarcError::Malformed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for MarcError {}

/// Result type every reader in this crate returns.
pub type Result<T> = std::result::Result<T, MarcError>;

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Record {
        let mut rec = Record::new("00123nam a2200073 a 4500");
        rec.fields.push(Field::control("001", "ocm12345"));
        rec.fields.push(Field::control("008", "800101s1979    nyu           000 0 eng d"));
        rec.fields
            .push(Field::data("245", '1', '0').with('a', "A title /").with('c', "by Someone."));
        rec.fields.push(Field::data("650", ' ', '0').with('a', "Cataloging."));
        rec.fields.push(Field::data("650", ' ', '0').with('a', "Metadata."));
        rec
    }

    #[test]
    fn control_ness_follows_the_tag() {
        assert!(Field::control("001", "x").is_control());
        assert!(Field::data("009", ' ', ' ').is_control());
        assert!(!Field::data("010", ' ', ' ').is_control());
        assert!(!Field::control("245", "x").is_control());
    }

    #[test]
    fn finds_fields_and_subfields() {
        let rec = sample();
        assert_eq!(rec.control_number(), Some("ocm12345"));
        assert_eq!(rec.subfield("245", 'a'), Some("A title /"));
        assert_eq!(rec.subfield("245", 'z'), None);
        assert_eq!(
            rec.subfields("650", 'a').collect::<Vec<_>>(),
            ["Cataloging.", "Metadata."]
        );
        assert_eq!(rec.fields_with_tag("650").count(), 2);
    }

    #[test]
    fn reads_the_leader() {
        let rec = sample();
        assert_eq!(rec.record_type(), Some('a'));
        assert_eq!(rec.bib_level(), Some('m'));
        assert_eq!(rec.format(), Format::Bibliographic);
        assert_eq!(rec.declared_encoding(), DeclaredEncoding::Utf8);
        assert_eq!(rec.leader_pos(99), None);
    }

    #[test]
    fn maps_leader_06_to_a_format() {
        assert_eq!(Format::from_leader_06(Some('z')), Format::Authority);
        assert_eq!(Format::from_leader_06(Some('u')), Format::Holdings);
        assert_eq!(Format::from_leader_06(Some('q')), Format::Community);
        assert_eq!(Format::from_leader_06(Some('w')), Format::Classification);
        assert_eq!(Format::from_leader_06(None), Format::Bibliographic);
    }
}
