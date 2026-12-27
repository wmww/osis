#!/usr/bin/env python3
"""The gate's failure summary (notes/gate.md, The summary): every failure of its test stages.

  tools/gate_failures.py SEL RESULTS   SEL: the gate's selection file (`run STAGE CMD` and
      `expect STAGE` lines: the stages expected); RESULTS: `STAGE EXIT LOG` per stage run
Exit 0 when every stage passed, 1 on any failure.

A failing test is listed with each failing seed's replay line under it. A target tools/test_watch.py
stopped as hung fails each test it names. Anything the parser cannot account for is a failure too:
a stage that did not run, a target that ended before its summary (a crash, a signal, a hung-seed
exit, a hang naming no test) or exited non-zero after it, an `error` cargo printed outside a
target, a failed-target count that does not add up.

First it lists the costliest properties by the CPU-seconds of each one's process (tools/prop_run.py's
`gate: cost NAME: W s, C CPU-s`).
"""
import collections, os, re, sys

SEGMENT = re.compile(r"^\s+(Running |Doc-tests )")
RESULT = re.compile(r"^test result: (ok|FAILED)\.")
FAILED = re.compile(r"^test (.+?) \.\.\. FAILED$")
HINT = re.compile(r"^error: (?:doc)?test failed, to rerun pass `(.*)`$")
TARGETS = re.compile(r"^error: (\d+) targets? failed:$")
# `seed N (replay: CMD): why` (osis_base::testenv)
SEED = re.compile(r"\b(seed \d+) \(replay: ([^)\n]*)")
# tools/test_watch.py stopping a target: why, then each test still running
HUNG = re.compile(r"^gate: hung: (no test finished .*)$")
HUNG_TEST = re.compile(r"^gate: hung test: (.+)$")
# tools/prop_run.py's line: one test's own process
COST = re.compile(r"^gate: cost (\S+): ([\d.]+) s, ([\d.]+) CPU-s$", re.M)


def cargo_failures(text):
    """[(name, shown)] of a `cargo test --no-fail-fast` log: each failing test with the lines to
    show under it (each seed's replay, or why it hung); anything unaccounted for as (None, why)."""
    segs, stray, hints, declared = [], [], 0, None
    cur = None
    for line in text.split("\n"):
        if SEGMENT.match(line):
            cur = {"head": line.strip(), "lines": [], "result": None, "hint": None}
            segs.append(cur)
            continue
        m = HINT.match(line)
        if m:
            hints += 1
            if cur is None or cur["hint"] is not None:
                stray.append(line)
            else:
                cur["hint"] = m.group(1)
            continue
        m = TARGETS.match(line)
        if m:
            # one count per cargo: tools/targets.py runs one per target
            declared = (declared or 0) + int(m.group(1))
        elif cur is not None and cur["result"] is None:
            cur["lines"].append(line)
            r = RESULT.match(line)
            if r:
                cur["result"] = r.group(1)
        elif line.startswith("error"):
            stray.append(line)
    out = []
    for s in segs:
        where = f"`{s['hint']}`" if s["hint"] else s["head"]
        hung = [m.group(1) for l in s["lines"] if (m := HUNG.match(l))]
        if s["result"] is None and hung:
            names = list(dict.fromkeys(m.group(1) for l in s["lines"] if (m := HUNG_TEST.match(l))))
            if not names:
                out.append((None, f"{where} hung ({hung[0]}), no test named (libtest names one after 60 s): read its output"))
            for name in names:
                out.append((name, [f"hung: {hung[0]}"]))
        elif s["result"] is None:
            out.append((None, f"{where} ended before its summary (a crash, a signal, a hung-seed exit): read its output"))
        elif s["result"] == "ok" and s["hint"]:
            out.append((None, f"{where} passed its tests but exited non-zero (a crash after its summary): read its output"))
        elif s["result"] == "FAILED":
            names = failing(s["lines"])
            if not names:
                out.append((None, f"{where} failed without naming a test: read its output"))
            for name in names:
                out.append((name, seeds(s["lines"], name, names)))
    for line in stray[:3]:
        out.append((None, f"cargo outside a test target: {line[:200]}"))
    if declared is None and (hints or out):
        out.append((None, "cargo ended without its failed-targets count (killed? not --no-fail-fast?): read its output"))
    elif declared is not None and declared != hints:
        out.append((None, f"cargo counted {declared} failed targets, the log shows {hints}: read its output"))
    return out


def failing(lines):
    """A target's failing tests: its `test X ... FAILED` lines and the list after its last `failures:`."""
    names = [FAILED.match(l).group(1) for l in lines if FAILED.match(l)]
    last = max((i for i, l in enumerate(lines) if l == "failures:"), default=None)
    if last is not None:
        names += [l[4:] for l in lines[last + 1:] if l.startswith("    ") and l[4:].strip()]
    return list(dict.fromkeys(names))


def seeds(lines, name, names):
    """Each failing seed of one test as `seed N ... (replay: CMD)`, from its panic section."""
    heads = {f"---- {n} stdout ----" for n in names}
    last = max((i for i, l in enumerate(lines) if l == "failures:"), default=len(lines))
    sec, inside = [], False
    for i, l in enumerate(lines):
        if l in heads:
            inside = l == f"---- {name} stdout ----"
        elif i >= last:
            inside = False
        elif inside:
            sec.append(l)
    return list(dict.fromkeys(f"{a} (replay: {b})" for l in sec for a, b in SEED.findall(l)))


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    sel, res = sys.argv[1:]
    expected = collections.Counter()
    if os.path.exists(sel):
        expected.update(l.split()[1] for l in open(sel).read().split("\n") if l.startswith(("run ", "expect ")))
    results = [(l.split(" ", 2) + ["", ""])[:3] for l in open(res).read().split("\n") if l] if os.path.exists(res) else []
    ran = collections.Counter(r[0] for r in results)
    rows = []  # (kind, stage, text); kind "" for a line shown under the row before
    for stage, n in (expected - ran).items():
        rows.append(("FAILED", stage, f"did not run{f' ({n} of its runs)' if n > 1 else ''} (the heavy-lock hold ended early: read its output)"))
    for stage, rc, log in results:
        if rc == "0":
            continue
        text = open(log, errors="replace").read() if os.path.exists(log) else ""
        fails = cargo_failures(text)
        if not fails:
            fails = [(None, f"exited {rc or '?'} without naming a failing test (a build error, a crash): read its output")]
        for name, shown in fails:
            if name is None:
                rows.append(("FAILED", stage, shown))
                continue
            rows.append(("FAILED", stage, name))
            rows += [("", "", s) for s in shown[:3]] + ([("", "", f"... {len(shown) - 3} more seeds")] if len(shown) > 3 else [])
    cost = [(float(c), n) for _, _, log in results if os.path.exists(log) for n, _, c in COST.findall(open(log, errors="replace").read())]
    if cost:
        print(f"== {len(cost)} properties took {sum(c for c, _ in cost):.0f} CPU-s; the costliest:")
        for c, name in sorted(cost, reverse=True)[:8]:
            print(f"   {c:8.1f} CPU-s  {name}")
    failed = sum(1 for r in results if r[1] != "0")
    print(f"== test stages: {len(results)} run of {max(sum(expected.values()), len(results))}, {failed} failed")
    for kind, stage, text in rows:
        print(f"   {kind} {stage}  {text}" if kind else f"         {text}")
    n = sum(1 for k, _, _ in rows if k)
    if n:
        print(f"== gate FAILED: {n} failures")
        return 1
    if failed:
        print(f"== gate FAILED: {failed} stages failed, the summary found no failure in them: read their output")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
