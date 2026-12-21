#!/usr/bin/env python3
"""Generate src/unicode/tables.rs -- the canonical-normalization data this
crate's UAX #15 implementation walks.

The crate carries no dependencies, so the Unicode Character Database has to
arrive as generated Rust source rather than as a crate.  This script is a
build-time tool, not a runtime dependency: nothing it produces is fetched or
parsed at run time.

Three tables come out of it:

  CCC     every code point with a nonzero Canonical_Combining_Class,
          sorted by code point;
  COMP    the primary composites -- canonical decompositions of exactly two
          characters whose first character is a starter, minus the
          composition exclusions -- sorted by (first, second);
  DECOMP  the full (recursive, canonically ordered) canonical decomposition
          of every code point that has a canonical decomposition mapping,
          sorted by code point.  Hangul is algorithmic and absent on
          purpose.

Sources, in order of preference:

  --ucd-dir DIR   UnicodeData.txt from the UCD (field 3 is the combining
                  class, field 5 the decomposition mapping), with
                  CompositionExclusions.txt beside it when present;
  --from-python   Python's own unicodedata module.

Either way the resulting UCD version is written into the generated file's
header comment, and --expect-version refuses to generate from a different
one.  The extension this crate checks itself against pins UCD 14.0.0.

Composition exclusions are derived rather than read where the file is
absent: a two-character canonical decomposition that does not recompose
under NFC is excluded, which is precisely UAX #15's full exclusion set
(script-specifics, singletons, and non-starter decompositions alike).

    python3 tools/gen_unicode_tables.py --from-python
    python3 tools/gen_unicode_tables.py --ucd-dir /path/to/ucd
    python3 tools/gen_unicode_tables.py --from-python --check src/unicode/tables.rs
"""
from __future__ import annotations

import argparse
import os
import pathlib
import sys
import unicodedata

HANGUL_S_BASE, HANGUL_S_COUNT = 0xAC00, 11172
MAX_CP = 0x110000


def from_python():
    """(version, ccc, decomp_mapping, exclusions_or_None)."""
    ccc = {}
    mapping = {}
    for cp in range(MAX_CP):
        ch = chr(cp)
        c = unicodedata.combining(ch)
        if c:
            ccc[cp] = c
        d = unicodedata.decomposition(ch)
        if d and not d.startswith("<"):
            mapping[cp] = [int(part, 16) for part in d.split()]
    return unicodedata.unidata_version, ccc, mapping, None


def from_ucd(ucd_dir):
    ccc = {}
    mapping = {}
    with open(os.path.join(ucd_dir, "UnicodeData.txt"), encoding="utf-8") as fh:
        for line in fh:
            parts = line.rstrip("\n").split(";")
            if len(parts) < 6:
                continue
            cp = int(parts[0], 16)
            if parts[3] and parts[3] != "0":
                ccc[cp] = int(parts[3])
            decomp = parts[5].strip()
            if decomp and not decomp.startswith("<"):
                mapping[cp] = [int(x, 16) for x in decomp.split()]
    exclusions = None
    path = os.path.join(ucd_dir, "CompositionExclusions.txt")
    if os.path.exists(path):
        exclusions = set()
        with open(path, encoding="utf-8") as fh:
            for line in fh:
                line = line.split("#", 1)[0].strip()
                if line:
                    exclusions.add(int(line.split()[0], 16))
    version = "unknown"
    readme = os.path.join(ucd_dir, "ReadMe.txt")
    if os.path.exists(readme):
        with open(readme, encoding="utf-8", errors="replace") as fh:
            for line in fh:
                if "Version" in line:
                    for word in line.split():
                        if word.count(".") == 2 and word[0].isdigit():
                            version = word.rstrip(",")
                            break
                    break
    return version, ccc, mapping, exclusions


def full_decomposition(cp, mapping, ccc):
    """Recursive canonical decomposition, canonically ordered."""
    out = []
    stack = [cp]
    while stack:
        c = stack.pop()
        sub = mapping.get(c)
        if sub:
            stack.extend(reversed(sub))
        else:
            out.append(c)
    # Canonical ordering: a stable sort of each run of non-starters by class.
    i = 1
    while i < len(out):
        cc = ccc.get(out[i], 0)
        if cc:
            j = i
            while j > 0 and ccc.get(out[j - 1], 0) > cc:
                out[j - 1], out[j] = out[j], out[j - 1]
                j -= 1
        i += 1
    return out


