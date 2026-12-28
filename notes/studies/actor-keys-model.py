"""Study models for actor-keys.md: judging a commit by the keys of the direct actor it comes through.

    python3 actor-keys-model.py [PART ...]
    pairs    two worlds that keys alone do not tell apart, where the role data does
    writes   which old commits stand after rotations: vouched for by who had them in time, or by their author, seen whole or a step in
    units    revokes made apart through two and three actors, each with a key unit: do they settle?
    rivals   one revoked long ago makes a rival of an actor's keys: whom does it stop?

Keys are symbols. A revoked party keeps all it ever opened. actor-keys-model-reads.py has read keys and blind stores.
Left out: deputize, the public, sizes, what a node does for its user in a fork. In `units` an old commit counts for nobody until
vouched for, where the study lets who had it go on counting it; and one revoked still hears of its own revoke.
"""
import contextlib
import copy
import io
import itertools
import multiprocessing
import random
import sys
from collections import namedtuple

NONE = frozenset()


def side_by_side(calls):
    """Runs (function, arguments, options) in three processes and prints what each says, in order."""
    with multiprocessing.Pool(3) as pool:
        for text in pool.imap(said, calls): print(text, end="", flush=True)


def said(call):
    f, args, more = call; out = io.StringIO()
    with contextlib.redirect_stdout(out): f(*args, **more)
    return out.getvalue()


def subsets(xs, least=0, most=99):
    xs = sorted(xs)
    return [frozenset(c) for n in range(least, min(len(xs), most) + 1) for c in itertools.combinations(xs, n)]


def grounded(cs, beats, rests):
    """True counts, False fell, None open. `rests(c)`: for each thing c needs, the commits that give it (None: given)."""
    lab, moved = dict.fromkeys(cs), True
    while moved:
        moved = False
        for c in cs:
            if lab[c] is not None: continue
            foes = [lab[d] for d in cs if d != c and beats(d, c)]
            need = [[lab[d] for d in ds] for ds in rests(c) if ds is not None]
            if True in foes or any(all(x is False for x in ds) for ds in need): lab[c] = False; moved = True
            elif all(x is False for x in foes) and all(True in ds for ds in need): lab[c] = True; moved = True
    return lab


# ---- by the role data, and by keys alone ---------------------------------------------------------------------------------

# by: its author; out: whom it revokes, or None; lists: the acts it names; to: who opens its new key
Act = namedtuple("Act", "by out sigs new lists to lie")


def inside(acts):
    return grounded(acts, lambda d, c: d.out == c.by and c.new not in d.lists, lambda c: [])


def people_in(people, acts):
    lab = inside(acts)
    return {p for p in people if not any(a.out == p and lab[a] for a in acts)}, lab


def tips(acts, lab=None):
    on = [a for a in acts if lab is None or lab[a] is not False]
    return {k for k in {"k0"} | {a.new for a in on} if not any(k in a.sigs for a in on)}


def opens(people, acts, p, pool=()):
    who = set(pool) if p in pool else {p}
    return {"k0"} | {a.new for a in acts if a.to & who}


def closed(acts, heard): return all(a.lists <= heard for a in acts if a.new in heard)


def plays(people, bad, most):
    """Every run of up to `most` acts: revokes by those who heard any part of the earlier ones, rotations of several current keys, and what `bad` make up."""
    def more(acts):
        yield acts
        if len(acts) == most: return
        new = f"k{len(acts) + 1}"
        news = [a.new for a in acts]
        for p in people:
            for heard in subsets(news):
                h = [a for a in acts if a.new in heard]
                if p not in bad:
                    if not closed(acts, heard): continue
                    left, lab = people_in(people, h)
                    if p not in left or None in lab.values(): continue
                    t = tips(h) if h else {"k0"}
                    if not t <= opens(people, h, p): continue
                    for out in sorted(left - {p}) + ([None] if len(t) > 1 else []):
                        yield from more(acts + (Act(p, out, frozenset(t), new, heard, frozenset(left - {out}), False),))
                else:
                    for sigs in subsets(opens(people, acts, p, bad), 1, 2):
                        for out in [None] + [q for q in people if q not in bad]:
                            yield from more(acts + (Act(p, out, sigs, new, heard, frozenset(bad), True),))
    for acts in more(()):
        if acts: yield acts


SHOWS = {"keys alone": (0, 0, 0), "and a mark of its author": (1, 0, 0), "and a mark of who is out": (0, 1, 0),
         "both, marks vouched for by the shared key": (1, 1, 1), "both, marks fixed before": (1, 1, 0)}


def seen(acts, show, order):
    """What a judge of keys alone has, keys and marks named by `order`: equal for two worlds it cannot tell apart."""
    mark, out, free = show; name = {"k0": 0} | {k: i + 1 for i, k in enumerate(order)}; marks = {}
    by = {a.new: a for a in acts}
    def m(p): return marks.setdefault(p, len(marks))
    return tuple((tuple(sorted(name[k] for k in a.sigs)), tuple(sorted(name[k] for k in a.lists)),
                  m(a.by) if mark else None, (m(a.out) if a.out else "nobody") if out else None) for a in (by[k] for k in order))


def forged(acts, bad):
    """With marks that anyone who has the shared key can make: each of the revoked signs as itself or as one never heard of."""
    lies = [i for i, a in enumerate(acts) if a.lie]
    for use in itertools.product((False, True), repeat=len(lies)):
        x = list(acts)
        for i, u in zip(lies, use):
            if u: x[i] = x[i]._replace(by=f"new{i}")
        yield tuple(x)


def pairs():
    print("Two worlds that a judge of keys alone sees as the same, where by the role data other keys count")
    people = ("Ann", "Ben", "Cat", "Dan")
    data = [(n, bad, acts) for n in (2, 3, 4) for bad in ((), people[:1], people[:2]) for acts in plays(people[:n], bad, 3)
            if not bad or any(a.lie for a in acts)]
    print(f"   {len(data)} worlds of 2 to 4 admins, up to 3 acts, up to 2 of them hostile")
    for name, show in SHOWS.items():
        table, clash, best = {}, set(), None
        for n, bad, acts in data:
            lab = inside(acts)
            for shown in (forged(acts, bad) if show[2] else (acts,)):
                views = [(seen(shown, show, o), o) for o in itertools.permutations([a.new for a in acts])]
                low = min(str(v) for v, _ in views)
                for v, o in views:
                    if str(v) != low: continue
                    by = {a.new: lab[a] for a in acts}; right = tuple(by[k] for k in o)
                    was = table.setdefault(low, {})
                    if right not in was: was[right] = (n, acts)
                    if len(was) > 1:
                        clash.add(low)
                        for r, (m, other) in was.items():
                            if r != right and None not in r + right:
                                size = (len(acts), max(m, n), m + n, sum(bool(a.lie) for a in acts + other))
                                if best is None or size < best[0]: best = size, other, r, acts, right
        print(f"   {name}: {len(clash)} of {len(table)} sights stand for worlds that should be judged apart")
        if best:
            for acts, right in ((best[1], best[2]), (best[3], best[4])): print("      " + "; ".join(say(a) for a in acts), "| counts, in the order seen:", *right)


def say(a):
    return f"{a.by} {'makes up' if a.lie else 'signs'} {'+'.join(sorted(a.sigs))} -> {a.new}" + (f", {a.out} out" if a.out else "") + (f", listing {'+'.join(sorted(a.lists))}" if a.lists else "")


# ---- old commits: vouching -----------------------------------------------------------------------------------------------

