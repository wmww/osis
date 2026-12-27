#!/usr/bin/env python3
"""Role commits held back, whole or without their `roles.0` part (spec/commits.md §4 Pending; spec/keys.md §1
Frozen, §7).

Thing X, an actor: A admin, W writer (honest, the node watched), C a reader, H a reader (hostile). Y is read by X
and written by W by a grant of its own. Stories, each a run of role commits of X in `ts` order, each naming those
before it, the last with an end making key K1 of X (boxed to all but C); then a writer that held it all makes key
KY of Y, sealed to K1, and content goes under K1 and under KY:
  removal   A removes C
  granted   A grants B admin; B removes C
  raised    A grants B read, then admin; B removes C
  lowered   A grants B admin; A lowers B to write; B finalizes C
  timed     A grants B write; A gives C's read an end, which passes; B finalizes C
In each, H may add a role commit of its own anywhere, with its part or without.
A hostile server shows W, of each commit: nothing, all but its `roles.0` part (`bare`), or all of it. W then
re-seals and rotates X and Y, boxing whoever reads as it judges and carrying the keys it may.

Rules:
  spec      a commit without its part is as one not come; one lacking a commit it names pends, and its key is frozen,
            as is a key sealed to a frozen one: no box at it, carried in no history; nor is a key carried that is
            sealed to one not heard of
  untold    a bare commit whose path gives a role: W writes nothing
  absent    its missing part reads as no write
  thawed    the key of a pending commit is as one that fails: carried where content names it
  alone     a key is frozen by its own commit alone, not by what it is sealed to
  unheard   a key sealed to one not heard of is carried
Properties:
  Live    W is never stopped from rotating
  NoGain  C never comes to open K1 or KY: W neither boxes it there nor carries them at a key it boxes C at
          (a key W makes itself may box C: the server could have shown W nothing)

Then a key KY that no history may carry, as what it is sealed to was not heard of (`tips`). KY's commit counts, or
it fell with who made it, or it rests on an end that stands on the other side of a fork, which took S's read of Y. X
is boxed at KY by a key that is heard of, or held back with C's removal from X, or made up by a hostile writer; W
cannot tell the last two apart. L is granted Y later, by a grant of its own. Rules for such a key that content names:
  spec      it is a tip where not heard of is all that bars it: boxed to a reading actor with no box there, and the
            commit that records it goes with it though it fell
  lost      only a key that counts is a tip
  reseal    a tip is boxed anew to an actor whose box there is sealed to no current key
  anyside   a tip whatever end it rests on
  unproved  its commit goes with no unit once it fell: L cannot check the key its box holds
  NoGain  as above, for C and for S
  Reads   L reads what was written under KY, but where the other side made it

Then a key whose record went as spent (`gone`). Rita removes Pat from team M (E). M's key j is made before E, or after
it, or after it and E is in a thing that reads M, so j rests on E by a box alone. Rita's side makes j2, which rests on
E, supersedes j and carries it. Wes keeps no record of j then. Pat's removal of Rita (E2) comes, a fork, and Wes takes
Pat's side and rotates. Made apart, a key j3 on Pat's side may supersede and carry j too, or its header and part may
say so falsely. Nell joins M later on Pat's side. X's key sealed to j goes as j does. What Wes takes j to rest on:
  spec      all that each key carrying j rests on, by the records held
  nothing   nothing
  any       the ends of any commit whose header supersedes j
  every     the ends that all of those rest on
  NoGain  Pat comes to open j only where j does not rest on E
  Alone   Nell opens j where it does not rest on E: spec fails it only where nobody on Pat's side holds j's record and no
          j3 truly carries j (issues/keys-after-the-build.md)
Run: python3 withheld.py   (spec passes all but Alone; untold fails Live; lost and unproved fail Reads; the others fail
NoGain)
"""
import itertools
import sys

# a commit: (name, author, needs, sets, ends)
#   needs: the role its author must hold ("A" admin, "F" a finalize: write, and C's grant timed)
#   sets: {actor: role} its part writes ("T": a read whose time passed); ends: whom its part takes down
STORIES = {
    "removal": [("RC", "A", "A", {}, ["C"])],
    "granted": [("GB", "A", "A", {"B": "A"}, []), ("RC", "B", "A", {}, ["C"])],
    "raised": [("GB", "A", "A", {"B": "R"}, []), ("UB", "A", "A", {"B": "A"}, []), ("RC", "B", "A", {}, ["C"])],
    "lowered": [("GB", "A", "A", {"B": "A"}, []), ("LB", "A", "A", {"B": "W"}, []),
                ("TC", "A", "A", {"C": "T"}, []), ("FC", "B", "F", {}, ["C"])],
    "timed": [("GB", "A", "A", {"B": "W"}, []), ("TC", "A", "A", {"C": "T"}, []), ("FC", "B", "F", {}, ["C"])],
}
JUNK = ("J", "H", "A", {}, ["A", "B", "W"])
RANK = {None: 0, "T": 1, "R": 1, "W": 2, "A": 3}


