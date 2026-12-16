#!/usr/bin/env python3
"""Model for notes/studies/removal-reach.md: does what a node reads at quiet depend on compaction?

One slot (a value; with deletes, one key of a map), last write wins by stamp. Parties: Alice (A,
admin), Dave (D, admin, optional), Carol (C, writer), Erin (E, reader, optional), Mallory (M, writer,
hostile, sends each of her writes to whom she likes, always stamped before her removal), Bob (B, wrote
`a0`, absent: his write starts at a chosen set of nodes). Alice may remove Mallory, Dave may remove
Carol; a removal lists what its writer had received from its target. Every schedule runs twice, once
with its compaction steps and once without. At every prefix both worlds are synced to quiet (every
live honest node with every other, to a fixpoint) and compared:
  same   each node reads what it reads in the world that never compacted
  alike  nodes read alike
  late   (counted, not a failure) a write Mallory first sent after her removal shows

Variants: `vouch` is which of a removed writer's unlisted writes count, `drop` is when replaced data
may go. The `witness` variants are judged by `judge_own`. Run: removal-reach-model.py [variant ...] [--depth N]. Sizes and results: the note's detail.
"""
import sys, itertools, time

W_, R_, K_, V_, S_ = 'W', 'R', 'K', 'V', 'S'
A0 = (W_, 'a0', 'B', 10, 'a')
M1 = (W_, 'm1', 'M', 20, 'm')
M2 = (W_, 'm2', 'M', 30, None)          # a delete
MW = (M1, M2)


def author(c):
    return c[2] if c[0] == W_ else c[1]


class Cfg:
    def __init__(s, vouch, drop, dave=False, erin=False, hostile=False, dels=True, regrant=None, among=False):
        s.vouch, s.drop, s.hostile, s.regrant, s.among = vouch, drop, hostile, regrant, among
        s.nodes = ('A', 'C') + (('D',) if dave else ()) + (('E',) if erin else ())
        s.admins = ('A',) + (('D',) if dave else ())
        s.writers = s.admins + ('C',)
        s.mw = MW if dels else (M1,)
        s.ix = {n: i for i, n in enumerate(s.nodes)}


# a node: (held, recv, gone). held: commits whose bodies it has. recv: (commit, phase) for every
# commit of another author it ever received; phase 0 = before its author's removal was made,
# 1 = after, not yet holding it, 2 = holding it.

def removal_of(cfg, t, H):
    """The removal of t that counts: a removal falls with its writer's own removal unless that lists it."""
    for c in H:
        if c[0] == R_ and c[2] == t and valid(cfg, c, H):
            return c
    return None


def regranted(t, H):
    return any(c[0] == 'G' and c[2] == t for c in H)


def valid(cfg, c, H):
    t = author(c)
    R = removal_of(cfg, t, H)
    if R is None:
        return True
    if cfg.regrant == 'revive' and regranted(t, H):
        return True
    if c in R[3]:
        return True
    if c[0] == S_ and cfg.drop != 'own':
        return cfg.drop == 'snap_stands'
    if c[0] not in (W_, S_):
        return False
    v = cfg.vouch
    for d in H:
        if v in ('claim', 'heard') and d[0] == V_ and d[2] == t and d[1] != t and c in d[3] and valid(cfg, d, H):
            return True
        if v in ('ack', 'ack_rej') and d[0] == K_ and d[1] != t and c in d[2] and (v == 'ack' or valid(cfg, d, H)):
            return True
    return False


def sources(cfg, H):
    """(stamp, value, origin) of every valid write held, snapshots' copies included."""
    out = []
    for c in H:
        if c[0] == W_ and valid(cfg, c, H):
            out.append((c[3], c[4], c[1]))
        elif c[0] == S_ and c[2] is not None and valid(cfg, c, H):
            out.append(c[2])
    return out


def read(cfg, H):
    s = sources(cfg, H)
    if not s:
        return (None, None, -1)
    t = max(s, key=lambda x: x[0])
    return (t[1], t[2], t[0])


def acked_by(H, who, c):
    return any(d[0] in (K_, R_) and d[1] == who and c in (d[2] if d[0] == K_ else d[3]) for d in H)