def build(ccc, mapping, exclusions):
    decomp = {}
    for cp in mapping:
        if HANGUL_S_BASE <= cp < HANGUL_S_BASE + HANGUL_S_COUNT:
            continue
        decomp[cp] = full_decomposition(cp, mapping, ccc)

    comp = {}
    for cp, seq in mapping.items():
        if HANGUL_S_BASE <= cp < HANGUL_S_BASE + HANGUL_S_COUNT:
            continue
        if len(seq) != 2 or ccc.get(seq[0], 0) != 0:
            continue  # singletons and non-starter decompositions never compose
        if exclusions is not None:
            if cp in exclusions:
                continue
        elif unicodedata.normalize("NFC", chr(seq[0]) + chr(seq[1])) != chr(cp):
            continue  # behaviourally excluded
        comp[(seq[0], seq[1])] = cp
    return decomp, comp


def render(version, ccc, decomp, comp, source):
    lines = [
        "// Generated by tools/gen_unicode_tables.py from %s (UCD %s)."
        % (source, version),
        "// Do not edit by hand; regenerate instead.",
        "//",
        "// CCC:    code points with a nonzero canonical combining class, by code point.",
        "// COMP:   primary composites (first, second, composed), by (first, second).",
        "// DECOMP: full canonical decompositions, canonically ordered, by code point.",
        "",
        "pub(crate) static CCC: &[(u32, u8)] = &[",
    ]
    row = []
    for cp in sorted(ccc):
        row.append("(0x%X,%d)" % (cp, ccc[cp]))
        if len(row) == 8:
            lines.append("    " + ",".join(row) + ",")
            row = []
    if row:
        lines.append("    " + ",".join(row) + ",")
    lines.append("];")
    lines.append("")

    lines.append("pub(crate) static COMP: &[(u32, u32, u32)] = &[")
    row = []
    for (a, b) in sorted(comp):
        row.append("(0x%X,0x%X,0x%X)" % (a, b, comp[(a, b)]))
        if len(row) == 4:
            lines.append("    " + ",".join(row) + ",")
            row = []
    if row:
        lines.append("    " + ",".join(row) + ",")
    lines.append("];")
    lines.append("")

    lines.append("pub(crate) static DECOMP: &[(u32, &[u32])] = &[")
    for cp in sorted(decomp):
        seq = ",".join("0x%X" % c for c in decomp[cp])
        lines.append("    (0x%X, &[%s])," % (cp, seq))
    lines.append("];")
    return "\n".join(lines) + "\n"


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    src = ap.add_mutually_exclusive_group(required=True)
    src.add_argument("--ucd-dir", metavar="DIR",
                     help="directory holding UnicodeData.txt")
    src.add_argument("--from-python", action="store_true",
                     help="read the tables out of Python's unicodedata module")
    ap.add_argument("-o", "--out", default="src/unicode/tables.rs",
                    help="where to write the generated Rust (default: %(default)s)")
    ap.add_argument("--expect-version", metavar="V",
                    help="refuse to generate from any other UCD version")
    ap.add_argument("--check", metavar="PATH",
                    help="compare against PATH instead of writing; exit 1 on a difference")
    args = ap.parse_args()

    if args.from_python:
        version, ccc, mapping, exclusions = from_python()
        source = "Python's unicodedata module"
    else:
        version, ccc, mapping, exclusions = from_ucd(args.ucd_dir)
        source = "the Unicode Character Database"
    if args.expect_version and version != args.expect_version:
        sys.exit("UCD version %s, expected %s" % (version, args.expect_version))

    decomp, comp = build(ccc, mapping, exclusions)
    text = render(version, ccc, decomp, comp, source)

    if args.check:
        have = pathlib.Path(args.check).read_text(encoding="utf-8")
        if have == text:
            print("OK: %s is exactly what this script generates" % args.check)
            return
        sys.exit("MISMATCH: %s differs from the generated tables" % args.check)

    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(text, encoding="utf-8")
    print("%s: %d combining classes, %d composites, %d decompositions (UCD %s)"
          % (out, len(ccc), len(comp), len(decomp), version))


if __name__ == "__main__":
    main()
