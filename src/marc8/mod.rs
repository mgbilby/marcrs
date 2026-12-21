//! MARC-8 to Unicode and back, over the full Library of Congress code
//! tables.
//!
//! MARC-8 is a stateful eight-bit encoding built on ISO 2022. Two halves of
//! the byte space are in play at once: **G0** for bytes below 0x80 and
//! **G1** for bytes above it. Each half has a *designated* character set,
//! Basic Latin in G0 and Extended Latin (ANSEL) in G1 to begin with, and an
//! escape sequence redesignates either half to any of LC's sets — including
//! EACC, the three-byte East Asian set, which is why a byte's meaning
//! cannot be decided without knowing what came before it.
//!
//! Two further properties matter as much as the tables:
//!
//! * **Combining marks come before the character they sit on**, the reverse
//!   of Unicode's order. The decoder buffers marks until a base character
//!   arrives, then writes the base first; the encoder does the opposite.
//! * **A few marks span two characters** (U+0361 and U+0360 join the letter
//!   on each side). ANSEL writes them as two halves, one before each
//!   letter, and only the first half carries a Unicode mapping.
//!
//! Decoding never fails. An unmappable byte, a truncated three-byte
//! sequence and an escape naming a set that does not exist all become
//! U+FFFD, because a reader that refused a record over one bad byte would
//! lose the other nine hundred good ones. Output is NFC.
//!
//! Encoding is lossy where it must be: a character in none of LC's sets is
//! written as an LC-guidelines numeric character reference, `&#xHHHH;`,
//! which decoders pass through as literal text for a consumer downstream to
//! resolve.

mod tables;

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::unicode;
use tables::{set_for, CharacterSet};

/// ISO 2022 final byte of Basic Latin, the G0 set a record starts in.
const ASCII_ISO: u8 = 0x42;
/// ISO 2022 final byte of Extended Latin (ANSEL), the starting G1 set.
const ANSEL_ISO: u8 = 0x45;
/// ISO 2022 final byte of EACC, the one multibyte set.
const EACC_ISO: u8 = 0x31;

const ESC: u8 = 0x1B;

/// Sets the encoder may designate into G0, in the order it tries them.
///
/// ASCII and ANSEL are tried first and are not listed. EACC comes last: it
/// carries precomposed forms of characters the dedicated alphabet sets also
/// carry, and a Cyrillic letter belongs in the Cyrillic set.
const ENCODER_SET_ORDER: [u8; 10] = [
    0x4E, // Basic Cyrillic
    0x51, // Extended Cyrillic
    0x32, // Basic Hebrew
    0x33, // Basic Arabic
    0x34, // Extended Arabic
    0x53, // Basic Greek
    0x62, // Subscripts
    0x70, // Superscripts
    0x67, // Greek Symbols
    EACC_ISO,
];

/// The two spanning ANSEL marks, and the byte that closes each of them.
/// The opening byte is in the ordinary combining table; the closing byte
/// maps to nothing on the way in, so only the encoder knows about it.
const SPANNING_SECOND: [(u32, u8); 2] = [(0x0361, 0xEC), (0x0360, 0xFB)];

/// The Library of Congress name of the set an escape sequence's final byte
/// designates, for reporting what a record actually asked for.
pub fn set_name(iso: u8) -> Option<&'static str> {
    set_for(iso).map(|set| set.name)
}

fn lookup(set: &CharacterSet, key: u32) -> Option<(u32, bool)> {
    set.codes
        .binary_search_by_key(&key, |code| code.0)
        .ok()
        .map(|at| (set.codes[at].1, set.codes[at].2))
}

fn ascii_set() -> &'static CharacterSet {
    set_for(ASCII_ISO).expect("Basic Latin is in the LC tables")
}

fn ansel_set() -> &'static CharacterSet {
    set_for(ANSEL_ISO).expect("ANSEL is in the LC tables")
}

