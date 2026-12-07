#!/usr/bin/env python3
"""Tests tools/spec_map.py's anchor check (stray_anchors) on planted citations: an anchor naming
text of its section passes, one naming nothing there is reported (fail closed); a note's section
is not cited. Usage: tools/spec_map_test.py (exit 1 on a failure)."""
import os, sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import spec_map

SENTS = [
    ("spec/sync-store.md", "6", "- **Relay-only** entry: the blob is not stored."),
    ("spec/sync-store.md", "6.1", "**Taken once**: a repeat is dropped."),
    ("spec/sync-store.md", "5", "Tombstones of deleted entries."),
    ("spec/wire.md", "11.1", "`id` is 0 in a push."),
    ("spec/crypto.md", "4", "Anything."),
]
RULES = {("spec/sync-store.md", "5", "a rules anchor")}
CASES = [  # (citation, reported)
    (("spec/sync-store.md", "6", "relay-only"), False),
    (("spec/sync-store.md", "6", "Relay-Only"), False),  # case and markup ignored
    (("spec/sync-store.md", "6", "taken once"), False),  # a subsection's text counts for §6
    (("spec/sync-store.md", "6", "relay-only: the gloss after a colon is free"), False),
    (("spec/sync-store.md", "6", "relay-only; taken once"), False),
    (("spec/sync-store.md", "6", "relay-only; floor"), True),  # every name must match
    (("spec/sync-store.md", "6.1", "relay-only"), True),  # §6.1 does not see §6's text
    (("spec/sync-store.md", "5", "relay-only"), True),  # another section's rule
    (("spec/sync-store.md", "5", "a rules anchor"), False),
    (("spec/sync-store.md", "7", "anything"), True),  # a section with no text
    (("spec/wire.md", "11.1", "`id` is 0 in a push"), False),
    (("spec/wire.md", "11.1", "ids"), True),
    (("spec/crypto.md", "4", "anything"), False),  # every spec file is checked
    (("spec/crypto.md", "4", "free text"), True),
    (("spec/sync-store.md", "6", None), False),  # no anchor
]
fails = 0
for cite, want in CASES:
    got = spec_map.stray_anchors([{"id": "t", "cites": [cite]}], SENTS, RULES)
    if bool(got) != want:
        print(f"FAIL {cite}: {'reported' if got else 'passed'}")
        fails = 1
# The report names the `;` piece that matched nothing, not the ones that did.
got = spec_map.stray_anchors([{"id": "t", "cites": [("spec/sync-store.md", "6", "relay-only; floor: a gloss")]}], SENTS, RULES)
if len(got) != 1 or ": `floor` is no text of §6" not in got[0] or "`relay-only`" in got[0]:
    print(f"FAIL stray message {got}")
    fails = 1
# A section of a note is no spec citation, nor is one of an outside standard, nor one listed after them.
for text, want in [("notes/x.md §3 (y)", []), ("RFC 8949 §4.2", []), ("draft-irtf-cfrg-xchacha-03 §2.2", []), ("notes/x.md §1, §6 and §8; §2", [("spec/commits.md", "2", None)]), ("spec/crdt.md §2, notes/x.md §3 (y), §4 (z)", [("spec/crdt.md", "2", None), ("spec/crdt.md", "4", "z")])]:
    got = spec_map.citations(text, "spec/commits.md")
    if got != want:
        print(f"FAIL citations({text!r}) = {got}")
        fails = 1
# A RULES entry of §N names a rule in §N or a subsection, never in a sibling or a prefix look-alike.
for n, sec, want in [("1", "1", True), ("1.6", "1", True), ("1.6.2", "1", True), ("10", "1", False), ("1", "1.6", False)]:
    if spec_map.within(n, sec) != want:
        print(f"FAIL within({n!r}, {sec!r})")
        fails = 1
# Placement: what each kind lists, on a planted spec and planted citing files.
import tempfile
SPEC = {"spec/a.md": """# A
## 1. Roles
Holders and roles in general.
### 1.1 Grants
A **Baz** grant gives a role to a holder.
### 1.2 Keys
Signing keys sign commits.
## 2. Bar
Bar rules about paging tables and chunk boundaries.
## 3. Frontier
1. A frontier lists the received commits of a lowering.
2. Received means decrypted and verified.
"""}
PLACE = [  # (citing comment, kinds listed)
    ("// spec/a.md §9: anything", ["gone"]),
    ("// spec/a.md §1 Bar: the heading of another", ["name"]),
    ("// spec/a.md §2 Nothing here", ["name"]),
    ("// spec/a.md §2 Bar: placed by its heading", []),
    ("// spec/a.md §1.1 (Baz): placed by a term it defines", []),
    ("// spec/a.md §1 Baz", ["narrow"]),  # a subsection's term: narrow to it
    ("// spec/a.md §3 step 4: frontier", ["item"]),
    ("// spec/a.md §3 step 2: received", []),
    ("// spec/a.md §2: the frontier lists received commits of the lowering", ["terms"]),
    ("// spec/a.md §2, §3: the frontier lists received commits", []),  # §3 cited beside it
    ("// spec/a.md §1: signing keys sign commits", ["narrow"]),
    ("// notes/x.md §9, §8 (y)", []),  # a note's sections
    ("// spec/a.md §3 frontier, then\n// §9 bare, of the paragraph's file", ["gone"]),
    ("// spec/a.md §2 `Chunk`: a code name is passed over", []),
]
tree = spec_map.spec_tree(SPEC)
with tempfile.TemporaryDirectory() as d:
    for i, (text, want) in enumerate(PLACE):
        path = os.path.join(d, f"c{i}.rs")
        with open(path, "w") as f:
            f.write(text.replace("\\n", "\n") + "\nfn x() {}\n")
        got = [r[4] for r in spec_map.placement([path], tree)]
        if got != want:
            print(f"FAIL placement({text!r}) = {got}, want {want}")
            fails = 1
print("spec_map_test: " + ("FAILED" if fails else "ok"))
sys.exit(fails)
