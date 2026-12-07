#!/usr/bin/env python3
"""Model of the resource budget's sharing, give-way and owed rules (notes/resource-budget-design.md).

One resource with room R; payers at the leaves of a class tree, equal weights per level. A
payer keeps items (what outlives a step: charged entries, rows, a record) and makes progress
by turns: a connection holds its floor F while open and one step S while a step is under way
(one message in, one reply out, one page). M = F + S is the per-connection minimum, the least a
payer holds to make progress. Work is resumable: each completed step is progress kept.

The design (each control below undoes one part):
  item share  hierarchical max-min of item demands over R - M: kept holdings never take the
              last minimum, so some turn can always run. A demand is what the payer holds plus
              what it was refused and not yet given back (its mark), plus an ask: giving way
              and taking back leave it unchanged.
  item ask    granted if it fits; else by giving way: an idle connection (for room), else an
              item of a payer more than one item further over its item share than the asker
              (for the item cap), top down; else refused, adding to its mark. A mark is owed
              once one item would be granted; the re-pull asks its items again.
  turns       time-shared by hierarchical fair queueing over the same tree: the next turn goes
              top down to the child that has had the fewest (a child coming back is lifted to
              its least served waiting sibling). The head opens (M: a connection opens with its
              first step) or steps (S) if it fits, else idle connections close, most served
              first; a step under way completes.

Properties per world (a phase where the adversary splits into Sybils, then a fixed phase run
to a horizon):
  P1 nothing within share gives way: an item only from a payer over its item share to one
     further under it; a connection never mid-step.
  P2 every honest payer ends with at least min(want, ceil(item share) - 1) items, the shares
     taken over the design tree from wants, whatever the adversary split into or held.
  P3 honest payers settle: no honest give-way or re-pull in the last half of the fixed phase.
  P4 no starvation: every honest payer completes its work.

Run: python3 model.py [worlds] [first seed]. Each control must fail one of the properties it names.
"""
import multiprocessing
import random
import sys

F, S = 1, 2
M = F + S
EPS = 1e-9

CONTROLS = {
    "design": None,
    "flat": "P2",  # a payer per source, no tree: Sybil splits shrink honest shares
    "floor-fixed": "P2 P3",  # a connection's floor counted as fixed, outside its class
    "transient": "P3",  # a re-pull holds listing state outside M, unseen by the owed test
    "holding-demand": "P2",  # item shares from holdings only: a refused payer's need unseen
    "largest-victim": "P1",  # the largest holder gives way, not one further over share
    "any-over": "P3",  # any payer over share gives way: one-item swaps cycle
    "no-reserve": "P4",  # kept holdings may fill the whole room
    "instant-turns": "P4",  # turns to the asker furthest under share now, not fair queueing
    "nonresumable": "P3 P4",  # a close loses the work done on that connection
}


def waterfill(cap, demands):
    out = [0.0] * len(demands)
    left, n = cap, len(demands)
    for k, i in enumerate(sorted(range(n), key=lambda i: demands[i])):
        give = min(demands[i], left / (n - k))
        out[i] = give
        left -= give
    return out


def shares(payers, room, demand, path):
    """Hierarchical max-min: (share per pid, share per group prefix)."""
    leaf, grp = {}, {}

    def go(members, depth, cap, prefix):
        grp[prefix] = cap
        kids = {}
        for p in members:
            kids.setdefault(path(p)[depth], []).append(p)
        keys = sorted(kids, key=repr)
        for k, a in zip(keys, waterfill(cap, [sum(demand(p) for p in kids[k]) for k in keys])):
            if isinstance(k, tuple) and k[0] == "leaf":
                leaf[kids[k][0].pid] = a
                grp[prefix + (k,)] = a
            else:
                go(kids[k], depth + 1, a, prefix + (k,))

    go(payers, 0, max(room, 0), ())
    return leaf, grp


class Payer:
    def __init__(self, pid, path, want, work, adv):
        self.pid, self.path, self.want, self.work, self.adv = pid, path, want, work, adv
        self.items = 0
        self.conn = self.step = False
        self.done = 0  # steps of work completed
        self.since = 0  # steps since the connection opened
        self.mark = 0  # refused items not yet owed: the mark (owed once one fits)
        self.pending = 0  # refused items a re-pull under way is asking again
        self.relist = False  # a re-pull under way (after an owed mark)
        self.trans = 0  # listing state outside M (transient control only)

    def wants_turn(self):
        return self.done < self.work or self.relist or (self.items < self.want and not self.mark)


