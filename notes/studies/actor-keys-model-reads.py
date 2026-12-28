"""Study models for actor-keys.md: read keys, and blind stores. The actors, their keys and revokes are those of actor-keys-model.py.

    python3 actor-keys-model-reads.py [PART ...]
    reads    who opens what is written on a thing T, once somebody is revoked from an actor on the way to it, at any depth
    apart    T's writer has no role on the actor: two revoked apart, or a revoked admin that makes a rival of its keys
    gone     a node is gone for good, and whether a reader may rotate the read key
    stores   what a blind store takes, over every order

What is written before a rotation is due: T's writer rotates T's read key first where that is due. In `stores` levels are write and
admin, and serving is by the keys that count alone.
"""
import importlib.util
import itertools
import pathlib
import random
import sys
from collections import namedtuple

spec = importlib.util.spec_from_file_location("model", pathlib.Path(__file__).with_name("actor-keys-model.py"))
sys.modules["model"] = model = importlib.util.module_from_spec(spec); spec.loader.exec_module(model)
from model import Net, NoRest, Sight, act, alone, do, exchange, keys_of, settled, side_by_side, signs, tale, world_of

# seals: a rotation of T is due where a seal is amiss; author: also where its commit is signed with a key no longer current; history: a
# new key hands on the ones before
READS = dict(seals=True, author=True, history=True)


class Text:
    """What was written on a thing: under which keys (all needed), by whom, what its writer had heard, and who had a role then."""
    def __init__(self, on, by, keys, heard): self.on, self.by, self.keys, self.heard = on, by, frozenset(keys), frozenset(heard)


def write(net, p, x, r):
    """`p` writes on `x`, rotating its read key first where that is due. None where it may not, False where it is locked out."""
    net.now += 1; alone(net, p)
    s = Sight(net, net.see(p), p); lev, has = s.levels(p), s.opened({p})
    if x in net.derived:
        a = net.derived[x]
        if lev.get(a, 0) < 2: return None
        ks = s.to(a, 1)
        if not ks or not ks <= has: return False
        net.texts.append(Text(x, p, ks, net.held[p])); return True
    if lev.get(x, 0) < 2: return None
    sign = signs(net, s, p, x, lev, has)
    if not sign: return False
    tips = s.tips[x, 1]
    def due(k):
        if k not in has or r["seals"] and not s.right(x, 1, k): return True
        c = s.by.get(k)
        return r["author"] and c is not None and not (s.roles[x].get(c.sig[0], 0) >= c.sig[1] and s.good(*c.sig) and s.isin(x, c.path))
    if not tips or any(due(k) for k in tips):
        new = net.fresh(x, 1); net.made[p].add(new); net.n_rot += 1
        seals = {(new, h, 1, s.to(h, 1)) for h, g in s.roles[x].items() if s.to(h, 1)}
        hist = {(new, k) for k in keys_of(net, s, x) & has} if r["history"] else set()
        act(net, s, "rotate", x, p, sign, lev, has, new=[(1, new)], takes=tips, seals=seals, hist=hist)
        tips = {new}
    net.texts.append(Text(x, p, [max(tips, key=lambda k: int(k[len(x) + 1:]))], net.held[p])); return True


def rogue(net, q, x, to):
    """`q`, out of `x`, rotates its read key by the oldest keys it has, properly sealed to all current ones, and shows it to `to`."""
    net.now += 1; s = Sight(net, net.all); has = s.opened({q})
    if s.levels(q).get(x, 0): return False
    old = [(h, l, frozenset([net.first[h, l]])) for h, r in net.world[x].items() if h in net.world for l in (3, 2) if r >= l and net.first[h, l] in has]
    old += [(q, r, frozenset([q])) for h, r in net.world[x].items() if h == q and r >= 2]
    if not old: return False
    new = net.fresh(x, 1); net.made[q].add(new); net.hostile.add(q)
    c = net.make("rotate", x, q, sig=old[0], path=(), new=[(1, new)], takes=s.tips[x, 1], seals={(new, h, 1, s.cur(h, 1)) for h in s.roles[x]}, hist={(new, k) for k in keys_of(net, s, x)} & s.hist)
    net.held[to][c.id] = net.now
    return True


