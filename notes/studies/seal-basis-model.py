"""What a role commit that seals names of the things it read to seal (notes/studies/role-loops.md): with hostile
names, spent parts gone at some nodes, a node that changes sides, and coming to rest one step at a time.

TAKE  own     a role commit is taken once what its author held of its own thing is held
      whole   ... and what it held of each thing whose keys it read to seal, by the names that nothing named reaches
      loose   ... a name of any commit held will do, also of a thing its own does not reach
UNHEARD  void  a seal to a key not heard of is not there
         old   it is there, and the key it is at is replaced
         wait  it is there, and is due once a pass has ended

STRIP    no       spent parts stay
         any      a role commit is taken without the parts that went elsewhere as spent
         shown    ... only once headers it was shown, pending ones among them, supersede every key it wrote at
         loops    ... and what seals a thing's key to one that it ever had a role on is kept
REACH    held     the units of actors are synced by the grants held
         pending  ... and by those of a commit that pends

LEFT     back     an actor is left out while its keys lead back to an old key, by the parts held
         known    ... in a loop, while a key of it was made not knowing a revoke held on a thing of the loop; such a key is due
         both     ... for either
         grants   ... knowing the grants that make the loop too
         asked, gasked   both and grants, such a key due where its thing lacks a seal in the loop
         idle, gidle   both and grants, such a key not due for it

`Told`, `Any`: as in core/test/tla/told_of.py. `Pends`: an honest node cannot take what another honest one holds.
`Bounded`: no rest though nodes hear before they write; `Early`: none where they write before.

    python3 seal-basis-model.py [STATES]   every world, or those WORLDS names; 10 minutes at 6000
    python3 seal-basis-model.py TAKE UNHEARD STRIP REACH LEFT WORLD [STATES]   the failures, step by step
"""
import os
import random
import sys
from functools import lru_cache

TAKE, UNHEARD, STRIP, REACH = "whole", "old", "any", "pending"
LEFT = "gasked"
OPTS = ("TAKE", "UNHEARD", "STRIP", "REACH", "LEFT")
BY_ID, SEEN, THINGS = [], {}, set()


class C:
    __slots__ = ("id", "on", "by", "held", "gone", "side", "gives", "takes", "closes", "key", "over", "seals", "marks", "names")


def reset():
    BY_ID.clear(); SEEN.clear()
    for f in (view, opens, closure, told_to, scope): f.cache_clear()


def commit(on, by, st, gives=(), takes=(), closes=False, key=False, over=(), seals=(), marks=(), walked=(), junk=()):
    held, gone, side = st
    c = (on, by, held, gone, side, frozenset(gives), frozenset(takes), closes, key, frozenset(over), frozenset(seals), frozenset(marks), frozenset(walked), frozenset(junk))
    if c not in SEEN:
        o = C(); o.id = len(BY_ID)
        o.on, o.by, o.held, o.gone, o.side, o.gives, o.takes, o.closes, o.key, o.over, o.seals, o.marks = c[:12]
        o.seals = frozenset((o.id if k is None else k, a, to) for k, a, to in o.seals)
        own = {d for d in held if BY_ID[d].on == on}
        own -= {e for d in own for e in closure(d) if e != d}
        far = set() if TAKE == "own" else {d for d in held if BY_ID[d].on in walked and BY_ID[d].on != on}
        far -= {e for d in own | far for e in closure(d) if e != d}
        o.names = frozenset(own | far | set(junk))
        SEEN[c] = o; BY_ID.append(o)
    return SEEN[c]


@lru_cache(None)
def closure(c):
    if c < 0: return frozenset([c])
    return frozenset([c]).union(*(closure(d) for d in BY_ID[c].names))


