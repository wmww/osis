#!/usr/bin/env python3
"""Mutation probes (rows of a module's mutation table): breaks a rule in code, builds the tests
with it, puts the file back, then runs the built tests and prints one Markdown table row per
mutation, in the order given: its sites (FILE:N OLD NEW, N the line OLD starts on) and the tests that failed ("none": no test catches it; "no test ran": the
filter matched none).

Usage: python3 tools/mutate.py FILE OLD NEW [+ FILE OLD NEW]... [FILE OLD NEW ...]... -- <cargo test args> [-- <test binary args>]
       python3 tools/mutate.py --sites SITES.json -- ...   (the sites tools/plant_sites.py prints, one mutation each)
  e.g. python3 tools/mutate.py core/sync/src/read/judge.rs 'a >= b' 'a > b' -- -p osis-sync --test it -- read::

A `+` between two FILE OLD NEW sites makes them one mutation (a control spanning two sites:
both planted together, one row).

OLD must occur exactly once in FILE, or once starting on line N with FILE:N (two identical call
sites); NEW must be non-empty and differ from OLD. One mutation is a
plain edit. Several are built once: each OLD, an expression, becomes
`(if <OSIS_MUTANT is i> { NEW } else { OLD })` (an OLD inside another's is planted inside that
one's OLD branch; two crossing without one inside the other are refused, as are two sites of one
`+` mutation that overlap), and the built binaries run once per mutation
with OSIS_MUTANT=i (a build per mutation of a crate low in the tree costs minutes). An OLD or NEW
that starts with `.` (a method-call suffix) or ends with `;` (a statement) is refused before
building: include the receiver, drop the `;`, or give it alone. A mutation whose build fails in a
batch (a pattern, or a value the `if` cannot hold both ways: a closure is its own type, a `const`
takes no `if`) is built alone after the others are built again without it (each site as given, FILE:N
kept); one that fails alone
prints its compiler errors and its row says "does not build". A FILE with uncommitted changes is
refused before anything is planted (a plant must never mix with work in progress). Files are put
back as soon as the build ends, before any test runs, and on any exit before that (an error,
SIGINT, SIGTERM, SIGHUP, SIGQUIT: the build's processes are stopped too); a file changed during the
build (someone else edited it) has its plants taken out and the edits kept, or, where a plant was
edited, is put back as read and the edited text is saved outside the tree, its path printed. A
copy of each original sits beside it while planted (a `.orig` left behind means the run was
killed outright). The build is a `cargo test`
with tools/heavy's recording runner (`tools/heavy`, module doc): each test binary is copied as built,
with cargo's args, cwd and env (`.cargo/config.toml`'s `[env]` included), and the tests run from the
copies: neither the mutated tree nor a later rebuild in this worktree reaches them. Without a target
selection the build adds `--tests` (doctests would run while building, not from copies). A batch
first runs its binaries unmutated (a failure there is printed: rows may then not be the plants'),
and a binary running past a cap derived from that run (TIMEOUT_FACTOR, MUTATE_TIMEOUT) is killed:
its row names it as timed out, a catch. A mutation that storms runs each seed to its timeout: set
OSIS_SEED_TIMEOUT_SECS to a few times a seed's normal CPU-s for seeded tests.

Each mutation's test output goes whole to a file (MUTATE_OUT, a directory, or a fresh one under
TMPDIR), its path printed on stderr for every row (with each failing test's panic message), so a
failure under a plant is read without rebuilding it (`mutant-<k>.log`, k the mutation's place in
the order given). MUTATE_HEAVY=1 runs the tests in holds of tools/heavy,
MUTATE_PER_HOLD mutations per hold, a hold ending early between mutations when a gate waits for
the lock (never run mutate.py itself under it: a batch would hold the lock for its whole length). A second run in one worktree while one runs is refused.

Each mutation runs only the tests that reach its sites: a batch's unmutated run (a hold of its own)
records, per test, every site its threads reach (a planted site prints a marker once per thread,
captured as the test's stdout, `--show-output`); a mutation then runs each binary with `--exact` and
the tests that reached it, or not at all ("reached by no test"). A binary failing unmutated, or not
printing libtest's `successes:`/`failures:` sections, runs whole. A site reached only from a thread
outliving its test (a runtime shared across tests) is credited to the test that spawned the thread.
The variable is read once per site, so a plant in a hot path costs nothing per call."""
import difflib, fcntl, importlib.machinery, importlib.util, json, os, re, shutil, signal, subprocess, sys, tempfile, time

