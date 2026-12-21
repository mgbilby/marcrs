//! A small query language over records.
//!
//! The extension has a matcher DSL in SQL; this is the equivalent for a
//! record in memory, small enough to stay dependency-free and strict enough
//! to be useful in a CLI:
//!
//! ```text
//! 245$a ~ "catalog"                a subfield contains text
//! 650$a = "Cataloging."            a subfield equals text
//! 245$a exists and 100 absent      presence
//! LDR/06 = a                       a leader position
//! 008 ~ "eng" and not 500 exists   booleans, parentheses, not
//! ```
//!
//! Grammar, loosest first:
//!
//! ```text
//! expr    := or
//! or      := and ( "or" and )*
//! and     := unary ( "and" unary )*
//! unary   := "not" unary | primary
//! primary := "(" expr ")" | selector test
//! test    := "exists" | "absent" | op value
//! selector:= "LDR/" position | tag | tag "$" code
//! op      := "=" | "!=" | "~" | "!~" | "^=" | "$="
//! value   := quoted string | bare word
//! ```
//!
//! Comparisons are case-sensitive and value-based: `=` asks whether any
//! value carried by the selector equals the text, `~` whether any contains
//! it, `^=` whether any starts with it, `$=` whether any ends with it.

use std::fmt;

use crate::record::{MarcError, Record, Result};

/// What a test looks at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selector {
    /// A leader position, 0-based, as in `LDR/06`.
    Leader(usize),
    /// A field, by tag.
    Field(String),
    /// A subfield, by tag and code.
    Subfield(String, char),
    /// A control field's value, by tag.
    Control(String),
}

impl Selector {
    /// Parse `LDR/06`, `245`, `245$a` or `001`.
    pub fn parse(text: &str) -> Result<Selector> {
        parse_selector(text)
    }

    /// Every value this selector addresses in `record`, in record order.
    pub fn values(&self, record: &Record) -> Vec<String> {
        values_for(self, record)
    }
}

impl fmt::Display for Selector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", show_selector(self))
    }
}

/// How a selector is compared with the test's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Equals,
    NotEquals,
    Contains,
    NotContains,
    StartsWith,
    EndsWith,
    Exists,
    Absent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Expr {
    Test(Selector, Op, Option<String>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
}

/// A parsed query, reusable across records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    expr: Expr,
}

impl Query {
    /// Parse a query, reporting the position that did not make sense.
    pub fn parse(text: &str) -> Result<Query> {
        let mut parser = Parser {
            tokens: tokenize(text)?,
            at: 0,
        };
        let expr = parser.parse_or()?;
        if parser.peek().is_some() {
            return Err(MarcError::Malformed(format!(
                "query: unexpected `{}` after a complete expression",
                parser.peek().unwrap_or("")
            )));
        }
        Ok(Query { expr })
    }

    /// Whether `record` satisfies the query.
    pub fn matches(&self, record: &Record) -> bool {
        eval(&self.expr, record)
    }
}

impl fmt::Display for Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", show(&self.expr))
    }
}

fn show(expr: &Expr) -> String {
    match expr {
        Expr::Test(selector, op, value) => {
            let text = match value {
                Some(text) => format!(" \"{text}\""),
                None => String::new(),
            };
            format!("{}{}{}", show_selector(selector), show_op(*op), text)
        }
        Expr::And(left, right) => format!("({} and {})", show(left), show(right)),
        Expr::Or(left, right) => format!("({} or {})", show(left), show(right)),
        Expr::Not(inner) => format!("(not {})", show(inner)),
    }
}

fn show_selector(selector: &Selector) -> String {
    match selector {
        Selector::Leader(pos) => format!("LDR/{pos:02}"),
        Selector::Field(tag) => tag.clone(),
        Selector::Subfield(tag, code) => format!("{tag}${code}"),
        Selector::Control(tag) => tag.clone(),
    }
}

fn show_op(op: Op) -> &'static str {
    match op {
        Op::Equals => " =",
        Op::NotEquals => " !=",
        Op::Contains => " ~",
        Op::NotContains => " !~",
        Op::StartsWith => " ^=",
        Op::EndsWith => " $=",
        Op::Exists => " exists",
        Op::Absent => " absent",
    }
}