class View:
    def __init__(self, st):
        self.st = held, gone, side = st
        self.stales = {}
        every = self.every = [BY_ID[c] for c in sorted(held)]
        lost = {c.id for c in every for d in every if c.on == d.on and d.by in c.takes and c.by in d.takes
                and c.id not in d.held and d.id not in c.held and c.by != side} if side else set()
        won = [d for d in every for c in lost if BY_ID[c].by in d.takes and d.on == BY_ID[c].on and d.id not in lost]
        self.fell = lost | {c.id for c in every if any(BY_ID[x].on == c.on and x in c.held and x not in view((c.held, c.gone, c.side)).fell for x in lost)
                            or any(c.by in d.takes and c.on == d.on and c.id not in d.held for d in won)}
        cs = [c for c in every if c.id not in self.fell]
        self.closed = {c.on for c in cs if c.closes}
        self.readers = {}
        for c in cs:
            r = self.readers.setdefault(c.on, set())
            for a in c.gives:
                if not any(a in d.takes and d.on == c.on and c.id in d.held for d in cs): r.add(a)
        for r in self.readers.values(): r -= self.closed
        counts = [c for c in cs if c.key and c.id not in gone and c.marks <= self.closed]
        shown = {c.id for c in every if c.key and c.id not in gone}
        while bad := [c for c in counts if any(j in shown and not any(d.id == j for d in counts) for _, _, to in c.seals for j in to)]:
            counts = [c for c in counts if c not in bad]
        self.fails = shown - {c.id for c in counts}
        # a header says what it supersedes though its parts are gone
        self.over = {k for c in counts + [c for c in cs if c.id in gone] for k in c.over}
        self.recs = {}
        for c in counts: self.recs.setdefault(c.on, set()).add(c.id)
        self.known = {c.id for c in counts} | self.over
        self.seals = {}
        for c in cs:
            if c.id in gone: continue
            for k, a, to in c.seals:
                if to & self.fails or UNHEARD == "void" and not to <= self.known: continue
                self.seals.setdefault(k, set()).add((a, to))

    def current(self, t): return frozenset(k for k in self.recs.get(t, ()) if k not in self.over)

    def walk(self, keys):
        """Every key on the way from `keys`, by what each is sealed to."""
        seen, go = set(keys), list(keys)
        while go:
            for _, to in self.seals.get(go.pop(), ()):
                for j in to - seen:
                    seen.add(j); go.append(j)
        return seen

    def reach(self, t):
        """The things whose role commits whoever holds `t` syncs."""
        seen, go = {t}, [t]
        while go:
            t = go.pop()
            for c in self.every:
                if c.on == t:
                    for a in c.gives - seen:
                        seen.add(a); go.append(a)
        return seen

    def below(self, t):
        """The things that read `t`, directly or through others."""
        seen, go = set(), [t]
        while go:
            for a in self.readers.get(go.pop(), ()):
                if a in THINGS and a not in seen: seen.add(a); go.append(a)
        return seen

    def stale(self, t):
        """The current keys of `t` made not knowing a revoke held on a thing in a loop with it."""
        if t not in self.stales:
            loop = {x for x in self.below(t) if t in self.below(x)}
            turns = {c.id for c in self.every if c.id not in self.fell and c.on in loop | {t} and (c.takes or c.closes or LEFT in ("grants", "gidle", "gasked") and c.by != "init" and c.gives & (loop | {t}))} if loop else set()
            self.stales[t] = {k for k in self.current(t) if not turns <= closure(k)}
        return self.stales[t]

    def reads(self, who, t):
        seen, go = {t}, [t]
        while go:
            for a in self.readers.get(go.pop(), ()):
                if a == who: return True
                if a not in seen: seen.add(a); go.append(a)
        return False


@lru_cache(300_000)
def view(st): return View(st)


@lru_cache(300_000)
def opens(who, held):
    seals, out = [s for c in held for s in BY_ID[c].seals], {c for c in held if BY_ID[c].key and BY_ID[c].by == who}
    while new := {k for k, a, to in seals if k not in out and (a == who or to and to <= out)}: out |= new
    return frozenset(out)


@lru_cache(300_000)
def told_to(cid):
    c = BY_ID[cid]; v, out = view((c.held, c.gone, c.side)), set(c.held)
    for d in c.held:
        d = BY_ID[d]
        if d.by == "init" or d.by in v.readers.get(d.on, ()) or d.id in v.fell: out |= d.held
    return frozenset(out)


def writes(w, v, n, t): return n in w["writes"].get(t, ()) and n in v.readers.get(t, ())


def seal(w, v, t, a, k, revokes=False):
    if a not in w["things"]: return frozenset()
    to = v.current(a)
    if LEFT != "back" and t in v.below(a) and (revokes or v.stale(a)): return None
    if not to or LEFT != "known" and any(BY_ID[j].on == t and (k is None or j not in v.current(t)) for j in v.walk(to)): return None
    return to


