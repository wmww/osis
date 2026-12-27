"""Study role-loops: is the leak of issues/left-out-actor-sealed-to-an-old-key.md one of loops?

Takes the worlds and checks of core/test/tla/told_of.py, and changes two things apart from each other.
Whom a key is sealed to:
  today    each reading actor, but one whose keys lead back to an old key (spec/keys.md §6)
  place    each reading actor; for one in a loop with the thing, those who read the loop from outside it
  people   the key actors that read, at any depth: no thing has a sealing key
How a role commit is taken:
  alone    once what its author held of its own thing is held (spec/commits.md §2)
  whole    once what its author held of each thing it read to seal is held too: actors, the loop, ways back
  near     ... of each actor with a grant on the thing alone

    python3 role-loops-model.py [STATES]        every world, both ways
    python3 role-loops-model.py SEAL TAKE WORLD the failure, step by step
"""
import os
import re
import subprocess
import sys
import types

# as it was, by its commit: it goes from the tree once what it checks is built
SRC = subprocess.run(["git", "show", "29996f0d06:core/test/tla/keys/told_of.py"], cwd=os.path.dirname(os.path.abspath(__file__)), capture_output=True, text=True, check=True).stdout
SRC = re.sub(r"\bbo" r"xes\b", "seals", SRC)
LINE = "all(d in held[i] or BY_ID[d].on != c.on for d in c.held)"
assert SRC.count(LINE) == 1
m = types.ModuleType("told_of")
exec(SRC.replace(LINE, "needs(w, c) <= held[i]"), m.__dict__)

SEAL, TAKE = "today", "alone"
old_rotation, old_due, old_act, old_event, old_leak, old_start = m.rotation, m.due, m.act, m.event, m.leak, m.start


@m.lru_cache(None)
def opens(who, held):
    """Every key `who` opens: those it made too."""
    seals, out = [b for c in held for b in m.BY_ID[c].seals], {c for c in held if m.BY_ID[c].key and m.BY_ID[c].by == who}
    while new := {k for k, a, to in seals if k not in out and (a == who or to and to <= out)}:
        out |= new
    return frozenset(out)


def below(readers, t):
    """Whoever reads `t`, at any depth."""
    seen, go = set(), [t]
    while go:
        for a in readers.get(go.pop(), ()):
            if a not in seen:
                seen.add(a)
                go.append(a)
    return seen


def loop(readers, t):
    return {t} | {x for x in below(readers, t) if x in readers and t in below(readers, x)}


def asked(w, readers, t):
    if SEAL == "people":
        return {a for a in below(readers, t) if a not in w["things"]}
    ring = loop(readers, t)
    return {a for x in ring for a in readers.get(x, ())} - ring


def scope(w, c):
    """The things whose role commits the author of `c` read to write it."""
    v = m.view(c.held | {c.id}, m.side(w, c.by))
    r = {t: set(a) for t, a in v.readers.items()}
    r.setdefault(c.on, set()).update(c.gives | c.takes)
    if TAKE == "near":
        return {c.on} | r[c.on]
    if SEAL == "people":
        return {c.on} | below(r, c.on)
    ring = loop(r, c.on)
    out = ring | {a for x in ring for a in r.get(x, ())}
    if SEAL == "today":
        out |= {m.BY_ID[j].on for a in r[c.on] if a in w["things"] for j in v.lead(v.current(a), lambda j: m.BY_ID[j].on == c.on)}
    return out


NEEDS = {}


def needs(w, c):
    """What is held before `c` is taken."""
    if c.id not in NEEDS:
        on = scope(w, c) if TAKE != "alone" and c.by != "init" else {c.on}
        NEEDS[c.id] = frozenset(d for d in c.held if m.BY_ID[d].on in on)
    return NEEDS[c.id]


def to_of(w, v, a):
    """What a seal to `a` is sealed to; None where nothing can be."""
    return frozenset() if a not in w["things"] else v.current(a) or None


def sealing(w, v, readers, t, k, had=()):
    return [(k, a, to) for a in sorted(asked(w, readers, t) - set(had)) for to in [to_of(w, v, a)] if to is not None]


def rotation(w, rule, v, n, t, readers, gone):
    if SEAL == "today":
        return old_rotation(w, rule, v, n, t, readers, gone)
    marks = {a for c in v.held for a in m.BY_ID[c].gives if m.BY_ID[c].on == t and a in v.closed}
    return dict(key=True, over=v.current(t), seals=sealing(w, v, {**v.readers, t: set(readers)}, t, None), marks=marks)


def writes(w, v, n, t):
    # through an actor where the world says so: that takes write on the actor too
    return n in w["writes"][t] and (n in v.readers.get(t, ()) or n in w.get("through", ()) and v.reads(n, t))


def due(w, rule, v, n, t, gone):
    if SEAL == "today":
        return old_due(w, rule, v, n, t, gone)
    if not writes(w, v, n, t):
        return False
    cur, want = v.current(t), asked(w, v.readers, t)
    return not cur or not cur <= m.opens(n, v.held) or any(
        a not in want or any(j not in v.current(a) and (v.heard(j) or gone) for j in to) for k in cur for a, to in v.seals.get(k, ()))


