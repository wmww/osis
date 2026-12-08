#!/usr/bin/env python3
"""The gate's failure summary (notes/gate.md, The summary): every failure of its test
stages, each marked KNOWN (listed in tools/known_failures.txt, with its issue) or NEW.

  tools/gate_failures.py --marks LOG [ROOT]   each failing test of one `cargo test` log, KNOWN (its
      issue) or NEW as the gate would mark it, one per line (tools/logrun prints them)
  tools/gate_failures.py SEL RESULTS [ROOT]   SEL: the gate's selection file (`run LIMIT CMD` and
      `expect LIMIT` lines: the stages expected); RESULTS: `LIMIT EXIT LOG` per stage run; ROOT:
      where the known list and issues/ are (default: this checkout; tools/gate_failures_test.py
      passes a fabricated one)
Exit 0 when every stage passed, 3 when only KNOWN failures failed, 1 on any NEW one (NEW-TEXT
included).

tools/known_failures.txt: one failure on main per line, `NAME REPRO ISSUE PATTERN`: NAME a test's
crate and libtest path (`osis-engine/order::held_set_decides_plain`; failures match by the path
alone, tools/policy.py checks the crate holds the test) or `sim-sweep:SCENARIO`; REPRO the setting that
shows it failing on main, prefixed `rate:` when the failure needs some seeds the gate's random
offsets seldom draw (its issue says so); ISSUE its issues/ file; PATTERN (the rest of the line) a Python regex
searched in each failing unit of NAME's text: each `seed N ... (replay: ...)` line of its panic
(of each failing sim seed, its lines), or its whole panic when it names no seed. A failure is
KNOWN when every unit matches a pattern listed for its NAME (the gate's seeds are random: its
failing seed is never REPRO's); a listed NAME failing with a unit no pattern matches is NEW-TEXT (a
second failure behind the known one). A line may carry a baseline before PATTERN, `counts:CHECK=N,...`
(REPRO then the setting tools/prop_run.py runs that test at: `-` or `VAR=VAL,...`): the failure's
counts (`"CHECK": N` pairs from PATTERN's match to the next `}`, a space in CHECK as `_`) equal to it
are KNOWN (`same failing counts`), else NEW-COUNTS, counted NEW. A target tools/test_watch.py stopped as hung fails each test it
names, its unit `hung: no test finished for N s`. Anything the parser cannot account for is NEW: a
stage that did not run, a target that ended before its summary (a crash, a signal, a hung-seed
exit, a hang naming no test) or exited non-zero after it, an `error` cargo printed outside a target, a failed-target count that does not
add up, a sim sweep without its closing tally. tools/policy.py checks the list (`known`).

Each test binary the default-test stages ran (tools/test_count.sh: `gate: binary CRATE/NAME`, then
tools/icount's `INSTR <n>`; doctests aside) is held to its line in tools/test_cost.txt, `CRATE/NAME
G` (G its budget in 10^9 user-space instructions, as many threads as it ran): over G, or with no
line, it is NEW-COST, counted NEW, with the line to write (ROOM times its count); under G / BAND
its line is stale (STALE-COST: tools/merge-branch land lowers it), as is a line naming a binary its crate's
run lacked. A binary that reached its summary without a count is NEW: the runner did not apply,
or perf counters are off (`INSTR unavailable`).

A `rate:` line's replay (REPLAY_STAGE, tools/test_select.py: its log's first line `gate: replay NAME
REPRO`) that passes makes the line STALE-RATE (tools/merge-branch land removes it); one failing with
units its NAME's patterns match prints `replayed:` and is no failure; any other failure is NEW. A
replay of a line the list no longer has (a reread against a later main's list) is ignored. A
`rate:` REPRO must be replayable: `rate:VAR=VAL,...` (a test) or `rate:SEED` (a sim scenario).

A NEW unit naming its seed (a property's `seed N ... (replay: ...)` line, a sim seed) is replayed on
the merge base's binary (tools/gate_base.py: BASE_STAGE, its log's first lines `gate: base NAME SHA`
and `gate: unit REPLAY`). A failing test whose every NEW unit failed there too is ON-BASE: a failure
on main, listed for a known line, counted with the KNOWN ones (exit 3 when nothing is NEW); one with
some is NEW, its seeds failing on the base marked so. When the base is older than main's own part
of HEAD (a `--base` gate of a change already on main), one such seed per NEW test is searched for
the commit where it first fails (FIRST_STAGE, its log's line `gate: first NAME GOOD BAD N WHY SUBJECT`),
which the summary names.

A listed NAME that ran and passed in every stage that ran it (a `test NAME ... ok` line, a sim
tally of 0 failed) and failed in none is listed under `KNOWN-BUT-PASSED`: its line is stale
(tools/merge-branch land removes it) unless it fails at a rate; when every line of NAME is a `rate:` one, it says
passing is expected instead. It changes no exit code: the exit-3 line counts them, and
tools/gate.sh's pass line does from this output.

First it lists the property and sim stages' runs by CPU-seconds, costliest first: each test's own
process (tools/prop_run.py's `gate: cost NAME: W s, C CPU-s`), or in a log without those each summary
line ending `..., W s, C CPU-s` (osis_base::testenv::run_jobs, sim-sweep, the order harness's
`NAME (SIZE): ...` line, which names test NAME_SIZE), then each test the stage ran with neither.
"""
import collections, math, os, re, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
KNOWN = "tools/known_failures.txt"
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


