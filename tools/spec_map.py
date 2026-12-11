#!/usr/bin/env python3
"""Spec-to-test map (notes/testing.md, Conventions). Collects every Rust test (`#[test]`
functions, proptest cases included) and every live vector case, with the spec sections each
cites, and writes notes/testing-map.md: per numbered spec section, the tests citing it; every
MUST / MUST NOT sentence of spec/*.md plus the refusal rules listed in RULES, each with the tests
and issues citing its anchor; then gaps (sections nothing cites, MUSTs and rules without a test)
and uncited tests.

Anchors: a citation `spec/<file>.md §N (anchor)` names one rule of §N. Every MUST sentence must
match a RULES entry of its section or an enclosing one (by a substring of the sentence), else it is listed as unanchored. A rule is
tested when a test cites its anchor, issued when an issue in issues/ does. A test's anchor must
name its rule: be a RULES anchor of §N, or appear in the text of §N or its subsections (ignoring
case and markup), else `--gaps` reports it as stray, so moving or rewording a rule cannot silently
orphan the tests citing it.

A test's citations: `spec/<file>.md §N[.M]` in the comment or attribute lines right above it
(a bare `§N` refers to the last file named there, else to the file header's); without any, the
citations of the file's `//!` header (marked inherited). Vector cases cite through `spec:`.
Exempt from `--uncited`: the models in core/test/ (oracles, not the implementation), promise tests
(a `// promise: <id>` line, its ids checked against notes/promises.md, which points into the spec; tools/promises.py), tests whose comment says
`spec: none` (test infrastructure itself), or that cite nothing in a file whose `//!` header says
`spec: none` (client surfaces specified in notes/, not spec/).

Placement (`--placement`): every `spec/<file>.md §N[.M]` in the tree (code, tests, notes, issues,
models, TLA; not spec/ or docs/), bare `§N` read as for tests, is scored against
its file's sections and listed when:
  gone: §N is no section of the file;
  item: `step N` (rule, item) follows and §N has no numbered item N;
  name: a capitalised name follows (`§1.7 Frontier`, `§3 (The setting)`) that is no text of §N, or
      is another section's heading; a name that is §N's heading or a term §N defines in bold is
      placed, and skips the checks below (so prefer cited names: they are checked, and survive moves);
  narrow: the name, or the citing text's words, belong to one subsection of §N;
  terms: another section (not one the same paragraph cites) shares much more of the words around
      the citation (and a test's name) than §N does: words weighted by rarity across sections, a
      section's heading 3x and bold terms 2x, its length factored out.
A list for an agent to review, not a gate: terms and narrow are guesses, and gone, item and name
still misread a note's own § or a code word after a citation. Exit 1 if gone, item or name lists
any. A section move runs it after fixing its citations (issues/spec-rewrite.md).

Usage (repo root):
  python3 tools/spec_map.py            write notes/testing-map.md (generated, gitignored)
  python3 tools/spec_map.py --uncited  exit 1 if some test cites nothing (CI)
  python3 tools/spec_map.py --gaps     exit 1 if a MUST or rule has neither a test nor an issue,
                                       or a test's anchor names no rule
  python3 tools/spec_map.py --placement [spec/<file>.md...]   list citations to review (above)
Tests: tools/spec_map_test.py."""
import glob, os, re, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import promises

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "notes/testing-map.md")
SOURCES = ["core", "libs/chat", "cli"]
MODELS = ("core/test/crdt-model/", "core/test/roles-model/")
# An anchor is a parenthesis right after the section holding no citation of its own; matched by
# lookahead so citations inside other parentheses are still found.
CITE = re.compile(r"(spec/[\w-]+\.md)?\s*§\s*(\d+(?:\.\d+)*)(?=\s*\(([^()§]*)\))?")
FN = re.compile(r"^\s*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)")
SHOWN = 8
# A numbered spec section heading: (number, title).
HEADING = re.compile(r"^#{2,4}\s+(\d+(?:\.\d+)*)\.?\s+(.*)")


