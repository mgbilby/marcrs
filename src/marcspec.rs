//! MARCspec addressing: the pointer syntax for naming one field, subfield,
//! indicator or leader position of a record.
//!
//! A spec is a tag — `245`, a range `100-999`, or a mask `2XX` — optionally
//! narrowed by indicators `{1,4}`, a field index `[0]`, and subfields `$a`,
//! `$a-c` or `$a[1]`. `LDR/06` names one leader position and `LDR/05-08` a
//! run of them. Indexes are zero-based, as the spec defines them.
//!
//! Union (`+`), comparison strings and the `\$` escapes are not supported and
//! are rejected rather than half-read: a spec that silently addressed a
//! narrower thing than it was asked for would be worse than an error.

use std::fmt;

use crate::record::{Field, MarcError, Record, Result};

/// A parsed MARCspec expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    target: Target,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Leader(Index),
    Field(FieldSpec),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FieldSpec {
    tags: Tags,
    indicators: Option<(Option<char>, Option<char>)>,
    index: Option<Index>,
    subfields: Vec<SubfieldSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tags {
    One(String),
    Range(String, String),
    Mask(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SubfieldSpec {
    from: char,
    to: char,
    index: Option<Index>,
}

/// A zero-based occurrence index, `[2]` or `[2-4]`, inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Index {
    from: usize,
    to: Option<usize>,
}

impl Spec {
    /// Parse a spec, as in `245$a` or `LDR/06`.
    pub fn parse(text: &str) -> Result<Spec> {
        let text = text.trim();
        if text.is_empty() {
            return error("an empty MARCspec expression addresses nothing");
        }
        if let Some(rest) = strip_prefix_ci(text, "ldr") {
            let range = rest
                .strip_prefix('/')
                .ok_or_else(|| malformed("a leader spec needs a position, as in LDR/06"))?;
            return Ok(Spec {
                target: Target::Leader(parse_index_range(range, LEADER_LEN - 1)?),
            });
        }

        let split = text.find(['$', '{', '[']).unwrap_or(text.len());
        let (tags, mut rest) = text.split_at(split);
        let tags = parse_tags(tags)?;

        let mut indicators = None;
        if let Some(after) = rest.strip_prefix('{') {
            let close = after
                .find('}')
                .ok_or_else(|| malformed("an indicator spec needs its closing brace"))?;
            indicators = Some(parse_indicators(&after[..close])?);
            rest = &after[close + 1..];
        }

        let mut index = None;
        if rest.starts_with('[') {
            let (parsed, after) = take_index(rest)?;
            index = Some(parsed);
            rest = after;
        }

        let mut subfields = Vec::new();
        while let Some(after) = rest.strip_prefix('$') {
            let mut chars = after.char_indices();
            let (_, code) = chars
                .next()
                .ok_or_else(|| malformed("a subfield spec needs a code, as in 245$a"))?;
            let mut at = code.len_utf8();
            let mut to = code;
            if after[at..].starts_with('-') {
                let tail = &after[at + 1..];
                let end = tail.chars().next().ok_or_else(|| {
                    malformed("a subfield range needs its second code, as in 245$a-c")
                })?;
                to = end;
                at += 1 + end.len_utf8();
            }
            let mut spec = SubfieldSpec {
                from: code,
                to,
                index: None,
            };
            rest = &after[at..];
            if rest.starts_with('[') {
                let (parsed, after) = take_index(rest)?;
                spec.index = Some(parsed);
                rest = after;
            }
            if spec.to < spec.from {
                return error(format!(
                    "subfield range ${}-{} runs backwards",
                    spec.from, spec.to
                ));
            }
            subfields.push(spec);
        }

        if !rest.is_empty() {
            return error(format!(
                "`{rest}` is not part of a MARCspec expression this reader knows"
            ));
        }

        Ok(Spec {
            target: Target::Field(FieldSpec {
                tags,
                indicators,
                index,
                subfields,
            }),
        })
    }

    /// Every value this spec addresses in `record`, in record order.
    pub fn values(&self, record: &Record) -> Vec<String> {
        match &self.target {
            Target::Leader(range) => leader_values(record, *range),
            Target::Field(spec) => field_values(record, spec),
        }
    }
}

impl fmt::Display for Spec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.target {
            Target::Leader(range) => write!(f, "LDR/{}", show_leader_index(*range)),
            Target::Field(spec) => {
                write!(f, "{}", show_tags(&spec.tags))?;
                if let Some((ind1, ind2)) = spec.indicators {
                    write!(f, "{{")?;
                    if let Some(ind1) = ind1 {
                        write!(f, "{}", show_indicator(ind1))?;
                    }
                    if let Some(ind2) = ind2 {
                        write!(f, ",{}", show_indicator(ind2))?;
                    }
                    write!(f, "}}")?;
                }
                if let Some(index) = spec.index {
                    write!(f, "[{}]", show_index(index))?;
                }
                for subfield in &spec.subfields {
                    write!(f, "${}", subfield.from)?;
                    if subfield.to != subfield.from {
                        write!(f, "-{}", subfield.to)?;
                    }
                    if let Some(index) = subfield.index {
                        write!(f, "[{}]", show_index(index))?;
                    }
                }
                Ok(())
            }
        }
    }
}