Known = collections.namedtuple("Known", "issue pattern rate counts env repro")
# a `rate:` line's REPRO, replayed at the gate (`replays`): a test's settings, or a sim scenario's seed
RATE_TEST = re.compile(r"^rate:\w+=[^\s,]*(,\w+=[^\s,]*)*$")
RATE_SIM = re.compile(r"^rate:\d+$")
# the gate's replay of one `rate:` line (tools/test_select.py), its first log line naming it
REPLAY_STAGE = "gate.replay"
REPLAY = re.compile(r"^gate: replay (\S+) (\S+)$", re.M)
# tools/gate_base.py's replay of one NEW unit on the merge base
BASE_STAGE = "gate.base"
BASE = re.compile(r"^gate: base (\S+) (\S+)\ngate: unit (.+)$", re.M)
BASE_NONE = re.compile(r"^gate: base none: (.*)$", re.M)
# its search, under a --base gate, for the commit since the base where a NEW test's seed first fails
FIRST_STAGE = "gate.first"
FIRST = re.compile(r"^gate: first (\S+) (\S+) (\S+) (\d+) (\w+) ?(.*)$", re.M)
SIM_REPLAY = re.compile(r'osis_sim::replay\("\w+", \d+\)')
COUNTS = re.compile(r"^counts:((?:[^\s=,]+=\d+)(?:,[^\s=,]+=\d+)*)$")
SETTING = re.compile(r"^-$|^(\w+=[^\s,]*)(,\w+=[^\s,]*)*$")