fn eval(expr: &Expr, record: &Record) -> bool {
    match expr {
        Expr::And(left, right) => eval(left, record) && eval(right, record),
        Expr::Or(left, right) => eval(left, record) || eval(right, record),
        Expr::Not(inner) => !eval(inner, record),
        Expr::Test(selector, op, value) => {
            let values = values_for(selector, record);
            match op {
                Op::Exists => !values.is_empty(),
                Op::Absent => values.is_empty(),
                Op::Equals => values.iter().any(|v| Some(v.as_str()) == value.as_deref()),
                Op::NotEquals => !values.iter().any(|v| Some(v.as_str()) == value.as_deref()),
                Op::Contains => values
                    .iter()
                    .any(|v| value.as_deref().map(|t| v.contains(t)).unwrap_or(false)),
                Op::NotContains => !values
                    .iter()
                    .any(|v| value.as_deref().map(|t| v.contains(t)).unwrap_or(false)),
                Op::StartsWith => values
                    .iter()
                    .any(|v| value.as_deref().map(|t| v.starts_with(t)).unwrap_or(false)),
                Op::EndsWith => values
                    .iter()
                    .any(|v| value.as_deref().map(|t| v.ends_with(t)).unwrap_or(false)),
            }
        }
    }
}

fn values_for(selector: &Selector, record: &Record) -> Vec<String> {
    match selector {
        Selector::Leader(pos) => record
            .leader_pos(*pos)
            .map(|c| vec![c.to_string()])
            .unwrap_or_default(),
        Selector::Field(tag) => record
            .fields_with_tag(tag)
            .map(|f| match &f.control_value {
                Some(value) => value.clone(),
                None => f
                    .subfields
                    .iter()
                    .map(|sf| sf.value.clone())
                    .collect::<Vec<_>>()
                    .join(" "),
            })
            .collect(),
        Selector::Control(tag) => record
            .fields_with_tag(tag)
            .filter_map(|f| f.control_value.clone())
            .collect(),
        Selector::Subfield(tag, code) => record.subfields(tag, *code).map(str::to_string).collect(),
    }
}