VAR = "OSIS_MUTANT"
REACH, MARK = "OSIS_MUTANT_REACH", "MUTATE_REACHED"
TOOLS = os.path.dirname(os.path.abspath(__file__))
_l = importlib.machinery.SourceFileLoader("heavy", os.path.join(TOOLS, "heavy"))
heavy = importlib.util.module_from_spec(importlib.util.spec_from_loader("heavy", _l))
_l.exec_module(heavy)
# cargo's target selection flags: without one, `cargo test` also runs doctests while it builds
SELECT = ("--lib", "--bin", "--bins", "--test", "--tests", "--example", "--examples", "--bench", "--benches", "--all-targets", "--doc")


def panics(text):
    """Each failing test's name and the message line after its panic, as libtest prints them."""
    name, lines = None, text.splitlines()
    for k, l in enumerate(lines):
        if l.startswith("---- ") and l.endswith(" stdout ----"):
            name = l[5:-12]
        elif " panicked at " in l and name:
            msg = lines[k + 1] if k + 1 < len(lines) else ""
            yield f"{name}: {msg} (at {l.split(' panicked at ')[1].rstrip(':')})"
            name = None


# A binary is killed past TIMEOUT_FACTOR times its wall in the batch's unmutated run, at least
# TIMEOUT_FLOOR s (a hung test stalls a batch; ulimit -t misses one waiting without CPU). Minor
# consequence: 0 kills every run, infinity lets a hang stall the batch (notes/arbitrary-values-table.md).
TIMEOUT_FACTOR = 5
TIMEOUT_FLOOR = 60


def caps(bins, base):
    """Each binary's wall cap in seconds: from its unmutated run's wall (`base`: run_bins's
    results for it, or None), MUTATE_TIMEOUT, or the `heavy` wall limit."""
    if os.environ.get("MUTATE_TIMEOUT"):
        return [float(os.environ["MUTATE_TIMEOUT"])] * len(bins)
    if base:
        return [max(TIMEOUT_FLOOR, TIMEOUT_FACTOR * r[3]) for r in base]
    lim, _ = heavy.limits.limit("heavy")
    return [lim[1] if lim else 3600.0] * len(bins)


def run_bins(bins, mutants, timeouts):
    """Per mutation (`mutants`: each its OSIS_MUTANT value, None for none set, and per binary the
    argv it runs, None to skip it: `scoped`), each binary's (built path, exit code, output, wall s,
    timed out). `bins` are tools/heavy's recorded runs (a
    copy's argv, cwd, cargo's env, the built path), run side by side (a binary's slow tail leaves
    cores to the others), each killed (its process tree) past its cap in `timeouts`; None: the
    unmutated run first, its result first, the caps from it (`caps`). MUTATE_HEAVY: MUTATE_PER_HOLD
    mutations (default 1) in each hold of the heavy lock, the build unlocked, run by this script
    again; a hold ends early, after any mutation, when a gate waits for the lock (fewer results:
    `main` queues the rest)."""
    if os.environ.get("MUTATE_HEAVY") and not os.environ.get("HEAVY_HELD"):
        with tempfile.TemporaryDirectory(prefix="mutate-run-") as d:
            with open(os.path.join(d, "in.json"), "w") as f:
                json.dump([bins, mutants, timeouts], f)
            subprocess.run([os.path.join(TOOLS, "heavy"), sys.executable, os.path.abspath(__file__), "--run-bins", d], check=True)
            with open(os.path.join(d, "out.json")) as f:
                return json.load(f)
    out = []
    if timeouts is None:
        out.append(run_one(bins, None, caps(bins, None)))
        timeouts = caps(bins, out[0])
    for k, i in enumerate(mutants):
        # a gate waiting for this hold goes first: the rest run in a later hold (`main`)
        if k and os.environ.get("HEAVY_HELD") and heavy.gate_waits():
            break
        out.append(run_one(bins, i, timeouts))
    return out


