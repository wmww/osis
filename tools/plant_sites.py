#!/usr/bin/env python3
"""Plant sites for tools/mutate.py in Rust files: comparisons flipped at their boundary (`<` to
`<=`, `==` to `!=`), `if` conditions never true, each `&&`/`||` clause dropped (made neutral),
`+ 1`/`- 1` dropped, `min`/`max` swapped. Skips tests (`#[test]`, `#[cfg(test)]` items), const
fns, macro_rules, consts and statics, assertion and logging macros, comments and literals, and an
expression continued on the next line. Every site is a FILE:N OLD NEW that mutate.py plants (OLD
once on line N, an expression, no two crossing).

Usage: python3 tools/plant_sites.py FILE... > SITES.json
       python3 tools/mutate.py --sites SITES.json -- <cargo test args>

Prints a JSON list of [FILE:N, OLD, NEW, kind]; edit it to drop sites before a run. Text-based,
not a parser: a site that does not build is built alone by mutate.py and reads "does not build"."""
import json, re, sys

KW_STOP = {"if", "while", "return", "match", "in", "let", "else", "for", "break", "mut"}


def mask(text):
    """Same-length text with string/char literal contents and comments replaced by spaces."""
    out = list(text)
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            for k in range(i, j):
                out[k] = " "
            i = j
        elif text.startswith("/*", i):
            j = text.find("*/", i)
            j = n if j < 0 else j + 2
            for k in range(i, j):
                if out[k] != "\n":
                    out[k] = " "
            i = j
        elif c == '"' or (c == "r" and re.match(r'r#*"', text[i:]) and (i == 0 or not (text[i-1].isalnum() or text[i-1] == "_"))):
            if c == "r":
                m = re.match(r'r(#*)"', text[i:])
                end = '"' + m.group(1)
                j = text.find(end, i + len(m.group(0)))
                j = n if j < 0 else j + len(end)
            else:
                j = i + 1
                while j < n and text[j] != '"':
                    j += 2 if text[j] == "\\" else 1
                j += 1
            for k in range(i + 1, j - 1):
                if out[k] != "\n":
                    out[k] = "X"
            i = j
        elif c == "'":
            m = re.match(r"'(\\.[^']*|[^'\\])'", text[i:])
            if m:
                for k in range(i + 1, i + len(m.group(0)) - 1):
                    out[k] = "X"
                i += len(m.group(0))
            else:
                i += 1
        else:
            i += 1
    return "".join(out)


def skipped_lines(m):
    """Line indexes (0-based) inside #[cfg(test)] / #[test] items, const fns, macro_rules."""
    lines = m.split("\n")
    skip = set()
    i = 0
    while i < len(lines):
        s = lines[i].strip()
        trig = s.startswith("#[cfg(test") or s.startswith("#[test]") or s.startswith("#[cfg(any(test") or s.startswith("#[cfg(fuzzing") \
            or re.search(r"\bconst fn\b", s) or s.startswith("macro_rules!")
        if trig:
            # find the item's opening brace from here, then its end
            j, depth, opened = i, 0, False
            while j < len(lines):
                skip.add(j)
                for ch in lines[j]:
                    if ch == "{":
                        depth += 1
                        opened = True
                    elif ch == "}":
                        depth -= 1
                if opened and depth <= 0:
                    break
                if not opened and lines[j].rstrip().endswith(";") and j > i:
                    break
                j += 1
            i = j + 1
        else:
            i += 1
    return skip


OPENERS, CLOSERS = "([{", ")]}"


