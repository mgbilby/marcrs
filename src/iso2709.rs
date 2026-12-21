//! ISO 2709 reading and writing.
//!
//! The wire format is a 24-byte leader, a directory of 12-byte entries, and
//! the field data those entries address, ending in a record terminator.
//!
//! Two decisions shape the reader, and both come from what real files look
//! like rather than from the standard:
//!
//! * **Records are split on the terminator, not on the leader's length.**
//!   Leader/00-04 is wrong often enough — vendor exports that count
//!   characters instead of bytes, records edited by hand — that trusting it
//!   turns one bad record into an unreadable tail. The terminator is a byte
//!   that cannot occur inside field data, so splitting on it recovers.
//! * **The directory wins over the base address.** Leader/12-16 should
//!   equal the offset just past the directory terminator; when it does not,
//!   the directory is believed and the base address recomputed, because the
//!   directory is what the field offsets are relative to.
//!
//! Both make the reader more forgiving than the standard, never less: a
//! well-formed record reads identically either way.

use crate::marc8;
use crate::record::{DeclaredEncoding, Field, MarcError, Record, Result, Subfield};
use crate::unicode;

/// ISO 2709 record terminator (0x1D), the byte a reader splits records on.
pub const RECORD_TERMINATOR: u8 = 0x1D;

/// ISO 2709 field terminator (0x1E).
pub const FIELD_TERMINATOR: u8 = 0x1E;

/// ISO 2709 subfield delimiter (0x1F).
pub const SUBFIELD_DELIMITER: u8 = 0x1F;

/// The length of the leader, and the offset the directory starts at.
pub const LEADER_LEN: usize = 24;

/// The length of one directory entry: 3 tag, 4 length, 5 starting offset.
pub const DIRECTORY_ENTRY_LEN: usize = 12;

/// Which character encoding a record's field data is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    /// Follow Leader/09: `a` means UTF-8, anything else means MARC-8.
    #[default]
    Auto,
    Marc8,
    Utf8,
}

/// Which canonical normalization written values are put into.
///
/// The readers always produce NFC, so `Nfc` makes writing the inverse of
/// reading. `Nfd` exists because some ILS loaders of the Voyager and Aleph
/// lineage expect decomposed records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Normalization {
    #[default]
    Nfc,
    Nfd,
    /// Leave values exactly as the record model holds them.
    None,
}

/// How [`write_record_with`] serializes a record.
#[derive(Clone, Copy, Debug, Default)]
pub struct WriteOptions {
    pub encoding: Encoding,
    pub normalize: Normalization,
}

/// Number of records in `data`, counted by its terminators.
///
/// Deliberately structural: it reads no directory and parses no field, so it
/// answers for damaged input too, and gives every reader built here an
/// independent count to check itself against.
pub fn count_records(data: &[u8]) -> usize {
    data.iter().filter(|&&b| b == RECORD_TERMINATOR).count()
}

/// The raw bytes of each record in `data`, terminator included.
///
/// Stray line endings and spaces between records — files concatenated with
/// `cat`, or unzipped by a tool that added a trailing newline — are skipped.
/// An unterminated tail is yielded as a final record, so a truncated file
/// loses nothing but its last terminator.
pub fn split_records(data: &[u8]) -> RawRecords<'_> {
    RawRecords { data, pos: 0 }
}

/// Iterator over the raw records of a stream. See [`split_records`].
pub struct RawRecords<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Iterator for RawRecords<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        while self.pos < self.data.len()
            && matches!(self.data[self.pos], b'\n' | b'\r' | b' ')
        {
            self.pos += 1;
        }
        if self.pos >= self.data.len() {
            return None;
        }
        let start = self.pos;
        match self.data[start..]
            .iter()
            .position(|&b| b == RECORD_TERMINATOR)
        {
            Some(offset) => {
                self.pos = start + offset + 1;
                Some(&self.data[start..self.pos])
            }
            None => {
                self.pos = self.data.len();
                Some(&self.data[start..])
            }
        }
    }
}

/// Every record in `data`, each parsed independently.
///
/// One damaged record yields one `Err` and the iteration continues, so a
/// caller can count what it could not read instead of losing the file.
pub fn read_records(data: &[u8], encoding: Encoding) -> impl Iterator<Item = Result<Record>> + '_ {
    split_records(data).map(move |raw| parse_record(raw, encoding))
}

