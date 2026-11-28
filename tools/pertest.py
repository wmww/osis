#!/usr/bin/env python3
"""Every default test, or every module's tests, under tools/icount (notes/test-harnesses.md, Measuring).

  tools/pertest.py run OUT [--jobs N] [--modules] [--bin PATH...] [MATCH...]
      build the default tests (`cargo test --no-run`, this checkout; only `-p` the packages MATCH
      names when every MATCH starts with a package name) and copy the binaries to
      OUT.bins/, then, under tools/heavy (taken here, after the build: edits made while it waits
      for the lock change nothing it measures), run each listed, non-ignored test as its own
      process (`--exact NAME --test-threads=1`, from its package dir) under tools/icount, N at a
      time (default: half the hardware threads); write OUT as tab-separated lines: binary, test,
      instructions, CPU-s, exit code. MATCH keeps the tests whose "binary test" contains one of
      them (binary is `<package> <target>`, e.g. `osis-engine it`); a MATCH starting with a package
      name keeps that package's tests alone (`osis` is not every `osis-*`): its next word, when it
      names one of the package's targets, that target alone, and the rest a substring of the test. --bin PATH (repeatable) builds nothing and measures that test
      binary (a `tools/bin-at` build, a kept OUT.bins/ one), its package the one whose target its
      file name (`NAME-HASH`) names, the MATCH's package when several do. --jobs 1 takes no lock.
      PERTEST_KEEP_BINS=1 keeps OUT.bins/ (several GB) for a whole-binary `tools/icount BIN -q`.
      --modules: one process per top-level module of each binary instead (`--exact` every test of
      it, one thread), the test column `MODULE::*`: a cached fixture is paid once per module, as
      in a gate's one process per binary, where per test every test using it pays it whole (four
      tests reading 17.8 G each where the module is 17.8 G). Read modules for what a gate pays and
      where to cut; tests for which test moved.
  tools/pertest.py top OUT [N]          per-binary totals, then the N costliest tests (default 30)
  tools/pertest.py compare OLD NEW [N]  per-binary totals of both, then the N largest moves by
                                        test (default 30); tests in one file only are listed apart

A test's count repeats to under 0.1% run to run; its CPU-s move 20-40% with load. Against an older
revision: a second worktree (`wt claim <name> <rev>`), `run` there, `compare` here (both runs in
one mode). Without --modules each test runs in a fresh process, so a cached setup
(notes/test-harnesses.md, Copied worlds) is built by every test using it.
"""
import json, os, shutil, subprocess, sys, time
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ICOUNT = os.path.join(ROOT, "tools", "icount")


def test_env():
    """What `cargo test` sets that a test may read: .cargo/config.toml's [env]."""
    return dict(os.environ, PROPTEST_CASES=os.environ.get("PROPTEST_CASES", "32"),
                PROPTEST_DISABLE_FAILURE_PERSISTENCE="1")


def packages(root=ROOT):
    """{package name: (package dir, {target name as its test binary is named})} of the workspace,
    from `cargo metadata` (no build)."""
    out = subprocess.run(["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"], cwd=root,
                         capture_output=True, text=True, check=True).stdout
    return {p["name"]: (os.path.dirname(p["manifest_path"]), {t["name"].replace("-", "_") for t in p["targets"]})
            for p in json.loads(out)["packages"]}


def named(match, pkgs):
    """The packages MATCH names: each one's first word when every MATCH starts with a package name,
    else None (every package)."""
    first = [m.split()[0] for m in match if m.split()]
    return sorted(set(first)) if match and len(first) == len(match) and all(f in pkgs for f in first) else None


def keep(label, test, match, pkgs):
    """Whether MATCH keeps test TEST of binary LABEL (`<package> <target>`)."""
    if not match:
        return True
    pkg, target = label.split(" ", 1)
    for m in match:
        first, _, rest = m.partition(" ")
        if first in pkgs:
            word, _, more = rest.partition(" ")
            if first == pkg and (word == target and more in test if word in pkgs[first][1] else rest in test):
                return True
        elif m in f"{label} {test}":
            return True
    return False


def listed_tests(exe, cwd, label, env):
    """[(exe, cwd, label, name)] of every listed test of EXE that is not `#[ignore]`."""
    def listed(*a):
        r = subprocess.run([exe, "--list", "--format=terse", *a], cwd=cwd, env=env, capture_output=True, text=True)
        return {l.rsplit(": ", 1)[0] for l in r.stdout.splitlines() if l.endswith(": test")}
    return [(exe, cwd, label, n) for n in sorted(listed() - listed("--ignored"))]