def step(net, e, r): return write(net, e[1], e[2], r) if e[0] == "write" else rogue(net, *e[1:]) if e[0] == "rogue" else do(net, e)


def run(world, derived, evs, gone, how, rules, r, rng):
    """The kinds of failure of one run; None if it cannot be."""
    net = Net(world, rules, levels=(3, 2, 1), things=[x for x in world if x in ("T",)]); net.derived, net.texts, net.n_rot = derived, [], 0
    try: ok = all(step(net, e, r) for e in evs)
    except NoRest: return {"a node alone never comes to rest"}, 0
    if not ok: return None
    live = [p for p in net.people if p not in gone and p not in net.hostile]
    if gone:
        one = rng.choice(live)
        for _ in range(3): [net.hear(one, g) for g in gone]
    bad = set(); early = len(net.texts)
    try: settled(net, live, how, rng, 12)
    except NoRest: return None if None in Sight(net, net.all).lab.values() else ({"never comes to rest"}, 0)
    if None in Sight(net, net.all).lab.values(): return None
    def seen(): return Sight(net, [net.all[i] for i in sorted({i for p in live for i in net.held[p]})])
    ref = seen(); lev = {p: ref.levels(p) for p in net.people}
    things = [x for x in net.things] + list(derived)
    def on(x): return x if x not in derived else derived[x]
    for x in things:
        for p in rng.sample(live, len(live)):
            exchange(net, live); w = write(net, p, x, r)
            if w is False and lev[p].get(on(x), 0) >= 2: bad.add("a writer still in cannot write")
    exchange(net, live)
    for p in live: alone(net, p)
    exchange(net, live); ref = seen(); lev = {p: ref.levels(p) for p in net.people}
    def why(s):
        """What on the way is still open to one who is out: an actor whose own writer has not come, or one with nobody left on it."""
        for x in net.world:
            if x in net.things or x == "T": continue
            amiss = [k for k in s.tips[x, 1] if not s.right(x, 1, k) or k in s.by and not s.isin(x, s.by[k].path)]
            if amiss: return ", an actor on the way with nobody left on it" if not any(s.levels(p).get(x, 0) for p in net.people) else ", an actor on the way waiting for a writer of its own"
        return ""
    every = Sight(net, net.all); adv = {q: every.opened({q} | net.made[q]) for q in net.people}; see = {p: Sight(net, net.see(p), p) for p in live}; opens = {p: see[p].opened({p}) for p in live}
    ever = {c.slot for c in net.all if c.kind == "revoke"}
    for i, t in enumerate(net.texts):
        if t.by in gone or t.by in net.hostile and not lev[t.by].get(on(t.on), 0): continue
        for q in net.people:
            if lev[q].get(on(t.on), 0) or not (t.keys <= adv[q]): continue
            if i >= early: bad.add("new text open to one who is out" + why(ref))
            else:       # what the writer had heard, with the revokes its rotations are for
                h = Sight(net, [net.all[j] for j in sorted(t.heard | {n for j in t.heard if net.all[j].kind == "rotate" for n in net.all[j].names})])
                if not h.levels(q).get(on(t.on), 0): bad.add("text written before all was exchanged, after its writer heard, open to one who is out" + why(h))
        for p in live:
            if lev[p].get(on(t.on), 0) and not t.keys <= opens[p]:
                bad.add("one still in is locked out of " + ("new text" if i >= early else "old text" + ("" if any(t.keys <= opens[o] for o in live if lev[o].get(on(t.on), 0)) else ", as all still in are")))
    return bad, len(net.texts)


