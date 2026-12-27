#!/usr/bin/env python3
"""Serving by signature (spec/sync-opens.md §2, §3): who is served a thing T that actor M reads, by a verifier V
that holds any part of the permissions units of M and of N, an actor in M.

A peer proves its key alone; V reads its role from the grants it holds. Compared with the challenge (`kem`): V
seals to every current key of M it holds, on one side of a fork, and serves whoever opens them all.

Each story is the role commits of M and N, in `ts` order. A commit names those of its own unit its writer held, and
is held only once those are; nothing ties a commit of M to one of N. V holds any such part, so one hostile source,
one that is behind and a unit that comes late are all among them. P is the party removed: it keeps every key it was
ever boxed. An honest peer holds any part that gives it its role, so it may be behind V too.

Properties of `sign`, V taking its own reading (a blind store: every side):
  NoWrong  nobody is served whom V's reading gives no role
  NoMore   where P is served and the challenge would refuse it, V lacks the end, and is served P by the challenge
           too once it lacks more: who holds an end back gains nothing over holding the key back with it
  GetsIn   an honest peer whose own reading gives it a role V may read is served, once it hands V the permissions
           units on its path, whatever V held
  Asks     a peer that wants T, and so names beside it only the units of the actors it acts through, is served
           wherever one naming every unit it holds would be, at any depth
Rules known to be wrong, each refused: `word` (the path the peer claims is believed), `ever` (a grant that ever
stood serves), `nohand` (the peer hands nothing over), `near` (one that wants T names only the unit its own
grant is on), and `kem` itself, for what it costs.
Not modelled: T's own grants (RosterServed.tla), the walk (a side is a set of ends), floors.
Run: python3 served.py
"""
import itertools
import sys

RANK = {None: 0, "sync": 1, "read": 2, "admin": 4}


def c(unit, names, puts=None, ends=(), key=None, over=(), boxes=None, side="AB"):
    """A role commit: `puts` {actor: role, or (role, "past")}, a key over others, boxed {actor: keys of it}."""
    return dict(unit=unit, names=set(names), puts=puts or {}, ends=set(ends), key=key, over=set(over), boxes=boxes or {}, side=side)


def direct(*who):
    return {w: () for w in who}


M0 = c("M", [], {"SA": "admin", "SB": "admin", "H": "read", "P": "read"}, key="M0", boxes=direct("SA", "SB", "H", "P"))
REMOVE = c("M", ["m0"], ends=["P"], key="M1", over=["M0"], boxes=direct("SA", "SB", "H"))
STORIES = {
    "removal": {"m0": M0, "rm": REMOVE},
    "two rotations": {"m0": M0, "rm": REMOVE, "kb": c("M", ["m0"], key="Mb", over=["M0"], boxes=direct("SA", "SB", "H", "P"))},
    "leave": {"m0": M0, "lv": c("M", ["m0"], ends=["P"]), "k1": c("M", ["lv"], key="M1", over=["M0"], boxes=direct("SA", "SB", "H"))},
    "timed": {"m0": M0, "tp": c("M", ["m0"], {"P": ("read", "past")}), "fz": c("M", ["tp"], ends=["P"], key="M1", over=["M0"], boxes=direct("SA", "SB", "H"))},
    "to sync": {"m0": M0, "lo": c("M", ["m0"], {"P": "sync"}, key="M1", over=["M0"], boxes=direct("SA", "SB", "H"))},
    "from sync": {"m0": c("M", [], {"SA": "admin", "H": "read", "P": "sync"}, key="M0", boxes=direct("SA", "H")), "rm": c("M", ["m0"], ends=["P"])},
    "new member": {"m0": M0, "gb": c("M", ["m0"], {"B": "read"}, boxes={"B": ()}, key=None), "rm": REMOVE,
                   "k2": c("M", ["gb", "rm"], key="M2", over=["M0", "M1"], boxes=direct("SA", "SB", "H", "B"))},
    # each of SA and SB removes the other; P is a member SA's side alone removes
    "fork": {"m0": M0, "fa": c("M", ["m0"], ends=["SB", "P"], key="MA", over=["M0"], boxes=direct("SA", "H"), side="A"),
             "fb": c("M", ["m0"], ends=["SA"], key="MB", over=["M0"], boxes=direct("SB", "H", "P"), side="B")},
    "inside N": {"m0": c("M", [], {"SA": "admin", "N": "read"}, key="M0", boxes={"SA": (), "N": ("N0",)}),
                 "n0": c("N", [], {"NA": "admin", "H": "read", "P": "read"}, key="N0", boxes=direct("NA", "H", "P")),
                 "nr": c("N", ["n0"], ends=["P"], key="N1", over=["N0"], boxes=direct("NA", "H")),
                 "nb": c("N", ["nr"], {"B": "read"}, boxes={"B": ()}),
                 "m1": c("M", ["m0"], key="M1", over=["M0"], boxes={"SA": (), "N": ("N1",)})},
}
PEOPLE = ["SA", "SB", "NA", "H", "B", "P"]


def parts(story):
    """Every part of a story that may be held: what a held commit names is held."""
    ids = list(story)
    for on in itertools.product((False, True), repeat=len(ids)):
        held = frozenset(i for i, x in zip(ids, on) if x)
        if all(story[i]["names"] <= held for i in held):
            yield held


def sides(story, held):
    return ["A", "B"] if {story[i]["side"] for i in held} >= {"A", "B"} else ["AB"]


