#!/usr/bin/env python3
"""The gate's failure summary (notes/gate.md, The summary): every failure of its test stages.

  tools/gate_failures.py SEL RESULTS [ROOT]   SEL: the gate's selection file (`run LIMIT CMD` and
      `expect LIMIT` lines: the stages expected); RESULTS: `LIMIT EXIT LOG` per stage run; ROOT:
      where tools/test_cost.txt is (default: this checkout; tools/gate_failures_test.py passes a
      fabricated one)
Exit 0 when every stage passed, 1 on any failure.

A failing test is listed with each failing seed's replay line under it. A target tools/test_watch.py
stopped as hung fails each test it names. Anything the parser cannot account for is a failure too:
a stage that did not run, a target that ended before its summary (a crash, a signal, a hung-seed
exit, a hang naming no test) or exited non-zero after it, an `error` cargo printed outside a
target, a failed-target count that does not add up, a sim sweep without its closing tally.

Each test binary the default-test stages ran (tools/test_count.sh: `gate: binary CRATE/NAME`, then
tools/icount's `INSTR <n>`; doctests aside) is held to its line in tools/test_cost.txt, `CRATE/NAME
G` (G its budget in 10^9 user-space instructions, as many threads as it ran): over G, or with no
line, it fails as OVER-COST, with the line to write (ROOM times its count); under G / BAND its line
is stale (STALE-COST: tools/merge-branch land lowers it), as is a line naming a binary its crate's
run lacked. A binary that reached its summary without a count fails: the runner did not apply, or
perf counters are off (`INSTR unavailable`).

First it lists the property and sim stages' runs by CPU-seconds, costliest first: each test's own
process (tools/prop_run.py's `gate: cost NAME: W s, C CPU-s`), or in a log without those each summary
line ending `..., W s, C CPU-s` (osis_base::testenv::run_jobs, sim-sweep, the order harness's
`NAME (SIZE): ...` line, which names test NAME_SIZE), then each test the stage ran with neither.
"""
import collections, math, os, re, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SEGMENT = re.compile(r"^\s+(Running |Doc-tests )")
RESULT = re.compile(r"^test result: (ok|FAILED)\.")
FAILED = re.compile(r"^test (.+?) \.\.\. FAILED$")
PASSED = re.compile(r"^test (.+?) \.\.\. ok$")
HINT = re.compile(r"^error: (?:doc)?test failed, to rerun pass `(.*)`$")
TARGETS = re.compile(r"^error: (\d+) targets? failed:$")
# `seed N (replay: CMD): why` (osis_base::testenv) or `seed N, EMPHASIS (replay: CMD; ...` (order)
SEED = re.compile(r"\b(seed \d+[^()\n]*?) \(replay: ([^;)\n]*)")
SIM_FAILING = re.compile(r'^failing: osis_sim::replay\("(\w+)", (\d+)\)')
SIM_TALLY = re.compile(r"^(\w+) (\d+) (\d+)$")
# tools/test_watch.py stopping a target: why, then each test still running
HUNG = re.compile(r"^gate: hung: (no test finished .*)$")
HUNG_TEST = re.compile(r"^gate: hung test: (.+)$")
# a runner's summary line (not its `(running)` progress line): `NAME[ (SIZE)]: ..., W s, C CPU-s`
CPU = re.compile(r"^(\S+?)(?: \(([^()]*)\))?: .*, ([\d.]+) s, ([\d.]+) CPU-s(?:;.*)?$")
# tools/prop_run.py's line: one test's own process
PROCESS_CPU = re.compile(r"^gate: cost (\S+): ([\d.]+) s, ([\d.]+) CPU-s$")
COST_STAGES = ("gate.properties", "gate.sim")
# The default-test stages, each binary counted (tools/test_watch.py) and held to tools/test_cost.txt
COUNTED_STAGES = ("default-tests", "gate.gui-tests")
COST = "tools/test_cost.txt"
BINARY = re.compile(r"^gate: binary (\S+)$")
INSTR = re.compile(r"^INSTR (\d+)$")
# R: minor consequence. A line G holds its binary between G / BAND and G, so a binary that doubles
# from anywhere in its band fails (a count repeats within about 2%, whatever the load: thread
# timing). 1: any change of a count fails or makes its line stale; infinity: a binary grows unseen
# and a slimmed one's line never goes.
BAND = 2
# R: minor consequence. A new or raised line is written at this multiple of the count seen, inside
# the band: how far a binary grows (tests added) before a landing looks at it again. 1: the next
# added test fails; BAND: a slimmed binary's line goes stale at once.
ROOM = 1.5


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


