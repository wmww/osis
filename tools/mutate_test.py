#!/usr/bin/env python3
"""Tests tools/mutate.py against a fake cargo (it calls its runner the way cargo does, with cargo's
env): each mutation runs copies of the binaries built for it, with cargo's env and OSIS_MUTANT, so
a rebuild while a MUTATE_HEAVY run waits for the lock changes nothing it runs; the file is put back
before the run; an OLD that is not an expression is refused before building; a mutation that does
not build in a batch is built alone; a file with uncommitted changes is refused; planted files go
back on a signal mid-build, and edits made during the build are kept without the plants; each
mutation runs only the tests that reached its sites unmutated; rows come in the order given, each
naming its sites' lines, as do the logs. Exit 1 on a mismatch."""
import fcntl, json, os, re, signal, subprocess, sys, tempfile, time

sys.dont_write_bytecode = True
MUTATE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "mutate.py")

# the plan's binaries run through the runner with what cargo adds to the env ([env]: the suite's proptest count)
FAKE_CARGO = r'''#!/usr/bin/env python3
import json, os, subprocess, sys
open(os.environ["FAKE_ARGS"], "w").write(json.dumps(sys.argv[1:]))
# FAKE_SRC holding BADNEW inside a batch's wrapper (OnceLock) fails to build, as a closure's type does
src = os.environ.get("FAKE_SRC")
text = open(src).read() if src else ""
if os.environ.get("FAKE_SEEN"):  # the tree as built
    open(os.environ["FAKE_SEEN"], "w").write(text)
if os.environ.get("FAKE_EDIT"):  # someone edits the file mid-build: FAKE_EDIT is "OLD=>NEW"
    a, b = os.environ["FAKE_EDIT"].split("=>")
    open(src, "w").write(text.replace(a, b))
if os.environ.get("FAKE_SLEEP"):
    import time
    time.sleep(float(os.environ["FAKE_SLEEP"]))
if "OnceLock" in text and "BADNEW" in text:
    line = next(k + 1 for k, l in enumerate(text.splitlines()) if "BADNEW" in l)
    print(json.dumps({"reason": "compiler-message", "message": {"level": "error", "rendered": "error[E0308]: mismatched types",
                      "spans": [{"file_name": src, "line_start": line, "line_end": line}]}}))
    sys.exit(101)
runner = next(v for k, v in os.environ.items() if k.startswith("CARGO_TARGET_") and k.endswith("_RUNNER")).split()
for b in json.load(open(os.environ["FAKE_PLAN"])):
    subprocess.run([*runner, b, *sys.argv[sys.argv.index("--") + 1:]], env=dict(os.environ, PROPTEST_CASES="32"), check=True)
'''

ok = True


def check(what, got, want):
    global ok
    if got != want:
        print(f"FAIL {what}:\n  got  {got!r}\n  want {want!r}")
        ok = False