def settled(cfg, c, H):
    """No removal an admin can still write makes c fall: every admin has acked it (so lists it), and
    where it stands only by an addendum, that addendum is settled too."""
    q = all if cfg.drop == 'settled' else any
    if not q(author(c) == a or acked_by(H, a, c) for a in cfg.admins):
        return False
    R = removal_of(cfg, author(c), H)
    if R is None or c in R[3]:
        return True
    return any(d[0] == V_ and d[2] == author(c) and c in d[3] and valid(cfg, d, H) and settled(cfg, d, H) for d in H)


def anchor(cfg, n, c, H):
    """May data replaced by write c be dropped at node n?"""
    if not valid(cfg, c, H):
        return False
    d = cfg.drop
    if d == 'now':
        return True
    if d in ('settled', 'settled1'):
        return settled(cfg, c, H)
    if d == 'final':
        for e in H:
            if e[0] == R_ and c in e[3]:
                return True
            if e[0] == K_ and e[1] != author(c) and c in e[2] and (cfg.vouch == 'ack' or valid(cfg, e, H)):
                return True
        return False
    raise ValueError(d)


def knows_removed(cfg, n, H):
    return removal_of(cfg, n, H) is not None and not regranted(n, H)


def react(cfg, n, node):
    """What an honest node writes unasked: addenda, acks."""
    held, recv, gone = node
    if gone or n not in cfg.writers:
        return node
    H = set(held)
    while True:
        if knows_removed(cfg, n, H):
            break
        new = None
        if cfg.vouch in ('claim', 'heard'):
            lim = 0 if cfg.vouch == 'claim' else 1
            for R in [c for c in H if c[0] == R_ and c[2] != n]:
                kinds = (W_, S_) if cfg.drop == 'own' else (W_,)
                cands = frozenset(c for (c, ph) in recv if c[0] in kinds and author(c) == R[2] and ph <= lim and c not in R[3])
                mine = set()
                for d in H:
                    if d[0] == V_ and d[1] == n and d[2] == R[2]:
                        mine |= d[3]
                if cands - mine:
                    new = (V_, n, R[2], cands)
                    break
        if new is None and cfg.vouch in ('ack', 'ack_rej'):
            kinds = (W_, S_) if cfg.drop == 'own' else (W_,)
            cands = set(c for (c, ph) in recv if c[0] in kinds and ph <= 1)
            for d in H:
                if d[0] == K_ and d[1] == n:
                    cands -= d[2]
            if cands:
                new = (K_, n, frozenset(cands))
        if new is None and cfg.drop in ('settled', 'settled1') and n in cfg.admins:
            cands = set(c for c in H if c[0] in (W_, V_) and author(c) != n and valid(cfg, c, H))
            for d in H:
                if d[0] == K_ and d[1] == n:
                    cands -= d[2]
            if cands:
                new = (K_, n, frozenset(cands))
        if new is None:
            break
        H.add(new)
    return (frozenset(H), recv, gone)


def take(cfg, n, node, incoming, exists):
    held, recv, gone = node
    if gone:
        return node
    H = set(held)
    add = [c for c in incoming if c not in H]
    if not add:
        return node
    H.update(add)
    seen = {c for (c, _) in recv}
    rv = set(recv)
    for c in add:
        t = author(c)
        if t == n or c in seen:
            continue
        ph = 2 if removal_of(cfg, t, H) is not None else (1 if t in exists else 0)
        rv.add((c, ph))
    return react(cfg, n, (frozenset(H), frozenset(rv), gone))


def stamp(c):
    return c[3] if c[0] == W_ else c[2][0]


def compact_own(cfg, n, node, snap):
    """Drop only under a valid write the node took in itself: its own, or one received while it held
    no removal of the author. With `snap` a writer first writes a snapshot of that write."""
    held, recv, gone = node
    H = set(held)
    ph = dict(recv)
    def took(c):
        return c[0] in (W_, S_) and (author(c) == n or ph.get(c, 2) <= 1) and valid(cfg, c, H)
    anchors = [c for c in H if took(c)]
    if not anchors:
        top = -1
    else:
        best = max(anchors, key=stamp)
        top = stamp(best)
        if snap and n in cfg.writers and not knows_removed(cfg, n, H):
            H.add((S_, n, (best[3], best[4], best[1]) if best[0] == W_ else best[2], frozenset()))
    own_s = any(c[0] == S_ and c[1] == n and stamp(c) == top for c in H)
    any_s = any(stamp(c) == top and c[0] == S_ for c in H if took(c))
    def drop(c):
        if c[0] not in (W_, S_):
            return False
        if not valid(cfg, c, H) or stamp(c) < top:
            return True
        if stamp(c) == top:
            return (c[0] == W_ and any_s) or (c[0] == S_ and c[1] != n and own_s)
        return False
    return (frozenset(c for c in H if not drop(c)), recv, gone)


