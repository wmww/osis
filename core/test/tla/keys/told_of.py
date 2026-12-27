"""Whom a key may be sealed to by a writer that has not heard all (spec/keys.md §6 Seal, Left out).

Things read each other, and nodes hold any part of each thing's role commits, handed on in any order but a
thing's own (a commit goes with what its author held of its thing, spec/commits.md §2 Basis). Whoever is to hand
something on may keep it back: a state where it has not come is a state looked at. A node acts at once on whatever
it holds, with no wait. A party removed hears every commit and opens all it can of all of it.

`Told` (at each box written): the rule for boxes, read over all its writer was *told of*, allows the box, or no
removed party opens the key by it. Told of: what it holds, and what the author of each of those held.
`Told-gone`: the same where what refuses it is that the actor boxed was itself removed, which the writer does not hold.
`Any`, `Any-gone`: the same over all written anywhere. No rule keeps it: it shows what is left open.
`Waits`: those here have given each other all they hold, nobody owes anything, and a reader opens no current key.
Then a pass ends (what is told of and not held is nowhere):
`Late`: a box written since fails `Told`.
`Reads`: a reader still opens no current key. `Reads-unwritten`: ... and some actor on its way has no writer here.
Asked with everyone here and with each node gone. `Bounded`: they come to rest.

    python3 told_of.py [STATES]   every world under every rule, against `FAILS`
    python3 told_of.py RULE WORLD the failure, step by step
"""
import sys
from functools import lru_cache

TOLD = ("told", "told-near", "told-once", "told-nomark", "told-idle", "names-alone")
COMMITS_ = ("commits", "commits-all")
RULES = {
    "today": "a writer goes by what it holds",
    "told": "the rule proposed: a rotation names the keys that lead an actor it leaves out back to its own; a key named "
            "is read as sealed to the keys the rotation superseded; and an actor is left out while a current key tells of "
            "a key of it, or a close of it, that has not been heard of",
    "told-near": "... naming the actor's own keys alone, not those on the way",
    "told-once": "... the next rotation not naming them again",
    "told-nomark": "... a mark of a close not heard of telling nothing",
    "told-idle": "... an actor whose current key is named not rotating for it",
    "names-alone": "... an actor with a key not heard of sealed to by its older ones",
    "commits": "a rotation names the role commits it held of the actors it leaves out and of those on the way back, and "
               "nobody seals to these before it holds them",
    "commits-all": "... of every reading actor",
    "after": "a box is added only at a key of the actor made by one that held the key boxed; nothing is named",
}


class C:
    """A role commit. `held`: all its author held, of every thing."""
    __slots__ = ("id", "on", "by", "held", "gives", "takes", "closes", "key", "over", "boxes", "names", "marks", "says")


COMMITS = {}
BY_ID = []


def commit(on, by, held, gives=(), takes=(), closes=False, key=False, over=(), boxes=(), names=(), marks=(), says=()):
    c = (on, by, held, frozenset(gives), frozenset(takes), closes, key, frozenset(over), frozenset(boxes), frozenset(names), frozenset(marks), frozenset(says))
    if c not in COMMITS:
        o = C()
        o.id = len(BY_ID)
        o.on, o.by, o.held, o.gives, o.takes, o.closes, o.key, o.over, o.boxes, o.names, o.marks, o.says = c
        # the key a commit makes is named by the commit; a box is (key or None for its own, actor, keys sealed to)
        o.boxes = frozenset((o.id if k is None else k, a, to) for k, a, to in o.boxes)
        COMMITS[c] = o
        BY_ID.append(o)
    return COMMITS[c]


@lru_cache(None)
def past(held):
    """What one who holds `held` was told of."""
    out = set(held)
    for c in held:
        out |= BY_ID[c].held
    return frozenset(out)


