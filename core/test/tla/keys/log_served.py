#!/usr/bin/env python3
"""Whom an actor's log is served to, and what a member that never acted is shown by
(spec/sync-judgement.md §2 Evidence, Logs; spec/sync-opens.md §6 Show; spec/sync-store.md §4).

M is an actor. T is written through it. D is Eve's: she is its admin, Al holds it by a grant of her own,
and Eve granted M a role there. D2 is the same with R, whom A removed from M, as its admin.

Members of M, by M's roster, which only who holds M reads:
  A    admin: signs M's role commits (it makes M, removes R, then grants N2)
  W    writes T through M and stamps its commit at T's stores
  X    writes T through M; D1, a writer of T by a grant of its own, stamps that commit
  N    reads T through M and signs nothing
  N2   as N, granted after R's removal
  Al   reads M, holds D and D2 by grants of her own, signs nothing
  Acct a thing actor granted on M (N's account) that nobody acted through
  B    has sync on M, keeps T in a blind store through it, proves itself to F by signature
  R    wrote T through M until A removed it; it kept M as it held it, every grant's secret with it, and
       after its removal signs a commit on T and a stamp at S along its old path
Others: F, F2 read T by grants of their own (F2 hears only through F); S keeps T in a blind store; H does
too and hands all it holds to Eve; Eve has no role on M or T.

A fact is (kind, about):
  ("member", m)   m's grant on M, as a `roles.0` part shows it
  ("still", m)    that a key of M made after R's removal is boxed for m: read by who holds a secret of m's grant
  ("signed", m)   that m signed a role commit of M (its header)
  ("ended", m)    that a header of M names m's ID as ended
  ("log", x)      some header of actor x's log

Rules (`spec` is the design; each other one differs from it in one place):
  spec       a log goes to whoever shares a thing that reaches its actor, reach read from the thing's units and
             the logs alone; a log shows a grant only of who signed a role commit of its actor; a commit's
             evidence goes sealed under its thing's units, a stamp's in the open with its entry; a proof's is
             shown to the peer and held while the connection is up; Show carries the shower's own grant only
             on a hop it proved by signature
  statement  yesterday's: a log goes only where a role commit of the thing is signed along a path through its
             actor, and whoever takes a thing up through an actor signs one
  log_grants the log carries every grant part
  holder_reach  who holds M whole names, for D, the logs of all that M's roster names
  show_all   Show carries the shower's grant on every actor of the roster it has a role on
  open_body  a body's evidence goes in the open under the kept unit
  kept       a proof's evidence is kept under the thing's units
  no_stamp   a stamp is judged by the roster and the logs alone
  part_only  a store judges a stamp by the grant shown, not by the ends its log names

Properties:
  Private   nobody outside M learns ("member", m) or ("still", m) but as `allowed` says, which is written from
            what each member did, not from the rules: who signed a role commit of M, who signed on a thing the
            party reads, whose stamp is on an entry it holds, who proved itself to it by signature; and, of the
            members a removed party knew, whether a later key is boxed for them
  Quiet     a member that only took T up (N) is shown to nobody outside M
  Agree     who holds M and who follows it judge R's late commit and W's alike; the store takes W's stamp
  NoLate    the store takes no stamp of R once it holds the header that ended it
  Live      F2, two hops from any member, holds M's log; B is served by F
  Bounded   what Eve makes D's holders fetch is the logs her grants reach, once per role commit of hers
Run: python3 log_served.py   (spec passes all; each other rule fails the property named beside it)
"""
import sys