# kind: write, vouch (names commits that stand), rotate, merge (a rotation of several current keys). `out`: whom a `rotate` revokes. `date`: by its author's clock (Bob's: when it was made, whatever he claims).
W = namedtuple("W", "id kind by key new names takes out date")
IN = ("Ann", "Cat", "Dan")          # never revoked; Eve is honest and may be, Bob is hostile and may be; Zed writes T by a role of its own
# vouches: a node vouches for its own and others', or for nothing
# others: may be vouched for by who had them before each revoke (`dated`), or by whoever sees that the author is still in (`author`),
#   or the same seen a step in: of another account's people one sees the account and that its keys went (`step`, by `of`)
# review: a node looks again at what it had vouched for, by all it has heard since
# chain: a later vouch names the earlier, or each write again, or vouches stand under a rotated key
RULES = dict(vouches="yes", others="dated", chain="earlier", slow=0, review="yes", of="flat")
OF = {"flat": {}, "one account": dict(Ann="P", Bob="P", Eve="P", Dan="P", Cat="Q"), "two accounts": dict(Ann="P", Bob="P", Cat="Q", Eve="Q", Dan="Q"), "authors with the revoked": dict(Cat="P", Bob="P", Eve="P", Dan="P", Ann="Q")}


def menu(evs, of):
    """Who revokes somebody has a role on the same account."""
    return [e for e in evs if e[0] != "revoke" or OF[of].get(e[1]) == OF[of].get(e[2])]



class Writes:
    """One run. Every node keeps what it took in and when; time is the number of the event."""

    def __init__(self, rules):
        self.r = {**RULES, **rules}; self.all, self.now = [], 0; self.held = {p: {} for p in (*IN, "Eve", "Zed")}; self.outs = {}; self.had = {}

    def clock(self, p): return self.now - (self.r["slow"] if p == "Dan" else 0)

    def make(self, p, kind, key, new=None, names=(), takes=(), out=None):
        c = W(len(self.all), kind, p, key, new, frozenset(names), frozenset(takes), out, self.clock(p)); self.all.append(c)
        if p != "Bob": self.held[p][c.id] = (self.clock(p), self.now)
        return c

    def see(self, p): return [self.all[i] for i in self.held[p]]

    def tips(self, cs):
        taken = {k for c in cs for k in c.takes}
        return {k for k in {"k0"} | {c.new for c in cs if c.new} if k not in taken}

    def revokes(self, cs, key):
        """The revokes that lead to a key."""
        by = {c.new: c for c in cs if c.new}; out, go = set(), [key]
        while go:
            c = by.get(go.pop())
            if c: go += c.takes; out |= {c.id} if c.out else set()
        return out

    def stands(self, cs):
        """The writes and vouches that count: under a key not taken, or named by a vouch that counts."""
        taken = {k for c in cs for k in c.takes} | {c.key for c in cs if c.key} - {"k0", "zed"} - {c.new for c in cs}      # or not known
        ok = {c.id for c in cs if c.kind == "write" and c.key not in taken or c.kind == "vouch" and (c.key not in taken or self.r["chain"] == "stand")}
        go = True
        while go:
            more = {i for c in cs if c.kind == "vouch" and c.id in ok for i in c.names} - ok
            ok |= more; go = bool(more)
        return ok

    def intime(self, p, c, cs):
        """Whether `p` took `c` in before the date of each revoke that its key does not rest on and that
        does not name it, and before it heard of it."""
        got = self.held[p][c.id]
        if self.r["others"] == "step" and p != "Zed" and c.kind == "write" and OF[self.r["of"]].get(p) != OF[self.r["of"]].get(c.by, c.by):
            # it sees the account and its keys, and that they went; not whom that was for
            rs = [t for t in cs if t.out and OF[self.r["of"]].get(t.out) == OF[self.r["of"]].get(c.by) and t.id not in self.revokes(cs, c.key) and c.id not in t.names and t.id in self.held[p]]
            return all(got[1] < self.held[p][t.id][1] and got[0] < t.date for t in rs)
        if self.r["others"] in ("author", "step") and p != "Zed" and c.kind == "write":
            return all(got[1] < self.held[p][t.id][1] and got[0] < t.date for t in cs if t.out == c.by and t.id in self.held[p])
        rs = {t for t in cs if t.out and t.id not in self.revokes(cs, c.key) and c.id not in t.names}
        return all(got[1] < self.held[p][t.id][1] and (self.r["others"] == "heard" or got[0] < t.date) for t in rs if t.id in self.held[p])

    def isin(self, p, cs): return p != "Zed" and not any(c.out == p for c in cs)

    def opens(self, p, cs):
        """The keys a node or Bob opens: a successor is sealed to all but whom the revokes heard by its author leave out."""
        return {"k0"} | {c.new for c in cs if c.new and p not in {self.all[r].out for r in self.revokes(self.all, c.new)}}

    def act(self, p):
        """What a node does by itself on what it holds; whether it did anything."""
        cs = self.see(p); inn = self.isin(p, cs)
        if not inn and p != "Zed": return False
        tips = self.tips(cs); ok = self.stands(cs); did = False
        if inn and len(tips) > 1:
            if not tips <= self.opens(p, cs): return False
            self.make(p, "merge", None, f"k{len(self.all) + 1}", (), tips)
            return True
        if self.r["vouches"] == "no": return False
        def may(c):
            """Its own writes; its own vouch while all in it may still be vouched for; of others what it had in time."""
            if c.kind == "vouch" and (self.r["chain"] != "earlier" or c.by == p and self.r["review"] == "yes"):
                return self.r["chain"] == "earlier" and all(may(self.all[i]) for i in c.names)
            return c.by == p or self.intime(p, c, cs)
        lost = [c.id for c in cs if c.kind in ("write", "vouch") and c.id not in ok and may(c) and (c.kind == "write" or not c.names <= ok)]
        inner = {i for i in lost if self.all[i].kind == "vouch" for i in self.all[i].names}
        lost = [i for i in lost if i not in inner]      # what an earlier vouch names needs no second mention
        if lost: self.make(p, "vouch", "zed" if p == "Zed" else min(tips), names=lost); did = True
        return did

    def hear(self, p, q):
        new = [i for i in self.held[q] if i not in self.held[p]]
        for i in new: self.held[p][i] = (self.clock(p), self.now)
        return bool(new)

    def do(self, ev):
        """One event; False where it cannot be or changes nothing."""
        self.now += 1; what, p, *x = ev
        if what == "sync":
            a, b = self.hear(p, x[0]), self.hear(x[0], p)
            for q in (p, x[0]):
                while self.act(q): pass
            return a or b
        if what == "bobs":      # a vouch for all he wrote, by an old key
            mine = [c.id for c in self.all if c.by == "Bob" and c.kind == "write"]
            if not mine: return False
            c = self.make("Bob", "vouch", "k0", names=mine)
            for i in mine + [c.id]: self.held[p].setdefault(i, (self.clock(p), self.now))
            while self.act(p): pass
            return True
        if what == "bob":       # any key he has, taken in by one node
            ks = sorted(self.opens("Bob", self.all))
            c = self.make("Bob", "write", ks[x[0] % len(ks)])
            go = [c.key]            # with the successors its key rests on
            for k in go:
                for d in self.all:
                    if d.new == k: self.held[p].setdefault(d.id, (self.clock(p), self.now)); go += d.takes
            self.held[p][c.id] = (self.clock(p), self.now)
            while self.act(p): pass
            return x[0] < len(ks)
        cs = self.see(p); tips = self.tips(cs)
        if what == "write":
            if p != "Zed" and (not self.isin(p, cs) or len(tips) > 1): return False
            self.make(p, "write", "zed" if p == "Zed" else min(tips)); return True
        if x[0] in self.outs and any(c.out == x[0] for c in cs) or len(tips) > 1: return False
        self.outs.setdefault(x[0], self.now); had = self.stands(cs)
        self.had[self.make(p, "rotate", min(tips), f"k{len(self.all) + 1}", (), tips, x[0]).id] = had
        self.now += 1
        while self.act(p): pass
        return True

    def settle(self, gone):
        """The living exchange everything, and act one at a time."""
        live = [p for p in self.held if p not in gone]; self.now += 1; go = True
        while go:
            go = False
            for p in live:
                for q in live: go |= self.hear(p, q)
                while self.act(p): go = True
            self.now += 1
        return live