def judge(commits, shown, rule):
    """W's reading: (stopped, roles, how K1 stands: none, "pends", "counts" or "fails")."""
    roles = {"A": "A", "W": "W", "C": "R", "H": "R"}
    stopped = lacks = False
    k1 = None
    for name, author, needs, sets, ends in commits:
        how, last = shown[name], name in ("RC", "FC")
        if how == "bare" and rule == "untold" and roles.get(author):
            stopped = True
        if how == "none" or how == "bare" and rule != "absent":
            lacks |= author != "H"
            continue
        if lacks and author != "H":
            k1 = "pends" if last else k1
            continue
        applies = RANK[roles.get(author)] >= RANK["A" if needs == "A" else "W"] and (needs == "A" or roles.get("C") in (None, "T"))
        k1 = ("counts" if applies else "fails") if last else k1
        if applies and how == "whole":
            for a in ends:
                roles.pop(a, None)
            roles.update(sets)
    return stopped, roles, k1


def run(rule):
    n = 0
    for story, commits in STORIES.items():
        for at in [None, *range(len(commits))]:
            run_ = commits if at is None else commits[:at] + [JUNK] + commits[at:]
            for hows in itertools.product(("none", "bare", "whole"), repeat=len(run_)):
                shown = {x[0]: h for x, h in zip(run_, hows)}
                n += 1
                stopped, roles, k1 = judge(run_, shown, rule)
                where = f"{story}, shown {shown}"
                if stopped:
                    return f"{rule:8} FAILS Live: {where}"
                if RANK[roles.get("C")] < RANK["R"]:
                    continue
                # W opens K1 and KY where it is shown them; content names both, so a key that fails is carried
                if k1 in ("counts", "fails") or k1 == "pends" and rule == "thawed":
                    return f"{rule:8} FAILS NoGain (K1): {where}"
                # KY's own commit is held and good. Sealed to K1, it is due once a pass ended, and the key W makes
                # for it is sealed to a key of X that C opens
                carried = {None: rule == "unheard", "pends": rule in ("thawed", "alone")}[k1]
                if carried:
                    return f"{rule:8} FAILS NoGain (KY, K1 {'not heard of' if k1 is None else 'pending'}): {where}"
    return f"{rule:8} pass ({n} showings)"


def tips(rule):
    n = boxes = 0
    for ky, x_at in itertools.product(("counts", "fell", "elsewhere"), ("heard", "held back", "made up")):
        n += 1
        where = f"KY {ky}, X boxed by a key {x_at}"
        # all W sees: how KY stands, and whether the key X is boxed by was heard of
        heard = x_at == "heard"
        carried = heard and ky != "elsewhere"
        tip = not carried and (ky == "counts" or rule != "lost" and (ky == "fell" or rule == "anyside"))
        boxed = {"L", "S"} if tip else set()  # S has no box there where the end KY rests on took its read
        if tip and rule == "reseal":
            boxed.add("X")
        boxes += tip
        # X's current key here is one C opens where its removal is held back
        if x_at == "held back" and (carried or "X" in boxed):
            return f"{rule:8} FAILS NoGain (C): {where}"
        if ky == "elsewhere" and (carried or "S" in boxed):
            return f"{rule:8} FAILS NoGain (S): {where}"
        shown = ky == "counts" or rule != "unproved"
        if ky != "elsewhere" and not (carried or "L" in boxed and shown):
            return f"{rule:8} FAILS Reads: {where}"
    return f"{rule:8} pass ({n} keys, {boxes} of them a box for each later reader)"


def gone(rule):
    n, alone = 0, None
    for made, j3, held in itertools.product(("before", "after", "below"), (None, "true", "false"), (True, False)):
        if j3 == "true" and made != "before":
            continue  # nobody on Pat's side opens such a key
        n += 1
        where = f"j made {made} E, j3 {j3}, its record {'held elsewhere' if held else 'held by nobody'}"
        # per key saying it supersedes and carries j: the ends its commit rests on, and those its boxes add
        says = [({"E"} if made != "below" else set(), {"E"})] + ([({"E2"}, {"E2"})] if j3 else [])
        heads = [h for h, _ in says]
        rests = {"nothing": set(), "any": set().union(*heads), "every": set.intersection(*heads), "spec": set().union(*(a for _, a in says))}[rule]
        carried = rests <= {"E2"}  # the ends Wes's new key rests on
        if carried and made != "before":
            return f"{rule:8} FAILS NoGain: {where}"
        # j3 truly carries j, and is carried in turn; whoever holds the record knows what j rests on, and adds j
        truth = set() if made == "before" else {"E"}
        if truth <= {"E2"} and not (carried or j3 == "true" or held and truth <= {"E2"}):
            alone = alone or where
    return f"{rule:8} pass ({n} worlds); " + (f"FAILS Alone: {alone}" if alone else "Alone too")


if __name__ == "__main__":
    want = {"spec": "pass", "untold": "Live", "absent": "NoGain", "thawed": "NoGain (K1)", "alone": "pending", "unheard": "not heard"}
    out = {r: run(r) for r in want}
    late = {"spec": "pass", "lost": "Reads", "reseal": "NoGain (C)", "anyside": "NoGain (S)", "unproved": "Reads"}
    outs = {r: tips(r) for r in late}
    went = {"spec": "pass (14 worlds); FAILS Alone: j made before E, j3 None, its record held by nobody", "nothing": "NoGain: j made after E, j3 None",
            "any": "NoGain: j made below", "every": "NoGain: j made after E, j3 false"}
    outg = {r: gone(r) for r in went}
    print("\n".join([*out.values(), "a key sealed to one not heard of:", *outs.values(), "a key whose record went:", *outg.values()]))
    sys.exit(0 if all(w in o[r] for o, wants in ((out, want), (outs, late), (outg, went)) for r, w in wants.items()) else 1)
