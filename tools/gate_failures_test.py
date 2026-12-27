#!/usr/bin/env python3
"""Tests tools/gate_failures.py on fabricated stage logs. Exit 1 on a mismatch."""
import os, shutil, subprocess, sys, tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gate_failures

# `cargo test --no-fail-fast` (cargo 1.99's format): one target with a seed harness failure in
# both seed formats and a plain one, then a passing doctest target
FAILING = """     Running unittests src/lib.rs (target/debug/deps/probe-1)

running 3 tests
test ok ... ok
test order::known_plain ... FAILED
test other_large ... FAILED

failures:

---- order::known_plain stdout ----
panicked at x.rs:1:1:
known_plain: 2 of 8 seeds failed or hung:
seed 41 (replay: OSIS_SYNC_START=41 cargo test x): order #3 reads Some

seed 42 (replay: OSIS_SYNC_START=42 cargo test x): h = vec![]
seed 42 (replay: OSIS_SYNC_START=42 cargo test x): h = vec![]

---- other_large stdout ----
assertion failed: floor

failures:
    order::known_plain
    other_large

test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `--lib`
   Doc-tests probe

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

"""
COUNT1 = "error: 1 target failed:\n    `--lib`\n"
# targets that crashed: a hung-seed exit (process::exit inside a test) and a SIGKILL (OOM)
EXITED = """     Running tests/exit.rs (target/debug/deps/exit-2)

running 1 test
error: test failed, to rerun pass `--test exit`
"""
KILLED = """     Running tests/kill.rs (target/debug/deps/kill-3)

running 2 tests
test a ... ok
error: test failed, to rerun pass `--test kill`

Caused by:
  process didn't exit successfully: `target/debug/deps/kill-3` (signal: 9, SIGKILL: kill)
"""
# a target tools/test_watch.py stopped: one test named (libtest's 60-second notice), one finished
HUNG = """     Running tests/hang.rs (target/debug/deps/hang-6)

running 3 tests
test fine ... ok
test slow::spin has been running for over 60 seconds
test quick has been running for over 60 seconds
test quick ... ok
gate: hung: no test finished for 110 s
gate: hung test: slow::spin
gate: hung: stopped 77 (hang-6), 1 processes
error: test failed, to rerun pass `--test hang`

Caused by:
  process didn't exit successfully: `target/debug/deps/hang-6` (signal: 9, SIGKILL: kill)
"""
# its tests passed, then the process failed (a panic or abort after libtest's summary)
LATE = """     Running tests/late.rs (target/debug/deps/late-4)

running 1 test
test fine ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `--test late`

Caused by:
  process didn't exit successfully: `target/debug/deps/late-4` (signal: 6, SIGABRT: process abort signal)
"""
DOCTEST = """   Doc-tests probe

running 1 test
test src/lib.rs - f (line 1) ... FAILED

failures:

---- src/lib.rs - f (line 1) stdout ----
Test executable failed (exit status: 101).

failures:
    src/lib.rs - f (line 1)

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.10s

error: doctest failed, to rerun pass `--doc`
"""
fails = 0


def check(name, got, want):
    global fails
    if got != want:
        print(f"FAIL {name}:\n got  {got!r}\n want {want!r}")
        fails = 1


def names(text):
    return [n for n, _ in gate_failures.cargo_failures(text)]


got = gate_failures.cargo_failures(FAILING + COUNT1)
check("cargo names", [n for n, _ in got], ["order::known_plain", "other_large"])
check("cargo seeds shown", got[0][1], ["seed 41 (replay: OSIS_SYNC_START=41 cargo test x)", "seed 42 (replay: OSIS_SYNC_START=42 cargo test x)"])
check("a panic without seeds", got[1][1], [])
check("hung-seed exit", names(EXITED + COUNT1), [None])
check("SIGKILL", names(KILLED + COUNT1), [None])
check("hung", gate_failures.cargo_failures(HUNG + COUNT1), [("slow::spin", ["hung: no test finished for 110 s"])])
check("hung, no test named", names(HUNG.replace("gate: hung test: slow::spin\n", "") + COUNT1), [None])
check("crash after the summary", names(LATE + COUNT1), [None])
check("doctest", names(DOCTEST + COUNT1), ["src/lib.rs - f (line 1)"])
check("count off", names(FAILING + "error: 2 targets failed:\n"), ["order::known_plain", "other_large", None])
check("no count: cargo killed", names(FAILING), ["order::known_plain", "other_large", None])
check("truncated mid-target", names(FAILING + "     Running tests/b.rs (b-5)\n\nrunning 3 tests\ntest x ... ok\n"), ["order::known_plain", "other_large", None, None])
check("cargo error outside a target", names(FAILING + "error: could not compile `osis-engine`\n" + COUNT1), ["order::known_plain", "other_large", None])
check("passing log", gate_failures.cargo_failures(FAILING.split("     Running")[0] + "   Doc-tests probe\n\nrunning 0 tests\n\ntest result: ok. 0 passed\n"), [])