def story(evs, gone): return "; ".join(" ".join(map(str, e)) for e in evs) + (f"; {', '.join(gone)} gone for good" if gone else "")


GONE = [(), ("Dan",), ("Cat",), ("Eve",), ("Dan", "Eve"), ("Ann",)]
MENU = [("write", "Dan"), ("write", "Eve"), ("revoke", "Ann", "Bob"), ("revoke", "Cat", "Eve"), ("revoke", "Cat", "Bob")] + [("bob", p, n) for p in ("Cat", "Dan") for n in (0, 1)] + [("bobs", "Cat")]
MENU += [("sync", *p) for p in itertools.combinations(("Ann", "Cat", "Dan", "Eve"), 2)]
WIDE = MENU + [("write", "Cat"), ("revoke", "Ann", "Eve"), ("revoke", "Dan", "Eve"), ("bob", "Zed", 0), ("bob", "Ann", 0), ("bob", "Ann", 2), ("write", "Zed")] + [("sync", p, "Zed") for p in ("Ann", "Cat", "Dan")]


def ends(evs, rules, found, n, extra=()):
    """The events, then each way of losing nodes for good, then all is exchanged; what is wrong at the end."""
    for gone in GONE + ([] if rules.get('of', 'flat') == 'flat' else [('Cat', 'Dan')]):
        w = Writes(rules)
        for e in evs:
            if not w.do(e): return False
        live = w.settle(gone); cs = w.see(live[0]); ok = w.stands(cs); n[0] += 1; n[1] += any(c.kind == "merge" for c in cs); n[2] += sum(c.out is not None for c in cs) > 1
        def add(k):
            n[k] = n.get(k, 0) + 1
            if k not in found or len(found[k][0]) > len(evs): found[k] = (evs, gone)
        if len(w.tips(cs)) > 1: add("the keys are not one at the end")
        out = {c.out for c in cs if c.out}
        for c in w.all:
            if c.kind != "write": continue
            if c.by == "Bob":     # after a revoke of him that the living have heard of
                first = min((t for t in cs if t.out == "Bob"), key=lambda t: t.date, default=None)
                if c.id in ok and first and first.date < c.date:
                    # the reach: until the last revoke made by one that had not heard of the first
                    if not any(t.out and t.date > c.date and first.id not in w.revokes(cs, t.new) for t in cs): add("b!: ... and no revoke made apart from the first came after it")
                    add("b: what Bob made up after the revoke stands")
                continue
            if c.id in ok: continue
            if c.by in live and c.by not in out: add("a: gone, and its author is here and still in"); continue
            if c.by == "Zed": add("a: Zed's own"); continue
            got = [p for p in live if c.id in w.held[p]]
            mine = [t for t in cs if t.out == c.by]      # today a write falls to a revoke of its author alone
            today = got and all(c.id in w.had[t.id] or any(w.held[p][c.id][0] < t.date and w.held[p][c.id][1] < w.held[p][t.id][1] for p in got if p not in out) for t in mine)
            why = "its author out" if c.by in out else "its author gone for good"
            if not today: add(f"c: lost, as today: {why}, " + ("nobody living has it" if not got else "nobody still in had it in time")); continue
            falls = [t for t in cs if c.key in t.takes and c.id not in t.names]
            how = ("one had it in time" if any(w.intime(p, c, cs) for p in got if p not in out) else "under a key that a rotation of several took" if not any(t.out for t in falls)
                   else "written after a revoke of another" if any(t.out and t.date <= c.date for t in falls) else "written before a revoke of another, and heard after it")
            add(f"c: lost, would stand today: {why}, {how}")
    return True


def part(job):
    kind, rules, arg, size = job
    found, n = {}, {0: 0, 1: 0, 2: 0}
    if kind == "all":
        def go(evs):
            if evs and not ends(evs, rules, found, n): return
            if len(evs) < size:
                for e in menu(MENU, rules.get("of", "flat")):
                    if e[0] != "revoke" or e not in evs: go(evs + (e,))
        if any(MENU[i] not in menu(MENU, rules.get("of", "flat")) for i in arg if i is not None): return found, n
        if arg[1] is None: ends((MENU[arg[0]],), rules, found, n)
        elif ends((MENU[arg[0]],), rules, {}, {0: 0, 1: 0, 2: 0}): go((MENU[arg[0]], MENU[arg[1]]))
    else:
        rng = random.Random(arg)
        for _ in range(size):
            w, evs = Writes(rules), []
            while len(evs) < 11:
                e = rng.choice(menu(WIDE, rules.get("of", "flat"))); t = Writes(rules)
                if all(t.do(x) for x in evs + [e]): evs.append(e)
                elif rng.random() < .02: break
            ends(tuple(evs), rules, found, n)
    return found, n


def merge(found, n, f, m):
    for k, v in f.items():
        if k not in found or len(found[k][0]) > len(v[0]): found[k] = v
    for k, v in m.items(): n[k] = n.get(k, 0) + v


def old_commits(name, rules, size, runs):
    found, n = {}, {}
    for i in range(len(MENU)): merge(found, n, *part(("all", rules, (i, None), 1)))
    for i, j in itertools.product(range(len(MENU)), repeat=2):
        if i != j or MENU[i][0] != "revoke": merge(found, n, *part(("all", rules, (i, j), size)))
    whole = n[0]
    merge(found, n, *part(("random", rules, 1, runs)))
    print(f"   {name}: {whole} ends of all runs up to {size} events, {n[0] - whole} of random ones of 11; {n[1]} with several current keys, {n[2]} with several revokes;"
          f" lost beyond today: {sum(v for k, v in n.items() if isinstance(k, str) and 'would stand today' in k)}")
    for k in sorted(found): print(f"      {k}: {n[k]}; {story(*found[k])}")


def writes():
    print("Old commits, vouched for under the new key")
    by = dict(others="author")
    calls = [("the rules, all with a role on the same actor", by, 4, 6000), ("control: vouching goes by date alone", {}, 4, 6000)]
    for of in list(OF)[1:]: calls += [(f"{of}: the author seen a step in", dict(others="step", of=of), 4, 4000), (f"{of}: control, seen whole", dict(others="author", of=of), 4, 4000), (f"{of}: control, by date alone", dict(of=of), 4, 4000)]
    calls += [("control: a node vouches for its own vouch again unread", dict(by, review="no"), 3, 3000), ("Dan's clock 2 events slow", dict(by, slow=2), 3, 1500), ("control: nobody vouches", dict(vouches="no"), 3, 1500),
              ("control: a vouch under a rotated key stands", dict(by, chain="stand"), 3, 1500), ("control: others look at hearing alone, not at the date", dict(others="heard"), 3, 1500)]
    side_by_side([(old_commits, c, {}) for c in calls] + [(in_a_row, (), {})])


