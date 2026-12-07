#!/usr/bin/env python3
"""Model of the resource budget's sharing, give-way, turn and owed rules (notes/resource-budget-design.md).

One resource with room R. Payers are leaves of a graph of places, equal weights: the root's classes
(the closure, strangers, client sessions), things joined by strongs (any number of referrers, cycles
allowed), each thing's sources grouped by holder, a may-grant holder's grantees under it. A payer
keeps items (what outlives a step: charged entries, rows, a record) and makes progress by turns: a
connection holds its floor F while open and one step S while a step is under way. M = F + S.
Work is resumable: each completed step is progress kept.

The design (each control below undoes one part):
  shares      progressive filling over the graph: the root's flow splits equally among the
              children that still want, at every vertex; a thing reached by several strongs draws
              on each (pooled), so a strong added by anyone only adds flow to its target. A share
              is what a payer receives; kept holdings share R - M, so some turn can always run.
              A demand is held plus refused-not-given-back (the mark) plus an ask.
  item ask    granted if it fits; else an idle connection closes (for room), else an item of the
              payer furthest over its share, more than one item further over than the asker
              (for the kept room); else refused, adding to the mark.
  owed        a mark is owed once one item would be granted, or once a judgement input of its
              unit moved since it was marked (moves during a re-pull owe one more pass).
  turns       hierarchical fair queueing over the graph by slot time held (top down, least
              served; a child coming back is lifted to its least served waiting sibling). Step slots K = (R - kept) / M
              are shared by the same filling; a vertex owns floor(its share) slots and a step on
              an owned slot holds it while it moves; a step on a slot beyond (a shared slot)
              holds it at most T_STALL once another waits. Any step whose owed bytes stop moving
              for T_STALL closes its connection (the stall rule). A turn opens (M) or steps (S),
              closing idle connections (most served first) if room lacks it.
  places      a may-grant grantee sits under its granter's group; a returning dialer is placed
              by its record from its connection's handshake.

The adversary: a writer of a thing tA the node reads (Sybil mints below tA, strongs from tA to
honest things, its tid ground lowest), a may-grant holder X at an honest thing (grantees), a
stranger flood; each adversary step finishes, stalls (stops moving) or trickles (moves, never
finishes). Honest steps finish within D < T_STALL ticks unless their link dies (no moving).
Honest strongs move early on; judgement inputs move early on, each flipping a refused entry of
an honest source to "take".

Properties per world (a prelude where the adversary acts and the honest graph moves, then a fixed
phase run to a horizon):
  P1 nothing within share gives way: an item only from a payer over its share to one further
     under it; a connection closes only idle, stalled, or past T_STALL on a shared slot.
  P2 every honest payer ends with at least min(want, ceil(share) - 1) items, shares taken over
     the reference graph (no adversary strongs into honest things, grantees under their granter,
     returning dialers at their record's place) from wants.
  P3 no loop: no honest re-pull in the last half (inputs stop moving in the first quarter).
  P4 every honest payer completes its work.
  P5 no honest payer waits for a turn longer than 4 T_STALL / f, f its fraction of slot time
     when every payer asks, over the reference graph: a wait that does not grow with what the
     adversary split into or where it trickles.
  P6 every entry whose verdict turned "take" is taken.

Run (under tools/heavy): python3 model.py [worlds] [first seed] [controls,...]. Each control
must fail one of the properties it names. Pins PYTHONHASHSEED so a seed replays.
"""
import multiprocessing
import os
import random
import sys

F, S = 1, 2
M = F + S
D = 3  # an honest step takes 1..D ticks
T_STALL = 8
DEAD = 0.05  # an honest step whose link dies (early on)
EPS = 1e-9