def act(w, rule, n, held, gone=False):
    if SEAL == "today":
        return old_act(w, rule, n, held, gone)
    v = m.view(held, m.side(w, n))
    for t in w["things"]:
        if due(w, rule, v, n, t, gone):
            return m.commit(t, n, held, **rotation(w, rule, v, n, t, v.readers.get(t, ()), gone))
    for t in w["things"]:
        if writes(w, v, n, t):
            add = [s for k in sorted(v.current(t)) for s in sealing(w, v, v.readers, t, k, {a for a, _ in v.seals.get(k, ())})]
            if add:
                return m.commit(t, n, held, seals=add)
    return None


def event(w, rule, n, held, e):
    _, what, t, a = e
    if SEAL == "today" or what != "give":
        return old_event(w, rule, n, held, e)
    v = m.view(held, m.side(w, n))
    if not writes(w, v, n, t) or a in v.readers.get(t, ()) or a in w["things"] and not v.current(a):
        return None
    r = {**v.readers, t: v.readers.get(t, set()) | {a}}
    return m.commit(t, n, held, gives=[a], seals=[s for k in sorted(v.current(t) & m.opens(n, held)) for s in sealing(w, v, r, t, k, {x for x, _ in v.seals.get(k, ())})])


def leak(w, c, knows):
    """As told_of.py's: no leak is what the rule asks over all of `knows` (an actor below which one was removed, till
    that actor rotates: issues/revoked-party-reads-until-actors-rotate.md), nor a seal to one whose own grant on the
    thing its writer holds and knows of no removal of."""
    if SEAL == "today":
        return old_leak(w, c, knows)
    v, own = m.view(knows | {c.id}, m.side(w, c.by)), m.view(c.held | {c.id}, m.side(w, c.by))
    for k, a, to in c.seals:
        t = m.BY_ID[k].on
        if to and a in asked(w, v.readers, t) and to <= v.current(a) or not to and a in own.readers.get(t, ()):
            continue
        for x in w["removed"]:
            if not v.reads(x, t) and (a == x or to and to <= m.opens(x, v.held)):
                return "", f"{x} opens key {k} of {t}, sealed to {sorted(to)} of {a}"
    return None


def start(w):
    held = old_start(w)
    if TAKE == "alone":
        return held
    # nobody holds a thing without what its first key was sealed by
    every = frozenset().union(*held.values())
    on = lambda h: {m.BY_ID[c].on for c in h}
    for n in held:
        while more := {c for c in every - held[n] if any(m.BY_ID[c].on in w["reads"][t] for t in on(held[n]))}:
            held[n] |= more
    return held


for f in (needs, opens, rotation, due, act, event, leak, start, writes):
    setattr(m, f.__name__, f)

WORLDS = {k: w for k, w in m.WORLDS.items() if not k.startswith("lie")}
WORLDS |= {
    # O reads M and M reads T, that closes the loop; O is an actor of people
    "ring2-outside": m.world("OMT", {"O": "DR", "M": ["D", "O"], "T": ["A", "B", "D", "M"]}, {"O": "D", "M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("D", "take", "T", "A")], 9, readers="R"),
    # A is removed from an actor two down
    "deep": m.world("NMT", {"N": "ADR", "M": ["D", "N"], "T": ["B", "D", "M", "X"]}, {"N": "D", "M": "D", "T": "DB"}, [("D", "take", "N", "A"), ("B", "take", "T", "X")], 9, readers="R"),
    # F and G write T through M alone, and D is the one to remove A
    "ring2-through": m.world("MT", {"M": "DFG", "T": ["A", "D", "M"]}, {"M": "DFG", "T": "DFG"}, [("D", "give", "M", "T"), ("D", "take", "T", "A")], 9, through="FG"),
    # each half of the loop made apart, nobody removed before both are heard
    "halves": m.world("MT", {"M": "DR", "T": "ABD"}, {"M": "D", "T": "DB"}, [("D", "give", "M", "T"), ("B", "give", "T", "M"), ("D", "take", "T", "A")], 9, readers="R"),
}
SHOWN = ("Told", "Late", "Waits", "Prompt", "Reads", "Reads-unwritten", "Healed", "Bounded", "cut")


def cell(x):
    global SEAL, TAKE
    SEAL, TAKE, name, most = x
    NEEDS.clear()
    m.named.cache_clear()
    found, n = m.explore(WORLDS[name], "today", stop=False, most=most)
    return " ".join(k for k in SHOWN if k in found) + f" {n}"


def main():
    global SEAL, TAKE
    if len(sys.argv) == 4:
        SEAL, TAKE = sys.argv[1:3]
        found, n = m.explore(WORLDS[sys.argv[3]], "today", stop=False, most=60_000)
        for k, steps in found.items():
            print(k, *steps, sep="\n    ")
        return
    from multiprocessing import get_context
    most = int(sys.argv[1]) if len(sys.argv) == 2 else 20_000
    ways = [(s, t) for s in ("today", "place", "people") for t in ("alone", "whole")] + [("today", "near")]
    jobs = [(*w, n, most) for n in WORLDS for w in ways]
    # a process per cell: commit numbers and views are global
    with get_context("fork").Pool(3, maxtasksperchild=1) as p:
        out = dict(zip(jobs, p.map(cell, jobs, chunksize=1)))
    print("| world |", " | ".join(f"{s}, {t}" for s, t in ways), "|")
    for n in WORLDS:
        print("|", n, "|", " | ".join(out[(*w, n, most)] for w in ways), "|")


if __name__ == "__main__":
    main()
