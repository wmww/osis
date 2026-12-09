#!/usr/bin/env python3
"""The gate's selection (notes/gate.md, The selection): a branch's default tests, GUI tests, properties
and sim scenarios at small size, computed from what it touched. tools/gate.sh runs them in its one
hold of the heavy lock (the GUI tests before it).

  tools/test_select.py [--base REV | --all] [--offset N]          print the selection and its commands
  tools/test_select.py --paths PATH...                            select for these paths, not a diff
  tools/test_select.py --emit FILE ...                             also append the gate's `build CMD`, `check CMD`, `run LIMIT CMD`, `gui PKGS`, `guicheck PKGS` and `fuzz` lines to FILE
  tools/test_select.py --listed NAME... -- CMD...                  run CMD (a `cargo test ... -- --list`), fail naming each NAME it lists no test of

The default base is the merge base with origin/main as last fetched, as in the gate (local main lags).

The properties run under tools/prop_run.py (cargo's runner): each test in its own process, its CPU
measured by the gate.

The set: the crates the paths touch and their dependents (the Cargo graph): each one's default tests
and its property tests at small size, and every sim scenario if osis-sim is one of those; `--all`
selects every crate. GUI packages selected run their tests (`gui PKGS`, before the hold) only with
`--all` or a path under libs/kit/ or app/ (gate_paths.GUI); else they are only checked (`guicheck
PKGS`: `cargo check`, so a core API change that breaks them still fails). The fuzz targets
(core/test/fuzz, their own workspace) are checked (`fuzz`) with `--all`, a path under core/test/fuzz/,
or a selected crate they depend on (FUZZ). A path outside every crate
selects every crate (WHOLE: the workspace's build config, the gate's runners, schema/, anything
unclassified) unless OUTSIDE names it as read by no test. No test reads tools/: of it only the
runners (the files the gate's test stages execute) select every crate; a line changed in a list
(LISTS: tools/test_cost.txt) selects the crate it names alone, every test of it (under `--paths`, with no diff to read, every crate); any
other file selects nothing (the gate runs the tools' own tests). A file in PINNED (run-time data whose meaning an
instant check fixes) selects nothing, nor in a diff does a .toml file whose changed lines are all
blank or comments (gate_paths.toml_quiet).
A dependent is reached through normal and build edges; a dev (or cfg(fuzzing)) edge selects that
one crate and stops, since a dev dependency is linked only into that crate's own tests, and of a
crate reached only so, only the properties in files that can call the dependency (`reaching`); its
default tests all run.

A property test is an `#[ignore]` test whose name ends in a size word (SIZE_WORD).
Nothing else names one: a new property test is picked up by its name alone. A test disabled on an
issue (its `#[ignore = "..."]` reason naming an issues/ file) is never selected.

A name the scan finds can still be in no built target (a file no target compiles): libtest's
filters would then run nothing and pass. So the gate lists each selection's tests with the built
binaries before its hold (`check`, `--listed`) and stops on a selected name nothing lists.

Offsets: one random value per run (--offset to repeat one) starts every harness seed range and
sim sweep, so a gate samples seeds no earlier gate ran.
"""
import json, os, random, re, shlex, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gate_paths

SIZE_WORD = re.compile(r"_(large|plain|exhaustive)$")
IGNORE = re.compile(r"^(?!\s*//).*#\[(ignore\b|cfg_attr\(.*\bignore\b)")
# a test disabled until its issue is fixed (notes/principles.md, A failure on main is traced or disabled promptly)
DISABLED = re.compile(r'#\[ignore\s*=\s*"[^"]*\bissues/')
FN = re.compile(r"^(?!\s*//).*?\bfn\s+(\$?\w+)")
# How far past `#[ignore]` the test's `fn` can be: only other attributes and comments sit between.
FN_WITHIN = 10
# Sim seeds at small size: a tenth of the 150 of a release-check sim run, as for every harness
# (osis_base::testenv::large).
SIM_SEEDS = 15
# Variables that shift a harness's seeds without choosing one: every `_START`, and the two
# xor'ed into each run's seed. `OSIS_ORDER_SEED` and the like pick a single seed: never set.
XOR_SEEDS = ("OSIS_CRDT_SEED", "OSIS_PERM_SEED")
# Paths outside every crate that select every crate, and why: what every test is built or run with.
WHOLE = (
    (("Cargo.toml", "Cargo.lock", ".cargo/", "rust-toolchain"), "workspace build config"),
    (("schema/",), "the schemas the crates build from"),
)
# The gate's lists (gate_paths.LISTS); its runners (each selects every crate): gate_paths.runner.
LISTS = gate_paths.LISTS