/// Every record in `data`, parsed across `threads` worker threads.
///
/// Same contract as [`read_records`] — one `Err` per damaged record, order
/// preserved — because parallelism is a scheduling detail, not a different
/// failure model. The file is split into raw records on one thread (a scan
/// for the record terminator, which is what ISO 2709 allows and what the
/// damaged-input behaviour depends on), and the parsing and decoding happen
/// on the others.
///
/// `threads` is clamped to the number of records and to at least one; pass
/// [`std::thread::available_parallelism`] for the machine's answer. This
/// needs no dependency, so it works on wasm32 only in the sense that the
/// thread count there is one.
pub fn read_records_parallel(
    data: &[u8],
    encoding: Encoding,
    threads: usize,
) -> Vec<Result<Record>> {
    let raws: Vec<&[u8]> = split_records(data).collect();
    let threads = threads.min(raws.len()).max(1);
    if threads == 1 {
        return raws
            .into_iter()
            .map(|raw| parse_record(raw, encoding))
            .collect();
    }
    let chunk = raws.len().div_ceil(threads);
    let mut out = Vec::with_capacity(raws.len());
    std::thread::scope(|scope| {
        let handles: Vec<_> = raws
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|raw| parse_record(raw, encoding))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for handle in handles {
            out.extend(handle.join().expect("a MARC worker thread panicked"));
        }
    });
    out
}

/// Decode one field value or subfield value.
fn decode(bytes: &[u8], marc8: bool) -> String {
    if marc8 {
        marc8::decode(bytes)
    } else {
        // NFC on this side too, so a UTF-8 record and the MARC-8 record it
        // came from yield values that compare equal. Most MARC values are
        // ASCII, where normalization is the identity and the decoded string
        // can be handed straight back.
        let text = unicode::decode_utf8_lossy(bytes);
        if text.is_ascii() {
            text
        } else {
            unicode::nfc(&text)
        }
    }
}

/// Read five decimal digits, or `None` if they are not digits.
fn decimal(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() || !bytes.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut value = 0usize;
    for &b in bytes {
        value = value * 10 + usize::from(b - b'0');
    }
    Some(value)
}

/// Parse one record's bytes, with or without its terminator.
pub fn parse_record(raw: &[u8], encoding: Encoding) -> Result<Record> {
    let raw = match raw.last() {
        Some(&RECORD_TERMINATOR) => &raw[..raw.len() - 1],
        _ => raw,
    };
    if raw.len() < LEADER_LEN {
        return Err(MarcError::ShortRecord { len: raw.len() });
    }
    let leader = unicode::decode_latin1(&raw[..LEADER_LEN]);
    let marc8 = match encoding {
        Encoding::Utf8 => false,
        Encoding::Marc8 => true,
        Encoding::Auto => raw[9] != b'a',
    };

    let dir_end = raw[LEADER_LEN..]
        .iter()
        .position(|&b| b == FIELD_TERMINATOR)
        .map(|offset| LEADER_LEN + offset)
        .ok_or(MarcError::NoDirectoryTerminator)?;
    let directory = &raw[LEADER_LEN..dir_end];
    if directory.len() % DIRECTORY_ENTRY_LEN != 0 {
        return Err(MarcError::RaggedDirectory {
            len: directory.len(),
        });
    }
    // Leader/12-16 should say dir_end + 1; where it disagrees the directory
    // is the one to believe, since the field offsets are relative to it.
    let base = dir_end + 1;

    let mut record = Record::new(leader);
    record
        .fields
        .reserve(directory.len() / DIRECTORY_ENTRY_LEN);
    for entry in directory.chunks_exact(DIRECTORY_ENTRY_LEN) {
        let tag = unicode::decode_latin1(&entry[0..3]);
        let (length, start) = match (decimal(&entry[3..7]), decimal(&entry[7..12])) {
            (Some(length), Some(start)) => (length, start),
            _ => return Err(MarcError::NonNumericDirectoryEntry { tag }),
        };
        let from = base.saturating_add(start);
        let to = from.saturating_add(length);
        if to > raw.len() {
            return Err(MarcError::FieldOutOfRange { tag });
        }
        let mut chunk = &raw[from..to];
        if chunk.last() == Some(&FIELD_TERMINATOR) {
            chunk = &chunk[..chunk.len() - 1];
        }
        record.fields.push(parse_field(tag, chunk, marc8)?);
    }
    Ok(record)
}

fn parse_field(tag: String, chunk: &[u8], marc8: bool) -> Result<Field> {
    if tag.as_str() < "010" {
        return Ok(Field::control(tag, decode(chunk, marc8)));
    }
    if chunk.len() < 2 {
        return Err(MarcError::ShortDataField { tag });
    }
    let mut field = Field::data(tag, chunk[0] as char, chunk[1] as char);
    // Everything before the first delimiter is not in any subfield. A
    // well-formed field has nothing there; a damaged one has data that
    // belongs to no code, and the standard gives it nowhere to go.
    let mut rest = &chunk[2..];
    while let Some(at) = rest.iter().position(|&b| b == SUBFIELD_DELIMITER) {
        rest = &rest[at + 1..];
        let end = rest
            .iter()
            .position(|&b| b == SUBFIELD_DELIMITER)
            .unwrap_or(rest.len());
        if end > 0 {
            field.subfields.push(Subfield {
                code: rest[0] as char,
                value: decode(&rest[1..end], marc8),
            });
        }
        rest = &rest[end..];
    }
    Ok(field)
}