def scoped(b, tests):
    """Binary run `b`'s argv narrowed to `tests` (`reached`): the unmutated run's own selection, so
    its ignored-test flags stay; None: no test of it reaches the plant."""
    if tests is None:
        return b["argv"]
    if not tests:
        return None
    a = b["argv"][1:]
    keep = (["--include-ignored"] if {"--ignored", "--include-ignored"} & set(a) else []) + [x for x in a if x.startswith("--test-threads")]
    return [b["argv"][0], *keep, "--exact", *sorted(tests)]


def run_one(bins, i, timeouts):
    """`i`: (OSIS_MUTANT value, per binary its argv or None to skip it) or None for the unmutated
    run, which records what each test reaches (REACH, `--show-output`)."""
    with tempfile.TemporaryDirectory(prefix="mutate-out-") as d:
        runs, t0 = [], time.time()
        for k, b in enumerate(bins):
            f = open(os.path.join(d, str(k)), "w+")
            argv = b["argv"] + ["--show-output"] if i is None else i[1][k]
            if argv is None:
                runs.append([b["bin"], f, None, 0.0, False])
                continue
            e = dict(b["env"], **({REACH: "1"} if i is None else {VAR: i[0]} if i[0] is not None else {}))
            runs.append([b["bin"], f, subprocess.Popen(argv, cwd=b["cwd"], env=e, stdout=f, stderr=subprocess.STDOUT), None, False])
        while True:
            for r, cap in zip(runs, timeouts):
                if r[3] is None and r[2].poll() is not None:
                    r[3] = time.time() - t0
                elif r[3] is None and time.time() - t0 > cap:
                    heavy.kill_tree(r[2].pid)
                    r[2].wait()
                    r[3], r[4] = time.time() - t0, True
            if all(r[3] is not None for r in runs):
                break
            time.sleep(0.1)
        res = []
        for (exe, f, p, wall, killed), cap in zip(runs, timeouts):
            f.seek(0)
            if p is None:
                res.append((exe, 0, "mutate: no test here reaches the plant\n", 0.0, False))
            else:
                res.append((exe, p.returncode, f.read() + (f"\nmutate: killed after {wall:.0f} s (cap {cap:.0f} s)\n" if killed else ""), wall, killed))
            f.close()
    return res


def reached(text):
    """Per mutation, the tests whose captured stdout (`--show-output`) says they reached it; None
    where the output is no libtest's under `--show-output` (no `successes:` or `failures:`): its
    mutations run unscoped."""
    if not re.search(r"^(successes|failures):$", text, re.M):
        return None
    out, name = {}, None
    for l in text.splitlines():
        m = re.fullmatch(r"---- (\S+) stdout ----", l)
        if m:
            name = m.group(1)
        elif l.startswith(MARK + " ") and name:
            out.setdefault(l.split()[1], set()).add(name)
    return out


class Rows:
    """Prints each mutation's row in the order the mutations were given, each as soon as every
    earlier one is printed (a batch's broken mutations, built after the rest, would come last)."""

    def __init__(self):
        self.next, self.held = 0, {}

    def add(self, k, row):
        self.held[k] = row
        while self.next in self.held:
            print(self.held.pop(self.next), flush=True)
            self.next += 1

    def flush(self):
        """Rows held behind one never added (the run ended early), in order."""
        for k in sorted(self.held):
            print(self.held.pop(k), flush=True)


_LOCK = []


def worktree_lock():
    """One run per worktree: a second one's plants land in the first's tree mid-build (each run
    then tests the other's plants), so it is refused. The lock is in the worktree's own git dir;
    a rebuild's own `main` (the batch's broken mutations, each alone) keeps the one it holds."""
    if _LOCK:
        return
    r = subprocess.run(["git", "rev-parse", "--absolute-git-dir"], capture_output=True, text=True)
    if r.returncode:
        return
    f = open(os.path.join(r.stdout.strip(), "mutate.lock"), "w")
    try:
        fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        sys.exit("mutate: another tools/mutate.py runs in this worktree (two would test each other's plants): wait for it to end")
    _LOCK.append(f)