d = tempfile.mkdtemp()


def summary(stages, expected=None):
    """The summary's exit and lines for [(stage, exit, log text)]."""
    for i, (_, _, text) in enumerate(stages):
        open(f"{d}/{i}.log", "w").write(text)
    open(f"{d}/sel", "w").write("".join(f"run {s} cmd\n" for s in (expected or [s for s, _, _ in stages])))
    open(f"{d}/res", "w").write("".join(f"{s} {rc} {d}/{i}.log\n" for i, (s, rc, _) in enumerate(stages)))
    r = subprocess.run([sys.executable, gate_failures.__file__, f"{d}/sel", f"{d}/res"], capture_output=True, text=True)
    return r.returncode, r.stdout


rc, out = summary([("default-tests", "101", FAILING + COUNT1), ("gate.properties", "101", FAILING)])
check("failures listed", (rc, out.split("\n")[-2]), (1, "== gate FAILED: 5 failures"))
check("a failure named", "FAILED gate.properties  " in out, True)
check("seed lines shown", "seed 42 (replay: OSIS_SYNC_START=42 cargo test x)\n" in out, True)
for what, text in [("hung-seed exit", EXITED), ("SIGKILL", KILLED), ("crash after summary", LATE), ("doctest", DOCTEST)]:
    rc, out = summary([("default-tests", "101", FAILING + text + "error: 2 targets failed:\n")])
    check(f"{what}: counted", (rc, out.split("\n")[-2]), (1, "== gate FAILED: 3 failures"))
rc, out = summary([("default-tests", "101", HUNG + COUNT1)])
check("hung test named", (rc, "FAILED default-tests  slow::spin\n         hung: no test finished for 110 s" in out), (1, True))
rc, out = summary([("default-tests", "137", FAILING)])
check("cargo killed", (rc, "cargo ended without its failed-targets count" in out), (1, True))
rc, out = summary([("default-tests", "101", "error[E0425]: cannot find value\n")])
check("build error", (rc, "FAILED default-tests  cargo outside a test target: error[E0425]" in out), (1, True))
rc, out = summary([("default-tests", "101", "")])
check("empty log", (rc, "exited 101 without naming" in out), (1, True))
rc, out = summary([("default-tests", "0", "")], ["default-tests", "gate.properties"])
check("a stage that did not run", (rc, "FAILED gate.properties  did not run" in out), (1, True))
rc, out = summary([("gate.properties", "0", "")], ["gate.properties", "gate.properties"])
check("a repeated stage counted", (rc, "did not run" in out), (1, True))
rc, out = summary([], ["default-tests"])
check("no results at all (the hold never ran)", (rc, "FAILED default-tests  did not run" in out), (1, True))
rc, out = summary([("default-tests", "0", ""), ("gate.properties", "0", "")])
check("pass", (rc, out), (0, "== test stages: 2 run of 2, 0 failed\n"))
PROPS = "test a::p_large ... ok\ngate: cost a::p_large: 71.0 s, 1010.0 CPU-s\ntest c::s_plain ... ok\ngate: cost c::s_plain: 9.5 s, 125.0 CPU-s\n"
rc, out = summary([("gate.properties", "0", PROPS)])
check("the costliest properties", (rc, out.split("== test stages")[0]), (0, "== 2 properties took 1135 CPU-s; the costliest:\n     1010.0 CPU-s  a::p_large\n      125.0 CPU-s  c::s_plain\n"))

shutil.rmtree(d)
print(f"gate failures: {'ok' if not fails else 'FAILED'}")
sys.exit(fails)