def scan_left(m, i, lo, stops):
    """Start of the operand ending just before i (exclusive bound lo: line start)."""
    j = i - 1
    while j >= lo and m[j] == " ":
        j -= 1
    end = j + 1
    depth = 0
    while j >= lo:
        c = m[j]
        if c in CLOSERS:
            depth += 1
        elif c in OPENERS:
            if depth == 0:
                break
            depth -= 1
        elif depth == 0:
            hit = False
            for s in stops:
                if m.startswith(s, j - len(s) + 1) and j - len(s) + 1 >= lo:
                    hit = True
                    break
            if hit:
                break
            if c in ",;|":
                break
            if c == ">" and j > lo and m[j - 1] in "=-":
                break
            if c == "=" and not (m[j - 1:j] in ("=", "!", "<", ">") or m[j + 1:j + 2] == "="):
                break
            if c == " ":
                # keyword before?
                w = re.search(r"([A-Za-z_]+)$", m[lo:j])
                if w and w.group(1) in KW_STOP:
                    break
        j -= 1
    if depth != 0:
        return None
    start = j + 1
    while start < end and m[start] == " ":
        start += 1
    return start if start < end else None


def scan_right(m, i, hi, stops):
    """End (exclusive) of the operand starting at i, within the line [.., hi)."""
    j = i
    while j < hi and m[j] == " ":
        j += 1
    start = j
    depth = 0
    while j < hi:
        c = m[j]
        if c in OPENERS:
            if c == "{" and depth == 0 and j > 0 and m[j - 1] == " ":
                break
            depth += 1
        elif c in CLOSERS:
            if depth == 0:
                break
            depth -= 1
        elif depth == 0:
            if any(m.startswith(s, j) for s in stops):
                break
            if c in ",;" or m.startswith("=>", j) or m.startswith("..", j) or (c == "=" and not (m.startswith("==", j) or m[j - 1] in "=!<>")):
                break
            if c == "|" and not m.startswith("||", j):
                break
            w = re.match(r" (else|as\s+\S+\s*\{)\b", m[j:hi])
            if w and w.group(1) == "else":
                break
        j += 1
    if depth != 0:
        return None
    end = j
    while end > start and m[end - 1] == " ":
        end -= 1
    return end if end > start else None


CMP = {"<": "<=", "<=": "<", ">": ">=", ">=": ">", "==": "!=", "!=": "=="}
CMP_STOPS = ["&&", "||", " < ", " <= ", " > ", " >= ", " == ", " != "]


def cont_ok(lines, ln):
    """The expression on line ln does not continue on the next line (other than by && / ||)."""
    if ln + 1 >= len(lines):
        return True
    nxt = lines[ln + 1].strip()
    if not nxt:
        return True
    return not re.match(r"^(\.|\?|\+|-[^>]|\*|/[^/]|%|as\b|<|>|==|!=|&[^&]|\|[^|])", nxt)