def compact(cfg, n, node, snap=False):
    held, recv, gone = node
    if gone:
        return node
    if cfg.drop == 'own':
        return compact_own(cfg, n, node, snap)
    H = set(held)
    if cfg.drop in ('snap', 'snap_stands'):
        if n in cfg.writers and not knows_removed(cfg, n, H):
            vw = frozenset(c for c in H if c[0] == W_ and valid(cfg, c, H))
            if vw:
                s = sources(cfg, H)
                H.add((S_, n, max(s, key=lambda x: x[0]), vw))
        covered = set()
        for c in H:
            if c[0] == S_ and valid(cfg, c, H):
                covered |= c[3]
        H = {c for c in H if not (c[0] == W_ and (c in covered or not valid(cfg, c, H)))}
    else:
        tops = [c[3] for c in H if c[0] == W_ and anchor(cfg, n, c, H)]
        top = max(tops) if tops else -1
        H = {c for c in H if not (c[0] == W_ and (c[3] < top or not valid(cfg, c, H)))}
    return (frozenset(H), recv, gone)


def sync(cfg, world, x, y, exists):
    i, j = cfg.ix[x], cfg.ix[y]
    a, b = world[i], world[j]
    if a[2] or b[2]:
        return world
    w = list(world)
    w[i] = take(cfg, x, a, b[0], exists)
    w[j] = take(cfg, y, b, a[0], exists)
    return tuple(w)


QUIET = {}


def quiet(cfg, world, exists):
    key = (world, exists)
    r = QUIET.get(key)
    if r is None:
        w = world
        while True:
            w2 = w
            for x, y in itertools.combinations(cfg.nodes, 2):
                w2 = sync(cfg, w2, x, y, exists)
            if w2 == w:
                break
            w = w2
        r = QUIET[key] = w
    return r


def judge(cfg, wc, wn, exists, late):
    """Returns (failure or None, a late write shows)."""
    qc, qn = quiet(cfg, wc, exists), quiet(cfg, wn, exists)
    live = [n for n in cfg.nodes if not qc[cfg.ix[n]][2] and not knows_removed(cfg, n, qc[cfg.ix[n]][0])]
    rc = {n: read(cfg, qc[cfg.ix[n]][0]) for n in live}
    rn = {n: read(cfg, qn[cfg.ix[n]][0]) for n in live}
    fail = None
    if cfg.drop == 'own':
        fail = judge_own(cfg, qc, live, rc, rn)
    elif any(rc[n][0] != rn[n][0] for n in live):
        fail = 'same'
    elif len({rc[n][0] for n in live}) > 1 or len({rn[n][0] for n in live}) > 1:
        fail = 'alike'
    shows = any(r[1] in late for r in list(rc.values()) + list(rn.values()))
    return fail, shows, rc, rn


def judge_own(cfg, qc, live, rc, rn):
    """The claim of `witness`: nodes read alike; compaction never shows a later write (`more`); and
    where a node misses a write the run without compaction shows, no standing writer with a living
    device ever received it (`rest`, which the claim allows; else `less`)."""
    if len({rc[n][0] for n in live}) > 1:
        return 'alike'
    for n in live:
        if rc[n][0] == rn[n][0]:
            continue
        x = rn[n][1]
        if rc[n][2] > rn[n][2]:
            return 'more'
        had = [k for k in live if k in cfg.writers and any(c[0] == W_ and c[1] == x for (c, _) in qc[cfg.ix[k]][1])]
        return 'less' if had or x == 'c1' and 'C' in live else 'rest'
    return None


