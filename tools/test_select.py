#!/usr/bin/env python3
"""What a gate runs for a branch, from the paths it changed (notes/gate.md, The selection).

  tools/test_select.py [--base REV | --all | --paths PATH...] [--offset N] [--emit FILE]
      print the selection and its commands; --emit: also append them to FILE for tools/gate.sh, as
      `build CMD`, `run STAGE CMD`, `gui PKGS`, `guicheck PKGS` and `fuzz` lines
  tools/test_select.py --steps BASE
      print the gate's steps as `core= gui= unify= tooling=`, each 1 or empty

The default base is the merge base with the trunk (tools/claim) as last fetched.
A selected crate runs its default tests and its properties at small size: a property is an
`#[ignore]` test whose name ends in a size word (SIZE_WORD), unless it is disabled on an issue. A GUI
package runs its tests only on a GUI path or --all; else it is only checked (`guicheck`), so a core
change that breaks it still fails. One random offset per run starts every seed range, so a gate
samples seeds no earlier one ran."""
import json, os, random, re, shlex, subprocess, sys

sys.dont_write_bytecode = True
SIZE_WORD = re.compile(r"_(large|plain|exhaustive)$")
IGNORE = re.compile(r"^(?!\s*//).*#\[(ignore\b|cfg_attr\(.*\bignore\b)")
DISABLED = re.compile(r'#\[ignore\s*=\s*"[^"]*\bissues/')
FN = re.compile(r"^(?!\s*//).*?\bfn\s+(\w+)")
# How far past `#[ignore]` the test's `fn` can be: only other attributes and comments sit between.
FN_WITHIN = 10
# Variables that shift a harness's seeds without choosing one: every `_START`, and these.
XOR_SEEDS = ("OSIS_CRDT_SEED", "OSIS_PERM_SEED")
GUI = ("libs/kit/", "app/")
UNIFY = re.compile(r"(.*/)?Cargo\.toml|Cargo\.lock|\.cargo/.*")
FUZZ = "core/test/fuzz/"
# The files a gate's test stages run: a change to one is tried on every crate.
RUNNERS = tuple("tools/" + f for f in ("gate.sh", "test_select.py", "targets.py", "test_watch.py", "prop_run.py", "gate_failures.py", "heavy"))
# What no test reads; any other path outside the crates selects every crate. The list of harness
# variables is held to the sources by tools/policy.py.
UNREAD = ("notes/", "spec/", "issues/", "docs/", "vision/", "core/test/tla/", FUZZ, "clippy.toml", "deny.toml", "tools/",
          "README.md", "AGENTS.md", "CLAUDE.md", "LICENSE", ".gitignore", ".gitattributes", ".claude/", "core/base/testenv-known.txt")
# Code only its own crate's tests compile: no dependent links it.
TEST_FILE = re.compile(r"(^|/)tests/|/src/(.*/)?tests(_\w+)?\.rs$")


def run(*cmd):
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


def trunk():
    """origin's branch that work lands on (tools/claim)."""
    return subprocess.run(["git", "config", "osis.trunk"], capture_output=True, text=True).stdout.strip() or "main"


def changed(base):
    """The paths changed from `base` to the working tree, untracked files and both names of a rename
    included."""
    out = run("git", "diff", "--no-renames", "--name-only", "-z", base, "--") + run("git", "ls-files", "--others", "--exclude-standard", "-z")
    return sorted(p for p in out.split("\0") if p)


def unread(p):
    return p.startswith(UNREAD) and p not in RUNNERS


def steps(paths):
    """The gate's steps: core (builds, lints, core's tests), gui, unify (the feature check), tooling
    (the tools' own tests)."""
    rest = [p for p in paths if not p.startswith(GUI)]
    return dict(core=any(not unread(p) or p.startswith(FUZZ) for p in rest) or not paths, gui=len(rest) < len(paths),
                unify=any(UNIFY.fullmatch(p) for p in paths), tooling=any(p.startswith(("tools/", "core/test/tla/run.sh")) for p in paths))


def metadata():
    """The workspace: {name: dir}, {name: [(dependent, whether only its tests link it)]}, the default
    members' names."""
    m = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked"))
    names = {p["id"]: p["name"] for p in m["packages"] if p["id"] in m["workspace_members"]}
    dirs = {p["name"]: os.path.relpath(os.path.dirname(p["manifest_path"]), m["workspace_root"]) for p in m["packages"] if p["id"] in names}
    users = {n: [] for n in dirs}
    for node in m["resolve"]["nodes"]:
        for d in node["deps"] if node["id"] in names else ():
            if d["pkg"] in names:
                users[names[d["pkg"]]].append((names[node["id"]], all(k["kind"] == "dev" or k.get("target") == "cfg(fuzzing)" for k in d["dep_kinds"])))
    return dirs, users, {names[i] for i in m["workspace_default_members"]}


def mounted(path):
    """Whether a source mounts or reads `path` by its file's name (`#[path]`, `include_str!`): then
    other crates may compile it."""
    r = subprocess.run(["git", "grep", "-qE", r'(#\[path|include(_str|_bytes)?!).*[/"]' + re.escape(os.path.basename(path)) + '"', "--", "*.rs"])
    return r.returncode == 0


def select(paths, dirs, users):
    """(the crates to test, why every crate is, or None): each crate a path is in, and unless the path
    is test code its dependents, a crate whose tests alone link one ending the walk there."""
    chosen, todo = set(), []
    for p in paths:
        if unread(p):
            continue
        c = max((n for n, d in dirs.items() if p.startswith(d + "/")), key=lambda n: len(dirs[n]), default=None)
        if c is None:
            return set(dirs), p
        chosen.add(c)
        if not TEST_FILE.search(p) or mounted(p):
            todo.append(c)
    carried = set(todo)
    while todo:
        for user, dev in users[todo.pop()]:
            chosen.add(user)
            if not dev and user not in carried:
                carried.add(user)
                todo.append(user)
    return chosen, None


