#!/usr/bin/env python3
"""Things above a forked actor M (review keys-attack; spec/keys.md §1 Counts, §4 Due, §6 Left out).

M: admins A and B remove each other. P reads on A's side, Q on B's; both stay members on both sides
and write every thing here through M. M's keys: k0 (before), kA (boxes A P Q), kB (boxes B P Q), each
counting on its own side alone.

Rules: `own` (a key counts by its own thing's commits alone), `sealed` (and only where every key the
boxes of its own commit are sealed to counts, a key whose record is not held counting; a box added
later is there only where every key it is sealed to counts), `anybox` (`sealed`, but a box added later
unmakes its key like one of the key's own commit). Worlds: `one` (T read by M), `two` (G read by T read
by M), `ring` (X and Y read each other, M reads both), `norecord` (`one`, Q never holding kA's record),
`hostile` (`one`, and a writer valid on both sides adds HOSTILE boxes for M, at any key of T, sealed to
any one key of M), `cross` (`hostile`, the boxes sealed to kA or kB only: Bounded there allows no
rotation past the three of `one`), `close` (M's keys do not fork, but side A closed M: there M reads
nothing; P and Q write T by grants of their own). Rule `mark`: `sealed`, and a rotation marks the
actors it leaves out as closed, its key counting only where they are. Every interleaving of a node rotating or re-sealing a thing and of a sync.
  Bounded: no thing comes to MAX keys.
  NoOpen:  no key a node made is opened by the admin its side removed.
  NoHand:  no history hands a key made on one side to the admin that side removed. A node carries, at
           its current key, each other key of the thing it holds that it may: `ends` (the two rest on
           the same ends of their own thing) or `grounds` (and on those of the keys their own commits
           seal to, spec/keys.md §7).
  Rest:    with nothing left to do, each node has a current key of each thing with every reader boxed.
Run: python3 fork_above.py   (`own` fails Bounded in every world; `sealed` passes; `anybox` fails Bounded
in `cross`: each box sealed to the other side's key unmakes a key and costs its side a rotation;
`sealed` fails Bounded in `close`, where `mark` passes; carrying by `ends` fails NoHand in `one`)
"""
import sys
from collections import deque

MAX = 7
HOSTILE = 2
SIDE = {"P": "A", "Q": "B"}
REMOVED = {"A": "B", "B": "A"}
M_SIDE = {"k0": None, "kA": "A", "kB": "B"}
M_BOXED = {"k0": "ABPQ", "kA": "APQ", "kB": "BPQ"}
WORLDS = {  # thing: the actors that read it
    "one": {"T": ["M"]},
    "two": {"T": ["M"], "G": ["T"]},
    "ring": {"X": ["M", "Y"], "Y": ["M", "X"]},
    "norecord": {"T": ["M"]},
    "hostile": {"T": ["M"]},
    "cross": {"T": ["M"]},
    "close": {"T": ["M"]},
}
# a key: (thing, n, writer, supersedes, actors marked closed); a box: (key, actor, sealed_to, of the key's own commit);
# a node holds (keys, boxes)


class View:
    def __init__(self, node, held, rule, world):
        self.node, self.side, self.rule = node, SIDE[node], rule
        self.keys, every = held
        self.closed = {"M"} if world == "close" and self.side == "A" else set()
        self.granted = WORLDS[world]
        self.readers = {t: [a for a in rs if a not in self.closed] for t, rs in WORLDS[world].items()}
        self.fork = world != "close"
        self.blind = world == "norecord" and node == "Q"
        bad = {k for k in M_SIDE if not self.m_counts(k)} | {k for k in self.keys if not k[4] <= self.closed}
        while rule != "own":
            more = {b[0] for b in every if b[2] & bad and (b[3] or rule == "anybox")} - bad
            if not more:
                break
            bad |= more
        self.bad = bad
        self.boxes = frozenset(b for b in every if rule == "own" or not b[2] & bad)
        self.every = every

    def m_counts(self, k):
        if self.blind and k == "kA":
            return True  # no record held: nothing shows it does not count
        if not self.fork:
            return k == "k0"
        return M_SIDE[k] in (None, self.side)

    def counts(self, k):
        return k not in self.bad

    def current(self, thing):
        if thing == "M":
            if self.blind:
                return frozenset({"kB"})
            if not self.fork:
                return frozenset({"k0"})
            return frozenset(k for k in ("kA", "kB") if self.m_counts(k))
        c = [k for k in self.keys if k[0] == thing and self.counts(k)]
        gone = {s for k in c for s in k[3]}
        return frozenset(k for k in c if k not in gone)

    def leads_back(self, actor, thing, old):
        seen, go = set(), list(self.current(actor))
        while go:
            k = go.pop()
            if k in seen or isinstance(k, str):
                continue
            seen.add(k)
            if k[0] == thing and old(k):
                return True
            go += [s for b in self.boxes if b[0] == k for s in b[2]]
        return False

    def seal(self, thing, actor, old):
        cur = self.current(actor)
        if not cur or (actor != "M" and self.leads_back(actor, thing, old)):
            return None
        return cur

    def step(self, thing):
        cur = self.current(thing)
        not_cur = lambda k: k not in cur
        if not cur:  # a boxed thing with no current key (spec/keys.md §4 Due)
            return self.rotate(thing, cur)
        for k in cur:
            for b in self.boxes:
                if b[0] == k and not (b[1] in self.readers[thing] and b[2] <= self.current(b[1]) and self.seal(thing, b[1], not_cur)):
                    return self.rotate(thing, cur)
        add = set()
        for k in cur:
            for a in self.readers[thing]:
                to = self.seal(thing, a, not_cur)
                if to and not any(b[0] == k and b[1] == a for b in self.boxes):
                    add.add((k, a, to, False))
        return (self.keys, self.every | add) if add else None

    def rotate(self, thing, cur):
        n = 1 + max(k[1] for k in self.keys if k[0] == thing)
        marks = frozenset(a for a in self.granted[thing] if a in self.closed) if self.rule == "mark" else frozenset()
        new = (thing, n, self.node, cur, marks)
        boxes = set()
        for a in self.readers[thing]:
            to = self.seal(thing, a, lambda k: True)
            if to:
                boxes.add((new, a, to, True))
        return (self.keys | {new}, self.every | boxes)

    def rests(self):
        for thing, readers in self.readers.items():
            cur = self.current(thing)
            if not cur or any(not any(b[0] == k and b[1] == a for b in self.boxes) for k in cur for a in readers):
                return False
        return True