const LEADER_LEN: usize = 24;

fn leader_values(record: &Record, range: Index) -> Vec<String> {
    let leader: Vec<char> = record.leader.chars().collect();
    let end = range.to.map(|to| to + 1).unwrap_or(range.from + 1);
    if range.from >= leader.len() || end > leader.len() {
        return Vec::new();
    }
    vec![leader[range.from..end].iter().collect()]
}

fn field_values(record: &Record, spec: &FieldSpec) -> Vec<String> {
    let matching: Vec<&Field> = record
        .fields
        .iter()
        .filter(|field| spec.tags.matches(&field.tag))
        .filter(|field| indicators_match(field, spec.indicators))
        .collect();

    let mut values = Vec::new();
    for field in window(matching, spec.index) {
        if spec.subfields.is_empty() {
            values.push(field_value(field));
            continue;
        }
        for subfield in &spec.subfields {
            let found: Vec<&str> = field
                .subfields
                .iter()
                .filter(|candidate| {
                    candidate.code >= subfield.from && candidate.code <= subfield.to
                })
                .map(|candidate| candidate.value.as_str())
                .collect();
            values.extend(
                window(found, subfield.index)
                    .into_iter()
                    .map(str::to_string),
            );
        }
    }
    values
}

fn field_value(field: &Field) -> String {
    match &field.control_value {
        Some(value) => value.clone(),
        None => field
            .subfields
            .iter()
            .map(|subfield| subfield.value.clone())
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn indicators_match(field: &Field, indicators: Option<(Option<char>, Option<char>)>) -> bool {
    let Some((ind1, ind2)) = indicators else {
        return true;
    };
    if field.control_value.is_some() {
        return ind1.map(|want| want == ' ').unwrap_or(true)
            && ind2.map(|want| want == ' ').unwrap_or(true);
    }
    ind1.map(|want| want == field.ind1).unwrap_or(true)
        && ind2.map(|want| want == field.ind2).unwrap_or(true)
}

fn window<T>(items: Vec<T>, index: Option<Index>) -> Vec<T> {
    let Some(index) = index else {
        return items;
    };
    let end = index.to.map(|to| to + 1).unwrap_or(index.from + 1);
    items
        .into_iter()
        .skip(index.from)
        .take(end.saturating_sub(index.from))
        .collect()
}

impl Tags {
    fn matches(&self, tag: &str) -> bool {
        match self {
            Tags::One(one) => tag == one,
            Tags::Range(from, to) => tag >= from.as_str() && tag <= to.as_str(),
            Tags::Mask(mask) => {
                let tag: Vec<char> = tag.chars().collect();
                let mask: Vec<char> = mask.chars().collect();
                tag.len() == mask.len()
                    && mask
                        .iter()
                        .zip(&tag)
                        .all(|(want, got)| *want == 'X' || want == got)
            }
        }
    }
}

fn parse_tags(text: &str) -> Result<Tags> {
    if text.is_empty() {
        return error("a field spec needs a tag, as in 245 or 2XX");
    }
    if let Some((from, to)) = text.split_once('-') {
        check_tag(from)?;
        check_tag(to)?;
        if from > to {
            return error(format!("tag range {from}-{to} runs backwards"));
        }
        return Ok(Tags::Range(from.to_string(), to.to_string()));
    }
    check_tag(text)?;
    if text.contains('X') {
        return Ok(Tags::Mask(text.to_string()));
    }
    Ok(Tags::One(text.to_string()))
}

fn check_tag(text: &str) -> Result<()> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() != 3 {
        return error(format!(
            "`{text}` is not a three-character tag, range or mask"
        ));
    }
    if !chars.iter().all(|c| c.is_ascii_alphanumeric() || *c == 'X') {
        return error(format!("`{text}` has a character a tag cannot hold"));
    }
    Ok(())
}

fn parse_indicators(text: &str) -> Result<(Option<char>, Option<char>)> {
    let mut parts = text.split(',');
    let ind1 = parse_indicator(parts.next().unwrap_or(""))?;
    let ind2 = parse_indicator(parts.next().unwrap_or(""))?;
    if parts.next().is_some() {
        return error("an indicator spec holds one or two values, as in {1,4}");
    }
    Ok((ind1, ind2))
}

fn parse_indicator(text: &str) -> Result<Option<char>> {
    let text = text.trim();
    match text {
        "" => Ok(None),
        "#" => Ok(Some(' ')),
        _ => {
            let mut chars = text.chars();
            let (Some(value), None) = (chars.next(), chars.next()) else {
                return error(format!("`{text}` is not one indicator value"));
            };
            if value == ' ' || value.is_ascii_digit() {
                return Ok(Some(if value == ' ' { ' ' } else { value }));
            }
            error(format!(
                "`{text}` is not an indicator value: a digit or a blank, as in {{1, }}"
            ))
        }
    }
}

fn parse_index_range(text: &str, max: usize) -> Result<Index> {
    let (from, to) = match text.split_once('-') {
        Some((from, to)) => (parse_number(from)?, Some(parse_number(to)?)),
        None => (parse_number(text)?, None),
    };
    if from > max || to.map(|to| to > max).unwrap_or(false) {
        return error(format!("position {text} is past the end of a record"));
    }
    if let Some(to) = to {
        if to < from {
            return error(format!("range {text} runs backwards"));
        }
    }
    Ok(Index { from, to })
}

fn parse_number(text: &str) -> Result<usize> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) {
        return error(format!("`{text}` is not a number"));
    }
    text.parse::<usize>()
        .map_err(|_| malformed(format!("`{text}` is too large a number")))
}