def in_a_row():
    print("   Revokes in a row, ten writes by Dan, all of whom hear of each before the next:")
    for chain in ("earlier", "again"):
        for apart in (False, True):
            row = []
            for turns in (1, 2, 3, 6):
                w = Writes(dict(chain=chain)); live = ["Ann", "Cat", "Dan"]
                for _ in range(10): w.do(("write", "Dan"))
                for q in live[1:] * 2: w.do(("sync", "Ann", q))
                for i in range(turns):
                    w.do(("revoke", "Ann", f"P{i}")) if not apart else None
                    if apart:       # each hears of the key and names before it hears another's vouch
                        c = w.make("Ann", "rotate", min(w.tips(w.see("Ann"))), f"k{len(w.all) + 1}", (), w.tips(w.see("Ann")), f"P{i}"); w.now += 1
                        for q in live: w.held[q].setdefault(c.id, (w.clock(q), w.now))
                        for q in live: w.act(q)
                    w.now += 1
                    for q in live[1:] * 2: w.do(("sync", "Ann", q))
                names = [c for c in w.all if c.kind == "vouch"]; ok = w.stands(w.see("Ann"))
                row.append(f"{turns}: {len(names)} vouches of {sum(len(c.names) for c in names)} IDs, {sum(c.kind == 'write' and c.id in ok for c in w.all)} writes stand")
            print(f"      naming {'the earlier vouch' if chain == 'earlier' else 'each write again'}, {'three nodes at once' if apart else 'the revoker first'}: " + "; ".join(row))


# ---- key units: honest revokes through several actors ----------------------------------------------------------------

# In the key unit of `on`: rotate (sigs: the (level, key)s it is signed with; new: (level, key)s; takes; knows: the ones its author
# held; seals) and yield (a key that gives way). In its role data: revoke, grant, vouch (names commits that stand), seal.
# sig: (direct actor, level, its keys, all of which signed). A seal: (key, actor, level, the actor's keys, all needed to open it).
K = namedtuple("K", "id kind on by date sigs new takes knows seals hist sig path slot role names")
# path: who made it, a step at a time: (actor, level, its keys) from the direct actor in, down to the node. Each sees its own next step.
# takes: a judge goes on with the current key it had first and else asks for all (`first`), or always asks for all, or takes any one
# due: a rotation is due where a current key is sealed amiss or its rotator is not seen to be in, or only where it is sealed amiss
# carry: with a rotation go its seals and the revoke it is for, its seals alone, or neither, where who brings it has no role on the actor
# yields: a node that is out lets the key it made give way; leaving: whoever ends the role it acts by first vouches for what counts below
# leftout: a new key goes to no actor whose keys lead back to the old one; keepoff: to a key due a rotation no seal or history is added
# unopened: a key is due too where a writer does not open it; whole: an admin's rotation is of every level
# within: those behind an actor take no key whose rotator is out; to: which current keys others seal to: for `read` all together, for write
#   and admin the one had first (`read`), or everywhere the one had first, or all
# follow: lower keys signed with an admin key count only where that is of the line the judge goes by
UNIT = dict(takes="first", due="rotator", carry="both", yields=True, leaving=True, first="vouch", strict=True, leftout=True, keepoff=True, unopened=True, whole=True, within=True, to="read", follow=True, loop="whole", vouch="author", readers=False)
ADMIN, WRITE, READ = 3, 2, 1
ROLE = "?rwa"


class Net:
    """People, actors and what each node holds, one node for each person. `world`: {actor: {who: role}}. `things`: those that are no actors."""

    def __init__(self, world, rules=None, blind=(), levels=(3, 2), things=()):
        self.r = {**UNIT, **(rules or {})}; self.world, self.all, self.now, self.n, self.levels, self.things = world, [], 0, 0, levels, frozenset(things)
        self.people = sorted({h for g in world.values() for h in g if h not in world})
        self.first = {(x, l): f"{x.lower()}{ROLE[l]}0" for x in world for l in self.lev(x)}
        self.owner = {k: x for (x, _), k in self.first.items()}
        self.seal0 = {(self.first[x, l], h, l, frozenset([self.first.get((h, l), h)])) for x, g in world.items() for h, r in g.items() for l in self.lev(x) if r >= l}
        self.hostile = set(); self.held = {p: {} for p in self.people}; self.bare = {p: set() for p in self.people}; self.made = {p: set() for p in self.people}
        self.scope = {p: self.under(p) - set(blind if p not in {h for b in blind for h in world[b]} else ()) for p in self.people}

    def lev(self, x): return (READ,) if x in self.things else self.levels

    def under(self, p):
        out, go = set(), [p]
        while go:
            h = go.pop()
            for x, g in self.world.items():
                if h in g and x not in out: out.add(x); go.append(x)
        return out

    def make(self, kind, on, by, sigs=(), new=(), takes=(), knows=(), seals=(), sig=None, slot=None, role=0, names=(), hist=(), path=()):
        c = K(len(self.all), kind, on, by, self.now, frozenset(sigs), tuple(new), frozenset(takes), frozenset(knows), frozenset(seals), frozenset(hist), sig, tuple(path), slot, role, frozenset(names))
        self.all.append(c); self.held[by][c.id] = self.now; return c

    def fresh(self, x, l): self.n += 1; return f"{x.lower()}{ROLE[l]}{self.n}"

    def see(self, p): return [self.all[i] for i in self.held[p]]

    def hear(self, p, q):
        """`p` takes from `q` the role data and keys of what it has a role on, and the key units of its direct actors. With `bare` a node
        has a rotation without its seals."""
        got = False
        for i in list(self.held[q]):
            c = self.all[i]
            if i in self.held[p]:
                if i in self.bare[p] and i not in self.bare[q] and c.on in self.scope[p]: self.bare[p].discard(i); got = True
                if i in self.bare[p] or i in self.bare[q]: continue
            if c.kind == "rotate" and self.r["carry"] == "both" and c.on in self.scope[p]:      # the revoke in it, where the role data did not come
                for j in c.names:
                    if j not in self.held[p]: self.held[p][j] = self.now; got = True
            if i in self.held[p]: continue
            if c.on in self.scope[p] or c.kind in ("rotate", "yield") and any(c.on in self.world[x] or any(self.all[j].kind == "grant" and self.all[j].on == x and self.all[j].slot == c.on for j in self.held[p]) for x in self.scope[p]):
                self.held[p][i] = self.now; got = True
                if c.kind == "rotate" and (i in self.bare[q] or self.r["carry"] == "neither" and c.on not in self.scope[p]): self.bare[p].add(i)
        return got