# The fuzz workspace's manifest: the crates it depends on by path (`fuzz_deps`).
FUZZ = "core/test/fuzz/Cargo.toml"

# Paths outside every crate that no test reads, with what covers them instead. Anything else outside
# a crate selects every crate. A Rust line reading spec/, notes/ or issues/ (gate_paths.readers) makes
# those every crate too.
OUTSIDE = (
    ("notes/", "notes"), ("spec/", "spec"), ("issues/", "issues"), ("docs/", "docs"), ("vision/", "the model"),
    ("core/test/tla/", "core/test/tla/run.sh <module> for an edited module"),
    ("core/test/fuzz/", "the gate's fuzz check"),
    ("clippy.toml", "the gate's lints"), ("deny.toml", "the gate's cargo deny"),
    ("README.md", "no code reads it"), ("AGENTS.md", "no code reads it"), ("CLAUDE.md", "no code reads it"),
    ("LICENSE", "no code reads it"), (".gitignore", "no code reads it"), (".gitattributes", "the tools' own tests"),
    ("tools/", "the tools' own tests"),
    (".claude/", "agent settings"),
)
READ = ("spec/", "notes/", "issues/")
# Files inside a crate that compile into nothing and whose meaning to every reader an instant check fixes
# from the sources: an edit that could change what a test sees fails that check, so no test is
# selected. A file listed here must be read at run time only (no include_str!, no build.rs).
PINNED = (
    ("core/base/testenv-known.txt", "tools/policy.py keeps it equal to the OSIS_* names the sources use"),
)


def run(*cmd, cwd=None):
    return subprocess.run(cmd, cwd=cwd, check=True, capture_output=True, text=True).stdout


def metadata():
    """The workspace: {name: dir relative to root}, {name: [(dependent, kinds)]}, the default members' names."""
    m = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked"))
    root = m["workspace_root"]
    names = {}
    dirs = {}
    for p in m["packages"]:
        if p["id"] in m["workspace_members"]:
            names[p["id"]] = p["name"]
            dirs[p["name"]] = os.path.relpath(os.path.dirname(p["manifest_path"]), root)
    users = {n: [] for n in dirs}
    for node in m["resolve"]["nodes"]:
        if node["id"] not in names:
            continue
        for d in node["deps"]:
            if d["pkg"] in names:
                # a normal edge under cfg(fuzzing) is built only into the fuzz targets (by hand):
                # to the gate it links test code only, as a dev edge does
                kinds = {"dev" if k.get("target") == "cfg(fuzzing)" else k["kind"] or "normal" for k in d["dep_kinds"]}
                users[names[d["pkg"]]].append((names[node["id"]], kinds, d["name"]))
    return dirs, users, {names[i] for i in m.get("workspace_default_members", m["workspace_members"])}


def changed(base):
    """The paths changed from base (default: the merge base with origin/main) to the working tree,
    {path: why it selects nothing} of the .toml ones changed in comments or blank lines only, and
    the crates the changed lines of LISTS name."""
    if base is None:
        base = run("git", "merge-base", "HEAD", "refs/remotes/origin/main").strip()
    paths = sorted(gate_paths.changed(base, None))
    return paths, {p: "TOML comments or blank lines only" for p in gate_paths.toml_quiet(base, None, paths)}, listed_crates(base, [p for p in paths if p in LISTS])