def sites(path):
    text = open(path).read()
    m = mask(text)
    lines_t, lines_m = text.split("\n"), m.split("\n")
    skip = skipped_lines(m)
    out = []
    for ln, (lt, lm) in enumerate(zip(lines_t, lines_m)):
        if ln in skip:
            continue
        s = lm.strip()
        if not s or re.search(r"\b(debug_assert\w*|assert\w*|eprintln|println|write|writeln|format|trace|debug|info|warn|error|panic|unreachable)!", lm):
            continue
        if re.match(r"\s*(pub(\([^)]*\))?\s+)?(const|static)\b", lm) or s.startswith("#"):
            continue
        lo, hi = 0, len(lm)
        if not cont_ok(lines_m, ln):
            continue
        # comparisons
        for mo in re.finditer(r"(?<=[ ])(<=|>=|==|!=|<|>)(?= )", lm):
            op = mo.group(1)
            a = scan_left(lm, mo.start(), lo, ["&&", "||"])
            b = scan_right(lm, mo.end(), hi, CMP_STOPS)
            if a is None or b is None:
                continue
            old = lt[a:b]
            new = lt[a:mo.start()] + CMP[op] + lt[mo.end():b]
            out.append([ln, a, b, old, new, "cmp"])
        # min / max swaps
        for mo in re.finditer(r"\.(min|max)\(", lm):
            # receiver: postfix chain to the left
            j = mo.start() - 1
            depth = 0
            while j >= 0:
                c = lm[j]
                if c in CLOSERS:
                    depth += 1
                elif c in OPENERS:
                    if depth == 0:
                        break
                    depth -= 1
                elif depth == 0 and not (c.isalnum() or c in "_.:&*") or lm[j - 1 : j + 1] == "..":
                    break
                j -= 1
            a = j + 1
            # args
            k, depth = mo.end(), 1
            while k < hi and depth:
                if lm[k] in OPENERS:
                    depth += 1
                elif lm[k] in CLOSERS:
                    depth -= 1
                k += 1
            if depth or a >= mo.start():
                continue
            other = "max" if mo.group(1) == "min" else "min"
            old = lt[a:k]
            new = lt[a:mo.start()] + "." + other + "(" + lt[mo.end():k]
            out.append([ln, a, k, old, new, "minmax"])
        # +1 / -1 dropped
        for mo in re.finditer(r" ([+-]) 1(?![\d._a-zA-Z])", lm):
            after = lm[mo.end():mo.end() + 2].strip()
            if after[:1] in ("*", "/", "%"):
                continue
            # `+`/`-` bind left to right: the operand is the whole sum before it (`n - k + 1`, not `k + 1`)
            a = scan_left(lm, mo.start(), lo, ["&&", "||", " < ", " <= ", " > ", " >= ", " == ", " != ", " & ", " ^ ", " << ", " >> ", ".."])
            if a is None:
                continue
            old = lt[a:mo.end()]
            new = lt[a:mo.start()]
            out.append([ln, a, mo.end(), old, new, "pm1"])
        # if condition never fires
        mo = re.match(r"^(\s*(?:\}\s*else\s+)?if )(.*) \{$", lm)
        if mo and not re.search(r"\blet\b", mo.group(2)):
            a, b = mo.end(1), mo.end(2)
            out.append([ln, a, b, lt[a:b], "false", "if"])
        # && / || clauses
        for mo in re.finditer(r"(&&|\|\|)", lm):
            op = mo.group(1)
            if op == "||" and re.search(r"(^|[(,=]|\bmove|\breturn)\s*$", lm[:mo.start()]):
                continue
            stops = ["&&", "||"] if op == "&&" else ["||"]
            neutral = "true" if op == "&&" else "false"
            b0 = mo.end()
            b = scan_right(lm, b0, hi, stops)
            if b is not None:
                a = b0
                while lm[a] == " ":
                    a += 1
                out.append([ln, a, b, lt[a:b], neutral, "clause"])
            if lm[:mo.start()].strip():
                a = scan_left(lm, mo.start(), lo, stops)
                if a is not None:
                    e = mo.start()
                    while lm[e - 1] == " ":
                        e -= 1
                    out.append([ln, a, e, lt[a:e], neutral, "clause"])
    # drop sites not unique on their line, and crossing spans
    res, spans = [], []
    for ln, a, b, old, new, kind in out:
        line = lines_t[ln]
        if line.count(old) != 1 or old.strip() != old or not old or old == new:
            continue
        if old.count("(") != old.count(")") or old.count("[") != old.count("]") or old.count("{") != old.count("}"):
            continue
        if old.lstrip().startswith(".") or old.rstrip().endswith(";"):
            continue
        cross = any(l2 == ln and (a < a2 < b < b2 or a2 < a < b2 < b) for l2, a2, b2 in spans)
        dup = any(l2 == ln and a2 == a and b2 == b for l2, a2, b2 in spans) and kind != "cmp"
        if cross:
            continue
        spans.append((ln, a, b))
        res.append([f"{path}:{ln + 1}", old, new, kind])
    # dedupe identical (site, new)
    seen, final = set(), []
    for r in res:
        key = (r[0], r[1], r[2])
        if key not in seen:
            seen.add(key)
            final.append(r)
    return final


if __name__ == "__main__":
    allsites = []
    for p in sys.argv[1:]:
        allsites += sites(p)
    print("[\n" + ",\n".join(json.dumps(x) for x in allsites) + "\n]")  # a site a line, to edit by hand