def search(name, jobs, rules=None, r=None, seed=0):
    r = {**READS, **(r or {})}; rng = random.Random(seed); n = texts = 0; found = {}
    for world, derived, evs, gone, how in jobs:
        out = run(world, derived, evs, gone, how, rules, r, rng)
        if out is None: continue
        n += 1; texts += out[1]
        for b in out[0]:
            size = (len(evs), sum(map(len, world.values())), len(gone)); t = tale(world, evs, " ".join(gone), how); m, was = found.get(b, (0, (size, t)))
            found[b] = m + 1, min(was, (size, t))
    print(f"   {name}: {n} runs, {texts} texts")
    for b, (m, (_, t)) in sorted(found.items()): print(f"      {b}: {m}; {t}", flush=True)


def small_worlds(rogues=False, gone=False):
    """A with three people, B with A and one of its own, T with one or both: every choice of roles, each of up to two revokes apart, texts between."""
    out = []
    for r1, r2, r3, back, zoe in itertools.product((1, 2, 3), (1, 2, 3), (1, 2, 3), (0, 1, 2, 3), (0, 2, 3)):
        for t in ({"B": 3}, {"B": 2, "A": 1}, {"A": 2}):
            a = {"Ann": 3, "Ben": r1, "Cat": r2}
            if back: a["B"] = back
            world = {"A": a, "B": {"A": r3, "Dan": 3}, "T": {**t, **({"Zoe": zoe} if zoe else {})}}
            who = ["Ann", "Cat", "Dan"] + (["Zoe"] if zoe else [])
            for evs in ([("revoke", "Ann", "A", "Ben")], [("write", "Ben", "T"), ("revoke", "Ann", "A", "Ben")], [("write", "Ben", "T"), ("sync", "Ben", "Dan"), ("revoke", "Ann", "A", "Ben"), ("sync", "Ann", "Dan"), ("write", "Dan", "T")],
                        [("write", "Ben", "T"), ("all",), ("revoke", "Ann", "A", "Ben"), ("revoke", "Cat", "A", "Ben")], [("revoke", "Ann", "A", "Ben"), ("sync", "Ann", "Zoe"), ("write", "Zoe", "T")],
                        [("write", "Zoe", "T"), ("all",), ("revoke", "Dan", "B", "A"), ("revoke", "Ann", "A", "Ben"), ("sync", "Ann", "Zoe"), ("write", "Zoe", "T")]):
                if any("Zoe" in e for e in evs) and not zoe: continue
                if rogues: evs = evs + [("all",), ("rogue", "Ben", "T", "Ann")]
                for how in ("at once", "in turn"):
                    for g in ([()] if not gone else [("Dan",), ("Ann",)]): out.append((world, {}, evs, g, how))
    return out


def random_worlds(n, seed, derived=False, rogues=False, loops=False):
    rng = random.Random(seed); out = []
    while len(out) < n:
        size = rng.choice((2, 2, 3)); world = world_of(rng, size, loops)
        for x, g in world.items():
            for h in g:
                if rng.random() < .35: g[h] = 1
        if derived: d = {"D": rng.choice(sorted(world))}
        else:
            d = {}; world["T"] = {**{h: rng.choice((1, 2, 3)) for h in rng.sample("ABM"[:size], rng.choice((1, 1, 2)))}, **({"Zoe": rng.choice((1, 2, 3))} if rng.random() < .5 else {})}
        ps = sorted({h for g in world.values() for h in g if h not in world}); x = "D" if derived else "T"
        actors = [a for a in world if a != "T"]; evs = []
        for _ in range(rng.randint(3, 6)):
            k = rng.random()
            if k < .3: evs.append(("write", rng.choice(ps), x))
            elif k < .5 and len(ps) > 1: evs.append(("sync", *rng.sample(ps, 2)))
            elif k < .55: evs.append(("all",))
            else:
                y = rng.choice(sorted(world)); e = ("revoke", rng.choice(ps), y, rng.choice(sorted(world[y])))
                if e[1] != e[3] and e not in evs: evs.append(e)
        if rogues: evs += [("all",), ("rogue", rng.choice(ps), "T", rng.choice(ps))]
        # drop what cannot be, so that runs are not wasted
        net = Net(world, None, levels=(3, 2, 1), things=[y for y in world if y == "T"]); net.derived, net.texts, net.n_rot = d, [], 0; ok = []
        for e in evs:
            try:
                if (write(net, e[1], e[2], READS) if e[0] == "write" else rogue(net, *e[1:]) if e[0] == "rogue" else do(net, e)): ok.append(e)
            except NoRest: pass
        if rogues and not any(e[0] == "rogue" for e in ok) or not any(e[0] == "revoke" for e in ok): continue
        out.append((world, d, ok, (), rng.choice(("at once", "in turn"))))
    return out