def listed_crates(base, lists):
    """The crates the lines of `lists` changed from base to the working tree name (LISTS)."""
    crates = set()
    for f in lists:
        for line in run("git", "diff", "--no-ext-diff", "--unified=0", base, "--", f).split("\n"):
            if line[:1] in "+-" and not line.startswith(("+++", "---")) and (word := line[1:].split()[:1]) and not word[0].startswith("#"):
                crates.add(word[0].partition("/")[0])
    return crates


def fuzz_deps():
    """The workspace crates the fuzz targets depend on (FUZZ's `name = { path = ... }` lines)."""
    try:
        return set(re.findall(r"^([\w-]+)\s*=\s*\{[^}]*\bpath\s*=", open(FUZZ).read(), re.M))
    except OSError:
        return set()


def owner(path, dirs):
    """The crate whose directory holds `path`, the deepest one if nested."""
    found = [(len(d), n) for n, d in dirs.items() if path.startswith(d + "/")]
    return max(found)[1] if found else None


def classify(paths, dirs, lists=None):
    """(crates touched, why every crate is or None, {path: why it selects nothing}, {crate: the target
    directories of its test-only files}). A crate whose every touched file is test-only code
    (`test_only`) is in the last only. `lists`: whether the changed lines of LISTS were read (else
    a list selects every crate)."""
    touched, whole, nothing, local = set(), None, {}, {}
    for p in paths:
        c = owner(p, dirs)
        pinned = next((why for f, why in PINNED if p == f), None)
        if p in LISTS:
            if lists:
                pass
            else:
                whole = whole or f"{p}: a list, its changed lines unread"
        elif pinned:
            nothing[p] = pinned
        elif c:
            t = test_only(p, dirs[c])
            if t:
                local.setdefault(c, set()).add(t)
            else:
                touched.add(c)
        elif w := next((why for prefixes, why in WHOLE if p.startswith(prefixes)), None) or (gate_paths.runner(p) and "the gate's runners"):
            whole = whole or f"{p}: {w}"
        elif (o := next((why for prefix, why in OUTSIDE if p.startswith(prefix)), None)) and not (p.startswith(READ) and gate_paths.readers()):
            nothing[p] = o
        else:
            whole = whole or f"{p}: {'read by a crate' if o else 'outside every crate, not known to be read by none'}"
    return touched, whole, nothing, {c: t for c, t in local.items() if c not in touched}


# Test-only code (`test_only`): a .rs file only its own crate's test binaries compile, so no
# dependent's test (and no other target of its crate) can see it: Cargo links a dependency's
# library built without cfg(test), and never its tests/. An edit there selects the properties of
# that crate's files in the same place (tests/, or the library's src/) and nothing else.
# Falls back to the crate and its dependents (as any edit) when unsure: a file outside tests/ and
# src/, a crate mounting code by `#[path]` or `include!` (a module not named by its file), a .rs
# file a source reads as text (tools/gate_paths.py's `sources_read`), a src/ file not in the tree
# (deleted: nothing left says how it was mounted), or one with any declaration not under exactly
# `#[cfg(test)]` (`cfg(any(test, ...))` compiles for dependents too).
def test_only(path, cdir):
    """`tests` or `src` (the target directory under cdir) when `path` is test-only code, else None."""
    rel = os.path.relpath(path, cdir)
    top = rel.split("/", 1)[0]
    if not path.endswith(".rs") or top not in ("tests", "src") or "/" not in rel:
        return None
    files = [f for f in run("git", "ls-files", "--", cdir).split("\n") if f.endswith(".rs")]
    if any(re.search(r"#\[\s*path\b|\binclude!", open(f, encoding="utf-8").read()) for f in files if os.path.exists(f)):
        return None
    if gate_paths.sources_read([path]):
        return None
    if top == "tests":
        return "tests"
    return "src" if os.path.exists(path) and cfg_test_module(path, os.path.join(cdir, "src")) else None