def default_tests(match, pkgs, root=ROOT):
    """Build the default tests (of the packages MATCH names, else all); [(executable, package dir,
    "<package> <target>", test name)] for every listed test that is not `#[ignore]`."""
    sel = named(match, pkgs)
    only = [a for p in sel for a in ("-p", p)] if sel else []
    out = subprocess.run(["cargo", "test", "--locked", "--no-run", "--message-format=json", *only], cwd=root,
                         capture_output=True, text=True, check=True).stdout
    env, todo = test_env(), []
    for line in out.splitlines():
        o = json.loads(line)
        if o.get("reason") != "compiler-artifact" or not o.get("executable") or not o["profile"]["test"]:
            continue
        # `path+file:///…/dir#name@0.1.0`, or `…/name#0.1.0` when the name is the dir's
        url, frag = o["package_id"].rsplit("#", 1)
        pkg = frag.split("@")[0] if "@" in frag else url.rstrip("/").rsplit("/", 1)[-1]
        todo += listed_tests(o["executable"], os.path.dirname(o["manifest_path"]), f"{pkg} {o['target']['name']}", env)
    return todo


def given_tests(bins, match, pkgs, env):
    """[(executable, package dir, label, test name)] of each given test binary, built by no one here:
    its package the one with a target its file name (`NAME-HASH`) names, the one MATCH names when
    several do."""
    todo = []
    for exe in bins:
        target = os.path.basename(exe).rsplit("-", 1)[0]
        have = [p for p, (_, ts) in pkgs.items() if target in ts]
        if len(have) > 1:
            have = [p for p in have if p in (named(match, pkgs) or [])]
        if len(have) != 1:
            sys.exit(f"pertest: --bin {exe}: target {target!r} is in {len(have) or 'no'} packages: name its package in a MATCH")
        todo += listed_tests(os.path.abspath(exe), pkgs[have[0]][0], f"{have[0]} {target}", env)
    return todo