# A section of an outside standard ("RFC 8949 §4.2.1", "draft-irtf-cfrg-xchacha-03 §2.2") or of a note
# (a §N right after a notes/ path), not of a spec file; nor are the sections listed after it (`, §5`).
OUTSIDE = re.compile(r"(?:RFC\s*\d+|draft-[\w-]+|(?<![\w/])(?!spec/)[\w-]+/[\w/-]*\.md)\s*\(?\s*$")
JOIN = re.compile(r"\s*(?:,|and|or|to|[-–])\s*")


def citations(text, default_file=None):
    out, cur, outside = [], default_file, None
    for m in CITE.finditer(text):
        if OUTSIDE.search(text, 0, m.start()) or (outside is not None and not m.group(1) and JOIN.fullmatch(text, outside, m.start())):
            outside = m.end()
            continue
        outside = None
        if m.group(1):
            cur = m.group(1)
        if cur:
            out.append((cur, m.group(2), (m.group(3) or "").strip().lower() or None))
    return out


def rust_tests():
    tests = []
    for top in SOURCES:
        for path in sorted(glob.glob(os.path.join(ROOT, top, "**/*.rs"), recursive=True)):
            if "/target/" in path:
                continue
            rel = os.path.relpath(path, ROOT)
            lines = open(path).read().splitlines()
            header = " ".join(l[3:] for l in lines if l.startswith("//!"))
            header_cites = citations(header)
            header_file = header_cites[0][0] if header_cites else None
            header_cites = [(f, s, None) for f, s, _ in header_cites]
            for i, line in enumerate(lines):
                if line.strip() != "#[test]":
                    continue
                name = None
                for nxt in lines[i + 1 : i + 8]:
                    m = FN.match(nxt)
                    if m:
                        name = m.group(1)
                        break
                if not name:
                    continue
                above, j = [], i - 1
                while j >= 0 and lines[j].strip().startswith(("//", "#[")):
                    above.append(lines[j])
                    j -= 1
                comment = " ".join(l.strip().lstrip("/!") for l in reversed(above))
                own = citations(comment, header_file)
                exempt = "spec: none" in comment or any(promises.TAG.match(l) for l in above) or rel.startswith(MODELS) or (not own and "spec: none" in header)
                tests.append({"id": f"{rel}::{name}", "cites": own or header_cites, "inherited": not own, "exempt": exempt})
    return tests


def vector_cases():
    out = []
    for path in sorted(glob.glob(os.path.join(ROOT, "core/test/vectors/**/*.vec"), recursive=True)):
        rel = os.path.relpath(path, ROOT)
        for rec in open(path).read().split("\n\n"):
            fields = dict(l.split(": ", 1) for l in rec.splitlines() if ": " in l and not l.startswith("#"))
            if "case" in fields and "pending" not in fields:
                out.append({"id": f"{rel}#{fields['case']}", "cites": citations(fields.get("spec", "")), "inherited": False, "exempt": False})
    return out


def spec_sections():
    secs = {}
    for path in sorted(glob.glob(os.path.join(ROOT, "spec/*.md"))):
        rel = os.path.relpath(path, ROOT)
        for line in open(path):
            m = HEADING.match(line)
            if m:
                secs.setdefault(rel, []).append((m.group(1), m.group(2).strip()))
    return secs