def dirty(paths):
    """The paths among `paths` with uncommitted changes (or untracked); none outside a git work tree."""
    out = []
    for path in paths:
        r = subprocess.run(["git", "status", "--porcelain", "--", os.path.basename(path)], cwd=os.path.dirname(os.path.abspath(path)), capture_output=True, text=True)
        if r.returncode == 0 and r.stdout.strip():
            out.append(path)
    return out


def stop_on_signals():
    """SIGTERM, SIGHUP and SIGQUIT end the run as SIGINT does (an exception: planted files are put
    back by `finally`), stopping this process's children (the build) first."""
    def stop(sig, _f):
        for pid in heavy.tree(os.getpid())[0]:
            if pid != os.getpid():
                try:
                    os.kill(pid, signal.SIGTERM)
                except OSError:
                    pass
        raise SystemExit(128 + sig)
    for s in (signal.SIGTERM, signal.SIGHUP, signal.SIGQUIT):
        signal.signal(s, stop)


class Planted:
    """The files planted, put back once (`put_back`) whatever ends the run."""

    def __init__(self, texts, mutated, chunks):
        self.texts, self.mutated, self.chunks, self.saved = texts, mutated, chunks, {}

    def plant(self):
        for path in self.texts:
            # beside the file, so one left behind (the run killed outright) is seen
            fd, self.saved[path] = tempfile.mkstemp(prefix=f".{os.path.basename(path)}.", suffix=".orig", dir=os.path.dirname(path) or ".")
            os.close(fd)
            shutil.copy2(path, self.saved[path])
            with open(path, "w") as f:
                f.write(self.mutated[path])

    def unplant(self, path, now):
        """`now`, an edit of the planted text of `path`, with its plants taken out: the lines each
        plant is on must be untouched by the edit (else None), and go back as read."""
        text, mut = self.texts[path], self.mutated[path]
        # (planted lines, their lines as read), merged where plants share a line
        ranges = []
        for ms, me, os_, oe in sorted(self.chunks[path]):
            r = [mut.count("\n", 0, ms), mut.count("\n", 0, me) + 1, text.count("\n", 0, os_), text.count("\n", 0, oe) + 1]
            if ranges and r[0] < ranges[-1][1]:
                ranges[-1][1], ranges[-1][3] = max(ranges[-1][1], r[1]), max(ranges[-1][3], r[3])
            else:
                ranges.append(r)
        ml, nl, ol = mut.splitlines(True), now.splitlines(True), text.splitlines(True)
        same = [b for b in difflib.SequenceMatcher(None, ml, nl, autojunk=False).get_opcodes() if b[0] == "equal"]
        out, at = [], 0
        for m0, m1, o0, o1 in ranges:
            b = next((b for b in same if b[1] <= m0 and m1 <= b[2]), None)
            if b is None:
                return None
            j = b[3] + m0 - b[1]
            out += nl[at:j] + ol[o0:o1]
            at = j + m1 - m0
        return "".join(out + nl[at:])

    def put_back(self):
        """Each planted file as read; one edited meanwhile keeps its edits with the plants taken
        out (`unplant`), else goes back as read, the edited text saved apart."""
        for path, orig in list(self.saved.items()):
            now = open(path).read()
            back = self.texts[path]
            if now != self.mutated[path]:
                back = self.unplant(path, now)
                if back is None:
                    fd, keep = tempfile.mkstemp(prefix=f"mutate-edited-{os.path.basename(path)}.")
                    with os.fdopen(fd, "w") as f:
                        f.write(now)
                    back = self.texts[path]
                    print(f"mutate: {path} changed during the build, a plant among the edits: put back as read; the edited text is at {keep}", file=sys.stderr)
                else:
                    print(f"mutate: {path} changed during the build: its plants taken out, the edits kept", file=sys.stderr)
            # written anew (a fresh mtime), so the next build rebuilds it
            with open(path, "w") as f:
                f.write(back)
            os.remove(orig)
            del self.saved[path]