def apart_worlds(rivals):
    """Two revoked apart from A, or one that makes a rival, and Zoe, who writes T and has no role on A, writes on."""
    out = []
    for r1, r2, a, z, how, first in itertools.product((1, 2, 3), (1, 2, 3), (1, 2, 3), (2, 3), ("at once", "in turn"), (False, True)):
        w = {"A": {"Ann": 3, "Eve": 3, "Ben": r1, "Cat": r2, "Dan": 2}, "T": {"A": a, "Zoe": z}}
        pre = [("write", "Zoe", "T"), ("all",)] if first else []
        if rivals:
            if r1 == 3: out.append((w, {}, pre + [("revoke", "Ann", "A", "Ben"), ("sync", "Ann", "Zoe"), ("sync", "Ann", "Eve"), ("rival", "Ben", "A", "Zoe"), ("write", "Zoe", "T")] + ([("all",), ("again", "Ben", "A", "Zoe"), ("write", "Zoe", "T")] if rivals > 1 else []), (), how))
        else: out.append((w, {}, pre + [("revoke", "Ann", "A", "Ben"), ("revoke", "Eve", "A", "Cat"), ("sync", "Ann", "Zoe"), ("sync", "Eve", "Zoe"), ("write", "Zoe", "T")], (), how))
    return out


def reads():
    print("Read keys: who opens what is written on T")
    sm, rd, lo = small_worlds(), random_worlds(4000, 1), random_worlds(3000, 3, loops=True)
    half = [(*j[:4], "some at once") for j in lo]; some = small_worlds()[::7]; hostile = small_worlds(rogues=True)
    side_by_side([(search, a, {}) for a in (
        ("the rules, small worlds", sm), ("the rules, random", rd), ("a read key derived from the mint admin's, random", random_worlds(2000, 2, derived=True)), ("a loop of actors, random", lo), ("... each round only some act", half),
        ("one revoked rotates T's key by old keys, small", hostile), ("... random", random_worlds(3000, 4, rogues=True)),
        ("control: T's key is not due for its seals", some, {}, dict(seals=False)), ("control: nor for the key its rotation is signed with, hostile", hostile[::7], {}, dict(author=False)),
        ("control: history is added to a key that is due, hostile", hostile[::7], dict(keepoff=False)), ("control: no history", some, dict(history=False), dict(history=False)),
        ("control: nobody is left out, a loop", lo, dict(leftout=False)))])


def apart():
    print("T's writer Zoe has no role on A, hears of all, and writes before those behind A have met")
    rules = (("the rules", {}), ("control: an admin's rotation only of the levels due", dict(whole=False)), ("control: a read key sealed to the key had first", dict(to="first")),
             ("control: lower keys signed by any current admin key count", dict(follow=False)))
    side_by_side([(search, (f"{n}, {w}", apart_worlds(k), d), {}) for n, d in rules for k, w in enumerate(("two revoked apart", "a rival", "a rival, and lower keys signed with it"))])


def gone():
    print("One node gone for good, what it made heard by one other")
    jobs, rd = small_worlds(gone=True)[::5], random_worlds(3000, 1)
    side_by_side([(search, a, {}) for a in (("the rules", jobs), ("control: a writer that does not open a key lets it be", jobs, dict(unopened=False)), ("a reader rotates the read key", jobs, dict(readers=True)),
                                            ("a reader rotates the read key, random, nobody gone", rd, dict(readers=True)))])


# ---- blind stores: what one takes, over every order things reach it in ------------------------------------------------

