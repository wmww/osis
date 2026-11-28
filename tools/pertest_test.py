#!/usr/bin/env python3
"""Tests tools/pertest.py's selection: which packages a MATCH builds (`-p` only when every MATCH
starts with a package name), which tests it keeps (a package-named MATCH that package alone), and
`--bin`'s package (the one whose target its file name names, MATCH's when several). Exit 1 on a
mismatch."""
import importlib.machinery, importlib.util, os, sys

sys.dont_write_bytecode = True
loader = importlib.machinery.SourceFileLoader("pertest", os.path.join(os.path.dirname(os.path.abspath(__file__)), "pertest.py"))
pt = importlib.util.module_from_spec(importlib.util.spec_from_loader("pertest", loader))
loader.exec_module(pt)
fail = 0


def check(what, got, want):
    global fail
    if got != want:
        print(f"FAIL {what}: got {got!r}, want {want!r}")
        fail = 1


pkgs = {"osis": ("/w/core/osis", {"it", "osis"}), "osis-engine": ("/w/core/engine", {"it", "osis_engine"}),
        "osis-base": ("/w/core/base", {"osis_base", "cbor"})}
check("no MATCH builds all", pt.named([], pkgs), None)
check("package MATCHes build those", pt.named(["osis-engine it", "osis"], pkgs), ["osis", "osis-engine"])
check("a test-name MATCH builds all", pt.named(["osis-engine", "read::"], pkgs), None)
check("osis is not osis-*", pt.keep("osis-engine it", "a::b", ["osis"], pkgs), False)
check("osis keeps osis", pt.keep("osis it", "a::b", ["osis"], pkgs), True)
check("package and target", [pt.keep(l, "a::b", ["osis-engine it"], pkgs) for l in ("osis-engine it", "osis-engine osis_engine")], [True, False])
check("a target word is that target alone", pt.keep("osis-engine osis_engine", "commit::x", ["osis-engine it"], pkgs), False)
check("package, target and test substring", [pt.keep("osis-engine it", t, ["osis-engine it read::"], pkgs) for t in ("read::x", "write::x")], [True, False])
check("package and test substring", pt.keep("osis-engine it", "read::x", ["osis-engine read::"], pkgs), True)
check("plain substring", pt.keep("osis-base cbor", "read::x", ["read::"], pkgs), True)
pt.listed_tests = lambda exe, cwd, label, env: [(exe, cwd, label, "t")]
check("--bin: unique target", pt.given_tests(["/b/cbor-abc"], [], pkgs, {}), [("/b/cbor-abc", "/w/core/base", "osis-base cbor", "t")])
check("--bin: target in several, MATCH's", pt.given_tests(["/b/it-abc"], ["osis-engine"], pkgs, {})[0][1:3], ("/w/core/engine", "osis-engine it"))
try:
    pt.given_tests(["/b/it-abc"], [], pkgs, {})
    check("--bin: ambiguous refused", "ran", "exit")
except SystemExit as e:
    check("--bin: ambiguous refused", "name its package" in str(e), True)
sys.exit(fail)
