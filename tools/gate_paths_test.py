#!/usr/bin/env python3
"""Tests tools/gate_paths.py's comments-only judgment: whole-line comments on fabricated sources, and
two real commits (sync-spec's pointer sweep, whose 14 string lines fail it, and a comments-only one).
The path selection itself: tools/gate_select_test.sh. Exit 1 on a mismatch."""
import os, subprocess, sys, tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gate_paths as g

fail = n = 0


def check(name, got, want):
    global fail, n
    n += 1
    if got != want:
        print(f"FAIL {name}: got {got!r}, want {want!r}")
        fail = 1


SRC = r'''fn a<'l>(x: &'l str) {
    // plain
    let s = "x
// in a string
";
    let r = r#"
// in a raw string "
"#;
    /* block /* nested */
// in a block
    */
    let c = '"'; // trailing
    // after a char literal holding a quote
    let e = '\'';
    // after an escaped quote
    let b = br##"
// in a byte raw string
"##;
    m! {
        /// doc in a macro call
        // plain in a macro call
    }
}
/// doc
//! inner doc
//// plain, four slashes
/** block doc */
macro_rules! f {
    () => {
        /// doc in a macro definition
    };
}
'''
lines = g.comment_lines(SRC)
check("whole-line comments", sorted(lines), [2, 13, 15, 20, 21, 24, 25, 26, 30])
check("doc kinds", [n for n in sorted(lines) if g.is_doc(lines[n])], [20, 24, 25, 30])
macro = g.macro_lines(SRC)
check("doc comments inside macros", [n for n in (20, 24, 25, 30) if n in macro], [20, 30])
for text, want in [("x = foo!", True), ("foo! ", True), ("macro_rules! f ", True), ("#!", False), ("a !=", False),
                   ("x = !", False), ("fn f", False), ("if !", True)]:
    check(f"macro_before {text!r}", g.macro_before(text), want)

# sync-spec's pointer sweep: 14 changed lines are strings (an error message, vector headers); a doc
# comment inside a macro call and a comment in a source a test parses fall through too
bad, _ = g.rs_verdict("d8b89848d^", "d8b89848d", [p for p in g.changed("d8b89848d^", "d8b89848d") if p.endswith(".rs")])
strings = [b for b in bad if "doc comment inside a macro" not in b and "read as text" not in b]
check("d8b89848d string lines", len(strings), 14)
check("d8b89848d strings named", all('"' in b for b in strings), True)
check("d8b89848d docs in a macro", len([b for b in bad if "doc comment inside a macro" in b]), 2)
check("d8b89848d", g.classify("d8b89848d^", "d8b89848d")["core"], "1")
check("6050ae05f", g.classify("6050ae05f^", "6050ae05f"), dict(core="comments", gui="", unify="", doc="", tooling=""))

# doc comments: a crate's doctests, unless a proc macro may read them or no crate owns the file;
# none for a crate whose library has `doctest = false` (osis-engine)
check("doc crates", g.doc_crates(["core/base/src/ids.rs", "core/engine/src/lib.rs"]), (["osis-base"], []))
crates, why = g.doc_crates(["cli/src/args.rs", "core/test/fuzz/x.rs"])
check("doc in a clap crate, doc outside the workspace", (crates, [w.split(":")[0] for w in why]), ([], ["cli/src/args.rs", "core/test/fuzz/x.rs"]))

# a source a test reads as text: its comments are what the test parses
reader = ['core/proto/src/msg/tests.rs:69:    let src = include_str!("../msg.rs");']
check("source read as text", [w.split(":")[0] for w in g.sources_read(["core/proto/src/msg.rs", "core/proto/src/lib.rs"], reader)], ["core/proto/src/msg.rs"])


def verdict(old, change):
    """Whether a.rs from `old(path)` to `change(path)` falls through, in a scratch repository."""
    home = os.getcwd()
    with tempfile.TemporaryDirectory() as d:
        os.chdir(d)
        try:
            git = lambda *a: subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a], check=True, capture_output=True)
            git("init", "-q")
            old("a.rs")
            git("add", "-A"); git("commit", "-qm", "a")
            if os.path.lexists("a.rs"):
                os.remove("a.rs")
            change("a.rs")
            git("add", "-A"); git("commit", "-qm", "b")
            try:
                return g.rs_verdict("HEAD^", "HEAD", ["a.rs"])[0] != []
            except RuntimeError:
                return True
        finally:
            os.chdir(home)