CONTROLS = {
    "design": None,
    "flat": "P2",  # a payer per source, no places: Sybils shrink honest shares
    "floor-fixed": "P2 P3 P4 P6",  # a connection's floor counted as fixed, outside its class
    "transient": "P3",  # a re-pull holds listing state outside M, unseen by the owed test
    "holding-demand": "P2",  # shares from holdings only: a refused payer's need unseen
    "largest-victim": "P1",  # the largest holder gives way, not one further over share
    "any-over": "P3",  # any payer over share gives way: one-item swaps cycle
    "no-reserve": "P4",  # kept holdings may fill the whole room
    "instant-turns": "P4",  # turns to the asker furthest under share now, not fair queueing
    "nonresumable": "P3 P4",  # a close loses the work done on that connection
    "bytes-only": "P4",  # a shared slot is held while bytes move (a trickle holds it)
    "no-class-cap": "P4",  # a turn starts whenever room fits, no slots per vertex
    "spanning-tree": "P2",  # one parent per thing, re-attached to the lowest-tid referrer
    "grantee-flat": "P2",  # may-grant grantees beside the honest holders
    "late-place": "P5",  # a returning dialer is a stranger until its Resume (two stranger steps)
    "count-turns": "P3 P5",  # fair queueing counts turns, not slot time: a trickled turn costs its class no more than a quick one
    "share-only": "P6",  # a mark is owed only by share
    "input-only": "P2",  # a mark is owed only by an input move
}

ROOT = ("root",)


def fill(kids, cap, dem):
    """Progressive filling from ROOT: (allocation per payer pid, flow per vertex)."""
    parents = {}
    for v, cs in kids.items():
        for c in cs:
            parents.setdefault(c, []).append(v)
    alloc = {p: 0.0 for p in dem}
    flow = {}
    active = {p for p, d in dem.items() if d > EPS}
    left = cap
    order = bfs(kids)
    while left > EPS and active:
        act = set()
        stack = [("p", p) for p in active]
        while stack:
            v = stack.pop()
            if v in act:
                continue
            act.add(v)
            stack.extend(parents.get(v, ()))
        if ROOT not in act:
            break
        nact = {v: sum(1 for c in kids.get(v, ()) if c in act) for v in act}
        rate = {v: 0.0 for v in act}
        for _ in range(500):
            change = 0.0
            for v in order:
                if v not in act:
                    continue
                r = 1.0 if v == ROOT else sum(rate[u] / nact[u] for u in parents.get(v, ()) if u in act)
                change = max(change, abs(r - rate[v]))
                rate[v] = r
            if change < 1e-12:
                break
        pr = {p: rate.get(("p", p), 0.0) for p in active}
        dt = left
        for p in active:
            if pr[p] > EPS:
                dt = min(dt, (dem[p] - alloc[p]) / pr[p])
        tot = sum(pr.values())
        if tot <= EPS:
            break
        dt = min(dt, left / tot)
        for p in active:
            alloc[p] += pr[p] * dt
        for v in act:
            flow[v] = flow.get(v, 0.0) + rate[v] * dt
        left -= tot * dt
        active = {p for p in active if dem[p] - alloc[p] > EPS}
    return alloc, flow


def bfs(kids):
    seen, out, q = {ROOT}, [ROOT], [ROOT]
    while q:
        nq = []
        for v in q:
            for c in kids.get(v, ()):
                if c not in seen:
                    seen.add(c)
                    out.append(c)
                    nq.append(c)
        q = nq
    return out


class Payer:
    def __init__(self, pid, want, work, adv, mode="finish"):
        self.pid, self.want, self.work, self.adv, self.mode = pid, want, work, adv, mode
        self.items = 0
        self.conn = self.step = False
        self.done = 0  # steps of work completed
        self.since = 0  # steps since the connection opened
        self.mark = 0  # refused items not yet owed
        self.pending = 0  # refused items a re-pull under way asks again
        self.relist = False
        self.trans = 0  # listing state outside M (transient control only)
        self.left = 0  # ticks left in the step under way (honest, finishing adversary)
        self.moved_at = self.start = 0
        self.shared = False
        self.dead = False  # the step under way stopped moving (honest link lost)
        self.flips = 0  # refused entries whose verdict turned take, not yet taken
        self.flips_seen = 0  # of those, the ones a re-pull under way will take
        self.moved = False  # an input of its unit moved since its mark
        self.stranger_steps = 0
        self.home = None  # the group vertex it sits under
        self.returning = False
        self.wait_from = None  # the tick it began waiting for a turn
        self.maxwait = 0
        self.path = []

    def wants_turn(self):
        return self.done < self.work or self.relist or (self.items < self.want and not self.mark)