def main(argv, ids=None, rows=None):
    """`ids`: each mutation's index among those first given (a rebuild's are a subset), its row's
    place in `rows`."""
    if argv[:1] == ["--run-bins"]:
        with open(os.path.join(argv[1], "in.json")) as f:
            bins, mutants, timeouts = json.load(f)
        with open(os.path.join(argv[1], "out.json"), "w") as f:
            json.dump(run_bins(bins, mutants, timeouts), f)
        return 0
    if argv[:1] == ["--sites"] and len(argv) > 2 and argv[2] == "--":
        with open(argv[1]) as f:
            argv = [x for site in json.load(f) for x in site[:3]] + argv[2:]
    if "--" not in argv or not argv.index("--"):
        sys.exit(__doc__)
    k = argv.index("--")
    worktree_lock()
    stop_on_signals()
    # sites (FILE, OLD, NEW), each with its mutation's index: a `+` joins a site to the one before
    muts, lines, group, given, i = [], [], [], [], 0
    while i < k:
        joined = argv[i] == "+" and bool(muts)
        i += joined
        if i + 3 > k or "+" in argv[i : i + 3]:
            sys.exit(__doc__)
        f, old, new = argv[i : i + 3]
        m = re.fullmatch(r"(.+):(\d+)", f)
        path, line = (m.group(1), int(m.group(2))) if m and not os.path.exists(f) else (f, None)
        muts.append((path, old, new))
        given.append((f, old, new))
        lines.append(line)
        group.append(group[-1] if joined else len(set(group)))
        i += 3
    n = len(set(group))
    ids = list(range(n)) if ids is None else ids
    rest = argv[k + 1 :]
    cargo_args, test_args = (rest[: rest.index("--")], rest[rest.index("--") + 1 :]) if "--" in rest else (rest, [])
    unclean = dirty(sorted({path for path, _, _ in muts}))
    if unclean:
        sys.exit(f"mutate: uncommitted changes in {', '.join(unclean)}: commit them first (a plant must not mix with work in progress)")
    texts = {}
    starts = []
    for (path, old, new), line in zip(muts, lines):
        t = texts.setdefault(path, open(path).read())
        found = [a for a in range(len(t)) if t.startswith(old, a) and (line is None or t.count("\n", 0, a) + 1 == line)]
        if len(found) != 1:
            where = f"{path} line {line}" if line else path
            sys.exit(f"mutate: OLD occurs {len(found)} times in {where}; it must occur once (FILE:LINE names the line it starts on): {old!r}")
        starts.append(found[0])
        lines[len(starts) - 1] = t.count("\n", 0, found[0]) + 1
        if not new or new == old:
            sys.exit("mutate: NEW must be non-empty and differ from OLD")
        for x in (old, new) if n > 1 else ():
            if x.lstrip().startswith(".") or x.rstrip().endswith(";"):
                sys.exit(f"mutate: {x!r} is not an expression ({'a method-call suffix' if x.lstrip().startswith('.') else 'a statement'}): "
                         "with several mutations each OLD and NEW is wrapped as one; include the receiver, drop the `;`, or give it alone")
    # each OLD's span in its file as read; one span inside another's (two mutations of one
    # expression) is planted in the outer's OLD branch; spans crossing are refused
    spans = {}
    for i, (path, old, new) in enumerate(muts):
        at = starts[i]
        spans.setdefault(path, []).append((at, at + len(old), i))
    mutated, sites = dict(texts), [None] * len(muts)

    def wrap(i):
        """The text before and after OLD planted in a batch: `(if <OSIS_MUTANT is i> { NEW } else { OLD })`."""
        # the variable read once per site: a read per call slows hot paths several-fold
        # under REACH (the unmutated run) each test thread reaching the site says so once, on its
        # captured stdout: `--show-output` prints it under the test's name (`reached`)
        reach = (f'static R: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); '
                 f'if *R.get_or_init(|| std::env::var_os("{REACH}").is_some()) {{ '
                 f'thread_local! {{ static HIT: std::cell::Cell<bool> = const {{ std::cell::Cell::new(false) }}; }} '
                 f'if !HIT.with(|h| h.replace(true)) {{ print!("\\n{MARK} {group[i]}\\n"); }} }} ')
        on = f'{{ {reach}static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *ON.get_or_init(|| std::env::var_os("{VAR}").is_some_and(|v| v == "{group[i]}")) }}'
        return f"(if {on} {{ {muts[i][2]} }} else {{ ", " })"

    def emit(path, text, lo, hi, ss, out, chunks=None):
        """text[lo:hi] with the spans ss (sorted, each inside it) planted, appended to out; each
        outermost plant's span in the planted text and its OLD's in `text` added to chunks."""
        prev, k = lo, 0
        while k < len(ss):
            a, k = ss[k], k + 1
            inner = []
            while k < len(ss) and ss[k][0] < a[1]:
                if ss[k][1] > a[1]:
                    sys.exit(f"mutate: two mutations of {path} overlap without one inside the other")
                if group[ss[k][2]] == group[a[2]]:
                    sys.exit(f"mutate: one mutation's sites in {path} overlap")
                inner.append(ss[k])
                k += 1
            out.append(text[prev : a[0]])
            at = len(out)
            # its lines in the mutated file, to name the mutation a build error points into
            first = "".join(out).count("\n") + 1
            if n == 1:  # a plain edit (a site inside it is its own group's: refused above)
                out.append(muts[a[2]][2])
            else:
                pre, post = wrap(a[2])
                out.append(pre)
                emit(path, text, a[0], a[1], inner, out)
                out.append(post)
            sites[a[2]] = (path, first, "".join(out).count("\n") + 1)
            if chunks is not None:
                start = len("".join(out[:at]))
                chunks.append((start, start + len("".join(out[at:])), a[0], a[1]))
            prev = a[1]
        out.append(text[prev:hi])

    chunks = {}
    for path, ss in spans.items():
        ss.sort(key=lambda x: (x[0], -x[1]))
        out = []
        emit(path, texts[path], 0, len(texts[path]), ss, out, chunks.setdefault(path, []))
        mutated[path] = "".join(out)
    rec = tempfile.mkdtemp(prefix="mutate-bins-")
    planted = Planted(texts, mutated, chunks)
    top = rows is None
    rows = Rows() if top else rows
    try:
        planted.plant()
        return built(muts, lines, group, given, ids, rows, rest, cargo_args, test_args, planted, sites, rec)
    finally:
        planted.put_back()
        shutil.rmtree(rec, ignore_errors=True)
        if top:
            rows.flush()


