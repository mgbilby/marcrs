//! UNIMARC: the semantics the ISO 2709 structure does not carry.
//!
//! A UNIMARC record *is* an ISO 2709 record, so [`crate::iso2709`] already
//! reads one: leaders, directories, tags, indicators and subfields parse the
//! same way. What differs is what the tags and positions *mean*, and there
//! are three differences that bite a caller who treats a UNIMARC file as
//! MARC 21:
//!
//! 1. **The title is 200$a, not 245$a.** The main author is 700$a, with
//!    701$a and 702$a for alternative and secondary responsibility.
//!    Publication is 210 (or 214 in recent revisions), the physical
//!    description 215, series 225.
//! 2. **The character set is declared in 100$a/26-29, not in Leader/09.**
//!    UNIMARC leaves Leader/09 undefined, so an auto-detecting reader takes
//!    a UTF-8 record for MARC-8 and mangles every non-ASCII character
//!    without erroring. [`read_records`] and [`Unimarc::declared_charsets`]
//!    handle that; this is the one place where being UNIMARC-aware changes
//!    the *bytes*, not just the labels.
//! 3. **There is no MARC-8.** Pre-Unicode UNIMARC is ISO 5426, whose
//!    diacritic bytes are not ANSEL's. No ISO 5426 conversion is provided:
//!    see "What is not here" below.
//!
//! Derived from the IFLA **UNIMARC/B** manual, 2024 consolidated edition
//! (version 1.1.0), field by field — not from another implementation. Only
//! the field semantics a reader needs are interpreted; UNIMARC/A (authority)
//! numbering is not, and the manual itself is the reference for anything
//! this module does not name.
//!
//! # What is not here
//!
//! - **ISO 5426 decoding.** A pre-Unicode UNIMARC file needs an external
//!   conversion (`yaz-iconv -f ISO5426 -t UTF8`) before ingest. ASCII-only
//!   legacy records read correctly either way.
//! - **UNIMARC/A authority records** and the 4XX/5XX linking machinery.
//! - **Avram or manual rulepack validation.** [`Unimarc::check`] covers what
//!   the record itself can show.

use std::fmt;

use crate::iso2709::{self, Encoding};
use crate::record::{Record, Result};
use crate::validate::{Issue, Severity};

/// A character set UNIMARC's 100$a declares, by the manual's two-digit code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Charset {
    /// `01` — ISO 646, i.e. ASCII.
    Iso646,
    /// `02` — GOST 13052-67, basic Cyrillic.
    Gost13052,
    /// `03` — ISO 5426, extended Latin. Declared, never decoded here.
    Iso5426,
    /// `04` — ISO 5427, extended Cyrillic.
    Iso5427,
    /// `05` — ISO 5428, Greek.
    Iso5428,
    /// `50` — ISO 10646, i.e. UTF-8.
    Iso10646,
    /// A code the manual does not define, kept verbatim so a report can show it.
    Other(String),
}

impl Charset {
    /// The charset a two-character code denotes.
    pub fn from_code(code: &str) -> Charset {
        match code {
            "01" => Charset::Iso646,
            "02" => Charset::Gost13052,
            "03" => Charset::Iso5426,
            "04" => Charset::Iso5427,
            "05" => Charset::Iso5428,
            "50" => Charset::Iso10646,
            other => Charset::Other(other.to_string()),
        }
    }

    /// Whether records declaring this charset are UTF-8 on disk.
    pub fn is_unicode(self) -> bool {
        matches!(self, Charset::Iso10646)
    }
}

impl fmt::Display for Charset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Charset::Iso646 => write!(f, "01 ISO 646"),
            Charset::Gost13052 => write!(f, "02 GOST 13052-67"),
            Charset::Iso5426 => write!(f, "03 ISO 5426"),
            Charset::Iso5427 => write!(f, "04 ISO 5427"),
            Charset::Iso5428 => write!(f, "05 ISO 5428"),
            Charset::Iso10646 => write!(f, "50 ISO 10646 (UTF-8)"),
            Charset::Other(code) => write!(f, "{code} (undefined by the manual)"),
        }
    }
}

