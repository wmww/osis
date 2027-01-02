"""Study model for map-entries.md: a map whose entry is its key, played by nodes that hear of things in any order.

    python3 map-entries-model.py [PLAYS] [FIRST]        (2000 from 0: some 90 CPU-seconds)
    rows      the table of issues/what-a-map-entry-is.md and what a removal takes, beside what it reads today (quoted)
    plays     PLAYS random stories of three nodes (2000 unless said), each held to every check below
    controls  the same with one rule changed: each must fail the check named for it, and its shortest story is shown
    bytes     what the removal of a key leaves

A state is a set of writes, so joining is union and what is at stake is `prune`: what a node may drop. Checks:
    order     any order, grouping and repetition of the same commits leaves the same state
    never     a node that drops what is replaced reads, at every time to come, as one that keeps all; and so once a commit is purged
    law       what a writer writes reads as it asked, at once, and lets go of all that was in the place
    undo      an undo reads as before, and its undo as after
    latest    a key of plain values shows the latest put, unless a removal by who had seen that put or a later write there
    whole     a struct that shows has every field (all puts here write both)
    purged    nothing of a purged commit is held, and purging what shows nowhere changes no read
    pages     a part of a place's content, pruned with the heads on its way alone, is as in the whole

Left out: a move within a list, values within list items, counters, text, slots of one number type made another, who may purge.
A commit judged invalid is no check: it reads as if never made where what it replaced is still held, as today.
"""
import random
import sys
import zlib
from collections import namedtuple

NEVER = 10 ** 9
# at: the place, a tuple of steps, ('k', key) in a map or ('f', field) in a struct. stamp: (ts, commit, counter). exp: when it ends.
#   put   v = (shape, value)   the place holds a value of this shape; a plain one is its value, of others the content is writes of its own
#   cut   v = a stamp          all at the place stamped up to v is gone
#   item  v = a value          a list's item, known by its stamp
#   drop  v = an item's stamp
# on: the latest put that the writer saw at each place on the way; only the control `rests` asks for it.
W = namedtuple("W", "at what stamp v exp on", defaults=[()])
RULES = {"cut": "seen", "set": "inside", "fresh_cut": True, "lasting": True, "rests": False, "purge": "there", "heads": True}
TOP = W((), "put", (0, 0, 0), ("map", None), NEVER)     # the map itself is there


def reach(w):
    return w.v if w.what in ("cut", "drop") else w.stamp


def rank(w):
    """Of two writes of one kind at one place the greater replaces the other, copies of one write included."""
    val = lambda v: (v is not None, str(v))
    if w.what == "put": return (w.stamp, w.v[0], val(w.v[1]), w.exp)
    if w.what == "cut": return (w.v, w.stamp, w.exp)
    if w.what == "item": return (val(w.v), w.exp)
    return (w.stamp, w.exp)


def rival(w):
    """What `w` is one of: only the greatest of these is held."""
    return (w.at, w.what, {"item": w.stamp, "drop": w.v}.get(w.what))


SHAPE = {"k": "map", "f": "struct"}


class Heads:
    """The cuts, the dropped items and the greatest of each kind: all that decides whether a write stands."""

    def __init__(self, ws, rules):
        self.cuts, self.best, self.dropped, self.rests = {}, {}, set(), rules["rests"]
        for w in ws:
            if w.what == "cut": self.cuts[w.at] = max(self.cuts.get(w.at, w.v), w.v)
            if w.what == "drop": self.dropped.add((w.at, w.v))
        for w in ws:
            if self.rests and self.cut(w): continue
            k = rival(w); self.best[k] = max(self.best.get(k, rank(w)), rank(w))

    def cut(self, w):
        own = len(w.at) if w.what == "cut" else None
        up_to = lambda n: w.on[n] if self.rests and n < len(w.on) else reach(w)
        return any(w.at[:n] in self.cuts and up_to(n) <= self.cuts[w.at[:n]] for n in range(len(w.at) + 1) if n != own)

    def keeps(self, w):
        return not self.cut(w) and rank(w) == self.best[rival(w)] and not (w.what == "item" and (w.at, w.stamp) in self.dropped)


def prune(ws, rules=RULES):
    """What a node has to hold: a write goes once writes lasting as long replace it."""
    if not rules["lasting"]:
        return frozenset(filter(Heads(ws, rules).keeps, ws))
    out = set()
    for e in {w.exp for w in ws}:
        h = Heads([w for w in ws if w.exp >= e], rules)
        out |= {w for w in ws if w.exp == e and h.keeps(w)}
    return frozenset(out)