/// Serialize a record as ISO 2709, in `encoding`, values normalized to NFC.
pub fn write_record(record: &Record, encoding: Encoding) -> Result<Vec<u8>> {
    write_record_with(
        record,
        &WriteOptions {
            encoding,
            normalize: Normalization::Nfc,
        },
    )
}

/// Serialize a record as ISO 2709 under `options`.
///
/// Leader/00-04 (record length), /09 (encoding) and /12-16 (base address)
/// are recomputed from the bytes actually written, so a record read, edited
/// and written back carries a leader that describes it rather than the one
/// it arrived with.
pub fn write_record_with(record: &Record, options: &WriteOptions) -> Result<Vec<u8>> {
    let marc8 = match options.encoding {
        Encoding::Marc8 => true,
        Encoding::Utf8 => false,
        Encoding::Auto => record.declared_encoding() == DeclaredEncoding::Marc8,
    };
    let encode = |text: &str| -> Vec<u8> {
        let normalized = match options.normalize {
            Normalization::Nfc => unicode::nfc(text),
            Normalization::Nfd => unicode::nfd(text),
            Normalization::None => text.to_string(),
        };
        if marc8 {
            marc8::encode(&normalized)
        } else {
            normalized.into_bytes()
        }
    };

    let mut body: Vec<u8> = Vec::new();
    let mut directory: Vec<u8> = Vec::new();
    for field in &record.fields {
        let start = body.len();
        if field.is_control() {
            body.extend_from_slice(&encode(field.control_value.as_deref().unwrap_or("")));
        } else {
            body.extend_from_slice(&encode(&field.ind1.to_string()));
            body.extend_from_slice(&encode(&field.ind2.to_string()));
            for subfield in &field.subfields {
                body.push(SUBFIELD_DELIMITER);
                body.extend_from_slice(&encode(&subfield.code.to_string()));
                body.extend_from_slice(&encode(&subfield.value));
            }
        }
        body.push(FIELD_TERMINATOR);
        let length = body.len() - start;
        if length > 9999 || start > 99999 {
            return Err(MarcError::Malformed(format!(
                "field {} does not fit an ISO 2709 directory entry",
                field.tag
            )));
        }
        directory.extend_from_slice(field.tag.as_bytes());
        push_number(&mut directory, length, 4);
        push_number(&mut directory, start, 5);
    }
    directory.push(FIELD_TERMINATOR);

    let base = LEADER_LEN + directory.len();
    let total = base + body.len() + 1;
    if total > 99999 {
        return Err(MarcError::Malformed(format!(
            "record of {total} bytes is longer than ISO 2709 allows"
        )));
    }

    // Leader positions are byte positions, so the leader is fitted to 24
    // bytes before anything is written into it.
    let mut leader: Vec<u8> = record.leader.bytes().collect();
    leader.resize(LEADER_LEN, b' ');
    let mut number = Vec::new();
    push_number(&mut number, total, 5);
    leader[0..5].copy_from_slice(&number);
    leader[9] = if marc8 { b' ' } else { b'a' };
    number.clear();
    push_number(&mut number, base, 5);
    leader[12..17].copy_from_slice(&number);

    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&leader);
    out.extend_from_slice(&directory);
    out.extend_from_slice(&body);
    out.push(RECORD_TERMINATOR);
    Ok(out)
}