MEMBERS = {"A", "W", "X", "N", "N2", "Al", "Acct", "B", "R"}
BEFORE = MEMBERS - {"N2"}                    # whom R knew at its removal
SIGNED_M = {"A"}                             # who signed M's role commits
READS = {"A", "W", "X", "N", "N2", "Al"}     # hold M whole (B holds its roster too: sync shows a roster)
HOLD_M = READS | {"B"}
# thing -> node -> class of holding ("read" or "store")
HOLDS = {
    "T": {"W": "read", "X": "read", "N": "read", "N2": "read", "A": "read", "D1": "read", "F": "read", "F2": "read",
          "S": "store", "H": "store", "B": "store"},
    "D": {"Eve": "read", "Al": "read"},
    "D2": {"R": "read", "Al": "read"},
}
GRANTED = {"T": {"M"}, "D": {"M"}, "D2": {"M"}}         # actors on each roster
# (thing, who signed, through M, kind): what was signed on each thing. "role" is a role commit of the thing.
ACTS = [("T", "W", True, "body"), ("T", "X", True, "body"), ("T", "D1", False, "body"), ("T", "R", True, "late body")]
STAMPS = [("T", "W", True, "W's"), ("T", "D1", False, "X's"), ("T", "R", True, "late")]   # (thing, who signed, through M, entry)
PROOFS = [("B", "F")]                        # by signature along a path through M, to a holder of T
LINKS = [("A", "W"), ("W", "F"), ("X", "F"), ("N", "F"), ("N2", "F"), ("D1", "F"), ("F", "F2"), ("W", "S"), ("D1", "S"), ("R", "S"),
         ("W", "H"), ("B", "F"), ("Al", "Eve"), ("Al", "R"), ("A", "Al"), ("S", "F")]
RULES = ["spec", "statement", "log_grants", "holder_reach", "show_all", "open_body", "kept", "no_stamp", "part_only"]


def world(rule, band):
    """What every node knows at rest. `band`: the nodes that hand each other all they hold."""
    know = {n: set() for h in HOLDS.values() for n in h}
    for n in HOLD_M:
        know[n] |= {("member", m) for m in MEMBERS} | {("signed", m) for m in SIGNED_M} | {("ended", "R"), ("log", "M")}
    know["R"] |= {("member", m) for m in BEFORE} | {("secret", m) for m in BEFORE} | {("log", "M")}
    acts = list(ACTS)
    if rule == "statement":
        acts += [("T", "N", True, "role")]   # the first to take T up through M states so; W's commits state too
        acts += [("T", "W", True, "role")]

    def log_view():
        """What M's log shows whoever follows it."""
        out = {("log", "M"), ("ended", "R")} | {("signed", m) for m in SIGNED_M} | {("member", m) for m in SIGNED_M}
        out |= {("boxes", m) for m in MEMBERS - {"R", "B"}}        # blinded: read with ("secret", m) alone
        return out | ({("member", m) for m in MEMBERS} if rule == "log_grants" else set())

    def reaches_m(t):
        if rule == "statement":
            return any(a[0] == t and a[2] and a[3] == "role" for a in acts)
        return "M" in GRANTED[t]

    def evidence(t, cls):
        """The grants T's units show a node of class `cls`."""
        out = set()
        for (x, who, through, kind) in acts:
            if x == t and through and (kind == "role" or cls == "read" or rule == "open_body"):
                out.add(("member", who))
        if rule != "no_stamp":
            out |= {("member", who) for (x, who, through, _) in STAMPS if x == t and through}
        if rule == "kept":
            out |= {("member", b) for (b, f) in PROOFS if t == "T"}
        return out

    for t, hs in HOLDS.items():
        for n, cls in hs.items():
            know[n] |= evidence(t, cls)
    for (b, f) in PROOFS:
        know[f].add(("member", b))            # shown on the connection, and held while it is up
    if rule == "show_all":
        know["Eve"].add(("member", "Al"))     # Eve refuses Al D; Al shows what gives it its role
    more = True
    while more:
        more = False
        for a, b in LINKS + [(y, x) for x, y in LINKS]:
            give = set()
            for t in HOLDS:
                if a in HOLDS[t] and b in HOLDS[t] and reaches_m(t) and ("log", "M") in know[a]:
                    give |= log_view()
                    if rule == "holder_reach" and a in READS:
                        give.add(("log", "Acct"))
            if a in band and b in band:
                give |= know[a]
            if not give <= know[b]:
                know[b] |= give
                more = True
    for n in know:                            # a secret of a grant names its actor's boxes
        know[n] |= {("still", m) for (k, m) in set(know[n]) if k == "secret" and ("boxes", m) in know[n] and m != n}
    for n in band:
        know[n] |= {f for x in band for f in know[x] if f[0] == "still"}
    return know