fn take_index(text: &str) -> Result<(Index, &str)> {
    let rest = text
        .strip_prefix('[')
        .ok_or_else(|| malformed("an index starts with `[`"))?;
    let close = rest
        .find(']')
        .ok_or_else(|| malformed("an index needs its closing bracket"))?;
    let parsed = parse_index_range(&rest[..close], usize::MAX / 2)?;
    Ok((parsed, &rest[close + 1..]))
}

fn show_tags(tags: &Tags) -> String {
    match tags {
        Tags::One(tag) => tag.clone(),
        Tags::Range(from, to) => format!("{from}-{to}"),
        Tags::Mask(mask) => mask.clone(),
    }
}

fn show_leader_index(index: Index) -> String {
    match index.to {
        Some(to) => format!("{:02}-{:02}", index.from, to),
        None => format!("{:02}", index.from),
    }
}

fn show_index(index: Index) -> String {
    match index.to {
        Some(to) => format!("{}-{to}", index.from),
        None => index.from.to_string(),
    }
}

fn show_indicator(value: char) -> char {
    if value == ' ' {
        '#'
    } else {
        value
    }
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    if text.len() < prefix.len() {
        return None;
    }
    let (head, tail) = text.split_at(prefix.len());
    if head.eq_ignore_ascii_case(prefix) {
        Some(tail)
    } else {
        None
    }
}

fn error<T>(message: impl fmt::Display) -> Result<T> {
    Err(malformed(message))
}

