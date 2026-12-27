#!/usr/bin/env python3
"""tools/undone.py BASE: refuses a commit of BASE..HEAD that undoes a whole commit of BASE: it changes
every file that one changed, at least one of them back to what it held just before. That is the mark of
a commit made on an older tree (`git reset --soft origin/main` after main moved), which takes others'
work out again without a conflict. Files of every kind count. Run by tools/land and tools/share.

A file that one added and this deletes is no sign by itself: so an issue ends. A commit that means to undo says so with a line `Undoes: <what, and why>` in its message."""
import subprocess, sys

# How many of BASE's commits are looked at: a tree older than that would conflict, or be noticed. 0: none
# is found; infinity: every push reads the whole history.
DEPTH = 500
EMPTY = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"


def git(*a):
    return subprocess.run(["git", *a], check=True, capture_output=True, text=True).stdout


def history(base):
    """{commit: {path: (blob before, blob after)}} of BASE's last commits."""
    out = {}
    for line in git("log", f"-{DEPTH}", "--raw", "--no-abbrev", "--no-renames", "--no-merges", "--format=%H", base).splitlines():
        if line.startswith(":"):
            head, path = line.split("\t", 1)
            out[at][path] = tuple(head.split()[2:4])
        elif line:
            at = line
            out[at] = {}
    return out


def undone(commit, past):
    """(a commit of `past` that `commit` undoes, the files it sets back), or None: the one it sets back most of."""
    new = {}
    for line in git("diff-tree", "-r", "--no-commit-id", "--raw", "--no-abbrev", "--no-renames", commit).splitlines():
        head, path = line.split("\t", 1)
        new[path] = head.split()[3]
    found = [(m, [p for p, (old, cur) in was.items() if new[p] == old and old.strip("0") and old != EMPTY]) for m, was in past.items() if was and was.keys() <= new.keys()]
    return max((x for x in found if x[1]), key=lambda x: len(x[1]), default=None)


def main(base):
    past, bad = history(base), False
    for c in git("rev-list", "--reverse", "--no-merges", f"{base}..HEAD").split():
        if any(l.startswith("Undoes: ") for l in git("log", "-1", "--format=%B", c).splitlines()):
            continue
        if hit := undone(c, past):
            bad = True
            name = lambda x: git("log", "-1", "--format=%h %s", x).strip()[:100]
            print(f"undone: {name(c)}\n  undoes {name(hit[0])}\n  setting back {', '.join(hit[1][:5])}{f' and {len(hit[1]) - 5} more' if len(hit[1]) > 5 else ''}", file=sys.stderr)
    if bad:
        print("undone: refused. Made on an older tree (a soft reset onto a branch that moved)? Make it again from its own changes. "
              "Meant? Say so in its message: `Undoes: <what, and why>`", file=sys.stderr)
    return bad


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    sys.exit(main(sys.argv[1]))