class View:
    """What a set of held commits says."""

    def __init__(self, held):
        self.held = held
        cs = [BY_ID[c] for c in sorted(held)]
        self.closed = {c.on for c in cs if c.closes}
        self.readers = {}
        for c in cs:
            r = self.readers.setdefault(c.on, set())
            for a in c.gives:
                # a removal takes what its author had received
                if not any(a in d.takes and d.on == c.on and c.id in d.held for d in cs):
                    r.add(a)
        for r in self.readers.values():
            r -= self.closed
        # a key marking an actor closed counts where it is
        counts = [c for c in cs if c.key and c.marks <= self.closed]
        self.over = {k for c in counts for k in c.over}
        self.recs = {}
        for c in counts:
            self.recs.setdefault(c.on, set()).add(c.id)
        self.boxes = {}
        # what is named as leading back: read as sealed to the keys superseded there
        self.tells = {}
        for c in cs:
            for _, j in c.names:
                self.tells.setdefault(j, set()).update(c.over)
            for k, a, to in c.boxes:
                self.boxes.setdefault(k, set()).add((a, to))

    def current(self, t):
        return frozenset(k for k in self.recs.get(t, ()) if k not in self.over)

    def heard(self, k):
        return k in self.held or k in self.over

    def lead(self, keys, stop, tells=False):
        """The keys on a way from `keys` to one `stop` takes, those between with their ends, the last aside."""
        seen, go, back = set(keys), list(keys), {}
        while go:
            k = go.pop()
            for to in [to for _, to in self.boxes.get(k, ())] + [self.tells.get(k, ())] * tells:
                for j in to:
                    back.setdefault(j, set()).add(k)
                    if j not in seen:
                        seen.add(j)
                        go.append(j)
        out, go = set(), [k for k in seen if stop(k)]
        while go:
            for j in back.get(go.pop(), ()):
                if j not in out:
                    out.add(j)
                    go.append(j)
        return out

    def reads(self, who, t):
        seen, go = {t}, [t]
        while go:
            for a in self.readers.get(go.pop(), ()):
                if a == who:
                    return True
                if a not in seen:
                    seen.add(a)
                    go.append(a)
        return False


@lru_cache(None)
def view(held):
    return View(held)


@lru_cache(None)
def opens(who, held):
    """Every key `who` opens by the boxes of `held`."""
    v, out = view(held), set()
    while True:
        new = {k for k, bs in v.boxes.items() if k not in out and any(a == who or to and to <= out for a, to in bs)}
        if not new:
            return frozenset(out)
        out |= new


def things(w):
    return w["things"]


def told(v, t):
    """The keys of actors that the current keys of `t` tell of, each with its actor."""
    out = set()
    for k in v.current(t):
        out |= BY_ID[k].names | {(a, j) for a, to in v.boxes.get(k, ()) for j in to}
    return out


def seal(w, rule, v, t, a, k, gone):
    """The keys of actor `a` that key `k` of `t` (None: one being made) is sealed to; None where it is left out.
    `gone`: a pass has ended, and what is not held is nowhere."""
    if a not in things(w):
        return frozenset()
    to = v.current(a)
    old = lambda j: j >= 0 and BY_ID[j].on == t and (k is None or j not in v.current(t))
    if not to or v.lead(to, old, rule in TOLD):
        return None
    if not gone:
        if rule in TOLD and rule != "names-alone" and any(b == a and not v.heard(j) for b, j in told(v, t)):
            return None
        if rule in TOLD + COMMITS_ and rule != "told-nomark" and a not in v.closed and any(a in BY_ID[c].marks for c in v.held if BY_ID[c].on == t):
            return None
        if rule in COMMITS_ and any(b == a and not c <= v.held for x in things(w) for j in v.current(x) for b, c in BY_ID[j].says):
            return None
    if rule == "after" and k is not None and not all(k in BY_ID[j].held for j in to):
        return None
    return to


def rotation(w, rule, v, n, t, readers, gone):
    """The members of a rotation of `t` to `readers`."""
    over = v.current(t)
    boxes, names, says = [], set(), set()
    old = lambda j: j >= 0 and BY_ID[j].on == t
    for a in sorted(readers):
        to = seal(w, rule, v, t, a, None, gone)
        if to is not None:
            boxes.append((None, a, to))
        if a not in things(w):
            continue
        if to is None and rule in TOLD:
            way = v.lead(v.current(a), old, rule != "told-once")
            names |= {(BY_ID[j].on, j) for j in way if rule != "told-near" or BY_ID[j].on == a}
            names |= {(b, j) for b, j in told(v, t) if b == a and not v.heard(j) and not gone and rule != "told-once"}
        if rule in COMMITS_ and (to is None or rule == "commits-all"):
            on = {BY_ID[j].on for j in v.lead(v.current(a), old)} | {a}
            on -= {t}
            says |= {(b, frozenset(c for c in v.held if BY_ID[c].on in on)) for b in on}
            says |= {(b, c) for k in over for b, c in BY_ID[k].says if b == a and not gone}
    marks = {a for c in v.held for a in BY_ID[c].gives if BY_ID[c].on == t and a in v.closed}
    return dict(key=True, over=over, boxes=boxes, names=names, marks=marks, says=says)