def reading(story, held, side):
    return [story[i] for i in story if i in held and (side == "AB" or side in story[i]["side"])]


def grants(cs, unit, ever=False):
    out = {}
    for x in cs:
        if x["unit"] == unit:
            for a, r in x["puts"].items():
                r = None if isinstance(r, tuple) and not ever else r[0] if isinstance(r, tuple) else r
                out[a] = max(out.get(a), r, key=RANK.get) if ever else r
            if not ever:
                out = {a: r for a, r in out.items() if a not in x["ends"]}
    return out


def role(cs, who, ever=False):
    """`who`'s role on T, which M reads: the least of the best path."""
    m, n = grants(cs, "M", ever), grants(cs, "N", ever)
    ways = [m.get(who), min(m.get("N"), n.get(who), key=RANK.get)]
    return min(max(ways, key=RANK.get), "read", key=RANK.get)


def through(cs, who):
    """The actors `who` acts through, as it reads them: those that give it a role, directly or by another."""
    m, n = grants(cs, "M"), grants(cs, "N")
    return ({"N"} if n.get(who) else set()) | ({"M"} if m.get(who) or m.get("N") and n.get(who) else set())


def near(cs, who):
    return {"N"} if grants(cs, "N").get(who) else through(cs, who)


def current(cs, unit):
    over = {k for x in cs for k in x["over"]}
    return {x["key"] for x in cs if x["unit"] == unit and x["key"] and x["key"] not in over}


def opens(story, held, who):
    """The keys `who` opens by the commits it holds. A grant boxes its grantee at the keys current when made."""
    got = set()
    while True:
        new = set()
        for i in held:
            x = story[i]
            at = {x["key"]} if x["key"] else {"M": {"M0"}, "N": {"N1"}}[x["unit"]]
            for a, to in x["boxes"].items():
                if a == who or to and set(to) <= got:
                    new |= at
        if new <= got:
            return got
        got |= new


def kem(story, held, side, keys):
    """Whether whoever opens `keys` answers a challenge on M; sync by signature, as its grants alone were shown."""
    cur = current(reading(story, held, side), "M")
    return bool(cur) and cur <= keys


def run():
    fails = {r: {} for r in ("sign", "word", "ever", "nohand", "near", "kem")}
    more, n = {}, 0

    def fail(rule, prop, where):
        fails[rule].setdefault(prop, where)

    for name, story in STORIES.items():
        everything = frozenset(story)
        for held in parts(story):
            for side in sides(story, held):
                n += 1
                cs = reading(story, held, side)
                here = f"{name}: V holds {sorted(held)}" + (f" on side {side}" if side != "AB" else "")
                keys = opens(story, everything, "P")
                now, asked = role(cs, "P"), kem(story, held, side, keys)
                ended = "P" in {a for x in reading(story, everything, side) for a in x["ends"]}
                if now is None and asked:
                    fail("kem", "NoWrong", here)
                if now is None and role(cs, "P", ever=True):
                    fail("ever", "NoWrong", here)
                if now is None and held:
                    fail("word", "NoWrong", here)
                if now == "read" and not asked and current(cs, "M"):
                    # the end is not here; with less held the challenge serves P as well
                    knows = any("P" in x["ends"] for x in cs)
                    less = [h for h in parts(story) if h < held and any(kem(story, h, s, keys) for s in sides(story, h))]
                    more.setdefault(name, here)
                    if knows or not ended or not less:
                        fail("sign", "NoMore", here)
                for who in PEOPLE:
                    for mine in parts(story):
                        for s in sides(story, mine):
                            if role(reading(story, mine, s), who) is None or who == "P":
                                continue
                            both = held | mine
                            # it asks: only the units it acts through go beside the thing wanted
                            for rule, units in (("sign", through), ("near", near)):
                                told = held | {i for i in mine if story[i]["unit"] in units(reading(story, mine, s), who)}
                                for x in sides(story, both):
                                    if x == "AB" and role(reading(story, told, x), who) != role(reading(story, both, x), who):
                                        fail(rule, "Asks", f"{here}; {who} holds {sorted(mine)}")
                            # V on another side than the peer owes it nothing; a store serves every side
                            fits = [x for x in sides(story, both) if "AB" in (x, s) or x == s]
                            if role(reading(story, both, fits[0]), who) is None:
                                # the peer is behind its own end: it learns it from V
                                if who not in {a for i in both for a in story[i]["ends"]}:
                                    fail("sign", "GetsIn", f"{here}; {who} holds {sorted(mine)}")
                                continue
                            if role(cs, who) is None and side in ("AB", s):
                                fail("nohand", "GetsIn", f"{here}; {who} holds {sorted(mine)}")
                            if not any(kem(story, both, x, opens(story, mine, who)) for x in sides(story, both)):
                                fail("kem", "GetsIn", f"{name}: V holds {sorted(both)}; {who} holds {sorted(mine)}")
    return fails, more, n


if __name__ == "__main__":
    want = {"sign": set(), "word": {"NoWrong"}, "ever": {"NoWrong"}, "nohand": {"GetsIn"}, "near": {"Asks"}, "kem": {"NoWrong", "GetsIn"}}
    fails, more, n = run()
    for rule, f in fails.items():
        print(f"{rule:7}", "; ".join(f"FAILS {p} ({w})" for p, w in f.items()) or f"pass ({n} holdings of V)")
    print("served by signature where the challenge refuses:", "; ".join(more.values()) or "nowhere")
    sys.exit(0 if all(set(fails[r]) == w for r, w in want.items()) else 1)