/// Decode MARC-8 bytes to NFC Unicode. Never fails.
pub fn decode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len());
    let mut pending = String::new(); // marks waiting for their base
    let mut g0 = ascii_set();
    let mut g1 = ansel_set();

    // A base character is written, then the marks that preceded it.
    let emit = |out: &mut String, pending: &mut String, cp: u32, combining: bool| {
        let ch = char::from_u32(cp).unwrap_or(unicode::REPLACEMENT);
        if combining {
            pending.push(ch);
        } else {
            out.push(ch);
            out.push_str(pending);
            pending.clear();
        }
    };

    let mut i = 0;
    while i < data.len() {
        let byte = data[i];

        if byte == ESC {
            match parse_escape(&data[i..]) {
                Escape::Designate { half, iso, len } => {
                    match set_for(iso) {
                        Some(set) => {
                            if half == Half::G0 {
                                g0 = set;
                            } else {
                                g1 = set;
                            }
                        }
                        None => emit(&mut out, &mut pending, 0xFFFD, false),
                    }
                    i += len;
                }
                Escape::Unknown { len } => {
                    emit(&mut out, &mut pending, 0xFFFD, false);
                    i += len;
                }
            }
            continue;
        }
        // Control characters and the space keep their meaning under every
        // designation; the record's own delimiters live down here.
        if byte < 0x21 || byte == 0x7F {
            emit(&mut out, &mut pending, u32::from(byte), false);
            i += 1;
            continue;
        }
        // C1 controls and 0xFF are in no set in either half.
        if (0x80..0xA1).contains(&byte) || byte == 0xFF {
            emit(&mut out, &mut pending, 0xFFFD, false);
            i += 1;
            continue;
        }

        let set = if byte < 0x80 { g0 } else { g1 };
        if set.multibyte {
            if i + 2 < data.len() {
                let parts = [data[i] & 0x7F, data[i + 1] & 0x7F, data[i + 2] & 0x7F];
                let key = (u32::from(parts[0]) << 16)
                    | (u32::from(parts[1]) << 8)
                    | u32::from(parts[2]);
                let hit = if parts.iter().all(|b| (0x21..=0x7E).contains(b)) {
                    lookup(set, key)
                } else {
                    None
                };
                match hit {
                    // ucs 0 is LC's "maps to nothing": write neither.
                    Some((0, _)) => {}
                    Some((ucs, combining)) => emit(&mut out, &mut pending, ucs, combining),
                    None => emit(&mut out, &mut pending, 0xFFFD, false),
                }
                i += 3;
            } else {
                emit(&mut out, &mut pending, 0xFFFD, false);
                i = data.len();
            }
            continue;
        }
        if set.iso == ASCII_ISO && byte < 0x80 {
            emit(&mut out, &mut pending, u32::from(byte), false);
            i += 1;
            continue;
        }
        match lookup(set, u32::from(byte & 0x7F)) {
            Some((0, _)) => {}
            Some((ucs, combining)) => emit(&mut out, &mut pending, ucs, combining),
            None => emit(&mut out, &mut pending, 0xFFFD, false),
        }
        i += 1;
    }
    // Marks with no base to attach to are kept rather than dropped.
    out.push_str(&pending);
    unicode::nfc(&out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Half {
    G0,
    G1,
}

enum Escape {
    Designate { half: Half, iso: u8, len: usize },
    Unknown { len: usize },
}

/// Read one escape sequence starting at `data[0] == ESC`.
///
/// The intermediate bytes say which half is being redesignated and how wide
/// its characters are: `(` and `,` mean G0, `)` and `-` mean G1, and `$`
/// introduces the multibyte forms. LC also defines four single-byte
/// shorthands for the small technical sets, which name their set directly.
fn parse_escape(data: &[u8]) -> Escape {
    let mut j = 1;
    let half;
    match data.get(j) {
        Some(0x28) | Some(0x2C) => {
            // ESC ( F, ESC , F
            half = Half::G0;
            j += 1;
        }
        Some(0x29) | Some(0x2D) => {
            // ESC ) F, ESC - F
            half = Half::G1;
            j += 1;
        }
        Some(0x24) => {
            // ESC $ F and its G0/G1 variants: the multibyte designations.
            j += 1;
            match data.get(j) {
                Some(0x29) | Some(0x2D) => {
                    half = Half::G1;
                    j += 1;
                }
                Some(0x2C) => {
                    half = Half::G0;
                    j += 1;
                }
                _ => half = Half::G0,
            }
        }
        // ESC g, ESC b, ESC p: the shorthand designations. ESC s returns
        // G0 to Basic Latin.
        Some(&iso @ (0x67 | 0x62 | 0x70)) => {
            return Escape::Designate {
                half: Half::G0,
                iso,
                len: j + 1,
            }
        }
        Some(0x73) => {
            return Escape::Designate {
                half: Half::G0,
                iso: ASCII_ISO,
                len: j + 1,
            }
        }
        _ => return Escape::Unknown { len: (j + 1).min(data.len().max(1)) },
    }
    match data.get(j) {
        Some(&iso) => Escape::Designate {
            half,
            iso,
            len: j + 1,
        },
        None => Escape::Unknown { len: data.len() },
    }
}

// ---------------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------------

struct Reverse {
    /// Unicode -> ANSEL byte, spacing characters.
    ansel: HashMap<u32, u8>,
    /// Unicode -> ANSEL byte, combining marks.
    ansel_combining: HashMap<u32, u8>,
    /// Unicode -> (set, key) in the escape-designated sets, spacing.
    alt: HashMap<u32, (u8, u32)>,
    /// Unicode -> (set, key) in the escape-designated sets, combining.
    alt_combining: HashMap<u32, (u8, u32)>,
}

fn reverse() -> &'static Reverse {
    static REVERSE: OnceLock<Reverse> = OnceLock::new();
    REVERSE.get_or_init(|| {
        let mut rev = Reverse {
            ansel: HashMap::new(),
            ansel_combining: HashMap::new(),
            alt: HashMap::new(),
            alt_combining: HashMap::new(),
        };
        for &(key, ucs, combining) in ansel_set().codes {
            if ucs == 0 || !(0x21..=0x7E).contains(&key) {
                continue;
            }
            let byte = (key | 0x80) as u8;
            let table = if combining {
                &mut rev.ansel_combining
            } else {
                &mut rev.ansel
            };
            table.entry(ucs).or_insert(byte);
        }
        for iso in ENCODER_SET_ORDER {
            let Some(set) = set_for(iso) else { continue };
            for &(key, ucs, combining) in set.codes {
                if ucs == 0 || (!set.multibyte && !(0x21..=0x7E).contains(&key)) {
                    continue;
                }
                let table = if combining {
                    &mut rev.alt_combining
                } else {
                    &mut rev.alt
                };
                table.entry(ucs).or_insert((iso, key));
            }
        }
        rev
    })
}