def events(cfg, st, caps):
    wc, wn, exists, sent, late, c1, used, n_sync, n_comp, n_send = st
    live = [n for n in cfg.nodes if not wc[cfg.ix[n]][2]]
    if n_sync < caps['sync']:
        for x, y in itertools.combinations(live, 2):
            yield ('sync', x, y)
    if n_send < caps['send']:
        for m in cfg.mw:
            for y in live:
                if m not in wc[cfg.ix[y]][0] or m not in wn[cfg.ix[y]][0]:
                    yield ('send', m[1], y)
    if 'M' not in exists and 'A' in live and not knows_removed(cfg, 'A', wc[cfg.ix['A']][0]):
        yield ('remove', 'A', 'M')
    if 'D' in cfg.nodes and 'C' not in exists and 'D' in live:
        yield ('remove', 'D', 'C')
    if cfg.among:
        if 'C' not in exists and not knows_removed(cfg, 'A', wc[cfg.ix['A']][0]):
            yield ('remove', 'A', 'C')
        if 'A' not in exists and 'D' in live:
            yield ('remove', 'D', 'A')
    if not c1 and 'C' in live and not knows_removed(cfg, 'C', wc[cfg.ix['C']][0]):
        yield ('write', 'C', 5)
        yield ('write', 'C', 50)
    if n_comp < caps['comp']:
        for n in live:
            yield ('compact', n)
            if cfg.drop == 'own' and n in cfg.writers:
                yield ('snap', n)
    if 'gone' not in used and caps['gone']:
        for n in live:
            if n != 'A':
                yield ('gone', n)
    if cfg.hostile and 'C' in exists and 'collude' not in used:
        yield ('collude',)
    if cfg.regrant and 'M' in exists and 'regrant' not in used:
        yield ('regrant',)


def step(cfg, st, ev):
    wc, wn, exists, sent, late, c1, used, n_sync, n_comp, n_send = st
    k = ev[0]

    def both(f):
        return f(wc), f(wn)

    def at(n, f):
        def g(w):
            w = list(w)
            w[cfg.ix[n]] = f(w[cfg.ix[n]])
            return tuple(w)
        return g
    if k == 'sync':
        wc, wn = both(lambda w: sync(cfg, w, ev[1], ev[2], exists))
        n_sync += 1
    elif k == 'send':
        m = next(c for c in MW if c[1] == ev[1])
        if m[1] not in sent:
            sent = sent | {m[1]}
            if 'M' in exists:
                late = late | {m[1]}
        wc, wn = both(at(ev[2], lambda nd: take(cfg, ev[2], nd, [m], exists)))
        n_send += 1
    elif k == 'remove':
        by, t = ev[1], ev[2]
        def rm(nd):
            lst = frozenset(c for (c, _) in nd[1] if author(c) == t)
            return react(cfg, by, (nd[0] | {(R_, by, t, lst)}, nd[1], nd[2]))
        wc, wn = both(at(by, rm))
        exists = exists | {t}
    elif k == 'write':
        c = (W_, 'c1', 'C', ev[2], 'c')
        if ev[2] == 5 and any(author(x) == 'M' for (x, _) in wc[cfg.ix['C']][1]):
            return None                 # an honest stamp is above what its node received
        wc, wn = both(at('C', lambda nd: (nd[0] | {c}, nd[1], nd[2])))
        c1 = True
    elif k in ('compact', 'snap'):
        wc = at(ev[1], lambda nd: compact(cfg, ev[1], nd, k == 'snap'))(wc)
        n_comp += 1
    elif k == 'gone':
        wc, wn = both(at(ev[1], lambda nd: (nd[0], nd[1], True)))
        used = used | {'gone'}
    elif k == 'collude':                # Carol, removed and hostile, signs for all Mallory has sent anyone
        def col(nd):
            ms = frozenset(c for c in MW if c[1] in sent)    # Mallory hands her all she has sent
            if not ms:
                return nd
            new = (K_, 'C', ms) if cfg.vouch in ('ack', 'ack_rej') else (V_, 'C', 'M', ms)
            return (nd[0] | {new} | ms, nd[1], nd[2])
        wc, wn = both(at('C', col))
        used = used | {'collude'}
    elif k == 'regrant':
        wc, wn = both(at('A', lambda nd: (nd[0] | {('G', 'A', 'M')}, nd[1], nd[2])))
        used = used | {'regrant'}
    return (wc, wn, exists, sent, late, c1, used, n_sync, n_comp, n_send)


