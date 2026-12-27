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

Then what decides which grants count, for intake and for reaching the actors they name (`nested`). R is E's removal
of B as above, and stands. GG: B, not having heard, makes N an admin. NX: Nina, in N, removes C through N, a hop only
N's permissions unit shows. H, an admin nobody lowered, has not heard R: H removes F's friend P (PR), and F, whose
grant is read with the may-grant flag, grants P again (FP); RC, H's removal of D, names NX and FP. L, a reader,
grants the actor X (LX), sets its own grant to admin (LL), and grants Y by that (LY). Z, never granted anything,
leaves (ZL). V holds R and is offered all of it, in any order. It syncs N's unit where it reaches N. Rules:
  gives    reached by what some pass applies, or that a commit taken and applied names; taken as `every`
  path     taken where every hop of the stated path has a held write: a leave's path ends at the leaver
  every    and the grant a self-removal lowers; reached by any grant taken
  could    taken where it could have applied (spec/validity.md §1.9), reached by grant writes that could
  literal  the same, but each write as it would apply were nothing ever taken down: none adds a grant that stood once
  raising  the same as `could`, but a self-removal is not held to lowering
  Lands    V comes to hold RC
  NoJunk   and nothing of Z's or L's
  NoReach  and to reach neither X nor Y
N's unit comes from H alone, who holds N: J granted Nina there (NN), but was removed before, by a removal J had not
heard and H has. H logs and serves of it what could have applied, or:
  dropping  the same as `could`, but only what some pass applies
Run: python3 taken.py   (granted, could pass; each other fails what `want` says)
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


# id: (author, names, {actor: (role, may grant)}, removes, kind)
ADMIN, READ, FLAG = (3, True), (1, False), (1, True)
NESTED = {
    "G": ("A", (), {"B": ADMIN, "E": ADMIN, "H": ADMIN, "C": READ, "D": READ, "L": READ, "P": READ, "F": FLAG}, (), "explicit"),
    "R": ("E", ("G",), {}, ("B",), "explicit"),
    "GG": ("B", ("G",), {"N": ADMIN}, (), "explicit"),
    "NX": ("N", ("GG",), {}, ("C",), "explicit"),
    "PR": ("H", ("G",), {}, ("P",), "explicit"),
    "FP": ("F", ("PR",), {"P": READ}, (), "adds"),
    "RC": ("H", ("NX", "FP"), {}, ("D",), "explicit"),
    "LX": ("L", ("G",), {"X": READ}, (), "adds"),
    "LL": ("L", ("G",), {"L": ADMIN}, (), "leave"),
    "LY": ("L", ("LL",), {"Y": READ}, (), "adds"),
    "ZL": ("Z", (), {}, ("Z",), "leave"),
}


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


# N's own: K its first admin, J who grants Nina
INSIDE = {
    "NG": ("K", (), {"J": ADMIN}, (), "explicit"),
    "NR": ("K", ("NG",), {}, ("J",), "explicit"),
    "NN": ("J", ("NG",), {"N": ADMIN}, (), "explicit"),  # Nina, acting through N, is "N" above
}


def coulds(held, rule, all=NESTED, root="A"):
    """Which of `held` could have applied: one pass in order, the writes on a grant so far that could."""
    on, out = {root: [ADMIN]}, set()
    for c, (author, _, grants, removes, kind) in all.items():
        if c not in held:
            continue
        hop, value = on.get(author, []), next(iter(grants.values()), (0, False))
        ok = any(g == ADMIN for g in hop)
        if kind == "adds":
            ok = ok or any(r >= value[0] and may for r, may in hop) and not (rule == "literal" and any(on.get(a) for a in grants))
        if kind == "leave":  # acting as itself: only the grant it lowers is on M
            ok = rule == "raising" or any(r >= value[0] and may >= value[1] for r, may in hop)
        if ok:
            out.add(c)
            for a, g in grants.items():
                on.setdefault(a, []).append(g)
    return out


def applied(all, root):
    """What applies where no removal has a list to judge: in order, each by the grants standing."""
    on, out = {root}, set()
    for c, (author, _, grants, removes, _) in all.items():
        if author in on:
            out.add(c)
            on = (on - set(removes)) | {a for a, g in grants.items() if g == ADMIN}
    return out


def nested(rule):
    base = {"dropping": "could"}.get(rule, rule)
    served = applied(INSIDE, "K") if rule in ("gives", "dropping") else set(INSIDE)
    inside = coulds(served, "could", INSIDE, "K")
    nina = any("N" in INSIDE[c][2] for c in inside)
    held = {"G", "R"}
    while True:
        can = coulds(held, base) if base in ("could", "literal", "raising") else set(held)
        if base == "gives":  # GG applies in no pass where R is held; nothing held names it until RC is
            can = held - {"GG"} if "RC" not in held else can
        reached = {a for c in can for a in NESTED[c][2]}
        new = set()
        for c in NESTED.keys() - held:
            author, names, _, _, kind = NESTED[c]
            if not set(names) <= held or author == "N" and ("N" not in reached or not nina):
                continue
            if base in ("could", "literal", "raising"):
                taken = c in coulds(held | {c}, base)
            else:
                taken = kind == "leave" and base == "path" or author == "A" or any(author in NESTED[h][2] for h in held)
            if taken:
                new.add(c)
        if not new:
            break
        held |= new
    fails = [p for p, bad in (("Lands", "RC" not in held), ("NoJunk", held & {"LX", "LL", "LY", "ZL"}), ("NoReach", reached & {"X", "Y"})) if bad]
    return f"{rule:8} " + ("FAILS " + " ".join(fails) if fails else "pass")


if __name__ == "__main__":
    want = {"all": "NoJunk", "gives": "Converge", "drops": "Converge", "granted": "pass"}
    out = {r: run(r) for r in want}
    print("\n".join(out.values()))
    print("read with every honest commit:", walk(frozenset(HONEST))[0])
    deep = {"gives": "Lands NoJunk NoReach", "path": "NoJunk NoReach", "every": "NoJunk NoReach", "could": "pass",
            "literal": "FAILS Lands", "raising": "NoJunk NoReach", "dropping": "FAILS Lands"}
    outs = {r: nested(r) for r in deep}
    print("\n".join(["which grants count:", *outs.values()]))
    sys.exit(0 if all(w in o[r] for o, wants in ((out, want), (outs, deep)) for r, w in wants.items()) else 1)
