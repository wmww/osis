#!/usr/bin/env python3
"""Tests tools/spec_remap.py on fabricated text and a fabricated table: moves, subsections carried,
splits chosen by anchor, bare sections read by paragraph and file default, outside sections left
alone, unplaced citations listed. Exit 1 on a mismatch."""
import os, sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import spec_remap

TABLE = [
    ("spec/a.md", "4", "spec/b.md", "2", None),              # moves whole, subsections along
    ("spec/a.md", "4.3", "spec/c.md", "1", None),            # but one subsection goes elsewhere
    ("spec/a.md", "5", "spec/b.md", "3", ["Freezing", "frozen keyset"]),
    ("spec/a.md", "5", "spec/c.md", "4", ["Floors"]),
    ("spec/a.md", "5", "spec/a.md", "2", None),              # what no phrase names stays in a
    ("spec/a.md", "6", "spec/b.md", "5", ["Holders"]),
    ("spec/a.md", "6", "spec/c.md", "6", ["Seal"]),          # no default: an unmatched anchor is not placed
]
ROWS = spec_remap.index(TABLE)

failed = 0


def check(name, path, text, want, missed=()):
    global failed
    got, miss = spec_remap.remap(path, text, ROWS)
    miss = [c for _, c, _ in miss]
    if got != want or miss != list(missed):
        failed += 1
        print(f"FAIL {name}:\n  got    {got!r}\n  want   {want!r}\n  missed {miss} want {list(missed)}")


check("move", "notes/n.md", "see spec/a.md §4 (anchor).", "see spec/b.md §2 (anchor).")
check("subsection along", "notes/n.md", "spec/a.md §4.2, x", "spec/b.md §2.2, x")
check("exact subsection first", "notes/n.md", "spec/a.md §4.3", "spec/c.md §1")
check("untouched", "notes/n.md", "spec/a.md §1 and spec/z.md §4", "spec/a.md §1 and spec/z.md §4")
check("split by paren", "notes/n.md", "spec/a.md §5 (a frozen keyset names it)", "spec/b.md §3 (a frozen keyset names it)")
check("split by following words", "notes/n.md", "spec/a.md §5 Floors: the carry", "spec/c.md §4 Floors: the carry")
check("split anchor wrapped", "core/x.rs", "/// as spec/a.md §5\n/// Floors says", "/// as spec/c.md §4\n/// Floors says")
check("split default", "notes/n.md", "spec/a.md §5 (names)", "spec/a.md §2 (names)")
check("split not placed", "notes/n.md", "spec/a.md §6 (blocked)", "spec/a.md §6 (blocked)", ["spec/a.md §6"])
check("split subsection not placed", "notes/n.md", "spec/a.md §6.1 Holders", "spec/a.md §6.1 Holders", ["spec/a.md §6.1"])
# a bare § reads as the last file cited in its paragraph; a rewrite names the file when it changes
check("bare after explicit", "notes/n.md", "spec/a.md §1, §4 and §3", "spec/a.md §1, spec/b.md §2 and spec/a.md §3")
check("bare follows the new file", "notes/n.md", "spec/a.md §4.1 and §4.2", "spec/b.md §2.1 and §2.2")
check("paragraph ends the file", "notes/n.md", "spec/a.md §1\n\nsee §4", "spec/a.md §1\n\nsee §4")
check("spec file default", "spec/a.md", "# A\nas §4 says; spec/z.md §1, §4", "# A\nas spec/b.md §2 says; spec/z.md §1, §4")
check("rust header default", "core/x.rs", "//! spec/a.md §1\n\n// §4 (anchor)\n#[test]\nfn t() {}\n// §4",
      "//! spec/a.md §1\n\n// spec/b.md §2 (anchor)\n#[test]\nfn t() {}\n// spec/b.md §2")
check("outside sections", "notes/n.md", "RFC 8949 §4 and notes/x.md §4", "RFC 8949 §4 and notes/x.md §4")
check("range", "notes/n.md", "spec/a.md §3-§4", "spec/a.md §3-spec/b.md §2")

if spec_remap.remap("notes/n.md", "spec/a.md §4", {})[0] != "spec/a.md §4":
    failed += 1
    print("FAIL empty table changes text")

sys.exit(1 if failed else 0)