class Sight:
    """What follows from a set of commits: to `who`, that sees the roles and seals of what it has a role on, or to one that sees all."""

    def __init__(self, net, cs, who=None):
        self.net, self.cs, self.who = net, cs, who
        self.scope = net.scope[who] if who else set(net.world)
        self.tips, self.lab, self.roles = {}, {}, {}
        self.by = {k: c for c in cs if c.kind == "rotate" for _, k in c.new}
        self.line, self.over = {}, {}
        units = {x: ([c for c in cs if c.on == x and c.kind == "rotate"], [c for c in cs if c.on == x and c.kind == "yield"]) for x in net.world}
        for x in net.world: self.unit(x, *units[x])
        acts = {x: [c for c in cs if c.on == x and c.kind in ("revoke", "grant", "vouch")] for x in net.world}
        for _ in range(6):
            for x in net.world: self.judge(x, acts[x])
            if who and not net.r["within"] or not self.within(): break
            for x in self.over: self.unit(x, *units[x])
        self.seals = {}
        for k, *to in [s for s in net.seal0 if who is None or net.owner[s[0]] in self.scope] + [s for c in cs if c.on in self.scope and not (who and c.id in net.bare[who]) for s in c.seals]: self.seals.setdefault(k, set()).add(tuple(to))
        self.hist = {h for c in cs for h in c.hist}

    def unit(self, x, ss, ways):
        """The current keys of each level, by the key unit alone: what who has no role on `x` sees too."""
        if x in self.net.things:
            gone = {k for s in ss for k in s.takes}
            self.tips[x, 1] = {k for k in {self.net.first[x, 1]} | {k for s in ss for _, k in s.new} if k not in gone}; self.line[x, 1] = frozenset(self.tips[x, 1]); return
        lost = {k for c in ways for k in c.takes}
        low = {s.id: min(l for l, _ in s.sigs) for s in ss}
        ups = [s for s in ss if s.new[0][0] == 3]
        gone = {k for s in ups for k in s.takes} | lost
        self.tips[x, 3] = {k for k in {self.net.first[x, 3]} | {k for s in ups for l, k in s.new if l == 3} if k not in gone}
        by = {k: s for s in ss for _, k in s.new}
        self.line[x, 3] = self.over[x] if self.over.get(x, NONE) and self.over[x] <= self.tips[x, 3] else self.taken(x, 3); root, go = set(), list(self.line[x, 3])
        while go:
            k = go.pop()
            if k not in root:
                root.add(k); go += by[k].takes if k in by else ()
        admin = [s for s in ss if low[s.id] == 3 and (not self.net.r["follow"] or any(k in root for _, k in s.sigs)) and (s in ups or all(k not in lost and all(s.id in t.knows for t in ups if k in t.takes) for _, k in s.sigs))]
        good = list(admin)
        for s in ss:
            if low[s.id] == 3: continue
            keys, go = set(), [k for _, k in s.sigs]
            while go:
                k = go.pop()
                if k in keys: continue
                keys.add(k)
                if k in by and low[by[k].id] < 3: go += [j for _, j in by[k].sigs]
            root = all(k in by or k in (self.net.first[x, m] for m in self.net.levels) for k in keys)
            if root and not any(t.takes & keys and s.id not in t.knows for t in admin): good.append(s)
        gone = {k for s in good for k in s.takes} | lost
        for m in self.net.levels[1:]: self.tips[x, m] = {k for k in {self.net.first[x, m]} | {k for s in good for l, k in s.new if l == m} if k not in gone}; self.line[x, m] = self.taken(x, m)

    def taken(self, x, l):
        """The keys a commit must be signed with: from the first key on, the successor this node had first; all where none was."""
        tips = frozenset(self.tips[x, l])
        if len(tips) < 2 or self.who is None or self.net.r["takes"] != "first": return tips
        held, go, seen = self.net.held[self.who], [self.net.first[x, l]], set(); out = set()
        while go:
            k = go.pop()
            if k in tips: out.add(k)
            if k in tips or k in seen: continue
            seen.add(k)
            nxt = {(held[c.id], j) for c in self.cs if c.on == x and c.kind in ("rotate", "yield") and k in c.takes for m, j in c.new if m == l}
            go += [j for t, j in nxt if t == min(nxt)[0]]       # those it had at one time: all that came of them
        return frozenset(out) or tips

    def within(self):
        """Who has a role on `x` sees whose rotation is whose: of several current keys those count whose rotator is in. True if that changed any."""
        did = False
        for (x, l), t in self.tips.items():
            if x not in self.scope or len(t) < 2: continue
            on = frozenset(k for k in t if k not in self.by or self.isin(x, self.by[k].path))
            if on and self.line[x, l] != on:
                self.line[x, l] = on; did = True
                if l == 3: self.over[x] = on
        return did

    def to(self, h, l):
        """The keys of `h` that this node seals to."""
        return self.cur(h, l) if h not in self.net.world or (self.net.r["to"] == "all" or self.net.r["to"] == "read" and l < 2) and not (h in self.scope and self.net.r["within"]) else self.line[h, l]

    def cur(self, h, l): return frozenset(self.tips[h, l]) if h in self.net.world else frozenset([h])

    def good(self, h, l, ks):
        """Whether what is signed with `ks` is taken as signed by `h` now."""
        if h not in self.net.world: return True
        return bool(self.tips[h, l] & ks) if self.net.r["takes"] == "any" else bool(self.tips[h, l]) and self.line[h, l] <= ks

    def fresh(self, c): return self.good(*c.sig)

    def whole(self, h, l, ks): return h not in self.net.world or bool(self.tips[h, l]) and self.tips[h, l] <= ks

    def isin(self, x, path):
        """Whether its author is seen to be in: at each step that this node sees, the actor has the role; where it sees no further, its keys are current."""
        for h, l, ks in path:
            if x in self.scope and self.roles[x].get(h, 0) < l: return False
            if h not in self.net.world: return True
            if h not in self.scope: return self.good(h, l, ks)
            x = h
        return False

    def right(self, x, l, k):
        """Whether a key is sealed to current keys of actors with the role alone, and to some if there are any."""
        return bool(self.seals.get(k) or not any(r >= l for r in self.roles[x].values())) and all(
            self.roles[x].get(h, 0) >= l and aks <= self.cur(h, l) for h, _, aks in self.seals.get(k, ()))

    def judge(self, x, cs):
        """Role data by the ordinary rules: an act falls to a counting revoke of its direct actor that does not list it."""
        if x not in self.scope: self.roles[x] = {}; return
        role = dict(self.net.world[x])
        for c in cs:
            if c.kind == "grant": role[c.slot] = max(c.role, role.get(c.slot, 0))
        cs = [c for c in cs if min(c.sig[1], role.get(c.sig[0], 0)) >= (3 if c.kind != "vouch" else 2)]
        def rests(c): return [] if self.fresh(c) else [[n for n in cs if n.kind == "vouch" and c.id in n.names and n.sig[1] >= c.sig[1]]]
        lab = grounded(cs, lambda d, c: d.kind == "revoke" and d.slot == c.sig[0] and c.id not in d.names, rests)
        self.lab.update({c.id: v for c, v in lab.items()})
        ends = [c for c in cs if c.kind == "revoke" and lab[c]]
        self.roles[x] = {h: r for h, r in role.items() if (h in self.net.world[x] or any(c.kind == "grant" and c.slot == h and lab[c] for c in cs)) and not any(e.slot == h for e in ends)}

    def levels(self, p):
        lev, go = {p: 3}, True
        while go:
            go = False
            for x, g in self.roles.items():
                m = max([min(r, lev.get(h, 0)) for h, r in g.items()] or [0])
                if m > lev.get(x, 0): lev[x] = m; go = True
        for x in self.net.things: lev.setdefault(x, 0)
        return lev

    def opened(self, seeds):
        out, go = set(seeds), True
        while go:
            more = {k for k, to in self.seals.items() if k not in out and any(aks <= out for _, _, aks in to)} | {o for k, o in self.hist if k in out and o not in out}
            out |= more; go = bool(more)
        return out

    def leads(self, h, l, keys):
        """Whether a current key of `h` leads back, by the seals, to one of `keys`."""
        seen, go = set(), list(self.cur(h, l))
        while go:
            k = go.pop()
            if k in keys: return True
            if k in seen: continue
            seen.add(k); go += [a for _, _, aks in self.seals.get(k, ()) for a in aks]
        return False


def signs(net, s, p, x, lev, has, least=2):
    """The direct actor of `x`, level and current keys that `p` signs with, all it opens; an admin's where it may. None if it can not."""
    for l in range(3, least - 1, -1):
        for h, r in sorted(s.roles[x].items(), key=lambda y: (y[0] != p, y[0])):
            if r >= l and lev.get(h, 0) >= l and s.cur(h, l) & has: return h, l, s.cur(h, l) & has


def path(s, p, x, l, lev, has, sig=None):
    """The steps from a direct actor of `x` down to `p`, each with the role `l`."""
    def go(x, seen):
        for h, r in sorted(s.roles[x].items(), key=lambda y: (y[0] != p, y[0])):
            if x == start and sig and h != sig[0] or r < l or h in seen or lev.get(h, 0) < l or not s.cur(h, l) & has: continue
            if h == p: return ((p, l, frozenset([p])),)
            if h in s.net.world and (rest := go(h, seen | {h})): return ((h, l, s.cur(h, l) & has),) + rest
    start = x; return go(x, {x}) or ()


