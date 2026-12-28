//! Small worlds of anybody's grant writes at any date (`tiny_world`), and the cast every world here is
//! played by.

use super::*;

/// People, and M, who mints A where H does not.
pub const H: Thing = 1;
pub const B: Thing = 2;
pub const X: Thing = 3;
pub const N5: Thing = 4;
pub const K: Thing = 5;
pub const Z: Thing = 6;
pub const N6: Thing = 7;
pub const M: Thing = 8;
/// A guest.
pub const G: Thing = 9;
/// Two teams, a third thing between, and what they write (`account`).
pub const A: Thing = 10;
pub const A2: Thing = 11;
pub const ORG: Thing = 12;
pub const T1: Thing = 13;
pub const T2: Thing = 14;
pub const D1: Thing = 15;
/// A2's guests, minted with it.
pub const GU: Thing = 17;
/// A reader of one thing.
pub const RD: Thing = 20;
/// A key a thing's members wrote down, and one a hostile party made up (notes/write-path.md, Keys).
pub const RK: Thing = KEYS | 0x40;
pub const TK: Thing = KEYS | 0x41;

/// Account A (minted by H's key), the collaborator's account A2 (K's), ORG and T1 minted with A,
/// T2 minted with ORG: a path to T2 has two hops above the author's; D1 minted with T1, in
/// T1's unit.
pub fn account() -> World {
    minted_by(H)
}

/// As `account`, A minted by `mint`.
pub fn minted_by(mint: Thing) -> World {
    World::new(&[(mint, A), (K, A2), (A, ORG), (ORG, T2), (A, T1), (T1, D1), (A2, GU)])
}

/// A small world: `n` grant writes on A by anybody at any date, giving admin or nothing.
pub fn tiny(i: u64, n: usize) -> World {
    let mut rng = Rng::thread(0x701d, i as usize);
    let mut w = account();
    for _ in 0..n {
        tiny_commit(&mut w, &mut rng, n, false, |h, rng| Kind::set(h, if rng.below(5) < 3 { Role::Admin } else { Role::None }));
    }
    w
}

/// One commit of a small world: a random author, `ts` in 1..=n, one part or (one in four) two
/// or three on distinct holders other than the author, each from `part` with its own list; on A,
/// or (`t1`, one in three) on T1 through [A] (A's record grant giving admin).
fn tiny_commit(w: &mut World, rng: &mut Rng, n: usize, t1: bool, part: impl Fn(Thing, &mut Rng) -> Kind) {
    let parties = [H, B, N5, Z, N6];
    let (on, path): (Thing, &[Thing]) = if t1 && rng.below(3) == 0 { (T1, &[A]) } else { (A, &[]) };
    let s = parties[rng.below(5)];
    let ts = 1 + rng.below(n) as u32;
    let k = if rng.below(4) == 0 { 2 + rng.below(2) } else { 1 };
    let mut parts: Vec<Kind> = vec![];
    let mut holders = vec![];
    for _ in 0..k {
        let h = parties[rng.below(5)];
        let list: Vec<Id> = (0..w.commits.len()).filter(|_| rng.below(2) == 0).collect();
        let kind = part(h, rng);
        // the author's own grant on A is a self-removal (applying only where it lowers)
        if !holders.contains(&h) {
            holders.push(h);
            parts.push(kind.listing(list.iter().collect()));
        }
    }
    match parts.len() {
        0 => {}
        1 => {
            w.push(s, ts, path, on, parts.pop().unwrap());
        }
        _ => {
            w.commit(s, ts, path, on, parts);
        }
    }
}

