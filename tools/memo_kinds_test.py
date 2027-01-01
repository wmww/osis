#!/usr/bin/env python3
"""Tests tools/memo_kinds.py on a made-up run. Exit 1 on a mismatch."""
import os, subprocess, sys, tempfile

tool = os.path.join(os.path.dirname(os.path.abspath(__file__)), "memo_kinds.py")
root = os.path.dirname(os.path.dirname(tool))
ENGINE, SYNC = "core/engine/src/engine/mod.rs", "core/sync/src/life.rs"


def run(files):
    with tempfile.TemporaryDirectory() as d:
        for crate, lines in files.items():
            with open(os.path.join(d, crate), "w") as f:
                f.writelines("\t".join(l) + "\n" for l in lines)
        r = subprocess.run([sys.executable, tool, d], cwd=root, stdout=subprocess.PIPE, text=True)
        return r.returncode, r.stdout


met = [("computed", "a", ENGINE), ("compared", "a", ENGINE), ("computed", "test x", ENGINE)]
ok = run({"osis-engine": met, "osis-sync": [("computed", "a", ENGINE), ("computed", "b", SYNC), ("compared", "b", SYNC)]})
bad = run({"osis-engine": met + [("computed", "new", ENGINE)]})
if ok[0] != 0 or bad[0] != 1 or f"no test of osis-engine compares `new` ({ENGINE})" not in bad[1]:
    sys.exit(f"memo_kinds_test: {ok} {bad}")