def alive(ws, t): return frozenset(w for w in ws if w.exp > t)


def shown(ws, rules=RULES):
    """The writes that stand among `ws`, whenever they end."""
    return prune(frozenset(w._replace(exp=NEVER) for w in ws), rules)


def shape_at(s, at):
    """The shape and stamp of the latest put at a place."""
    return max(((w.stamp, w.v[0], w.v[1]) for w in s if w.at == at and w.what == "put"), default=None)


def items(s, at): return sorted((w.stamp, w.v) for w in s if w.at == at and w.what == "item")


def read(s, at=()):
    """What a place of the shown writes `s` reads as; None: nothing."""
    p = shape_at(s, at)
    if not p: return None
    _, shape, v = p
    if shape == "plain": return v
    if shape == "list": return [x for _, x in items(s, at)]
    kids = sorted({w.at[len(at)] for w in s if len(w.at) > len(at) and w.at[:len(at)] == at})
    got = {k[1]: read(s, at + (k,)) for k in kids if SHAPE[k[0]] == shape}
    return {k: v for k, v in got.items() if v is not None}


def shape_of(v):
    if isinstance(v, list): return "list"
    if isinstance(v, dict): return "struct" if v and set(v) <= {"a", "b"} else "map"
    return "plain"


def step(shape, k): return ("k" if shape == "map" else "f", k)


def get(v, path):
    for _, k in path:
        v = v.get(k) if isinstance(v, dict) else None
    return v


class Draft:
    """One commit, written against what its writer holds. A write at a place whose value stands as long writes the difference;
    any other puts the value whole."""

    def __init__(self, held, ts, commit, exp, rules):
        self.held, self.ts, self.commit, self.exp, self.rules = held, ts, commit, exp, rules
        self.now, self.last = shown(held, rules), shown([w for w in held if w.exp >= exp], rules)
        self.n, self.out = 0, []

    def stamp(self, n=0): return (self.ts, self.commit, n)

    def w(self, at, what, v, n=0):
        on = ()
        if self.rules["rests"]:
            mine = {w.at for w in self.out if w.what == "put"}
            on = tuple(self.stamp() if at[:i] in mine else (shape_at(self.now, at[:i]) or [self.stamp()])[0] for i in range(len(at) + (what == "item")))
        self.out.append(W(at, what, self.stamp(n), v, self.exp, on))

    def add(self, at, v):
        self.n += 1; self.w(at, "item", v, self.n)

    def seen(self, at, inside=False):
        """The greatest stamp of what is held at a place, or only in it; None where a cut has it all."""
        cut = max((w.v for w in self.last if w.what == "cut" and w.at == at), default=(0,))
        return max([reach(w) for w in self.held if w.at[:len(at)] == at and (w.at != at or w.what in ("item", "drop") or w.what == "put" and not inside)
                    and reach(w) > cut], default=None)

    def cut(self, at, s):
        if s: self.w(at, "cut", s if self.rules["cut"] == "seen" else self.stamp(-1))

    def remove(self, at):
        if read(self.now, at) is not None: self.cut(at, self.seen(at))

    def whole(self, at, v, fresh=False):
        shape = shape_of(v)
        if not fresh and self.rules["fresh_cut"]: self.cut(at, self.seen(at, True))
        self.w(at, "put", (shape, v if shape == "plain" else None))
        if shape == "list":
            for x in v: self.add(at, x)
        elif shape != "plain":
            for k, x in v.items(): self.whole(at + (step(shape, k),), x, True)

    def set(self, at, v):
        shape, was, stays = shape_of(v), shape_at(self.now, at), shape_at(self.last, at)
        if read(self.now, at) == v == read(self.last, at): return
        if shape == "plain" or not was or not stays or not was[1] == stays[1] == shape: return self.whole(at, v)
        if self.rules["set"] == "pieces": self.w(at, "put", (shape, None))
        if shape == "list":
            old, lasting, i, kept = items(self.now, at), {s for s, _ in items(self.last, at)}, 0, True
            for s, x in old:
                if kept and i < len(v) and v[i] == x and s in lasting: i += 1
                else: self.w(at, "drop", s); kept = kept and not (i < len(v) and v[i] == x)
            for x in v[i:]: self.add(at, x)
        else:
            for k in read(self.now, at):
                if k not in v: self.remove(at + (step(shape, k),))
            for k, x in v.items(): self.set(at + (step(shape, k),), x)

    def write(self, at, v):
        """A set at a path: it makes the maps on its way that are not there, or do not stay; of a struct it makes none."""
        for n in range(len(at)):
            need, was, stays = SHAPE[at[n][0]], shape_at(self.now, at[:n]), shape_at(self.last, at[:n])
            if was and was[1] == need:
                if need == "map" and not (stays and stays[1] == need): self.w(at[:n], "put", ("map", None))
            elif need == "map": self.make(at[:n])
            else: return False
        self.set(at, v)
        return True

    def make(self, at):
        """A map on the way: what was left in it goes where it was removed; else its put may only not have come yet."""
        if any(w.what == "cut" and w.at == at for w in self.held): self.cut(at, self.seen(at, True))
        self.w(at, "put", ("map", None))

    def done(self): return frozenset(self.out)


