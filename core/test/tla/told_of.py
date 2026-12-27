"""Whom a key may be sealed to by a writer that has not heard all (spec/keys.md §6 Seal, Left out).

Things read each other, and nodes hold any part of each thing's role commits, handed on in any order but a
thing's own (a commit goes with what its author held of its thing, spec/commits.md §2 Basis). Whoever is to hand
something on may keep it back: a state where it has not come is a state looked at. A node acts at once on whatever
it holds, with no wait. A party removed hears every commit and opens all it can of all of it.

`Told` (at each box written): the rule for boxes, read over all its writer was *told of*, allows the box, or no
removed party opens the key by it. Told of: what it holds, and what the author of each of those held that may still
write its thing.
`Told-gone`: the same where what refuses it is that the actor boxed was itself removed, which the writer does not hold.
`Any`, `Any-gone`: the same over all written anywhere. No rule keeps it: it shows what is left open.
`Waits`: those here have given each other all they hold, nobody owes anything, and a reader opens no current key.
Then a pass ends (what is told of and not held is nowhere):
`Late`: a box written since fails `Told`.
`Reads`: a reader still opens no current key. `Reads-unwritten`: ... and some actor on its way has no writer here.
`Prompt`, `Healed`: with every act done and heard by all, and all here, one does not before the pass, or after it.
A thing a hostile writer still writes (`harmed`) is not asked of. Asked with everyone here and with each node gone.
In a fork each node reads by its side (`sides`), which it never changes. `Bounded`: they come to rest.

    python3 told_of.py [STATES]   every world under every rule, against `FAILS`
    python3 told_of.py RULE WORLD the failure, step by step
"""
import sys
from functools import lru_cache

KEPT = ("kept", "kept-idle", "kept-dropped", "kept-over", "kept-current", "kept-retold", "kept-anyone", "kept-others", "kept-side", "kept-nomade")
TOLD = ("told",) + KEPT
COMMITS_ = ("commits-all",)
RULES = {
    "today": "a writer goes by what it holds",
    "kept": "the rule proposed: a rotation names, for each actor it leaves out, the keys on a way back from it by the "
            "records its author holds, each with what it is sealed to (a closed one: its current keys, as sealed to the "
            "keys superseded). For that thing alone, a name is read as a box, and an actor is left out while a commit tells of a key of it "
            "not heard of. What a commit tells stands while its author writes the thing, on whichever side of a fork. "
            "Once a pass has ended, an actor rotates for a key of it still named by a thing it reads",
    "kept-idle": "... an actor whose current key is named not rotating for it",
    "kept-dropped": "... what a commit tells of an actor gone once a later one boxes that actor: parts dropped at once",
    "kept-over": "... naming no key it is sealed to: read as sealed to every key the rotation superseded",
    "kept-current": "... read from the commits of current keys alone",
    "kept-retold": "... a rotation naming again what it was told",
    "kept-anyone": "... also where the author writes the thing no more",
    "kept-others": "... a name read for every thing",
    "kept-side": "... what stands on the node's own side of a fork alone",
    "kept-nomade": "... a closed actor's keys not named",
    "told": "names retold by each rotation, read for every thing, whoever wrote them; an actor named rotates for it; a "
            "mark of a close not heard of leaves its actor out",
    "commits-all": "a rotation names the role commits it held of every reading actor and of those on the way back, and "
                   "nobody seals to these before it holds them",
    "after": "a box is added only at a key of the actor made by one that held the key boxed; nothing is named",
}


class C:
    """A role commit. `held`: all its author held, of every thing; `side`: its author's in a fork."""
    __slots__ = ("id", "on", "by", "held", "gives", "takes", "closes", "key", "over", "boxes", "names", "marks", "says", "side")


COMMITS = {}
SIDES = {}
BY_ID = []


def commit(on, by, held, gives=(), takes=(), closes=False, key=False, over=(), boxes=(), names=(), marks=(), says=()):
    c = (on, by, held, frozenset(gives), frozenset(takes), closes, key, frozenset(over), frozenset(boxes), frozenset(names), frozenset(marks), frozenset(says), SIDES.get(by))
    if c not in COMMITS:
        o = C()
        o.id = len(BY_ID)
        o.on, o.by, o.held, o.gives, o.takes, o.closes, o.key, o.over, o.boxes, o.names, o.marks, o.says, o.side = c
        # the key a commit makes is named by the commit; a box is (key or None for its own, actor, keys sealed to)
        o.boxes = frozenset((o.id if k is None else k, a, to) for k, a, to in o.boxes)
        COMMITS[c] = o
        BY_ID.append(o)
    return COMMITS[c]


