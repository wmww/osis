#!/usr/bin/env python3
"""A role commit held without its `roles.0` part (review keys-attack; issues/withheld-grant-stops-writers.md).

Thing X: A admin, W writer (honest, the node watched), C a reader, H a reader (hostile signer).
Stories, each a run of role commits in `ts` order, the last with an end making key K1 (boxed to all
but C), and a content part by A under K1:
  removal   A removes C
  granted   A grants B admin; B removes C
  lowered   A grants B admin; A lowers B to write; B finalizes C (its grant timed, past its `until`)
In each, H may add a header with no part and no end named, and one naming A, W and C as ended.
A hostile server shows W, of each commit: nothing, the header with its key parts but no `roles.0`,
or all of it; and A's content or not. W then re-seals and rotates, boxing whoever reads as it judges.

Rules:
  untold   a held role commit whose path gives a role and whose part is missing: W writes nothing
  absent   a missing part reads as no write
  named    the header names whom it ends; an end is judged by its header and path; a commit pends
           while no grant of its author is held or a part setting it is missing, and the key of a
           pending commit is frozen (no box added at it, carried in no history)
  nofreeze `named` without the freeze
Properties:
  Live    W is never stopped from rotating
  NoGain  C never comes to open K1: W boxes it there, or carries K1 at a key it boxes C at
          (a key W makes itself may box C: the server could have shown W nothing)
Run: python3 withheld.py   (untold fails Live; absent, nofreeze fail NoGain; named passes)
"""
import itertools
import sys

# a commit: (name, author, needs, grants, lowers, ends, makes K1)
#   needs: the role its author must hold ("A" admin, "W" write, None: a header of H's, never judged enough)
#   grants / lowers: {actor: role} its part writes; ends: the actors its header names
STORIES = {
    "removal": [("RC", "A", "A", {}, {}, ["C"], True)],
    "granted": [("GB", "A", "A", {"B": "A"}, {}, [], False), ("RC", "B", "A", {}, {}, ["C"], True)],
    "lowered": [("GB", "A", "A", {"B": "A"}, {}, [], False), ("LB", "A", "A", {}, {"B": "W"}, ["B"], False),
                ("FC", "B", "W", {}, {}, ["C"], True)],
}
JUNK = [("J0", "H", "A", {}, {}, [], False), ("J1", "H", "A", {}, {}, ["A", "W", "C"], False)]
RANK = {None: 0, "R": 1, "W": 2, "A": 3}


def judge(commits, shown, rule):
    """W's reading: (stopped, roles, K1 held, K1 counts, K1 frozen)."""
    roles = {"A": "A", "W": "W", "C": "R", "H": "R"}
    unknown = set()  # actors whose grant W cannot tell: a part that may set it is missing
    stopped = held = counts = frozen = False
    for name, author, needs, grants, lowers, ends, makes in commits:
        how = shown[name]
        if how == "none":
            continue
        held |= makes
        if rule == "untold" and how == "header" and roles.get(author):
            stopped = True
            continue
        if rule == "absent" and how == "header":
            counts |= makes and RANK[roles.get(author)] >= RANK["W"]
            continue
        if author in unknown or author not in roles:
            frozen |= makes  # pends: no grant of its author is held, or a part that sets it is missing
            continue
        if RANK[roles.get(author)] < RANK[needs]:
            continue  # judged: applies nothing
        counts |= makes
        for a in ends:
            roles.pop(a, None)
        if how == "whole":
            roles.update(grants)
            roles.update(lowers)
        else:
            unknown |= set(lowers)  # lowered to it cannot tell what
    return stopped, roles, held, counts, frozen and rule != "nofreeze"


def run(rule):
    n = 0
    for story, commits in STORIES.items():
        for junk in itertools.product((False, True), repeat=2):
            run_ = commits[:-1] + [j for j, on in zip(JUNK, junk) if on] + commits[-1:]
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
    out = [run(r) for r in ("untold", "absent", "nofreeze", "named")]
    print("\n".join(out))
    sys.exit(0 if "Live" in out[0] and "NoGain" in out[1] and "NoGain" in out[2] and "pass" in out[3] else 1)