def due(w, rule, v, n, t, gone):
    if n not in w["writes"][t]:
        return False
    cur = v.current(t)
    if not cur or not cur <= opens(n, v.held):
        return True
    for k in cur:
        for a, to in v.boxes.get(k, ()):
            if a not in v.readers.get(t, ()):
                return True
            if any(j not in v.current(a) and (v.heard(j) or gone) for j in to):
                return True
    # a key of it that a thing it reads names as leading back
    return rule != "told-idle" and any(j in cur for x in things(w) if t in v.readers.get(x, ()) for k in v.current(x) for _, j in BY_ID[k].names)


def act(w, rule, n, held, gone=False):
    """What node `n` owes first, holding `held`: a commit, or None."""
    v = view(held)
    for t in things(w):
        if due(w, rule, v, n, t, gone):
            return commit(t, n, held, **rotation(w, rule, v, n, t, v.readers.get(t, ()), gone))
    mine = opens(n, held)
    for t in things(w):
        if n in w["writes"][t]:
            add = []
            for k in sorted(v.current(t) & mine):
                for a in sorted(v.readers.get(t, ())):
                    if not any(b == a for b, _ in v.boxes.get(k, ())):
                        to = seal(w, rule, v, t, a, k, gone)
                        if to is not None:
                            add.append((k, a, to))
            if add:
                return commit(t, n, held, boxes=add)
    return None


def event(w, rule, n, held, e):
    """User act `e` of node `n`, or None where it cannot make it."""
    _, what, t, a = e
    v = view(held)
    if what == "lies":
        # a hostile writer names a key of `a` as leading back: the current one, or one that is nowhere
        if not v.current(t) or not v.current(a[0]):
            return None
        x = rotation(w, "today", v, n, t, v.readers[t] - {a[0]}, False)
        no = -1 if a[1:] == "?" else min(v.current(a[0]))
        x["names" if rule in TOLD else "says"] = [(a[0], no if rule in TOLD else frozenset([no]))]
        return commit(t, n, held, **x)
    if what == "close":
        return commit(t, n, held, closes=True)
    if what == "give":
        if a in v.readers.get(t, ()) or a in things(w) and not v.current(a):
            return None
        boxes = [(k, a, to) for k in sorted(v.current(t) & opens(n, held)) for to in [seal(w, rule, v, t, a, k, False)] if to is not None]
        return commit(t, n, held, gives=[a], boxes=boxes)
    if a not in v.readers.get(t, ()):
        return None
    return commit(t, n, held, takes=[a], **rotation(w, rule, v, n, t, v.readers[t] - {a}, False))


def leak(w, c, knows):
    """Whether a box of `c` hands one of the removed a key, against the rule for boxes read over `knows`."""
    v = view(knows | {c.id})
    for k, a, to in c.boxes:
        if not to:
            continue
        t = BY_ID[k].on
        old = lambda j: BY_ID[j].on == t and j not in v.current(t)
        if a in v.readers.get(t, ()) and to <= v.current(a) and not v.lead(to, old):
            continue
        for x in w["removed"]:
            if not v.reads(x, t) and to <= opens(x, v.held):
                # the actor itself removed, which the boxer has not heard: nobody acts on a removal it has not seen
                return "" if a in v.readers.get(t, ()) else "-gone", f"{x} opens key {k} of {t}, sealed to {sorted(to)} of {a}"
    return None


CAP = 40


def settle(w, rule, state, here, gone):
    """Those `here` give each other all they hold until nobody owes anything: what they hold, or None."""
    held = frozenset().union(*(state[n] for n in here))
    leaks = []
    for _ in range(CAP):
        new = next((c for c in (act(w, rule, n, held, gone) for n in sorted(here)) if c), None)
        if new is None:
            return held, leaks
        held |= {new.id}
        if x := leak(w, new, past(new.held)):
            x[0] or leaks.append(x)
    return None, leaks


def reads_all(w, here, held):
    v = view(held)
    return all(v.current(t) <= opens(n, held) for n in here for t in things(w) if v.reads(n, t) and any(m in here for m in w["writes"][t]))


def start(w):
    """The things as made: each a key boxed to its readers."""
    held = {n: set() for n in w["nodes"]}
    keys = {}
    for t in things(w):
        c = commit(t, "init", frozenset(), gives=w["reads"][t], key=True, boxes=[(None, a, frozenset([keys[a]] if a in things(w) else [])) for a in w["reads"][t]])
        keys[t] = c.id
        for n in w["nodes"]:
            if t not in w.get("lacks", {}).get(n, ()):
                held[n].add(c.id)
    return {n: frozenset(h) for n, h in held.items()}