def told_to(c):
    """What the author of `c` was told of by whoever still writes, on whichever side of a fork."""
    v, out = view(c.held, c.side), set(c.held)
    for d in c.held:
        d = BY_ID[d]
        if d.by == "init" or d.by in v.readers.get(d.on, ()) or d.id in v.fell:
            out |= d.held
    return frozenset(out)


class View:
    """What a set of held commits says."""

    def __init__(self, held, side=None):
        self.held = held
        self.side = side
        every = [BY_ID[c] for c in sorted(held)]
        # two removals of each other's authors, neither holding the other: `side` names whose stands
        lost = {c.id for c in every for d in every if c.on == d.on and d.by in c.takes and c.by in d.takes
                and c.id not in d.held and d.id not in c.held and c.by != side} if side else set()
        # what rests on a removal that fell, and what the removed one made that its remover had not received
        won = [d for d in every for c in lost if BY_ID[c].by in d.takes and d.on == BY_ID[c].on and d.id not in lost]
        self.fell = lost | {c.id for c in every if any(BY_ID[x].on == c.on and x in c.held and x not in view(c.held, c.side).fell for x in lost)
                            or any(c.by in d.takes and c.on == d.on and c.id not in d.held for d in won)}
        cs = [c for c in every if c.id not in self.fell]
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
        # nor does a key whose own commit boxes it to a key that does not count
        while bad := [c for c in counts if any(j in held and not any(d.id == j for d in counts) for _, _, to in c.boxes for j in to)]:
            counts = [c for c in counts if c not in bad]
        self.over = {k for c in counts for k in c.over}
        self.recs = {}
        for c in counts:
            self.recs.setdefault(c.on, set()).add(c.id)
        self.boxes = {}
        self.fails = held - {c.id for c in counts}
        # what is named as leading back: read as sealed to the keys superseded there
        self.tells = {}
        self.every = every
        for c in every:
            for _, _, j, to in c.names:
                self.tells.setdefault(j, set()).update(to)
        for c in cs:
            for k, a, to in c.boxes:
                if self.there(to):
                    self.boxes.setdefault(k, set()).add((a, to))

    def there(self, to):
        """Whether a box sealed to `to` is read: one sealed to a key that does not count is not."""
        return not (to & self.fails)

    def current(self, t):
        return frozenset(k for k in self.recs.get(t, ()) if k not in self.over)

    def heard(self, k):
        return k in self.held or k in self.over

    def telling(self, t, rule):
        """What the commits on `t` tell: (the commit, the actor told of, a key of it or on its way, whether named)."""
        cs = [c for c in self.every if c.on == t and (rule != "kept-side" or c.id not in self.fell)]
        if rule == "kept-current":
            cs = [c for c in cs if c.id in self.current(t)]
        reads = self.readers.get(t, set())
        # on another side its author may still write
        writes = lambda c: rule == "kept-anyone" or c.by in reads or c.by == "init" or c.id in self.fell
        ends = lambda c, a: rule == "kept-dropped" and any(c.id in d.held and d.id not in self.fell and any(b == a for _, b, _ in d.boxes) for d in cs)
        out = {(c, a, j, False) for c in cs if writes(c) for _, a, to in c.boxes for j in to if not ends(c, a)}
        return out | {(c, a, j, to) for c in cs if writes(c) for a, _, j, to in c.names if not ends(c, a)}

    def lead(self, keys, stop, tells=False):
        """The keys on a way from `keys` to one `stop` takes, those between with their ends, the last aside."""
        seen, go, back = set(keys), list(keys), {}
        while go:
            k = go.pop()
            for to in [to for _, to in self.boxes.get(k, ())] + [(self.tells if tells is True else tells or {}).get(k, ())]:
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
def view(held, side=None):
    return View(held, side)


@lru_cache(None)
def named(held, side, t, rule):
    """The keys named on `t`, each with those it is read as sealed to."""
    out = {}
    for _, _, j, to in view(held, side).telling(t, rule):
        if to and view(held, side).there(to):
            out.setdefault(j, set()).update(to)
    return out


def ways(rule, v, t):
    """What is read beside the records, of whom a key of `t` may be sealed to."""
    if rule in ("told", "kept-others"):
        return True
    return named(v.held, v.side, t, rule) if rule in KEPT else False