# (file, section, anchor, a substring of the rule's sentence). Every MUST sentence matches one;
# the others are refusal rules ("cannot", "refused", "only") checked by negative tests.
RULES = [
    ("spec/commits.md", "1", "commit fits a blob", "fits `MAX_BLOB` (spec/data-model.md §6), or the writer refuses it"),
    ("spec/commits.md", "2", "role commit no expires", "Role commits MUST NOT carry `expires`"),
    ("spec/commits.md", "2", "created one minting", "`created.0` part MUST be exactly one minting of the record"),
    ("spec/commits.md", "2", "class from the key", "For such a part: a writer MUST NOT write one"),
    ("spec/commits.md", "3", "shared key commit form", "(a link key, a thing with several key grants) MUST use it"),
    ("spec/commits.md", "3", "commit form kinds", "and every compaction snapshot MUST use it"),
    ("spec/commits.md", "4", "signature", "signature MUST verify"),
    ("spec/history.md", "4", "keep at least", "compaction MUST NOT drop it"),
    ("spec/history.md", "4", "unread delete margin", "Right holders MUST NOT delete it at peers that keep it in a blind store before `MAX_DRIFT` past"),
    ("spec/history.md", "4", "purge on replace cover", "MUST write a compaction snapshot of the aspect from its whole state"),
    ("spec/history.md", "4", "purge on replace drop", "Every node MUST drop a held purge-on-replace body"),
    ("spec/history.md", "5", "covering copies", "MUST NOT count a body covered unless the snapshot holds each live write"),
    ("spec/history.md", "8", "purge not role-class", "It MUST NOT name role-class deltas"),
    ("spec/history.md", "7", "fire kept", "A writer MUST NOT write a fire the setting it holds would not keep"),
    ("spec/history.md", "14", "undo roles", "MUST hold the roles any write of the same deltas needs"),
    ("spec/history.md", "14", "undo revives nothing", "MUST NOT write back content of writes gone at it"),
    ("spec/history.md", "14", "undo expiry", "MUST give the commit an expiry no later than"),
    ("spec/history.md", "14", "undo needs kept history", "MUST NOT undo a part whose inverse **restores** replaced content"),
    ("spec/crypto.md", "1", "batch verification", "Batch and single verification MUST agree"),
    ("spec/keys.md", "11", "encrypt under covering epoch", "MUST NOT **encrypt under**"),
    ("spec/keys.md", "10", "covers by names", "**covers** a departure of M that concerns r when"),
    ("spec/keys.md", "17", "passing on", "under an epoch it chooses"),
    ("spec/sync-store.md", "2", "deposit key", "every holder of sync or above derives it, and nobody else"),
    ("spec/data-model.md", "5", "cbor profile", "A decoder MUST reject anything outside it"),
    ("spec/data-model.md", "6", "chunk threshold", "MUST be chunked; one at or below it MUST NOT be"),
    ("spec/data-model.md", "6", "unreadable link", "A read that materializes a link it cannot read"),
    ("spec/permissions.md", "1.6", "mint admin removable", "Admins are equal and may remove each other, the mint admin included"),
    ("spec/permissions.md", "1.1", "role-class by admins", "are written only by its admins"),
    ("spec/permissions.md", "2.3", "may-grant scope", "Holders by may-grant cannot change or remove any other grant"),
    ("spec/keys.md", "13", "required rotation", "MUST do so before it next encrypts"),
    ("spec/keys.md", "12", "holders", "boxes a holder M, per role, at the keysets Seal gives"),
    ("spec/permissions.md", "2.3", "finalize", "MUST write the finalize before its next commit encrypting under T"),
    ("spec/keys.md", "15", "drop lost secrets", "MUST drop those role secrets"),
    ("spec/sync-status.md", "4", "stranded", "stranded node MUST send a Stranded message"),
    ("spec/validity.md", "1.7", "frontier received", "frontier MUST NOT list a commit A had not received"),
    ("spec/validity.md", "2.2", "admin-only", "A writer that does not hold admin on N MUST NOT write one"),
    ("spec/validity.md", "4", "dot reuse", "One dot names one write"),
    ("spec/links.md", "4", "removed node's links", "MUST tell whoever removes a holder of S"),
    ("spec/links.md", "4", "link finalized", "MUST write that removal once L's grant has expired"),
    ("spec/links.md", "3", "joiner's leave", "A node acting as it MUST write it once it holds that history"),
    ("spec/sync-store.md", "6", "delete opened", "taken at a node keeping S in a blind store only on a connection where S is open"),
    ("spec/sync-store.md", "6", "stamp refusals", "Refused: a bad stamp"),
    ("spec/sync-deposits.md", "1", "deposit refusals", "Answers: 0 taken"),
    ("spec/sync-store.md", "6", "delete", "each item one signature under a head write key"),
    ("spec/sync-streams.md", "1", "flow control", "MUST NOT close a connection over unwritten bytes below"),
    ("spec/sync-judgement.md", "4", "between readers", "no Delete or Deposit item is sent between readers"),
    ("spec/sync-deposits.md", "1", "deposit budget", "one per unit, shared by its durable and ephemeral deposits"),
    ("spec/sync-deposits.md", "1", "deposit from anyone", "on a connection where S is open (spec/sync-opens.md §4 What a request is answered), whoever offers it"),
    ("spec/sync-transport.md", "1", "node key check", "a client MUST check the node's key"),
    ("spec/sync-transport.md", "2", "no 0-rtt", "0-RTT MUST NOT be used"),
    ("spec/sync-transport.md", "2", "mutual auth", "Both sides MUST authenticate"),
    ("spec/versioning.md", "1", "read older", "Readers MUST accept every older version forever"),
    ("spec/versioning.md", "1", "oldest writer version", "Writers MUST emit the oldest version"),
    ("spec/versioning.md", "2", "park unknown", "A node MUST NOT discard, reject or crash"),
    ("spec/versioning.md", "2", "reject malformed", "MUST be rejected, never parked"),
    ("spec/versioning.md", "4", "additive version", "MUST be an additive superset"),
    ("spec/versioning.md", "4", "additive version", "a new revision MUST NOT"),
    ("spec/versioning.md", "5", "mistyped reads absent", "MUST NOT be taken as a value of the type"),
    ("spec/wire.md", "5", "unpad", "which MUST be present"),
    ("spec/wire.md", "4", "header flags", "Other bits are reserved and MUST be zero"),
    ("spec/commits.md", "1", "one path", "a writer MUST use that form"),
    ("spec/wire.md", "10", "reserved flags", "reserved and MUST be zero"),
]
# Rules nothing can test yet, with why; not counted as gaps.
VACUOUS = {
    ("spec/crypto.md", "1", "batch verification"): "no batch verification exists (osis-crypto sign.rs)",
    ("spec/versioning.md", "1", "read older"): "FORMAT_VERSION is 1: no older version",
    ("spec/versioning.md", "1", "oldest writer version"): "FORMAT_VERSION is 1: every commit is version 1",
}
# Sentences that use the words without stating a rule.
NOT_RULES = ["MUST, MUST NOT, SHOULD are normative"]
SENTENCE = re.compile(r"(?<=[.;:])\s+(?=[A-Z*`])")