def cfg_test_module(path, src):
    """Whether every declaration of `path`'s module is `#[cfg(test)] mod NAME;` or sits in a
    module that is (none found: not)."""
    d, base = os.path.split(path)
    name = os.path.basename(d) if base == "mod.rs" else base[:-3]
    parent = os.path.dirname(d) if base == "mod.rs" else d
    if name in ("lib", "main") and parent == src:
        return False
    owners = [parent + ".rs", os.path.join(parent, "mod.rs")]
    if parent == src:
        owners += [os.path.join(src, "lib.rs"), os.path.join(src, "main.rs")]
    decl = re.compile(rf"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+{re.escape(name)}\s*;")
    found = 0
    for o in owners:
        if not os.path.exists(o):
            continue
        lines = open(o, encoding="utf-8").read().split("\n")
        for i, l in enumerate(lines):
            code = re.sub(r"^\s*(#\[[^\]]*\]\s*)+", "", l)
            if not decl.match(code):
                continue
            found += 1
            attrs = re.findall(r"#\[[^\]]*\]", l[:len(l) - len(code)])
            j = i - 1
            while j >= 0 and re.match(r"^\s*(#\[.*\]|//.*)\s*$", lines[j]):
                attrs += re.findall(r"#\[[^\]]*\]", lines[j])
                j -= 1
            if not any(re.fullmatch(r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]", a) for a in attrs) and not (
                    os.path.basename(o) not in ("lib.rs", "main.rs") and cfg_test_module(o, src)):
                return False
    return found > 0


def closure(touched, users):
    """`touched` and its dependents, as {crate: None (every property) or the extern names of the
    dev dependencies it was reached through}: normal and build edges propagate, a dev edge selects
    and stops. A crate reached by a dev edge first and a normal edge later still propagates."""
    carried, via, todo = set(touched), {}, list(touched)
    while todo:
        for user, kinds, name in users.get(todo.pop(), ()):
            if kinds == {"dev"}:
                via.setdefault(user, set()).add(name)
            elif user not in carried:
                carried.add(user)
                todo.append(user)
    return {c: None if c in carried else via[c] for c in carried | set(via)}


def reaching(files, idents):
    """The files of one crate whose tests can call into a dev dependency named in `idents`: those
    naming it, then, within one test target (a dev dependency is linked only into test code, which
    no other target sees; files under no lib.rs or main.rs count as one target), to a fixed point:
    those naming the module of a file found (`m::`, not `std::m::`, or `m` in a `use`, as for
    `use crate::m as n`), using a macro one defines (`name!`), and a file's child modules
    (`super::*` brings its names in unnamed). None when a crate root (lib.rs, main.rs) names one (its
    items reach every module unnamed) or a file mounts code by `#[path]` or `include!` (a module not
    named by its file)."""
    text = {f: open(f, encoding="utf-8").read() for f in files}
    if any(re.search(r"#\[\s*path\b|\binclude!", t) for t in text.values()):
        return None
    roots = {os.path.dirname(f) for f in files if os.path.basename(f) in ("lib.rs", "main.rs")}

    def target(f):
        d = os.path.dirname(f)
        while d and d not in roots:
            d = os.path.dirname(d)
        return d

    def module(f):
        """(the module's name, the directory of its children)"""
        stem = os.path.splitext(f)[0]
        if os.path.basename(stem) == "mod":
            return os.path.basename(os.path.dirname(f)), os.path.dirname(f)
        return os.path.basename(stem), stem

    names = [re.compile(rf"\b{re.escape(i)}\b") for i in idents]
    found = {f for f, t in text.items() if any(n.search(t) for n in names)}
    todo = list(found)
    while todo:
        f = todo.pop()
        if os.path.basename(f) in ("lib.rs", "main.rs"):
            return None
        name, kids = module(f)
        m = re.escape(name)
        ways = [rf"(?<!std::)(?<!core::)(?<!alloc::)\b{m}::", rf"^\s*(pub\S*\s+)?use\s[^;]*\b{m}\b"]
        ways += [rf"\b{re.escape(k)}!" for k in re.findall(r"macro_rules!\s*(\w+)", text[f])]
        used = re.compile("|".join(ways), re.M)
        for g, t in text.items():
            if g not in found and target(g) == target(f) and (used.search(t) or g.startswith(kids + "/")):
                found.add(g)
                todo.append(g)
    return found


