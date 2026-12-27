#!/usr/bin/env python3
"""Tests tools/test_select.py on a fabricated workspace in a throwaway repo. Exit 1 on a mismatch."""
import contextlib, functools, io, os, shutil, subprocess, sys, tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_select

# base <- mid <- top <- app (the GUI: no default member); model is linked by mid's tests alone; fuzz
# targets use base
CRATES = {
    "core/base": ("osis-base", ""),
    "core/mid": ("osis-mid", 'osis-base = { path = "../base" }\n[dev-dependencies]\nmodel = { path = "../test/model" }\n'),
    "core/top": ("osis-top", 'osis-mid = { path = "../mid" }\n'),
    "core/test/model": ("model", ""),
    "app": ("osis-app", 'osis-top = { path = "../core/top" }\n'),
}
PROP = '#[test]\n#[ignore = "{}"]\nfn {}() {{}}\n'
fails = 0


def check(name, got, want):
    global fails
    if got != want:
        print(f"FAIL {name}: got {got!r}, want {want!r}")
        fails = 1


def write(path, text):
    os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
    with open(path, "w") as f:
        f.write(text)


def emitted(*paths):
    """The lines a gate gets for these paths (--all for none)."""
    if os.path.exists("out"):
        os.remove("out")
    with contextlib.redirect_stdout(io.StringIO()):
        test_select.main(["--emit", "out", "--offset", "7", *(["--paths", *paths] if paths else ["--all"])])
    return open("out").read().splitlines()


def crates(*paths):
    dirs, users, _ = test_select.metadata()
    return " ".join(sorted(test_select.select(paths, dirs, users)[0]))


def steps(*paths):
    return " ".join(k for k, v in test_select.steps(paths).items() if v)


top = tempfile.mkdtemp()
os.chdir(top)
write("Cargo.toml", f'[workspace]\nresolver = "2"\nmembers = [{", ".join(repr(p) for p in CRATES)}]\ndefault-members = [{", ".join(repr(p) for p in CRATES if p != "app")}]\n')
for path, (name, deps) in CRATES.items():
    write(f"{path}/Cargo.toml", f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\n{deps}')
    write(f"{path}/src/lib.rs", "")
write("core/mid/src/lib.rs", PROP.format("property", "mid_plain") + PROP.format("by hand", "mid_plain_by_hand") + PROP.format("issues/x.md", "off_large")
      + PROP.format("x", "repro_big_large"))
write("core/mid/tests/it/shared.rs", "")
write("core/top/tests/it/main.rs", '#[path = "../../../mid/tests/it/shared.rs"]\nmod shared;\n')
write("core/base/testenv-known.txt", "OSIS_SYNC_START\nOSIS_SYNC_SEEDS\nOSIS_CRDT_SEED\n")
write("core/test/fuzz/Cargo.toml", '[dependencies]\nosis-base = { path = "../../base" }\n')
subprocess.run("cargo metadata --format-version 1; git init -q -b main; git add -A; git -c user.name=t -c user.email=t commit -qm init", shell=True, check=True, capture_output=True)
test_select.metadata = functools.cache(test_select.metadata)

for name, paths, want in (
        ("a crate and its dependents", ["core/mid/src/lib.rs"], "osis-app osis-mid osis-top"),
        ("a crate only tests link", ["core/test/model/src/lib.rs"], "model osis-mid"),
        ("test code", ["core/mid/tests/it/a.rs", "core/base/src/x/tests_y.rs", "core/base/src/tests/z.rs"], "osis-base osis-mid"),
        ("test code another crate mounts", ["core/mid/tests/it/shared.rs"], "osis-app osis-mid osis-top"),
        ("read by no test", ["notes/a.md", "tools/policy.py", "core/test/tla/x.tla", "core/base/testenv-known.txt"], ""),
        ("a runner", ["tools/gate.sh"], "model osis-app osis-base osis-mid osis-top"),
        ("outside every crate", ["schema/core.osis"], "model osis-app osis-base osis-mid osis-top")):
    check(name, crates(*paths), want)

for paths, want in ((["notes/a.md"], ""), (["tools/policy.py"], "tooling"), (["tools/gate.sh"], "core tooling"), (["app/a.rs", "notes/a.md"], "gui"),
                    (["core/osis/a.rs"], "core"), (["libs/kit/Cargo.toml"], "gui unify"), (["Cargo.lock"], "core unify"), (["core/test/fuzz/a.rs"], "core"),
                    (["core/osis/a.rs", "libs/kit/a.rs"], "core gui"), (["core/x/NotCargo.toml"], "core"), (["weird.txt"], "core")):
    check(f"steps of {paths}", steps(*paths), want)

got = emitted("core/mid/src/lib.rs")
check("lines", [l.split()[0] for l in got], ["build", "build", "run", "run", "guicheck"])
check("default tests", got[2], "run default-tests python3 tools/targets.py --watch cargo test --locked --no-fail-fast -p osis-mid -p osis-top")
check("properties", (got[3].startswith("run gate.properties env OSIS_CRDT_SEED=7 OSIS_SYNC_START=7 CARGO_TARGET_"), got[3].split(" cargo ")[1]),
      (True, "test --locked --no-fail-fast -p osis-mid --tests -- --ignored mid_plain --skip repro_ --skip mid_plain_by_hand"))
check("a GUI path", emitted("app/src/lib.rs"), ["gui -p osis-app"])
check("nothing", emitted("notes/a.md"), [])
got = emitted()
check("--all", (got[0], got[-2:]), ("build cargo test --locked --no-fail-fast --no-run", ["gui -p osis-app", "fuzz"]))

write("core/top/new.rs", "")
subprocess.run(["git", "mv", "core/mid/src/lib.rs", "app/moved.rs"], check=True)
check("a diff", test_select.changed("HEAD"), ["app/moved.rs", "core/mid/src/lib.rs", "core/top/new.rs", "out"])

os.chdir("/")
shutil.rmtree(top)
print(f"test_select: {'FAILED' if fails else 'ok'}")
sys.exit(fails)
