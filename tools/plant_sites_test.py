#!/usr/bin/env python3
"""Tests tools/plant_sites.py: each kind of site on a small file, none in comments, literals or
test items. Exit 1 on a mismatch."""
import json, os, subprocess, sys, tempfile

GEN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "plant_sites.py")
SRC = '''// a < b in a comment
fn f(a: u32, b: u32, c: bool) -> u32 {
    if a < b && c {
        return a.min(b) + 1;
    }
    let s = "x == y";
    if a == b || c {
        b - 1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    fn t() { if 1 < 2 {} }
}
'''
WANT = [
    ["3", "a < b", "a <= b", "cmp"], ["3", "a < b && c", "false", "if"], ["3", "c", "true", "clause"], ["3", "a < b", "true", "clause"],
    ["4", "a.min(b)", "a.max(b)", "minmax"], ["4", "a.min(b) + 1", "a.min(b)", "pm1"],
    ["7", "a == b", "a != b", "cmp"], ["7", "a == b || c", "false", "if"], ["7", "c", "false", "clause"], ["7", "a == b", "false", "clause"],
    ["8", "b - 1", "b", "pm1"],
]
with tempfile.TemporaryDirectory(prefix="plant-sites-test-") as d:
    src = os.path.join(d, "x.rs")
    with open(src, "w") as f:
        f.write(SRC)
    got = json.loads(subprocess.run([sys.executable, GEN, src], capture_output=True, text=True, check=True).stdout)
    want = [[f"{src}:{n}", *rest] for n, *rest in WANT]
ok = got == want
if not ok:
    print("FAIL sites:\n  got  " + "\n       ".join(map(json.dumps, got)) + "\n  want " + "\n       ".join(map(json.dumps, want)))
print(f"plant_sites: {'ok' if ok else 'FAILED'}")
sys.exit(0 if ok else 1)