with tempfile.TemporaryDirectory(prefix="mutate-test-") as d:
    bindir = os.path.join(d, "bin")
    os.makedirs(bindir)
    with open(os.path.join(bindir, "cargo"), "w") as f:
        f.write(FAKE_CARGO)
    os.chmod(os.path.join(bindir, "cargo"), 0o755)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("PROPTEST_", "MUTATE_", "HEAVY_")) and k != "OSIS_MUTANT"}
    env.update(PATH=bindir + ":" + os.environ["PATH"], XDG_RUNTIME_DIR=d, HOME=d, TMPDIR=d, FAKE_PLAN=os.path.join(d, "plan.json"),
               FAKE_ARGS=os.path.join(d, "args.json"), RUSTUP_HOME=os.environ.get("RUSTUP_HOME", os.path.expanduser("~/.rustup")),
               CARGO_HOME=os.environ.get("CARGO_HOME", os.path.expanduser("~/.cargo")))
    # a test binary: fails test `t` under mutation 1
    exe = os.path.join(d, "it")
    with open(exe, "w") as f:
        f.write('#!/bin/sh\necho "cases=$PROPTEST_CASES args=$*"\necho "running 1 test"\n'
                'if [ "$OSIS_MUTANT" = 1 ]; then echo "test t ... FAILED"; exit 101; fi\necho "test t ... ok"\n')
    os.chmod(exe, 0o755)
    with open(env["FAKE_PLAN"], "w") as f:
        json.dump([exe], f)
    src = os.path.join(d, "x.rs")
    with open(src, "w") as f:
        f.write("fn f() -> bool { a < b && c }\n")

    def mutate(*a, **e):
        # SIGINT as at a terminal, though a background job (the gate's) inherits it ignored
        return subprocess.Popen([sys.executable, MUTATE, *a], env=dict(env, **e), cwd=d, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                                preexec_fn=lambda: signal.signal(signal.SIGINT, signal.SIG_DFL))

    # queued behind a hold, the runs are the copies built for the mutations, whatever the worktree builds meanwhile
    lock = os.open(os.path.join(d, "osis-gate.lock"), os.O_RDWR | os.O_CREAT, 0o666)
    fcntl.flock(lock, fcntl.LOCK_EX)
    p = mutate(src, "a < b", "a <= b", src, "c", "!c", "--", "-p", "x", "--", "--exact", "t", MUTATE_HEAVY="1", MUTATE_OUT=os.path.join(d, "out"))
    for line in p.stderr:
        if "waiting for" in line:
            break
    check("file put back before the run", open(src).read(), "fn f() -> bool { a < b && c }\n")
    with open(exe, "w") as f:
        f.write("#!/bin/sh\necho rebuilt\n")
    fcntl.flock(lock, fcntl.LOCK_UN)
    out, _ = p.communicate()
    check("rows from the copies", (p.returncode, [l for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, ["| `%s:1`: `a < b` -> `a <= b` | none |" % src, "| `%s:1`: `c` -> `!c` | t |" % src]))
    check("cargo's env and args reach the copy", open(os.path.join(d, "out", "mutant-0.log")).read().splitlines()[2], "cases=32 args=--exact t")
    check("no target selected: --tests", json.load(open(env["FAKE_ARGS"])), ["test", "--message-format=json", "--tests", "-p", "x", "--", "--exact", "t"])
    check("copies removed", [x for x in os.listdir(d) if x.startswith(("mutate-bins-", "osis-heavy-"))], [])

    # a hold of several mutations ends at the first one done while a gate waits (here mutation 0
    # queues one): the rest run in a later hold, so a different `--run-bins` process runs them
    runs = os.path.join(d, "runs.log")
    with open(exe, "w") as f:
        f.write(f'#!/bin/sh\n[ -n "$OSIS_MUTANT" ] && echo "$OSIS_MUTANT $PPID" >> {runs}\n'
                'if [ "$OSIS_MUTANT" = 0 ] && [ -n "$FAKE_GATE" ]; then flock -s "$XDG_RUNTIME_DIR/osis-gate-queue.lock" sleep 2 & sleep 0.5; fi\n'
                'echo "running 1 test"\necho "test t ... ok"\n')
    for gate in ["", "1"]:
        if os.path.exists(runs):
            os.remove(runs)
        p = mutate(src, "a < b", "a <= b", src, "c", "!c", "--", "-p", "x", MUTATE_HEAVY="1", MUTATE_PER_HOLD="2", FAKE_GATE=gate)
        p.communicate()
        holds = [l.split()[1] for l in open(runs).read().splitlines()]
        check(f"gate waiting {gate!r}: holds of the two mutations", (p.returncode, len(holds), len(set(holds))), (0, 2, 2 if gate else 1))

    # `+` joins two sites into one mutation: one row, both planted under one OSIS_MUTANT value
    with open(src, "w") as f:
        f.write("fn f() -> bool { a < b && c || d }\n")
    with open(env["FAKE_PLAN"], "w") as f:
        json.dump([exe], f)
    with open(exe, "w") as f:
        f.write('#!/bin/sh\necho "running 1 test"\nif [ "$OSIS_MUTANT" = 1 ]; then echo "test t ... FAILED"; exit 101; fi\necho "test t ... ok"\n')
    p = mutate(src, "a < b", "a <= b", "+", src, "c", "!c", src, "d", "!d", "--", "-p", "x")
    out, err = p.communicate()
    check("grouped rows", (p.returncode, [l for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, ["| `%s:1`: `a < b` -> `a <= b` + `%s:1`: `c` -> `!c` | none |" % (src, src), "| `%s:1`: `d` -> `!d` | t |" % src]))
    check("grouped: file put back", open(src).read(), "fn f() -> bool { a < b && c || d }\n")

    # a plant that hangs a test (waiting, no CPU) is killed past its cap: caught, as a timeout
    with open(exe, "w") as f:
        f.write('#!/bin/sh\necho "running 1 test"\nif [ "$OSIS_MUTANT" = 1 ]; then sleep 600; fi\necho "test t ... ok"\n')
    p = mutate(src, "c", "!c", src, "d", "!d", "--", "-p", "x", MUTATE_TIMEOUT="1")
    out, err = p.communicate(timeout=60)
    check("hang: timed out", (p.returncode, [re.sub(r"after \d+ s", "after N s", l) for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, ["| `%s:1`: `c` -> `!c` | none |" % src, "| `%s:1`: `d` -> `!d` | it timed out after N s |" % src]))

    # --sites: plant_sites.py's list, one mutation a site
    with open(exe, "w") as f:
        f.write('#!/bin/sh\necho "running 1 test"\nif [ "$OSIS_MUTANT" = 1 ]; then echo "test t ... FAILED"; exit 101; fi\necho "test t ... ok"\n')
    sites = os.path.join(d, "sites.json")
    with open(sites, "w") as f:
        json.dump([[f"{src}:1", "c", "!c", "clause"], [f"{src}:1", "d", "!d", "clause"]], f)
    p = mutate("--sites", sites, "--", "-p", "x")
    out, _ = p.communicate()
    check("--sites", (p.returncode, [l for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, ["| `%s:1`: `c` -> `!c` | none |" % src, "| `%s:1`: `d` -> `!d` | t |" % src]))

    # scoping: the unmutated run (REACH, --show-output) says which tests reach each site; a
    # mutation runs only those (`--exact`), and a binary no test of which reaches it not at all
    calls = os.path.join(d, "calls")
    with open(exe, "w") as f:
        f.write('#!/bin/sh\necho "$OSIS_MUTANT|$*" >> %s\necho "running 1 test"\n'
                'if [ -n "$OSIS_MUTANT_REACH" ]; then printf "test t ... ok\\n\\nsuccesses:\\n\\n---- t stdout ----\\nMUTATE_REACHED 1\\n\\nsuccesses:\\n    t\\n"; exit 0; fi\n'
                'if [ "$OSIS_MUTANT" = 1 ]; then echo "test t ... FAILED"; exit 101; fi\necho "test t ... ok"\n' % calls)
    p = mutate(src, "c", "!c", src, "d", "!d", "--", "-p", "x", "--", "--include-ignored", "--skip", "u")
    out, _ = p.communicate()
    check("scoped: rows", (p.returncode, [l for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, ["| `%s:1`: `c` -> `!c` | reached by no test |" % src, "| `%s:1`: `d` -> `!d` | t |" % src]))
    check("scoped: runs", open(calls).read().splitlines(), ["|--include-ignored --skip u --show-output", "1|--include-ignored --exact t"])
    os.remove(calls)

    # a filter matching no test is no catch, never "none"
    with open(exe, "w") as f:
        f.write('#!/bin/sh\necho "running 0 tests"\n')
    p = mutate(src, "d", "!d", "--", "-p", "x")
    out, _ = p.communicate()
    check("no test ran", (p.returncode, [l for l in out.splitlines() if not l.startswith("   limit ")]), (0, ["| `%s:1`: `d` -> `!d` | no test ran |" % src]))
    with open(src, "w") as f:
        f.write("fn f() -> bool { a < b && c }\n")

    # an OLD found in another's wrapper text is no overlap (`c` above); crossing spans are refused,
    # as are overlapping sites of one `+` mutation
    os.remove(env["FAKE_ARGS"])
    p = mutate(src, "a < b", "a <= b", src, "b && c", "b || c", "--", "--lib")
    _, err = p.communicate()
    check("crossing spans", (p.returncode, "overlap" in err, os.path.exists(env["FAKE_ARGS"])), (1, True, False))
    p = mutate(src, "a < b && c", "x", "+", src, "c", "!c", "--", "--lib")
    _, err = p.communicate()
    check("one mutation's sites overlap", (p.returncode, "overlap" in err, os.path.exists(env["FAKE_ARGS"])), (1, True, False))

    # a span inside another's: planted inside the outer's OLD branch, one build, a row each
    seen = os.path.join(d, "seen.rs")
    with open(exe, "w") as f:
        f.write('#!/bin/sh\necho "running 1 test"\nif [ "$OSIS_MUTANT" = 1 ]; then echo "test t ... FAILED"; exit 101; fi\necho "test t ... ok"\n')
    p = mutate(src, "a < b && c", "false", src, "c", "!c", "--", "-p", "x", FAKE_SRC=src, FAKE_SEEN=seen)
    out, _ = p.communicate()
    check("nested: rows", (p.returncode, [l for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, ["| `%s:1`: `a < b && c` -> `false` | none |" % src, "| `%s:1`: `c` -> `!c` | t |" % src]))
    built = open(seen).read()
    outer = built.index('== "0")) } { false } else { ')
    check("nested: inner inside the outer's OLD branch", (built.count("static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new()") == 2, outer < built.index('== "1")) } { !c } else { c })')),
          (True, True))
    check("nested: file put back", open(src).read(), "fn f() -> bool { a < b && c }\n")
    os.remove(env["FAKE_ARGS"])

    # an OLD occurring twice is refused; FILE:N names the one starting on line N
    with open(src, "w") as f:
        f.write("fn f() -> bool { cc }\nfn g() -> bool { cc }\n")
    p = mutate(src, "cc", "!cc", "--", "--lib")
    _, err = p.communicate()
    check("OLD twice refused", (p.returncode, "occurs 2 times" in err, os.path.exists(env["FAKE_ARGS"])), (1, True, False))
    p = mutate(f"{src}:2", "cc", "!cc", "--", "-p", "x", FAKE_SRC=src, FAKE_SEEN=seen)
    p.communicate()
    check("FILE:N plants line N", (p.returncode, open(seen).read(), open(src).read()),
          (0, "fn f() -> bool { cc }\nfn g() -> bool { !cc }\n", "fn f() -> bool { cc }\nfn g() -> bool { cc }\n"))
    os.remove(env["FAKE_ARGS"])

    # a method-call suffix or a statement among several mutations: refused before any build
    for old in (".then_with(g)", "x;"):
        with open(src, "w") as f:
            f.write(f"fn f() {{ a{old} zz }}\n")
        p = mutate(src, old, "y", src, "zz", "!zz", "--", "--lib")
        _, err = p.communicate()
        check(f"refused {old}", (p.returncode, "not an expression" in err, os.path.exists(env["FAKE_ARGS"])), (1, True, False))

    # a mutation that does not build in a batch: the other built again, then it alone (a plain edit)
    with open(src, "w") as f:
        f.write("fn f() -> bool { a < b }\nfn g() -> u8 { BADOLD }\n")
    with open(exe, "w") as f:
        f.write('#!/bin/sh\necho "running 1 test"\nif [ "$OSIS_MUTANT" = 1 ]; then echo "test t ... FAILED"; exit 101; fi\necho "test t ... ok"\n')
    p = mutate(src, "a < b", "a <= b", src, "BADOLD", "BADNEW", "--", "-p", "x", FAKE_SRC=src)
    out, err = p.communicate()
    check("does not build in a batch: built alone", (p.returncode, [l for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, ["| `%s:1`: `a < b` -> `a <= b` | none |" % src, "| `%s:2`: `BADOLD` -> `BADNEW` | none |" % src]))
    # given first, the broken one is built last: its row still comes first, its log is mutant-0
    p = mutate(src, "BADOLD", "BADNEW", src, "a < b", "a <= b", "--", "-p", "x", FAKE_SRC=src, MUTATE_OUT=os.path.join(d, "out2"))
    out, err = p.communicate()
    check("rows in the order given", (p.returncode, [l for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, ["| `%s:2`: `BADOLD` -> `BADNEW` | none |" % src, "| `%s:1`: `a < b` -> `a <= b` | none |" % src]))
    check("logs by the order given", [open(os.path.join(d, "out2", f"mutant-{k}.log")).readline() for k in (0, 1)],
          ["mutation 0: `%s:2`: `BADOLD` -> `BADNEW`\n" % src, "mutation 1: `%s:1`: `a < b` -> `a <= b`\n" % src])
    check("built alone: file put back", open(src).read(), "fn f() -> bool { a < b }\nfn g() -> u8 { BADOLD }\n")
    # the same, each site named by FILE:N (its OLD on two lines): the rebuilds keep the lines
    text = "fn f() -> bool { a < b }\nfn g() -> u8 { BADOLD }\nfn h() -> bool { a < b }\nfn i() -> u8 { BADOLD }\n"
    with open(src, "w") as f:
        f.write(text)
    p = mutate(f"{src}:3", "a < b", "a <= b", f"{src}:4", "BADOLD", "BADNEW", "--", "-p", "x", FAKE_SRC=src)
    out, err = p.communicate()
    check("FILE:N through the rebuild", (p.returncode, "occurs" in err, [l for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, False, ["| `%s:3`: `a < b` -> `a <= b` | none |" % src, "| `%s:4`: `BADOLD` -> `BADNEW` | none |" % src]))
    check("FILE:N rebuilt: file put back", open(src).read(), text)

    # an OLD a batch's parentheses would regroup (`a && b` read `(a && b) == c`) is built alone, as given
    with open(src, "w") as f:
        f.write("fn f() -> bool { a && b == c && d || e }\n")
    p = mutate(src, "a && b", "b", src, "d", "!d", src, "e", "!e", "--", "-p", "x", FAKE_SRC=src, FAKE_SEEN=seen)
    out, err = p.communicate()
    check("regrouped: rows", (p.returncode, "group otherwise" in err, [l for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, True, ["| `%s:1`: `a && b` -> `b` | none |" % src, "| `%s:1`: `d` -> `!d` | none |" % src, "| `%s:1`: `e` -> `!e` | t |" % src]))
    check("regrouped: planted alone, last", open(seen).read(), "fn f() -> bool { b == c && d || e }\n")

    # a test failing unmutated is named so in every row: no plant's catch
    with open(exe, "w") as f:
        f.write('#!/bin/sh\necho "running 2 tests"\necho "test u ... FAILED"\n'
                'if [ "$OSIS_MUTANT" = 1 ]; then echo "test t ... FAILED"; exit 101; fi\necho "test t ... ok"\nexit 101\n')
    p = mutate(src, "d", "!d", src, "e", "!e", "--", "-p", "x")
    out, err = p.communicate()
    check("fails unmutated", (p.returncode, [l for l in out.splitlines() if not l.startswith("   limit ")]),
          (0, ["| `%s:1`: `d` -> `!d` | u (fails unmutated) |" % src, "| `%s:1`: `e` -> `!e` | u (fails unmutated), t |" % src]))

    def strays():
        return [x for x in os.listdir(d) if x.endswith(".orig")]

    # a signal mid-build: the files go back, the build is stopped, no copy left beside them
    text = "fn f() -> bool { a < b && c }\n"
    with open(src, "w") as f:
        f.write(text)
    for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        os.path.exists(seen) and os.remove(seen)
        p = mutate(src, "c", "!c", src, "a < b", "a <= b", "--", "-p", "x", FAKE_SRC=src, FAKE_SEEN=seen, FAKE_SLEEP="60")
        t0 = time.time()
        while not os.path.exists(seen) and time.time() - t0 < 30:
            time.sleep(0.05)
        p.send_signal(sig)
        p.communicate(timeout=30)
        check(f"{signal.Signals(sig).name}: put back", (p.returncode != 0, open(src).read(), strays()), (True, text, []))

    # an edit during the build is kept, the plants taken out; one touching a plant: put back as read
    with open(src, "w") as f:
        f.write(text + "// x\n")
    p = mutate(src, "c", "!c", src, "a < b", "a <= b", "--", "-p", "x", FAKE_SRC=src, FAKE_EDIT="// x=>// y\n// z")
    p.communicate()
    check("edited mid-build: edits kept", (open(src).read(), strays()), (text + "// y\n// z\n", []))
    with open(src, "w") as f:
        f.write(text)
    p = mutate(src, "c", "!c", "--", "-p", "x", FAKE_SRC=src, FAKE_EDIT="!c=>!!c")
    _, err = p.communicate()
    check("plant edited mid-build: put back", (open(src).read(), strays(), "the edited text is at" in err), (text, [], True))

    # uncommitted changes to a FILE: refused before planting
    repo = os.path.join(d, "repo")
    os.makedirs(repo)
    g = ["git", "-C", repo, "-c", "user.name=t", "-c", "user.email=t@t"]
    subprocess.run(["git", "init", "-q", repo], check=True)
    tracked = os.path.join(repo, "y.rs")
    with open(tracked, "w") as f:
        f.write(text)
    subprocess.run(g + ["add", "y.rs"], check=True)
    subprocess.run(g + ["commit", "-qm", "y"], check=True)
    with open(tracked, "a") as f:
        f.write("// wip\n")
    os.path.exists(env["FAKE_ARGS"]) and os.remove(env["FAKE_ARGS"])
    p = mutate(tracked, "c", "!c", "--", "-p", "x")
    _, err = p.communicate()
    check("uncommitted refused", (p.returncode, "uncommitted changes" in err, os.path.exists(env["FAKE_ARGS"]), open(tracked).read()), (1, True, False, text + "// wip\n"))
# a second run in one worktree is refused while the first holds the worktree's lock
with tempfile.TemporaryDirectory(prefix="mutate-test-") as d:
    subprocess.run(["git", "init", "-q", d], check=True)
    gd = subprocess.run(["git", "rev-parse", "--absolute-git-dir"], cwd=d, capture_output=True, text=True, check=True).stdout.strip()
    held = open(os.path.join(gd, "mutate.lock"), "w")
    fcntl.flock(held, fcntl.LOCK_EX)
    r = subprocess.run([sys.executable, MUTATE, "x.rs", "a", "b", "--", "-p", "x"], cwd=d, capture_output=True, text=True)
    check("second run refused", (r.returncode, "another tools/mutate.py runs" in r.stderr), (1, True))
    held.close()
print(f"mutate: {'ok' if ok else 'FAILED'}")
sys.exit(0 if ok else 1)
