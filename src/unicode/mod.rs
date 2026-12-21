//! UTF-8 decoding and the canonical Unicode normalizations (UAX #15).
//!
//! MARC values arrive as bytes in several encodings and have to leave as
//! comparable text, so every reader in this crate funnels its values
//! through here.  The tables in `tables` are generated from the Unicode
//! Character Database by `tools/gen_unicode_tables.py`; the algorithms are
//! written from UAX #15.
//!
//! Only the *canonical* forms are implemented.  NFKC and NFKD would change
//! what a catalog record says (ligatures split, superscripts flattened) and
//! have no place in a MARC pipeline.

mod tables;

use tables::{CCC, COMP, DECOMP};

/// Replacement character, emitted for every byte that cannot begin a
/// well-formed UTF-8 sequence.
pub const REPLACEMENT: char = '\u{FFFD}';

// Hangul syllables decompose and compose arithmetically (UAX #15, 3.12).
const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

/// Canonical combining class of `c`; 0 for a starter.
pub fn combining_class(c: char) -> u8 {
    let cp = c as u32;
    match CCC.binary_search_by_key(&cp, |e| e.0) {
        Ok(i) => CCC[i].1,
        Err(_) => 0,
    }
}

/// The primary composite of `a` and `b`, if the pair has one.
fn compose_pair(a: char, b: char) -> Option<char> {
    let (x, y) = (a as u32, b as u32);
    // Hangul first: it is arithmetic and absent from the table.
    if (L_BASE..L_BASE + L_COUNT).contains(&x) && (V_BASE..V_BASE + V_COUNT).contains(&y) {
        let s = S_BASE + ((x - L_BASE) * V_COUNT + (y - V_BASE)) * T_COUNT;
        return char::from_u32(s);
    }
    if (S_BASE..S_BASE + S_COUNT).contains(&x)
        && (x - S_BASE) % T_COUNT == 0
        && (T_BASE + 1..T_BASE + T_COUNT).contains(&y)
    {
        return char::from_u32(x + (y - T_BASE));
    }
    let start = COMP.partition_point(|e| (e.0, e.1) < (x, y));
    COMP.get(start)
        .filter(|e| e.0 == x && e.1 == y)
        .and_then(|e| char::from_u32(e.2))
}

/// Append the full canonical decomposition of `c` to `out`.
fn decompose_into(c: char, out: &mut Vec<char>) {
    let cp = c as u32;
    if (S_BASE..S_BASE + S_COUNT).contains(&cp) {
        let index = cp - S_BASE;
        let (l, v, t) = (
            L_BASE + index / N_COUNT,
            V_BASE + (index % N_COUNT) / T_COUNT,
            index % T_COUNT,
        );
        for part in [Some(l), Some(v), (t != 0).then_some(T_BASE + t)]
            .into_iter()
            .flatten()
        {
            if let Some(c) = char::from_u32(part) {
                out.push(c);
            }
        }
        return;
    }
    match DECOMP.binary_search_by_key(&cp, |e| e.0) {
        // Table sequences are already recursive and canonically ordered.
        Ok(i) => out.extend(DECOMP[i].1.iter().filter_map(|&u| char::from_u32(u))),
        Err(_) => out.push(c),
    }
}