def spec_sentences():
    """(file, section, sentence) for every sentence of spec/*.md, sections as numbered headings."""
    out = []
    for path in sorted(glob.glob(os.path.join(ROOT, "spec/*.md"))):
        rel, sec = os.path.relpath(path, ROOT), "0"
        for line in open(path):
            m = HEADING.match(line)
            if m:
                # a section's title is text of it: an anchor may name the section
                sec = m.group(1)
                out.append((rel, sec, m.group(2).strip()))
                continue
            for s in SENTENCE.split(line.strip().lstrip("-0123456789. ")):
                if s:
                    out.append((rel, sec, s))
    return out


def within(n, sec):
    """Whether section n is sec or one of its subsections: a RULES entry of §N names a rule there."""
    return n == sec or n.startswith(sec + ".")


def rules():
    """The checklist: MUST sentences and RULES entries, with problems (unanchored, stale)."""
    sents = spec_sentences()
    items, problems = {}, []
    for f, sec, a, sub in RULES:
        hit = [s for g, n, s in sents if g == f and within(n, sec) and sub in s]
        if not hit:
            problems.append(f"stale rule: {f} §{sec} ({a}): `{sub}` not found")
            continue
        it = items.setdefault((f, sec, a), {"musts": [], "text": hit[0]})
        it["musts"] += [s for s in hit if re.search(r"\bMUST\b", s)]
    for f, sec, s in sents:
        if re.search(r"\bMUST\b", s) and not any(n in s for n in NOT_RULES):
            if not any(g == f and within(sec, n) and sub in s for g, n, _, sub in RULES):
                problems.append(f"unanchored MUST: {f} §{sec}: {s[:120]}")
    shoulds = [(f, sec, s) for f, sec, s in sents if re.search(r"\bSHOULD\b", s) and not any(n in s for n in NOT_RULES)]
    return items, problems, shoulds


MARKUP = re.compile(r"[\s`*_]+")


def norm(s):
    return MARKUP.sub(" ", s.lower()).strip()


