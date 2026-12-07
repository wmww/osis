#!/usr/bin/env python3
"""Spec citation remap (issues/spec-rewrite.md, Citations kept consistent): rewrites every citation
of a moved spec section across the tree from TABLE, old (file, §) to new (file, §).

A citation is `spec/<file>.md §N[.M]` (the path may end the line before, as a comment wraps), or a
bare `§N[.M]`: in a spec file, a section of that file; elsewhere, of the last file cited before it in
the same paragraph (a run of lines without a blank one; in Rust, a run of comment and attribute
lines, as tools/spec_map.py reads a test's), else of the first spec file of a Rust file's `//!`
header (as tools/spec_map.py reads them). A section of an outside standard or a note (`RFC 8949 §4.2`,
a note's `§2`, also wrapped to the next line) is no citation. TLA+ files (`.tla`, `.cfg`) write § as `\\S `.

Lookup: rows for the exact (file, §) first; else the nearest enclosing section's rows, when it moves
whole (one row), take its subsections along (`§4.2` under `§4 -> §7` becomes `§7.2`); a split section
whose catch-all row keeps it in place keeps its subsections. Several rows
for one old section split it: each target names phrases, and the citation goes to the one target
whose phrase its anchor text holds, the longest phrase winning (the parenthesis right after the number, by
its name before a `:` first, else the text that follows it, which must start with the phrase; both read on into the next lines, as a comment wraps).
A target with phrases None takes what no other matches. Anything else is listed as not placed, and
left as it was; so is a range whose far end has no § of its own (`§4.7-4.8`) when either end moves. A range
`§a-§b` moves both ends where each is a whole section (no split) and both land in one file in order; else
it is left whole and listed.

A rewritten citation names its file whenever the file differs from the last one named in the new
text of its paragraph, so a later bare `§` still reads as meant.

Rows of a renumbered file run once and leave TABLE in that commit: run again, they move citations
already moved.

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
TABLE = [
    # piece 4: commits §5-§7 and permissions §6 to spec/history.md
    ("spec/commits.md", "4", "spec/history.md", "2", ["Could hold the right"]),
    ("spec/commits.md", "4", "spec/commits.md", "4", None),
    ("spec/commits.md", "5", "spec/history.md", "1", ["Bodies and deaths", "Bodies", "Replaced at", "replaced", "Principle", "live write", "dies", "death", "four ways"]),
    ("spec/commits.md", "5", "spec/history.md", "2", ["Who and how long", "Who", "purge-by", "Right holder", "Fixed retention", "Fixed", "ROLE_KEEP"]),
    ("spec/commits.md", "5", "spec/history.md", "3", ["The setting", "setting", "In force", "One way", "Kept while live", "Kept while", "In history", "Waiting for it", "floor", "retention^.0", "keep for D", "history_holds_targets"]),
    ("spec/commits.md", "5", "spec/history.md", "4", ["Keep bounds", "unread delete margin", "keep at least", "keep-at-least", "Between the bounds", "Dated only", "dated", "Purge on replace", "purge-on-replace", "Out of history", "out of history", "Dropped stays dropped"]),
    ("spec/commits.md", "5", "spec/history.md", "5", ["Covered", "cover", "covering"]),
    ("spec/commits.md", "5", "spec/history.md", "6", ["Own replaces", "Own replace", "own whole replace"]),
    ("spec/commits.md", "5", "spec/history.md", "7", ["Signals", "signal", "replaces", "honored", "fire"]),
    ("spec/commits.md", "5", "spec/history.md", "8", ["Purge", "purged", "Without the header", "Purging drops bodies", "Lasting", "permanent", "Dropping a", "dropping destroys", "leftover", "header-only", "A waiting part under", "Prompt", "Final", "Edits, not values", "re-snapshot", "purge request"]),
    ("spec/commits.md", "5", "spec/history.md", "9", ["A waiting part past", "Expiry", "expired", "expires"]),
    ("spec/commits.md", "5", "spec/history.md", "10", ["Invalid", "Never received", "never received"]),
    ("spec/commits.md", "5", "spec/history.md", "11", ["Destruction", "witness", "minting", "destroyed", "destroy", "A thing's mintings travel"]),
    ("spec/commits.md", "5", "spec/history.md", "12", ["Forgetting", "What a held thing needs", "What a", "A released thing", "A released", "released", "release", "A forgotten commit's name", "A forgotten", "Dropped when the pass", "Dropped when", "forgotten", "forget", "evidence and stubs", "outside the node closure"]),
    ("spec/commits.md", "6", "spec/history.md", "9", None),
    ("spec/commits.md", "7", "spec/history.md", "13", ["Listed parts", "Listed", "listing", "listeners"]),
    ("spec/commits.md", "7", "spec/history.md", "14", None),
    ("spec/permissions.md", "6", "spec/history.md", "8", ["A purge request", "Copies", "Judgment", "At stores", "Without the header", "What it names", "drops a named delta", "leftover", "falls"]),
    ("spec/permissions.md", "6", "spec/history.md", "10", ["Invalid deltas", "Invalid"]),
    ("spec/permissions.md", "6", "spec/history.md", "11", ["Destruction", "created.0"]),
    ("spec/permissions.md", "6", "spec/history.md", "2", None),
    # piece 5a: permissions §7 and sync-set §4 to spec/links.md; an `until` passing to Lost access
    ("spec/permissions.md", "2", "spec/permissions.md", "3", ["An `until` passing", "an until passing", "until passing", "LOST_HEARD_WAIT_MS", "loss by an `until`", "lost by an `until`", "heard out", "drops anyway", "Meanwhile"]),
    ("spec/permissions.md", "2", "spec/permissions.md", "2", ["`retain`: an `until` passing saying retain", "Finalize", "finalize", "`until` 0"]),
    ("spec/permissions.md", "2", "spec/permissions.md", "2", None),
    ("spec/permissions.md", "7", "spec/links.md", "1", ["link", "Link", "Link text", "link text", "Single use", "single use", "Bearer use", "bearer", "link key", "seed thing", "L holds boxes", "only admin", "retain default", "until on L", "the link's peers", "link's peers"]),
    ("spec/permissions.md", "7", "spec/links.md", "2", ["First contact", "Redeem", "redeem", "redeeming", "redeemer", "A redeemer", "A redeemer not joined", "link has ended", "The link has ended", "link's end", "A link's end", "keeps the seed", "writes no other", "A rotation of K", "joined"]),
    ("spec/permissions.md", "7", "spec/links.md", "3", ["Joiner's leave", "joiner's leave", "A joiner's leave", "leave"]),
    ("spec/permissions.md", "7", "spec/links.md", "4", ["Finalized", "finalized", "link finalized", "finalization", "removed node's links", "removed only together", "A removal from S", "seed thing goes", "the seed thing goes", "A joiner that may still hold the seed"]),
    # piece 5b: permissions §4 (evidence of a commit) and §5, crypto §4 Foreign, to spec/validity.md
    ("spec/permissions.md", "4", "spec/validity.md", "3", ["Evidence of a commit", "evidence of the commit", "Unjudgeable"]),
    ("spec/permissions.md", "5", "spec/validity.md", "1", None),
    ("spec/permissions.md", "5.1", "spec/validity.md", "1.1", ["Lowering", "Rests on", "Grant as restored", "grant as restored", "takes h down", "An end", "grant-class parts"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "1.2", ["step 1", "Order"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "1.3", ["step 2", "steps 2", "Passes", "verdict applied"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "1.4", ["step 3", "steps 3", "Judging", "puts in question", "put in question"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "1.5", ["step 4", "Keeps", "keeps("]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "1.6", ["step 5", "Settling", "settled walk", "role timeline"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "1.7", ["Frontier", "frontier:", "Own cover", "Received", "MAX_LIST_BYTES", "nothing is exempt"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "1.8", ["The list", "end(F)"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "4", ["What a node keeps", "keep rule"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "5.1", ["Trust set", "Seeds"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "5.2", ["Sides", "Held first", "Its own", "No order, no side", "A side is an answer", "Choosing R", "counter-removal", "fight"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "5.3", ["Dispute", "reach-back"]),
    ("spec/permissions.md", "5.1", "spec/validity.md", "1", None),
    ("spec/permissions.md", "5.2", "spec/validity.md", "2.1", ["Position", "Content", "stands", "answers"]),
    ("spec/permissions.md", "5.2", "spec/validity.md", "2.2", ["admin-only", "retention^.0"]),
    ("spec/permissions.md", "5.2", "spec/validity.md", "2.3", ["Addenda", "addendum"]),
    ("spec/permissions.md", "5.2", "spec/validity.md", "2.4", ["Writing", "Addenda; Writing"]),
    ("spec/permissions.md", "5.2", "spec/validity.md", "2.5", ["Re-grant", "Addenda; re-grant", "Position; re-grant", "first point", "made by right"]),
    ("spec/permissions.md", "5.2", "spec/validity.md", "2.6", ["Compaction snapshot", "Own cover", "Copies", "snapshot", "A cover is its writer's edit", "own commit", "turns invalid"]),
    ("spec/permissions.md", "5.2", "spec/validity.md", "2.7", ["Ephemeral"]),
    ("spec/permissions.md", "5.2", "spec/validity.md", "4", ["A delta's writes count", "un-merge", "every read is a function", "One dot", "an invalid delta", "tombstone"]),
    ("spec/permissions.md", "5.2", "spec/validity.md", "2", None),
    ("spec/permissions.md", "5.3", "spec/validity.md", "1.8", None),
    # piece 6: crypto §3-§4 and §5 Passing on, permissions §3, to spec/keys.md; crypto renumbered
    # its crypto rows (crypto §3-§7, renumbered) ran once and are gone: a rerun would move the new
    # crypto §4-§6 again; permissions §3 is gone, so its rows stay
    ("spec/permissions.md", "3", "spec/keys.md", "15", ["Lost access", "lost access", "drop lost secrets", "What tells it", "When it learns it", "No secret taken back", "no secret taken back", "An `until` passing", "an until passing", "until passing", "LOST_HEARD_WAIT_MS", "Own self-removal", "own self-removal", "out there", "copy opened under a unit"]),
    ("spec/permissions.md", "3", "spec/keys.md", "16", ["Retain", "retain", "The copy", "way", "ways"]),
    ("spec/permissions.md", "3", "spec/keys.md", "14", ["Re-seal", "re-seal", "Reseal", "reseal", "Complete pass", "complete pass", "Overlooked", "overlooked"]),
    ("spec/permissions.md", "3", "spec/keys.md", "13", ["Rotation duties", "Required rotation", "required rotation", "Self-removal", "self-removal", "History add", "history add", "Unit role keys", "rotation", "Rotation", "the rotation of a's roles it requires are one role commit", "the epoch is orphaned and rotated", "MUST do so before it next encrypts", "eagerly"]),
    ("spec/permissions.md", "3", "spec/keys.md", "12", ["Sealing", "Holders", "holders", "Role cycles", "role cycles", "Sealing to"]),
    ("spec/permissions.md", "3", "spec/keys.md", "3", ["Derived and boxed roles", "The mint admin's departure", "mint admin's departure"]),
    ("spec/permissions.md", "3", "spec/keys.md", "2", ["Holders for keys", "Who rotates", "who rotates"]),
    ("spec/permissions.md", "3", "spec/keys.md", "4", ["a `secrets.0` delta needs", "A `secrets.0` delta needs", "a `keys.0` delta", "A `keys.0` delta", "Boxes", "who rotates; a write or reset", "Who rotates: a `keys.0`", "Who rotates: a `secrets.0`", "validity of key writes"]),
    ("spec/permissions.md", "3", "spec/keys.md", "1", ["Epochs and keysets", "minted with a key", "Making an actor", "making an actor"]),
    ("spec/permissions.md", "3", "spec/keys.md", "5", ["Holders' keysets"]),
    ("spec/permissions.md", "3", "spec/keys.md", "6", ["Names"]),
    ("spec/permissions.md", "3", "spec/keys.md", "7", ["History"]),
    ("spec/permissions.md", "3", "spec/keys.md", "8", ["Floors"]),
    ("spec/permissions.md", "3", "spec/keys.md", "9", ["Established and current"]),
    ("spec/permissions.md", "3", "spec/keys.md", "10", ["Departures and covering"]),
    ("spec/permissions.md", "3", "spec/keys.md", "11", ["Blocked"]),
    ("spec/permissions.md", "3", "spec/keys.md", "17", ["Passing on"]),
    # piece 7: permissions §4 into the sync files. Its sync-judgement rows (§1 split, §2-§4 renumbered,
    # §5 to spec/history.md §11) and sync-set §5 -> §4 ran once and are gone: a rerun would move them again
    ("spec/permissions.md", "4", "spec/sync-judgement.md", "2", ["Evidence", "evidence of a unit", "evidence of S", "Copies", "copy", "copies", "excerpt", "Logging certificates", "Logging", "certificate", "certificates", "record blob", "record blobs", "Public key record", "public key record", "Current key commits", "current key commits", "key commits", "walk's excerpt"]),
    ("spec/permissions.md", "4", "spec/sync-set.md", "2", ["Stub", "Stubs", "stub", "Role entries", "role entries", "A hop's removal", "hop's removal"]),
    ("spec/permissions.md", "4", "spec/sync-status.md", "4", ["Stranded", "stranded", "holder keys", "Holder keys", "authority chain"]),
    # piece 8: rules out of spec/wire.md (not renumbered)
    ("spec/wire.md", "4", "spec/commits.md", "1", ["one path", "One path"]),
    ("spec/wire.md", "4", "spec/commits.md", "4", ["a purge item on `created.0`", "Header faults", "header faults"]),
    ("spec/wire.md", "4", "spec/crypto.md", "4", ["taking the first whose key opens"]),
    ("spec/wire.md", "4", "spec/wire.md", "4", None),
    ("spec/wire.md", "5", "spec/sync-store.md", "1", ["Where pages go"]),
    ("spec/wire.md", "5", "spec/wire.md", "5", None),
    ("spec/wire.md", "11.2", "spec/sync-transport.md", "6", ["A client's roles", "Auth", "End of a client session", "Write nonces", "Notifies"]),
    ("spec/wire.md", "11.2", "spec/sync-store.md", "6", ["an item whose entry is not held"]),
    ("spec/wire.md", "11.2", "spec/wire.md", "11.2", None),
]

# doc_refs_test.py cites a planted spec file
SKIP = ("README.md", "CLAUDE.md", "AGENTS.md", "vision/", "docs/", "tools/spec_remap.py", "tools/spec_remap_test.py", "tools/doc_refs_test.py")
NUM = r"\d+(?:\.\d+)*"
# a spec path right before a section, or a section alone; TLA+ writes § as `\S`
TOKEN = re.compile(rf"(?:(spec/[\w-]+\.md)[ \t]+)?(§ ?|\\S )({NUM})")
# a spec path ending a line, its § on the next
TAIL = re.compile(r"(spec/[\w-]+\.md)[ \t]*$")
# what joins sections of one file in a list (`§1, §2`, `§1 and §2`, `§1-§4`), and a section of an
# outside standard or a note, read as tools/spec_map.py reads them
JOIN, OUTSIDE = spec_map.JOIN, spec_map.OUTSIDE
# a range's far end written without its own § (`§4.7-4.8`)
RANGE = re.compile(rf"[-–]({NUM})\b")
# a range's far end with its own § (`§2-§3`)
FAR = re.compile(rf"\s*[-–]\s*(?:§ ?|\\S )({NUM})")
PAREN = re.compile(r"\s*\(([^()]*)\)")
# a wrapped line's lead: comment markers and indentation
LEAD = re.compile(r"^\s*(?://[/!]?|#+|\\?\*|-)?\s*")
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
    follow = norm(after.lstrip(" ,:"))
    # a parenthesis `(name: text)` is read by its name first, as tools/spec_map.py reads anchors
    if paren is not None and ":" in paren:
        hit = choose(targets, f"({paren.split(':', 1)[0]})")
        if hit and hit[2] is not None:
            return hit
    def best(t):
        return max((len(norm(p)) for p in t[2] or [] if ((norm(p) in paren) if paren is not None else follow.startswith(norm(p)))), default=0)
    hits = [t for t in targets if best(t)]
    # the longest phrase wins: `Purge on replace` over `Purge`
    top = max(map(best, hits), default=0)
    hits = [t for t in hits if best(t) == top]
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
        up = ".".join(parts[:i])
        t = rows.get((f, up))
        if t:
            if len(t) == 1:
                return (t[0][0], ".".join([t[0][1]] + parts[i:]))
            # a split section that stays (its catch-all row keeps it) keeps its subsections
            return (f, sec) if any(r[2] is None and r[:2] == (f, up) for r in t) else None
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
    rust, tla = path.endswith(".rs"), path.endswith((".tla", ".cfg"))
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
        # an outside standard or note ending the line before owns a § starting this one
        outside = n > 1 and bool(OUTSIDE.search(lines[n - 2]))
        # the last section read on this line: (its end, old file, new file); files None outside the spec
        prev = None
        # a range's far end decided at its near end, by the far number's offset: its new (file, §), or None: not placed
        far_ends = {}
        pieces, at = [], 0
        for m in TOKEN.finditer(line):
            named, mark, sec = m.group(1), m.group(2), m.group(3)
            if mark.startswith("\\") and not tla:
                continue
            lead = m.start() == LEAD.match(line).end()
            if OUTSIDE.search(line, 0, m.start()) or (outside and lead):
                prev = (m.end(), None, None, False)
                continue
            wrap = tail.group(1) if tail and not named and lead else None
            if prev and JOIN.fullmatch(line, prev[0], m.start()):
                base_old, base_new = prev[1], prev[2]
            elif own:
                base_old = base_new = dflt
            else:
                base_old, base_new = cur_old, cur_new
            old = named or wrap or base_old
            if not old:
                prev = (m.end(), None, None, False)
                continue
            new = lookup(rows, old, sec, line[m.end():] + " " + follow)
            far = RANGE.match(line, m.end())
            if known is not None and sec not in known.get(old, ()):
                missed.append((n, f"{old} §{sec}", "no such section at HEAD"))
                new = (old, sec)
            elif m.start(3) in far_ends:
                new = far_ends[m.start(3)]
                if new is None:
                    missed.append((n, f"{old} §{sec}", "a range with an end that moves"))
                    new = (old, sec)
            elif new is None:
                missed.append((n, f"{old} §{sec}", "split: no one target's phrase in its anchor"))
                new = (old, sec)
            elif far and (new != (old, sec) or lookup(rows, old, far.group(1), "") != (old, far.group(1))):
                missed.append((n, f"{old} §{sec}", "a range whose far end has no § of its own"))
                new = (old, sec)
            elif fm := FAR.match(line, m.end()):
                fsec = fm.group(1)
                fnew = lookup(rows, old, fsec, line[fm.end():] + " " + follow)
                whole = lambda s: len(rows.get((old, s), ())) <= 1
                order = lambda s: tuple(map(int, s.split(".")))
                if fnew and new[0] == fnew[0] and whole(sec) and whole(fsec) and order(new[1]) <= order(fnew[1]):
                    far_ends[fm.start(1)] = fnew
                elif new != (old, sec) or fnew != (old, fsec):
                    far_ends[fm.start(1)] = None
                    new = (old, sec)
            if wrap and new[0] != wrap:
                out[-1] = TAIL.sub(lambda t: t.group(0).replace(wrap, new[0]), out[-1])
            if new != (old, sec) or not (named or wrap or new[0] == base_new):
                mark = "\\S " if mark.startswith("\\") else "§"
                cite = f"{new[0]} {mark}{new[1]}" if named or (new[0] != base_new and not wrap) else f"{mark}{new[1]}"
                pieces += [line[at:m.start()], cite]
                at = m.end()
            prev = (m.end(), old, new[0], new != (old, sec))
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