struct Parser {
    tokens: Vec<String>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.at).map(String::as_str)
    }

    fn next(&mut self) -> Option<String> {
        let token = self.tokens.get(self.at).cloned();
        if token.is_some() {
            self.at += 1;
        }
        token
    }

    fn eat(&mut self, word: &str) -> bool {
        if self.peek() == Some(word) {
            self.at += 1;
            return true;
        }
        false
    }

    fn parse_or(&mut self) -> Result<Expr> {
        let mut left = self.parse_and()?;
        while self.eat("or") {
            let right = self.parse_and()?;
            left = Expr::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr> {
        let mut left = self.parse_unary()?;
        while self.eat("and") {
            let right = self.parse_unary()?;
            left = Expr::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr> {
        if self.eat("not") {
            return Ok(Expr::Not(Box::new(self.parse_unary()?)));
        }
        if self.eat("(") {
            let inner = self.parse_or()?;
            if !self.eat(")") {
                return Err(query_error("missing `)`"));
            }
            return Ok(inner);
        }
        self.parse_test()
    }

    fn parse_test(&mut self) -> Result<Expr> {
        let token = self
            .next()
            .ok_or_else(|| query_error("expression ends where a selector was expected"))?;
        let selector = parse_selector(&token)?;
        match self.next().as_deref() {
            Some("exists") => Ok(Expr::Test(selector, Op::Exists, None)),
            Some("absent") => Ok(Expr::Test(selector, Op::Absent, None)),
            Some(op_text) => {
                let op = parse_op(op_text)?;
                let value = self
                    .next()
                    .ok_or_else(|| query_error("operator with no value"))?;
                Ok(Expr::Test(selector, op, Some(value)))
            }
            None => Err(query_error("selector with no test")),
        }
    }
}

fn parse_selector(token: &str) -> Result<Selector> {
    if let Some(rest) = token.strip_prefix("LDR/") {
        let pos: usize = rest
            .parse()
            .map_err(|_| query_error(&format!("`{token}` is not a leader position")))?;
        return Ok(Selector::Leader(pos));
    }
    if let Some((tag, code)) = token.split_once('$') {
        let mut chars = code.chars();
        let code = chars
            .next()
            .ok_or_else(|| query_error("`$` with no subfield code"))?;
        if chars.next().is_some() {
            return Err(query_error("subfield code must be one character"));
        }
        return Ok(Selector::Subfield(tag.to_string(), code));
    }
    if token.len() != 3 {
        return Err(query_error(&format!(
            "`{token}` is neither a three-character tag nor `LDR/pos`"
        )));
    }
    Ok(if token < "010" {
        Selector::Control(token.to_string())
    } else {
        Selector::Field(token.to_string())
    })
}

fn parse_op(token: &str) -> Result<Op> {
    Ok(match token {
        "=" | "==" => Op::Equals,
        "!=" => Op::NotEquals,
        "~" => Op::Contains,
        "!~" => Op::NotContains,
        "^=" => Op::StartsWith,
        "$=" => Op::EndsWith,
        other => return Err(query_error(&format!("`{other}` is not an operator"))),
    })
}

fn query_error(message: &str) -> MarcError {
    MarcError::Malformed(format!("query: {message}"))
}

fn tokenize(text: &str) -> Result<Vec<String>> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '"' || c == '\'' {
            let quote = c;
            chars.next();
            let mut value = String::new();
            let mut closed = false;
            for c in chars.by_ref() {
                if c == quote {
                    closed = true;
                    break;
                }
                value.push(c);
            }
            if !closed {
                return Err(query_error("unterminated quoted value"));
            }
            tokens.push(value);
            continue;
        }
        if c == '(' || c == ')' {
            tokens.push(c.to_string());
            chars.next();
            continue;
        }
        let mut word = String::new();
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() || c == '(' || c == ')' || c == '"' || c == '\'' {
                break;
            }
            word.push(c);
            chars.next();
        }
        tokens.push(word);
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Field;

    fn record() -> Record {
        let mut record = Record::new("00000nam a2200000 a 4500");
        record.fields.push(Field::control("001", "ocm00000001"));
        record
            .fields
            .push(Field::data("245", '1', '0').with('a', "Cataloguing practice /"));
        record
            .fields
            .push(Field::data("650", ' ', '0').with('a', "Cataloging."));
        record.fields.push(Field::data("650", ' ', '0').with('a', "Metadata."));
        record.fields.push(Field::data("500", ' ', ' ').with('a', "Includes index."));
        record
    }

    fn matches(query: &str) -> bool {
        Query::parse(query).unwrap().matches(&record())
    }

    #[test]
    fn subfield_equals() {
        assert!(matches(r#"650$a = "Cataloging.""#));
        assert!(!matches(r#"650$a = "Metadata""#));
    }

    #[test]
    fn subfield_contains_is_case_sensitive() {
        assert!(matches(r#"245$a ~ "practice""#));
        assert!(!matches(r#"245$a ~ "Practice""#));
    }

    #[test]
    fn prefixes_and_suffixes() {
        assert!(matches(r#"245$a ^= "Catalog""#));
        assert!(matches(r#"245$a $= "/""#));
    }

    #[test]
    fn presence_and_absence() {
        assert!(matches("500 exists"));
        assert!(matches("700 absent"));
        assert!(!matches("500 absent"));
    }

    #[test]
    fn leader_position() {
        assert!(matches("LDR/06 = a"));
        assert!(!matches("LDR/06 = z"));
    }

    #[test]
    fn control_field() {
        assert!(matches(r#"001 = "ocm00000001""#));
    }

    #[test]
    fn booleans_and_parentheses() {
        assert!(matches("650$a = \"Cataloging.\" or 700 exists"));
        assert!(!matches("650$a = \"Cataloging.\" and 700 exists"));
        assert!(matches("(500 exists or 700 exists) and 245$a exists"));
        assert!(matches("not 700 exists"));
        assert!(!matches(r#"650$a !~ "Cat""#), "Cataloging. does contain Cat");
    }

    #[test]
    fn rejects_broken_queries() {
        for bad in [
            "",
            "245$a",
            "245a exists",
            "LDR/ = a",
            "245$a = ",
            r#"245$a = "unterminated"#,
            "245$a ~",
            "(500 exists",
            "500 exists extra",
        ] {
            assert!(Query::parse(bad).is_err(), "should reject: {bad}");
        }
    }

    #[test]
    fn displays_canonically() {
        let query = Query::parse(r#"245$a ~ "cat" and not 700 exists"#).unwrap();
        assert_eq!(format!("{query}"), r#"(245$a ~ "cat" and (not 700 exists))"#);
    }
}