def explore(w, rule, stop=True, most=400_000):
    nodes = w["nodes"]
    s0 = (tuple(start(w)[n] for n in nodes), frozenset(range(len(w["events"]))), frozenset().union(*start(w).values()))
    seen, go, found = {s0: None}, [s0], {}
    settled = set()

    def fail(kind, why, s):
        if kind not in found:
            steps = [why]
            while s is not None:
                s, step = seen[s] or (None, None)
                step and steps.append(step)
            found[kind] = steps[::-1]

    at = 0
    while at < len(go):
        s = go[at]
        at += 1
        held, left, pool = s
        state = dict(zip(nodes, held))
        for gone in [()] + [(n,) for n in nodes]:
            here = [n for n in nodes if n not in gone]
            key = (tuple(state[n] for n in here), gone)
            if key in settled:
                continue
            settled.add(key)
            rest, _ = settle(w, rule, state, here, False)
            if rest is not None and not reads_all(w, here, rest):
                fail("Waits", "all here, and a pass has not ended", s)
                rest, leaks = settle(w, rule, dict.fromkeys(here, rest), here, True)
                if leaks:
                    fail("Late", f"without {gone}, a pass ended: {leaks[0][1]}", s)
            if rest is None:
                fail("Bounded", f"without {gone}: no rest", s)
                continue
            v = view(rest)
            for n in here:
                for t in things(w):
                    if v.reads(n, t) and any(m in here for m in w["writes"][t]) and not v.current(t) <= opens(n, rest):
                        # an actor nobody here writes, whose key leads back, waits for one who does
                        stale = [a for a in things(w) if a != t and v.reads(a, t) and not any(m in here for m in w["writes"][a])]
                        fail("Reads" if not stale else "Reads-unwritten", f"without {gone}: {n} opens no current key of {t}", s)
        if stop and "Told" in found:
            break
        steps = []
        for i, n in enumerate(nodes):
            c = act(w, rule, n, held[i])
            if c:
                steps.append((i, c, left, f"{n} owes"))
                continue
            for e in left:
                if w["events"][e][0] == n and (c := event(w, rule, n, held[i], w["events"][e])):
                    steps.append((i, c, left - {e}, f"{n}: {w['events'][e][1:]}"))
            for c in pool - held[i]:
                c = BY_ID[c]
                if all(d in held[i] or BY_ID[d].on != c.on for d in c.held):
                    steps.append((i, c, left, f"{n} hears"))
        for i, c, rest, why in steps:
            if c.id not in pool and len(pool) >= w["most"]:
                continue
            to = (held[:i] + (held[i] | {c.id},) + held[i + 1:], rest, pool | {c.id})
            line = (f"{why}: commit {c.id} on {c.on} by {c.by}: gives {sorted(c.gives)} takes {sorted(c.takes)}{' closes' if c.closes else ''}{f' key {c.id} over {sorted(c.over)}' if c.key else ''} boxes {sorted((k, a, sorted(t)) for k, a, t in c.boxes)} names {sorted(c.names)}")
            # before the state is looked up: two orders come to one state, and only one of them told the boxer late
            if c.id not in pool:
                for kind, knows in [("Told", past(c.held)), ("Any", pool)]:
                    if x := leak(w, c, knows):
                        fail(kind + x[0], f"{line}\n    {x[1]}", s)
            if to not in seen:
                seen[to] = (s, line)
                go.append(to)
        if len(seen) > most:
            found["cut"] = [f"cut at {len(seen)} states"]
            break
    return found, len(seen)


def world(things_, reads, writes, events, most, removed="A", **more):
    # an actor stands before what it reads
    nodes = sorted({n for ws in writes.values() for n in ws} | set(more.pop("readers", "")))
    return dict(things=things_, reads=reads, writes=writes, events=events, most=most, removed=removed, nodes=nodes, **more)


