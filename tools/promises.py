#!/usr/bin/env python3
"""The promise board (notes/test-design.md, The board): every promise in notes/promises.md (each
line `- [id] **Name**`) as passing (a test names it in a `// promise: <id>` line above its
`#[test]`), disabled (every test naming it is ignored on an issue), not testable (no test names
it and its line says `Not testable:`, with how it is checked instead) or untested, with its tests.

Usage: python3 tools/promises.py
tools/policy.py runs `check`: it fails a test naming an id notes/promises.md lacks."""
import os, re

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PROMISE = re.compile(r"^- \[([a-z0-9-]+)\] \*\*(.+?)\*\*")
TAG = re.compile(r"^\s*// promise: ([a-z0-9-]+(?:, [a-z0-9-]+)*)\s*$")
TEST = re.compile(r"^\s*fn ([a-z0-9_]+)\s*\(")
IGNORE = re.compile(r'#\[ignore = "(issues/[^"]+)"\]')


def promises():
    """{id: (name, whether its line says `Not testable:`)}, the first line of each id."""
    out = {}
    with open(os.path.join(ROOT, "notes/promises.md")) as f:
        for line in f:
            m = PROMISE.match(line)
            if m:
                out.setdefault(m.group(1), (m.group(2), "Not testable:" in line))
    return out


def tagged():
    """{id: [(test, file, issue or None)]} over every .rs file under core/, app/ and libs/."""
    out = {}
    for d, _, files in (x for top in ("core", "app", "libs") for x in os.walk(os.path.join(ROOT, top))):
        rel = os.path.relpath(d, ROOT)
        if "/target" in rel or "/." in rel:
            continue
        for name in files:
            if not name.endswith(".rs"):
                continue
            path = os.path.join(d, name)
            with open(path, encoding="utf-8", errors="replace") as f:
                lines = f.readlines()
            for i, line in enumerate(lines):
                m = TAG.match(line)
                if not m:
                    continue
                test, issue = None, None
                for nxt in lines[i + 1:i + 40]:
                    g = IGNORE.search(nxt)
                    if g:
                        issue = g.group(1)
                    t = TEST.match(nxt)
                    if t:
                        test = t.group(1)
                        break
                for pid in m.group(1).split(", "):
                    out.setdefault(pid, []).append((test or "?", os.path.relpath(path, ROOT), issue))
    return out


def check():
    """A violation per test naming a promise id notes/promises.md lacks."""
    ps = promises()
    for pid, tests in sorted(tagged().items()):
        if pid not in ps:
            for t, p, _ in tests:
                yield f"{p}: test {t} names promise {pid!r}, which notes/promises.md has no `- [{pid}]` line for"


def main():
    ps, ts = promises(), tagged()
    rows = {"passing": [], "disabled": [], "not testable": [], "untested": []}
    for pid in ps:
        tests = ts.get(pid, [])
        if not tests:
            rows["not testable" if ps[pid][1] else "untested"].append(pid)
        elif all(issue for _, _, issue in tests):
            rows["disabled"].append(pid)
        else:
            rows["passing"].append(pid)
    for kind in rows:
        print(f"{kind}: {len(rows[kind])}")
        for pid in rows[kind]:
            tests = ts.get(pid, [])
            shown = ", ".join(f"{t}" + (f" ({i})" if i else "") for t, _, i in tests)
            print(f"  [{pid}] {ps[pid][0]}" + (f": {shown}" if shown else ""))
    for e in check():
        print(e)


if __name__ == "__main__":
    main()