fn malformed(message: impl fmt::Display) -> MarcError {
    MarcError::Malformed(format!("marcspec: {message}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Field;

    fn sample() -> Record {
        let mut record = Record::new("00000nam a2200000 a 4500");
        record.fields.push(Field::control("001", "ocm1"));
        record
            .fields
            .push(Field::control("008", "200101s2020    nyua          000"));
        record.fields.push(
            Field::data("245", '1', '0')
                .with('a', "A title /")
                .with('c', "Someone."),
        );
        record
            .fields
            .push(Field::data("245", '0', '1').with('a', "Other title"));
        record.fields.push(
            Field::data("650", ' ', '0')
                .with('a', "Subject.")
                .with('x', "History."),
        );
        record
            .fields
            .push(Field::data("650", ' ', '0').with('a', "Second subject."));
        record
    }

    fn values(spec: &str) -> Vec<String> {
        Spec::parse(spec).unwrap().values(&sample())
    }

    #[test]
    fn a_bare_tag_is_a_field() {
        assert_eq!(values("001"), ["ocm1"]);
        assert_eq!(values("245"), ["A title / Someone.", "Other title"]);
        assert_eq!(values("999"), Vec::<String>::new());
    }

    #[test]
    fn a_subfield_narrows_it() {
        assert_eq!(values("245$a"), ["A title /", "Other title"]);
        assert_eq!(values("245$c"), ["Someone."]);
        assert_eq!(values("001$a"), Vec::<String>::new());
    }

    #[test]
    fn a_subfield_range_takes_the_run() {
        assert_eq!(values("245$a-c"), ["A title /", "Someone.", "Other title"]);
    }

    #[test]
    fn masks_and_ranges_address_many_tags() {
        assert_eq!(values("2XX"), ["A title / Someone.", "Other title"]);
        assert_eq!(values("6XX$a"), ["Subject.", "Second subject."]);
        assert_eq!(
            values("100-999$a"),
            ["A title /", "Other title", "Subject.", "Second subject."]
        );
        assert_eq!(values("0XX").len(), 2);
    }

    #[test]
    fn indicators_narrow_the_fields() {
        assert_eq!(values("245{1,0}$a"), ["A title /"]);
        assert_eq!(values("245{0,1}$a"), ["Other title"]);
        assert_eq!(values("245{1}$a"), ["A title /"]);
        assert_eq!(values("650{#,0}$a"), ["Subject.", "Second subject."]);
        assert_eq!(values("245{#,#}"), Vec::<String>::new());
    }

    #[test]
    fn indexes_count_from_zero() {
        assert_eq!(values("245[0]$a"), ["A title /"]);
        assert_eq!(values("245[1]$a"), ["Other title"]);
        assert_eq!(values("245[2]$a"), Vec::<String>::new());
        assert_eq!(values("650[0-1]$a"), ["Subject.", "Second subject."]);
    }

    #[test]
    fn a_subfield_index_picks_one_occurrence() {
        let mut record = Record::new("00000nam a2200000 a 4500");
        record.fields.push(
            Field::data("700", '1', ' ')
                .with('a', "One")
                .with('a', "Two"),
        );
        let spec = Spec::parse("700$a[1]").unwrap();
        assert_eq!(spec.values(&record), ["Two"]);
        let spec = Spec::parse("700$a").unwrap();
        assert_eq!(spec.values(&record), ["One", "Two"]);
    }

    #[test]
    fn the_leader_is_addressable_by_position_and_by_run() {
        assert_eq!(values("LDR/06"), ["a"]);
        assert_eq!(values("LDR/05-07"), ["nam"]);
        assert_eq!(values("ldr/06"), ["a"]);
        assert!(Spec::parse("LDR/30").is_err());
    }

    #[test]
    fn display_gives_the_spec_back() {
        for text in [
            "001",
            "245$a",
            "245$a-c",
            "2XX",
            "100-999$a",
            "245{1,0}",
            "245{#,#}$a",
            "245[1]$a",
            "700$a[1]",
            "LDR/06",
            "LDR/05-08",
        ] {
            assert_eq!(Spec::parse(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn refuses_what_it_does_not_implement() {
        for text in [
            "",
            "  ",
            "24",
            "2450",
            "999-100",
            "245+650",
            "LDR",
            "LDR/",
            "LDR/05-",
            "245$",
            "245$a$",
            "245{1,0,0}",
            "245[",
            "245[1",
            "245{a}",
            "245$-a",
            "245$a-b-c",
        ] {
            assert!(Spec::parse(text).is_err(), "{text} should be refused");
        }
    }
}