def timed(cmd, cwd=None, env=None):
    """(exit code, CPU-s, wall, output) of one process, its children included."""
    t0 = time.time()
    p = subprocess.Popen(cmd, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    out = p.stdout.read()
    _, status, ru = os.wait4(p.pid, 0)
    return os.waitstatus_to_exitcode(status), ru.ru_utime + ru.ru_stime, time.time() - t0, out.decode(errors="replace")


def by_module(todo):
    """[(exe, cwd, label, "MODULE::*" or the test, [names])]: each binary's tests grouped by their
    first path segment; a test at the crate root stays alone."""
    groups = {}
    for exe, cwd, label, n in todo:
        mod, sep, _ = n.partition("::")
        groups.setdefault((exe, cwd, label, f"{mod}::*" if sep else n), []).append(n)
    return [(*k, v) for k, v in groups.items()]


def run(out, jobs, match, modules=False, bins=()):
    pkgs = packages()
    todo = given_tests(bins, match, pkgs, test_env()) if bins else default_tests(match, pkgs)
    todo = [t for t in todo if keep(t[2], t[3], match, pkgs)]
    todo = by_module(todo) if modules else [(*t, [t[3]]) for t in todo]
    copy = out + ".bins"
    os.makedirs(copy, exist_ok=True)
    placed = {}
    for exe in sorted({t[0] for t in todo}):
        placed[exe] = os.path.join(copy, os.path.basename(exe))
        shutil.copy2(exe, placed[exe])
    todo = [(placed[e], c, b, n, ns) for e, c, b, n, ns in todo]
    with open(out + ".todo", "w") as f:
        json.dump(todo, f)
    me = [sys.executable, os.path.abspath(__file__), "measure", out, str(jobs)]
    lock = [] if jobs == 1 or os.environ.get("HEAVY_HELD") else [os.path.join(ROOT, "tools", "heavy")]
    try:
        return subprocess.call(lock + me)
    finally:
        # the copies go however the run ends, unless kept for a whole-binary count after
        if not os.environ.get("PERTEST_KEEP_BINS"):
            shutil.rmtree(copy, ignore_errors=True)
        if os.path.exists(out + ".todo"):
            os.remove(out + ".todo")


def measure(out, jobs):
    todo = [tuple(t) for t in json.load(open(out + ".todo"))]
    print(f"{len(todo)} processes in {len({t[2] for t in todo})} binaries, {jobs} at a time", flush=True)
    env = test_env()

    def one(t):
        exe, cwd, label, n, names = t
        rc, cpu, _, text = timed([ICOUNT, exe, "--exact", *names, "--test-threads=1"], cwd, env)
        instr = [l for l in text.splitlines() if l.startswith("INSTR ")]
        return label, n, int(instr[-1].split()[1]) if instr else -1, cpu, rc
    with ThreadPoolExecutor(jobs) as ex, open(out, "w") as f:
        for r in ex.map(one, todo):
            f.write("\t".join(map(str, (r[0], r[1], r[2], f"{r[3]:.2f}", r[4]))) + "\n")
    rows = load(out)
    bad = [k for k, (_, _, rc) in rows.items() if rc]
    print(f"{sum(v[0] for v in rows.values()) / 1e9:.1f} G, {sum(v[1] for v in rows.values()):.0f} CPU-s; "
          f"{len(bad)} failed{': ' + ', '.join(' '.join(k) for k in bad[:10]) if bad else ''}")
    return 1 if bad else 0


def load(path):
    """{(binary, test): (instructions, CPU-s, exit code)}"""
    rows = {}
    for line in open(path):
        b, n, i, c, rc = line.rstrip("\n").split("\t")
        rows[(b, n)] = (int(i), float(c), int(rc))
    return rows


def per_binary(rows):
    s = defaultdict(lambda: [0, 0])
    for (b, _), (i, _, _) in rows.items():
        s[b][0] += i
        s[b][1] += 1
    return s


def top(path, n):
    rows = load(path)
    total = sum(v[0] for v in rows.values())
    print(f"{len(rows)} tests, {total / 1e9:.1f} G")
    for b, (i, k) in sorted(per_binary(rows).items(), key=lambda x: -x[1][0]):
        print(f"  {i / 1e9:9.1f} G {k:5d}  {b}")
    print(f"costliest {n}:")
    for (b, t), (i, c, rc) in sorted(rows.items(), key=lambda x: -x[1][0])[:n]:
        print(f"  {i / 1e9:8.2f} G {c:7.1f} s  {b} {t}{'  FAILED' if rc else ''}")


def compare(old, new, n):
    a, b = load(old), load(new)
    both = a.keys() & b.keys()
    ta, tb = sum(a[k][0] for k in both), sum(b[k][0] for k in both)
    print(f"{len(both)} tests in both: {ta / 1e9:.1f} -> {tb / 1e9:.1f} G ({(tb - ta) / max(ta, 1):+.1%})")
    pa, pb = per_binary({k: a[k] for k in both}), per_binary({k: b[k] for k in both})
    for bin_ in sorted(pa, key=lambda x: -pa[x][0]):
        x, y = pa[bin_][0], pb[bin_][0]
        if x != y:
            print(f"  {x / 1e9:9.1f} -> {y / 1e9:9.1f} G ({(y - x) / max(x, 1):+6.1%})  {bin_}")
    print(f"largest {n} moves:")
    for k in sorted(both, key=lambda k: -abs(b[k][0] - a[k][0]))[:n]:
        print(f"  {a[k][0] / 1e9:8.2f} -> {b[k][0] / 1e9:8.2f} G  {' '.join(k)}")
    for name, only, rows in (("old", a.keys() - b.keys(), a), ("new", b.keys() - a.keys(), b)):
        if only:
            print(f"only in {name}: {len(only)} tests, {sum(rows[k][0] for k in only) / 1e9:.1f} G")
            for k in sorted(only, key=lambda k: -rows[k][0])[:n]:
                print(f"  {rows[k][0] / 1e9:8.2f} G  {' '.join(k)}")


if __name__ == "__main__":
    a = sys.argv[1:]

    def opt(name, default):
        if name in a:
            i = a.index(name)
            v = a[i + 1]
            del a[i:i + 2]
            return v
        return default
    if a[:1] == ["run"] and len(a) >= 2:
        jobs = int(opt("--jobs", max(1, os.cpu_count() // 2)))
        bins = []
        while "--bin" in a:
            bins.append(opt("--bin", None))
        modules = "--modules" in a
        sys.exit(run(a[1], jobs, [m for m in a[2:] if m != "--modules"], modules, bins))
    elif a[:1] == ["measure"] and len(a) == 3:
        sys.exit(measure(a[1], int(a[2])))
    elif a[:1] == ["top"] and len(a) in (2, 3):
        top(a[1], int(a[2]) if len(a) == 3 else 30)
    elif a[:1] == ["compare"] and len(a) in (3, 4):
        compare(a[1], a[2], int(a[3]) if len(a) == 4 else 30)
    else:
        sys.exit(__doc__)