def search(cfg, depth, caps):
    """Breadth first over every schedule up to `depth` events and every starting place of a0."""
    QUIET.clear()
    level = {}
    for k in range(1, len(cfg.nodes) + 1):
        for place in itertools.combinations(cfg.nodes, k):
            w = tuple((frozenset([A0]) if n in place else frozenset(),
                       frozenset([(A0, 0)]) if n in place else frozenset(), False) for n in cfg.nodes)
            level[(w, w, frozenset(), frozenset(), frozenset(), False, frozenset(), 0, 0, 0)] = (('a0 at ' + ''.join(place),),)
    seen = set(level)
    fails, shows, total = {}, None, 0
    for d in range(depth + 1):
        nxt = {}
        for st, path in level.items():
            total += 1
            f, sh, rc, rn = judge(cfg, st[0], st[1], st[2], st[4])
            if f and f not in fails:
                fails[f] = (path, rc, rn)
            if sh and shows is None:
                shows = (path, rc, rn)
            if d == depth:
                continue
            for ev in events(cfg, st, caps):
                s2 = step(cfg, st, ev)
                if s2 is None or s2 in seen:
                    continue
                seen.add(s2)
                nxt[s2] = path + (ev,)
        level = nxt
    return total, fails, shows


def fmt(path):
    return '; '.join(p if isinstance(p, str) else ' '.join(map(str, p)) for p in path)


VARIANTS = {
    # name: (vouch, drop, expectation)
    'today':        ('claim', 'snap', 'must fail'),
    'stands':       ('claim', 'snap_stands', 'must fail'),
    'now-list':     (None, 'now', 'fails'),
    'now-claim':    ('claim', 'now', 'fails'),
    'now-heard':    ('heard', 'now', 'fails'),
    'settled-list': (None, 'settled', 'holds'),
    'settled-claim': ('claim', 'settled', 'holds'),
    'settled-heard': ('heard', 'settled', 'holds'),
    'settled-one':  ('claim', 'settled1', 'control: fails'),
    'taken':        ('ack', 'final', 'holds; late shows'),
    'taken-rejudged': ('ack_rej', 'final', 'control: fails'),
    'witness':      ('heard', 'own', 'claim to break'),
    'witness-intake': ('ack_rej', 'own', 'claim to break'),
}
SHAPES = {
    # name: (dave, erin, hostile, depth, caps)
    'two':     (False, False, False, 8, dict(sync=4, comp=2, send=3, gone=1)),
    'reader':  (False, True, False, 6, dict(sync=3, comp=2, send=2, gone=1)),
    'witness': (True, False, True, 6, dict(sync=3, comp=2, send=2, gone=0)),
    'admins':  (True, False, False, 6, dict(sync=3, comp=2, send=2, gone=1)),
}


def main(argv):
    names = [a for a in argv if not a.startswith('--')] or list(VARIANTS)
    only = [a[2:] for a in argv if a.startswith('--') and a[2:] in SHAPES] or list(SHAPES)
    less = sum(1 for a in argv if a == '--less')
    regrant = next((a.split('=')[1] for a in argv if a.startswith('--regrant=')), None)
    for name in names:
        vouch, drop, expect = VARIANTS[name]
        for shape in only:
            dave, erin, hostile, depth, caps = SHAPES[shape]
            cfg = Cfg(vouch, drop, dave=dave, erin=erin, hostile=hostile, regrant=regrant, among=shape == 'admins')
            t = time.time()
            total, fails, shows = search(cfg, depth - less, caps)
            print(f'{name:15} {shape:8} depth {depth - less} states {total:9} {time.time() - t:6.1f}s  '
                  f'{"FAILS " + ",".join(sorted(fails)) if fails else "holds"}; late write {"shows" if shows else "never shows"}  [{expect}]')
            for f, (path, rc, rn) in sorted(fails.items()):
                print(f'    {f}: {fmt(path)}\n      compacted {rc}\n      never     {rn}')
            if shows:
                print(f'    late: {fmt(shows[0])}\n      reads {shows[1]}')
            sys.stdout.flush()


if __name__ == '__main__':
    main(sys.argv[1:])
