#!/usr/bin/env python3
"""Counts the public surface of the `osis` crate by its sources: functions, public fields, enum cases, exported names.
Run as `tools/api_count.py [--list] [CRATE_DIR]`. What is doc-hidden (`internals`, `generated`) is left out."""
import pathlib, re, sys

args = [a for a in sys.argv[1:] if not a.startswith("--")]
src = pathlib.Path(args[0]) / "src" if args else pathlib.Path(__file__).resolve().parent.parent / "core/osis/src"
names = []
for many, one in re.findall(r"^pub use [\w:]+::(?:\{([^}]*)\}|(\w+));", (src / "lib.rs").read_text(), re.M):
    names += [n.strip() for n in (many or one).split(",") if n.strip()]
fns, fields, cases = [], [], []
for f in sorted(src.glob("*.rs")):
    if f.name in {"internals.rs", "manual_net.rs", "lib.rs"}:
        continue
    text = re.sub(r"^\s*//.*\n", "", f.read_text(), flags=re.M)
    for of, body in re.findall(r"^impl(?:<[^{]*?>)? (?:\w+::)*(\w+)[^{]*\{\n(.*?)^\}", text, re.M | re.S):
        for head, name in re.findall(r"((?:^    #\[.*\]\n)*)^    pub (?:const |async )*fn (\w+)", body, re.M):
            if of in names and "doc(hidden)" not in head:
                fns.append(f"{of}::{name}")
    for kind, name, body in re.findall(r"^pub (struct|enum) (\w+)[^{;(]*\{(.*?)^\}", text, re.M | re.S):
        if name in names:
            out, item = (fields, r"^    pub (\w+):") if kind == "struct" else (cases, r"^    ([A-Z]\w*)")
            out += [f"{name}.{x}" for x in re.findall(item, body, re.M)]
for what, items in [("functions", fns), ("public fields", fields), ("enum cases", cases), ("exported names", names)]:
    print(f"{len(items):4} {what}")
    if "--list" in sys.argv:
        print("     " + ", ".join(items))