def stray_anchors(tests, sents, rule_keys):
    """A problem per test citation whose anchor is neither a RULES anchor of its
    section nor names rules of it: an anchor is rule names separated by `;`, each `name` or `name:
    gloss`, and each name must be text of the section or its subsections (fail closed: an anchor
    nothing matches is reported)."""
    text = {}
    for f, sec, s in sents:
        parts = sec.split(".")
        for k in range(1, len(parts) + 1):
            key = (f, ".".join(parts[:k]))
            text[key] = text.get(key, "") + " " + norm(s)
    out = []
    for t in tests:
        for f, s, a in sorted(set(t["cites"]), key=str):
            if not a or (f, s, a) in rule_keys:
                continue
            missing = [n.split(":")[0].strip() for n in a.split(";") if norm(n.split(":")[0]) not in text.get((f, s), "")]
            if missing:
                names = "; ".join(f"`{n}`" for n in missing)
                out.append(f"stray anchor: `{t['id']}` cites {f} §{s} ({a}): {names} is no text of §{s} (each `;` piece's name, before any `:`, must be)")
    return out


def issue_cites():
    by = {}
    for path in sorted(glob.glob(os.path.join(ROOT, "issues/*.md"))):
        for f, s, a in citations(open(path).read()):
            if a:
                by.setdefault((f, s, a), set()).add(os.path.relpath(path, ROOT))
    return by


def short(s, n=110):
    s = s.replace("|", "/")
    return s if len(s) <= n else s[: n - 1] + "…"


def render():
    tests = rust_tests() + vector_cases()
    secs = spec_sections()
    by, anchored = {}, {}
    for t in tests:
        for f, s, a in set(t["cites"]):
            # A citation of §N.M also counts for §N.
            parts = s.split(".")
            for k in range(1, len(parts) + 1):
                by.setdefault((f, ".".join(parts[:k])), set()).add(t["id"])
            if a:
                anchored.setdefault((f, s, a), set()).add(t["id"])
    items, problems, shoulds = rules()
    problems += stray_anchors(tests, spec_sentences(), {(f, s, a) for f, s, a, _ in RULES})
    issued = issue_cites()
    musts = sum(1 for it in items.values() if it["musts"])
    tested = {k for k in items if anchored.get(k)}
    gaps_r = [k for k in items if k not in tested and k not in VACUOUS]
    open_r = [k for k in gaps_r if not issued.get(k)]
    lines = [
        "# Spec-to-test map",
        "> Summary: Generated by tools/spec_map.py (do not edit): for each numbered spec section, the tests and vector cases citing it; every MUST sentence and refusal rule with the tests and issues citing its anchor; then the gaps and the tests that cite nothing.",
        "",
        f"{len(tests)} tests and vector cases; {sum(1 for t in tests if t['inherited'])} cite only through their file header.",
        f"Rules: {len(items)} anchors ({musts} holding MUST sentences, the rest refusal rules); {len(tested)} tested, {len(gaps_r) - len(open_r)} untested with an issue, {len(open_r)} with neither, {len(VACUOUS)} vacuous.",
        "",
    ]
    gaps = []
    for f, its in secs.items():
        lines += [f"## {f}", "", "| § | section | n | tests |", "|---|---|---|---|"]
        for s, title in its:
            ids = sorted(by.get((f, s), ()))
            if not ids:
                gaps.append(f"{f} §{s} {title}")
            shown = ", ".join(f"`{i}`" for i in ids[:SHOWN]) + (f" +{len(ids) - SHOWN}" if len(ids) > SHOWN else "")
            lines.append(f"| {s} | {title} | {len(ids)} | {shown} |")
        lines.append("")
    lines += ["## MUSTs and refusal rules", "", "Cite a rule as `spec/<file>.md §N (anchor)`.", "", "| rule | kind | tests | issues | sentence |", "|---|---|---|---|---|"]
    for (f, s, a), it in items.items():
        ids = sorted(anchored.get((f, s, a), ()))
        shown = ", ".join(f"`{i}`" for i in ids[:4]) + (f" +{len(ids) - 4}" if len(ids) > 4 else "")
        iss = ", ".join(sorted(issued.get((f, s, a), ()))) or (f"vacuous: {VACUOUS[(f, s, a)]}" if (f, s, a) in VACUOUS else "")
        lines.append(f"| {f} §{s} ({a}) | {'MUST' if it['musts'] else 'rule'} | {shown} | {iss} | {short(it['text'])} |")
    lines += ["", "## MUSTs without a test", ""]
    lines += [f"- {f} §{s} ({a}): {', '.join(sorted(issued[(f, s, a)])) if issued.get((f, s, a)) else 'no issue'}" for f, s, a in gaps_r] or ["None."]
    lines += [""]
    if problems:
        lines += ["## Rule table problems", ""] + [f"- {p}" for p in problems] + [""]
    lines += ["## SHOULDs (not gated; notes/gate.md)", ""] + [f"- {f} §{s}: {short(t, 140)}" for f, s, t in shoulds] + [""]
    unknown = sorted({f"{f} §{s}" for t in tests for f, s, _ in t["cites"] if not any(x == s for x, _ in secs.get(f, []))})
    lines += ["## Gaps (sections nothing cites)", ""] + [f"- {g}" for g in gaps] + [""]
    if unknown:
        lines += ["## Citations of unknown sections", ""] + [f"- {u}" for u in unknown] + [""]
    uncited = [t["id"] for t in tests if not t["cites"] and not t["exempt"]]
    exempt = [t["id"] for t in tests if not t["cites"] and t["exempt"]]
    lines += ["## Uncited tests", ""] + ([f"- `{u}`" for u in uncited] or ["None."]) + [""]
    lines += ["## Exempt (models, or `spec: none` infrastructure tests)", "", f"{len(exempt)} tests.", ""]
    return "\n".join(lines), uncited, open_r, problems