def crate_files(pkg_dir, nested):
    """The crate's .rs files, nested crates left to themselves."""
    return [f for f in run("git", "ls-files", "-z", "--", pkg_dir).split("\0")
            if f.endswith(".rs") and not any(f.startswith(n + "/") for n in nested)]


def ignored_tests(files):
    """({name of an `#[ignore]` test: the files defining one of that name}, `file:line` of each
    `#[ignore]` no name could be read for, the names disabled on an issue)."""
    names, unread, disabled = {}, [], set()
    for f in files:
        lines = open(f, encoding="utf-8").read().split("\n")
        for i, line in enumerate(lines):
            if IGNORE.match(line):
                m = next(filter(None, (FN.search(s) for s in lines[i:i + FN_WITHIN])), None)
                if m and not m.group(1).startswith("$"):
                    names.setdefault(m.group(1), set()).add(f)
                    if DISABLED.search(line):
                        disabled.add(m.group(1))
                else:
                    unread.append(f"{f}:{i + 1}")
    return names, unread, disabled


def properties(selected, dirs, local=None):
    """({crate: property test names}, other `#[ignore]` names in those crates, unread `#[ignore]`s).
    A crate reached through dev dependencies only keeps the properties in files reaching them; one
    in `local` (test-only edits: {crate: target dirs}) those in files under those dirs too."""
    local = local or {}
    props, others, unread = {}, set(), []
    for c in sorted(set(selected) | set(local)):
        nested = [d for n, d in dirs.items() if n != c and d.startswith(dirs[c] + "/")]
        files = crate_files(dirs[c], nested)
        names, missed, disabled = ignored_tests(files)
        unread += missed
        if c in selected and not selected[c]:
            keep = None
        else:
            keep = reaching(files, selected[c]) if c in selected else set()
            if keep is not None:
                keep |= {f for f in files if os.path.relpath(f, dirs[c]).split("/", 1)[0] in local.get(c, ())}
        chosen = {n for n, fs in names.items() if SIZE_WORD.search(n) and not n.startswith("repro_") and n not in disabled and (keep is None or not fs.isdisjoint(keep))}
        if chosen:
            props[c] = sorted(chosen)
        others |= set(names) - chosen
    return props, others, unread


def cargo_args(props, others):
    """`cargo test` arguments for the properties. libtest filters match substrings, so an ignored
    test that is not selected and contains a selected name gets its own --skip; a name selected in one
crate runs wherever it is (a skip of it would drop the selected one)."""
    wanted = sorted({t for v in props.values() for t in v})
    pkgs = [a for c in sorted(props) for a in ("-p", c)]
    skips = sorted(o for o in others if o not in wanted and any(w in o for w in wanted))
    filters = ["--ignored", *wanted, "--skip", "repro_"] + [a for o in skips for a in ("--skip", o)]
    return pkgs, filters


def envs(offset):
    known = open("core/base/testenv-known.txt").read().split()
    vs = sorted(v for v in known if v.endswith("_START") or v in XOR_SEEDS)
    return [f"{v}={offset}" for v in vs]


RUNNER = os.path.join(os.path.dirname(os.path.abspath(__file__)), "prop_run.py")


def runner_var():
    """Cargo's runner variable for the host: the properties run under tools/prop_run.py, each test
    in its own process, so the gate measures each one's CPU (its line in the summary's cost table)."""
    host = next(l.split()[1] for l in run("rustc", "-vV").split("\n") if l.startswith("host:"))
    return "CARGO_TARGET_" + re.sub(r"[^A-Z0-9]", "_", host.upper()) + "_RUNNER"