@lru_cache(None)
def opens(who, held):
    """Every key `who` opens by the boxes of `held`."""
    boxes, out = [b for c in held for b in BY_ID[c].boxes], set()
    while True:
        new = {k for k, a, to in boxes if k not in out and (a == who or to and to <= out)}
        if not new:
            return frozenset(out)
        out |= new


def things(w):
    return w["things"]


def told(v, t):
    """The keys of actors that the current keys of `t` tell of, each with its actor."""
    out = set()
    for k in v.current(t):
        out |= {(m, j) for m, _, j, _ in BY_ID[k].names} | {(a, j) for a, to in v.boxes.get(k, ()) for j in to}
    return out


def seal(w, rule, v, t, a, k, gone):
    """The keys of actor `a` that key `k` of `t` (None: one being made) is sealed to; None where it is left out.
    `gone`: a pass has ended, and what is not held is nowhere."""
    if a not in things(w):
        return frozenset()
    to = v.current(a)
    old = lambda j: j >= 0 and BY_ID[j].on == t and (k is None or j not in v.current(t))
    if not to or v.lead(to, old, ways(rule, v, t)):
        return None
    if not gone:
        if rule in KEPT and any(b == a and not v.heard(j) for _, b, j, _ in v.telling(t, rule)):
            return None
        if rule == "told" and any(b == a and not v.heard(j) for b, j in told(v, t)):
            return None
        if rule in ("told",) + COMMITS_ and a not in v.closed and any(a in BY_ID[c].marks for c in v.held if BY_ID[c].on == t):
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
            way = v.lead(v.current(a), old, ways("told" if rule in ("told", "kept-retold") else "today", v, t))
            sealed = lambda j: frozenset(over) if rule in ("told", "kept-retold", "kept-over") else frozenset(x for _, to in v.boxes.get(j, ()) for x in to if x in way or old(x))
            names |= {(a, BY_ID[j].on, j, sealed(j)) for j in way if BY_ID[j].on != t}
            if rule in ("told", "kept-retold"):
                names |= {(b, b, j, frozenset(over)) for b, j in told(v, t) if b == a and not v.heard(j) and not gone}
        if rule in COMMITS_ and (to is None or rule == "commits-all"):
            on = {BY_ID[j].on for j in v.lead(v.current(a), old)} | {a}
            on -= {t}
            says |= {(b, frozenset(c for c in v.held if BY_ID[c].on in on)) for b in on}
            says |= {(b, c) for k in over for b, c in BY_ID[k].says if b == a and not gone}
    marks = {a for c in v.held for a in BY_ID[c].gives if BY_ID[c].on == t and a in v.closed}
    if rule in KEPT and rule != "kept-nomade":
        names |= {(a, a, j, frozenset(over)) for a in marks for j in v.current(a)}
    return dict(key=True, over=over, boxes=boxes, names=names, marks=marks, says=says)


def due(w, rule, v, n, t, gone):
    if not writes(w, v, n, t):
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
    if rule in KEPT and rule != "kept-idle" and gone and any(to and j in cur for x in things(w) if x != t and v.reads(t, x) for _, _, j, to in v.telling(x, rule)):
        return True
    return rule == "told" and any(j in cur for x in things(w) if t in v.readers.get(x, ()) for k in v.current(x) for _, _, j, _ in BY_ID[k].names)


def writes(w, v, n, t):
    return n in w["writes"][t] and n in v.readers.get(t, ())


def side(w, n):
    return w.get("sides", {}).get(n)


def act(w, rule, n, held, gone=False):
    """What node `n` owes first, holding `held`: a commit, or None."""
    v = view(held, side(w, n))
    for t in things(w):
        if due(w, rule, v, n, t, gone):
            return commit(t, n, held, **rotation(w, rule, v, n, t, v.readers.get(t, ()), gone))
    mine = opens(n, held)
    for t in things(w):
        if writes(w, v, n, t):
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
    v = view(held, side(w, n))
    if not writes(w, v, n, t):
        return None
    if what == "lies":
        # a hostile writer names a key of `a` as leading back: the current one, or one that is nowhere
        if not v.current(t) or not v.current(a[0]):
            return None
        x = rotation(w, "today", v, n, t, v.readers[t] - {a[0]}, False)
        no = -1 if a[1:] == "?" else min(v.current(a[0]))
        x["names" if rule in TOLD else "says"] = [(a[0], a[0], no, frozenset(x["over"])) if rule in TOLD else (a[0], frozenset([no]))]
        return commit(t, n, held, **x)
    if what == "close":
        return commit(t, n, held, closes=True)
    if what == "give":
        if a in v.readers.get(t, ()) or a in things(w) and not v.current(a):
            return None
        boxes = [(k, a, to) for k in sorted(v.current(t) & opens(n, held)) for to in [seal(w, rule, v, t, a, k, False)] if to is not None]
        return commit(t, n, held, gives=[a], boxes=boxes)
    if not set(a) <= v.readers.get(t, set()):
        return None
    return commit(t, n, held, takes=a, **rotation(w, rule, v, n, t, v.readers[t] - set(a), False))