# --- Placement: does the cited section hold what the citing text is about? ---
# WORD: a word, an identifier's pieces included; STOP: words that place nothing.
STOP = set("""the and for with that this its are not but any from was has have each one into only
which when where than then also all can may must does other own whose what who once still both
none being been them they their there here such these those more most same over under after before
between while every per via out off too our use used uses using see spec section rule rules step
item let mut pub self impl test tests some like just get set new""".split())
WORD = re.compile(r"[A-Za-z][a-z]+|[A-Z]+(?![a-z])")
SPEC_CITE = re.compile(r"spec/[\w-]+\.md\s*§\s*[\d.]+|§\s*[\d.]+")
# After the number: an optional `step N` (rule, item), then an optional name: capitalised, read up
# to punctuation (`§1.7 Frontier`, `§3 (The setting)`); a code name in backticks is matched to be
# passed over.
AFTER = re.compile(r"\s*(?:[,:]?\s*(?:step|rule|item)s?\s+(\d+)[,:]?)?\s*\(?\s*(`[^`\n]+`|[A-Z][^;:,.()/\"\[\]]{0,60})?")
COMMENT = re.compile(r"^\s*(?://[/!]?|#|\\\*|\(\*)\s?")
PLACED = (".rs", ".md", ".py", ".tla", ".cfg", ".vec", ".sh", ".toml", ".txt")
# Not read: spec/ (its own cross-references), docs/ (may lag), consumed complaints, generated output.
UNPLACED = ("spec/", "docs/", "notes/complaints/", "notes/testing-map.md")
STRICT = ("gone", "item", "name")


def stem(w):
    w = w.lower()
    for suf, rep in (("ies", "y"), ("ing", ""), ("ed", ""), ("es", "e"), ("s", "")):
        if w.endswith(suf) and len(w) - len(suf) >= 4 and not w.endswith("ss"):
            return w[: -len(suf)] + rep
    return w


def words(text):
    return [s for s in (stem(w) for w in WORD.findall(text.replace("_", " "))) if len(s) >= 3 and s not in STOP]


def spec_tree(texts=None):
    """{file: {§: {"title", "own": text up to the next heading, "bold": defined terms, "items":
    numbers of its numbered list}}}, from `texts` ({file: text}, default spec/*.md)."""
    if texts is None:
        texts = {os.path.relpath(p, ROOT): open(p).read() for p in sorted(glob.glob(os.path.join(ROOT, "spec/*.md")))}
    tree = {}
    for rel, text in texts.items():
        secs, cur = {}, None
        for line in text.splitlines(keepends=True):
            m = HEADING.match(line)
            if m:
                cur = secs[m.group(1)] = {"title": m.group(2).strip(), "own": "", "bold": [], "items": set()}
            elif cur:
                cur["own"] += line
                cur["bold"] += re.findall(r"\*\*([^*]+)\*\*", line)
                im = re.match(r"\s*(\d+)\.\s", line)
                if im:
                    cur["items"].add(im.group(1))
        tree[rel] = secs
    return tree