def walked(w, v, readers):
    if LEFT != "back":
        on = {a for a in readers if a in w["things"]}
        return on.union(*(v.below(a) for a in on))
    ks = {j for a in readers if a in w["things"] for j in v.current(a)}
    return {a for a in readers if a in w["things"]} | {BY_ID[j].on for j in v.walk(ks)}


def rotation(w, v, t, readers, revokes=False):
    s = [(None, a, to) for a in sorted(readers) for to in [seal(w, v, t, a, None, revokes)] if to is not None]
    marks = {a for c in v.every for a in c.gives if c.on == t and a in v.closed}
    return dict(key=True, over=v.current(t), seals=s, marks=marks, walked=walked(w, v, readers) | marks)


def mine(n, st): return opens(n, st[0] - st[1])


def due(w, v, n, t, passed):
    if not writes(w, v, n, t): return False
    cur, rs = v.current(t), v.readers.get(t, ())
    if not cur or not cur <= mine(n, v.st): return True
    if LEFT in ("known", "both", "grants") and v.stale(t): return True
    if LEFT in ("asked", "gasked") and v.stale(t) and any(t in v.readers.get(y, ()) and not any(a == t for a, _ in v.seals.get(k, ())) for y in v.below(t) if t in v.below(y) for k in v.current(y)): return True
    for k in cur:
        if BY_ID[k].by != "init" and not v.reads(BY_ID[k].by, t): return True
        for a, to in v.seals.get(k, ()):
            if a not in rs or any(j not in v.current(a) and (j in v.known or passed or UNHEARD == "old") for j in to): return True
    return False


def act(w, n, st, passed=False):
    v = view(st)
    for t in w["things"]:
        if due(w, v, n, t, passed): return commit(t, n, st, **rotation(w, v, t, v.readers.get(t, ())))
    for t in w["things"]:
        if writes(w, v, n, t):
            add = [(k, a, to) for k in sorted(v.current(t) & mine(n, st)) for a in sorted(v.readers.get(t, ()))
                   if not any(b == a for b, _ in v.seals.get(k, ())) for to in [seal(w, v, t, a, k)] if to is not None]
            if add: return commit(t, n, st, seals=add, walked=walked(w, v, {a for _, a, _ in add}))
    return None


def event(w, n, st, e):
    """A commit, a new side, or None where it cannot be."""
    _, what, t, a = e
    v = view(st)
    if what == "side": return t if v.fell or st[2] != t and view((st[0], st[1], t)).fell else None
    if not writes(w, v, n, t): return None
    if what == "junk": return commit(t, n, st, **rotation(w, v, t, v.readers[t]), junk=[-1])
    if what == "far":    # names a commit of a thing `t` does not reach
        x = [c.id for c in v.every if c.on == a]
        return commit(t, n, st, **rotation(w, v, t, v.readers[t]), junk=x[-1:]) if x else None
    if what == "false":  # seals to a key of `a` that is nowhere
        x = rotation(w, v, t, v.readers[t] - {a}); x["seals"].append((None, a, frozenset([-1])))
        return commit(t, n, st, **x)
    if what == "close": return commit(t, n, st, closes=True)
    if what == "give":
        if a in v.readers.get(t, ()) or a in w["things"] and not v.current(a): return None
        s = [(k, a, to) for k in sorted(v.current(t) & mine(n, st)) for to in [seal(w, v, t, a, k)] if to is not None]
        return commit(t, n, st, gives=[a], seals=s, walked=walked(w, v, {a}))
    if not set(a) <= v.readers.get(t, set()): return None
    return commit(t, n, st, takes=a, **rotation(w, v, t, v.readers[t] - set(a), True))


def leak(w, c, knows):
    v = view((knows | {c.id}, frozenset(), c.side))
    for k, a, to in c.seals:
        if not to or min(to) < 0: continue
        t = BY_ID[k].on
        if a in v.readers.get(t, ()) and to <= v.current(a) and not any(BY_ID[j].on == t and j not in v.current(t) for j in v.walk(to)): continue
        for x in w["removed"]:
            if not v.reads(x, t) and to <= opens(x, v.st[0]):
                return ("" if a in v.readers.get(t, ()) else "-gone"), f"{x} opens key {k} of {t}, sealed to {sorted(to)} of {a}"


