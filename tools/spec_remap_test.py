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
    ("spec/a.md", "5", "spec/c.md", "5", ["Floors carried"]),  # a longer phrase over a prefix
    ("spec/a.md", "5", "spec/a.md", "2", None),              # what no phrase names stays in a
    ("spec/a.md", "6", "spec/b.md", "5", ["Holders"]),
    ("spec/a.md", "6", "spec/c.md", "6", ["Seal"]),          # no default: an unmatched anchor is not placed
    ("spec/a.md", "7", "spec/a.md", "3", ["Lost"]),
    ("spec/a.md", "7", "spec/a.md", "7", None),              # stays: its later subsections stay too
    ("spec/d.md", "2", "spec/d.md", "3", None),              # d renumbered: §2-§3 to §3-§4
    ("spec/d.md", "3", "spec/d.md", "4", None),
    ("spec/d.md", "5", "spec/e.md", "1", None),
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
check("longest phrase wins", "notes/n.md", "spec/a.md §5 Floors carried along", "spec/c.md §5 Floors carried along")
check("split anchor wrapped", "core/x.rs", "/// as spec/a.md §5\n/// Floors says", "/// as spec/c.md §4\n/// Floors says")
check("paren name first", "notes/n.md", "spec/a.md §5 (Floors: a frozen keyset is carried)", "spec/c.md §4 (Floors: a frozen keyset is carried)")
check("paren text when the name names none", "notes/n.md", "spec/a.md §5 (names: a frozen keyset)", "spec/b.md §3 (names: a frozen keyset)")
check("split default", "notes/n.md", "spec/a.md §5 (names)", "spec/a.md §2 (names)")
check("split not placed", "notes/n.md", "spec/a.md §6 (blocked)", "spec/a.md §6 (blocked)", ["spec/a.md §6"])
check("split subsection not placed", "notes/n.md", "spec/a.md §6.1 Holders", "spec/a.md §6.1 Holders", ["spec/a.md §6.1"])
# a bare § reads as the last file cited in its paragraph; a rewrite names the file when it changes
check("bare after explicit", "notes/n.md", "spec/a.md §1, §4 and §3", "spec/a.md §1, spec/b.md §2 and spec/a.md §3")
check("bare follows the new file", "notes/n.md", "spec/a.md §4.1 and §4.2", "spec/b.md §2.1 and §2.2")
check("paragraph ends the file", "notes/n.md", "spec/a.md §1\n\nsee §4", "spec/a.md §1\n\nsee §4")
# in a spec file a bare § is its own, but where it continues a list
check("spec file default", "spec/a.md", "# A\nas §4 says; spec/z.md §1 (x), §4", "# A\nas spec/b.md §2 says; spec/z.md §1 (x), spec/b.md §2")
check("spec file list", "spec/b.md", "spec/a.md §4 and §1; spec/z.md §1-§4", "spec/b.md §2 and spec/a.md §1; spec/z.md §1-§4")
check("rust header default", "core/x.rs", "//! spec/a.md §1\n\n// §4 (anchor)\n#[test]\nfn t() {}\n// §4",
      "//! spec/a.md §1\n\n// spec/b.md §2 (anchor)\n#[test]\nfn t() {}\n// spec/b.md §2")
check("outside sections", "notes/n.md", "RFC 8949 §4 and notes/x.md §4", "RFC 8949 §4 and notes/x.md §4")
check("outside lists", "core/x.rs", "//! spec/a.md §1 and notes/x.md §2, §4; draft-x-03 §4", "//! spec/a.md §1 and notes/x.md §2, §4; draft-x-03 §4")
check("wrapped path", "core/x.rs", "//! spec/z.md §1\n\n/// as (spec/a.md\n/// §4.1): x\n/// §3",
      "//! spec/z.md §1\n\n/// as (spec/b.md\n/// §2.1): x\n/// spec/a.md §3")
check("wrapped path kept", "notes/n.md", "as spec/a.md\n§1 and §4", "as spec/a.md\n§1 and spec/b.md §2")
check("wrapped split anchor", "notes/n.md", "as spec/a.md\n§5 (a long anchor,\nmore of it,\nFloors at last)",
      "as spec/c.md\n§4 (a long anchor,\nmore of it,\nFloors at last)")
check("wrapped note path", "core/x.rs", "//! spec/a.md §1\n\n/// as spec/a.md §1 and notes/x.md\n/// §4 Cutoff",
      "//! spec/a.md §1\n\n/// as spec/a.md §1 and notes/x.md\n/// §4 Cutoff")
check("tla section", "core/t/M.tla", "\\* as spec/a.md \\S 4.2 and \\S 4\n\\* (spec/a.md\n\\* \\S 5 Floors)",
      "\\* as spec/b.md \\S 2.2 and \\S 2\n\\* (spec/c.md\n\\* \\S 4 Floors)")
check("tla mark only in tla", "tools/x.py", "# spec/a.md \\S 4", "# spec/a.md \\S 4")
check("attribute keeps the paragraph", "core/x.rs", "//! spec/z.md §1\n// spec/a.md §1\n#[test]\n// §4\nfn t() {}",
      "//! spec/z.md §1\n// spec/a.md §1\n#[test]\n// spec/b.md §2\nfn t() {}")
check("range far end not placed", "notes/n.md", "spec/a.md §4.1-4.2 and spec/a.md §1-2", "spec/a.md §4.1-4.2 and spec/a.md §1-2", ["spec/a.md §4.1"])
check("range with an end that moves", "notes/n.md", "spec/a.md §3-§4", "spec/a.md §3-§4", ["spec/a.md §4"])
check("range, both ends move", "notes/n.md", "spec/d.md §2-§3, x", "spec/d.md §3-§4, x")
check("range, far end moves", "notes/n.md", "spec/d.md §1-§2", "spec/d.md §1-§3")
check("range, ends to two files", "notes/n.md", "spec/d.md §3-§5", "spec/d.md §3-§5", ["spec/d.md §5"])
check("range, a split end", "notes/n.md", "spec/a.md §4-§5", "spec/a.md §4-§5", ["spec/a.md §5"])

got = spec_remap.remap("notes/n.md", "spec/a.md §4.1, §4.9 and spec/q.md §1", ROWS, {"spec/a.md": {"4", "4.1"}})
if got != ("spec/b.md §2.1, spec/a.md §4.9 and spec/q.md §1", [(1, "spec/a.md §4.9", "no such section at HEAD"), (1, "spec/q.md §1", "no such section at HEAD")]):
    failed += 1
    print(f"FAIL a section not at HEAD: {got}")

check("staying split keeps subsections", "notes/n.md", "spec/a.md §7.2 and spec/a.md §6.1", "spec/a.md §7.2 and spec/a.md §6.1", ["spec/a.md §6.1"])

if spec_remap.remap("notes/n.md", "spec/a.md §4", {})[0] != "spec/a.md §4":
    failed += 1
    print("FAIL empty table changes text")

sys.exit(1 if failed else 0)
