#!/usr/bin/env python3
"""Held beside (review keys-attack; spec/commits.md §2 Basis).

One thing. GD grants D read. E: B removes C. RB: A removes B, its list not naming E, so E falls. R2: Z,
who held E, removes D; R2 applies, and rests on E. K9: A, holding all of it, rotates without D.
A node takes a role commit once it holds what the commit names, in any order, and may re-seal at any
moment: a reader it holds a grant of and no removal of, lacking a box at K9, is boxed there.

Rules: `basis` (K9 names RB alone: its basis may not reach R2), `reaches` (the basis names every applied
commit, R2 too), `beside` (K9 names RB, and R2 beside its basis; rests-on reads the basis alone).
  NoReseal: no node boxes D at K9, whose writer held D's removal.
  Counts:   K9 counts (it rests on no end that fell).
Run: python3 held_beside.py   (basis fails NoReseal, reaches fails Counts, beside passes)
"""
import sys

BASIS = {"GD": [], "E": ["GD"], "RB": ["GD"], "R2": ["E"]}
FELL = {"E"}


def run(rule):
    names = dict(BASIS)
    names["K9"] = {"basis": ["RB"], "reaches": ["RB", "R2"], "beside": ["RB", "R2"]}[rule]
    rests = dict(BASIS)
    rests["K9"] = ["RB", "R2"] if rule == "reaches" else ["RB"]
    def closure(c, by):
        out, go = set(), [c]
        while go:
            x = go.pop()
            if x not in out:
                out.add(x)
                go += by[x]
        return out
    if closure("K9", rests) & FELL:
        return f"{rule:8} FAILS Counts: K9 rests on {sorted(closure('K9', rests) & FELL)}"
    seen, todo = {frozenset()}, [frozenset()]
    while todo:
        held = todo.pop()
        if {"K9", "GD"} <= held and "R2" not in held:
            return f"{rule:8} FAILS NoReseal: holding {sorted(held)}"
        for c in names:
            if c not in held and set(names[c]) <= held and held | {c} not in seen:
                seen.add(held | {c})
                todo.append(held | {c})
    return f"{rule:8} pass ({len(seen)} states)"


if __name__ == "__main__":
    out = [run(r) for r in ("basis", "reaches", "beside")]
    print("\n".join(out))
    sys.exit(0 if "NoReseal" in out[0] and "Counts" in out[1] and "pass" in out[2] else 1)
