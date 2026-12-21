//! Read and write MARC 21 in pure Rust: ISO 2709, MARCXML, MARC-in-JSON,
//! breaker text, Aleph sequential and UNIMARC, with the whole MARC-8
//! repertoire and no dependencies in the default build.
//!
//! Nothing here touches the filesystem, the network or a process: every reader
//! takes bytes or text and every writer returns them, which is why the crate
//! builds for `wasm32` and why a test needs no fixture on disk. Damaged input
//! is a case rather than an exception — the ISO 2709 reader splits on the
//! record terminator instead of trusting the leader, and yields one typed error
//! per record it cannot read while iteration carries on.
//!
//! | module | what it reads and writes |
//! |---|---|
//! | [`alephseq`] | Aleph sequential |
//! | [`breaker`] | breaker mnemonic text, `.mrk` |
//! | [`compress`] | gzip and zstd containers, by magic bytes (the `gzip` and `zstd` features) |
//! | [`flat`] | the one-row-per-subfield projection, for comparing implementations |
//! | [`iso2709`] | ISO 2709, the binary `.mrc` interchange format |
//! | [`json`] | a small order-preserving JSON reader, used by [`marcjson`] |
//! | [`marc8`] | MARC-8 to Unicode and back, over the LC code tables |
//! | [`marcjson`] | MARC-in-JSON, including the FOLIO envelopes |
//! | [`marcspec`] | MARCspec addressing: `245$a`, `2XX`, `LDR/06` |
//! | [`marcxml`] | MARCXML, the Library of Congress slim schema |
//! | [`query`] | the query language: `245$a ~ "catalog"`, `LDR/06 = a` |
//! | [`record`] | the record model every format reads into, and its editing API |
//! | [`text`] | the plain-text projection |
//! | [`unimarc`] | the UNIMARC reader, writer and field view |
//! | [`unicode`] | UTF-8 decoding and canonical normalization |
//! | [`validate`] | structural validation, with severities |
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
pub mod marcspec;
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