/// Every record in `data`, decoded the way UNIMARC says to.
///
/// Leader/09 is undefined in UNIMARC, so MARC 21's `Encoding::Auto` reads a
/// UTF-8 UNIMARC file as MARC-8 and mangles it silently. This asks the bytes
/// instead: a record whose raw bytes are valid UTF-8 is decoded as UTF-8,
/// and one that is not falls back to MARC-8 — which is still wrong for ISO
/// 5426, but recovers ASCII-only legacy files and never mis-decodes a
/// Unicode one.
pub fn read_records(data: &[u8]) -> impl Iterator<Item = Result<Record>> + '_ {
    iso2709::split_records(data).map(|raw| {
        let encoding = match std::str::from_utf8(raw) {
            Ok(_) => Encoding::Utf8,
            Err(_) => Encoding::Marc8,
        };
        iso2709::parse_record(raw, encoding)
    })
}

/// A view of a [`Record`] that answers in UNIMARC terms.
#[derive(Clone, Copy, Debug)]
pub struct Unimarc<'a> {
    record: &'a Record,
}

impl<'a> Unimarc<'a> {
    /// Interpret `record` as UNIMARC.  No conversion, no copying.
    pub fn new(record: &'a Record) -> Self {
        Unimarc { record }
    }

    /// The underlying record.
    pub fn record(&self) -> &'a Record {
        self.record
    }

    fn first(&self, tag: &str, code: char) -> Option<&'a str> {
        self.record.subfield(tag, code)
    }

    fn control(&self, tag: &str) -> Option<&'a str> {
        self.record.control_field(tag)
    }

    /// 001, the record identifier.
    pub fn record_id(&self) -> Option<&'a str> {
        self.control("001")
    }

    /// 005, the version identifier — `YYYYMMDDHHMMSS.T`.
    pub fn version_id(&self) -> Option<&'a str> {
        self.control("005")
    }

    /// 100$a, the general processing data, verbatim.
    pub fn general_processing_data(&self) -> Option<&'a str> {
        self.first("100", 'a')
    }

    /// The character sets 100$a/26-29 declares: G0 and G1.
    ///
    /// The codes are two characters each, so a 100$a shorter than 30
    /// characters cannot carry them and yields `None` rather than a guess.
    pub fn declared_charsets(&self) -> Option<(Charset, Charset)> {
        let data: Vec<char> = self.general_processing_data()?.chars().collect();
        if data.len() < 30 {
            return None;
        }
        let g0: String = data[26..28].iter().collect();
        let g1: String = data[28..30].iter().collect();
        Some((Charset::from_code(&g0), Charset::from_code(&g1)))
    }

    /// Whether 100$a declares ISO 10646, i.e. the record is UTF-8.
    pub fn declares_unicode(&self) -> Option<bool> {
        self.declared_charsets()
            .map(|(g0, g1)| g0.is_unicode() || g1.is_unicode())
    }

    /// 010$a, the ISBN.
    pub fn isbn(&self) -> Option<&'a str> {
        self.first("010", 'a')
    }

    /// 011$a, the ISSN.
    pub fn issn(&self) -> Option<&'a str> {
        self.first("011", 'a')
    }

    /// 101$a, the language of the item.
    pub fn language(&self) -> Option<&'a str> {
        self.first("101", 'a')
    }

    /// 102$a, the country of publication.
    pub fn country(&self) -> Option<&'a str> {
        self.first("102", 'a')
    }

    /// 200$a, the title proper.
    pub fn title(&self) -> Option<&'a str> {
        self.first("200", 'a')
    }

    /// 200$e, other title information.
    pub fn other_title(&self) -> Option<&'a str> {
        self.first("200", 'e')
    }

    /// 200$f, the first statement of responsibility.
    pub fn responsibility(&self) -> Option<&'a str> {
        self.first("200", 'f')
    }

    /// 205$a, the edition statement.
    pub fn edition(&self) -> Option<&'a str> {
        self.first("205", 'a')
    }

    /// 210$a, or 214$a in a record that uses the newer field.
    pub fn place(&self) -> Option<&'a str> {
        self.first("210", 'a').or_else(|| self.first("214", 'a'))
    }

    /// 210$c, or 214$c.
    pub fn publisher(&self) -> Option<&'a str> {
        self.first("210", 'c').or_else(|| self.first("214", 'c'))
    }

    /// 210$d, or 214$d.
    pub fn publication_date(&self) -> Option<&'a str> {
        self.first("210", 'd').or_else(|| self.first("214", 'd'))
    }

    /// 215$a, the extent of the item.
    pub fn extent(&self) -> Option<&'a str> {
        self.first("215", 'a')
    }

    /// 225$a, the series title.
    pub fn series(&self) -> Option<&'a str> {
        self.first("225", 'a')
    }

    /// 300$a, the first general note.
    pub fn note(&self) -> Option<&'a str> {
        self.first("300", 'a')
    }

    /// Intellectual responsibility in entry-element form: 700$a (main),
    /// 701$a (alternative) and 702$a (secondary), in tag order.
    pub fn personal_names(&self) -> Vec<&'a str> {
        self.entries(&["700", "701", "702"])
    }

    /// Corporate responsibility: 710$a, 711$a, 712$a.
    pub fn corporate_names(&self) -> Vec<&'a str> {
        self.entries(&["710", "711", "712"])
    }

    /// Subject access points, in the manual's 6XX families: 600-608 named
    /// and topical subjects, plus the unstructured 610.
    pub fn subjects(&self) -> Vec<&'a str> {
        self.entries(&[
            "600", "601", "602", "603", "604", "605", "606", "607", "608", "610",
        ])
    }

    fn entries(&self, tags: &[&'a str]) -> Vec<&'a str> {
        tags.iter()
            .flat_map(|tag| self.record.subfields(tag, 'a'))
            .collect()
    }

    /// Whether this looks like UNIMARC rather than MARC 21.
    ///
    /// A heuristic, and named as one: UNIMARC leaves Leader/09 blank, has no
    /// 245 or 008, and carries 100/200/210. Two of those three agreeing is
    /// the test. Use it for reporting, not for control flow over data whose
    /// dialect you can be told.
    pub fn looks_like_unimarc(&self) -> bool {
        let mut votes = 0;
        if self.record.leader_pos(9) == Some(' ') || self.record.leader_pos(9).is_none() {
            votes += 1;
        }
        if self.record.fields_with_tag("245").next().is_none()
            && self.record.fields_with_tag("008").next().is_none()
        {
            votes += 1;
        }
        if self.record.fields_with_tag("100").next().is_some()
            && self.record.fields_with_tag("200").next().is_some()
        {
            votes += 1;
        }
        votes >= 2
    }

    /// Structural issues the record itself can show.
    pub fn check(&self) -> Vec<Issue> {
        let mut issues = Vec::new();
        if self.record_id().is_none() {
            issues.push(issue(Severity::Warning, "001", "record identifier is missing"));
        }
        match self.general_processing_data() {
            None => issues.push(issue(
                Severity::Warning,
                "100",
                "general processing data is missing",
            )),
            Some(data) if data.chars().count() < 30 => issues.push(issue(
                Severity::Error,
                "100",
                &format!(
                    "100$a is {} characters, so 100$a/26-29 cannot declare the character sets",
                    data.chars().count()
                ),
            )),
            Some(_) => {}
        }
        if self.record.leader_pos(9) != Some(' ') {
            issues.push(issue(
                Severity::Warning,
                "LDR/09",
                "Leader/09 is undefined in UNIMARC and should be blank",
            ));
        }
        if self.title().is_none()
            && self
                .record
                .fields_with_tag("200")
                .next()
                .is_none()
        {
            issues.push(issue(Severity::Warning, "200", "title proper is missing"));
        }
        if self.declares_unicode() == Some(false) {
            issues.push(issue(
                Severity::Warning,
                "100",
                "100$a does not declare ISO 10646: legacy ISO 5426 is not converted here",
            ));
        }
        issues
    }
}

fn issue(severity: Severity, tag: &str, message: &str) -> Issue {
    Issue {
        severity,
        field: None,
        tag: Some(tag.to_string()),
        message: message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Field;

/// UNIMARC/B 100$a, 36 positions: 0-7 date entered, 8 date-type code,
/// 9-12 date 1, 13-16 date 2, 17-19 audience, 20 government code,
/// 21 modified-record code, 22-25 cataloguing rules, 26-27 G0 charset,
/// 28-29 G1 charset, 30-35 blank. Only 26-29 is interpreted here.
    fn general_processing_data(g0: &str) -> String {
        let data = format!(
            "{:8}{}{:4}{:4}{:3}{}{}{:4}{}{}{:6}",
            "20240101", "d", "2024", "", "", " ", "y", "0fre", g0, "  ", ""
        );
        assert_eq!(data.chars().count(), 36, "100$a is 36 positions");
        assert_eq!(&data[26..28], g0, "G0 sits at 26-27");
        data
    }

    /// A UNIMARC/B record built from the manual's field list: 100$a carries
    /// the charset declaration at 26-29, the title is 200$a, publication is
    /// 210, and the main author is 700$a.
    fn sample() -> Record {
        let mut record = Record::new("00256nam0 2200097   450 ");
        record.fields.push(Field::control("001", "FRBNF000000001"));
        record.fields.push(Field::control("005", "20240101120000.0"));
        record.fields.push(
            Field::data("100", ' ', ' ').with('a', general_processing_data("50")),
        );
        record.fields.push(Field::data("101", '0', ' ').with('a', "fre"));
        record.fields.push(Field::data("102", ' ', ' ').with('a', "CA"));
        record.fields.push(
            Field::data("200", '1', ' ')
                .with('a', "Les canards du Québec")
                .with('f', "Amélie Côté"),
        );
        record.fields.push(Field::data("205", ' ', ' ').with('a', "2e éd."));
        record
            .fields
            .push(Field::data("210", ' ', ' ').with('a', "Montréal").with('c', "Éditions Nord").with('d', "2024"));
        record.fields.push(Field::data("215", ' ', ' ').with('a', "320 p."));
        record.fields.push(Field::data("225", ' ', ' ').with('a', "Nature et sociétés"));
        record
            .fields
            .push(Field::data("700", ' ', ' ').with('a', "Côté, Amélie").with('4', "070"));
        record.fields.push(Field::data("701", ' ', ' ').with('a', "Tremblay, Jean"));
        record
            .fields
            .push(Field::data("606", ' ', ' ').with('a', "Canards"));
        record
            .fields
            .push(Field::data("607", ' ', ' ').with('a', "Québec (Canada)"));
        record
    }

    #[test]
    fn reads_the_semantic_fields() {
        let record = sample();
        let view = Unimarc::new(&record);
        assert_eq!(view.record_id(), Some("FRBNF000000001"));
        assert_eq!(view.title(), Some("Les canards du Québec"));
        assert_eq!(view.responsibility(), Some("Amélie Côté"));
        assert_eq!(view.edition(), Some("2e éd."));
        assert_eq!(view.place(), Some("Montréal"));
        assert_eq!(view.publisher(), Some("Éditions Nord"));
        assert_eq!(view.publication_date(), Some("2024"));
        assert_eq!(view.extent(), Some("320 p."));
        assert_eq!(view.series(), Some("Nature et sociétés"));
        assert_eq!(view.language(), Some("fre"));
        assert_eq!(view.country(), Some("CA"));
    }

    #[test]
    fn reads_names_and_subjects_in_tag_order() {
        let record = sample();
        let view = Unimarc::new(&record);
        assert_eq!(view.personal_names(), vec!["Côté, Amélie", "Tremblay, Jean"]);
        assert!(view.corporate_names().is_empty());
        assert_eq!(view.subjects(), vec!["Canards", "Québec (Canada)"]);
    }

    #[test]
    fn reads_the_charset_declaration_from_100a() {
        let record = sample();
        let view = Unimarc::new(&record);
        let (g0, g1) = view.declared_charsets().expect("100$a carries 30+ chars");
        assert_eq!(g0, Charset::Iso10646);
        assert_eq!(g1, Charset::Other("  ".to_string()));
        assert_eq!(view.declares_unicode(), Some(true));
    }

    #[test]
    fn a_short_100a_declares_nothing() {
        let mut record = sample();
        record.fields.retain(|f| f.tag != "100");
        record
            .fields
            .push(Field::data("100", ' ', ' ').with('a', "20240101"));
        let view = Unimarc::new(&record);
        assert_eq!(view.declared_charsets(), None);
        assert_eq!(view.declares_unicode(), None);
        assert!(view
            .check()
            .iter()
            .any(|i| i.severity == Severity::Error && i.tag.as_deref() == Some("100")));
    }

    #[test]
    fn falls_back_to_210_when_214_is_absent_and_vice_versa() {
        let mut record = sample();
        record.fields.retain(|f| f.tag != "210");
        record
            .fields
            .push(Field::data("214", ' ', ' ').with('a', "Lyon").with('c', "Presses").with('d', "2025"));
        let view = Unimarc::new(&record);
        assert_eq!(view.place(), Some("Lyon"));
        assert_eq!(view.publisher(), Some("Presses"));
        assert_eq!(view.publication_date(), Some("2025"));
    }

    #[test]
    fn round_trips_through_iso2709_and_reads_as_unimarc() {
        let record = sample();
        let bytes = iso2709::write_record(&record, Encoding::Utf8).unwrap();
        let mut records = read_records(&bytes);
        let back = records.next().unwrap().unwrap();
        assert!(records.next().is_none());
        assert_eq!(Unimarc::new(&back).title(), Some("Les canards du Québec"));
    }

    #[test]
    fn reads_utf8_unimarc_that_marc21_auto_detection_would_mangle() {
        let record = sample();
        let mut bytes = iso2709::write_record(&record, Encoding::Utf8).unwrap();
        bytes[9] = b' ';
        let as_marc21: Vec<_> = iso2709::read_records(&bytes, Encoding::Auto).collect();
        let mangled = Unimarc::new(as_marc21[0].as_ref().unwrap()).title().unwrap();
        let rebuilt = read_records(&bytes).next().unwrap().unwrap();
        let correct = Unimarc::new(&rebuilt).title().unwrap();
        assert_eq!(correct, "Les canards du Québec");
        assert_ne!(mangled, correct, "auto-detection is exactly the pitfall");
        assert!(mangled.contains('\u{fffd}') || mangled != "Les canards du Québec");
    }

    #[test]
    fn recognises_unimarc_over_marc21() {
        assert!(Unimarc::new(&sample()).looks_like_unimarc());
        let mut marc21 = Record::new("00000nam a2200000 a 4500");
        marc21.fields.push(Field::control("001", "ocm00000001"));
        marc21
            .fields
            .push(Field::data("008", ' ', ' ').with('a', "x"));
        marc21
            .fields
            .push(Field::data("245", '1', '0').with('a', "A title /"));
        assert!(!Unimarc::new(&marc21).looks_like_unimarc());
    }

    #[test]
    fn check_flags_a_non_blank_leader_09() {
        let mut record = sample();
        record.leader = "00256nam0a2200097   450 ".to_string();
        assert!(Unimarc::new(&record)
            .check()
            .iter()
            .any(|i| i.tag.as_deref() == Some("LDR/09")));
    }
}