/// A small world of may-grant on A (H its mint) and on T1 through [A]: as `tiny`, each write
/// setting admin, none, write or read with the may-grant flag or without. A writer of A holding the flag grants on
/// A and T1 as a may-grant grant, one without it on neither; a lowering in role or of the flag is
/// judged (notes/write-path.md §1 G1 to G5).
pub fn tiny_flags(i: u64, n: usize) -> World {
    let mut rng = Rng::thread(0x1271, i as usize);
    let mut w = account();
    for _ in 0..n {
        tiny_commit(&mut w, &mut rng, n, true, |h, rng| match rng.below(6) {
            0 => Kind::set(h, Role::Admin),
            1 => Kind::set(h, Role::None),
            2 => Kind::set(h, Role::Write).may_grant(),
            3 => Kind::set(h, Role::Read),
            4 => Kind::set(h, Role::Write),
            _ => Kind::set(h, Role::Read).may_grant(),
        });
    }
    w
}

/// A small world of a thing detached from its folder (spec/permissions.md §1.4 Path,
/// Direct mark): T1 minted with admin A, A with admin H, so H is T1's mint ancestor two record grants up. `n` commits by
/// a random party at a random `ts`, one in five on A (granting or removing a party's admin there,
/// so it reaches T1 through [A]), else on T1: content, or setting a random holder's grant (A's is
/// T1's record grant, a third of the time: removing it detaches T1) to admin or none (half the time),
/// listing each earlier write with probability one half. Each commit on T1 states, for H: the
/// descent [], the descent through [A], [] with its hop marked direct (H's direct grant), or one in
/// eight each [A] with a one-step hop marked or [] with a mark past its hops; for another party: []
/// (its direct grant), [A], or one in eight each [] marked (a mark on no descent), [A] with its
/// one-step hop A to T1 marked, [] with a mark past its hops (each mark off a descent of two steps
/// or more: the part applies nowhere). Half the worlds open with H
/// granting itself admin on T1 by [A] (its direct grant) at 1. A removed key of the far
/// ancestor, a removed far ancestor backdating by its direct grant, a mark where no direct grant
/// stands, and a party holding both routes using the one a removal did not cut are each some
/// world's commits.
pub fn tiny_detached(i: u64, n: usize) -> World {
    let mut rng = Rng::thread(0xde7a, i as usize);
    let mut w = account();
    let parties = [H, B, N5, Z, N6];
    if rng.below(2) == 0 {
        w.push(H, 1, &[A], T1, Kind::set(H, Role::Admin));
    }
    for _ in 0..n {
        let s = parties[rng.below(5)];
        let ts = 1 + rng.below(n) as u32;
        let list: Vec<Id> = (0..w.commits.len()).filter(|_| rng.below(2) == 0).collect();
        if rng.below(5) == 0 {
            let h = parties[rng.below(5)];
            let k = if rng.below(2) == 0 { Kind::set(h, Role::Admin) } else { Kind::set(h, Role::None) };
            let k = k.listing(list.iter().collect());
            w.push(s, ts, &[], A, k);
            continue;
        }
        let (path, direct): (&[Thing], &[usize]) = match (s == H, rng.below(8)) {
            (true, 0 | 1) => (&[], &[]),
            (true, 2 | 3) => (&[], &[0]),
            (true, 4 | 5) => (&[A], &[]),
            (true, 6) => (&[A], if rng.below(2) == 0 { &[0] } else { &[1] }),
            (true, _) => (&[], &[1]),
            (false, 0) => (&[], &[0]),
            (false, 1 | 2) => (&[A], &[]),
            (false, 3) => (&[A], &[1]),
            (false, 4) => (&[], &[1]),
            (false, _) => (&[], &[]),
        };
        let kind = match rng.below(5) {
            0 => Kind::Content,
            r => {
                // A, T1's mint admin, a third of the time: its record grant, lowered to detach T1
                let h = if rng.below(3) == 0 { A } else { parties[rng.below(5)] };
                Kind::set(h, if r <= 2 { Role::Admin } else { Role::None }).listing(list.iter().collect())
            }
        };
        w.push_marked(s, ts, path, T1, kind, direct);
    }
    w
}