def settle(st):
    """Parts of keys spent on every side go, and their headers stay (spec/keys.md §9)."""
    held, gone, side = st
    if STRIP == "no": return st
    while True:
        vs = [view((held, gone, s)) for s in {side} | {c.by for c in view(st).every if len(c.takes) and side}]
        shown = {c for c in held - gone if BY_ID[c].key}
        kept = set().union(*({k for t in v.recs for k in v.current(t)} | (v.fails & shown) for v in vs))
        go = list(kept)
        while go:
            k = go.pop()
            for c in held - gone:
                for q, _, to in BY_ID[c].seals:
                    if q == k:
                        new = (to & shown) - kept; kept |= new; go += new
        drop = {c for c in held - gone if (BY_ID[c].key or BY_ID[c].seals) and not ({c} if BY_ID[c].key else {k for k, _, _ in BY_ID[c].seals}) & kept}
        if STRIP == "loops": drop = {c for c in drop if not any(to and BY_ID[c].on in view(st).reach(a) for _, a, to in BY_ID[c].seals)}
        if not drop: return held, gone, side
        gone |= drop


@lru_cache(300_000)
def scope(on, ids):
    v = view((ids, frozenset(), None))
    return frozenset().union(*(v.reach(t) for t in on))


def takes_(w, n, st, cid, offered, bare=False):
    """Whether `n` may take `cid` now, `offered` being what others have for it; `bare`: without its spent parts."""
    c = BY_ID[cid]
    if cid in st[0] or not c.names <= st[0]: return False
    if c.on not in scope(frozenset(w["holds"][n]), st[0] | offered if REACH == "pending" else st[0]): return False
    if TAKE == "loose": return True
    r = View((st[0] | {cid}, st[1], None)).reach(c.on)
    return all(BY_ID[d].on in r for d in c.names)


def at(cid):
    """The keys a role commit writes at."""
    c = BY_ID[cid]
    return {cid} if c.key else {k for k, _, _ in c.seals}


def with_what_spent(st, cid, source):
    """`cid` without its parts goes with what says that they are spent: all that is taken with it from `source` at once,
    each as it has it; None where it lacks some."""
    held, gone = source[:2]
    if cid not in gone or STRIP != "shown": return {cid}
    out, go = set(), [cid]
    while go:
        x = go.pop()
        if x in out or x in st[0]: continue
        if x not in held: return None
        out.add(x); go += BY_ID[x].names
        if x in gone:
            for k in at(x) - {k for d in st[0] | out for k in BY_ID[d].over}:
                e = [d for d in held if k in BY_ID[d].over]
                if not e: return None
                go.append(min(e))
    return out


def whole(st, cid): return settle((st[0], st[1] - {cid}, st[2]))


def fetched(st, source):
    """The parts `st` lacks that `source` still has, and that are not spent by what `st` holds."""
    return [c for c in sorted(st[1] & source[0] - source[1]) if c not in whole(st, c)[1]]


def add_all(st, cids, gone): return settle((st[0] | cids, st[1] | (cids & gone), st[2]))


def add(st, cid, gone=False): return settle((st[0] | {cid}, st[1] | ({cid} if gone else frozenset()), st[2]))


def steps(w, s, honest_only=False):
    held, left, pool = s
    for i, n in enumerate(w["nodes"]):
        c = act(w, n, held[i])
        if c: yield i, c, None, left, f"{n} owes"
        else:
            for e in left:
                if w["events"][e][0] == n and (c := event(w, n, held[i], w["events"][e])):
                    yield i, (c if isinstance(c, C) else None), (c if isinstance(c, str) else None), left - {e}, f"{n}: {w['events'][e][1:]}"
        for h in held:
            for cid in fetched(held[i], h): yield i, BY_ID[cid], ("part",), left, f"{n} hears the parts of"
        for cid in sorted(pool - held[i][0]):
            if True:
                # whole or without its spent parts, as some node has it
                for g, h in {cid in h[1]: h for h in held if cid in h[0]}.items():
                    x = with_what_spent(held[i], cid, h)
                    if x == {cid} and takes_(w, n, held[i], cid, pool, g): yield i, BY_ID[cid], None, left, f"{n} hears{' the header of' if g else ''}"
                    elif x and len(x) > 1 and BY_ID[cid].on in scope(frozenset(w["holds"][n]), held[i][0] | pool): yield i, BY_ID[cid], (x, h[1]), left, f"{n} hears with {sorted(x)}"


