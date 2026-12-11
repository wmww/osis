#!/usr/bin/env python3
"""Spec-to-test map, by hand (nothing gates on it). Collects every Rust test (`#[test]`
functions, proptest cases included) and every live vector case, with the spec sections each
cites, and writes notes/testing-map.md: per numbered spec section, the tests citing it; then the
sections nothing cites and the tests that cite nothing.

A test's citations: `spec/<file>.md §N[.M]` in the comment or attribute lines right above it
(a bare `§N` refers to the last file named there, else to the file header's); without any, the
citations of the file's `//!` header (marked inherited). Vector cases cite through `spec:`.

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
  python3 tools/spec_map.py --placement [spec/<file>.md...]   list citations to review (above)
Tests: tools/spec_map_test.py."""
import glob, os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "notes/testing-map.md")
SOURCES = ["core", "libs/chat", "cli"]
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
                tests.append({"id": f"{rel}::{name}", "cites": own or header_cites, "inherited": not own})
    return tests


def vector_cases():
    out = []
    for path in sorted(glob.glob(os.path.join(ROOT, "core/test/vectors/**/*.vec"), recursive=True)):
        rel = os.path.relpath(path, ROOT)
        for rec in open(path).read().split("\n\n"):
            fields = dict(l.split(": ", 1) for l in rec.splitlines() if ": " in l and not l.startswith("#"))
            if "case" in fields and "pending" not in fields:
                out.append({"id": f"{rel}#{fields['case']}", "cites": citations(fields.get("spec", "")), "inherited": False})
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


def within(n, sec):
    """Whether section n is sec or one of its subsections."""
    return n == sec or n.startswith(sec + ".")


MARKUP = re.compile(r"[\s`*_]+")


def norm(s):
    return MARKUP.sub(" ", s.lower()).strip()


def short(s, n=110):
    s = s.replace("|", "/")
    return s if len(s) <= n else s[: n - 1] + "…"


def render():
    tests = rust_tests() + vector_cases()
    secs = spec_sections()
    by = {}
    for t in tests:
        for f, s, _ in set(t["cites"]):
            # A citation of §N.M also counts for §N.
            parts = s.split(".")
            for k in range(1, len(parts) + 1):
                by.setdefault((f, ".".join(parts[:k])), set()).add(t["id"])
    lines = [
        "# Spec-to-test map",
        "> Summary: Generated by tools/spec_map.py (do not edit): for each numbered spec section, the tests and vector cases citing it; then the sections nothing cites and the tests that cite nothing.",
        "",
        f"{len(tests)} tests and vector cases; {sum(1 for t in tests if t['inherited'])} cite only through their file header.",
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
    unknown = sorted({f"{f} §{s}" for t in tests for f, s, _ in t["cites"] if not any(x == s for x, _ in secs.get(f, []))})
    lines += ["## Gaps (sections nothing cites)", ""] + [f"- {g}" for g in gaps] + [""]
    if unknown:
        lines += ["## Citations of unknown sections", ""] + [f"- {u}" for u in unknown] + [""]
    uncited = [t["id"] for t in tests if not t["cites"]]
    lines += ["## Uncited tests", ""] + ([f"- `{u}`" for u in uncited] or ["None."]) + [""]
    return "\n".join(lines)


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
    if args:
        sys.exit(f"usage: spec_map.py [--placement [spec/<file>.md...]] (got {' '.join(args)})")
    text = render()
    with open(OUT, "w") as f:
        f.write(text)
    print(f"wrote {os.path.relpath(OUT, ROOT)}")


if __name__ == "__main__":
    main()