/// A small world of accounts as ordinary things (spec/permissions.md §1.2, notes/accounts.md): node things H, B,
/// N5, Z, N6, each minted with its own key (so its key holds admin on it), and A minted with
/// H as mint admin, T1 with A. `n` commits at random `ts`, each signed by a party's own key as
/// itself, or (one in two) by RK or TK as A or as a party (the key's grant there);
/// on A (one in two), T1 or a party's node thing; acting as itself where it writes its own thing,
/// else by its direct grant or (one in two, past a party) through A: [N, A, T1] and [N, A, N']. Half
/// the worlds open with H granting RK admin on A at 1, half with B granting RK admin on B (a
/// node's second key), a quarter with N5 granting TK write on N5; a key signs as A, as the party
/// the opening grants it on, or as any party, a third each. Content one in five, else one part or (one in four) two or three on
/// distinct holders: a key's grant (one in three: admin, write or read, with or
/// without the flag, or none; a key lowering its own among them), A's (one in six off A), else a
/// party's (admin, write, read or none), listing each earlier
/// write with probability one half. Pairing is a grant to a node thing, removal the ordinary
/// removal, a node's key rotation a key grant on its node thing and the lowering of the old one.
pub fn tiny_keys(i: u64, n: usize) -> World {
    let mut rng = Rng::thread(0x0e75, i as usize);
    let mut w = account();
    let parties = [H, B, N5, Z, N6];
    let keys = [RK, TK];
    if rng.below(2) == 0 {
        w.push(H, 1, &[], A, Kind::set(RK, Role::Admin));
    }
    if rng.below(2) == 0 {
        w.push(B, 1, &[], B, Kind::set(RK, Role::Admin));
    }
    if rng.below(4) == 0 {
        w.push(N5, 1, &[], N5, Kind::set(TK, Role::Write));
    }
    for _ in 0..n {
        let (k, s) = if rng.below(2) == 0 {
            let k = keys[rng.below(2)];
            // as A, as the party the opening grants it on, or as any party
            (k, match rng.below(3) {
                0 => A,
                1 => if k == RK { B } else { N5 },
                _ => parties[rng.below(5)],
            })
        } else {
            let p = parties[rng.below(5)];
            (own_key(p), p)
        };
        let on = match rng.below(4) {
            0 | 1 => A,
            2 => T1,
            _ => parties[rng.below(5)],
        };
        let path: &[Thing] = if s == on || s == A || on == A || rng.below(2) == 0 { &[] } else { &[A] };
        let ts = 1 + rng.below(n) as u32;
        if rng.below(5) == 0 {
            w.push_signed(k, s, ts, path, on, Kind::Content);
            continue;
        }
        let m = if rng.below(4) == 0 { 2 + rng.below(2) } else { 1 };
        let mut parts: Vec<Kind> = vec![];
        let mut holders = vec![];
        for _ in 0..m {
            let list: Vec<Id> = (0..w.commits.len()).filter(|_| rng.below(2) == 0).collect();
            let (h, kind) = if rng.below(3) == 0 {
                let h = keys[rng.below(2)];
                (h, match rng.below(12) {
                    0..=4 => Kind::set(h, Role::Admin),
                    5..=7 => Kind::set(h, Role::None),
                    8 => Kind::set(h, Role::Write),
                    9 | 10 => Kind::set(h, Role::Write).may_grant(),
                    _ => Kind::set(h, Role::Read),
                })
            } else {
                let h = if on != A && rng.below(6) == 0 { A } else { parties[rng.below(5)] };
                (h, match rng.below(7) {
                    0..=2 => Kind::set(h, Role::Admin),
                    3 => Kind::set(h, Role::Write),
                    4 => Kind::set(h, Role::Read),
                    _ => Kind::set(h, Role::None),
                })
            };
            if h != s && h != on && !holders.contains(&h) {
                holders.push(h);
                parts.push(kind.listing(list.iter().collect()));
            }
        }
        match parts.len() {
            0 => {}
            1 => {
                w.push_signed(k, s, ts, path, on, parts.pop().expect("one part"));
            }
            _ => {
                w.commit_signed(k, s, ts, path, on, parts, &[]);
            }
        }
    }
    w
}