def properties(crates, dirs):
    """({crate: its properties}, every other `#[ignore]` test's name in those crates)."""
    props, others = {}, set()
    for c in sorted(crates):
        nested = tuple(d + "/" for d in dirs.values() if d.startswith(dirs[c] + "/"))
        for f in run("git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", dirs[c]).split("\0"):
            if not f.endswith(".rs") or f.startswith(nested) or not os.path.exists(f):
                continue
            lines = open(f, encoding="utf-8").read().split("\n")
            for i, line in enumerate(lines):
                m = IGNORE.match(line) and next(filter(None, map(FN.search, lines[i:i + FN_WITHIN])), None)
                if m and SIZE_WORD.search(m[1]) and not m[1].startswith("repro_") and not DISABLED.search(line):
                    props.setdefault(c, set()).add(m[1])
                elif m:
                    others.add(m[1])
    return {c: sorted(v) for c, v in props.items()}, others


def runner_var():
    """Cargo's runner variable for this host."""
    host = next(l.split()[1] for l in run("rustc", "-vV").split("\n") if l.startswith("host:"))
    return "CARGO_TARGET_" + re.sub(r"[^A-Z0-9]", "_", host.upper()) + "_RUNNER"


def commands(core, props, others, offset):
    """([build command], [(stage, command)]): the builds take the runs' own arguments, so the runs build
    nothing."""
    build, cmds = [], []
    if core is not None:
        test = ["cargo", "test", "--locked", "--no-fail-fast", *(a for c in core for a in ("-p", c))]
        build.append([*test, "--no-run"])
        cmds.append(("default-tests", ["python3", "tools/targets.py", "--watch", *test]))
    if props:
        pkgs = [a for c in props for a in ("-p", c)]
        wanted = sorted({t for v in props.values() for t in v})
        # libtest's filters match substrings: an ignored test holding a wanted name is skipped by its own
        skips = ["repro_", *sorted(o for o in others if o not in wanted and any(w in o for w in wanted))]
        known = open("core/base/testenv-known.txt").read().split()
        env = [f"{v}={offset}" for v in sorted(known) if v.endswith("_START") or v in XOR_SEEDS]
        build.append(["cargo", "test", "--locked", *pkgs, "--tests", "--no-run"])
        cmds.append(("gate.properties", ["env", *env, f"{runner_var()}={os.path.join(os.path.dirname(os.path.abspath(__file__)), 'prop_run.py')}",
                                         "python3", "tools/targets.py", "cargo", "test", "--locked", "--no-fail-fast", *pkgs, "--tests", "--",
                                         "--ignored", *wanted, *(a for s in skips for a in ("--skip", s))]))
    return build, cmds


def main(args):
    os.chdir(run("git", "rev-parse", "--show-toplevel").strip())
    if args[:1] == ["--steps"] and len(args) == 2:
        for k, v in steps(changed(args[1])).items():
            print(f"{k}={'1' if v else ''}")
        return
    every, base, offset, paths, emit = False, None, random.randrange(10**12), None, None
    given = list(args)
    while args:
        a, args = args[0], args[1:]
        if a == "--all":
            every = True
        elif a == "--paths":
            paths, args = args, []
        elif a in ("--base", "--offset", "--emit") and args:
            v, args = args[0], args[1:]
            base, offset, emit = v if a == "--base" else base, int(v) if a == "--offset" else offset, v if a == "--emit" else emit
        else:
            sys.exit(__doc__)
    if paths is None:
        paths = [] if every else changed(base or run("git", "merge-base", "HEAD", "refs/remotes/origin/" + trunk()).strip())
    dirs, users, defaults = metadata()
    chosen, whole = (set(dirs), "--all") if every else select(paths, dirs, users)
    gui_touched = every or any(p.startswith(GUI) for p in paths)
    gui = sorted(chosen - defaults)
    fuzz_deps = re.findall(r"^([\w-]+)\s*=\s*\{[^}]*\bpath\s*=", open(FUZZ + "Cargo.toml").read(), re.M) if os.path.exists(FUZZ + "Cargo.toml") else []
    fuzz = any(p.startswith(FUZZ) for p in paths) or bool(chosen & set(fuzz_deps))
    props, others = properties(chosen, dirs)
    core = chosen & defaults
    build, cmds = commands(None if not core else [] if core == defaults else sorted(core), props, others, offset)
    pkgs = " ".join(f"-p {c}" for c in gui)
    lines = [f"build {shlex.join(b)}" for b in build] + [f"run {n} {shlex.join(c)}" for n, c in cmds]
    lines += [f"{'gui' if gui_touched else 'guicheck'} {pkgs}"] if gui else []
    lines += ["fuzz"] if fuzz else []
    if emit:
        with open(emit, "a") as f:
            f.writelines(l + "\n" for l in lines)
    print(f"crates selected: {len(chosen)} of {len(dirs)}{f' (every crate: {whole})' if whole else ''}: {', '.join(sorted(chosen)) or 'none'}")
    for c, names in props.items():
        print(f"properties of {c}: {' '.join(names)}")
    print(f"offset {offset}{'' if '--offset' in given else f' (repeat with --offset {offset})'}")
    print("\n".join(lines) or "nothing to run")


if __name__ == "__main__":
    main(sys.argv[1:])