def listed(wanted, cmd):
    """Run `cmd` (a `cargo test ... -- --list` of the built targets); 1 naming each wanted test
    whose name no listed test ends in."""
    r = subprocess.run(cmd, stdout=subprocess.PIPE, text=True)
    if r.returncode:
        print(f"gate: listing the selected tests failed (exit {r.returncode}): {shlex.join(cmd)}")
        return 1
    have = {l[:-len(": test")].rsplit("::", 1)[-1] for l in r.stdout.split("\n") if l.endswith(": test")}
    missing = [w for w in wanted if w not in have]
    for w in missing:
        print(f"gate: selected test {w} is in no built test target (a file the scan reads that no target compiles?): fix the selection, don't skip it")
    print(f"   {len(wanted) - len(missing)} of {len(wanted)} selected tests listed")
    return 1 if missing else 0


def main():
    args = sys.argv[1:]
    if args[:1] == ["--listed"] and "--" in args:
        i = args.index("--")
        return listed(args[1:i], args[i + 1:])
    every = "--all" in args
    base = offset = paths = emit = None
    i = 0
    while i < len(args):
        a = args[i]
        if a == "--all":
            i += 1
        elif a == "--emit":
            emit = args[i + 1]
            i += 2
        elif a == "--base":
            base = args[i + 1]
            i += 2
        elif a == "--offset":
            offset = int(args[i + 1])
            i += 2
        elif a == "--paths":
            paths = args[i + 1:]
            i = len(args)
        else:
            sys.exit(__doc__)
    os.chdir(run("git", "rev-parse", "--show-toplevel").strip())
    given = paths is not None
    quiet, named = {}, None
    if paths is None:
        paths, quiet, named = ([], {}, None) if every else changed(base)
    if offset is None:
        offset = random.randrange(10**12)

    dirs, users, defaults = metadata()
    touched, whole, nothing, local = classify([p for p in paths if p not in quiet], dirs, named is not None)
    nothing.update(quiet)
    if unknown := sorted((named or set()) - set(dirs)):
        whole = whole or f"list lines naming no crate: {', '.join(unknown)}"
    whole = "--all" if every else whole
    selected = dict.fromkeys(dirs) if whole else closure(touched, users)
    # a crate a list's line names: its every test, nothing it reaches
    for c in sorted((named or set()) & set(dirs)):
        selected[c] = None
    local = {} if whole else {c: t for c, t in local.items() if selected.get(c, 0) is not None}
    props, others, unread = properties(selected, dirs, local)
    sim = "osis-sim" in selected
    chosen = set(selected) | set(local)
    # default tests: every target of each chosen crate (a crate reached by a dev edge or test-only
    # edits too: its tests are its default targets, whatever file they sit in); bare `cargo test`
    # when that is every default member
    core_t, gui_t = sorted(chosen & defaults), sorted(chosen - defaults)
    # a core change only checks the GUI packages it reaches; their tests run on a GUI change
    gui_touched = every or any(p.startswith(gate_paths.GUI) for p in paths)
    gui_checked = [] if gui_touched else gui_t
    gui_t = gui_t if gui_touched else []
    fuzz = every or any(p.startswith("core/test/fuzz/") for p in paths) or bool(chosen & fuzz_deps())
    core_pkgs = [] if set(core_t) == defaults else [a for c in core_t for a in ("-p", c)]

    # unlocked builds first, with the same cargo arguments as the runs, so the runs build nothing
    build, checks, cmds = [], [], []
    if core_t:
        build.append(["cargo", "test", "--locked", "--no-fail-fast", *core_pkgs, "--no-run"])
        cmds.append(("default-tests", ["python3", "tools/targets.py", "--watch", "cargo", "test", "--locked", "--no-fail-fast", *core_pkgs]))
    if props:
        pkgs, filters = cargo_args(props, others)
        build.append(["cargo", "test", "--locked", *pkgs, "--tests", "--no-run"])
        wanted = sorted({t for v in props.values() for t in v})
        checks.append(["python3", "tools/test_select.py", "--listed", *wanted, "--", "cargo", "test", "--locked", "--quiet", *pkgs, "--tests", "--", "--list", *filters])
        cmds.append(("gate.properties", ["env", *envs(offset), f"{runner_var()}={RUNNER}", "python3", "tools/targets.py", "cargo", "test", "--locked", "--no-fail-fast", *pkgs, "--tests", "--", *filters]))
    if sim:
        build.append(["cargo", "build", "--locked", "--bin", "sim-sweep"])
        cmds.append(("gate.sim", ["cargo", "run", "--locked", "--bin", "sim-sweep", "--", "--seeds", str(SIM_SEEDS), "--from", str(offset)]))
    if emit:
        with open(emit, "a") as f:
            f.writelines([f"build {shlex.join(b)}\n" for b in build] + [f"check {shlex.join(c)}\n" for c in checks] + [f"run {n} {shlex.join(c)}\n" for n, c in cmds]
                         + ([f"gui {shlex.join(a for c in gui_t for a in ('-p', c))}\n"] if gui_t else [])
                         + ([f"guicheck {shlex.join(a for c in gui_checked for a in ('-p', c))}\n"] if gui_checked else [])
                         + (["fuzz\n"] if fuzz else []))

    print(f"paths: {'every crate (--all)' if every else len(paths)}")
    for p, why in sorted(nothing.items()):
        print(f"  selects nothing: {p} ({why})")
    if named:
        print(f"crates named by changed list lines (every test of each, nothing it reaches): {', '.join(sorted(named))}")
    print(f"crates touched: {', '.join(sorted(touched | set(local))) or 'none'}{f' (every crate: {whole})' if whole and not every else ''}")
    # more than half: the graph says so, and trimming it by hand would hide a real dependent
    note = " (nearly everything: expected for a crate this far down the graph)" if not whole and len(chosen) * 2 > len(dirs) else ""
    print(f"crates selected: {len(chosen)} of {len(dirs)}{note}: {', '.join(sorted(chosen)) or 'none'}")
    for c, via in sorted(selected.items()):
        if via:
            print(f"  {c} through dev dependencies only: the properties in files reaching {', '.join(sorted(via))}")
    for c, t in sorted(local.items()):
        print(f"  {c}: test-only edits: the properties under its {' and '.join(f'{x}/' for x in sorted(t))} (its dependents never link them)")
    print(f"default tests: {', '.join(core_t) or 'none'}")
    print(f"GUI tests: {', '.join(gui_t) or 'none'}")
    if gui_checked:
        print(f"GUI checked only (no libs/kit/ or app/ path): {', '.join(gui_checked)}")
    print(f"fuzz check: {'yes' if fuzz else 'no'}")
    count = sum(len(v) for v in props.values())
    print(f"property tests: {count}")
    for c, names in props.items():
        print(f"  {c}: {' '.join(names)}")
    for u in unread:
        print(f"  not read: {u} (an #[ignore] with no named fn, so not selected: check it by hand)")
    print(f"sim: {'every scenario, ' + str(SIM_SEEDS) + ' seeds from ' + str(offset) if sim else 'none'}")
    if cmds:
        # --paths takes the rest of the line, so it goes last
        how = ["--all"] if every else ["--paths", *paths] if given else ["--base", base] if base else []
        print(f"offset: {offset} (replay this selection: {shlex.join(['tools/test_select.py', '--offset', str(offset), *how])})")
    if not cmds and not gui_t and not gui_checked and not fuzz:
        print("nothing to run")
        return 0
    print("commands (tools/gate.sh builds and checks, then runs these in its hold of the heavy lock):")
    for c in build + checks + [c for _, c in cmds]:
        print("  " + shlex.join(c))
    return 0


if __name__ == "__main__":
    sys.exit(main())