/// Which small worlds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TinyKind {
    Plain,
    Flags,
    Detached,
    Keys,
}

/// Small world `i` (3 to 12 commits) and its view: every commit held; trusting nothing, or (every third
/// world) one held removal. `honest`: a commit is dated after everything its writer had received, half of what
/// others made before it, and a removal's list names what of that rests on its grant.
pub fn tiny_world(i: u64, kind: TinyKind, honest: bool) -> (World, View) {
    let n = 3 + (i % 10) as usize;
    let mut w = match kind {
        TinyKind::Plain => tiny(i, n),
        TinyKind::Flags => tiny_flags(i, n),
        TinyKind::Detached => tiny_detached(i, n),
        TinyKind::Keys => tiny_keys(i, n),
    };
    let removal = |w: &World, r: Id| w.lowers(r).is_some() && !w.leave(r);
    if honest {
        let mut rng = Rng::thread(0x4e57, i as usize);
        // what each writer received so far
        let mut seen: BTreeMap<Thing, Set> = BTreeMap::new();
        for cid in (0..w.commits.len()).filter(|&k| w.cid(k) == k).collect::<Vec<_>>() {
            let parts: Vec<Id> = w.part_ids(cid).collect();
            let author = w.commits[cid].author;
            let had = seen.entry(author).or_default();
            had.extend((0..cid).filter(|&j| w.commits[j].author == author || rng.below(2) == 0));
            let ts = had.iter().map(|&j| w.commits[j].ts + 1).max().unwrap_or(0).max(w.commits[cid].ts);
            for r in parts {
                w.commits[r].ts = ts;
                if removal(&w, r) {
                    let list = w.through(w.sets(r).unwrap(), |j| had.contains(&j));
                    w.edit(r, |k| k.listing(self::list(&list)));
                }
            }
        }
    }
    let mut v = View::all(&w);
    let lows: Vec<Id> = (0..w.commits.len()).filter(|&k| removal(&w, k)).collect();
    if i % 3 == 0 && !lows.is_empty() {
        v.trust.insert(lows[(i / 3) as usize % lows.len()]);
    }
    (w, v)
}

/// The grant writes of a world, a line each.
pub fn tiny_trace(w: &World) -> String {
    let name = |t: &Thing| match *t {
        A => "A",
        RK => "RK",
        TK => "TK",
        t if is_key(t) => "own key",
        T1 => "T1",
        t => ["?", "H", "B", "X", "N5", "K", "Z", "N6"].get(t as usize).copied().unwrap_or("?"),
    };
    let mut s = String::new();
    for (i, c) in w.commits.iter().enumerate() {
        let by = if c.key == own_key(c.author) { String::new() } else { format!(" by {}", name(&c.key)) };
        // the thing written and the path, where it is not A by the direct grant
        let at = if c.on == A && c.path.is_empty() { String::new() } else { format!(" on {} via {:?}", name(&c.on), c.path.iter().map(name).collect::<Vec<_>>()) };
        if let Kind::Grant { holder, role, frontier, may_grant } = &c.kind {
            let what = format!("{role:?}{}", if *may_grant { " may grant" } else { "" });
            let part = if w.parts(c.cid) > 1 { format!(" (commit {})", c.cid) } else { String::new() };
            s += &format!("  {i}: {}{by} ts {}{part}{at}: {} := {what} listing {:?}\n", name(&c.author), c.ts, name(holder), frontier.iter().collect::<Vec<_>>());
        } else if matches!(c.kind, Kind::Content) {
            s += &format!("  {i}: {}{by} ts {}{at}: content\n", name(&c.author), c.ts);
        } else {
            s += &format!("  {i}: {}{by} ts {}{at}: {:?}\n", name(&c.author), c.ts, c.kind);
        }
    }
    s
}
