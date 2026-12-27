#!/usr/bin/env python3
"""Which role commits a node takes that nobody vouches for (spec/sync-store.md §3 Taken on their own signature): those
of an actor M, from whoever knows its tid.

Everyone's grants on M are its own direct ones. History, in `ts` order, each naming what its writer held:
  G  A, admin from M's minting, makes B and E admins and grants C read
  R  E removes B, a hostile act; its list names nothing of B's
  C1 B, offline and not having heard, removes C: honest
  S  A removes E with a list that leaves R out: so R falls and C1 stands
  X  A makes Y an admin;  Y1 Y removes D: honest, and may arrive before X
  J  a stranger, never granted anything, removes A
V and W hold M or its unit, or keep a thing in a blind store, and are always there. B's and Y's nodes hold M as they wrote it; a node whose reading gives its
owner no role forgets M, once the pass that told it is over: both sides had what the other offered. J is pushed at V at any time. Any two nodes sync in any order; a commit lacking one it
names, or whose author no held commit says anything of but that may yet come, pends: it is as not come.

Rules, of what a node takes:
  all     every commit, whatever it gives (a holder today)
  gives   what some pass of its walk applies
  drops   the same, and lets go what no pass applies any more; here V met B's node before it heard of R
  granted what is signed along a path every hop of which a held grant write ordered before it is on, whatever it
          gives now
Properties, at rest (nothing more to exchange):
  NoJunk    V and W never hold J
  Converge  V and W hold the same, and read as one that was given every honest commit
Run: python3 taken.py   (all fails NoJunk; gives and drops fail Converge; granted passes)
"""
import itertools
import sys

# id: (author, names, grants, removes, list)
C = {
    "G": ("A", (), {"B": "admin", "E": "admin", "C": "read", "D": "read"}, (), None),
    "R": ("E", ("G",), {}, ("B",), ()),
    "C1": ("B", ("G",), {}, ("C",), ()),
    "S": ("A", ("G",), {}, ("E",), ()),
    "X": ("A", ("G",), {"Y": "admin"}, (), None),
    "Y1": ("Y", ("X",), {}, ("D",), ()),
    "J": ("Z", (), {}, ("A",), ()),
}
ORDER = list(C)
HONEST = [c for c in ORDER if c != "J"]


def walk(held):
    """(final roles, what some pass applied): a removal drops its actor's earlier commits its list leaves out."""
    dropped, ever = set(), set()
    while True:
        roles, applied, again = {"A": "admin"}, [], False
        for c in ORDER:
            if c not in held or c in dropped:
                continue
            author, _, grants, removes, named = C[c]
            if roles.get(author) != "admin":
                continue
            ever.add(c)
            for x in removes:
                roles.pop(x, None)
                fall = {d for d in applied if C[d][0] == x and d not in named and d not in dropped}
                dropped |= fall
                again |= bool(fall)
            roles.update(grants)
            applied.append(c)
        if not again:
            return roles, ever


def take(rule, held, offered):
    """What a node holding `held` holds once offered more: to a fixpoint, as what judges a commit moves."""
    held = set(held)
    while True:
        new = set()
        for c in offered - held:
            if not set(C[c][1]) <= held:
                continue
            granted = C[c][0] == "A" or any(C[c][0] in C[h][2] and ORDER.index(h) < ORDER.index(c) for h in held)
            if rule == "all" or rule == "granted" and granted or rule in ("gives", "drops") and c in walk(held | {c})[1]:
                new.add(c)
        if not new:
            return frozenset(held & walk(held)[1] if rule == "drops" else held)
        held |= new


def run(rule):
    truth = frozenset(HONEST)
    # V and W; B's node and Y's, as they wrote. E's push, A's and the stranger's are offers made at any time
    start = (frozenset({"G", "C1"} if rule == "drops" else {"G"}), frozenset({"G"}), frozenset({"G", "C1"}), frozenset({"G", "X", "Y1"}))
    offers = [("V", {"R"}), ("W", {"R"}), ("V", {"S"}), ("V", {"X"}), ("V", {"J"})]
    init = (start, frozenset())
    seen, go = {init}, [init]
    while go:
        nodes, made = go.pop()
        nexts = []
        for i, (at, what) in enumerate(offers):
            if i not in made:
                k = "VW".index(at)
                n = list(nodes)
                n[k] = take(rule, n[k], frozenset(what) | n[k])
                # one not taken stays offered while who offers it is there
                nexts.append((tuple(n), made | {i}))
        for a, b in itertools.combinations(range(4), 2):
            if not nodes[a] or not nodes[b]:
                continue
            n = list(nodes)
            n[a], n[b] = take(rule, nodes[a], nodes[b]), take(rule, nodes[b], nodes[a])
            for i, who in ((2, "B"), (3, "Y")):
                if who not in walk(n[i])[0]:
                    n[i] = frozenset()
            nexts.append((tuple(n), made))
        moved = [x for x in nexts if x != (nodes, made)]
        for x in moved:
            if x not in seen:
                seen.add(x)
                go.append(x)
        v, w = nodes[:2]
        if "J" in v | w:
            return f"{rule:8} FAILS NoJunk: V holds {sorted(v)}"
        if not moved:
            if v != w or walk(v)[0] != walk(truth)[0]:
                return f"{rule:8} FAILS Converge: V {sorted(v)}, W {sorted(w)}; all: {sorted(truth)}"
    return f"{rule:8} pass ({len(seen)} states)"


if __name__ == "__main__":
    want = {"all": "NoJunk", "gives": "Converge", "drops": "Converge", "granted": "pass"}
    out = {r: run(r) for r in want}
    print("\n".join(out.values()))
    print("read with every honest commit:", walk(frozenset(HONEST))[0])
    sys.exit(0 if all(w in out[r] for r, w in want.items()) else 1)
