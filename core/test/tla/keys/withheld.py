#!/usr/bin/env python3
"""A role commit held without its `roles.0` part (spec/commits.md §2, §4 Undecided; spec/keys.md §1 Frozen).

Thing X: A admin, W writer (honest, the node watched), C a reader, H a reader (hostile).
Stories, each a run of role commits in `ts` order, the last with an end making key K1 (boxed to all
but C), and a content part by A under K1:
  removal   A removes C
  granted   A grants B admin; B removes C
  raised    A grants B read, then admin; B removes C
  lowered   A grants B admin; A lowers B to write; B finalizes C
  timed     A grants B write; A gives C's read an end, which passes; B finalizes C
In each, H may add a header with no part and no end named, and one naming A, B, W and C, anywhere.
A hostile server shows W, of each commit: nothing, the header with what it says of keys but no `roles.0`,
or all of it; and A's content or not. W then re-seals and rotates, boxing whoever reads as it judges.

Rules:
  untold     a held role commit whose path gives a role and whose part is missing: W writes nothing
  absent     a missing part reads as no write
  named      the header names whom it ends; an end is judged by its header and path; a commit pends
             while no write on its author's grant is held or a part setting it is missing, and the key
             of a pending commit is frozen (no box added at it, carried in no history)
  undecided  ends as `named`; the key of a commit that fails is frozen while a commit held without its
             part may be why: one that lowered its author, one before it that says it raises somebody,
             by an author that could; for a finalize, any such that could
  nofreeze   `undecided` without the freeze
Properties:
  Live    W is never stopped from rotating
  NoGain  C never comes to open K1: W boxes it there, or carries K1 at a key it boxes C at
          (a key W makes itself may box C: the server could have shown W nothing)
Run: python3 withheld.py   (untold fails Live; absent, named, nofreeze fail NoGain; undecided passes)
"""
import itertools
import sys

# a commit: (name, author, needs, sets, ends, makes K1)
#   needs: the role its author must hold ("A" admin, "F" a finalize: write, and C's grant timed)
#   sets: {actor: role} its part writes ("T": a read whose time passed); ends: the actors its header names
STORIES = {
    "removal": [("RC", "A", "A", {}, ["C"], True)],
    "granted": [("GB", "A", "A", {"B": "A"}, [], False), ("RC", "B", "A", {}, ["C"], True)],
    "raised": [("GB", "A", "A", {"B": "R"}, [], False), ("UB", "A", "A", {"B": "A"}, [], False), ("RC", "B", "A", {}, ["C"], True)],
    "lowered": [("GB", "A", "A", {"B": "A"}, [], False), ("LB", "A", "A", {"B": "W"}, ["B"], False),
                ("TC", "A", "A", {"C": "T"}, [], False), ("FC", "B", "F", {}, ["C"], True)],
    "timed": [("GB", "A", "A", {"B": "W"}, [], False), ("TC", "A", "A", {"C": "T"}, [], False), ("FC", "B", "F", {}, ["C"], True)],
}
JUNK = [("J0", "H", "A", {}, [], False), ("J1", "H", "A", {}, ["A", "B", "W", "C"], False)]
RANK = {None: 0, "T": 1, "R": 1, "W": 2, "A": 3}


def judge(commits, shown, rule):
    """W's reading: (stopped, roles, K1 held, K1 counts, K1 frozen)."""
    roles = {"A": "A", "W": "W", "C": "R", "H": "R"}
    written = set(roles)  # actors with a held write on their grant, valid or not
    unknown = set()  # actors an end with no part left nobody knows what
    raised = hid = False  # a commit without its part may have raised somebody; may have done anything
    stopped = held = counts = frozen = lacks = False
    for name, author, needs, sets, ends, makes in commits:
        how = shown[name]
        # what an honest commit's basis names is every one before it
        lacks |= how == "none" and author != "H"
        if how == "none" or lacks and author != "H":
            if how != "none":
                held, frozen = held or makes, frozen or makes
            continue
        held |= makes
        if rule == "untold" and how == "header" and roles.get(author):
            stopped = True
            continue
        applies = RANK[roles.get(author)] >= RANK["A" if needs == "A" else "W"] and (needs == "A" or roles.get("C") in (None, "T"))
        if rule == "absent" and how == "header":
            counts |= makes and applies
            continue
        pends = author in unknown or author not in written
        written |= set(ends) | (set(sets) if how == "whole" else set())
        maybe = author in unknown or raised or needs == "F" and hid
        if not applies:
            frozen |= makes and (pends if rule == "named" else pends or maybe)
        if not applies and not maybe:
            continue
        if how == "header" and not (needs == "F"):
            raised |= any(RANK[r] > 1 for r in sets.values())
            hid = True
        if not applies:
            continue
        counts |= makes
        for a in ends:
            roles.pop(a, None)
        if how == "whole":
            roles.update(sets)
            unknown -= set(sets)
        else:
            unknown |= set(ends) & set(sets)  # lowered to it cannot tell what
    return stopped, roles, held, counts, frozen and rule != "nofreeze"


def run(rule):
    n = 0
    for story, commits in STORIES.items():
        for junk, at in itertools.product(itertools.product((False, True), repeat=2), range(len(commits))):
            run_ = commits[:at] + [j for j, on in zip(JUNK, junk) if on] + commits[at:]
            for hows in itertools.product(("none", "header", "whole"), repeat=len(run_)):
                shown = {c[0]: h for c, h in zip(run_, hows)}
                if any(shown[c[0]] == "whole" for c in run_ if c[1] == "H"):
                    continue  # H's headers have no part
                for content in (False, True):
                    n += 1
                    stopped, roles, held, counts, frozen = judge(run_, shown, rule)
                    where = f"{story}, shown {shown}, content {content}"
                    if stopped:
                        return f"{rule:8} FAILS Live: {where}"
                    reads_c = RANK[roles.get("C")] >= RANK["R"]
                    boxed = held and counts and not frozen and reads_c
                    carried = held and (counts or content) and not frozen and reads_c
                    if boxed or carried:
                        return f"{rule:8} FAILS NoGain ({'boxed at' if boxed else 'handed'} K1): {where}"
    return f"{rule:8} pass ({n} showings)"


if __name__ == "__main__":
    want = {"untold": "Live", "absent": "NoGain", "named": "NoGain", "nofreeze": "NoGain", "undecided": "pass"}
    out = {r: run(r) for r in want}
    print("\n".join(out.values()))
    sys.exit(0 if all(w in out[r] for r, w in want.items()) else 1)
