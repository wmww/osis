#!/usr/bin/env python3
"""Spec citation remap (issues/spec-rewrite.md, Citations kept consistent): rewrites every citation
of a moved spec section across the tree from TABLE, old (file, §) to new (file, §).

A citation is `spec/<file>.md §N[.M]` (the path may end the line before, as a comment wraps), or a
bare `§N[.M]`: in a spec file, a section of that file; elsewhere, of the last file cited before it in
the same paragraph (a run of lines without a blank one; in Rust, a run of comment and attribute
lines, as tools/spec_map.py reads a test's), else of the first spec file of a Rust file's `//!`
header (as tools/spec_map.py reads them). A section of an outside standard or a note (`RFC 8949 §4.2`,
a note's `§2`) is no citation.

Lookup: rows for the exact (file, §) first; else the nearest enclosing section's rows, when it moves
whole (one row), take its subsections along (`§4.2` under `§4 -> §7` becomes `§7.2`). Several rows
for one old section split it: each target names phrases, and the citation goes to the one target
whose phrase its anchor text holds (the parenthesis right after the number, else the text that
follows it, which must start with the phrase; both read on into the next lines, as a comment wraps).
A target with phrases None takes what no other matches. Anything else is listed as not placed, and
left as it was; so is a range whose far end has no § of its own (`§4.7-4.8`) when either end moves.

A rewritten citation names its file whenever the file differs from the last one named in the new
text of its paragraph, so a later bare `§` still reads as meant.

Skipped: human-owned files, docs/ (may lag), this tool and its test.
Usage (repo root):
  python3 tools/spec_remap.py           rewrite the tree; list what it cannot place (exit 1 if any)
  python3 tools/spec_remap.py --check   list what it would change and cannot place; write nothing
Tests: tools/spec_remap_test.py. Deleted with TABLE once the spec rewrite is done."""
import os, re, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import spec_map

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# (old file, old §, new file, new §, phrases): one row per target. Several rows for one old section
# split it by anchor phrase (a list of strings; None: what no other row's phrase matches).
TABLE = []

# doc_refs_test.py cites a planted spec file
SKIP = ("README.md", "CLAUDE.md", "AGENTS.md", "vision/", "docs/", "tools/spec_remap.py", "tools/spec_remap_test.py", "tools/doc_refs_test.py")
NUM = r"\d+(?:\.\d+)*"
# a spec path right before a section, or a section alone
TOKEN = re.compile(rf"(?:(spec/[\w-]+\.md)[ \t]+)?§ ?({NUM})")
# a spec path ending a line, its § on the next
TAIL = re.compile(r"(spec/[\w-]+\.md)[ \t]*$")
# what joins sections of one file in a list (`§1, §2`, `§1 and §2`, `§1-§4`), and a section of an
# outside standard or a note, read as tools/spec_map.py reads them
JOIN, OUTSIDE = spec_map.JOIN, spec_map.OUTSIDE
# a range's far end written without its own § (`§4.7-4.8`)
RANGE = re.compile(rf"[-–]({NUM})\b")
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


def sections(rev="HEAD"):
    """{spec file: its numbered sections} at `rev`: the spec the citations were written against."""
    git = lambda *a: subprocess.run(["git", *a], cwd=ROOT, capture_output=True, text=True, check=True).stdout
    out = {}
    for f in git("ls-tree", "--name-only", rev, "spec/").split():
        if f.endswith(".md"):
            out[f] = {m.group(1) for m in map(spec_map.HEADING.match, git("show", f"{rev}:{f}").splitlines()) if m}
    return out


def remap(path, text, rows, known=None):
    """(new text, [(line, citation, why)] not placed). `known` (sections()): a citation of a section
    it lacks is not placed."""
    rust = path.endswith(".rs")
    dflt = default_file(path, text)
    own = path.startswith("spec/")
    out, missed = [], []
    cur_old = cur_new = dflt
    lines = text.split("\n")
    for n, line in enumerate(lines, 1):
        follow = " ".join(LEAD.sub("", l) for l in lines[n:n + 3])
        if not line.strip() or (rust and not line.lstrip().startswith(("//", "#["))):
            cur_old = cur_new = dflt
        # a path ending the line before names the § starting this one (a wrapped citation)
        tail = TAIL.search(lines[n - 2]) if n > 1 and out and line.strip() else None
        # the last section read on this line: (its end, old file, new file); files None outside the spec
        prev = None
        pieces, at = [], 0
        for m in TOKEN.finditer(line):
            named, sec = m.group(1), m.group(2)
            if OUTSIDE.search(line, 0, m.start()):
                prev = (m.end(), None, None)
                continue
            wrap = tail.group(1) if tail and not named and m.start() == LEAD.match(line).end() else None
            if prev and JOIN.fullmatch(line, prev[0], m.start()):
                base_old, base_new = prev[1], prev[2]
            elif own:
                base_old = base_new = dflt
            else:
                base_old, base_new = cur_old, cur_new
            old = named or wrap or base_old
            if not old:
                prev = (m.end(), None, None)
                continue
            new = lookup(rows, old, sec, line[m.end():] + " " + follow)
            far = RANGE.match(line, m.end())
            if known is not None and sec not in known.get(old, ()):
                missed.append((n, f"{old} §{sec}", "no such section at HEAD"))
                new = (old, sec)
            elif new is None:
                missed.append((n, f"{old} §{sec}", "split: no one target's phrase in its anchor"))
                new = (old, sec)
            elif far and (new != (old, sec) or lookup(rows, old, far.group(1), "") != (old, far.group(1))):
                missed.append((n, f"{old} §{sec}", "a range whose far end has no § of its own"))
                new = (old, sec)
            if wrap and new[0] != wrap:
                out[-1] = TAIL.sub(lambda t: t.group(0).replace(wrap, new[0]), out[-1])
            if new != (old, sec) or not (named or wrap or new[0] == base_new):
                cite = f"{new[0]} §{new[1]}" if named or (new[0] != base_new and not wrap) else f"§{new[1]}"
                pieces += [line[at:m.start()], cite]
                at = m.end()
            prev = (m.end(), old, new[0])
            if not own:
                cur_old, cur_new = old, new[0]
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
    known = sections() if rows else {}
    for f in files() if rows else []:
        p = os.path.join(ROOT, f)
        try:
            text = open(p, encoding="utf-8").read()
        except (UnicodeDecodeError, IsADirectoryError, FileNotFoundError):
            continue
        new, miss = remap(f, text, rows, known)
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