def act(net, s, kind, x, p, sign, lev, has, **more): return net.make(kind, x, p, sig=sign, path=path(s, p, x, sign[1], lev, has, sign), **more)


def vouches(net, s, p, x, lev, has):
    """`p` vouches for the role commits on `x` that another judge may not take: those not under all current keys. True if it made a vouch."""
    sign = signs(net, s, p, x, lev, has)
    if not sign: return False
    def done(c): return (s.whole(*c.sig) if net.r["strict"] else s.fresh(c)) or c.sig[0] == sign[0] and c.sig[1] >= sign[1] and c.sig[2] >= sign[2]     # as good as `p` can make it
    names = set()
    for c in s.cs:
        if c.on != x or c.kind not in ("revoke", "grant", "vouch") or done(c) or c.sig[1] > sign[1]: continue
        if any(n.kind == "vouch" and c.id in n.names and done(n) for n in s.cs): continue
        h, l, ks = c.sig
        inn = s.isin(x, c.path) if h in net.scope[p] else False
        when = [t for t in s.cs if t.kind == "rotate" and t.on == h and (t.takes & ks or any(m == l and k in s.tips[h, l] and k not in ks for m, k in t.new))]
        intime = all(net.held[p][c.id] < t.date and net.held[p][c.id] < net.held[p][t.id] for t in when)
        if c.by == p and s.levels(p).get(h, 0) >= l or intime or net.r["vouch"] == "author" and inn: names.add(c.id)
    if names: act(net, s, "vouch", x, p, sign, lev, has, names=names)
    return bool(names)


def owed(net, p, had=None):
    """What a node owes by what it holds, made as one act; False at rest. `had`: what it saw and its roles before the revoke it is making."""
    was, had = had or (None, None)
    s = Sight(net, net.see(p), p); lev = {x: max(l, (had or {}).get(x, 0)) for x, l in {**(had or {}), **s.levels(p)}.items()}
    has = s.opened({p} | (net.made[p] if had else set())); on = sorted(net.scope[p])
    if (not had or net.r["leaving"]) and net.r["first"] == "vouch" and any(vouches(net, s, p, x, lev, has) for x in on): return True
    actors = [x for x in on if x not in net.things]
    def isout(x, l, k): return not (had and k in net.made[p]) and net.r["due"] == "rotator" and k in s.by and not s.isin(x, s.by[k].path)
    # which it may rotate, by the keys it opens: with a higher key it sees to every one of a level, else to those it opens; to every read key
    def can(x, l):
        for m in (3, 2) if l < 3 else (3,):
            if lev.get(x, 0) >= max(l, m) and s.tips[x, m] & has: return {(m, k) for k in s.tips[x, m] & has}
        if net.r["readers"] and l == 1 and lev.get(x, 0) and s.tips[x, 1] & has: return {(1, k) for k in s.tips[x, 1] & has}
    def mine(x, l): return s.tips[x, l] if l == 1 or min((m for m, _ in can(x, l) or ()), default=l) > l else s.tips[x, l] & has
    bad = {(x, l) for x in actors for l in net.levels if not s.tips[x, l] or any(not s.right(x, l, k) or isout(x, l, k) for k in mine(x, l))}
    if net.r["yields"]:
        did = False
        for c in s.cs:
            if c.kind != "rotate" or c.by != p or c.on in net.things: continue
            for l, k in c.new:
                tips = s.tips[c.on, l]
                if k not in tips or lev.get(c.on, 0) >= l or len(tips) < 2: continue
                # to the best: sealed to nobody who is out, then to all who are in
                def worth(t): return bool(s.seals.get(t)) and s.right(c.on, l, t), {h for h, r in s.roles[c.on].items() if r >= l} <= {h for h, _, _ in s.seals.get(t, ())}
                t = max(sorted(tips), key=worth)
                if worth(k) != (True, True) and t != k: net.make("yield", c.on, p, [(l, k)], takes=[k], new=[(l, t)]); did = True
        if did: return True
    if net.r["unopened"]:       # who may write an actor and does not open a key below its own
        bad |= {(x, l) for x in actors for l in net.levels[1:] if lev.get(x, 0) >= max(l, 2) and can(x, l) and (l == 1 or min(m for m, _ in can(x, l)) > l) and not s.tips[x, l] <= has}
    # with these it rotates what is sealed to a key that goes
    plan = {y for y in bad if can(*y)}
    go = net.r["loop"] == "whole"
    while go:
        if net.r["whole"]: plan |= {(x, l) for x, m in plan if can(x, 3) for l in net.levels}       # an admin's rotation is of every level
        more = {(x, l) for x in actors for l in net.levels if (x, l) not in plan and can(x, l) and any((h, m) in plan for k in mine(x, l) for h, m, _ in s.seals.get(k, ()))}
        plan |= more; go = bool(more)
    if net.r["loop"] == "step" and plan: x = min(plan)[0]; plan = {y for y in plan if y[0] == x}
    new = {y: net.fresh(*y) for y in sorted(plan)}; net.made[p].update(new.values())
    for x in sorted({x for x, _ in plan}):
        ls = [l for l in net.levels if (x, l) in plan]; seals, hist = set(), set()
        for l in ls:
            old = {k for k in s.seals if k[:-1].rstrip("0123456789") == f"{x.lower()}{ROLE[l]}" or k == net.first[x, l]}
            for h, r in s.roles[x].items():
                if r < l: continue
                if (h, l) in new: aks = frozenset([new[h, l]])
                elif h in net.world and (not s.tips[h, l] or net.r["leftout"] and s.leads(h, l, old)): continue       # left out
                else: aks = s.to(h, l)
                seals.add((new[x, l], h, l, aks))
            if l == 1: hist |= {(new[x, 1], k) for k in keys_of(net, s, x) if k in has}
        sigs = can(x, ls[0]); low = min(l for l, _ in sigs)
        net.make("rotate", x, p, sigs, [(l, new[x, l]) for l in ls], {k for l in ls for k in (s.tips[x, l] & has if l == low else s.tips[x, l])}, {c.id for c in s.cs if c.on == x and c.kind == "rotate"}, seals, hist=hist,
                 path=path(s, p, x, low, s.levels(p), has) or had and path(was, p, x, low, had, was.opened({p})) or (), names={c.id for c in s.cs if c.on == x and c.kind == "revoke"})
    if plan: return True
    for x in on:        # who has the role and lacks a seal, and old read keys that no history hands on
        sign = signs(net, s, p, x, lev, has)
        if not sign: continue
        add = set()
        spoilt = {k for l in net.lev(x) for k in s.tips[x, l] if not s.right(x, l, k) or isout(x, l, k)} if net.r["keepoff"] else set()     # to a key due a rotation nothing is added
        for l in net.lev(x):
            for k in s.tips[x, l] & has - spoilt:
                to = {h for h, _, aks in s.seals.get(k, ())}
                add |= {(k, h, l, s.to(h, l)) for h, r in s.roles[x].items() if r >= l and h not in to and s.cur(h, l) and not (net.r["leftout"] and s.leads(h, l, set() if h not in net.world else {j for j in keys_of(net, s, x, l) if j not in s.tips[x, l]}))}
        hist = set()
        if 1 in net.lev(x):
            for k in sorted(s.tips[x, 1] & has - spoilt):
                if net.r.get("history", True): hist |= {(k, j) for j in keys_of(net, s, x) & has - s.opened({k}) if j not in s.tips[x, 1]}
        if add or hist: act(net, s, "seal", x, p, sign, lev, has, seals=add, hist=hist); return True
    return net.r["first"] != "vouch" and (not had or net.r["leaving"]) and any(vouches(net, s, p, x, lev, has) for x in on)