def purge(held, d, ts, commit, rules=RULES):
    """The edit of a purge of commit `d`: placed at what it purges, and lasting as long. Where a cut at a key would take
    something older that shows there beside `d`'s, it goes by piece."""
    now, out = shown(held), []
    mine = lambda w: w.stamp[:2] == d.stamp
    cuts = []
    for w in sorted((w for w in d.writes if w.what in ("put", "item")), key=lambda w: len(w.at)):
        if any(w.at[:len(c)] == c for c in cuts): continue
        if w.what == "item": out.append(W(w.at, "drop", (ts, commit, 0), w.stamp, w.exp)); continue
        beside = [x for x in now if x.at[:len(w.at)] == w.at and not mine(x) and x.what in ("put", "item") and x.stamp < w.stamp
                  and (x.at != w.at or x.what == "item")]
        if not beside: out.append(W(w.at, "cut", (ts, commit, 0), (d.stamp if rules["purge"] == "there" else (ts, commit)) + (NEVER,), w.exp)); cuts.append(w.at)
    return frozenset(out)


class Commit:
    def __init__(self, stamp, writes, exp=NEVER, what="", knew=()): self.stamp, self.writes, self.exp, self.what, self.knew = stamp, writes, exp, what, knew


class Node:
    def __init__(self, tidy): self.tidy, self.held, self.got = tidy, frozenset({TOP}), set()

    def take(self, c, t, rules):
        self.got.add(c)
        self.held = self.held | c.writes
        if self.tidy: self.held = prune(alive(self.held, t), rules)


class Bad(Exception): pass


def must(ok, check, *more):
    if not ok: raise Bad(check, *more)


def values(r, uniq):
    """A value somebody may write: plain, a struct of both fields, a list, or a map."""
    new = lambda: "v%d" % next(uniq)
    x = r.random()
    if x < .4: return new()
    if x < .6: return {"a": new(), "b": new()}
    if x < .8: return [new() for _ in range(r.randint(0, 2))]
    return {k: new() for k in r.sample("xyz", r.randint(0, 2))}


def changed(r, v, uniq):
    """`v` with a part of it changed, as somebody who edits it would set it."""
    new = lambda: "v%d" % next(uniq)
    if isinstance(v, list): return [x for x in v if r.random() < .7] + [new() for _ in range(r.randint(0, 1))]
    if isinstance(v, dict) and shape_of(v) == "struct" and v: return {k: new() if r.random() < .5 else x for k, x in v.items()}
    if isinstance(v, dict): return {**{k: x for k, x in v.items() if r.random() < .7}, **({r.choice("xyz"): new()} if r.random() < .6 else {})}
    return new()


def count():
    n = 0
    while True: n += 1; yield n


def forged(r, c, uniq):
    """Another commit on the stamps of `c`, as one who lies may sign: its writes at other keys, or with other content."""
    out = set()
    for w in c.writes:
        at = w.at
        if at and r.random() < .5: at = (("k", r.choice("klm")),) + at[1:]
        v = w.v
        if w.what == "item" and r.random() < .5: v = "v%d" % next(uniq)
        if w.what == "put" and r.random() < .5: v = r.choice([("plain", "v%d" % next(uniq)), ("list", None), ("map", None), ("struct", None)])
        out.add(W(at, w.what, w.stamp, v, w.exp, w.on))
    return frozenset(out)