def after(s, i, c, side, left, why):
    held, _, pool = s
    st = held[i]
    if side == ("part",): return held[:i] + (whole(st, c.id),) + held[i + 1:], left, pool
    if isinstance(side, tuple): return held[:i] + (add_all(st, *map(frozenset, side)),) + held[i + 1:], left, pool
    st = settle((st[0], st[1], side)) if side else add(st, c.id, why.endswith("header of"))
    return held[:i] + (st,) + held[i + 1:], left, pool | ({c.id} if c else set())


def line(c, why):
    if not c: return why
    return (f"{why}: {c.id} on {c.on} by {c.by}" + (f" gives {sorted(c.gives)}" if c.gives else "") + (f" takes {sorted(c.takes)}" if c.takes else "") + (" closes" if c.closes else "")
            + (f" key over {sorted(c.over)}" if c.key else "") + f" seals {sorted((k, a, sorted(t)) for k, a, t in c.seals)} names {sorted(c.names)}")


def rest(w, s, here, how, rng, cap):
    """Those of index `here` act and share, one step at a time, till nothing is left to do: the state, or why not."""
    made, passed = 0, False
    held, left, pool = list(s[0]), s[1], s[2]
    for _ in range(1200):
        opts = []
        for i in here:
            c = act(w, w["nodes"][i], held[i], passed)
            if c: opts.append((0, i, c, False))
            for j in here:
                opts += [(1, i, BY_ID[cid], None) for cid in fetched(held[i], held[j])]
                for cid in sorted(held[j][0] - held[i][0]):
                    x = with_what_spent(held[i], cid, held[j])
                    if x == {cid} and takes_(w, w["nodes"][i], held[i], cid, held[j][0], cid in held[j][1]): opts.append((1, i, BY_ID[cid], cid in held[j][1]))
                    elif x and len(x) > 1 and BY_ID[cid].on in scope(frozenset(w["holds"][w["nodes"][i]]), held[i][0] | held[j][0]): opts.append((1, i, BY_ID[cid], (frozenset(x), held[j][1])))
        if not opts:
            if passed or UNHEARD != "wait": return held, made
            passed = True; continue
        if how == "all":      # all act on what they hold, then hear one round
            acts = [o for o in opts if o[0] == 0]
        elif how == "pass":   # ... each having heard all there is
            acts = [] if any(o[0] for o in opts) else opts
        if how in ("all", "pass"):
            opts = acts or [o for o in opts if o[0]]
            do = {o[1]: o for o in opts} .values() if acts else [o for o in opts]
        elif how == "eager": do = [min(opts, key=lambda o: (o[0], rng.random()))]
        elif how == "late": do = [max(opts, key=lambda o: (o[0], rng.random()))]
        else: do = [rng.choice(opts)]
        for k, i, c, g in do:
            if k == 0: made += 1
            if g is None: held[i] = whole(held[i], c.id); continue
            if isinstance(g, tuple): held[i] = add_all(held[i], *g); continue
            if c.id not in held[i][0] and (k == 0 or takes_(w, w["nodes"][i], held[i], c.id, frozenset().union(*(held[j][0] for j in here)), g)): held[i] = add(held[i], c.id, g)
        if made > cap: return None, made
    return None, made


def start(w):
    held, keys = {n: frozenset() for n in w["nodes"]}, {}
    for t in w["things"]:
        c = commit(t, "init", (frozenset(), frozenset(), None), gives=w["reads"][t], key=True,
                   seals=[(None, a, frozenset([keys[a]] if a in keys else [])) for a in w["reads"][t] if (t, a) not in w.get("lacks", ())])
        keys[t] = c.id
    v = view((frozenset(keys.values()), frozenset(), None))
    for n in w["nodes"]:
        on = set().union(*(v.reach(t) for t in w["holds"][n]))
        held[n] = (frozenset(keys[t] for t in on if t in keys), frozenset(), w.get("sides", {}).get(n))
    return tuple(held[n] for n in w["nodes"]), frozenset(range(len(w["events"]))), frozenset(keys.values())