def built(muts, lines, group, given, ids, rows, rest, cargo_args, test_args, planted, sites, rec):
    """Build with the mutated texts in place (copies of the binaries into rec), put the files back,
    then run and report into `rows` (`ids`: `main`). `lines`: each site's line; `given`: each site's
    FILE OLD NEW as given (FILE:N kept for a rebuild)."""
    select = [] if any(a.split("=")[0] in SELECT for a in cargo_args) else ["--tests"]
    try:
        with tempfile.TemporaryFile("w+") as f:
            rc, bins = heavy.build(["cargo", "test", "--message-format=json", *select, *cargo_args, "--", *test_args], rec, f)
            f.seek(0)
            build_out = f.read()
    finally:
        planted.put_back()
    n = len(set(group))
    # each row names its sites (FILE:N), so none is read by its place
    names = [" + ".join(f"| `{path}:{line}`: `{old}` -> `{new}`"[2 * (k > 0):] for k, ((path, old, new), line) in enumerate((m, l) for m, l, g in zip(muts, lines, group) if g == j)) + " |"
             for j in range(n)]
    if rc != 0:
        errors, other = [], []
        for line in build_out.splitlines():
            try:
                m = json.loads(line)
            except ValueError:
                other.append(line)
                continue
            if m.get("reason") == "compiler-message" and m["message"].get("level") == "error":
                errors.append(m["message"])
                print(m["message"].get("rendered", ""), file=sys.stderr)
        if not errors:  # not a compile error (a bad cargo argument): cargo's own words
            print("\n".join(l for l in other if not l.lstrip().startswith(("Compiling", "Checking"))), file=sys.stderr)
        # the mutations whose substituted lines an error points into
        bad = {group[i] for e in errors for sp in e.get("spans", []) for i, (path, lo, hi) in enumerate(sites)
               if os.path.abspath(sp["file_name"]) == os.path.abspath(path) and sp["line_start"] <= hi and sp["line_end"] >= lo}
        if n == 1 or not bad:
            for j, name in enumerate(names):
                rows.add(ids[j], f"{name} does not build |")
            return 0

        def args(js):
            a = []
            for j in js:
                for k, m in enumerate(m for m, g in zip(given, group) if g == j):
                    a += (["+"] if k else []) + list(m)
            return a
        # the others built again without the broken ones (one more build, not a lost batch), then
        # each broken one alone: a plain edit, which builds where the batch's `if` could not
        kept = [j for j in range(n) if j not in bad]
        print(f"mutate: {len(bad)} mutation(s) do not build in the batch; building the other {len(kept)} again, then each alone", file=sys.stderr)
        for js in ([kept] if kept else []) + [[j] for j in sorted(bad)]:
            main(args(js) + ["--", *rest], [ids[j] for j in js], rows)
        return 0
    # one directory for every build of the run (a rebuild's `main` finds it set)
    out_dir = os.environ.setdefault("MUTATE_OUT", tempfile.mkdtemp(prefix="mutate-"))
    os.makedirs(out_dir, exist_ok=True)
    per = max(1, int(os.environ.get("MUTATE_PER_HOLD", "1")))
    # a batch first runs its binaries unmutated, in the first hold: their walls set the caps
    done, timeouts, reach = {}, None if n > 1 else caps(bins, None), [None] * len(bins)
    for i, name in enumerate(names):
        if i not in done:
            now = list(range(i, min(i + per, n)))
            if timeouts is None:
                base = run_bins(bins, [], None)[0]
                timeouts = caps(bins, base)
                bad = [f"{os.path.basename(exe)} exited {rc}" for exe, rc, *_ in base if rc]
                if bad:
                    print(f"mutate: unmutated, {', '.join(bad)}: a failure below may not be the plant's (its binary runs unscoped)", file=sys.stderr)
                # a binary failing unmutated may have failed where its reach would show: unscoped
                reach = [reached(text) if not rc else None for _, rc, text, *_ in base]
            if n > 1:
                plan = [(str(k), [scoped(b, None if r is None else r.get(str(k), set())) for b, r in zip(bins, reach)]) for k in now]
            else:
                plan = [(None, [b["argv"] for b in bins]) for _ in now]
            res = run_bins(bins, plan, timeouts)
            done.update(zip(now, res))
        failed, out, ran = [], [], 0
        for exe, rc, text, wall, killed in done.pop(i):
            ran += sum(int(l.split()[1]) for l in text.splitlines() if l.startswith("running ") and l.rstrip().endswith((" test", " tests")))
            out.append(f"==== {exe} (exit {rc})\n{text}")
            fails = [l.split()[1] for l in text.splitlines() if l.startswith("test ") and l.rstrip().endswith("FAILED")]
            failed += fails
            if killed:
                failed.append(f"{os.path.basename(exe)} timed out after {wall:.0f} s")
            elif rc != 0 and not fails:
                failed.append(f"{os.path.basename(exe)} exited {rc}")
        log = os.path.join(out_dir, f"mutant-{ids[i]}.log")
        with open(log, "w") as f:
            f.write(f"mutation {ids[i]}: {name.strip('| ')}\n" + "".join(out))
        # a filter matching no test is no catch: say so, never "none"
        idle = 'reached by no test' if out and all(o.endswith("mutate: no test here reaches the plant\n") for o in out) else 'no test ran'
        rows.add(ids[i], f"{name} {', '.join(failed) if failed else 'none' if ran else idle} |")
        print(f"mutate: mutation {ids[i]} ({name.strip('| ')}): output in {log}", file=sys.stderr)
        if failed:
            for line in panics("".join(out)):
                print(f"  {line}", file=sys.stderr)
        sys.stderr.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
