#!/usr/bin/env python3
"""A thing T above a forked actor M (review keys-attack; spec/keys.md §1 Counts, §4 Due).

M: admins A and B remove each other (ends RA, RB). P reads on A's side, Q on B's; both stay members on
both sides and write T through M. M's keys: k0 (before), kA (rests on RA, boxes A P Q), kB (rests on RB,
boxes B P Q). T's keys rest on no end of T, so by §1 all of them count at both nodes.

Rules: `spec` (a key of T counts by T's ends alone), `fix` (and only where every key its boxes are
sealed to counts). Explores every interleaving of P acting, Q acting and a sync, to `MAX` keys of T.
  Bounded: T is never rotated past MAX - 1 times.
  NoOpen:  no key a node made is opened by the admin its side removed.
  Reads:   at rest each node opens the key it writes under, and every key of T held.
Run: python3 fork_above.py   (spec fails Bounded; fix passes all three)
"""
import sys
from collections import deque

MAX = 8
SIDE = {"P": "A", "Q": "B"}
M_KEYS = {"k0": (None, {"A", "B", "P", "Q"}), "kA": ("A", {"A", "P", "Q"}), "kB": ("B", {"B", "P", "Q"})}
REMOVED = {"A": "B", "B": "A"}  # the admin each side removed


def m_counts(k, side):
    return M_KEYS[k][0] in (None, side)


def m_current(side):
    # kA and kB each supersede k0
    return frozenset(k for k in ("kA", "kB") if m_counts(k, side))


def opens_m(who):
    return {k for k, (_, boxed) in M_KEYS.items() if who in boxed}


# a key of T: (id, supersedes, sealed_to, maker)
def counts(key, side, rule):
    return rule == "spec" or all(m_counts(k, side) for k in key[2])


def current(held, side, rule):
    c = [k for k in held if counts(k, side, rule)]
    gone = {s for k in c for s in k[1]}
    return frozenset(k for k in c if k[0] not in gone)


def due(held, side, rule):
    return any(not k[2] <= m_current(side) for k in current(held, side, rule))


def act(held, node, rule, nxt):
    side = SIDE[node]
    if not due(held, side, rule):
        return None
    cur = current(held, side, rule)
    return held | {(nxt, frozenset(k[0] for k in cur), m_current(side), node)}


def run(rule):
    t0 = (0, frozenset(), frozenset({"k0"}), None)
    start = (frozenset({t0}), frozenset({t0}))
    seen, todo, worst = {start}, deque([start]), 1
    while todo:
        p, q = todo.popleft()
        n = len(p | q)
        worst = max(worst, n)
        if n >= MAX:
            return f"{rule}: FAILS Bounded ({MAX} keys of T, {len(seen)} states)"
        for k in p | q:
            if k[3] and k[2] <= opens_m(REMOVED[SIDE[k[3]]]):
                return f"{rule}: FAILS NoOpen: {k}"
        moves = [(act(p, "P", rule, n), q), (p, act(q, "Q", rule, n)), (p | q, p | q)]
        moves = [(a, b) for a, b in moves if a is not None and b is not None and (a, b) != (p, q)]
        if not moves:
            for node, held in (("P", p), ("Q", q)):
                cur = current(held, SIDE[node], rule)
                if not cur or not all(k[2] <= opens_m(node) for k in held):
                    return f"{rule}: FAILS Reads at {node}"
        for s in moves:
            if s not in seen:
                seen.add(s)
                todo.append(s)
    return f"{rule}: pass ({len(seen)} states, at most {worst} keys of T)"


if __name__ == "__main__":
    out = [run("spec"), run("fix")]
    print("\n".join(out))
    sys.exit(0 if "FAILS Bounded" in out[0] and "pass" in out[1] else 1)