def judge(w, s, fail, rng, tries, cap):
    held, left, pool = s
    nodes = w["nodes"]
    for gone in [()] + [(i,) for i in range(len(nodes))]:
        here = [i for i in range(len(nodes)) if i not in gone]
        for how in tries:
            end, made = rest(w, s, here, how, rng, cap)
            if end is None:
                fail("Early" if how in ("all", "eager") else "Bounded", f"without {[nodes[i] for i in gone]}, {how}: {made} made and no rest", s); continue
            liars = w.get("liars", "")
            for i in here:
                if nodes[i] in liars: continue
                v = view(end[i])
                # all an honest one of them rests on, each other honest one that holds the thing can take
                for j in here:
                    on = scope(frozenset(w["holds"][nodes[i]]), end[i][0] | end[j][0])
                    lacks = [c for c in end[j][0] - end[i][0] if nodes[j] not in liars and BY_ID[c].by not in liars and BY_ID[c].on in on]
                    if lacks: fail("Pends", f"without {[nodes[x] for x in gone]}: {nodes[i]} cannot take {lacks} of {nodes[j]}", s)
                for t in w["things"]:
                    if t not in w["holds"][nodes[i]] or not v.reads(nodes[i], t): continue
                    def wrote(x): return any(end[j][2] == end[i][2] and writes(w, v, nodes[j], x) for j in here)
                    if wrote(t) and not v.current(t) <= mine(nodes[i], end[i]):
                        stale = [a for a in w["things"] if a != t and v.reads(a, t) and not wrote(a)]
                        fail("Reads" if not stale else "Reads-unwritten", f"without {[nodes[x] for x in gone]}, {how}: {nodes[i]} opens no current key of {t}", s)


def explore(w, most=20_000, seed=0, every=7):
    reset(); rng = random.Random(seed); THINGS.clear(); THINGS.update(w["things"])
    s0 = start(w); seen, go, found = {s0: None}, [s0], {}

    def fail(kind, why, s):
        if kind in found: return
        steps_ = [why]
        while s is not None:
            s, l = seen[s] or (None, None)
            if l: steps_.append(l)
        found[kind] = steps_[::-1]

    at = 0
    while at < len(go) and len(seen) < most:
        s = go[at]; at += 1
        if at % every == 1: judge(w, s, fail, rng, ("all", "eager", "late", "any", "pass"), w.get("cap", 40))
        for i, c, side, left, why in steps(w, s):
            if c and c.id not in s[2]:
                if len(s[2]) >= w["most"]: continue
                if c.by not in w.get("liars", ""):
                    for kind, knows in (("Told", told_to(c.id)), ("Any", s[2])):
                        if x := leak(w, c, knows): fail(kind + x[0], line(c, why) + "\n      " + x[1], s)
            to = after(s, i, c, side, left, why)
            if to not in seen: seen[to] = (s, line(c, why)); go.append(to)
    # long ways, at random
    for _ in range(w.get("walks", 150)):
        s = s0
        for _ in range(60):
            o = list(steps(w, s))
            if not o: break
            i, c, side, left, why = rng.choice(o)
            if c and c.id not in s[2] and c.by not in w.get("liars", ""):
                if x := leak(w, c, told_to(c.id)): fail("Told" + x[0], line(c, why) + "\n      " + x[1], s if s in seen else None)
            to = after(s, i, c, side, left, why)
            if to not in seen: seen[to] = (s, line(c, why))
            s = to
        judge(w, s, fail, rng, ("any", "all", "pass"), w.get("cap", 40))
    return found, len(seen), at == len(go)


def world(things, reads, writes_, events, most=9, removed="A", holds=None, readers="", **more):
    nodes = sorted({n for ws in writes_.values() for n in ws} | set(readers))
    h = {n: {t for t in things if n in writes_.get(t, ()) or n in reads[t]} for n in nodes}
    h.update({n: set(x) for n, x in (holds or {}).items()})
    return dict(things=things, reads=reads, writes=writes_, events=events, most=most, removed=removed, nodes=nodes, holds=h, **more)