def play(seed, steps, rules, only=None, tale=None):
    """One story; raises `Bad` at the first check that fails. `only`: the checks looked at."""
    r, uniq = random.Random(seed), count()
    plain, lies = seed % 4 == 0, seed % 4 == 1
    nodes, commits, slow = [Node(i > 0) for i in range(3)], [], [r.choice([0, 0, 3]) for _ in range(3)]
    want = lambda c: only is None or c in only
    say = (lambda *a: tale.append(" ".join(map(str, a)))) if tale is not None else lambda *a: None
    purged = []

    def post(i, writes, t, exp, what, knew=None):
        c = Commit(ts_of(writes), writes, exp, what, knew)
        commits.append(c); nodes[i].take(c, t, rules); return c

    def ts_of(writes): return min(w.stamp for w in writes)[:2]

    def draft(i, t, exp):
        held = alive(nodes[i].held, t)
        top = max((w.stamp[0] for w in held), default=0)
        return held, Draft(held, max(t + slow[i], top + 1), len(commits) + 1, exp, rules)

    for t in range(1, steps + 1):
        i = r.randrange(3)
        for c in commits:
            if c not in nodes[i].got and r.random() < .4: nodes[i].take(c, t, rules)
        exp = NEVER if r.random() < .7 else t + r.randint(1, steps)
        held, d = draft(i, t, exp)
        was, x = read(d.now), r.random()
        key = (("k", r.choice("kl")),)
        here = get(was, key)
        act = None
        if x < .15 and not plain and commits and want("purged"):
            c = r.choice(commits)
            mine = {w for w in c.writes if w.what in ("put", "item")}
            if c.what == "purge" or c.exp <= t or c not in nodes[i].got or not mine or c in purged or lies: continue
            e = purge(held, c, max(t + slow[i], max(w.stamp[0] for w in held) + 1), len(commits) + 1, rules)
            if not e: continue
            shows = any(w.stamp[:2] == c.stamp and w.what in ("put", "item") and w.v != ("plain", None) for w in d.now)
            post(i, e, t, c.exp, "purge"); purged.append(c)
            after = read(shown(alive(nodes[i].held, t), rules))
            say(f"{t}: node {i} purges {c.stamp}: {was} -> {after}")
            must(shows or after == was, "purged", "changes a read", was, after)
            continue
        if x < .35 and here is not None:
            d.remove(key); act, goal = f"removes {key[0][1]}", None
        elif x < .55 and isinstance(here, dict) and not plain and here:
            shape = shape_of(here)
            k = r.choice("ab" if shape == "struct" else "xyz"); key += (step(shape, k),)
            goal = "v%d" % next(uniq) if shape == "struct" or r.random() < .6 else values(r, uniq)
            d.write(key, goal); act = f"sets {k} in {key[0][1]} to {goal}"
        elif x < .7 and here is not None and not plain:
            goal = changed(r, here, uniq); d.write(key, goal); act = f"sets {key[0][1]} to {goal}"
        else:
            goal = "v%d" % next(uniq) if plain else values(r, uniq); d.write(key, goal); act = f"puts {goal} at {key[0][1]}"
        if not d.out: continue
        c = post(i, d.done(), t, exp, act, {w for w in held if w.at[:1] == key[:1]} if plain else None)
        now = read(shown(alive(nodes[i].held, t), rules))
        say(f"{t}: node {i} {act}{'' if exp == NEVER else f', until {exp}'}: {now}")
        if want("law"):
            must(get(now, key) == goal, "law", goal, get(now, key))
            if exp == NEVER and not isinstance(goal, (dict, list)):
                left = [w for w in prune(alive(nodes[i].held, t), rules) if w.at[:len(key)] == key and (w.at != key or w.what in ("item", "drop"))]
                must(not left, "law", "what was replaced is held", left)
        if want("undo") and r.random() < .2 and all(w.exp == NEVER for w in held | c.writes):
            for back in (was, now):
                held, d = draft(i, t, NEVER)
                old = get(back, key[:1])
                d.remove(key[:1]) if old is None else d.write(key[:1], old)
                if d.out: post(i, d.done(), t, NEVER, "undo", {w for w in held if w.at[:1] == key[:1]} if plain else None)
                got = get(read(shown(alive(nodes[i].held, t), rules)), key[:1])
                say(f"{t}: node {i} undoes: {got}")
                must(got == old, "undo", old, got)
        if lies and r.random() < .3:
            f = forged(r, c, uniq)
            commits.append(Commit(c.stamp, f, exp, "lie", None))
            say(f"{t}: and signs the same again as {sorted(f)}")

    full = frozenset({TOP}).union(*(c.writes for c in commits))
    if want("order"):
        whole = prune(full, rules)
        for _ in range(3):
            parts = [frozenset({TOP})] + [c.writes for c in commits for _ in range(r.randint(1, 2))]
            r.shuffle(parts)
            while len(parts) > 1:
                a = parts.pop(r.randrange(len(parts))); b = parts.pop(r.randrange(len(parts)))
                parts.append(prune(a | b, rules) if r.random() < .8 else a | b)
            must(prune(parts[0], rules) == whole, "order")
    for t in range(steps, 2 * steps + 2):
        truth = read(shown(alive(full, t), rules))
        for n in nodes:
            for c in commits: n.held |= c.writes if c not in n.got else frozenset()
            n.held = alive(n.held, t) if not n.tidy else prune(alive(n.held, t), rules)
            got = read(shown(n.held, rules))
            if want("never"): must(got == truth, "never", f"at {t}", truth, got)
        if plain and want("latest"): latest(commits, t, truth or {})
        if want("whole") and not purged and not lies:
            for s in structs(truth): must(set(s) == {"a", "b"}, "whole", f"at {t}", s)
        for c in purged:
            left = {w for w in prune(alive(full, t), rules) if w.stamp[:2] == c.stamp and (w.what == "item" or w.what == "put" and w.v[1])}
            must(not left, "purged", "is held", left)
    if want("pages"):
        side = lambda w: zlib.crc32(repr((w.at, {"item": w.stamp, "drop": w.v}.get(w.what))).encode()) % 2
        whole = prune(full, rules)
        for p in (0, 1):
            part = frozenset(w for w in full if side(w) == p)
            heads = frozenset(w for w in full if w.what in ("put", "cut") and any(x.at[:len(w.at)] == w.at for x in part)) if rules["heads"] else part
            must({w for w in prune(part | heads, rules) if side(w) == p} == {w for w in whole if side(w) == p}, "pages")