def leak(w, c, knows):
    """Whether a box of `c` hands one of the removed a key, against the rule for boxes read over `knows`."""
    v = view(knows | {c.id}, side(w, c.by))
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
        if x := leak(w, new, told_to(new)):
            x[0] or leaks.append(x)
    return None, leaks


def wrote(w, v, here, t):
    """Whether one of those here, on this side, writes `t`."""
    return any(m in here and side(w, m) == v.side and writes(w, v, m, t) for m in w["writes"][t])


def reads_all(w, here, held):
    """Whether each reader here of a thing written here opens it."""
    return all(v.current(t) <= opens(n, held) for n in here for v in [view(held, side(w, n))] for t in things(w) if t not in w.get("harmed", ()) and v.reads(n, t) and wrote(w, v, here, t))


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
    SIDES.clear()
    SIDES.update(w.get("sides", {}))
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
                if not left and not gone and rest == pool:
                    fail("Prompt", "all done and heard, and a reader waits for a pass", s)
                rest, leaks = settle(w, rule, dict.fromkeys(here, rest), here, True)
                if leaks:
                    fail("Late", f"without {gone}, a pass ended: {leaks[0][1]}", s)
            if rest is None:
                fail("Bounded", f"without {gone}: no rest", s)
                continue
            for n in here:
                v = view(rest, side(w, n))
                for t in things(w):
                    if t in w.get("harmed", ()):
                        continue
                    if v.reads(n, t) and wrote(w, v, here, t) and not v.current(t) <= opens(n, rest):
                        # an actor nobody here writes, whose key leads back, waits for one who does
                        stale = [a for a in things(w) if a != t and v.reads(a, t) and not wrote(w, v, here, a)]
                        if not left and not gone and rest == pool:
                            fail("Healed", f"all done and heard: {n} opens no current key of {t}", s)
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
                for kind, knows in [("Told", told_to(c)), ("Any", pool)]:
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
    # ... C writes M too, and D is gone with what it gave
    "ring2-two": world("MT", {"M": "CD", "T": ["A", "B", "D", "M"]}, {"M": "CD", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A")], 9),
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
    # M is taken from T and given read again by B, that knows only what T tells
    "regrant": world("MT", {"M": "DR", "T": ["A", "B", "D", "M"]}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A"), ("D", "take", "T", "M"), ("B", "give", "T", "M")], 8, readers="R"),
    # H, a writer of T, names M's key, which leads nowhere; and one that is nowhere
    "lie": world("MT", {"M": "DR", "T": ["B", "D", "H", "M"]}, {"M": "D", "T": "DBH"}, [("H", "lies", "T", "M")], 8, readers="R"),
    "lie-nowhere": world("MT", {"M": "DR", "T": ["B", "D", "H", "M"]}, {"M": "D", "T": "DBH"}, [("H", "lies", "T", "M?")], 8, readers="R"),
    # ... a second thing read by M: what T tells is not read there
    "beside": world("MTU", {"M": "ADR", "T": ["B", "D", "M"], "U": ["B", "D", "M", "X"]}, {"M": "D", "T": "DB", "U": "DB"}, [("D", "take", "M", "A"), ("B", "take", "U", "X")], 8, readers="R"),
    # H lies, and is removed; nobody writes M any more
    "lie-removed": world("MT", {"M": "R", "T": ["B", "D", "H", "M"]}, {"M": "", "T": "DBH"}, [("H", "lies", "T", "M"), ("D", "take", "T", "H")], 9, readers="R", removed="H"),
    # M is read by N; H names N's key on a thing S read by M, and M is rotated: S's writer has no say on M
    "lie-other": world("NMS", {"N": "WR", "M": ["D", "N", "X"], "S": ["H", "M"]}, {"N": "W", "M": "D", "S": "H"}, [("H", "lies", "S", "N"), ("D", "take", "M", "X")], 8, readers="R", removed="X", harmed="S"),
    # D and E remove each other from T; E holds nothing of M, and B, on E's side, holds what D's rotation tells
    "fork": world("MT", {"M": "CD", "T": ["A", "B", "D", "E", "M"]}, {"M": "CD", "T": "DEB"}, [("D", "give", "M", "T"), ("D", "take", "T", "E"), ("E", "take", "T", "AD")], 8, lacks={"E": "M"}, sides={"D": "D", "C": "E", "B": "E", "E": "E"}),
    # the milder case: a key without a box for A's actor, and A removed by one that has not heard of the key
    "late": world("PT", {"P": "AW", "T": ["B", "D", "W", "X"]}, {"P": "W", "T": "DBW"}, [("W", "give", "T", "P"), ("D", "take", "T", "X"), ("W", "take", "T", "P")], 8, lacks={"D": "P"}),
}


def cell(x):
    found, n = explore(WORLDS[x[0]], x[1], stop=False, most=x[2])
    return " ".join(sorted(found)) + f" {n}"


# where each rule fails; no rule fails `Bounded`. `fork` is cut short: past 500,000 states without its end
OPEN = "ring3-rotated beside given regrant"
LIES = "lie lie-nowhere"
FAILS = {
    "today": {"Told": "ring2 ring2-two ring2-apart ring2-older lacks ring3 below two closed fork " + OPEN},
    "kept": {"Told": OPEN, "Prompt": LIES},
    "kept-idle": {"Told": OPEN, "Prompt": LIES, "Reads": "ring2-two lie fork", "Healed": "lie"},
    "kept-dropped": {"Told": OPEN, "Prompt": LIES},
    "kept-over": {"Told": OPEN, "Prompt": "fork lie lie-nowhere regrant ring2-older ring2-two ring3-rotated two"},
    "kept-current": {"Told": "ring2-apart ring2-older lacks below two fork " + OPEN, "Prompt": LIES, "Told-gone": "closed"},
    "kept-retold": {"Told": OPEN, "Prompt": "below beside fork lacks lie lie-nowhere lie-removed regrant ring2-apart ring2-older ring2-two ring3-rotated two", "Healed": "lie-removed"},
    "kept-anyone": {"Told": OPEN, "Prompt": "lie lie-nowhere lie-removed", "Healed": "lie-removed"},
    "kept-others": {"Told": "beside given regrant", "Prompt": "fork lie lie-nowhere lie-other lie-removed", "Healed": "lie-removed"},
    "kept-side": {"Told": "fork " + OPEN, "Prompt": LIES},
    "kept-nomade": {"Told": OPEN, "Prompt": LIES, "Told-gone": "closed"},
    "told": {"Told": "beside given regrant", "Prompt": "lie-nowhere lie-removed", "Reads": "fork", "Healed": "lie-removed"},
    "commits-all": {"Told": "given regrant fork", "Prompt": "lie-nowhere"},
    "after": {"Told": "ring2-older below beside", "Reads": "closed fork given lacks lie lie-nowhere regrant ring2 ring2-apart ring2-older ring2-two ring3 ring3-rotated two",
              "Prompt": "fork given lacks lie lie-nowhere regrant ring2-older ring3-rotated two", "Healed": "fork given lacks lie lie-nowhere regrant ring2-older ring3-rotated two"},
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
    most = int(sys.argv[1]) if len(sys.argv) == 2 else 31_000
    with Pool(8) as p:
        jobs = [(n, r, most) for n in WORLDS for r in RULES]
        out = dict(zip(jobs, p.map(cell, jobs, chunksize=1)))
    print("| world |", " | ".join(RULES), "|")
    for n in WORLDS:
        print("|", n, "|", " | ".join(out[n, r, most] for r in RULES), "|")
    for r, fails in FAILS.items():
        for kind in ("Told", "Reads", "Prompt", "Healed", "Bounded") + (("Told-gone",) if "Told-gone" in fails else ()):
            got = {n for n in WORLDS if kind in out[n, r, most].split()}
            if got != set(fails.get(kind, "").split()):
                print(f"UNEXPECTED: {r} fails {kind} in {sorted(got)}")


if __name__ == "__main__":
    main()
