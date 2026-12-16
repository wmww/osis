#!/usr/bin/env python3
"""A follower counts an actor's keys from its log as a holder does from the actor
(spec/sync-judgement.md §2 Logs, spec/keys.md §1 Counts).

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
# for `used`: G writes and may grant; D is granted sync, raised by an admin or by G, signs, is removed
FIRST_USED = FIRST + [("grant", "A", "G", "WF")]
ACTS_USED = (
    [("remove", a, t, named) for a in "AB" for t in "BWGD" if a != t for named in (True, False)]
    + [("leave", t, t, None) for t in "WGD"]
    + [("grant", "A", "D", r) for r in "SRW"]
    + [("grant", "G", "D", "W"), ("grant", "F", "D", "R")]
    + [("rotate", a, None, None) for a in "AWGD"]
)
MAY = {"RF": "SR", "WF": "SRW"}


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
                if admin or (arg in MAY.get(roles.get(author), "") and target not in roles):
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
            elif roles.get(author) in ("W", "WF", "A"):
                valid.add(i)
        if not again:
            return applied, stands, valid


def used(commits, leaves):
    """A grant's part is shown once its receiver signed a shown commit. An end is its header: it names whom it
    ends and its list, and shows nothing of that party's grant. `leaves`: whether leaving is signing."""
    out = {i for i, c in enumerate(commits) if c[0] != "grant"}
    while True:
        signed = {commits[i][1] for i in out if leaves or commits[i][0] != "leave"}
        more = {i for i, c in enumerate(commits) if c[0] == "grant" and c[2] in signed} - out
        if not more:
            return out
        out |= more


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


def run_used(variant, length):
    """`used`: an honest server. `bare leave`: and a leave shows nothing of who left. `held back`: a server holds
    one shown part back; the follower, told by the header that the commit writes a grant of a party it saw sign,
    reads every key that part could change as undecided. `untold`: the header says nothing, the part reads as absent
    (a key whose signing key no held grant names waits).
    `false tag`: a granter marks a grant to one party as being to another, which signed; shown by its receiver
    alone, the part never comes and the other's keys stay undecided. `tag shown`: a part is shown also once the
    party its header marks signed, so the follower reads whom it is really to.
      Same: what the follower decides, the holder decides alike.  Live: with nothing held back, nothing is undecided
      (so no grant nobody used freezes a key)."""
    n = und = 0
    for acts in itertools.product(ACTS_USED, repeat=length):
        commits = FIRST_USED + list(acts)
        b = bases(commits)
        full, log = set(range(len(commits))), used(commits, variant != "bare leave")
        back = [None] if variant in ("used", "bare leave") else [i for i in log if commits[i][0] == "grant"]
        if variant in ("false tag", "tag shown"):
            # each grant no rule shows, marked as being to each party that signed
            signed = {commits[i][1] for i in log} - {"A"}
            back = [(i, y) for i in full - log for y in signed if y != commits[i][2]]
        for trust in (None, "A", "B"):
            holder = keys(commits, full, trust, b)
            for w in back:
                n += 1
                if variant in ("false tag", "tag shown"):
                    i, y = w
                    alt = lambda r: commits[:i] + [commits[i][:2] + (y, r)] + commits[i + 1:]
                    worlds = [keys(commits, log, trust, b)]
                    if variant == "false tag":
                        worlds += [keys(alt(r), log | {i}, trust, b) for r in ("S", "R", "RF", "W", "WF", "A")]
                    if set.union(*worlds) != set.intersection(*worlds):
                        return f"{variant:14} FAILS Live: {commits[i]} marked as to {y}, never shown: {acts}"
                    if worlds[0] != holder:
                        return f"{variant:14} FAILS Same: {acts}"
                    continue
                if w is None or variant == "untold":
                    worlds = [keys(commits, log - {w}, trust, b)]
                else:
                    # the part could give any role, or apply nothing
                    alt = lambda r: commits[:w] + [commits[w][:3] + (r,)] + commits[w + 1:]
                    worlds = [keys(alt(r), log, trust, b) for r in ("S", "R", "RF", "W", "WF", "A")] + [keys(commits, log - {w}, trust, b)]
                yes, maybe = set.intersection(*worlds), set.union(*worlds)
                if variant == "untold":
                    # a commit whose signing key no held grant names waits for one (spec/commits.md §4 Unjudgeable)
                    named = {"A"}
                    while True:
                        more = {commits[i][2] for i in log - {w} if commits[i][0] == "grant" and commits[i][1] in named} - named
                        if not more:
                            break
                        named |= more
                    waits = {i for i, c in enumerate(commits) if c[0] != "grant" and c[1] not in named}
                    # an end that waits is a removal not heard yet: no reading to compare
                    if any(commits[i][0] != "rotate" for i in waits):
                        continue
                    maybe = yes | waits
                und += len(maybe - yes)
                if not (yes <= holder <= maybe):
                    return f"{variant:14} FAILS Same, trusting {trust}, held back {None if w is None else commits[w]}: {acts}: holder {sorted(holder)}, follower {sorted(yes)}"
                if w is None and maybe != yes:
                    return f"{variant:14} FAILS Live: {acts}"
    return f"{variant:14} pass ({n} readings, {und} keys undecided)"


def run_stranger(variant, length):
    """X, never granted, signs a leave; G, a writer, names it in the basis of a key. A holder judging by the
    grant parts has no grant write of X: the leave pends, and so does G's key.
      `any leave`    a follower takes a leave by its signature alone: it stands, G's key counts
      `unbound mark` a leave opens a mark by a secret alone: X, a reader, puts another member's secret in its leave
      `bound mark`   a mark binds the actor, a leave opens one by its secret and the ID it ends: X opens none
      `false mark, parts`   a granter's header carries a mark made for X, its part grants another; the follower
                     takes X's leave by the header, the holder judges by the part
      `false mark, header`  everyone judges a key actor's leave by headers alone: the leave stands at both"""
    n = 0
    for acts in itertools.product(ACTS_USED, repeat=length - 1):
        commits = FIRST_USED + [("leave", "X", "X", None)] + list(acts) + [("rotate", "G", None, None)]
        at, last = len(FIRST_USED), len(commits) - 1
        b = bases(commits)
        b[last] = b[last] | {at}
        full = set(range(len(commits))) - {at}
        log = used(commits, True) - {at}
        for trust in (None, "A", "B"):
            n += 1
            taken = variant in ("any leave", "unbound mark", "false mark, parts", "false mark, header")
            holder = keys(commits, full | {at}, trust, b) if variant == "false mark, header" else keys(commits, full, trust, b) - {last}
            follower = keys(commits, log | {at}, trust, b) if taken else keys(commits, log, trust, b) - {last}
            if holder != follower:
                return f"{variant:20} FAILS Same, trusting {trust}: {acts}: holder {sorted(holder)}, follower {sorted(follower)}"
    return f"{variant:20} pass ({n} readings)"


if __name__ == "__main__":
    length = int(sys.argv[1]) if len(sys.argv) > 1 else 3
    out = [run(v, length) for v in ("shown", "ends hidden", "writers hidden")]
    out += [run_used(v, length) for v in ("used", "bare leave", "held back", "untold", "false tag", "tag shown")]
    out += [run_stranger(v, length) for v in ("any leave", "unbound mark", "bound mark", "false mark, parts", "false mark, header")]
    print("\n".join(out))
    ok = ["pass" in o for o in out] == [True, False, False, True, True, True, False, False, True, False, False, True, False, True]
    sys.exit(0 if ok else 1)