def sim_failures(text):
    """[(name, shown)] of a sim-sweep log: each failing scenario with its seeds' replays, or (None, why)
    when the sweep did not end with its tally or the tally and the failing list disagree."""
    lines = text.split("\n")
    if "scenario seeds failed" not in lines or not any(l.startswith("elapsed ") for l in lines):
        return [(None, "sim-sweep ended without its tally (a build error, a crash, a hung-seed exit): read its output")]
    t = lines.index("scenario seeds failed")
    tally = sum(int(m.group(3)) for l in lines[t + 1:] if (m := SIM_TALLY.match(l)))
    seeds = sorted({(m.group(1), int(m.group(2))) for l in lines if (m := SIM_FAILING.match(l))})
    out = []
    if tally != len(seeds):
        out.append((None, f"sim-sweep's tally counts {tally} failing seeds, its failing list {len(seeds)}: read its output"))
    by = collections.defaultdict(list)
    for n, s in seeds:
        by[n].append(f'seed {s} (replay: osis_sim::replay("{n}", {s}))')
    out += [(f"sim-sweep:{n}", ss) for n, ss in by.items()]
    return out


def costs(text):
    """([(cpu, wall, name)], [test]) of a stage log: each test's own process as tools/prop_run.py
    measured it (`gate: cost NAME: W s, C CPU-s`) when the log has those, else each runner
    summary line's cost; and each test that ran (passed or failed) with neither."""
    rows, named, own = [], set(), []
    for l in text.split("\n"):
        m = PROCESS_CPU.match(l)
        if m:
            rows.append((float(m.group(3)), float(m.group(2)), m.group(1)))
            named.add(m.group(1))
            continue
        m = CPU.match(l)
        if m:
            name = m.group(1) + (f" ({m.group(2)})" if m.group(2) else "")
            own.append(((float(m.group(4)), float(m.group(3)), name), m.group(1) + ("_" + re.sub(r"\W+", "_", m.group(2)) if m.group(2) else "")))
    if not rows:
        rows = [r for r, _ in own]
        named = {n for _, n in own}
    ran = [m.group(1) for l in text.split("\n") if (m := PASSED.match(l) or FAILED.match(l))]
    return sorted(rows, reverse=True), [t for t in dict.fromkeys(ran) if t not in named]


def budgets(root=ROOT):
    """({CRATE/NAME: G}, [error, ...]) from tools/test_cost.txt."""
    out, errs = {}, []
    path = os.path.join(root, COST)
    if not os.path.exists(path):
        return out, [f"{COST}: missing"]
    for n, line in enumerate(open(path), 1):
        f = line.split()
        if not f or f[0].startswith("#"):
            continue
        try:
            g = float(f[1]) if len(f) == 2 and "/" in f[0] else 0
        except ValueError:
            g = 0
        if not g > 0:
            errs.append(f"{COST}:{n}: want `CRATE/NAME G` (G over 0), got {line.strip()!r}")
        elif f[0] in out:
            errs.append(f"{COST}:{n}: {f[0]}: a second line")
        else:
            out[f[0]] = g
    return out, errs


def instructions(text):
    """({CRATE/NAME: instructions} of a stage log's test binaries (tools/test_count.sh's line, then
    its `INSTR <n>`), [the `Running` header of each that reached its summary without a count])."""
    out, bare, cur = {}, [], None

    def end():
        if cur and cur["result"] and cur["n"] is None:
            bare.append(cur["head"])
        elif cur and cur["n"] is not None and cur["name"]:
            out[cur["name"]] = max(out.get(cur["name"], 0), cur["n"])
    for l in text.split("\n"):
        if m := SEGMENT.match(l):
            end()
            cur = {"head": l.strip(), "name": None, "n": None, "result": False} if m.group(1) == "Running " else None
        elif cur is None:
            continue
        elif m := BINARY.match(l):
            cur["name"] = m.group(1)
        elif m := INSTR.match(l):
            cur["n"] = int(m.group(1))
        elif RESULT.match(l):
            cur["result"] = True
    end()
    return out, bare