WORLDS = {
    # the case found: M reads T, and T is given M; D writes both
    "ring2": world("MT", {"M": "DR", "T": ["A", "B", "D", "M"]}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A")], 9, readers="R"),
    # ... D does not write M: W does
    "ring2-apart": world("MT", {"M": "DW", "T": ["A", "B", "D", "M"]}, {"M": "W", "T": "DB"}, [("W", "give", "M", "T"), ("D", "take", "T", "A")], 8),
    # M made a key since, which B has not heard of
    "ring2-older": world("MT", {"M": ["D", "R", "X"], "T": ["A", "B", "D", "M"]}, {"M": "D", "T": "DB"}, [("D", "take", "M", "X"), ("D", "give", "M", "T"), ("D", "take", "T", "A")], 10, readers="R"),
    # the rotation's author holds nothing of M
    "lacks": world("MT", {"M": "DW", "T": ["A", "B", "D", "M"]}, {"M": "W", "T": "DB"}, [("W", "give", "M", "T"), ("D", "take", "T", "A")], 8, lacks={"D": "M"}),
    # T is read by M, that by N, that by T
    "ring3": world("NMT", {"N": "DR", "M": ["D", "N"], "T": ["A", "B", "D", "M"]}, {"N": "D", "M": "D", "T": "DB"}, [("D", "give", "N", "T"), ("D", "take", "T", "A")], 9, readers="R"),
    # ... and M rotated by F, that knows neither removal nor that N is read by T
    "ring3-rotated": world("NMT", {"N": "DF", "M": ["D", "F", "N", "X"], "T": ["A", "B", "D", "M"]}, {"N": "D", "M": "F", "T": "DB"}, [("D", "give", "N", "T"), ("D", "take", "T", "A"), ("F", "take", "M", "X")], 8),
    # no ring: A is removed from M, and B, told of M's new key by T's, removes another
    "below": world("MT", {"M": "ADR", "T": ["B", "D", "M", "X"]}, {"M": "D", "T": "DB"}, [("D", "take", "M", "A"), ("B", "take", "T", "X")], 8, readers="R"),
    # two removals from T apart
    "two": world("MT", {"M": "DR", "T": ["A", "B", "C", "D", "M"]}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A"), ("B", "take", "T", "C")], 8, removed="AC", readers="R"),
    # M closed beside the removal
    "closed": world("MT", {"M": "DR", "T": ["A", "B", "D", "M"]}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A"), ("D", "close", "M", None)], 9, readers="R"),
    # B gives M read on T, not having heard
    "given": world("MT", {"M": "DBR", "T": ["A", "B", "D"]}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A"), ("B", "give", "T", "M")], 8, readers="R"),
    # H, a writer of T, names M's key, which leads nowhere; and one that is nowhere
    "lie": world("MT", {"M": "DR", "T": ["B", "D", "H", "M"]}, {"M": "D", "T": "DBH"}, [("H", "lies", "T", "M")], 8, readers="R"),
    "lie-nowhere": world("MT", {"M": "DR", "T": ["B", "D", "H", "M"]}, {"M": "D", "T": "DBH"}, [("H", "lies", "T", "M?")], 8, readers="R"),
    # the milder case: a key without a box for A's actor, and A removed by one that has not heard of the key
    "late": world("PT", {"P": "AW", "T": ["B", "D", "W", "X"]}, {"P": "W", "T": "DBW"}, [("W", "give", "T", "P"), ("D", "take", "T", "X"), ("W", "take", "T", "P")], 8, lacks={"D": "P"}),
}


def cell(x):
    found, n = explore(WORLDS[x[0]], x[1], stop=False, most=x[2])
    return " ".join(sorted(found)) + f" {n}"


# where each rule fails `Told` or `Reads`; no rule fails `Bounded`
FAILS = {
    "today": {"Told": "ring2 ring2-apart ring2-older lacks ring3 ring3-rotated below two closed given"},
    "told": {"Told": "given"},
    "told-near": {"Told": "ring3-rotated given"},
    "told-once": {"Told": "ring2-apart lacks below given"},
    "told-nomark": {"Told": "given", "Told-gone": "closed"},
    "told-idle": {"Told": "given", "Reads": "ring2-apart ring2-older lacks ring3-rotated below two lie"},
    "names-alone": {"Told": "ring2-apart ring2-older lacks below given"},
    "commits": {"Told": "ring2-apart lacks below given"},
    "commits-all": {"Told": "given"},
}


def main():
    if len(sys.argv) == 3:
        found, n = explore(WORLDS[sys.argv[2]], sys.argv[1])
        for k, steps in found.items():
            print(k)
            for s in steps:
                print("   ", s)
        return
    from multiprocessing import Pool
    most = int(sys.argv[1]) if len(sys.argv) == 2 else 60_000
    with Pool(8) as p:
        jobs = [(n, r, most) for n in WORLDS for r in RULES]
        out = dict(zip(jobs, p.map(cell, jobs, chunksize=1)))
    print("| world |", " | ".join(RULES), "|")
    for n in WORLDS:
        print("|", n, "|", " | ".join(out[n, r, most] for r in RULES), "|")
    for r, fails in FAILS.items():
        for kind in ("Told", "Reads", "Bounded", "cut") + (("Told-gone",) if "Told-gone" in fails else ()):
            got = {n for n in WORLDS if kind in out[n, r, most].split()}
            if got != set(fails.get(kind, "").split()):
                print(f"UNEXPECTED: {r} fails {kind} in {sorted(got)}")


if __name__ == "__main__":
    main()