def keys_of(net, s, x, l=1): return {net.first[x, l]} | {k for c in s.cs if c.kind == "rotate" and c.on == x for m, k in c.new if m == l}


class NoRest(Exception): pass


def alone(net, p):
    for n in range(12):
        if not owed(net, p): return n
    raise NoRest("a node alone never comes to rest")


def user(net, ev):
    """A user ends or gives a role, and the node does alone what follows; False where they may not."""
    net.now += 1; what, p, x, h, *role = ev
    s = Sight(net, net.see(p), p); lev, has = s.levels(p), s.opened({p})
    if x not in net.scope[p] or (h in s.roles[x]) != (what == "revoke") or h == p: return False
    sign = signs(net, s, p, x, lev, has, 3)
    if not sign: return False
    act(net, s, what, x, p, sign, lev, has, slot=h, role=role[0] if role else 0, names={c.id for c in s.cs if c.on == x and s.lab.get(c.id)})
    if what == "grant" and h not in net.world: net.scope[h] = net.scope[h] | {x} | net.under(x)
    if what == "revoke":
        for _ in range(4):
            if not owed(net, p, (s, lev)): break
    alone(net, p); return True


def rival(net, q, x, to):
    """`q` signs a rotation of `x` with the oldest keys it has, seals it to nobody, and shows it to `to`."""
    net.now += 1; s = Sight(net, net.all); has = s.opened({q}); inn = s.levels(q).get(x, 0)
    if net.first[x, 3] not in has or inn: return False
    ls = [l for l in net.levels]; new = [(l, net.fresh(x, l)) for l in ls]; net.made[q].update(k for _, k in new)
    c = net.make("rotate", x, q, {(3, net.first[x, 3])}, new, {net.first[x, l] for l in ls}); net.held[to][c.id] = net.now; net.hostile.add(q)
    return True


def again(net, q, x, to):
    """`q`, that made a rival, signs with it a new key for every level below, sealed to all that have the role, and shows it to `to`."""
    net.now += 1; s = Sight(net, net.all); mine = [c for c in net.all if c.kind == "rotate" and c.on == x and c.by == q and c.new[0][0] == 3]
    if not mine or q not in net.hostile: return False
    new = {l: net.fresh(x, l) for l in net.levels[1:]}; net.made[q].update(new.values())
    c = net.make("rotate", x, q, {(3, mine[-1].new[0][1])}, sorted(new.items(), reverse=True), {k for l in new for k in s.tips[x, l]}, {c.id for c in net.all if c.on == x and c.kind == "rotate"},
                 {(new[l], h, l, s.cur(h, l)) for l in new for h, r in s.roles[x].items() if r >= l})
    net.held[to][c.id] = net.now; return True


def everyone(net): exchange(net, net.people); return True


def do(net, e): return dict(sync=sync, rival=rival, again=again, all=everyone).get(e[0], lambda net, *_: user(net, e))(net, *e[1:])


def exchange(net, live):
    while any([net.hear(p, q) for p in live for q in live if p != q]): pass


def settled(net, live, how, rng, cap=10):
    for rounds in range(cap):
        net.now += 1; exchange(net, live); net.now += 1
        if how == "at once": acts = [owed(net, p) for p in live]        # none hears of another's before it has made its own
        elif how == "some at once": acts = [rng.random() < .5 and owed(net, p) for p in live] + [rounds < 3 or any(owed(copy.deepcopy(net), p) for p in live)]
        else:
            acts = []
            for p in rng.sample(live, len(live)):
                while any([net.hear(p, q) for q in live if p != q]): pass
                acts.append(alone(net, p))
        if not any(acts): return rounds
    raise NoRest(f"never comes to rest, all acting {how}")


def wrong(net, live):
    """What is wanted and is not so, once the living have exchanged everything; None where the role data itself is a fork."""
    cs = {i for p in live for i in net.held[p]}; s = Sight(net, [net.all[i] for i in sorted(cs)]); out = set()
    if any(v is None for v in s.lab.values()): return None
    lev = {p: s.levels(p) for p in net.people}
    every = Sight(net, net.all); see = {p: Sight(net, net.see(p), p) for p in live}; opens = {p: see[p].opened({p}) for p in live}
    revoked = sorted({c.slot for c in net.all if c.kind == "revoke" and c.slot in net.people and c.id in cs})
    adv = {who: every.opened(set(who) | set().union(*(net.made[p] for p in who))) for n in (1, 2) for who in itertools.combinations(revoked, n)}
    for x in net.world:
        if x in net.things: continue
        judges = [p for p in live if x in net.scope[p] and lev[p].get(x, 0) or any(x in s.roles[y] and lev[p].get(y, 0) for y in net.scope[p])]
        for l in net.levels:
            inn = [p for p in live if x in net.scope[p] and lev[p].get(x, 0) >= l]; t = s.line[x, l]
            if not inn: continue
            if not t or not any(t <= opens[p] for p in inn): out.add("a fork: nobody opens all current keys")
            elif not all(t <= opens[p] for p in inn): out.add("one still in is locked out")
            for j in judges:
                ask = see[j].line[x, l]
                if not ask or not any(ask <= opens[p] for p in inn): out.add("a judge takes nothing from anyone still in")
                for who, has in adv.items():
                    if ask <= has and all(lev[p].get(x, 0) < l for p in who): out.add("a judge still takes one revoked" if len(who) == 1 else "a judge takes two revoked together")
    for c in net.all:
        if c.kind == "rotate" and c.id in cs and any(i not in cs for i in c.names): out.add("a revoke is lost, though the rotation for it is heard")
    for p in live:
        if any(see[p].roles[x] != s.roles[x] for x in net.scope[p] if lev[p].get(x, 0)): out.add("two still in judge the roles apart")
    for c in net.all:
        if c.kind == "revoke" and c.id in cs and not s.lab.get(c.id) and lev[c.by].get(c.sig[0], 0) >= 3 and s.roles[c.on].get(c.sig[0], 0) == 3 and c.slot in s.roles[c.on]: out.add("a revoke by one who is still in fell")
    return out


def tale(world, evs, gone, how):
    return "; ".join(f"{x}: " + ", ".join(f"{h} {ROLE[r]}" for h, r in g.items()) for x, g in world.items()) + " | " + "; ".join(" ".join(map(str, e)) for e in evs) + (f"; {gone} gone" if gone else "") + f" | {how}"


def world_of(rng, size, loops):
    """A random world, and events with random exchanges between."""
    actors = "ABM"[:size]; world = {}
    for i, x in enumerate(actors):
        g = {p: rng.choice((2, 3, 3)) for p in rng.sample(PEOPLE, rng.choice((2, 3, 4) if not i else (0, 1, 1, 2)))}
        if i: g[actors[rng.randrange(i)]] = rng.choice((2, 3, 3))
        if i == 2 and rng.random() < .3: g["A"] = rng.choice((2, 3)); g["B"] = rng.choice((2, 3))
        world[x] = g
    if loops and size > 1: world["A"][rng.choice(actors[1:])] = rng.choice((2, 3))
    return world


PEOPLE = ("Ann", "Ben", "Cat", "Dan", "Eve")