def structs(v):
    if not isinstance(v, dict): return
    if shape_of(v) == "struct" and v: yield v
    for x in v.values(): yield from structs(x)


def latest(commits, t, truth):
    """From the story alone: a key shows the latest put, unless who removed it knew of that put or of a later write at the key."""
    for k in "kl":
        at = (("k", k),)
        puts = [w for c in commits if c.exp > t for w in c.writes if w.at == at and w.what == "put"]
        if not puts: must(k not in truth, "latest", k, truth); continue
        p = max(puts)
        gone = any(w.what == "cut" and w.at == at and max((reach(x) for x in c.knew if x.at == at), default=(0,)) >= p.stamp
                   for c in commits if c.exp > t for w in c.writes)
        must(truth.get(k) == (None if gone else p.v[1]), "latest", f"at {t}", k, p.v[1], truth.get(k))


def plays(n, rules, only=None, first=0, sizes=(4, 7, 12)):
    """How many stories failed each check, and the shortest story of each."""
    bad, short = {}, {}
    for s in range(first, first + n):
        steps = sizes[s // 4 % len(sizes)]
        try: play(s, steps, rules, only)
        except Bad as e:
            c = e.args[0]; bad[c] = bad.get(c, 0) + 1
            if c not in short or steps < short[c][1]: short[c] = (s, steps, e.args[1:])
    return bad, short


CONTROLS = [
    ("a removal reaches up to its own stamp, not to what it saw", {"cut": "own"}, "latest"),
    ("a set that writes the difference marks the key anew", {"set": "pieces"}, "whole"),
    ("a put leaves what its writer saw in the place", {"fresh_cut": False}, "law"),
    ("what is replaced is dropped whatever replaced it", {"lasting": False}, "never"),
    ("a write in an entry goes by the put it was written into", {"rests": True}, "order"),
    ("a purge cuts at its own time", {"purge": "own"}, "purged"),
    ("a page is pruned without what stands on its way", {"heads": False}, "pages"),
]


def controls(n):
    for name, change, check in CONTROLS:
        rules = {**RULES, **change}
        bad, short = plays(n, rules, {check})
        print(f"\n{name}: {bad.get(check, 0)} of {n} fail `{check}`")
        for steps in (2, 3, 4, 5, 6):
            got = plays(2000, rules, {check}, sizes=(steps,))[1].get(check)
            if got:
                tale = []
                try: play(got[0], steps, rules, {check}, tale)
                except Bad as e: print("  " + "\n  ".join(tale) + f"\n  {e.args}")
                break


# ---- the table

def rows():
    """The table by hand. What it reads today is quoted: of the issue's rows as run in the engine, of the others by spec/crdt.md §5.6."""
    k, m, end = (("k", "k"),), (("k", "m"),), 50
    def writes(held, n, f, exp=NEVER):
        d = Draft(frozenset(held), n, n, exp, RULES); f(d); return d.done()
    def say(what, today, *ws, at=k, t=0): print(f"  {what:58} {today:22} {read(shown(alive(frozenset({TOP}).union(*ws), t)), at)}")
    print(f"  {'':58} {'today':22} the key is the entry")
    for a, b, both in ((["x"], ["y"], "[x, y]"), ("x", "y", "y")):
        say(f"{a} and {b} put at once", both, writes({TOP}, 1, lambda d: d.write(k, a)), writes({TOP}, 2, lambda d: d.write(k, b)))
    for a, b in (("x", "y"), ({"a": 1, "b": 1}, {"a": 1, "b": 2})):
        p, e = (writes({TOP}, 1, lambda d: d.write(k, a), x) for x in (NEVER, end))
        q, qe = (writes({TOP} | x, 5, lambda d: d.write(k, b)) for x in (p, e))
        say(f"{b} set over {a}, which ends", "nothing", e, qe, t=end)
        say(f"{b} set over {a}, removed unseen", "nothing", p, q, writes({TOP} | p, 3, lambda d: d.remove(k)))
        say(f"{b} set over {a}, purged later", "nothing", p, q, purge({TOP} | p | q, Commit((1, 1), p), 9, 9))
    p, q = writes({TOP}, 1, lambda d: d.write(k, ["x"])), writes({TOP}, 2, lambda d: d.write(k, ["y"]))
    say("[x], unseen by who removed a later [y]", "[x]", p, q, writes({TOP} | q, 3, lambda d: d.remove(k)))
    say("[y], unseen by who then removed an older [x]", "[y]", p, q, writes({TOP} | p, 3, lambda d: d.remove(k)))
    gone = writes({TOP} | p, 3, lambda d: d.remove(k))
    edit = writes({TOP} | p, 4, lambda d: d.write(k, ["x", "e"]))
    say("e added to [x], removed unseen", "nothing", p, gone, edit)
    say("the same, and [n] put by who had not heard of e", "[n]", p, gone, edit, writes({TOP} | p | gone, 5, lambda d: d.write(k, ["n"])))
    s = writes({TOP} | p | q, 3, lambda d: d.write(k, ["x", "y", "z"]))
    say("a set over both lists, undone", "[x, y, x, y]", p, q, s, writes({TOP} | p | q | s, 4, lambda d: d.write(k, ["x", "y"])))
    say("one put signed under two keys", "settled, pages differ", p, {w._replace(at=m) for w in p}, at=())


def head(n): return 1 if n < 24 else 2 if n < 256 else 3 if n < 65536 else 5 if n < 2 ** 32 else 9


def sizes():
    """CBOR bytes of what one removal leaves in a snapshot, all removals being of one session in a table of 10,000 commits."""
    src, ctr, ci = head(0) + 0, head(5000), head(5000)
    dot, stamp = 1 + src + ctr, 1 + ci + ctr
    today = 1 + dot + (1 + ci) + 1
    for name, key in (("a hash of 16 bytes", 17), ("a hash of 32 bytes", 34), ("the key, 12 chars", 13)):
        print(f"  today [dot, reset, []]: {today} bytes; with {name}, what it saw and its own stamp: {1 + key + stamp + 1 + ci + 1}")
    print("  each commit named adds some 8 bytes to the table, each session 42, in both")


if __name__ == "__main__":
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 2000
    first = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    print("rows"); rows()
    print("bytes"); sizes()
    bad, short = plays(n, RULES, first=first)
    print(f"plays: {n}, failing {bad or 'none'}")
    for c, (s, steps, more) in short.items():
        print(f"  {c}: seed {s}, {steps} steps: {more}"); tale = []
        try: play(s, steps, RULES, tale=tale)
        except Bad: print("    " + "\n    ".join(tale))
    print("controls"); controls(n)