def line_g(n):
    """The line to write for a count of n instructions: ROOM times it in G, up to two digits."""
    x = ROOM * n / 1e9
    e = 10.0 ** (math.floor(math.log10(x)) - 1) if x > 0 else 1
    return f"{math.ceil(round(x / e, 6)) * e:.10g}"


def main():
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    sel, res = sys.argv[1:3]
    root = sys.argv[3] if len(sys.argv) == 4 else ROOT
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
        fails = sim_failures(text) if stage == "gate.sim" else cargo_failures(text)
        if not fails:
            fails = [(None, f"exited {rc or '?'} without naming a failing test (a build error, a crash): read its output")]
        for name, shown in fails:
            if name is None:
                rows.append(("FAILED", stage, shown))
                continue
            rows.append(("FAILED", stage, name))
            rows += [("", "", s) for s in shown[:3]] + ([("", "", f"... {len(shown) - 3} more seeds")] if len(shown) > 3 else [])
    cost, bare = [], []
    for stage, _, log in results:
        if stage in COST_STAGES and os.path.exists(log):
            c, b = costs(open(log, errors="replace").read())
            cost += c
            bare += b
    if cost or bare:
        print(f"== property and sim CPU-s, costliest first ({sum(c for c, _, _ in cost):.0f} CPU-s measured)")
        for c, w, name in sorted(cost, reverse=True):
            print(f"   {c:8.1f} CPU-s {w:7.1f} s  {name}")
        for name in bare:
            print(f"          (no CPU line)  {name}")
    # each default-test binary's instructions against its line
    counts, bare = {}, []
    for stage, _, log in results:
        if stage in COUNTED_STAGES and os.path.exists(log):
            c, b = instructions(open(log, errors="replace").read())
            bare += [(stage, h) for h in b]
            for n, i in c.items():
                if i >= counts.get(n, (-1, ""))[0]:
                    counts[n] = (i, stage)
    stale_cost = []
    for stage, h in bare:
        rows.append(("FAILED", stage, f"{h} ran without an instruction count (tools/test_watch.py runs it under tools/test_count.sh; `INSTR unavailable`: perf counters off): read its output"))
    if counts:
        lines, cerrs = budgets(root)
        rows += [("FAILED", "test-cost list", e) for e in cerrs]
        for n, (i, stage) in sorted(counts.items(), key=lambda x: -x[1][0]):
            g, has = i / 1e9, lines.get(n)
            if has is None:
                rows.append(("OVER-COST", stage, f"{n}: {g:.4g} G instructions, no line: add `{n} {line_g(i)}` to {COST}"))
            elif g > has:
                rows.append(("OVER-COST", stage, f"{n}: {g:.4g} G instructions, {g / has:.2f}x its line {has:g}: slim it, or raise the line to {line_g(i)} with the reason in the commit message"))
            elif g < has / BAND:
                stale_cost.append(f"   STALE-COST: {n} ({stage}; {g:.4g} G instructions, under its line {has:g} / {BAND}: lower it to {line_g(i)})")
        ran = {n.split("/")[0] for n in counts}
        stale_cost += [f"   STALE-COST: {n} (its crate ran, it did not: drop the line)" for n in sorted(lines) if n not in counts and n.split("/")[0] in ran]
        print(f"== test cost: {len(counts)} binaries, {sum(i for i, _ in counts.values()) / 1e9:.0f} G instructions ({COST})")
    failed = sum(1 for r in results if r[1] != "0")
    print(f"== test stages: {len(results)} run of {max(sum(expected.values()), len(results))}, {failed} failed")
    for kind, stage, text in rows:
        print(f"   {kind} {stage}  {text}" if kind else f"         {text}")
    if stale_cost:
        print(f"== STALE-COST ({len(stale_cost)}): test-cost lines past their binaries' counts. tools/merge-branch land updates each in {COST}")
        print("\n".join(stale_cost))
    tail = f"; {len(stale_cost)} STALE-COST to lower" if stale_cost else ""
    n = sum(1 for k, _, _ in rows if k)
    if n:
        print(f"== gate FAILED: {n} failures{tail}")
        return 1
    if failed:
        print(f"== gate FAILED: {failed} stages failed, the summary found no failure in them: read their output")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