/// Reorder each run of non-starters by combining class, stably.
fn canonical_order(chars: &mut [char]) {
    for i in 1..chars.len() {
        let cc = combining_class(chars[i]);
        if cc == 0 {
            continue;
        }
        let mut j = i;
        while j > 0 && combining_class(chars[j - 1]) > cc {
            chars.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// Canonical decomposition (NFD).
pub fn nfd(s: &str) -> String {
    if s.is_ascii() {
        return s.to_string(); // see `ascii_is_a_fixed_point`
    }
    let mut chars = Vec::with_capacity(s.len());
    for c in s.chars() {
        decompose_into(c, &mut chars);
    }
    canonical_order(&mut chars);
    chars.into_iter().collect()
}

/// Canonical decomposition followed by canonical composition (NFC).
///
/// ASCII text is returned unchanged. That is not an optimization with a
/// caveat: no ASCII character has a canonical decomposition, none has a
/// nonzero combining class, and no pair of them composes, so both
/// normalizations are the identity there. `ascii_is_a_fixed_point` checks
/// all three against the generated tables, so the shortcut cannot outlive
/// its justification.
pub fn nfc(s: &str) -> String {
    if s.is_ascii() {
        return s.to_string();
    }
    let mut chars = Vec::with_capacity(s.len());
    for c in s.chars() {
        decompose_into(c, &mut chars);
    }
    canonical_order(&mut chars);

    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    // Index of the starter a following character may compose with, and the
    // combining class of the last character written after it (-1 while the
    // starter is still the last thing written).
    let mut starter: Option<usize> = None;
    let mut last_cc: i16 = -1;
    for c in chars {
        let cc = i16::from(combining_class(c));
        if let Some(at) = starter {
            // A character is blocked from its starter unless every
            // character between them has a strictly lower class.
            // `last_cc == -1` (nothing written since the starter) sorts
            // below every class, so a starter pair composes too.
            if last_cc < cc {
                if let Some(joined) = compose_pair(out[at], c) {
                    out[at] = joined;
                    continue;
                }
            }
        }
        out.push(c);
        if cc == 0 {
            starter = Some(out.len() - 1);
            last_cc = -1;
        } else {
            last_cc = cc;
        }
    }
    out.into_iter().collect()
}

/// Decode UTF-8, replacing every byte that cannot begin a well-formed,
/// shortest-form, non-surrogate sequence with [`REPLACEMENT`].
///
/// One replacement per rejected byte, and the scan resumes at the very next
/// byte: a truncated three-byte sequence therefore yields as many
/// replacements as it has bytes.  Predictable beats clever here, because a
/// MARC directory counts bytes and a reader that silently swallowed a
/// different number of them would misreport where a field ends.
pub fn decode_utf8_lossy(bytes: &[u8]) -> String {
    // The common case is that the whole slice is already valid.
    if let Ok(s) = core::str::from_utf8(bytes) {
        return s.to_string();
    }
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let width = match b {
            0x00..=0x7F => 1,
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => 0, // continuation byte, overlong lead, or out of range
        };
        if width == 1 {
            out.push(b as char);
            i += 1;
            continue;
        }
        if width == 0 || i + width > bytes.len() {
            out.push(REPLACEMENT);
            i += 1;
            continue;
        }
        match core::str::from_utf8(&bytes[i..i + width]) {
            Ok(s) => {
                out.push_str(s);
                i += width;
            }
            Err(_) => {
                out.push(REPLACEMENT);
                i += 1;
            }
        }
    }
    out
}

/// Decode bytes as ISO 8859-1, which cannot fail — the reading of a leader,
/// whose 24 positions are byte positions whatever the record's encoding is.
pub fn decode_latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composes_latin_diacritics() {
        assert_eq!(nfc("e\u{301}"), "\u{e9}");
        assert_eq!(nfd("\u{e9}"), "e\u{301}");
        assert_eq!(nfc("A\u{30a}"), "\u{c5}");
    }

    #[test]
    fn orders_marks_by_combining_class() {
        // Cedilla (202) must sort before acute (230) whatever order it
        // arrives in, and the pair then composes to U+1E09.
        assert_eq!(nfc("c\u{301}\u{327}"), "\u{1e09}");
        assert_eq!(nfd("\u{1e09}"), "c\u{327}\u{301}");
    }

    #[test]
    fn leaves_excluded_composites_decomposed() {
        // U+0344 is a composition exclusion (non-starter decomposition).
        assert_eq!(nfc("\u{344}"), "\u{308}\u{301}");
        // U+2126 OHM SIGN is a singleton decomposition: never recomposed.
        assert_eq!(nfc("\u{2126}"), "\u{3a9}");
    }

    #[test]
    fn handles_hangul_arithmetically() {
        assert_eq!(nfd("\u{ac01}"), "\u{1100}\u{1161}\u{11a8}");
        assert_eq!(nfc("\u{1100}\u{1161}\u{11a8}"), "\u{ac01}");
        assert_eq!(nfc("\u{1100}\u{1161}"), "\u{ac00}");
    }

    #[test]
    fn recomposition_is_idempotent() {
        for s in ["", "plain", "\u{fb01}", "\u{4e00}", "e\u{301}\u{327}"] {
            assert_eq!(nfc(&nfc(s)), nfc(s));
            assert_eq!(nfd(&nfd(s)), nfd(s));
        }
    }

    #[test]
    fn ascii_is_a_fixed_point() {
        // The property the ASCII shortcut in `nfc` and `nfd` rests on,
        // read out of the tables rather than assumed.
        assert!(
            CCC.iter().all(|&(cp, _)| cp >= 0x80),
            "an ASCII character has a combining class"
        );
        assert!(
            DECOMP.iter().all(|&(cp, _)| cp >= 0x80),
            "an ASCII character has a canonical decomposition"
        );
        assert!(
            COMP.iter().all(|&(a, b, _)| a >= 0x80 || b >= 0x80),
            "two ASCII characters compose"
        );
        for s in ["", "plain ascii", "245$a Title / 650", "\t\n\r\u{7f}"] {
            assert_eq!(nfc(s), s);
            assert_eq!(nfd(s), s);
        }
    }

    #[test]
    fn replaces_bad_utf8_byte_by_byte() {
        assert_eq!(decode_utf8_lossy(b"ok"), "ok");
        assert_eq!(decode_utf8_lossy(&[0xC3, 0xA9]), "\u{e9}");
        assert_eq!(decode_utf8_lossy(&[0xFF]), "\u{fffd}");
        assert_eq!(decode_utf8_lossy(&[0xC3]), "\u{fffd}");
        // Overlong encoding of '/' and a lone surrogate are both rejected.
        assert_eq!(decode_utf8_lossy(&[0xC0, 0xAF]), "\u{fffd}\u{fffd}");
        assert_eq!(decode_utf8_lossy(&[0xED, 0xA0, 0x80]), "\u{fffd}\u{fffd}\u{fffd}");
    }

    #[test]
    fn latin1_maps_every_byte() {
        assert_eq!(decode_latin1(&[0x41, 0xE9, 0x20]).chars().count(), 3);
        assert_eq!(decode_latin1(&[0xFF]), "\u{ff}");
    }
}