# kind: rotate (key -> new, taking `names`), stamp, delete (of the entry in `names`), grant (`slot` gets write), vouch. key: of `on`, or Zoe's own.
# hostile: made by Ben, whom a1 leaves out. late: made after that revoke.
M = namedtuple("M", "id kind on key level new names slot hostile late", defaults=(None, 2, None, (), None, False, False))
STORE = dict(takes="either", vouched="named", vouchlevel=True, empty=True, old=False, delete="own")


class Store:
    """Holds T's grants (A has admin, Zoe has admin) and the key units. A thing not taken is as never received, and is offered again."""

    def __init__(self, rules): self.r = {**STORE, **rules}; self.held = {}; self.dead = set()

    def tips(self, on):
        rot = [m for m in self.held.values() if m.kind == "rotate" and m.on == on]
        gone = {k for m in rot for k in m.names}; return [k for k in [on.lower() + "0"] + [m.new for m in rot] if k not in gone]

    def current(self, on, key):
        if on == "Zoe" or self.r["old"]: return True
        t = self.tips(on)
        if self.r["takes"] == "all" and len(t) > 1: return False
        if self.r["takes"] == "first" and len(t) > 1:
            rot = [m for m in self.held.values() if m.kind == "rotate" and m.on == on]; k = on.lower() + "0"      # held in the order they came
            while k not in t: k = next(m.new for m in rot if k in m.names)
            return key == k
        return key in t

    def named(self, m):
        """Whether a vouch that counts, of the level needed, names it."""
        need = 3 if m.kind == "grant" or m.kind == "vouch" and m.level == 3 else 2
        return any(v.kind == "vouch" and m.id in v.names and (not self.r["vouchlevel"] or v.level >= need) and (self.current(v.on, v.key) or self.named(v)) for v in self.held.values())

    def counts(self, g):
        """A grant held: under a current key, or named; else only until a first vouch made since by one that may name it."""
        if self.current(g.on, g.key) or self.named(g): return True
        return not any(v.kind == "vouch" and v.level == 3 and self.current(v.on, v.key) for v in self.held.values())

    def role(self, on): return 3 if on in ("A", "Zoe") else 2 if any(m.kind == "grant" and m.slot == on and self.counts(m) for m in self.held.values()) else 0

    def take(self, m):
        if m.id in self.held: return False
        if m.kind == "rotate": ok = m.key == m.on.lower() + "0" or any(r.new == m.key for r in self.held.values())
        else:
            ok = self.role(m.on) >= min(m.level, 3 if m.kind == "grant" else 2) and (self.current(m.on, m.key) or self.r["vouched"] == "named" and self.named(m))
            if m.kind == "delete" and ok:       # of several current keys, each deletes only what is stamped with it
                ok = m.names[0] in self.held and (self.r["delete"] == "any" or m.on == "Zoe" or len(self.tips(m.on)) == 1 or self.held[m.names[0]].key == m.key)
        if ok: self.held[m.id] = m; self.dead |= set(m.names) if m.kind == "delete" else set()
        return ok

    def offered(self, ms):
        while any([self.take(m) for m in ms]): pass