/// What a base character can be written as.
enum Base {
    Ascii(u8),
    Ansel(u8),
    Alt(u8, u32),
}

fn base_form(c: char) -> Option<Base> {
    let cp = c as u32;
    if cp < 0x80 {
        return Some(Base::Ascii(cp as u8));
    }
    let rev = reverse();
    if let Some(&byte) = rev.ansel.get(&cp) {
        return Some(Base::Ansel(byte));
    }
    rev.alt.get(&cp).map(|&(iso, key)| Base::Alt(iso, key))
}

/// The Hangul syllable the jamo at `chars[at]` start, and how many they are.
///
/// NFD splits a syllable into its jamo, but EACC carries whole syllables, so
/// the composition is redone arithmetically for the lookup.
fn hangul_at(chars: &[char], at: usize) -> Option<(u32, usize)> {
    let lead = (chars[at] as u32).checked_sub(0x1100)?;
    if lead >= 19 {
        return None;
    }
    let vowel = (*chars.get(at + 1)? as u32).checked_sub(0x1161)?;
    if vowel >= 21 {
        return None;
    }
    let mut syllable = 0xAC00 + (lead * 21 + vowel) * 28;
    let mut consumed = 2;
    if let Some(&next) = chars.get(at + 2) {
        let trail = (next as u32).wrapping_sub(0x11A7);
        if trail > 0 && trail < 28 {
            syllable += trail;
            consumed = 3;
        }
    }
    Some((syllable, consumed))
}

struct Encoder {
    out: Vec<u8>,
    g0: u8,
}