class World:
    def __init__(self, rng, ctl):
        self.rng, self.ctl = rng, ctl
        self.payers = []
        self.room = rng.randint(14, 30)
        self.tick = self.age = 0
        self.fail = None
        self.repulls = []
        self.served = {}
        self.waiting = set()
        self.version = 0
        self.memo = {}
        # Places: honest things t0.. under the node root thing N, a DAG of strongs (u, v).
        self.edges = set()
        self.adv_edges = set()
        self.things = ["N"]
        self.tid = {"N": 1000}
        self.kidsrc = {}  # thing -> its holder groups
        nt = rng.randint(2, 4)
        for i in range(nt):
            t = f"t{i}"
            self.tid[t] = rng.randint(10, 999)
            ups = self.things[:]
            self.edges.add((rng.choice(ups), t))
            if rng.random() < 0.4:
                self.edges.add((rng.choice(ups), t))
            self.things.append(t)
        self.honest_things = self.things[1:]
        for t in self.honest_things:
            for h in range(rng.randint(0, 2)):
                self.add(("g", t, f"h{h}"), rng.randint(1, 8), rng.randint(1, 4), False)
        if rng.random() < 0.5:
            self.add(("g", "clients", "c0"), rng.randint(1, 4), rng.randint(1, 3), False)
        # Returning dialers: honest, their record names a place under an honest thing.
        self.returning = []
        for k in range(rng.randint(0, 2)):
            p = self.add(("g", rng.choice(self.honest_things), f"d{k}"), rng.randint(1, 6), rng.randint(2, 4), False)
            p.returning = True
            self.returning.append(p)
        # Spanning-tree control: one parent per thing, the first referrer.
        self.tparent = {}
        for t in self.honest_things:
            self.tparent[t] = min((u for u, v in self.edges if v == t), key=self.things.index)
        # The adversary.
        self.tA = None
        if rng.random() < 0.7:
            self.tA = "tA"
            self.tid["tA"] = 0  # ground lowest
            up = rng.choice(self.things)
            self.edges.add((up, "tA"))
            self.tparent["tA"] = up
            self.things.append("tA")
            self.add_adv(("g", "tA", "x"))
        self.X = None
        hosts = [t for t in self.honest_things if any(p.home[1] == t and not p.returning for p in self.payers)]
        if hosts and rng.random() < 0.6:
            self.X = rng.choice(hosts)
            self.add_adv(("g", self.X, "X"))
        self.add_adv(("g", "strangers", "s0"))
        self.splits = rng.randint(0, 30)
        self.favor = rng.choice(["flood", "mint", "capture", "grantee"])
        self.flood = 0
        self.mints = 0
        self.grantees = 0

    def add(self, home, want, work, adv, mode="finish"):
        p = Payer(len(self.payers), want, work, adv, mode)
        p.home = home
        self.payers.append(p)
        self.version += 1
        return p

    def add_adv(self, home):
        mode = self.rng.choice(["finish", "stall", "trickle", "trickle"])
        return self.add(home, self.rng.randint(5, 40), 10**9, True, mode)

    # --- places ---
    def kids(self, ref=False):
        """The graph: vertex -> children. ref: the reference graph of P2."""
        key = ("kids", ref, self.version)
        if key in self.memo:
            return self.memo[key]
        k = {}

        def link(u, v):
            k.setdefault(u, [])
            if v not in k[u]:
                k[u].append(v)

        if self.ctl == "flat" and not ref:
            for p in self.payers:
                link(ROOT, ("p", p.pid))
            self.memo[key] = k
            return k
        link(ROOT, ("c", "closure"))
        link(ROOT, ("c", "strangers"))
        link(ROOT, ("c", "clients"))
        link(("c", "closure"), ("t", "N"))
        if self.ctl == "spanning-tree" and not ref:
            for t, u in self.tparent.items():
                link(("t", u), ("t", t))
        else:
            for u, v in sorted(self.edges):
                if ref and (u, v) in self.adv_edges:
                    continue
                link(("t", u), ("t", v))
        for p in self.payers:
            home = p.home
            if not ref and self.ctl == "late-place" and p.returning and p.stranger_steps < 2:
                home = ("g", "strangers", f"r{p.pid}")
            if home[1] == "strangers":
                link(("c", "strangers"), ("p", p.pid))
                continue
            if home[1] == "clients":
                link(("c", "clients"), ("p", p.pid))
                continue
            t = home[1]
            if len(home) == 4 and (ref or self.ctl != "grantee-flat"):
                grp = ("g", t, home[2])
                link(("t", t), ("src", t))
                link(("src", t), grp)
                link(grp, ("g", t, home[2], home[3]))
                link(("g", t, home[2], home[3]), ("p", p.pid))
            else:
                grp = ("g", t, home[-1])
                link(("t", t), ("src", t))
                link(("src", t), grp)
                link(grp, ("p", p.pid))
        self.memo[key] = k
        return k

    def reach(self):
        key = ("reach", self.version)
        if key not in self.memo:
            k = self.kids()
            r = {}

            def go(v, seen):
                if v in r:
                    return r[v]
                if v in seen:
                    return set()
                seen.add(v)
                s = {v[1]} if v[0] == "p" else set()
                for c in k.get(v, ()):
                    s |= go(c, seen)
                seen.discard(v)
                return s

            for v in bfs(k):
                r[v] = go(v, set())
            # cycles: a vertex's reach is that of every vertex it reaches
            for _ in range(len(r)):
                ch = False
                for v in r:
                    for c in k.get(v, ()):
                        if not r.get(c, set()) <= r[v]:
                            r[v] |= r[c]
                            ch = True
                if not ch:
                    break
            self.memo[key] = r
        return self.memo[key]

    def shares_of(self, cap, dem, ref=False):
        key = ("fill", ref, self.version if not ref else -1, round(cap, 9), tuple(round(dem[p.pid], 9) for p in self.payers))
        if key not in self.memo:
            if len(self.memo) > 20000:
                self.memo = {k: v for k, v in self.memo.items() if k[0] != "fill"}
            self.memo[key] = fill(self.kids(ref), max(cap, 0), dem)
        return self.memo[key]

    # --- holdings ---
    def charged(self, p):
        h = p.items + p.trans + (S if p.step else 0)
        if p.conn and self.ctl != "floor-fixed":
            h += F
        return h

    def kept(self, q):
        return q.items + q.trans

    def room_of(self):
        fixed = sum(F for p in self.payers if p.conn) if self.ctl == "floor-fixed" else 0
        return self.room - fixed

    def item_cap(self):
        return self.room_of() - (0 if self.ctl == "no-reserve" else M)

    def used(self):
        return sum(self.charged(p) for p in self.payers)

    def items_total(self):
        return sum(self.kept(q) for q in self.payers)

    def item_shares(self, ask=None):
        def dem(p):
            if self.ctl == "holding-demand":
                return p.items
            return p.items + p.mark + p.pending + (1 if ask is p and not p.relist else 0)

        return self.shares_of(self.item_cap(), {p.pid: dem(p) for p in self.payers})[0]

    # --- giving way ---
    def closable(self, q):
        return q.conn and not q.step

    def item_victims(self, p, ish):
        ep = self.kept(p) - ish[p.pid]
        if self.ctl == "largest-victim":
            return [q for q in self.payers if q is not p and q.items > 0]
        gap = 0 if self.ctl == "any-over" else 1
        return [q for q in self.payers if q is not p and q.items > 0 and self.kept(q) - ish[q.pid] > max(ep + gap, 0) + EPS]

    def top_down(self, cands, score):
        """Top down through the graph, the child scoring highest among those reaching a candidate.
        Returns (payer, path)."""
        ids = {q.pid for q in cands}
        r, k = self.reach(), self.kids()
        v, path = ROOT, [ROOT]
        while v[0] != "p":
            opts = [c for c in k.get(v, ()) if r.get(c, set()) & ids and c not in path]
            if not opts:
                break
            v = max(opts, key=lambda c: (score(c), repr(c)))
            path.append(v)
        if v[0] != "p":
            q = min(cands, key=lambda q: q.pid)
            return q, path
        return self.payers[v[1]], path

    def give_way(self, q, what, p, ish, why="idle"):
        if what == "conn":
            if why == "idle" and not self.closable(q):
                self.fail = self.fail or ("P1", f"payer {q.pid} closed mid-step")
        if what == "item" and (self.kept(q) <= ish[q.pid] + EPS or self.kept(q) - ish[q.pid] <= self.kept(p) - ish[p.pid] + EPS):
            self.fail = self.fail or ("P1", f"payer {q.pid} gave an item at {q.items}/{ish[q.pid]:.2f} to payer {p.pid} at {p.items}/{ish[p.pid]:.2f}")
        if what == "conn":
            q.conn = q.step = False
            q.dead = False
            if q.relist:
                q.mark += q.pending
                q.pending = 0
                q.relist = False
                q.trans = 0
                # the pass resumes at the next connection: its owed inputs stay owed
                q.moved = q.moved or q.flips_seen > 0
                q.flips_seen = 0
            if self.ctl == "nonresumable":
                q.done = max(0, q.done - q.since)
            q.since = 0
        else:
            q.items -= 1
            q.mark += 1

    def close_one(self, p):
        c = [q for q in self.payers if q is not p and self.closable(q)]
        if not c:
            return None
        return self.top_down(c, lambda v: self.served.get(v, 0))[0]

    def snap(self):
        return [(q.items, q.conn, q.mark, q.since, q.done, q.relist, q.trans, q.pending, q.flips_seen) for q in self.payers]

    def restore(self, s):
        for q, x in zip(self.payers, s):
            q.items, q.conn, q.mark, q.since, q.done, q.relist, q.trans, q.pending, q.flips_seen = x

    def make_room(self, p, n, item, dry=False):
        """Give way until n fits for p (an item also under the kept room). False, changing
        nothing, if it cannot; dry: only say whether it could."""
        snap, fail, moves = self.snap(), self.fail, len(self.repulls)
        ok = True
        while True:
            short_room = self.used() + n > self.room_of()
            short_items = item and self.items_total() + n > self.item_cap()
            if not short_room and not short_items:
                break
            ish = self.item_shares(p if item else None)
            v = None
            if short_room and not short_items:
                q = self.close_one(p)
                v = q and (q, "conn")
            if v is None and item:
                c = self.item_victims(p, ish)
                if c:
                    if self.ctl == "largest-victim":
                        v = (max(c, key=lambda q: (self.charged(q), -q.pid)), "item")
                    else:
                        v = (max(c, key=lambda q: (self.kept(q) - ish[q.pid], -q.pid)), "item")
            if v is None:
                ok = False
                break
            self.give_way(v[0], v[1], p, ish)
        if dry or not ok:
            self.restore(snap)
            self.fail = fail
            del self.repulls[moves:]
        return ok

    # --- turns ---
    def slots(self, askers):
        """Step slots K and the slots each vertex owns."""
        k = int((self.room_of() - self.items_total() + EPS) // M)
        dem = {p.pid: (1.0 if (p in askers or p.step) else 0.0) for p in self.payers}
        _, flow = self.shares_of(k, dem)
        return k, {v: int(f + EPS) for v, f in flow.items()}

    def rejudge(self, askers):
        """Which steps under way hold owned slots now (oldest first); the rest are shared."""
        stepping = sorted((q for q in self.payers if q.step), key=lambda q: (q.start, q.pid))
        k, own = self.slots(askers)
        r = self.reach()
        owned_under = {}
        for q in stepping:
            anc = [v for v, s in r.items() if q.pid in s]
            if all(owned_under.get(v, 0) < own.get(v, 0) for v in anc):
                for v in anc:
                    owned_under[v] = owned_under.get(v, 0) + 1
                q.shared = False
            elif not q.shared:
                q.shared = True
                q.shared_since = self.tick
        return k, own, owned_under

    def admissible(self, askers):
        stepping = [q for q in self.payers if q.step]
        if self.ctl == "no-class-cap":
            return [(p, False) for p in askers]
        k, own, owned_under = self.rejudge(askers)
        r = self.reach()
        free_shared = len(stepping) < k
        out = []
        for p in askers:
            ok_own = all(owned_under.get(v, 0) < own.get(v, 0) for v, s in r.items() if p.pid in s)
            if ok_own:
                out.append((p, False))
            elif free_shared:
                out.append((p, True))
        return out

    def head(self, cands):
        askers = [p for p, _ in cands]
        if self.ctl == "instant-turns":
            dem = {q.pid: self.charged(q) + (M if q in askers else 0) for q in self.payers}
            sh = self.shares_of(self.room_of(), dem)[0]
            p = min(askers, key=lambda q: (self.charged(q) - sh[q.pid], q.pid))
            return p, []
        r, k = self.reach(), self.kids()
        waiting = {q.pid for q in askers}
        for q in askers:
            if q.pid not in self.waiting:
                for u, cs in k.items():
                    for c in cs:
                        if q.pid in r.get(c, set()):
                            sib = [self.served.get(o, 0) for o in cs if o != c and r.get(o, set()) & (waiting - {q.pid}) & self.waiting]
                            if sib:
                                self.served[c] = max(self.served.get(c, 0), min(sib))
        self.waiting = waiting
        return self.top_down(askers, lambda v: -self.served.get(v, 0))

    def serve(self, path):
        for v in path[1:]:
            self.served[v] = self.served.get(v, 0) + 1

    def turns(self):
        for _ in range(len(self.payers)):
            askers = [p for p in self.payers if not p.step and p.wants_turn()]
            if not askers:
                return
            cands = self.admissible(askers)
            if not cands:
                return
            p, path = self.head(cands)
            shared = dict((q.pid, s) for q, s in cands)[p.pid]
            n = S if p.conn else M
            if not self.make_room(p, n, False):
                return
            p.conn = p.step = True
            if p.wait_from is not None and self.age:
                p.maxwait = max(p.maxwait, self.tick - max(p.wait_from, self.age))
            p.wait_from = None
            p.shared = shared
            p.shared_since = self.tick
            p.start = p.moved_at = self.tick
            p.dead = False
            if p.adv:
                p.left = self.rng.randint(1, D) if p.mode == "finish" else 10**9
            else:
                p.left = self.rng.randint(1, D)
                if not self.age or self.tick < self.age + self.horizon // 4:
                    p.dead = self.rng.random() < DEAD
            p.path = path
            self.serve(path)
            if self.ctl == "transient" and p.relist:
                p.trans = p.items + 1

    def finish(self, p):
        p.step = False
        p.done += 1
        p.since += 1
        if p.returning:
            p.stranger_steps += 1
            if p.stranger_steps == 2:
                self.version += 1
        if p.relist:
            if p.pending:
                if self.make_room(p, 1, True):
                    p.items += 1
                    p.pending -= 1
                else:
                    p.mark += p.pending
                    p.pending = 0
            if not p.pending:
                p.relist = False
                p.trans = 0
                # held rows are judged again by the moved input: all taken once none is refused
                p.flips = 0 if not p.mark else p.flips - p.flips_seen
                p.flips_seen = 0
        elif p.items < p.want and not p.mark:
            if self.make_room(p, 1, True):
                p.items += 1
            else:
                p.mark += 1

    def owed(self, p, ish):
        if self.ctl != "input-only":
            if self.items_total() + 1 <= self.item_cap():
                return True
            if self.ctl == "transient":
                if any(q is not p and q.items > 0 and q.items - ish[q.pid] - (p.items - ish[p.pid]) > 1 + EPS for q in self.payers):
                    return True
            elif self.item_victims(p, ish):
                return True
        return p.moved and self.ctl != "share-only"

    # --- the run ---
    def run_one(self):
        self.tick += 1
        early = not self.age or self.tick < self.age + self.horizon // 4
        # steps under way move, finish, stall or are preempted
        askers = [q for q in self.payers if not q.step and q.wants_turn()]
        for q in askers:
            if q.wait_from is None:
                q.wait_from = self.tick
        waiting = bool(askers)
        if self.ctl != "no-class-cap" and any(q.step for q in self.payers):
            self.rejudge(askers)
        for p in self.payers:
            if not p.step:
                continue
            if self.ctl != "count-turns":
                self.serve(p.path)  # fair queueing counts slot time held
            moving = not p.dead and not (p.adv and p.mode == "stall")
            if moving:
                p.moved_at = self.tick
                p.left -= 1
                if p.left <= 0:
                    self.finish(p)
                    continue
            if self.tick - p.moved_at >= T_STALL:
                self.give_way(p, "conn", None, None, "dead" if p.dead else "stall")
            elif p.shared and self.ctl not in ("bytes-only", "no-class-cap") and waiting and self.tick - p.shared_since >= T_STALL:
                self.give_way(p, "conn", None, None, "preempt")
        # one event
        ish = self.item_shares()
        acts = []
        for p in self.payers:
            if p.mark and not p.relist and self.owed(p, ish):
                acts.append(("owed", p))
            if not p.step and not p.wants_turn() and p.conn and not p.adv:
                acts.append(("leave", p))
        if self.splits and not self.age:
            acts.append(("split", None))
        if early and self.rng.random() < 0.3:
            acts.append(self.rng.choice([("move", None), ("input", None)]))
        if acts:
            kind, p = self.rng.choice(acts)
            getattr(self, "ev_" + kind)(p)
        self.turns()

    def ev_owed(self, p):
        p.pending, p.mark = p.mark, 0
        p.relist = True
        p.moved = False
        p.flips_seen = p.flips
        if not p.adv and self.age:
            self.repulls.append(self.tick)

    def ev_leave(self, p):
        p.conn = False
        p.since = 0

    def ev_split(self, _):
        self.splits -= 1
        opts = ["flood"]
        if self.tA:
            opts += ["mint", "capture"]
        if self.X:
            opts.append("grantee")
        what = self.favor if self.favor in opts and self.rng.random() < 0.7 else self.rng.choice(opts)
        if what == "flood":  # connections cost a stranger nothing
            for _ in range(3):
                self.flood += 1
                self.add_adv(("g", "strangers", f"s{self.flood}"))
        elif what == "mint":
            self.mints += 1
            m = f"m{self.mints}"
            self.tid[m] = self.rng.randint(1, 9)
            self.edges.add(("tA", m))
            self.tparent[m] = "tA"
            self.things.append(m)
            self.add_adv(("g", m, "x"))
        elif what == "grantee":
            self.grantees += 1
            self.add_adv(("g", self.X, "X", f"G{self.grantees}"))
        else:
            t = self.rng.choice(self.honest_things)
            if ("tA", t) not in self.edges and not self.below(t, "tA"):
                self.edges.add(("tA", t))
                self.adv_edges.add(("tA", t))
                self.version += 1

    def below(self, t, x):
        """Whether x is t or in t's subtree of the spanning tree."""
        while x is not None:
            if x == t:
                return True
            x = self.tparent.get(x)
        return False

    def ev_move(self, _):
        """An honest strong moves: one added, or one removed from a thing keeping another honest
        referrer. The spanning tree re-attaches a thing whose parent strong went to its
        lowest-tid referrer outside its subtree."""
        t = self.rng.choice(self.honest_things)
        honest_up = sorted(u for u, v in self.edges if v == t and (u, v) not in self.adv_edges)
        if self.rng.random() < 0.5 or len(honest_up) < 2:
            ups = [u for u in self.things[: self.things.index(t)] if u != "tA" and not u.startswith("m")]
            u = self.rng.choice(ups)
            if (u, t) not in self.edges:
                self.edges.add((u, t))
                self.version += 1
            return
        u = self.rng.choice(honest_up)
        refs = sorted(r for r, v in self.edges if v == t and r != u and not self.below(t, r))
        if not any((r, t) not in self.adv_edges for r in refs):
            return
        self.edges.discard((u, t))
        self.version += 1
        if self.tparent.get(t) == u:
            self.tparent[t] = min(refs, key=lambda r: self.tid[r])

    def ev_input(self, _):
        c = [p for p in self.payers if not p.adv and p.flips < p.mark + p.pending]
        if c:
            p = self.rng.choice(c)
            p.flips += 1
            p.moved = True

    def verdict(self):
        if self.fail:
            return self.fail
        late = [t for t in self.repulls if t > self.age + self.horizon // 2]
        if late:
            return ("P3", f"{len(late)} honest re-pulls in the last half")
        honest = [p for p in self.payers if not p.adv]
        for p in honest:
            if p.done < p.work:
                return ("P4", f"payer {p.pid} did {p.done}/{p.work} steps")
        frac = self.shares_of(1.0, {p.pid: 1.0 for p in self.payers}, ref=True)[0]
        for p in honest:
            bound = 4 * T_STALL / frac[p.pid]
            if p.maxwait > bound:
                return ("P5", f"payer {p.pid} waited {p.maxwait} ticks for a turn > {bound:.0f}")
        for p in honest:
            if p.flips:
                return ("P6", f"payer {p.pid}: {p.flips} entries turned take, not taken")
        ish = self.shares_of(self.room - M, {p.pid: p.want for p in self.payers}, ref=True)[0]
        for p in honest:
            goal = min(p.want, -(-int(ish[p.pid] * 1e6) // 10**6) - 1)
            if p.items < goal:
                return ("P2", f"payer {p.pid} holds {p.items} < min(want {p.want}, ceil(share {ish[p.pid]:.2f}) - 1)")
        return None


def world(seed, ctl, horizon=1600):
    w = World(random.Random(seed), ctl)
    w.horizon = horizon
    for _ in range(horizon // 4):
        w.run_one()
        if w.fail:
            break
    w.age = w.tick
    for _ in range(horizon):
        if w.fail:
            break
        w.run_one()
    return w.verdict()


def main():
    if os.environ.get("PYTHONHASHSEED") != "0":
        os.environ["PYTHONHASHSEED"] = "0"
        os.execv(sys.executable, [sys.executable] + sys.argv)
    worlds = int(sys.argv[1]) if len(sys.argv) > 1 else 100
    base = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    only = sys.argv[3].split(",") if len(sys.argv) > 3 else list(CONTROLS)
    jobs = [(s, ctl) for ctl in only for s in range(base, base + worlds)]
    with multiprocessing.Pool() as pool:
        results = dict(zip(jobs, pool.starmap(world, jobs, chunksize=1)))
    ok = True
    for ctl in only:
        expect = CONTROLS[ctl]
        fails, first = {}, None
        for s in range(base, base + worlds):
            r = results[(s, ctl)]
            if r:
                fails[r[0]] = fails.get(r[0], 0) + 1
                first = first or (s, r[1])
        good = not fails if expect is None else any(e in fails for e in expect.split())
        ok &= good
        got = "pass" if not fails else "fail " + " ".join(f"{k}:{v}" for k, v in sorted(fails.items()))
        note = f"  seed {first[0]}: {first[1]}" if first else ""
        print(f"{ctl:15} {got:26} {'ok' if good else 'UNEXPECTED'}{note}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