def weights(tree):
    """Each section's word vector from its own text (title 3x, bold terms 2x), weighted by rarity
    across all sections and scaled to length 1, so a long section does not win by size."""
    import math
    tf, df = {}, {}
    for f, secs in tree.items():
        for n, s in secs.items():
            w = {}
            for text, k in ((s["own"], 1), (" ".join(s["bold"]), 2), (s["title"], 3)):
                for t in words(text):
                    w[t] = w.get(t, 0) + k
            tf[(f, n)] = w
            for t in w:
                df[t] = df.get(t, 0) + 1
    idf = {t: math.log(len(tf) / d) for t, d in df.items()}
    vec = {}
    for key, w in tf.items():
        v = {t: idf[t] * math.log1p(c) for t, c in w.items()}
        size = math.sqrt(sum(x * x for x in v.values())) or 1
        vec[key] = {t: x / size for t, x in v.items()}
    return vec, idf


def score(ctx, vec, idf):
    return 10 * sum(idf[t] * vec[t] for t in ctx if t in vec)


def name_hit(name, text):
    """Words of the longest prefix of `name` that is text of `text` (both normalized), else 0."""
    ws = [w.removesuffix("'s") for w in norm(name).split()]  # `Prove's copies` names Prove
    for k in range(len(ws), 0, -1):
        if all(x in ("the", "a", "an") for x in ws[:k]):
            return 0
        if re.search(r"(?<!\w)" + re.escape(" ".join(ws[:k])) + r"(?!\w)", text):
            return k
    return 0


def blocks(path, lines):
    """Paragraphs, as (first, end) line indexes: in code a run of comment lines, else a run of
    non-blank lines up to the next bullet or heading."""
    code = not path.endswith((".md", ".txt", ".vec"))
    out, i = [], 0
    while i < len(lines):
        j = i + 1
        if code and COMMENT.match(lines[i]):
            while j < len(lines) and COMMENT.match(lines[j]):
                j += 1
        elif not code and lines[i].strip():
            while j < len(lines) and lines[j].strip() and not re.match(r"\s*(?:[-*]|\d+\.)\s|#", lines[j]):
                j += 1
        out.append((i, j))
        i = j
    return out


