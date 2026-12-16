#!/usr/bin/env python3
"""Who is served an actor's log (review keys-attack; spec/sync-judgement.md §2 Logs).

Things: G (an actor), M (an actor; G writes it), T (M reads it), T2 (M reads it by a grant nobody of M
took up), U and U2 (trap things: E administers them and granted M a role on each).
Nodes: P (member of G: reads M and T through G alone), H (member of M by its own grant, not of G; reads
T through M alone; also holds U by a grant of E's), F1 and F2 (read T, T2 by their own grants; F1 also
holds U2), C (removed from G: peers holding the removal share nothing with it; `late` peers do not hold
it yet), E (admin of U and U2, no role on anything else).
Links: P-H, H-F1, F1-F2, E-H, E-F1, C-P, C-F2. A pair shares a thing both hold with a role.

Rules for naming log X to a peer for a shared thing t that reaches X:
  reach  always
  used   only a node holding X that acts on t through X (the first text)
  for    that, or a node served X for t, or one that may name Y for t and X for Y (Y between)
  relay  `for`, but a follower relays for any shared thing that reaches X
Properties:
  NoLeak    E and C are served no log (C: by no peer holding its removal)
  Live      every honest node sharing T with a node that may name a log for T comes to hold it,
            and F2 (two hops from any member, through a follower) holds M's and G's
Run: python3 log_served.py   (reach, relay fail NoLeak; used fails Live; for passes)
"""
import sys

REACH = {"T": {"M", "G"}, "T2": {"M", "G"}, "U": {"M", "G"}, "U2": {"M", "G"}, "M": {"G"}, "G": set()}
HOLDS = {  # node: thing -> the actors its ways to the thing run through (empty set: its own grant)
    "P": {"G": [set()], "M": [{"G"}], "T": [{"G", "M"}]},
    "H": {"M": [set()], "T": [{"M"}], "U": [set(), {"M"}]},
    "F1": {"T": [set()], "T2": [set()], "U2": [set()]},
    "F2": {"T": [set()], "T2": [set()]},
    "C": {"T": [{"G", "M"}], "M": [{"G"}]},
    "E": {"U": [set()], "U2": [set()]},
}
LINKS = [("P", "H"), ("H", "F1"), ("F1", "F2"), ("E", "H"), ("E", "F1"), ("C", "P"), ("C", "F2")]
HONEST = ["P", "H", "F1", "F2"]


def shares(a, b, late):
    if "C" in (a, b) and not (late and "F2" in (a, b)):
        return set()  # a peer holding C's removal gives it no role
    return set(HOLDS[a]) & set(HOLDS[b])


def run(rule, late=False):
    held = {n: {x for x in ("G", "M") if x in HOLDS[n]} for n in HOLDS}  # holds the actor itself
    held["C"] = set()  # what it kept is old: the question is what it is served now
    got = {n: set() for n in HOLDS}  # (log, thing) served for
    def acts(n, x, t):
        return x in held[n] and x in HOLDS[n] and all(x in way for way in HOLDS[n][t])
    def may(n, x, t, seen=()):
        if x not in REACH[t] or not (x in held[n] or any(g[0] == x for g in got[n])):
            return False
        if rule == "reach":
            return True
        if acts(n, x, t):
            return True
        if rule == "used":
            return False
        if (x, t) in got[n]:
            return True
        if rule == "relay" and x not in HOLDS[n]:
            return True
        return any(y not in seen and x in REACH[y] and may(n, y, t, seen + (y,)) and ((x, y) in got[n] or (y in HOLDS[n] and acts(n, x, y)))
                   for y in REACH[t] if y != x)
    more = True
    while more:
        more = False
        for a, b in LINKS + [(b, a) for a, b in LINKS]:
            for t in shares(a, b, late):
                for x in REACH[t]:
                    if may(a, x, t) and (x, t) not in got[b] and x not in HOLDS[b]:
                        got[b].add((x, t))
                        more = True
    for bad in ("E", "C"):
        if got[bad] and not (bad == "C" and late):
            return f"{rule:6} FAILS NoLeak: {bad} is served {sorted(got[bad])}"
    for a, b in LINKS + [(b, a) for a, b in LINKS]:
        if b in HONEST and "T" in shares(a, b, late):
            for x in REACH["T"]:
                if may(a, x, "T") and x not in HOLDS[b] and (x, "T") not in got[b]:
                    return f"{rule:6} FAILS Live: {b} lacks {x}"
    if not {("M", "T"), ("G", "T")} <= got["F2"]:
        return f"{rule:6} FAILS Live: F2 holds {sorted(got['F2'])}"
    return f"{rule:6} pass" + (" (C served only by the peer not holding its removal)" if late and got["C"] else "")


if __name__ == "__main__":
    out = {r: run(r) for r in ("reach", "used", "for", "relay")}
    out["for, late"] = run("for", late=True)
    print("\n".join(out.values()))
    ok = "NoLeak" in out["reach"] and "Live" in out["used"] and "pass" in out["for"] and "NoLeak" in out["relay"] and "pass" in out["for, late"]
    sys.exit(0 if ok else 1)