def allowed(n, band):
    """What `n` may know of who is in M, from what each member did."""
    if n in HOLD_M:
        return None
    ok = set(SIGNED_M)
    for t, hs in HOLDS.items():
        if hs.get(n) == "read":
            ok |= {who for (x, who, through, _) in ACTS if x == t and through}
        if n in hs:
            ok |= {who for (x, who, through, _) in STAMPS if x == t and through}
    ok |= {b for (b, f) in PROOFS if f == n}
    return ok


def check(rule):
    fails = []
    for band in ({"Eve", "H"}, {"Eve", "H", "R"}):
        know = world(rule, band)
        for n in sorted(know):
            ok = allowed(n, band)
            if ok is None:
                continue
            if n in band:
                ok = set().union(*(allowed(x, band) or set() for x in band if x not in HOLD_M))
            # what a removed party held at its removal it keeps, and so does whoever it tells
            old = BEFORE if n == "R" or (n in band and "R" in band) else set()
            ok |= old
            got = {m for (k, m) in know[n] if k == "member"}
            still = {m for (k, m) in know[n] if k == "still"}
            if not got <= ok or ("log", "Acct") in know[n]:
                fails.append(f"Private: {n} learns {sorted(got - ok) or 'Acct'}" + (" with R" if "R" in band else ""))
            if not still <= old:
                fails.append(f"Private: {n} learns who is still boxed: {sorted(still)}")
        shown_n = [n for n in know if n not in HOLD_M and n != "R" and ("member", "N") in know[n]]
        if shown_n and "R" not in band:
            fails.append(f"Quiet: N is shown to {sorted(shown_n)}")
        # a follower judges a commit signed through M by the grant of whoever signed it and the ends its log names
        def judges(n, who):
            if ("member", who) not in know[n] or ("log", "M") not in know[n]:
                return None
            return rule == "part_only" and n == "S" or ("ended", who) not in know[n] or who != "R"
        if judges("F", "R") is not False or judges("F", "W") is not True or judges("F2", "W") is not True:
            fails.append("Agree: a follower judges a commit signed through M otherwise than who holds M")
        if judges("S", "W") is not True:
            fails.append("Live: the store cannot judge W's stamp")
        if judges("S", "R") is not False:
            fails.append("NoLate: the store takes R's stamp after its removal")
        if ("log", "M") not in know["F2"] or ("member", "B") not in know["F"]:
            fails.append("Live: F2 lacks M's log, or F cannot judge B's proof")
        if rule == "spec" and ("log", "M") not in know["Eve"]:
            fails.append("spec: Eve is a follower of M for D, and is not served")
    return sorted(set(fails))


def fetched(grants, logs):
    """Bounded: each role commit of Eve's on D makes each holder of D fetch the logs it newly reaches, once."""
    return sum(logs[m] for commit in grants for m in commit)


if __name__ == "__main__":
    want = {"spec": None, "statement": "Quiet", "log_grants": "Private", "holder_reach": "Private", "show_all": "Private",
            "open_body": "Private", "kept": "Private", "no_stamp": "Live", "part_only": "NoLate"}
    bad = False
    for r in RULES:
        f = check(r)
        hit = not f if want[r] is None else any(x.startswith(want[r]) for x in f)
        bad |= not hit
        print(f"{r:13} {'pass' if not f else 'FAILS ' + '; '.join(f)}{'' if hit else '   <- not as expected'}")
    eve = world("spec", {"Eve", "H"})["Eve"]
    print("Eve, with H, under spec:", sorted(x for x in eve if x[0] != "boxes"))
    eve = world("spec", {"Eve", "H", "R"})["Eve"]
    print("Eve, with H and R:", sorted(x for x in eve if x[0] not in ("boxes", "secret")))
    logs = {"M": 40, "M2": 7}
    assert fetched([["M"], ["M", "M2"]], logs) == 87 and fetched([], logs) == 0
    sys.exit(1 if bad else 0)