W = {
    "ring2": world("MT", {"M": "DR", "T": ["A", "B", "D", "M"]}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A")], readers="R"),
    "ring2-two": world("MT", {"M": "CD", "T": ["A", "B", "D", "M"]}, {"M": "CD", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A")]),
    "ring2-apart": world("MT", {"M": "DW", "T": ["A", "B", "D", "M"]}, {"M": "W", "T": "DB"}, [("W", "give", "M", "T"), ("D", "take", "T", "A")], 8, holds={"W": "MT"}),
    "ring2-older": world("MT", {"M": ["D", "R", "X"], "T": ["A", "B", "D", "M"]}, {"M": "D", "T": "DB"}, [("D", "take", "M", "X"), ("D", "give", "M", "T"), ("D", "take", "T", "A")], 10, readers="R"),
    "ring3": world("NMT", {"N": "DR", "M": ["D", "N"], "T": ["A", "B", "D", "M"]}, {"N": "D", "M": "D", "T": "DB"}, [("D", "give", "N", "T"), ("D", "take", "T", "A")], readers="R"),
    "ring3-rotated": world("NMT", {"N": "DF", "M": ["D", "F", "N", "X"], "T": ["A", "B", "D", "M"]}, {"N": "D", "M": "F", "T": "DB"}, [("D", "give", "N", "T"), ("D", "take", "T", "A"), ("F", "take", "M", "X")], 8),
    # as engine a_ring_through_a_writer_that_holds_one_thing: Z writes all, B and C hold X alone
    "ring3-one": world("NMX", {"N": ["Z"], "M": ["Z", "N"], "X": ["A", "B", "C", "Z", "M"]}, {"N": "Z", "M": "Z", "X": "ZBC"}, [("Z", "give", "N", "X"), ("C", "take", "X", "A")], holds={"B": "X", "C": "X"}),
    "below": world("MT", {"M": "ADR", "T": ["B", "D", "M", "X"]}, {"M": "D", "T": "DB"}, [("D", "take", "M", "A"), ("B", "take", "T", "X")], 8, readers="R"),
    "beside": world("MTU", {"M": "ADR", "T": ["B", "D", "M"], "U": ["B", "D", "M", "X"]}, {"M": "D", "T": "DB", "U": "DB"}, [("D", "take", "M", "A"), ("B", "take", "U", "X")], 8, readers="R"),
    "deep": world("NMT", {"N": "ADR", "M": ["D", "N"], "T": ["B", "D", "M", "X"]}, {"N": "D", "M": "D", "T": "DB"}, [("D", "take", "N", "A"), ("B", "take", "T", "X")], readers="R"),
    "two": world("MT", {"M": "DR", "T": ["A", "B", "C", "D", "M"]}, {"M": "D", "T": "DBC"}, [("D", "give", "M", "T"), ("D", "take", "T", "A"), ("B", "take", "T", "C")], 8, removed="AC", readers="R"),
    "closed": world("MT", {"M": "DR", "T": ["A", "B", "D", "M"]}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A"), ("D", "close", "M", None)], readers="R"),
    "given": world("MT", {"M": "DBR", "T": ["A", "B", "D"]}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A"), ("B", "give", "T", "M")], 8, readers="R"),
    "regrant": world("MT", {"M": "DR", "T": ["A", "B", "D", "M"]}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A"), ("D", "take", "T", "M"), ("B", "give", "T", "M")], 8, readers="R"),
    "fork": world("MT", {"M": "CD", "T": ["A", "B", "D", "E", "M"]}, {"M": "CD", "T": "DEB"}, [("D", "give", "M", "T"), ("D", "take", "T", "E"), ("E", "take", "T", "AD")], 8, sides={"D": "D", "C": "E", "B": "E", "E": "E"}),
    # ... and B goes over to D's side, and back
    "fork-switch": world("MT", {"M": "CD", "T": ["A", "B", "D", "E", "M"]}, {"M": "CD", "T": "DEB"}, [("D", "give", "M", "T"), ("D", "take", "T", "E"), ("E", "take", "T", "AD"), ("B", "side", "D", None), ("B", "side", "E", None)], 8, sides={"D": "D", "C": "E", "B": "E", "E": "E"}),
    # H writes T and M: a rotation of M shown to whom it likes, and hostile names and seals on T
    "junk": world("MT", {"M": "DHR", "T": ["B", "D", "H", "M", "X"]}, {"M": "DH", "T": "DBH"}, [("H", "take", "M", "R"), ("H", "junk", "T", None), ("B", "take", "T", "X")], 8, removed="X", liars="H"),
    "false": world("MT", {"M": "DR", "T": ["B", "D", "H", "M"]}, {"M": "D", "T": "DBH"}, [("H", "false", "T", "M"), ("D", "take", "T", "H")], 8, removed="H", readers="R", liars="H"),
    # a revoke before the loop is closed; D writes both, W writes M alone
    "old": world("MT", {"M": "DW", "T": ["A", "B", "D", "M"]}, {"M": "DW", "T": "DB"}, [("D", "take", "T", "A"), ("D", "give", "M", "T")]),
    # W writes M and has no seal of its key: it makes one, with no revoke about
    "locked": world("MT", {"M": "DW", "T": ["B", "D", "M"]}, {"M": "DW", "T": "DB"}, [("D", "give", "M", "T")], lacks={("M", "W")}),
    # revokes apart on both things of the loop, by who writes one alone
    "both-revoke": world("MT", {"M": ["D", "W", "X"], "T": ["A", "B", "D", "M"]}, {"M": "DW", "T": "DB"}, [("D", "give", "M", "T"), ("B", "take", "T", "A"), ("W", "take", "M", "X")], removed="AX", holds={"W": "M", "B": "T"}),
    "ring3-both": world("NMT", {"N": ["D", "V", "Y"], "M": ["D", "W", "N"], "T": ["A", "B", "D", "M"]}, {"N": "DV", "M": "DW", "T": "DB"}, [("D", "give", "N", "T"), ("B", "take", "T", "A"), ("V", "take", "N", "Y")], removed="AY", holds={"W": "M", "B": "T", "V": "N"}),
    # ... R reads each through the other alone
    "both-through": world("MT", {"M": ["D", "W", "X", "R"], "T": ["A", "B", "D", "M"]}, {"M": "W", "T": "B"}, [("W", "give", "M", "T"), ("B", "take", "T", "A"), ("W", "take", "M", "X")], removed="AX", holds={"W": "MT", "B": "MT", "R": "MT", "D": "MT"}, readers="R"),
    # the loop is opened beside a revoke
    "open": world("MT", {"M": "DR", "T": ["A", "B", "D", "M"]}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("B", "take", "T", "A"), ("D", "take", "M", "T")], readers="R"),
    # H names on T a commit of Z, that B holds and D does not
    "far": world("ZT", {"Z": "BH", "T": ["A", "B", "D", "H"]}, {"Z": "BH", "T": "DBH"}, [("H", "far", "T", "Z"), ("B", "take", "T", "A")], 8, liars="H"),
}


def cell(x):
    globals().update(zip(OPTS, x))
    name, most = x[5:]
    found, n, whole = explore(W[name], most)
    return " ".join(sorted(found)) + f" {n}{'' if whole else '+'}"


def main():
    if len(sys.argv) >= 7:
        globals().update(zip(OPTS, sys.argv[1:6]))
        found, n, _ = explore(W[sys.argv[6]], int(sys.argv[7]) if len(sys.argv) > 7 else 6000)
        for k, st in found.items(): print(k, *st, sep="\n    ")
        print(n); return
    from multiprocessing import get_context
    most = int(sys.argv[1]) if len(sys.argv) > 1 else 5000
    ways = [("whole", "old", "any", "pending", x) for x in ("back", "gasked")]
    names = os.environ.get("WORLDS", "").split() or list(W)
    jobs = [(*w, n, most) for n in names for w in ways]
    with get_context("fork").Pool(6, maxtasksperchild=1) as p: out = dict(zip(jobs, p.imap(cell, jobs, chunksize=1)))
    print("| world |", " | ".join("-".join(w) for w in ways), "|")
    for n in names: print("|", n, "|", " | ".join(out[(*w, n, most)] for w in ways), "|", flush=True)


if __name__ == "__main__": main()
