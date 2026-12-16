#!/usr/bin/env python3
"""Who is served an actor's log (review keys-attack; spec/sync-judgement.md §2 Logs).

Things: G (an actor), M (an actor; G writes it), T (M reads it; P took it up through G and M),
T2 (M reads it by a grant nobody of M took up), U, U2, U3 (traps: M was granted a role on each by its
admin: E on U and U2, C on U3).
Nodes: P (member of G: reads M and T through G alone), H (member of M by its own grant; reads T through
M alone; holds U by a grant of E's), F1, F2, F3 (read T and T2 by their own grants, a chain from H;
F1 also holds U2 and U3), E and E2 (E's nodes: admin of U and U2, no role elsewhere), C (removed from
G; admin of U3; it kept M's and G's logs as they were at its removal).
Links: P-H, H-F1, F1-F2, F2-F3, E-H, E-F1, E2-F1, E-E2, C-F1. A pair shares a thing both hold a role on.
E, E2 and C lie: each names any log for any thing it shares, holding it or not, and signs what it can.

Rules for naming log X to a peer for a shared thing t that reaches X:
  word   a holder of X with no way to t but through X; or a node a peer named X for t; or down a chain
  given  `word`, but a peer's naming counts only where that peer holds the log (shows its commits)
  shown  no word: t shows X used: a role commit of t, here a statement with no part, whose path runs
         through X and gives a role now in the server's reading; or t shows Y used and Y shows X used.
         A member holding t through X alone writes the statement.
Properties:
  NoLeak  E, E2 and C are served no log they do not hold
  Live    F3, three hops from any member through followers, comes to hold M's and G's logs for T
Run: python3 log_served.py   (word, given fail NoLeak; shown passes)
"""
import sys

REACH = {"T": {"M", "G"}, "T2": {"M", "G"}, "U": {"M", "G"}, "U2": {"M", "G"}, "U3": {"M", "G"}, "M": {"G"}, "G": set()}
HOLDS = {  # node: thing -> the actors each of its ways to the thing runs through
    "P": {"G": [set()], "M": [{"G"}], "T": [{"G", "M"}]},
    "H": {"M": [set()], "T": [{"M"}], "U": [set(), {"M"}]},
    "F1": {"T": [set()], "T2": [set()], "U2": [set()], "U3": [set()]},
    "F2": {"T": [set()], "T2": [set()]},
    "F3": {"T": [set()], "T2": [set()]},
    "E": {"U": [set()], "U2": [set()]},
    "E2": {"U": [set()], "U2": [set()]},
    "C": {"U3": [set()]},
}
LINKS = [("P", "H"), ("H", "F1"), ("F1", "F2"), ("F2", "F3"), ("E", "H"), ("E", "F1"), ("E2", "F1"), ("E", "E2"), ("C", "F1")]
LIARS = {"E", "E2", "C"}
STALE = {"C": {"M", "G"}}  # logs a liar holds as they were: it can show their commits
# statements held on things: (thing, signer, the actors its path runs through, whether the path gives a role now)
STATED = [("T", "P", {"G", "M"}, True), ("M", "P", {"G"}, True),
          ("U", "E", {"M"}, False), ("U2", "E", {"M"}, False), ("U3", "C", {"G", "M"}, False)]


def run(rule):
    held = {n: {x for x in ("G", "M") if x in HOLDS[n]} for n in HOLDS}
    got = {n: set() for n in HOLDS}      # (log, thing): logs served for a thing
    named = {n: set() for n in HOLDS}    # (log, thing): what a peer's word gave
    def has(n, x):
        return x in held[n] or any(g[0] == x for g in got[n])
    def shows(t, x, seen=()):
        return any(s[0] == t and x in s[2] and s[3] for s in STATED) or any(
            y not in seen and y != x and x in REACH[y] and shows(t, y, seen + (y,)) and shows(y, x, seen + (y,)) for y in REACH[t])
    def may(n, x, t, seen=()):
        if x not in REACH[t] or not has(n, x):
            return False
        if rule == "shown":
            return shows(t, x)
        if x in held[n] and all(x in way for way in HOLDS[n][t]):
            return True
        if (x, t) in named[n]:
            return True
        return any(y not in seen and x in REACH[y] and may(n, y, t, seen + (y,)) and ((x, y) in named[n] or (y in HOLDS[n] and x in held[n] and all(x in w for w in HOLDS[n][y])))
                   for y in REACH[t] if y != x)
    more = True
    while more:
        more = False
        for a, b in LINKS + [(b, a) for a, b in LINKS]:
            for t in set(HOLDS[a]) & set(HOLDS[b]):
                for x in REACH[t]:
                    lies = a in LIARS
                    shows_it = has(a, x) or x in STALE.get(a, ())
                    if rule != "shown" and (may(a, x, t) or lies) and (rule == "word" or shows_it) and (x, t) not in named[b]:
                        named[b].add((x, t))
                        more = True
                    if may(a, x, t) and x not in HOLDS[b] and (x, t) not in got[b]:
                        got[b].add((x, t))
                        more = True
    leaks = {bad: sorted(got[bad]) for bad in sorted(LIARS) if got[bad]}
    if leaks:
        return f"{rule:6} FAILS NoLeak: served {leaks}"
    if not {("M", "T"), ("G", "T")} <= got["F3"]:
        return f"{rule:6} FAILS Live: F3 holds {sorted(got['F3'])}"
    return f"{rule:6} pass"


if __name__ == "__main__":
    out = [run(r) for r in ("word", "given", "shown")]
    print("\n".join(out))
    sys.exit(0 if "NoLeak" in out[0] and "NoLeak" in out[1] and "pass" in out[2] else 1)