class World:
    def __init__(self, rng, ctl):
        self.rng, self.ctl = rng, ctl
        self.payers = []
        self.room = rng.randint(12, 30)
        self.tick = self.age = 0
        self.fail = None
        self.honest_moves = []
        self.served = {}
        self.waiting = set()
        for t in range(rng.randint(1, 3)):
            for s in range(rng.randint(1, 2)):
                self.add(("closure", f"t{t}", f"s{s}"), rng.randint(1, 8), rng.randint(1, 4), False)
        if rng.random() < 0.5:
            self.add(("clients", "c0"), rng.randint(1, 4), rng.randint(1, 3), False)
        # The adversary: a writer of one thing the node reads (a subtree of its own), strangers.
        self.adv = [b for b in (("closure", "tA"), ("strangers",)) if rng.random() < 0.7] or [("strangers",)]
        for b in self.adv:
            self.add(b + ("x0",), rng.randint(5, 40), 10**9, True)
        self.splits = rng.randint(0, 12)

    def add(self, path, want, work, adv):
        self.payers.append(Payer(len(self.payers), path, want, work, adv))

    def path(self, p):
        return ((p.pid,) if self.ctl == "flat" else p.path) + (("leaf", p.pid),)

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
            # Held plus refused: giving way and taking back leave it unchanged.
            return p.items + p.mark + p.pending + (1 if ask is p and not p.relist else 0)

        return shares(self.payers, self.item_cap(), dem, self.path)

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
        """Top down through the tree, the child scoring highest, to a leaf."""
        prefix = ()
        while True:
            kids = {}
            for q in cands:
                kids.setdefault(self.path(q)[: len(prefix) + 1], []).append(q)
            prefix = max(kids, key=lambda k: (score(k), repr(k)))
            cands = kids[prefix]
            if self.path(cands[0]) == prefix:
                return cands[0]

    def members(self, k):
        return [q for q in self.payers if self.path(q)[: len(k)] == k]

    def give_way(self, q, what, p, ish):
        if what == "conn" and not self.closable(q):
            self.fail = self.fail or ("P1", f"payer {q.pid} closed mid-turn")
        if what == "item" and (self.kept(q) <= ish[q.pid] + EPS or self.kept(q) - ish[q.pid] <= self.kept(p) - ish[p.pid] + EPS):
            self.fail = self.fail or ("P1", f"payer {q.pid} gave an item at {q.items}/{ish[q.pid]:.2f} to payer {p.pid} at {p.items}/{ish[p.pid]:.2f}")
        if not q.adv and self.age:
            self.honest_moves.append(self.tick)
        if what == "conn":
            q.conn = False
            if q.relist:
                q.mark += q.pending
                q.pending = 0
                q.relist = False
                q.trans = 0
            if self.ctl == "nonresumable":
                q.done -= q.since
            q.since = 0
        else:
            q.items -= 1
            q.mark += 1

    def close_one(self, p):
        c = [q for q in self.payers if q is not p and self.closable(q)]
        if not c:
            return None
        return self.top_down(c, lambda k: self.served.get(k, 0))

    def make_room(self, p, n, item, dry=False):
        """Give way until n fits for p (an item also under the item cap). False, changing
        nothing, if it cannot; dry: only say whether it could."""
        snap = [(q.items, q.conn, q.mark, q.since, q.done, q.relist, q.trans, q.pending) for q in self.payers]
        fail, moves = self.fail, len(self.honest_moves)
        ok = True
        while True:
            short_room = self.used() + n > self.room_of()
            short_items = item and self.items_total() + n > self.item_cap()
            if not short_room and not short_items:
                break
            ish = self.item_shares(p if item else None)[0]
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
                        v = (self.top_down(c, lambda k: sum(self.kept(q) - ish[q.pid] for q in self.members(k))), "item")
            if v is None:
                ok = False
                break
            self.give_way(v[0], v[1], p, ish)
        if dry or not ok:
            for q, s in zip(self.payers, snap):
                q.items, q.conn, q.mark, q.since, q.done, q.relist, q.trans, q.pending = s
            self.fail = fail
            del self.honest_moves[moves:]
        return ok

    # --- turns ---
    def head(self, askers):
        """The next turn: hierarchical fair queueing (or, instant-turns, the asker furthest
        under its share of the room now)."""
        if self.ctl == "instant-turns":
            sh = shares(self.payers, self.room_of(), lambda q: self.charged(q) + (M if q in askers else 0), self.path)[0]
            return min(askers, key=lambda q: (self.charged(q) - sh[q.pid], q.pid))
        # A group coming back is lifted to its least served active sibling: no banked turns.
        for q in askers:
            if q.pid not in self.waiting:
                pth = self.path(q)
                for d in range(1, len(pth) + 1):
                    k = pth[:d]
                    sib = [self.served.get(self.path(o)[:d], 0) for o in askers if o.pid in self.waiting and self.path(o)[: d - 1] == k[:-1] and self.path(o)[:d] != k]
                    if sib:
                        self.served[k] = max(self.served.get(k, 0), min(sib))
        self.waiting = {q.pid for q in askers}
        return self.top_down(askers, lambda k: -self.served.get(k, 0))

    def serve(self, p):
        pth = self.path(p)
        for d in range(1, len(pth) + 1):
            self.served[pth[:d]] = self.served.get(pth[:d], 0) + 1

    # --- the run ---
    def owed(self, p, ish):
        if self.items_total() + 1 <= self.item_cap():
            return True
        if self.ctl == "transient":
            # The owed test judges items alone; the re-pull then holds listing state too.
            return any(q is not p and q.items > 0 and q.items - ish[q.pid] - (p.items - ish[p.pid]) > 1 + EPS for q in self.payers)
        return bool(self.item_victims(p, ish))

    def run_one(self):
        ish = self.item_shares()[0]
        acts, askers = [], []
        for p in self.payers:
            if p.step:
                acts.append(("finish", p))
                continue
            if p.mark and not p.relist and self.owed(p, ish):
                acts.append(("owed", p))
            if p.wants_turn():
                askers.append(p)
            elif p.conn and not p.adv:
                acts.append(("leave", p))
        if askers:
            acts.append(("turn", None))
        if self.splits and not self.age:
            acts.append(("split", None))
        if not acts:
            return False
        kind, p = self.rng.choice(acts)
        self.tick += 1
        if kind == "split":
            b = self.rng.choice(self.adv)
            self.add(b + (f"x{len(self.payers)}",), self.rng.randint(5, 40), 10**9, True)
            self.splits -= 1
        elif kind == "turn":
            p = self.head(askers)
            n = S if p.conn else M
            if self.make_room(p, n, False):
                p.conn = p.step = True
                self.serve(p)
                if self.ctl == "transient" and p.relist:
                    p.trans = p.items + 1  # listing state growing with what it lists
        elif kind == "finish":
            p.step = False
            p.done += 1
            p.since += 1
            if p.relist:
                if self.make_room(p, 1, True):
                    p.items += 1
                    p.pending -= 1
                else:
                    p.mark += p.pending
                    p.pending = 0
                if not p.pending:
                    p.relist = False
                    p.trans = 0
            elif p.items < p.want and not p.mark:
                if self.make_room(p, 1, True):
                    p.items += 1
                else:
                    p.mark += 1
        elif kind == "owed":
            p.pending, p.mark = p.mark, 0
            p.relist = True
            if not p.adv and self.age:
                self.honest_moves.append(self.tick)
        elif kind == "leave":
            p.conn = False
            p.since = 0
        return True

    def verdict(self, ticks):
        if self.fail:
            return self.fail
        late = [t for t in self.honest_moves if t > self.age + ticks // 2]
        if late:
            return ("P3", f"{len(late)} honest give-ways or re-pulls in the last half")
        honest = [p for p in self.payers if not p.adv]
        for p in honest:
            if p.done < p.work:
                return ("P4", f"payer {p.pid} did {p.done}/{p.work} steps")
        ish, _ = shares(self.payers, self.room - M, lambda p: p.want, lambda p: p.path + (("leaf", p.pid),))
        for p in honest:
            goal = min(p.want, -(-int(ish[p.pid] * 1e6) // 10**6) - 1)
            if p.items < goal:
                return ("P2", f"payer {p.pid} holds {p.items} < min(want {p.want}, ceil(item share {ish[p.pid]:.2f}) - 1)")
        return None


def world(seed, ctl, ticks=2000):
    w = World(random.Random(seed), ctl)
    for _ in range(ticks // 4):
        if not w.run_one() or w.fail:
            break
    w.age = w.tick
    for _ in range(ticks):
        if not w.run_one() or w.fail:
            break
    return w.verdict(ticks)


def main():
    worlds = int(sys.argv[1]) if len(sys.argv) > 1 else 200
    base = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    jobs = [(s, ctl) for ctl in CONTROLS for s in range(base, base + worlds)]
    with multiprocessing.Pool() as pool:
        results = dict(zip(jobs, pool.starmap(world, jobs, chunksize=1)))
    ok = True
    for ctl, expect in CONTROLS.items():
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