def write(b):
    def f(p):
        with open(p, "wb") as h:
            h.write(b)
    return f


def link(t):
    return lambda p: os.symlink(t, p)


check("plain comment added", verdict(write(b"fn f() {}\n"), write(b"// x\nfn f() {}\n")), False)
# git takes a file with a NUL byte for binary: its diff has no hunk unless --text
check("code change in a file git takes for binary", verdict(write(b'const S: &str = "\0";\nfn f() {}\n'), write(b'const S: &str = "\0";\nfn g() {}\n')), True)
# a symlink's blob is its target: `//...` reads as a comment
check("symlink retargeted", verdict(link("//x.rs"), link("//y.rs")), True)
check("file made a symlink", verdict(write(b"// x\n"), link("//y.rs")), True)



def quiet(old, new):
    """Whether a.toml from `old` to `new` is left out (comments or blank lines only), in a scratch repository."""
    home = os.getcwd()
    with tempfile.TemporaryDirectory() as d:
        os.chdir(d)
        try:
            git = lambda *a: subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a], check=True, capture_output=True)
            git("init", "-q")
            for i, text in enumerate((old, new)):
                if text is None:
                    if os.path.exists("a.toml"):
                        os.remove("a.toml")
                else:
                    write(text.encode())("a.toml")
                git("add", "-A"); git("commit", "-qm", str(i), "--allow-empty")
            return g.toml_quiet("HEAD^", "HEAD", ["a.toml"]) == ["a.toml"]
        finally:
            os.chdir(home)


M = '[package]\nname = "x"\n'
check("toml comment added", quiet(M, M + "# x\n\n  # y\n"), True)
check("toml comment changed", quiet(M + "# x\n", M + "#y\n"), True)
check("toml line changed", quiet(M, M.replace('"x"', '"y"')), False)
check("toml trailing comment on a key", quiet(M, M.replace('"x"', '"x" # c')), False)
check("toml comment in a multi-line string", quiet('a = """\nq\n"""\n', 'a = """\n# q\nq\n"""\n'), False)
check("toml added", quiet(None, "# x\n"), False)
# the runners: gate.sh and what its code reaches, by import or path (not comments, docstrings or
# messages, not through policy.py); each selects every crate
with tempfile.TemporaryDirectory() as d:
    files = {
        "gate.sh": 'python3 "$tools/a.py"\n# tools/c.sh\npython3 tools/policy.py\n',
        "a.py": '"""Runs e.sh."""\nimport b\nimport os, subprocess\nsubprocess.run([os.path.join(HERE, "d")])\nprint("tools/f.sh fails")\n',
        "b.py": "x = 1\n", "d": '#!/bin/sh\ncc "$(dirname "$0")/g.c"\n', "g.c": "tools/h.py\n",
        "policy.py": "import h\n", "h.py": "", "c.sh": "", "e.sh": "", "f.sh": "", "known_failures.txt": "",
    }
    for f, text in files.items():
        with open(os.path.join(d, f), "w") as o:
            o.write(text)
    real, g.TOOLS = g.TOOLS, d
    g.runners.cache_clear()
    check("runners found", sorted(g.runners()), [f"tools/{f}" for f in ("a.py", "b.py", "d", "g.c", "gate.sh")])
    g.TOOLS = real
    g.runners.cache_clear()
# the tree's: files the test stages run, each named in a different way
check("the tree's runners", {"tools/prop_run.py", "tools/test_watch.py", "tools/test_count.sh", "tools/icount.c", "tools/bin-at"} - g.runners(), set())
check("not a runner", [p for p in ("tools/policy.py", "tools/land", "tools/known_failures.txt", "tools/heavy_test.py") if g.runner(p)], [])
print(f"gate paths: {n} cases, {'FAILED' if fail else 'ok'}")
sys.exit(fail)