def orders(name, ms, wanted, rules=None, after=()):
    """Every order of `ms`, then all offered again, then what an honest writer makes that sees what the store holds."""
    n, kinds, ends, late, bad = 0, {}, set(), 0, 0
    for o in itertools.permutations(ms):
        s = Store(rules or {}); knew = None; made = set()
        for m in o:
            s.take(m)
            if m.id == "revoke" and knew is None: knew = set(s.held)
        s.offered(ms)
        if s.r["empty"]:    # an admin that meets a grant under an old key it does not vouch for makes a vouch without it
            if any(m.kind == "grant" and m.hostile and s.counts(m) for m in s.held.values()): s.take(M("v-", "vouch", "Zoe", level=3)); s.offered(ms)
        n += 1
        if knew is not None and any(m.id == "b-delete" for m in s.held.values()) and "b-delete" not in knew: kinds.setdefault("the revoked deletes an honest entry after the store heard", []).append(o)
        if any(s.current("A", k) for k in ("a0", "ax")) and not s.r["old"]: kinds.setdefault("the revoked is still served at the end", []).append(o)
        for i in wanted:
            if i not in s.held or [m for m in ms if m.id == i][0].kind == "grant" and not s.counts(s.held[i]): kinds.setdefault(f"honest {i} is not there", []).append(o)
        for m in ms:
            if m.hostile and m.id in s.held and knew is not None and m.id not in knew and m.kind not in ("rotate", "delete"): kinds.setdefault(f"{m.id} of the revoked is taken after the store heard", []).append(o)
        ends.add((frozenset(m.id for m in s.held.values() if m.kind == "stamp" and not m.hostile), frozenset(m.slot for m in s.held.values() if m.kind == "grant" and s.counts(m))))
    if len(ends) > 1: kinds["stores that got the same in other orders judge apart, the entries of the revoked aside"] = [()] * len(ends)
    print(f"   {name}: {n} orders" + ("" if kinds else "; all as wanted"))
    for k, v in sorted(kinds.items()): print(f"      {k}: {len(v)}" + (f"; {' '.join(m.id for m in min(v, key=lambda o: [m.id for m in o].index('revoke') if o else 0))}" if v[0] else " ways"))


def stores():
    print("Blind stores: what one holds after every order of what reaches it")
    a1 = M("revoke", "rotate", "A", "a0", 3, "a1", ("a0",)); a2 = M("rot2", "rotate", "A", "a1", 3, "a2", ("a1",))
    ax = M("rival", "rotate", "A", "a0", 3, "ax", ("a0",), hostile=True)
    e = M("entry", "stamp", "A", "a0"); ve = M("v-entry", "vouch", "A", "a1", 2, names=("entry",))
    g = M("grant", "grant", "A", "a0", 3, slot="B"); vg = M("v-grant", "vouch", "A", "a1", 3, names=("grant",)); sb = M("entry-B", "stamp", "B", "b0")
    vv = M("v-v", "vouch", "A", "a2", 3, names=("v-entry", "v-grant")); b = M("b", "stamp", "A", "a0", hostile=True); bg = M("b-grant", "grant", "A", "a0", 3, slot="Mal", hostile=True)
    bs = M("b-entry", "stamp", "Mal", "m0", hostile=True); bx = M("bx", "stamp", "A", "ax", hostile=True); new = M("new", "stamp", "A", "a1"); bd = M("b-delete", "delete", "A", "ax", names=("entry",), hostile=True)
    all_ = [a1, a2, e, ve, g, vg, sb, vv]; want = ["entry", "grant", "entry-B"]
    orders("honest entry, grant and what rests on it, two rotations, vouches", all_, want)
    orders("... control: nothing vouched for", [m for m in all_ if m.kind != "vouch"], want)
    orders("... control: the second rotation has no vouch of its own", [m for m in all_ if m is not vv], want)
    low = [m._replace(level=2) if m.id in ("v-grant", "v-v") else m for m in all_]
    orders("... a grant vouched for by a mere writer", low, want)
    hos = [a1, e, ve, b, bg, bs, new]
    orders("a revoked one brings an entry, a grant, and an entry through it", hos, ["entry", "new"])
    orders("... control: what is under old keys is taken", hos, ["entry", "new"], dict(old=True))
    orders("... no vouch is made only to leave one out", hos[:1] + hos[3:], ["new"], dict(empty=False))
    orders("... and one is", hos[:1] + hos[3:], ["new"])
    riv = [a1, ax, e, ve, new, bx, bd]
    for t in ("either", "first", "all"): orders(f"a rival by the revoked, the store takes {t}", riv, ["entry", "new"], dict(takes=t))
    orders("... either, control: each deletes anything", riv, ["entry", "new"], dict(delete="any"))

if __name__ == "__main__":
    for name in sys.argv[1:] or ("reads", "apart", "gone", "stores"): globals()[name]()