impl Encoder {
    fn designate(&mut self, iso: u8) {
        if self.g0 == iso {
            return;
        }
        if iso == EACC_ISO {
            self.out.extend_from_slice(&[ESC, b'$', EACC_ISO]);
        } else {
            self.out.extend_from_slice(&[ESC, b'(', iso]);
        }
        self.g0 = iso;
    }

    fn emit_alt(&mut self, iso: u8, key: u32) {
        self.designate(iso);
        if iso == EACC_ISO {
            self.out.push((key >> 16) as u8);
            self.out.push((key >> 8) as u8);
            self.out.push(key as u8);
        } else {
            self.out.push(key as u8);
        }
    }

    /// A character in no LC set: LC's numeric character reference, in ASCII.
    fn ncr(&mut self, c: char) {
        self.designate(ASCII_ISO);
        self.out
            .extend_from_slice(format!("&#x{:X};", c as u32).as_bytes());
    }
}

/// Encode Unicode text as MARC-8.
///
/// The text is decomposed first, so that a precomposed letter can be
/// written as an ANSEL mark plus its base whatever form it arrived in. Marks
/// are written before their base, as MARC-8 requires. G0 is switched to
/// whichever LC set carries a character the default sets do not, and
/// returned to Basic Latin before any ASCII character and at the end.
pub fn encode(text: &str) -> Vec<u8> {
    let chars: Vec<char> = unicode::nfd(text).chars().collect();
    let mut enc = Encoder {
        out: Vec::with_capacity(chars.len()),
        g0: ASCII_ISO,
    };
    let rev = reverse();
    let spanning: HashMap<u32, u8> = SPANNING_SECOND.iter().copied().collect();

    let mut i = 0;
    // Marks that open the string have no base to precede: an NCR keeps them
    // where they are rather than attaching them to the wrong character.
    while i < chars.len() && unicode::combining_class(chars[i]) != 0 {
        enc.ncr(chars[i]);
        i += 1;
    }
    // The closing half of a spanning mark, owed before the next base.
    let mut owed: Option<u8> = None;

    while i < chars.len() {
        if let Some((syllable, consumed)) = hangul_at(&chars, i) {
            if let Some(&(iso, key)) = rev.alt.get(&syllable) {
                if let Some(byte) = owed.take() {
                    enc.out.push(byte);
                }
                enc.emit_alt(iso, key);
                i += consumed;
                continue;
            }
        }
        // The cluster: one base character and the marks that follow it.
        let mut end = i + 1;
        while end < chars.len() && unicode::combining_class(chars[end]) != 0 {
            end += 1;
        }
        let Some(base) = base_form(chars[i]) else {
            // Nothing in the cluster can be written: NCR it in NFD order.
            for &c in &chars[i..end] {
                enc.ncr(c);
            }
            i = end;
            continue;
        };
        if let Some(byte) = owed.take() {
            enc.out.push(byte);
        }
        let next_base_writable = end < chars.len() && base_form(chars[end]).is_some();

        let mut deferred: Vec<char> = Vec::new();
        for &mark in &chars[i + 1..end] {
            let cp = mark as u32;
            if let Some(&second) = spanning.get(&cp) {
                // Half a ligature is worse than none: only open one when
                // there is a base on the far side to close it against.
                if next_base_writable {
                    enc.out.push(rev.ansel_combining[&cp]);
                    owed = Some(second);
                } else {
                    deferred.push(mark);
                }
            } else if let Some(&byte) = rev.ansel_combining.get(&cp) {
                enc.out.push(byte);
            } else if let Some(&(iso, key)) = rev.alt_combining.get(&cp) {
                enc.emit_alt(iso, key);
            } else {
                deferred.push(mark);
            }
        }
        match base {
            Base::Ascii(byte) => {
                // Only the graphic range is affected by the designation.
                if (0x21..=0x7E).contains(&byte) {
                    enc.designate(ASCII_ISO);
                }
                enc.out.push(byte);
            }
            // ANSEL rides in G1 under whatever G0 is designated.
            Base::Ansel(byte) => enc.out.push(byte),
            Base::Alt(iso, key) => enc.emit_alt(iso, key),
        }
        for mark in deferred {
            enc.ncr(mark);
        }
        i = end;
    }
    enc.designate(ASCII_ISO);
    if enc.out == [ESC, b'(', ASCII_ISO] {
        return Vec::new(); // a designation and nothing to designate for
    }
    enc.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_lc_sets() {
        assert_eq!(set_name(ASCII_ISO), Some("Basic Latin (ASCII)"));
        assert_eq!(set_name(EACC_ISO), Some("Chinese, Japanese, Korean (EACC)"));
        assert_eq!(set_name(0x21), None);
    }

    #[test]
    fn decodes_ansel_marks_before_their_base() {
        // ANSEL 0xE2 is a combining acute, written before the 'e'.
        assert_eq!(decode(b"caf\xe2e"), "caf\u{e9}");
        assert_eq!(decode(b"plain"), "plain");
    }

    #[test]
    fn passes_control_bytes_and_space_through() {
        assert_eq!(decode(b"a b"), "a b");
        assert_eq!(decode(&[0x09]), "\u{9}");
    }

    #[test]
    fn follows_escape_designations() {
        // ESC ( N designates Basic Cyrillic in G0, where 0x61 and 0x62 are
        // A and Be; ESC ( B returns G0 to Basic Latin.
        let cyrillic = decode(b"\x1b(Nab\x1b(BAB");
        assert_eq!(cyrillic, "\u{410}\u{411}AB");
    }

    #[test]
    fn replaces_what_it_cannot_map() {
        assert_eq!(decode(&[0x80]), "\u{fffd}");
        assert_eq!(decode(&[0xFF]), "\u{fffd}");
        // An escape naming no set, and a truncated one.
        assert_eq!(decode(&[ESC, b'(', 0x21]), "\u{fffd}");
        assert_eq!(decode(&[ESC]), "\u{fffd}");
    }

    #[test]
    fn decodes_three_byte_eacc() {
        // ESC $ 1 designates EACC in G0; 0x213121 is one CJK character.
        let text = decode(&[ESC, b'$', b'1', 0x21, 0x31, 0x21]);
        assert_eq!(text.chars().count(), 1);
        assert!(text.chars().next().unwrap() as u32 > 0x2000);
        // A truncated three-byte sequence is one replacement, not a panic.
        assert_eq!(decode(&[ESC, b'$', b'1', 0x21, 0x31]), "\u{fffd}");
    }

    #[test]
    fn encodes_back_to_the_bytes_it_decoded() {
        for text in [
            "plain ascii",
            "caf\u{e9}",
            "\u{410}\u{411}\u{412}",         // Cyrillic
            "\u{5d0}\u{5d1}",                 // Hebrew
            "\u{3b1}\u{3b2}\u{3b3}",          // Greek
            "na\u{ef}ve r\u{e9}sum\u{e9}",
            "\u{4e00}\u{4e8c}",               // CJK, through EACC
            "\u{ac01}",                       // a Hangul syllable
        ] {
            let bytes = encode(text);
            assert_eq!(decode(&bytes), unicode::nfc(text), "round trip of {text:?}");
        }
    }

    #[test]
    fn writes_a_character_reference_for_what_it_cannot_encode() {
        let bytes = encode("\u{1f600}");
        assert_eq!(bytes, b"&#x1F600;");
    }

    #[test]
    fn encodes_nothing_for_empty_input() {
        assert!(encode("").is_empty());
    }

    #[test]
    fn returns_g0_to_ascii_at_the_end() {
        let bytes = encode("\u{410}");
        assert_eq!(&bytes[bytes.len() - 3..], &[ESC, b'(', ASCII_ISO]);
    }

    #[test]
    fn splits_a_spanning_ligature_around_its_two_letters() {
        // U+0361 joins the two letters it sits between; ANSEL writes it as
        // an opening byte before the first and a closing byte before the
        // second.
        let bytes = encode("t\u{361}s");
        assert_eq!(bytes, vec![0xEB, b't', 0xEC, b's']);
        assert_eq!(decode(&bytes), "t\u{361}s");
    }

    #[test]
    fn will_not_open_a_ligature_it_cannot_close() {
        let bytes = encode("t\u{361}");
        assert_eq!(bytes, b"t&#x361;");
    }
}
