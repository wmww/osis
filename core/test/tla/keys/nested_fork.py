#!/usr/bin/env python3
"""A fork inside an actor nobody used, seen from above (issues/fork-inside-an-unused-actor.md; spec/keys.md §1,
spec/sync-judgement.md §2 Logs).

N holds a role on M, M on T. Two admins of N remove each other: side a removes R, side b removes Q. A writer
of M on each side rotates M, not knowing of the other: Ka is sealed to N's key of side a, Kb to side b's; each
supersedes M's key K0. So R opens Kb and not Ka, Q opens Ka and not Kb. F writes T, follows M, holds no N,
and is on side a once it holds N's fork. F seals T to every current key of M it counts, all of them together
opening the box, and rotates T where its box is sealed to a key it counts no more. What F is brought, in every
order: Ka, Kb, and by rule:
  hidden   nothing more: whom a key of M is boxed for is shown to no follower
  named    a writer of M that learns of the fork makes a key naming N (Ka2 over Ka, Kb2 over Kb), which shows
           N's grant; F then follows N's log
  divides  whoever holds M and N's fork shows N's grant on M, which names N's boxes at M's keys, where a key
           so sealed does not count on a side it holds; nothing is written. F then follows N's log
With `liar`, one of F's two sources of M shows it nothing but the keys.
  Rest   once all is brought, T's box is sealed to side a's current key of M alone: R, removed there, does not
         open it, and a's members do
  Bound  F rotates T at most three times
Run: python3 nested_fork.py   (hidden fails Rest; named and divides pass, with a liar too: named at three rotations of T, divides at two)
"""
import itertools
import sys


def run(rule, liar):
    events = ["Ka", "Kb"]
    if rule == "named":
        events += ["Ka2", "Kb2"]
    if rule == "divides":
        events += ["shown by a", "shown by b"]
    worst = 0
    for order in itertools.permutations(events):
        held, came, fork, box, rotations = {"K0"}, set(), False, frozenset(["K0"]), 0
        for e in order:
            # what is brought stays offered: a key naming N is made, and what divides is shown, once both first
            # keys are held by who makes or shows it, which is no sooner than F holds them
            came.add(e)
            held |= came & {"Ka", "Kb"}
            if {"Ka", "Kb"} <= held:
                held |= came & ({"Ka2"} if liar else {"Ka2", "Kb2"})
                fork = fork or bool(held & {"Ka2", "Kb2"}) or bool(came & ({"shown by a"} if liar else {"shown by a", "shown by b"}))
            over = {"Ka": "K0", "Kb": "K0", "Ka2": "Ka", "Kb2": "Kb"}
            current = {k for k in held if k not in {over[h] for h in held if h in over}}
            if fork:
                current = {k for k in current if not k.startswith("Kb")}
            if not box <= current or not fork and box != current:
                # sealed to a key that is current no more, or (no fork known) a current key not sealed to: the
                # first is a rotation; the second a box added at the same key of T, no rotation
                rotations += not box <= current
                box = frozenset(current)
        worst = max(worst, rotations)
        final = "Ka2" if "Ka2" in held else "Ka"
        if box != {final}:
            return f"{rule:8} {'liar' if liar else '    '} FAILS Rest: {order}: T sealed to {sorted(box)}"
        if rotations > 3:
            return f"{rule:8} FAILS Bound: {order}"
    return f"{rule:8} {'liar' if liar else '    '} pass ({worst} rotations of T at most)"


if __name__ == "__main__":
    out = [run(r, l) for r in ("hidden", "named", "divides") for l in (False, True)]
    print("\n".join(out))
    sys.exit(0 if ["pass" in o for o in out] == [False, False, True, True, True, True] else 1)
