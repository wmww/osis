#!/usr/bin/env python3
"""Spec citation remap (issues/spec-rewrite.md, Citations kept consistent): rewrites every citation
of a moved spec section across the tree from TABLE, old (file, §) to new (file, §).

A citation is `spec/<file>.md §N[.M]`, or a bare `§N[.M]` meaning the last file cited before it in
the same paragraph (a run of lines without a blank one; in Rust, a run of comment lines), else the
file's own default: a spec file itself, a Rust file the first spec file of its `//!` header (as
tools/spec_map.py reads them). A section of an outside standard or a note (`RFC 8949 §4.2`,
`notes/x.md §2`) is no citation.

Lookup: rows for the exact (file, §) first; else the nearest enclosing section's rows, when it moves
whole (one row), take its subsections along (`§4.2` under `§4 -> §7` becomes `§7.2`). Several rows
for one old section split it: each target names phrases, and the citation goes to the one target
whose phrase its anchor text holds (the parenthesis right after the number, else the text that
follows it, which must start with the phrase; both read on into the next line, as a comment wraps).
A target with phrases None takes what no other matches. Anything else is listed as not placed, and left as it was.

A rewritten citation names its file whenever the file differs from the last one named in the new
text of its paragraph, so a later bare `§` still reads as meant.

Skipped: human-owned files, docs/ (may lag), this tool and its test.
Usage (repo root):
  python3 tools/spec_remap.py           rewrite the tree; list what it cannot place (exit 1 if any)
  python3 tools/spec_remap.py --check   list what it would change and cannot place; write nothing
Tests: tools/spec_remap_test.py. Deleted with TABLE once the spec rewrite is done."""
import os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# (old file, old §, new file, new §, phrases): one row per target. Several rows for one old section
# split it by anchor phrase (a list of strings; None: what no other row's phrase matches).
TABLE = []

SKIP = ("README.md", "CLAUDE.md", "AGENTS.md", "vision/", "docs/", "tools/spec_remap.py", "tools/spec_remap_test.py")
NUM = r"\d+(?:\.\d+)*"
# a spec path right before a section, or a section alone
TOKEN = re.compile(rf"(?:(spec/[\w-]+\.md)[ \t]+)?§ ?({NUM})")
OUTSIDE = re.compile(r"(?:RFC\s*\d+|(?<![\w/])(?!spec/)[\w-]+/[\w/-]*\.md)\s*\(?\s*$")
PAREN = re.compile(r"\s*\(([^()]*)\)")
# a wrapped line's lead: comment markers and indentation
LEAD = re.compile(r"^\s*(?://[/!]?|#+|\*|-)?\s*")
SPACES, MARKUP = re.compile(r"\s+"), re.compile(r"[`*_§]")


def norm(s):
    return SPACES.sub(" ", MARKUP.sub("", s)).strip().lower()


def index(table):
    rows = {}
    for of, os_, nf, ns, phrases in table:
        rows.setdefault((of, os_), []).append((nf, ns, phrases))
    return rows


def choose(targets, after):
    """The one target the anchor text names, or None."""
    m = PAREN.match(after)
    paren = norm(m.group(1)) if m else None
    follow = norm(after.lstrip(" ,"))
    hits = [t for t in targets if t[2] and any((norm(p) in paren) if paren is not None else follow.startswith(norm(p)) for p in t[2])]
    if len(hits) == 1:
        return hits[0]
    rest = [t for t in targets if t[2] is None]
    return rest[0] if not hits and len(rest) == 1 else None


def lookup(rows, f, sec, after):
    """(new file, new §) for a citation, the same pair when nothing moves it, or None: not placed."""
    if (f, sec) in rows:
        t = rows[(f, sec)]
        hit = t[0] if len(t) == 1 else choose(t, after)
        return (hit[0], hit[1]) if hit else None
    parts = sec.split(".")
    for i in range(len(parts) - 1, 0, -1):
        t = rows.get((f, ".".join(parts[:i])))
        if t:
            return (t[0][0], ".".join([t[0][1]] + parts[i:])) if len(t) == 1 else None
    return (f, sec)


def default_file(path, text):
    if path.startswith("spec/") and path.endswith(".md"):
        return path
    if path.endswith(".rs"):
        header = " ".join(l[3:] for l in text.splitlines() if l.startswith("//!"))
        return next((m.group(1) for m in TOKEN.finditer(header) if m.group(1)), None)
    return None


def remap(path, text, rows):
    """(new text, [(line, citation, why)] not placed)."""
    rust = path.endswith(".rs")
    dflt = default_file(path, text)
    out, missed = [], []
    cur_old = cur_new = dflt
    lines = text.split("\n")
    for n, line in enumerate(lines, 1):
        wrapped = LEAD.sub("", lines[n]) if n < len(lines) else ""
        if not line.strip() or (rust and not line.lstrip().startswith("//")):
            cur_old = cur_new = dflt
        pieces, at = [], 0
        for m in TOKEN.finditer(line):
            if OUTSIDE.search(line, 0, m.start()):
                continue
            named, sec = m.group(1), m.group(2)
            old = named or cur_old
            if not old:
                continue
            cur_old = old
            new = lookup(rows, old, sec, line[m.end():] + " " + wrapped)
            if new is None:
                missed.append((n, f"{old} §{sec}", "split: no one target's phrase in its anchor"))
                new = (old, sec)
            if new != (old, sec) or not (named or new[0] == cur_new):
                cite = f"{new[0]} §{new[1]}" if named or new[0] != cur_new else f"§{new[1]}"
                pieces += [line[at:m.start()], cite]
                at = m.end()
            cur_new = new[0]
        out.append("".join(pieces) + line[at:] if pieces else line)
    return "\n".join(out), missed


def files():
    ls = subprocess.run(["git", "ls-files"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\n")
    return [f for f in ls if f and not f.startswith(SKIP)]


def main(args):
    check = args == ["--check"]
    if args and not check:
        sys.exit("usage: spec_remap.py [--check]")
    rows, missed, changed = index(TABLE), 0, 0
    for f in files() if rows else []:
        p = os.path.join(ROOT, f)
        try:
            text = open(p, encoding="utf-8").read()
        except (UnicodeDecodeError, IsADirectoryError, FileNotFoundError):
            continue
        new, miss = remap(f, text, rows)
        for n, cite, why in miss:
            print(f"{f}:{n}: {cite}: not placed ({why})")
        missed += len(miss)
        if new != text:
            changed += 1
            if check:
                print(f"{f}: would change")
            else:
                open(p, "w", encoding="utf-8").write(new)
    print(f"spec_remap: {changed} files {'to change' if check else 'changed'}, {missed} citations not placed")
    return 1 if missed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
