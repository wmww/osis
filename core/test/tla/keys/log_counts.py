#!/usr/bin/env python3
"""A follower counts an actor's keys from its log as a holder does from the actor
(review keys-attack; spec/sync-judgement.md §2 Logs, spec/keys.md §1 Counts).

Actor M, minted by A. First: A grants B admin, W write, F read with the may-grant flag, C read. Then
every run of LEN role commits out of: an admin removing anyone (its list naming all it held of that
party, or nothing), anyone leaving, F or C or an admin granting D read, an admin granting D write,
and A, B, W or C rotating. A reading trusts no removal, A's of B, or B's of A (a fork).
A simplified walk: a grant or removal needs its author admin there (a may-grant grant: the flag), a
removal with an empty list drops what its target signed before it, a key's part needs its author write.
A key counts where its part is valid and every end its basis reaches stands (applies, or finds the
grant gone already).

The holder judges every commit. The follower judges what its log shows (`shown`): every commit but one
that only grants plain read; that one too once a shown commit has it as evidence (a write on the same
grant, or on its author's). Variants: `ends hidden` (a removal or leave of a party that only ever read
is a header alone), `writers hidden` (so is a grant of write).
  Same: in every reading, follower and holder count the same keys and hold the same current keys.
Run: python3 log_counts.py [LEN]   (default 3: 1 s; 4 by hand)
"""
import itertools
import sys

FIRST = [("grant", "A", "B", "A"), ("grant", "A", "W", "W"), ("grant", "A", "F", "RF"), ("grant", "A", "C", "R")]
ACTS = (
    [("remove", a, t, named) for a in "AB" for t in "ABWFCD" if a != t for named in (True, False)]
    + [("leave", t, t, None) for t in "WFCD"]
    + [("grant", a, "D", "R") for a in "FCA"]
    + [("grant", "A", "D", "W")]
    + [("rotate", a, None, None) for a in "ABWC"]
)


def judge(commits, visible, trust):
    """What a node reading `visible` commits in full makes of them: (applied, standing ends, valid keys)."""
    dropped = set()
    if trust:
        for i, (kind, author, target, _) in enumerate(commits):
            if kind == "remove" and author == trust and target in "AB" and i in visible:
                dropped |= {j for j in range(i) if commits[j][1] == target and j in visible}
    while True:
        roles, applied, stands, valid, again = {"A": "A"}, set(), set(), set(), False
        for i, (kind, author, target, arg) in enumerate(commits):
            if i in dropped or i not in visible:
                continue
            admin = roles.get(author) == "A"
            if kind == "grant":
                if admin or (roles.get(author) == "RF" and arg == "R" and target not in roles):
                    roles[target] = arg
                    applied.add(i)
            elif kind == "remove":
                if admin:
                    roles.pop(target, None)
                    applied.add(i)
                    stands.add(i)
                    drop = set() if arg else {j for j in range(i) if commits[j][1] == target and j in visible} - dropped
                    if drop:
                        dropped |= drop
                        again = True
                        break
            elif kind == "leave":
                roles.pop(target, None)
                applied.add(i)
                stands.add(i)
            elif roles.get(author) in ("W", "A"):
                valid.add(i)
        if not again:
            return applied, stands, valid


def shown(commits, variant):
    ever = {}
    for kind, author, target, arg in commits:
        if kind == "grant":
            ever.setdefault(target, set()).add(arg)
    plain = lambda t: t in ever and ever[t] <= {"R"}
    out = set()
    for i, (kind, author, target, arg) in enumerate(commits):
        if kind == "rotate" or (kind == "grant" and arg != "R"):
            out.add(i)
        if kind in ("remove", "leave") and not (variant == "ends hidden" and plain(target)):
            out.add(i)
        if variant == "writers hidden" and kind == "grant" and arg == "W":
            out.discard(i)
    while True:  # evidence: the grant writes on the hops a shown commit rests on or sets
        hops = {commits[i][1] for i in out} | {commits[i][2] for i in out if commits[i][0] != "rotate"}
        more = {i for i, c in enumerate(commits) if c[0] == "grant" and c[2] in hops} - out
        if variant == "writers hidden":
            more = {i for i in more if commits[i][3] != "W"}
        if not more:
            return out
        out |= more


def keys(commits, visible, trust, bases):
    applied, stands, valid = judge(commits, visible, trust)
    ends = {i for i in visible if commits[i][0] in ("remove", "leave")}
    counts = {i for i in valid if all(e in stands for e in bases[i] & ends)}
    return counts


def bases(commits):
    """Each commit's basis reach: the earlier commits valid and standing in its author's own reading."""
    out, full = [], set(range(len(commits)))
    for i, c in enumerate(commits):
        trust = c[1] if c[1] in "AB" else None
        applied, stands, valid = judge(commits[:i], full, trust)
        out.append(applied | stands | valid)
    return out


def run(variant, length):
    n = 0
    for acts in itertools.product(ACTS, repeat=length):
        commits = FIRST + list(acts)
        b = bases(commits)
        full, log = set(range(len(commits))), shown(commits, variant)
        for trust in (None, "A", "B"):
            n += 1
            holder, follower = keys(commits, full, trust, b), keys(commits, log, trust, b)
            if holder != follower:
                return f"{variant:14} FAILS Same, trusting {trust}: {acts}: holder {sorted(holder)}, follower {sorted(follower)}"
    return f"{variant:14} pass ({n} readings)"


if __name__ == "__main__":
    length = int(sys.argv[1]) if len(sys.argv) > 1 else 3
    out = [run(v, length) for v in ("shown", "ends hidden", "writers hidden")]
    print("\n".join(out))
    sys.exit(0 if "pass" in out[0] and "FAILS" in out[1] and "FAILS" in out[2] else 1)