fn push_number(out: &mut Vec<u8>, value: usize, width: usize) {
    let text = value.to_string();
    for _ in text.len()..width {
        out.push(b'0');
    }
    out.extend_from_slice(text.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Record {
        let mut rec = Record::new("00000nam a2200000 a 4500");
        rec.fields.push(Field::control("001", "ocm00000001"));
        rec.fields
            .push(Field::data("245", '1', '0').with('a', "Le pre\u{301}sent /").with('c', "Anon."));
        rec
    }

    #[test]
    fn counts_terminated_records() {
        assert_eq!(count_records(b""), 0);
        assert_eq!(count_records(b"abc\x1d"), 1);
        assert_eq!(count_records(b"a\x1db\x1dc\x1d"), 3);
    }

    #[test]
    fn ignores_an_unterminated_tail_when_counting() {
        assert_eq!(count_records(b"a\x1dtail"), 1);
    }

    #[test]
    fn splits_on_the_terminator_and_skips_separators() {
        let parts: Vec<_> = split_records(b"one\x1d\ntwo\x1d").collect();
        assert_eq!(parts, [&b"one\x1d"[..], &b"two\x1d"[..]]);
        // An unterminated tail is still a record.
        let parts: Vec<_> = split_records(b"one\x1dtail").collect();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1], b"tail");
    }

    #[test]
    fn round_trips_a_record() {
        let original = record();
        let bytes = write_record(&original, Encoding::Utf8).unwrap();
        assert_eq!(bytes.len(), 
            String::from_utf8_lossy(&bytes[0..5]).parse::<usize>().unwrap());
        assert_eq!(bytes[9], b'a');
        let parsed = parse_record(&bytes, Encoding::Auto).unwrap();
        // The value composes on the way in, so compare against its NFC form.
        assert_eq!(parsed.subfield("245", 'a'), Some("Le pr\u{e9}sent /"));
        assert_eq!(parsed.control_number(), Some("ocm00000001"));
        assert_eq!(parsed.fields.len(), 2);
        assert_eq!(parsed.fields[1].ind1, '1');
        assert_eq!(parsed.fields[1].ind2, '0');
    }

    #[test]
    fn recomputes_the_leader_on_write() {
        let mut rec = record();
        rec.leader = "99999zzz z1234567 z 0000".to_string();
        let bytes = write_record(&rec, Encoding::Utf8).unwrap();
        let parsed = parse_record(&bytes, Encoding::Auto).unwrap();
        assert_eq!(&parsed.leader[0..5], format!("{:05}", bytes.len()));
        assert_eq!(&parsed.leader[5..9], "zzz ");
        assert_eq!(&parsed.leader[12..17], format!("{:05}", 24 + 2 * 12 + 1));
    }

    #[test]
    fn trusts_the_directory_over_a_lying_base_address() {
        let mut bytes = write_record(&record(), Encoding::Utf8).unwrap();
        bytes[12..17].copy_from_slice(b"00099");
        let parsed = parse_record(&bytes, Encoding::Auto).unwrap();
        assert_eq!(parsed.subfield("245", 'c'), Some("Anon."));
    }

    #[test]
    fn refuses_damaged_records_one_at_a_time() {
        let good = write_record(&record(), Encoding::Utf8).unwrap();
        let mut stream = b"short\x1d".to_vec();
        stream.extend_from_slice(&good);
        let results: Vec<_> = read_records(&stream, Encoding::Auto).collect();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0], Err(MarcError::ShortRecord { len: 5 }));
        assert!(results[1].is_ok());
    }

    #[test]
    fn reports_a_ragged_directory() {
        let mut bytes = write_record(&record(), Encoding::Utf8).unwrap();
        bytes.remove(30);
        assert!(matches!(
            parse_record(&bytes, Encoding::Auto),
            Err(MarcError::RaggedDirectory { .. })
        ));
    }

    #[test]
    fn reports_a_field_the_directory_places_past_the_end() {
        let mut bytes = write_record(&record(), Encoding::Utf8).unwrap();
        // Second directory entry's starting offset, pushed off the end.
        bytes[24 + 12 + 7..24 + 12 + 12].copy_from_slice(b"99999");
        assert!(matches!(
            parse_record(&bytes, Encoding::Auto),
            Err(MarcError::FieldOutOfRange { .. })
        ));
    }

    #[test]
    fn keeps_data_before_the_first_delimiter_out_of_the_subfields() {
        // A field whose indicators are followed by stray data.
        let raw = b"00052nam a2200037 a 4500245001400000\x1e10junk\x1faTitle\x1e\x1d";
        let parsed = parse_record(raw, Encoding::Utf8).unwrap();
        assert_eq!(parsed.fields[0].subfields.len(), 1);
        assert_eq!(parsed.subfield("245", 'a'), Some("Title"));
    }

    #[test]
    fn writes_normalized_forms_on_request() {
        let rec = record();
        let nfd = write_record_with(
            &rec,
            &WriteOptions {
                encoding: Encoding::Utf8,
                normalize: Normalization::Nfd,
            },
        )
        .unwrap();
        let nfc = write_record(&rec, Encoding::Utf8).unwrap();
        assert!(nfd.len() > nfc.len());
        // Both read back to the same NFC value.
        assert_eq!(
            parse_record(&nfd, Encoding::Auto).unwrap().subfield("245", 'a'),
            parse_record(&nfc, Encoding::Auto).unwrap().subfield("245", 'a')
        );
    }
}