def known(root=ROOT):
    """({NAME: [Known, ...]}, [error, ...]) from the known-failures list. `rate` when its REPRO is
    `rate:...` (fails on some seeds only); `counts` ({check: failing count}) when the line has a
    `counts:` baseline, then `env` its REPRO's settings, which the gate runs it at."""
    names, errs, seen = {}, [], {}
    path = os.path.join(root, KNOWN)
    if not os.path.exists(path):
        return names, [f"{KNOWN}: missing"]
    for n, line in enumerate(open(path), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        if line in seen:
            errs.append(f"{KNOWN}:{n}: duplicate of line {seen[line]} (drop one)")
            continue
        seen[line] = n
        f = line.split(None, 3)
        counts, env = None, {}
        if len(f) == 4 and f[3].startswith("counts:"):
            c, _, pat = f[3].partition(" ")
            m = COUNTS.match(c)
            if not m or not pat.strip():
                errs.append(f"{KNOWN}:{n}: want `NAME REPRO ISSUE counts:CHECK=N,... PATTERN` (a space in CHECK written `_`), got {line!r}")
                continue
            counts = {k: int(v) for k, v in (kv.split("=") for kv in m.group(1).split(","))}
            if not SETTING.match(f[1]):
                errs.append(f"{KNOWN}:{n}: a `counts:` line's REPRO is the setting the gate runs it at: `-` or `VAR=VAL,...`, got {f[1]!r}")
                continue
            env = dict(kv.split("=", 1) for kv in f[1].split(",")) if f[1] != "-" else {}
            f[3] = pat.strip()
        if len(f) != 4:
            errs.append(f"{KNOWN}:{n}: want `NAME REPRO ISSUE PATTERN`, got {line!r}")
            continue
        name, repro, issue, pat = f
        if repro.startswith("rate:") and not (RATE_SIM if name.startswith("sim-sweep:") else RATE_TEST).match(repro):
            errs.append(f"{KNOWN}:{n}: a `rate:` REPRO is replayed at the gate: `rate:VAR=VAL,...` for a test, `rate:SEED` for a sim scenario, got {repro!r}")
            continue
        if not (issue.startswith("issues/") and issue.endswith(".md") and os.path.isfile(os.path.join(root, issue))):
            errs.append(f"{KNOWN}:{n}: {issue}: no such issue file (fixed? drop the line)")
            continue
        # the gate draws random seeds: a pattern naming the REPRO's own seed marks none of them KNOWN
        seeds = [v for k, v in re.findall(r"(?:^|,)(\w*?)=?(\d+)(?=,|$)", repro[5:]) if not k or k.endswith(("_SEED", "_START"))] if repro.startswith("rate:") else []
        if any(re.search(rf"(?<!\d){v}(?!\d)", pat) for v in seeds):
            errs.append(f"{KNOWN}:{n}: its pattern names its REPRO's seed, which no gate draws: match the cause's words, or keep the seed in its issue alone")
            continue
        try:
            pat = re.compile(pat, re.M)
        except re.error as e:
            errs.append(f"{KNOWN}:{n}: bad pattern {pat!r}: {e}")
            continue
        names.setdefault(test_path(name), []).append(Known(issue, pat, repro.startswith("rate:"), counts, env, repro))
    for name, ks in names.items():
        if any(k.counts is not None for k in ks) and len(ks) > 1:
            errs.append(f"{KNOWN}: {name}: a test with a `counts:` line has no other line (its counts are the whole of its failure)")
    return names, errs


def replays(root=ROOT, lines=None):
    """[(NAME, REPRO)] of every well-formed `rate:` line (of the list at root, or of `lines`): what
    the gate replays."""
    if lines is None:
        path = os.path.join(root, KNOWN)
        lines = open(path).read().split("\n") if os.path.exists(path) else []
    out = []
    for line in lines:
        f = line.split(None, 3)
        if len(f) == 4 and not f[0].startswith("#") and (RATE_SIM if f[0].startswith("sim-sweep:") else RATE_TEST).match(f[1]):
            out.append((f[0], f[1]))
    return list(dict.fromkeys(out))


def counted_envs(root=ROOT):
    """{test path: its `counts:` line's settings}: what tools/prop_run.py runs each at."""
    return {name: k.env for name, ks in known(root)[0].items() for k in ks if k.counts is not None}


def failing_counts(unit, pattern):
    """{check: count} a failure states: the `"CHECK": N` pairs from the end of the pattern's match
    to the next `}` (a Debug map printed after the pattern), each CHECK's spaces as `_`."""
    m = pattern.search(unit)
    if not m:
        return None
    body = unit[m.end():].split("}", 1)[0]
    return {re.sub(r"\s", "_", k): int(v) for k, v in re.findall(r'"([^"\\]+)": (\d+)\b', body)}


def test_path(name):
    """NAME as a failure names it: a test's libtest path (its `CRATE/` dropped), or `sim-sweep:SCENARIO`."""
    return name if name.startswith("sim-sweep:") else name.rpartition("/")[2]


def cargo_failures(text):
    """[(name, units, shown)] of a `cargo test --no-fail-fast` log: each failing test with its
    units (`known`) and its seed lines to show; anything unaccounted for as (None, why, [])."""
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
                out.append((None, f"{where} hung ({hung[0]}), no test named (libtest names one after 60 s): read its output", []))
            for name in names:
                out.append((name, [f"hung: {hung[0]}"], []))
        elif s["result"] is None:
            out.append((None, f"{where} ended before its summary (a crash, a signal, a hung-seed exit): read its output", []))
        elif s["result"] == "ok" and s["hint"]:
            out.append((None, f"{where} passed its tests but exited non-zero (a crash after its summary): read its output", []))
        elif s["result"] == "FAILED":
            names = failing(s["lines"])
            if not names:
                out.append((None, f"{where} failed without naming a test: read its output", []))
            for name in names:
                out.append((name, *units(s["lines"], name, names)))
    for line in stray[:3]:
        out.append((None, f"cargo outside a test target: {line[:200]}", []))
    if declared is None and (hints or out):
        out.append((None, "cargo ended without its failed-targets count (killed? not --no-fail-fast?): read its output", []))
    elif declared is not None and declared != hints:
        out.append((None, f"cargo counted {declared} failed targets, the log shows {hints}: read its output", []))
    return out


def failing_targets(text):
    """{failing test: its target's cargo arguments (the `to rerun pass` hint, `-p CRATE --lib`)} of a
    `cargo test` log: where tools/gate_base.py finds the binary to replay a unit with."""
    out, names = {}, []
    for line in text.split("\n"):
        if SEGMENT.match(line):
            names = []
        elif m := HINT.match(line):
            for n in names:
                out.setdefault(n, m.group(1))
            names = []
        elif m := FAILED.match(line):
            names.append(m.group(1))
    return out


def new_units(name, us, names):
    """The units of failing NAME no known line accounts for: all when unlisted, else those matching
    none of its patterns; none of a `counts:` line's (its counts decide)."""
    listed = names.get(name, [])
    if listed and listed[0].counts is not None:
        return []
    return [u for u in us if not any(k.pattern.search(u) for k in listed)]


def unit_replay(u):
    """A unit's replay: a sim seed's `osis_sim::replay("SCENARIO", SEED)`, or the command of its
    `seed N ... (replay: CMD)` line; None when it names no seed."""
    m = SIM_REPLAY.search(u)
    if m:
        return m.group(0)
    m = SEED.search(u)
    return m.group(2).strip() if m else None


def on_base(results):
    """({(NAME, REPLAY): base sha} of each base replay that failed as on the branch, [why a base
    replay did not run]) from the BASE_STAGE results [(stage, exit, log)]."""
    out, why = {}, []
    for stage, rc, log in results:
        text = open(log, errors="replace").read() if os.path.exists(log) else ""
        if m := BASE_NONE.search(text):
            why.append(m.group(1))
            continue
        m = BASE.search(text)
        if not m:
            why.append(f"a base replay log without its header: {log}")
            continue
        name, sha, rep = m.groups()
        if replay_failed(name, rc, text):
            out[(name, rep)] = sha
    return out, why


def replay_failed(name, rc, text):
    """Whether one replay of NAME (exit RC, output TEXT) failed as NAME."""
    if name.startswith("sim-sweep:"):
        return rc != "0" and any(n == name for n, _, _ in sim_failures(text))
    return rc != "0" and re.search(rf"^test {re.escape(name)} \.\.\. FAILED$", text, re.M) is not None


def first_fails(results):
    """{NAME: what the FIRST_STAGE search found} from its results [(stage, exit, log)]: the commit
    since the base where NAME's seed first fails, or the commits it is narrowed to."""
    out = {}
    for _, _, log in results:
        m = FIRST.search(open(log, errors="replace").read()) if os.path.exists(log) else None
        if not m:
            continue
        name, good, bad, n, why, subject = m.groups()
        out[name] = {"found": f"first fails at {bad[:9]} ({subject})",
                     "unreproduced": "passes alone at every commit probed since the base, HEAD too: flaky, or failing only beside other seeds",
                     "build": f"first fails in {good[:9]}..{bad[:9]} ({n} commits; a build between failed)",
                     "cap": f"first fails in {good[:9]}..{bad[:9]} ({n} commits; the search's build cap reached)"}[why]
    return out


def failing(lines):
    """A target's failing tests: its `test X ... FAILED` lines and the list after its last `failures:`."""
    names = [FAILED.match(l).group(1) for l in lines if FAILED.match(l)]
    last = max((i for i, l in enumerate(lines) if l == "failures:"), default=None)
    if last is not None:
        names += [l[4:] for l in lines[last + 1:] if l.startswith("    ") and l[4:].strip()]
    return list(dict.fromkeys(names))


def units(lines, name, names):
    """(units, shown) of one failing test: its panic section's seed lines (or the whole section
    when it names none), and each seed's `seed N ... (replay: CMD)` to show."""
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
    seeded = list(dict.fromkeys(l for l in sec if SEED.search(l)))
    shown = list(dict.fromkeys(f"{a} (replay: {b})" for l in seeded for a, b in SEED.findall(l)))
    return (seeded or ["\n".join(sec)]), shown


def passed(text, sim):
    """The tests a stage log shows passing: its `test X ... ok` lines, or a sim sweep's
    scenarios tallied with no failing seed (`sim-sweep:SCENARIO`)."""
    lines = text.split("\n")
    if not sim:
        return {m.group(1) for l in lines if (m := PASSED.match(l))}
    if "scenario seeds failed" not in lines:
        return set()
    t = lines.index("scenario seeds failed")
    return {f"sim-sweep:{m.group(1)}" for l in lines[t + 1:] if (m := SIM_TALLY.match(l)) and m.group(3) == "0"}


def sim_failures(text):
    """Each failing scenario of a sim-sweep log with its seeds' lines as units, or (None, why, [])
    when the sweep did not end with its tally or the tally and the failing list disagree."""
    lines = text.split("\n")
    if "scenario seeds failed" not in lines or not any(l.startswith("elapsed ") for l in lines):
        return [(None, "sim-sweep ended without its tally (a build error, a crash, a hung-seed exit): read its output", [])]
    t = lines.index("scenario seeds failed")
    tally = sum(int(m.group(3)) for l in lines[t + 1:] if (m := SIM_TALLY.match(l)))
    seeds = sorted({(m.group(1), int(m.group(2))) for l in lines if (m := SIM_FAILING.match(l))})
    out = []
    if tally != len(seeds):
        out.append((None, f"sim-sweep's tally counts {tally} failing seeds, its failing list {len(seeds)}: read its output", []))
    by = collections.defaultdict(list)
    for n, s in seeds:
        mine = [l for l in lines if f'replay("{n}", {s})' in l or f"scenario `{n}`, seed {s}," in l]
        by[n].append(("\n".join(mine), f'seed {s} (replay: osis_sim::replay("{n}", {s}))'))
    for n, us in by.items():
        out.append((f"sim-sweep:{n}", [u for u, _ in us], [s for _, s in us]))
    return out


def fmt_counts(c):
    return ",".join(f"{k}={v}" for k, v in sorted(c.items())) or "none"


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


def replay(rc, text, names, rows, replayed, stale_rate):
    """One `rate:` line's replay (REPLAY_STAGE): passing, its line is stale (`STALE-RATE`); failing as
    its NAME's patterns say, as expected (`replayed:`, no failure counted); failing otherwise, NEW."""
    m = REPLAY.search(text)
    if not m:
        rows.append(("NEW", REPLAY_STAGE, f"a replay log without its `gate: replay NAME REPRO` line (exit {rc or '?'}): read its output"))
        return
    name, repro = m.groups()
    path, sim = test_path(name), name.startswith("sim-sweep:")
    listed = names.get(path, [])
    if not any(k.repro == repro for k in listed):
        # a line the list no longer has (a reread against a later main's): its replay tells nothing
        replayed.append(f"   replay ignored: {name} at {repro}: no such line in the list now")
        return
    issues = ", ".join(dict.fromkeys(k.issue for k in listed if k.rate)) or "no `rate:` line now"
    if rc == "0":
        if path in passed(text, sim):
            stale_rate.append(f"   STALE-RATE: {name} {repro} (its REPRO passed; {issues})")
        else:
            rows.append(("NEW", REPLAY_STAGE, f"{name} at {repro}: exited 0 without running it: read its output"))
        return
    fails = (sim_failures(text) if sim else cargo_failures(text)) or [(None, f"exited {rc or '?'} without naming a failing test: read its output", [])]
    bad = False
    for n, us, _ in fails:
        if n is None:
            rows.append(("NEW", REPLAY_STAGE, f"{name} at {repro}: {us}"))
        elif n != path:
            rows.append(("NEW", REPLAY_STAGE, f"{name} at {repro}: another test failed: {n}"))
        elif miss := next((u for u in us if not any(k.pattern.search(u) for k in listed)), None):
            rows.append(("NEW-TEXT", REPLAY_STAGE, f"{name} at {repro}: fails, but matching none of its patterns: {miss.strip().split(chr(10))[0][:200]}"))
        else:
            continue
        bad = True
    if not bad:
        replayed.append(f"   replayed: {name} at {repro} fails as listed ({issues})")


def marked(log, root=ROOT):
    """The lines `--marks` prints for a `cargo test` log: `KNOWN NAME (ISSUE)`, or `NEW NAME` when
    unlisted or failing with a unit no pattern of its NAME matches; anything the parser cannot
    account for as `NEW: why`."""
    names, _ = known(root)
    out = []
    for name, us, _ in cargo_failures(open(log, errors="replace").read()):
        if name is None:
            out.append(f"NEW: {us}")
        elif new_units(name, us, names):
            out.append(f"NEW {name}")
        else:
            out.append(f"KNOWN {name} ({', '.join(dict.fromkeys(k.issue for k in names[name]))})")
    return out


def main():
    if len(sys.argv) in (3, 4) and sys.argv[1] == "--marks":
        for line in marked(*sys.argv[2:]):
            print(line)
        return 0
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    sel, res = sys.argv[1:3]
    root = sys.argv[3] if len(sys.argv) == 4 else ROOT
    expected = collections.Counter()
    if os.path.exists(sel):
        expected.update(l.split()[1] for l in open(sel).read().split("\n") if l.startswith(("run ", "expect ")))
    results = [l.split(" ", 2) for l in open(res).read().split("\n") if l] if os.path.exists(res) else []
    based, base_why = on_base([(r + ["", ""])[:3] for r in results if r[0] == BASE_STAGE])
    first = first_fails([(r + ["", ""])[:3] for r in results if r[0] == FIRST_STAGE])
    results = [r for r in results if r[0] not in (BASE_STAGE, FIRST_STAGE)]
    ran = collections.Counter(r[0] for r in results)
    names, errs = known(root)
    rows = []  # (kind, stage, text)
    ok, bad = collections.defaultdict(set), set()  # passing name -> stages; names failing anywhere
    for e in errs:
        rows.append(("NEW", "known list", e))
    for stage, n in (expected - ran).items():
        rows.append(("NEW", stage, f"did not run{f' ({n} of its runs)' if n > 1 else ''} (the heavy-lock hold ended early: read its output)"))
    replayed, stale_rate = [], []
    for r in results:
        stage, rc, log = (r + ["", ""])[:3]
        text = open(log, errors="replace").read() if os.path.exists(log) else ""
        if stage == REPLAY_STAGE:
            replay(rc, text, names, rows, replayed, stale_rate)
            continue
        for n in passed(text, stage == "gate.sim"):
            ok[n].add(stage)
        if rc == "0":
            continue
        fails = sim_failures(text) if stage == "gate.sim" else cargo_failures(text)
        if not fails:
            fails = [(None, f"exited {rc or '?'} without naming a failing test (a build error, a crash): read its output", [])]
        for name, us, shown in fails:
            bad.add(name)
            if name is None:
                rows.append(("NEW", stage, us))
                continue
            listed = names.get(name, [])
            hit = [next((k.issue for k in listed if k.pattern.search(u)), None) for u in us]
            # the NEW units failing on the merge base too, by their replay
            new = new_units(name, us, names)
            there = [u for u in new if (name, unit_replay(u)) in based]
            sha = based[(name, unit_replay(there[0]))][:9] if there else None
            base = listed[0].counts if listed else None
            now = None
            if base is not None and all(hit):
                now = collections.Counter()
                for u in us:
                    now.update(failing_counts(u, listed[0].pattern))
            if now is not None and dict(now) != base:
                rows.append(("NEW-COUNTS", stage, f"{name}: listed ({listed[0].issue}) with failing counts {fmt_counts(base)}, this run {fmt_counts(now)}: "
                             "the branch changed what fails: read it; a landing that explains it refreshes the `counts:` (notes/gate.md, Known failures)"))
            elif listed and all(hit):
                rows.append(("KNOWN", stage, f"{name}: {', '.join(dict.fromkeys(hit))}{', same failing counts' if now is not None else ''}"))
            elif new and len(there) == len(new):
                rows.append(("ON-BASE", stage, f"{name}: {'its seeds no pattern matches' if listed else 'its failing seeds'} fail on the base {sha} too: "
                             f"failing on main, so add its known line ({KNOWN}; notes/gate.md, Known failures)"))
            elif there:
                rows.append(("NEW-TEXT" if listed else "NEW", stage, f"{name}: {len(new) - len(there)} of {len(new)} new failing seeds pass on the base {sha} (each failing there too marked)"))
            elif listed:
                miss = next(u for u, h in zip(us, hit) if h is None).strip().split("\n")[0][:200]
                rows.append(("NEW-TEXT", stage, f"{name}: listed ({', '.join(dict.fromkeys(k.issue for k in listed))}), but this failure matches none of its patterns: {miss}"))
            else:
                rows.append(("NEW", stage, name))
            if name in first and rows[-1][0].startswith("NEW"):
                k, st, t = rows[-1]
                rows[-1] = (k, st, f"{t}; {first[name]}")
            marks = {unit_replay(u) for u in there}
            shown = [s + (" (fails on the base too)" if unit_replay(s) in marks else "") for s in shown]
            rows += [("", "", s) for s in shown[:3]] + ([("", "", f"... {len(shown) - 3} more seeds")] if len(shown) > 3 else [])
    cost, bare = [], []
    for stage, _, log in ((r + ["", ""])[:3] for r in results):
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
    for stage, _, log in ((r + ["", ""])[:3] for r in results):
        if stage in COUNTED_STAGES and os.path.exists(log):
            c, b = instructions(open(log, errors="replace").read())
            bare += [(stage, h) for h in b]
            for n, i in c.items():
                if i >= counts.get(n, (-1, ""))[0]:
                    counts[n] = (i, stage)
    stale_cost = []
    for stage, h in bare:
        rows.append(("NEW", stage, f"{h} ran without an instruction count (tools/test_watch.py runs it under tools/test_count.sh; `INSTR unavailable`: perf counters off): read its output"))
    if counts:
        lines, cerrs = budgets(root)
        rows += [("NEW", "test-cost list", e) for e in cerrs]
        for n, (i, stage) in sorted(counts.items(), key=lambda x: -x[1][0]):
            g, has = i / 1e9, lines.get(n)
            if has is None:
                rows.append(("NEW-COST", stage, f"{n}: {g:.4g} G instructions, no line: add `{n} {line_g(i)}` to {COST}"))
            elif g > has:
                rows.append(("NEW-COST", stage, f"{n}: {g:.4g} G instructions, {g / has:.2f}x its line {has:g}: slim it, or raise the line to {line_g(i)} with the reason in the commit message"))
            elif g < has / BAND:
                stale_cost.append(f"   STALE-COST: {n} ({stage}; {g:.4g} G instructions, under its line {has:g} / {BAND}: lower it to {line_g(i)})")
        ran = {n.split("/")[0] for n in counts}
        stale_cost += [f"   STALE-COST: {n} (its crate ran, it did not: drop the line)" for n in sorted(lines) if n not in counts and n.split("/")[0] in ran]
        print(f"== test cost: {len(counts)} binaries, {sum(i for i, _ in counts.values()) / 1e9:.0f} G instructions ({COST})")
    failed = sum(1 for r in results if r[1:2] != ["0"] and r[0] != REPLAY_STAGE)
    print(f"== test stages: {len(results)} run of {max(sum(expected.values()), len(results))}, {failed} failed")
    for kind, stage, text in rows:
        print(f"   {kind:5} {stage}  {text}" if kind else f"         {text}")
    for why in base_why:
        print(f"   base replay: {why}")
    stale = []
    for name in sorted(n for n in names if n in ok and n not in bad):
        stages = ', '.join(sorted(ok[name]))
        if all(k.rate for k in names[name]):
            issues = ', '.join(dict.fromkeys(k.issue for k in names[name]))
            print(f"   KNOWN, passed: {name} ({stages}): fails at a rate ({issues}): passing this run is expected")
        else:
            stale.append(f"   KNOWN-BUT-PASSED: {name} ({stages}; {', '.join(dict.fromkeys(k.issue for k in names[name] if not k.rate))})")
    if stale:
        print(f"== KNOWN-BUT-PASSED ({len(stale)}): listed, not `rate:`, passing in this run. tools/merge-branch land removes "
              "each but `rate:` lines from {KNOWN} (delete its issue if fixed; a test failing on some seeds only gets a `rate:` line first)")
        print("\n".join(stale))
    if replayed:
        print("\n".join(replayed))
    if stale_rate:
        print(f"== STALE-RATE ({len(stale_rate)}): `rate:` lines whose REPRO passed when replayed. tools/merge-branch land removes "
              f"each from {KNOWN} (delete its issue if fixed; a failure still seen at other seeds gets a failing REPRO)")
        print("\n".join(stale_rate))
    if stale_cost:
        print(f"== STALE-COST ({len(stale_cost)}): test-cost lines past their binaries' counts. tools/merge-branch land updates each in {COST}")
        print("\n".join(stale_cost))
    tail = (f"; {len(stale)} KNOWN-BUT-PASSED to remove" if stale else "") + (f"; {len(stale_rate)} STALE-RATE to remove" if stale_rate else "") + (f"; {len(stale_cost)} STALE-COST to lower" if stale_cost else "")
    new = sum(1 for k, _, _ in rows if k in ("NEW", "NEW-TEXT", "NEW-COUNTS", "NEW-COST"))
    old = sum(1 for k, _, _ in rows if k == "KNOWN")
    on_main = sum(1 for k, _, _ in rows if k == "ON-BASE")
    also = f", {on_main} ON-BASE" if on_main else ""
    if new:
        print(f"== gate FAILED: {new} NEW, {old} KNOWN{also}{tail}")
        return 1
    if old or on_main:
        print(f"== gate FAILED, KNOWN failures only ({old}{also}, {KNOWN}): mergeable{'; each ON-BASE gets its known line' if on_main else ''} (notes/gate.md, Known failures){tail}")
        return 3
    if failed:
        print(f"== gate FAILED: {failed} stages failed, the summary found no failure in them: read their output")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
