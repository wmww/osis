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
Run: python3 withheld.py   (spec passes; untold fails Live; the others fail NoGain)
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


if __name__ == "__main__":
    want = {"spec": "pass", "untold": "Live", "absent": "NoGain", "thawed": "NoGain (K1)", "alone": "pending", "unheard": "not heard"}
    out = {r: run(r) for r in want}
    print("\n".join(out.values()))
    sys.exit(0 if all(w in out[r] for r, w in want.items()) else 1)
