//! An independent MARC 21 implementation in Rust.
//!
//! This crate is the reference implementation: it has no dependencies,
//! reads and writes MARC itself, and knows nothing about DuckDB. Its
//! opposite number is the `rsmarcduck` crate beside it in this workspace,
//! which owns no MARC logic at all and hands every question to the marc21
//! DuckDB extension.
//!
//! The two are separate crates rather than two halves of one, because
//! eventually each is benchmarked against the other, and that only means
//! anything if neither can quietly borrow from the other. Nothing here can
//! reach the wrapper, and building this crate pulls in no `duckdb`. See the
//! README.
//!
//! | module | what it reads and writes |
//! |---|---|
//! | [`alephseq`] | Aleph sequential (read) |
//! | [`breaker`] | breaker mnemonic text, `.mrk` |
//! | [`flat`] | the one-row-per-subfield projection, for comparing implementations |
//! | [`iso2709`] | ISO 2709, the binary `.mrc` interchange format |
//! | [`json`] | a small order-preserving JSON reader, used by [`marcjson`] |
//! | [`marc8`] | MARC-8 to Unicode and back, over the LC code tables |
//! | [`marcjson`] | MARC-in-JSON, including the FOLIO envelopes |
//! | [`marcxml`] | MARCXML, the Library of Congress slim schema |
//! | [`record`] | the record model every format reads into |
//! | [`unicode`] | UTF-8 decoding and canonical normalization |
//!
//! Values come out of every reader NFC-normalized, so a record read from
//! MARC-8 ISO 2709 compares equal to the same record read from MARCXML.
//!
//! ```
//! use marcrs::{iso2709, marcxml, Field, Record};
//!
//! let mut record = Record::new("00000nam a2200000 a 4500");
//! record.fields.push(Field::control("001", "ocm00000001"));
//! record.fields.push(Field::data("245", '1', '0').with('a', "A title /"));
//!
//! let bytes = iso2709::write_record(&record, iso2709::Encoding::Utf8)?;
//! assert_eq!(iso2709::count_records(&bytes), 1);
//!
//! let again = iso2709::parse_record(&bytes, iso2709::Encoding::Auto)?;
//! assert_eq!(again.subfield("245", 'a'), Some("A title /"));
//! assert!(marcxml::write_record(&again).contains("<subfield code=\"a\">A title /"));
//! # Ok::<(), marcrs::MarcError>(())
//! ```


pub mod alephseq;
pub mod breaker;
pub mod compress;
pub mod flat;
pub mod iso2709;
pub mod json;
pub mod marc8;
pub mod marcjson;
pub mod marcxml;
pub mod query;
pub mod record;
pub mod text;
pub mod unimarc;
pub mod unicode;
pub mod validate;

pub use iso2709::{
    count_records, parse_record, read_records, split_records, write_record, Encoding,
    FIELD_TERMINATOR, RECORD_TERMINATOR, SUBFIELD_DELIMITER,
};
pub use record::{Field, MarcError, Record, Subfield};