def tries(name, rules, jobs, seed=0, known="all", late=False):
    """Failures by kind with the smallest story, over `jobs`: (world, events, who is gone, how they settle, blind). `known`: whether all
    have heard what the gone one made, or one node alone. `late`: counts what a node takes that hears all at one time."""
    found, n, skipped, most, collided, acts, given, stopped = {}, 0, 0, 0, 0, 0, 0, 0
    rng = random.Random(seed)
    for world, evs, gone, how, blind in jobs:
        net = Net(world, rules, blind)
        try:
            if not all(do(net, e) for e in evs): continue
            if gone and gone not in net.people: continue
            live = [p for p in net.people if p != gone and p not in net.hostile]
            if not live: continue
            for p in (live if known == "all" else rng.sample(live, 1)) if gone else ():
                for _ in range(3): net.hear(p, gone)
            collided += any(len(t) > 1 for t in Sight(net, net.all).tips.values())
            most = max(most, settled(net, live, how, rng, 40 if how == "some at once" else 10)); bad = wrong(net, live)
        except NoRest as e: bad = None if None in Sight(net, net.all).lab.values() else {str(e)}
        if bad is None: skipped += 1; continue
        n += 1; acts += len(net.all)
        if late:
            s = Sight(net, net.all); hostile = {e[2] for e in evs if e[0] == "rival"}
            stopped += any(len(s.tips[x, 3]) > 1 for x in hostile)
        if bad and gone:        # one gone that is out by the rules: a fork by a revoked admin, as any lost node of one makes
            s = Sight(net, net.see(live[0]) if known == "one" else net.all); lev = s.levels(gone)
            if any(c.by == gone and c.kind == "rotate" and any(k in s.tips[c.on, l] and lev.get(c.on, 0) < l for l, k in c.new) for c in net.all): given += 1; continue
        for b in bad:
            size = (len([e for e in evs if e[0] != "sync"]), len(evs), sum(map(len, world.values())), bool(gone))
            m, was = found.get(b, (0, None)); found[b] = (m + 1, min(was, (size, tale(world, evs, gone, how))) if was else (size, tale(world, evs, gone, how)))
    print(f"   {name}: {n} runs, {collided} with concurrent keys, at most {most} rounds, {acts} commits" + (f"; {skipped} left out, the role data itself a fork" if skipped else "")
          + (f"; {given} forks by the lost node of one revoked" if given else "") + (f"; in {stopped} one that hears all at one time is asked to choose" if late else ""))
    for b, (m, (_, t)) in sorted(found.items()): print(f"      {b}: {m}; {t}", flush=True)


def sync(net, p, q):
    net.now += 1
    if p not in net.people or q not in net.people: return True
    net.hear(p, q), net.hear(q, p); alone(net, p); alone(net, q); return True


def random_jobs(n, seed, loops, gone, new=True):
    rng = random.Random(seed); out = []
    while len(out) < n:
        world = world_of(rng, rng.choice((2, 2, 3)), loops); net = Net(world); evs, blind = [], ()
        for _ in range(rng.randint(2, 5)):
            for _ in range(20):
                if rng.random() < .3: evs.append(("sync", *rng.sample(net.people, 2))) if len(net.people) > 1 else None; break
                p, x = rng.choice(net.people), rng.choice(sorted(world))
                e = ("revoke", p, x, rng.choice(sorted(world[x]))) if rng.random() < .8 or not new else ("grant", p, x, rng.choice(net.people), rng.choice((2, 3)))
                if x in net.scope[p] and e[3] != p and e not in evs: evs.append(e); break
        out.append((world, evs, rng.choice(net.people) if gone else None, rng.choice(("at once", "in turn")), blind))
    return out


def small_jobs(gone):
    """Every pair or three of revokes made apart in some small worlds."""
    a, w = 3, 2
    ws = [{"A": {"Ann": a, "Ben": a, "Cat": a, "Dan": w}, "B": {"A": r, "Zoe": a}, "M": {"B": q}} for r in (a, w) for q in (a, w)]
    ws += [{"A": {"Ann": a, "Ben": a}, "B": {"Cat": a, "Ben": a}, "M": {"A": r, "B": q, "Zoe": a}} for r in (a, w) for q in (a, w)]
    out = []
    for world in ws:
        ends = [("revoke", p, x, h) for x in world for h in world[x] for p in sorted({p for g in world.values() for p in g if p not in world}) if p != h]
        ends = [e for e in ends if e[2] in Net(world).scope[e[1]]]
        for n in (1, 2, 3):
            for evs in itertools.combinations(ends, n):
                if len({e[1] for e in evs}) < n: continue
                for how in ("at once", "in turn"):
                    for g in [None] + (sorted({p for x in world.values() for p in x if p not in world}) if gone else []): out.append((world, evs, g, how, ()))
    return out


def units():
    print("Revokes made apart, through two and three actors, each with a key unit")
    calm, lossy, sm = small_jobs(False), small_jobs(True)[::4], small_jobs(True)[::9]
    rnd, loops, gone = random_jobs(12000, 1, False, False), random_jobs(3000, 2, True, False), random_jobs(3000, 3, False, True)
    half = [(w, e, g, "some at once", b) for w, e, g, _, b in loops]
    # Zoe gives A a role on B, and nobody in A hears of B
    unheard = [({"A": {"Ann": 3, "Ben": 3, "Cat": 3}, "B": {"Zoe": 3, "A": r}, "M": {"B": q}}, evs, None, how, ("B", "M")) for r in (3, 2) for q in (3, 2) for how in ("at once", "in turn")
               for evs in ([("revoke", "Ann", "A", "Ben")], [("revoke", "Ann", "A", "Ben"), ("revoke", "Ben", "A", "Cat")], [("revoke", "Ann", "A", "Ben"), ("revoke", "Cat", "A", "Ben")])]
    runs = [("the rules, small worlds", {}, calm), ("the rules, random", {}, rnd), ("the rules, a loop of actors", {}, loops), ("... each round only some act", {}, half),
            ("the rules, small, one node gone for good", {}, lossy), ("the rules, random, one gone for good", {}, gone), ("a grant to A that none in A has heard of", {}, unheard)]
    one = [(f"one node gone, heard by one other alone, {n}{t}", d, j) for t, d in (("", {}), ("; control: the seals go along, not the revoke", dict(carry="seals")), ("; control: neither goes along", dict(carry="neither"))) for n, j in (("small", sm), ("random", gone))]
    for t, d in (("control: a node that is out does not let its key give way", dict(yields=False)), ("whoever ends the role it acts by vouches for nothing first", dict(leaving=False)), ("keys and seals before vouches", dict(first="keys")),
                 ("control: a key whose rotator is out is not due", dict(due="seals")), ("an admin's rotation only of the levels due", dict(whole=False)), ("vouched for by date alone", dict(vouch="time")),
                 ("a vouch only where this node itself needs it", dict(strict=False)), ("control: a loop's keys are made one after the other", dict(loop="step"))):
        runs += [(f"{t}, small", d, calm[::2]), (f"{t}, random", d, rnd[:4000]), (f"{t}, loops", d, loops)]
    side_by_side([(tries, r, {}) for r in runs] + [(tries, r, dict(known="one")) for r in one])


def rivals():
    print("One revoked, that all have heard of, makes a rival of the actor's keys and seals it to nobody")
    jobs = []
    for world, evs, _, how, blind in small_jobs(False)[::3] + random_jobs(3000, 1, False, False):
        out = sorted({(e[3], e[2]) for e in evs if e[0] == "revoke" and e[3] not in world})
        if not out: continue
        q, x = out[0]; to = [p for p in Net(world).people if p != q and x in Net(world).scope[p]]
        if to: jobs.append((world, (*evs, ("all",), ("rival", q, x, to[-1])), None, how, blind))
    side_by_side([(tries, (n, d, jobs), dict(late=True)) for n, d in (("the rules", {}), ("control: every judge asks for all", dict(takes="all")), ("control: those behind the actor go by what they had first too", dict(within=False)),
                                                                     ("control: every seal is to all current keys", dict(to="all")), ("every seal is to the key had first", dict(to="first")))])


if __name__ == "__main__":
    for name in sys.argv[1:] or ("pairs", "writes", "units", "rivals"): globals()[name]()