def opens_m(who):
    return {k for k, boxed in M_BOXED.items() if who in boxed}


def run(rule, world, carry="grounds"):
    keys = frozenset((t, 0, None, frozenset(), frozenset()) for t in WORLDS[world])
    first = {t: (t, 0, None, frozenset(), frozenset()) for t in WORLDS[world]}
    boxes = frozenset((first[t], a, frozenset({"k0"} if a == "M" else {first[a]}), True) for t, rs in WORLDS[world].items() for a in rs)
    start = ((keys, boxes), (keys, boxes), 0)
    seen, todo, worst = {start}, deque([start]), 1
    name = f"{rule:6} {world:8}"
    while todo:
        p, q, h = todo.popleft()
        both = (p[0] | q[0], p[1] | q[1])
        most = max(sum(1 for k in both[0] if k[0] == t) for t in WORLDS[world])
        worst = max(worst, most)
        if most >= (4 if world == "cross" else MAX + 3 * h):
            return f"{name} FAILS Bounded ({len(seen)} states)"
        for k, a, to, own in both[1]:
            if own and a == "M" and k[2] and to <= opens_m(REMOVED[SIDE[k[2]]]):
                return f"{name} FAILS NoOpen: {k}"
        vp, vq = View("P", p, rule, world), View("Q", q, rule, world)
        for v in (vp, vq):  # a key of a thing here rests on no end of its own: only what it is sealed to tells sides
            for k in v.current("T") if "T" in WORLDS[world] and v.fork else ():
                for k2 in v.keys:
                    side = lambda key: {M_SIDE[m] for b in both[1] if b[0] == key and b[3] for m in b[2] if isinstance(m, str)} - {None}
                    if k2[0] == "T" and k2 != k and k2[2] and (carry == "ends" or side(k2) <= side(k)):
                        for b in both[1]:
                            if b[0] == k and b[3] and b[1] == "M" and b[2] <= opens_m(REMOVED[SIDE[k2[2]]]):
                                return f"{name} FAILS NoHand: {k[:3]} carries {k2[:3]}"
        moves = [(vp.step(t), q, h) for t in WORLDS[world]] + [(p, vq.step(t), h) for t in WORLDS[world]] + [(both, both, h)]
        if world in ("hostile", "cross") and h < HOSTILE:
            for k in both[0]:
                for m in (M_SIDE if world == "hostile" else ("kA", "kB")):
                    junk = (k, "M", frozenset({m}), False)
                    if junk not in both[1]:
                        moves.append(((p[0] | {k}, p[1] | {junk}), (q[0] | {k}, q[1] | {junk}), h + 1))
        moves = [m for m in moves if m[0] is not None and m[1] is not None and m != (p, q, h)]
        if not moves and not (vp.rests() and vq.rests()):
            return f"{name} FAILS Rest"
        for s in moves:
            if s not in seen:
                seen.add(s)
                todo.append(s)
    return f"{name} pass ({len(seen)} states, at most {worst} keys a thing)"


if __name__ == "__main__":
    ok = True
    for world in WORLDS:
        own, sealed = run("own", world), run("sealed", world)
        print(own, sealed, sep="\n")
        ok &= "FAILS Bounded" in own and ("pass" in sealed) == (world != "close")
    anybox, mark, ends = run("anybox", "cross"), run("mark", "close"), run("sealed", "one", carry="ends")
    print(anybox, mark, ends, sep="\n")
    ok &= "FAILS Bounded" in anybox and "pass" in mark and "FAILS NoHand" in ends
    sys.exit(0 if ok else 1)