def placed_files():
    out = subprocess.run(["git", "ls-files", "-co", "--exclude-standard"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split()
    return [p for p in out if p.endswith(PLACED) and not p.startswith(UNPLACED) and os.path.isfile(os.path.join(ROOT, p))]


def placement(files=None, tree=None):
    """(path, line, file, §, kind, detail, snippet) per citation whose section may not hold what
    the citing text is about (the module docstring's Placement)."""
    tree = tree or spec_tree()
    vec, idf = weights(tree)
    full = {}  # (file, §): the normalized text of § and its subsections
    for f, secs in tree.items():
        for n, s in secs.items():
            parts = n.split(".")
            for k in range(1, len(parts) + 1):
                key = (f, ".".join(parts[:k]))
                full[key] = full.get(key, "") + " " + norm(s["title"] + " " + s["own"])
    out = []
    for path in files or placed_files():
        raw = open(os.path.join(ROOT, path), errors="replace").read()
        if path.endswith((".tla", ".cfg")):
            raw = raw.replace("\\S ", "§")
        lines = raw.splitlines()
        hc = citations(" ".join(l[3:] for l in lines if l.startswith("//!")))
        default = hc[0][0] if hc else None
        for a, b in blocks(path, lines):
            text = "\n".join(COMMENT.sub("", l) for l in lines[a:b])
            if "§" not in text:
                continue
            nxt = next((l for l in lines[b : b + 6] if not l.strip().startswith("#[")), "")
            fn = FN.match(nxt).group(1) if FN.match(nxt) else ""  # a test's name says what it checks
            found, cur, outside = [], default, None
            for m in CITE.finditer(text):
                # as citations() reads them: a note's or a standard's §, and those listed after it
                if OUTSIDE.search(text, 0, m.start()) or (outside is not None and not m.group(1) and JOIN.fullmatch(text, outside, m.start())):
                    outside = m.end()
                    continue
                outside = None
                cur = m.group(1) or cur
                if cur in tree:
                    found.append((m, cur, m.group(2)))
            cited = {(f, n) for _, f, n in found}
            for m, f, sec in found:
                secs = tree[f]
                line = a + text.count("\n", 0, m.start()) + 1
                snippet = " ".join(text[max(0, m.start() - 60) : m.end() + 80].split())

                def flag(kind, detail):
                    out.append((path, line, f, sec, kind, detail, snippet))

                if sec not in secs:
                    flag("gone", f"no §{sec} in {f}")
                    continue
                after = AFTER.match(text, m.end())
                if after.group(1) and after.group(1) not in secs[sec]["items"]:
                    flag("item", f"§{sec} has no numbered item {after.group(1)}")
                name = " ".join((after.group(2) or "").split())
                if name and not name.startswith("`"):  # a code name: often schema/core.osis's, not prose
                    n_ = norm(name) + " "
                    here = [n for n in secs if within(n, sec) and any(n_.startswith(norm(t) + " ") for t in [secs[n]["title"]] + secs[n]["bold"])]
                    if sec in here:
                        continue  # names §'s heading or a term it defines: placed
                    hit = name_hit(name, full[(f, sec)])
                    heads = [n for n, s in secs.items() if not within(n, sec) and n_.startswith(norm(s["title"]) + " ")]
                    if heads and not here and hit < len(norm(secs[heads[0]]["title"]).split()):
                        flag("name", f"`{name}` is the heading of §{heads[0]}")
                        continue
                    if not hit:
                        flag("name", f"`{name}` is no text of §{sec}")
                        continue
                    if len(here) == 1:
                        flag("narrow", f"`{name}` is §{here[0]} {secs[here[0]]['title']}")
                        continue
                ctx = set(words(SPEC_CITE.sub(" ", text[max(0, m.start() - 200) : m.end() + 200]) + " " + fn))
                sub = {n: score(ctx, vec[(f, n)], idf) for n in secs if within(n, sec)}
                mine = max(sub.values())
                # a section the same paragraph cites is no better place for this citation
                rivals = [(score(ctx, vec[(f, n)], idf), n) for n in secs if not within(n, sec) and not any(g == f and (within(n, c) or within(c, n)) for g, c in cited)]
                best = max(rivals, default=(0, None))
                if best[0] > 2 * mine + 3:
                    flag("terms", f"§{best[1]} {secs[best[1]]['title']} scores {best[0]:.0f}, §{sec} {mine:.0f}")
                    continue
                kid = max(((v, n) for n, v in sub.items() if n != sec), default=(0, None))
                if kid[0] > 2 * sub[sec] + 3:
                    flag("narrow", f"§{kid[1]} {secs[kid[1]]['title']} scores {kid[0]:.0f}, §{sec}'s own text {sub[sec]:.0f}")
    return out


def main():
    args = sys.argv[1:]
    if args[:1] == ["--placement"]:
        only = set(args[1:])
        found = [r for r in placement() if not only or r[2] in only]
        for path, line, f, sec, kind, detail, snippet in found:
            print(f"{path}:{line}: {f} §{sec} [{kind}] {detail}\n    {snippet}")
        sys.exit(1 if any(r[4] in STRICT for r in found) else 0)
    if any(a not in ("--uncited", "--gaps") for a in args):
        sys.exit(f"usage: spec_map.py [--uncited] [--gaps] | --placement [spec/<file>.md...] (got {' '.join(args)})")
    text, uncited, open_r, problems = render()
    if args:
        bad = False
        if "--uncited" in args:
            for u in uncited:
                print(f"uncited test: {u}")
            bad |= bool(uncited)
        if "--gaps" in args:
            for f, s, a in open_r:
                print(f"no test or issue: {f} §{s} ({a})")
            for p in problems:
                print(p)
            bad |= bool(open_r or problems)
        sys.exit(1 if bad else 0)
    with open(OUT, "w") as f:
        f.write(text)
    print(f"wrote {os.path.relpath(OUT, ROOT)}")


if __name__ == "__main__":
    main()
