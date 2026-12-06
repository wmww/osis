//! Worlds over the path rule: the account world's parties, the small worlds (`tiny_world`) and
//! their properties.

use super::*;

pub const H: Thing = 1;
pub const B: Thing = 2;
pub const X: Thing = 3;
pub const N5: Thing = 4;
pub const K: Thing = 5;
pub const Z: Thing = 6;
pub const N6: Thing = 7;
/// A mint admin of A (`minted_by`).
pub const M: Thing = 8;
/// A guest X grants to read T1 through A2 (`Setup::x_a2` 1, 2, 5): a may-grant grant.
pub const G: Thing = 9;
pub const A: Thing = 10;
pub const A2: Thing = 11;
pub const ORG: Thing = 12;
pub const T1: Thing = 13;
pub const T2: Thing = 14;
/// A dependent of T1 (minted with it, in T1's unit): written by descent.
pub const D1: Thing = 15;
/// A holder of admin on D1 (H's grant), writing T2 through D1, which holds write on T2 with the
/// may-grant flag (J grants RD2 read): a reader of T2 holds D1's grants on J's path as evidence and not
/// A's direct grant on D1.
pub const J: Thing = 16;
/// A2's guests (minted with A2), holding read with the may-grant flag on T1 where X writes A2
/// (`Setup::x_a2` 1, 2): the arrangement letting a writer of A2 with the flag add readers of T1 and no more
/// (notes/write-path.md §1 G3), reached from A2 by descent.
pub const GU: Thing = 17;
/// Readers outside A (nodes, not signers): holding only T1 and D1, only T2 (part of the evidence).
pub const RD: Thing = 20;
pub const RD2: Thing = 21;
/// Nodes that trust nothing (paired after the fact, or a reader that never chose a side): N6
/// syncs what B does, RD3 only T1 and D1. Neither writes.
pub const RD3: Thing = 22;
/// A key a thing's members wrote down, and one a thief made up (notes/write-path.md,
/// Keys).
pub const RK: Thing = KEYS | 0x40;
pub const TK: Thing = KEYS | 0x41;


/// Account A (minted by H's key), the collaborator's account A2 (K's), ORG and T1 minted with A,
/// T2 minted with ORG: a path to T2 has two hops above the signer's; D1 minted with T1, a
/// dependent in T1's unit.
pub fn account() -> World {
    minted_by(H)
}

/// As `account`, A minted by `mint`.
pub fn minted_by(mint: Thing) -> World {
    World::new(&[(mint, A), (K, A2), (A, ORG), (ORG, T2), (A, T1), (T1, D1), (A2, GU)])
}

/// `w` with the commits `keep` pushed in that order (ids relabelled; a reference to a commit
/// left out is dropped from its list), and the map old id -> new.
pub fn rebuild(w: &World, keep: &[Id]) -> (World, BTreeMap<Id, Id>) {
    let mut out = World::new(&w.records);
    let map: BTreeMap<Id, Id> = keep.iter().enumerate().map(|(k, &i)| (i, k)).collect();
    let ids = |l: &Set| l.iter().filter_map(|j| map.get(j).copied()).collect::<Set>();
    for &i in keep {
        let c = &w.commits[i];
        let kind = match &c.kind {
            Kind::Grant { holder, role, until, frontier, may_grant, finalize } => {
                let f = frontier.iter().map(|(t, l)| (*t, ids(l))).collect();
                Kind::Grant { holder: *holder, role: *role, until: *until, frontier: f, may_grant: *may_grant, finalize: *finalize }
            }
            Kind::Addendum { removal, list } => Kind::Addendum { removal: map[removal], list: ids(list) },
            Kind::Content => Kind::Content,
            Kind::Purge { names: Names::Commit(j) } => Kind::Purge { names: Names::Commit(map[j]) },
            Kind::Purge { names } => Kind::Purge { names: *names },
            Kind::Cover { carries } => Kind::Cover { carries: ids(carries) },
        };
        let j = out.put(c.key, c.signer, c.ts, &c.path, c.on, kind, &c.direct);
        out.authored(j, c.pa);
        out.commits[j].purge_by = c.purge_by;
        out.commits[j].own = c.own;
    }
    // a commit's parts kept stay one commit
    let mut groups: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for &i in keep {
        groups.entry(w.cid(i)).or_default().push(map[&i]);
    }
    for mut g in groups.into_values().filter(|g| g.len() > 1) {
        g.sort();
        out.group(&g);
    }
    (out, map)
}

/// A relabelling of `w`'s commits that keeps the walk's order: the ids reversed, commits sharing
/// `ts` and signer (ordered by id) kept in their order. As `rebuild`'s `keep`.
pub fn key_relabelling(w: &World) -> Vec<Id> {
    let mut perm: Vec<Id> = (0..w.commits.len()).rev().collect();
    let mut groups: BTreeMap<(u32, Thing), Vec<usize>> = BTreeMap::new();
    for (k, &i) in perm.iter().enumerate() {
        groups.entry((w.commits[i].ts, w.commits[i].signer)).or_default().push(k);
    }
    for slots in groups.values() {
        let mut olds: Vec<Id> = slots.iter().map(|&k| perm[k]).collect();
        olds.sort();
        for (&k, i) in slots.iter().zip(olds) {
            perm[k] = i;
        }
    }
    perm
}

/// Whether the reading of `w` at `v` is the reading of a relabelling keeping the walk's order.
pub fn one_reading_relabelled(w: &World, rules: &Rules, v: &View, rd: &Reading) -> bool {
    let (w2, map) = rebuild(w, &key_relabelling(w));
    let m = |s: &Set| s.iter().map(|i| map[i]).collect::<Set>();
    let v2 = View { held: m(&v.held), leaves: v.leaves.clone() };
    let r2 = judge(&w2, rules, &v2);
    r2.applied == m(&rd.applied) && r2.valid == m(&rd.valid) && r2.purged == m(&rd.purged) && r2.dropped == m(&rd.dropped) && r2.voided == m(&rd.voided) && r2.roles == rd.roles
}

/// Whether the reading without `x` held observes what `rd` does, `x` aside (`Reading::observed`:
/// roles over time, what each may grant, valid and purged content), and whether it applies the same
/// grant-class commits (counted, not a property: finding 33).
pub fn no_effect(w: &World, rules: &Rules, v: &View, rd: &Reading, x: Id) -> (bool, bool) {
    let (seen, same, _) = no_effect_of(w, rules, v, rd, &rd.observed(w), &[x]);
    (seen, same)
}

/// As `no_effect`, the writes `xs` (one commit's parts) taken out together, and whether what each
/// holder can do (roles over time, what it may grant, cuts) is the same, content aside. `seen`
/// is `rd.observed(w)`.
pub fn no_effect_of(w: &World, rules: &Rules, v: &View, rd: &Reading, seen: &Observed, xs: &[Id]) -> (bool, bool, bool) {
    let o = judge(w, rules, &v.clone().without(xs));
    let less = |s: &Set| s.iter().copied().filter(|i| !xs.contains(i)).collect::<Set>();
    let (mut a, b) = (seen.clone(), o.observed(w));
    for s in [&mut a.valid, &mut a.copied, &mut a.purged] {
        *s = less(s);
    }
    let roles = a.roles == b.roles && a.grantable == b.grantable && a.keys == b.keys && a.timeline == b.timeline && a.cuts == b.cuts;
    (a == b, o.applied == less(&rd.applied), roles)
}

/// The held commits whose grant-class parts all do nothing in the reading, each as its held parts:
/// grant writes it does not apply (void, refused, or never given a verdict), but those dropped (a
/// dropper's effect). A node holds a
/// commit whole, so a commit is idle only where every part is.
pub fn idle(w: &World, v: &View, rd: &Reading) -> Vec<Vec<Id>> {
    let quiet = |i: Id| !rd.applied.contains(&i) && !rd.dropped.contains(&i);
    let mut by: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for &i in v.held.iter().filter(|&&i| w.grant_class(i)) {
        by.entry(w.cid(i)).or_default().push(i);
    }
    by.into_values().filter(|ps| ps.iter().all(|&i| quiet(i))).collect()
}

/// What an idle commit may change (notes/write-path.md §1, Each lowering is judged once): for
/// each `idle` commit (`id` its first part, `parts` all), whether taking it out of the held set
/// changes what users observe, and whether it changes which writes apply (nobody
/// sees that: finding 33). `kind`: `void` (a void lowering among its parts), `unapplied` (a lowering
/// among them), else `idle` (grants, may-grant grants, finalizes, self-removals).
pub struct Effect {
    pub id: Id,
    pub parts: Vec<Id>,
    pub kind: &'static str,
    pub observed: bool,
    /// Of what is observed, what holders can do changes (else only which content counts).
    pub roles: bool,
    pub applies: bool,
}

pub fn effects(w: &World, rules: &Rules, v: &View, rd: &Reading) -> Vec<Effect> {
    let observed = rd.observed(w);
    idle(w, v, rd)
        .into_iter()
        .map(|parts| {
            let (seen, same, roles_same) = no_effect_of(w, rules, v, rd, &observed, &parts);
            let kind = if parts.iter().any(|i| rd.voided.contains(i)) {
                "void"
            } else if parts.iter().any(|&i| rules.lowering(w, i).is_some() && !w.leave(i)) {
                "unapplied"
            } else {
                "idle"
            };
            Effect { id: parts[0], parts, kind, observed: !seen, roles: !roles_same, applies: !same }
        })
        .collect()
}

/// Who an idle commit's effect is a fight among (notes/reference-models.md, paths 34 to 36): its parts
/// and every grant-class commit whose applying it changes (`involved`); of them, those whose signer
/// held what they need at their key in no reading (`illegit`: the node's, or without the commit):
/// applied in neither, nor every grant of their path giving admin there (a key lowering
/// its own grant: its key hop giving a role there); and of those, the
/// ones the commit makes apply, or its own parts (`gains`).
pub struct Fight {
    pub involved: Set,
    pub illegit: Set,
    pub gains: Set,
}

pub fn fight_among(w: &World, rules: &Rules, v: &View, rd: &Reading, parts: &[Id]) -> Fight {
    let less = v.clone().without(parts);
    let o = judge(w, rules, &less);
    let mut involved: Set = parts.iter().copied().collect();
    involved.extend(rd.applied.symmetric_difference(&o.applied).copied());
    let views = [v.clone(), less.clone()];
    let mut readings: Vec<Reading> = views.iter().map(|x| judge(w, rules, x)).collect();
    readings.push(rd.clone());
    readings.push(o.clone());
    let at = |r: &Reading, e: Grant, k: Key| {
        let rec = if w.is_record(e) { (Role::Admin, None) } else { (Role::None, None) };
        alive(r.hist.get(&e).and_then(|h| h.iter().rev().find(|(x, _)| *x < k)).map_or(rec, |x| x.1), k.0)
    };
    // a key lowering its own grant needs only to hold it (K4)
    let own_hop = |i: Id| w.well(i) && w.leave(i) && w.rests(i).is_empty() && w.sets(i) == Some(w.key_hop(i));
    let held = |i: Id| readings.iter().any(|r| r.applied.contains(&i) || (own_hop(i) && at(r, w.key_hop(i), w.key(i)) > Role::None) || (!w.rests(i).is_empty() && (!w.hops(i).is_empty() || w.commits[i].on == w.commits[i].signer) && w.rests(i).iter().all(|&e| at(r, e, w.key(i)) == Role::Admin)));
    let illegit: Set = involved.iter().copied().filter(|&i| !held(i)).collect();
    let gains = illegit.iter().copied().filter(|i| parts.contains(i) || (rd.applied.contains(i) && !o.applied.contains(i))).collect();
    Fight { involved, illegit, gains }
}

/// The rules a mode runs: `paths` the design's (`Rules::fixed`); `paths-design` the first round's
/// reading; controls, each the design with one rule undone: `-no-void` (a lowering whose own
/// drops take its authority applies), `-listed` (the remover names all it received), `-exempt` (the held chain
/// exempt from a lowering's drops), `-first-applied` (a re-granted path counts from the first point the settled
/// walk gave it), `-once` (a node answers a removal only the first time its walk applies it),
/// `-leave` (a self-removal is never put in question), `-key-order` (the remover keeps
/// the role writes in key order), `-audit-applied` (the audit puts in question the applied
/// writes before it, not the held ones), `-no-flag` (a may-grant grant needs only a role on its
/// hops), `-flag-last` (the flag read on its last hop alone), `-last-hop` (only its last hop read), `-role-falls` (clearing the flag puts
/// nothing in question), `-admin-falls` (only a fall from admin is judged and audits), `-purge-any-path`
/// (a purge request holds the author right wherever its path gives write), `-purge-contains` (a
/// request by author matches every delta whose chain holds that author); the variants `-facts`
/// (a carried write judged by its own facts, not shown by a cover's copy: not the design),
/// `-until-at-key` (an end date on admin as a lowering: `Until`, failing a required gate); what a
/// drop takes of a commit (`Drops`): the control `-part-drops` (each part by its own need);
/// `-list-any-cut` (one answering cut of a delta's path makes it valid: `Answers`); `-no-end` (the
/// remover keeps a role write wherever its removal applies with it, L3's end clause off); how a
/// keys: `-no-key-hop` (the key hop unread).
pub fn mode_rules(mode: &str) -> Option<Rules> {
    let f = Rules::fixed();
    let rest = mode.strip_prefix("paths").unwrap_or(mode);
    let rest = rest.strip_prefix("-tiny-flags").or_else(|| rest.strip_prefix("-tiny-detached")).or_else(|| rest.strip_prefix("-tiny-keys")).or_else(|| rest.strip_prefix("-tiny")).unwrap_or(rest);
    let rest = rest.strip_prefix("-honest-writers").or_else(|| rest.strip_prefix("-honest")).unwrap_or(rest);
    Some(match rest {
        "" => f,
        "-design" => Rules::design(),
        "-no-void" => Rules { self_void: false, ..f },
        "-listed" => Rules { stands: false, ..f },
        "-no-end" => Rules { own_end: false, ..f },
        "-exempt" => Rules { exempt_chain: true, ..f },
        "-first-applied" => Rules { regrant: Regrant::FirstApplied, ..f },
        "-once" => Rules { rewrite: false, ..f },
        "-leave" => Rules { leave_in_question: false, ..f },
        "-audit-applied" => Rules { audit_held: false, ..f },
        "-key-order" => Rules { key_order: true, ..f },
        "-no-flag" => Rules { flag_check: false, ..f },
        "-last-hop" => Rules { min_check: false, ..f },
        "-flag-last" => Rules { flag_every: false, ..f },
        "-role-falls" => Rules { flag_falls: false, ..f },
        "-admin-falls" => Rules { any_fall: false, ..f },
        "-purge-any-path" => Rules { purge_chain: false, ..f },
        "-purge-contains" => Rules { purge_exact: false, ..f },
        "-facts" => Rules { cover_facts: true, ..f },
        "-own-drops" => Rules { commit_drops: false, ..f },
        "-refuse-shapes" => Rules { refuse_shapes: true, ..f },
        "-until-at-key" => Rules { until: Until::AtKey, ..f },
        "-part-drops" => Rules { drops: Drops::Part, ..f },
        "-list-any-cut" => Rules { answers: Answers::AnyCut, ..f },
        "-no-key-hop" => Rules { key_hop: false, ..f },
        _ => return None,
    })
}

// ---- The void step in small worlds (notes/reference-models.md, paths 16, 17) ----

/// A small world of admins removing and granting each other on A (H its mint): `n` commits, each
/// by a random party at a random `ts`, one in four carrying two or three grant writes on distinct
/// holders (`tiny_commit`), each setting a random party's grant to admin (standing, or one in three
/// until two ticks on) or none, listing each earlier write with probability one half.
pub fn tiny(i: u64, n: usize) -> World {
    let mut rng = Rng::thread(0x701d, i as usize);
    let mut w = account();
    for _ in 0..n {
        tiny_commit(&mut w, &mut rng, n, false, |h, rng, ts| {
            match rng.below(5) {
                0 | 1 => Kind::set(h, Role::Admin),
                2 => Kind::set(h, Role::Admin).until(ts + 2),
                _ => Kind::set(h, Role::None),
            }
        });
    }
    w
}

/// One commit of a small world: a random signer, `ts` in 1..=n, one part or (one in four) two
/// or three on distinct holders other than the signer, each from `part` with its own list; on A,
/// or (`t1`, one in three) on T1 through [A] (A's record grant giving admin).
fn tiny_commit(w: &mut World, rng: &mut Rng, n: usize, t1: bool, part: impl Fn(Thing, &mut Rng, u32) -> Kind) {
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
        let kind = part(h, rng, ts);
        if s != h && !holders.contains(&h) {
            holders.push(h);
            let fin = matches!(kind, Kind::Grant { finalize: true, .. });
            parts.push(if fin { kind } else { kind.listing(w.cut(&list)) });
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
/// setting admin, none, write or read with the may-grant flag or without (write with it also
/// until two ticks on), or finalizing its holder's grant. A writer of A holding the flag grants on
/// A and T1 as a may-grant grant, one without it on neither; a lowering in role or of the flag is
/// judged (notes/write-path.md §1 G1 to G5).
pub fn tiny_flags(i: u64, n: usize) -> World {
    let mut rng = Rng::thread(0x1271, i as usize);
    let mut w = account();
    for _ in 0..n {
        tiny_commit(&mut w, &mut rng, n, true, |h, rng, ts| match rng.below(8) {
            0 => Kind::set(h, Role::Admin),
            1 => Kind::set(h, Role::None),
            2 => Kind::set(h, Role::Write).may_grant(),
            3 => Kind::set(h, Role::Read),
            4 => Kind::set(h, Role::Write).may_grant().until(ts + 2),
            5 => Kind::set(h, Role::Write),
            6 => Kind::set(h, Role::Read).may_grant(),
            _ => Kind::finalize(h),
        });
    }
    w
}

/// A small world of a thing detached from its folder (spec/permissions.md §1 Path,
/// Direct mark): T1 minted with admin A, A with admin H, so H is T1's mint ancestor two record grants up. `n` commits by
/// a random party at a random `ts`, one in five on A (granting or removing a party's admin there,
/// so it reaches T1 through [A]), else on T1: content, or setting a random holder's grant (A's is
/// T1's record grant, a third of the time: removing it detaches T1) to admin (standing or until two
/// ticks on) or none (half the time),
/// listing each earlier write with probability one half. Each commit on T1 states, for H: the
/// descent [], the descent through [A], [] with its hop marked direct (H's direct grant), or one in
/// eight each [A] with a one-step hop marked or [] with a mark past its hops; for another party: []
/// (its direct grant), [A], or one in eight each [] marked (a mark on no descent), [A] with its
/// one-step hop A to T1 marked, [] with a mark past its hops (each mark off a descent of two steps
/// or more: the part applies nowhere). Half the worlds open with H
/// granting itself admin on T1 by [A] (its direct grant) at 1. A stolen key of the far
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
            let k = k.listing(w.cut(&list));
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
                let k = match r {
                    1 => Kind::set(h, Role::Admin),
                    2 => Kind::set(h, Role::Admin).until(ts + 2),
                    _ => Kind::set(h, Role::None),
                };
                k.listing(w.cut(&list))
            }
        };
        w.push_marked(s, ts, path, T1, kind, direct);
    }
    w
}

/// A small world of accounts as ordinary things (spec/permissions.md §1, §8): node things H, B,
/// N5, Z, N6, each minted with its own key (so its key holds admin on it), and A minted with
/// H as mint admin, T1 with A. `n` commits at random `ts`, each signed by a party's own key as
/// itself, or (one in two) by RK or TK as A or as a party (the key's grant there, `signers.0`);
/// on A (one in two), T1 or a party's node thing; acting as itself where it writes its own thing,
/// else by its direct grant or (one in two, past a party) through A: [N, A, T1] and [N, A, N']. Half
/// the worlds open with H granting RK admin on A at 1, half with B granting RK admin on B (a
/// node's second key), a quarter with N5 granting TK write on N5; a key signs as A, as the party
/// the opening grants it on, or as any party, a third each. Content one in five, else one part or (one in four) two or three on
/// distinct holders: a key's grant (one in three: admin, write or read, standing or timed, with or
/// without the flag, or none; a key lowering its own among them), A's (one in six off A), else a
/// party's (admin, standing or until two ticks on, write, read or none), listing each earlier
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
                    0..=3 => Kind::set(h, Role::Admin),
                    4..=6 => Kind::set(h, Role::None),
                    7 => Kind::set(h, Role::Admin).until(ts + 2),
                    8 => Kind::set(h, Role::Write),
                    9 => Kind::set(h, Role::Write).may_grant(),
                    10 => Kind::set(h, Role::Write).may_grant().until(ts + 2),
                    _ => Kind::set(h, Role::Read),
                })
            } else {
                let h = if on != A && rng.below(6) == 0 { A } else { parties[rng.below(5)] };
                (h, match rng.below(7) {
                    0 | 1 => Kind::set(h, Role::Admin),
                    2 => Kind::set(h, Role::Admin).until(ts + 2),
                    3 => Kind::set(h, Role::Write),
                    4 => Kind::set(h, Role::Read),
                    _ => Kind::set(h, Role::None),
                })
            };
            if h != s && h != on && !holders.contains(&h) {
                holders.push(h);
                parts.push(kind.listing(w.cut(&list)));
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

/// A small world to check: its commits, the view, and per commit (by ID) what its writer had
/// received when writing it, in the order received.
#[derive(Clone, Debug)]
pub struct Tiny {
    pub w: World,
    pub v: View,
    pub recv: Vec<Vec<Id>>,
}

/// Which small worlds: `tiny`, `tiny_flags` or `tiny_detached`, and how honest their writers
/// are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TinyMode {
    pub flags: bool,
    pub detached: bool,
    pub keys: bool,
    pub honest: Honesty,
}

impl TinyMode {
    /// The mode a `paths-tiny[-flags|-detached][-honest[-writers]]` name gives.
    pub fn named(mode: &str) -> TinyMode {
        let flags = mode.starts_with("paths-tiny-flags");
        let detached = mode.starts_with("paths-tiny-detached");
        let keys = mode.starts_with("paths-tiny-keys");
        let rest = mode.strip_prefix("paths-tiny").unwrap_or("");
        let rest = rest.strip_prefix(if flags { "-flags" } else if detached { "-detached" } else if keys { "-keys" } else { "" }).unwrap_or(rest);
        let honest = if rest.starts_with("-honest-writers") { Honesty::Writers } else if rest.starts_with("-honest") { Honesty::Lists } else { Honesty::None };
        TinyMode { flags, detached, keys, honest }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Honesty {
    /// Each writer received every commit made before it; lists are drawn at random.
    None,
    /// Each writer received its own earlier commits and each other earlier commit with
    /// probability one half, in the order made, and every lowering's list is the writers' rule's
    /// over that (`writers_list`); the world is otherwise the one `None` gives.
    Lists,
    /// As `Lists`, with honest writers: a commit is stamped after everything its writer received
    /// (a clock never behind what it saw: one drawn earlier moves later, its `until`s with it), and
    /// is kept only where its writer's own walk over what it received applies it (its lowerings
    /// trusted there, with their lists). A writer receives only commits kept.
    Writers,
}

/// Tiny world `i` (`n` from 3 to 12 writes; `tiny_flags`, `tiny_detached` or `tiny`) and its view: every commit
/// held; trusting nothing, or (every third world) one held lowering.
pub fn tiny_world(i: u64, mode: TinyMode, rules: &Rules) -> Tiny {
    let n = 3 + (i % 10) as usize;
    let mut w = if mode.flags { tiny_flags(i, n) } else if mode.detached { tiny_detached(i, n) } else if mode.keys { tiny_keys(i, n) } else { tiny(i, n) };
    let mut recv: Vec<Vec<Id>> = (0..w.commits.len()).map(|k| (0..w.cid(k)).collect()).collect();
    if mode.honest != Honesty::None {
        let mut rng = Rng::thread(0x4e57, i as usize);
        let mut kept: Vec<Id> = vec![];
        let cids: Vec<Id> = (0..w.commits.len()).filter(|&k| w.cid(k) == k).collect();
        for cid in cids {
            let parts: Vec<Id> = (cid..w.commits.len()).take_while(|&k| w.cid(k) == cid).collect();
            let got: Vec<Id> = kept.iter().copied().filter(|&j| w.commits[j].signer == w.commits[cid].signer || rng.below(2) == 0).collect();
            // an honest clock is never behind what its writer saw: the commit moves later, its
            // `until`s with it
            let floor = got.iter().map(|&j| w.commits[j].ts + 1).max().unwrap_or(0);
            if mode.honest == Honesty::Writers && floor > w.commits[cid].ts {
                let shift = floor - w.commits[cid].ts;
                for &r in &parts {
                    w.commits[r].ts += shift;
                    if let Kind::Grant { until: Some(u), .. } = &mut w.commits[r].kind {
                        *u += shift;
                    }
                }
            }
            for &r in &parts {
                recv[r] = got.clone();
                if rules.lowering(&w, r).is_some() && !w.leave(r) {
                    let l = writers_list(&w, rules, r, &got);
                    let f = w.cut(&l);
                    w.edit(r, |k| k.listing(f));
                }
            }
            let honest = mode.honest == Honesty::Lists || {
                let v = View { held: got.iter().chain(&parts).copied().collect(), leaves: None };
                let rd = judge(&w, rules, &v);
                parts.iter().all(|r| rd.applied.contains(r))
            };
            if honest {
                kept.extend(&parts);
            }
        }
        if mode.honest == Honesty::Writers {
            let (w2, map) = rebuild(&w, &kept);
            recv = kept.iter().map(|&j| recv[j].iter().filter_map(|i| map.get(i).copied()).collect()).collect();
            w = w2;
        }
    }
    let v = View::all(&w);
    Tiny { w, v, recv }
}

/// The commits of `recv` resting on lowering `r`'s grant, its own commit's parts aside.
fn resting(w: &World, r: Id, among: impl IntoIterator<Item = Id>) -> Vec<Id> {
    let h = w.sets(r).expect("a lowering sets a grant");
    among.into_iter().filter(|&j| w.cid(j) != w.cid(r) && (w.rests(j).contains(&h) || (w.leave(j) && w.sets(j) == Some(h)))).collect()
}

/// The list the writers' rule gives lowering `r`, its writer having received `recv` (in that order)
/// when writing it (notes/write-path.md §1, L3; `Sim::stand`): `writers_keep` over the
/// received commits resting on its grant, read in the writer's walk holding `recv` and `r`.
pub fn writers_list(w: &World, rules: &Rules, r: Id, recv: &[Id]) -> Vec<Id> {
    let all = resting(w, r, recv.iter().copied());
    let mut v = View { held: recv.iter().copied().collect(), leaves: None };
    v.held.insert(r);
    let base: Vec<Id> = all.iter().copied().filter(|&j| !w.grant_class(j)).collect();
    let classed: Vec<Id> = all.iter().copied().filter(|&j| w.grant_class(j)).collect();
    let mut w = w.clone();
    writers_keep(base, &classed, rules.own_end, |l| {
        let f = w.cut(l);
        w.edit(r, |k| k.listing(f));
        end_of(&w, &judge(&w, rules, &v), r)
    })
}

/// Whether every lowering's list (on the commits resting on its grant) is the writers' rule's
/// over what its writer received: computed from the generated history, never from a node.
pub fn lists_honest(w: &World, rules: &Rules, recv: &[Vec<Id>]) -> bool {
    (0..w.commits.len()).filter(|&r| rules.lowering(w, r).is_some() && !w.leave(r)).all(|r| {
        let names = |l: &[Id], j: Id| l.iter().any(|&c| w.names(c, j));
        let rest = resting(w, r, 0..w.commits.len());
        let listed: Vec<Id> = rest.iter().copied().filter(|&j| w.in_frontier(r, j)).collect();
        // a list naming what its writer had not received is no writer's
        if !listed.iter().all(|&j| recv[r].iter().any(|&c| w.cid(c) == w.cid(j))) {
            return false;
        }
        let honest = writers_list(w, rules, r, &recv[r]);
        rest.iter().all(|&j| w.in_frontier(r, j) == names(&honest, j))
    })
}

#[derive(Clone, Debug, Default)]
pub struct TinyStats {
    pub worlds: u64,
    pub checked: BTreeMap<&'static str, u64>,
    pub fails: BTreeMap<&'static str, u64>,
    /// Counted, not failing (`tiny_check`).
    pub noted: BTreeMap<&'static str, u64>,
    /// Per check, the smallest world: (commits, index, what).
    pub first: BTreeMap<&'static str, (usize, u64, String)>,
    pub most_rounds: u32,
}

impl crate::Tally for TinyStats {
    fn merge(&mut self, o: TinyStats) {
        self.worlds += o.worlds;
        crate::Tally::merge(&mut self.checked, o.checked);
        crate::Tally::merge(&mut self.fails, o.fails);
        crate::Tally::merge(&mut self.noted, o.noted);
        for (k, f) in o.first {
            let e = self.first.entry(k).or_insert(f.clone());
            if (f.0, f.1) < (e.0, e.1) {
                *e = f;
            }
        }
        self.most_rounds = self.most_rounds.max(o.most_rounds);
    }
}

impl TinyStats {
    /// Check `k` at world `i`: `bad`, it fails where `gate`, else it is counted.
    fn hit(&mut self, k: &'static str, gate: bool, bad: bool, i: u64, w: &World, what: impl Fn() -> String) {
        *self.checked.entry(k).or_default() += 1;
        if !bad {
            return;
        }
        *if gate { self.fails.entry(k) } else { self.noted.entry(k) }.or_default() += 1;
        let n = w.commits.len();
        if self.first.get(k).is_none_or(|f| (n, i) < (f.0, f.1)) {
            self.first.insert(k, (n, i, what()));
        }
    }
    pub fn failures(&self) -> u64 {
        self.fails.values().sum()
    }
}

/// The may-grant grants of `rd` its signer held no role to make (notes/write-path.md §1
/// G1, G2), read from the reading's own history (`Reading::hist`), not from the walk's rule: each
/// sets a grant with no current grant, its role below admin, every hop (its key hop first) giving
/// admin or that role with the flag, at its `ts`.
pub fn unright_flag_grants(w: &World, rd: &Reading) -> Vec<Id> {
    // grant `e`'s value and flag just before `i` in key order (a record grant starts at admin)
    let before = |e: Grant, i: Id| -> (Role, bool) {
        let start = if w.is_record(e) { (Role::Admin, false) } else { (Role::None, false) };
        let k = w.key(i);
        rd.hist.get(&e).and_then(|h| h.iter().rev().find(|(kj, _)| *kj < k)).map_or(start, |&(kj, v)| {
            let flag = matches!(w.commits[kj.2].kind, Kind::Grant { may_grant: true, .. });
            (alive(v, w.commits[i].ts), flag)
        })
    };
    rd.by_flag
        .iter()
        .copied()
        .filter(|&i| {
            let Kind::Grant { role: r, .. } = w.commits[i].kind else { return true };
            let held = before(w.sets(i).expect("a grant write"), i).0 > Role::None;
            let lets = |e: Grant| {
                let (er, ef) = before(e, i);
                er == Role::Admin || (ef && er >= r)
            };
            held || r >= Role::Admin || w.rests(i).is_empty() || !w.rests(i).iter().all(|&e| lets(e))
        })
        .collect()
}

/// The may-grant grants of `rd` standing past an applied explicit lowering of a hop of their path
/// that does not list them and takes from the hop what they need there, its role with the flag
/// (G5), read from the reading's own history (`Reading::hist`). The hop's value before the
/// lowering is read as written (its `until` and any self-removal after it aside), never above the
/// value the walk audits against, so a grant this names was in question there.
pub fn unaudited_flag_grants(w: &World, v: &View, rd: &Reading) -> Vec<Id> {
    let gives = |i: Id, role: Role| match w.commits[i].kind {
        Kind::Grant { may_grant, .. } if role == Role::Admin || may_grant => role,
        _ => Role::None,
    };
    rd.by_flag
        .iter()
        .copied()
        .filter(|&j| {
            let Kind::Grant { role: r, .. } = &w.commits[j].kind else { return false };
            w.rests(j).iter().any(|&e| {
                let h = rd.hist.get(&e).map_or(&[][..], |h| &h[..]);
                h.iter().enumerate().any(|(n, &(kl, val))| {
                    let l = kl.2;
                    let explicit = !w.leave(l) && !rd.by_flag.contains(&l) && !matches!(w.commits[l].kind, Kind::Grant { finalize: true, .. });
                    let prev = if n == 0 { if w.is_record(e) { Role::Admin } else { Role::None } } else { gives(h[n - 1].0 .2, h[n - 1].1 .0) };
                    kl > w.key(j) && explicit && w.cid(l) != w.cid(j) && !listed(w, v, l, j) && prev >= *r && gives(l, alive(val, w.commits[l].ts)) < *r
                })
            })
        })
        .collect()
}

/// The value grant or key hop `e` gives just before `i` in the reading's own history (a record grant
/// or record key hop starting at admin), its `until` read at `i`'s `ts`.
fn before_in(w: &World, rd: &Reading, e: Grant, i: Id) -> Role {
    let start = if w.is_record(e) { (Role::Admin, None) } else { (Role::None, None) };
    alive(rd.hist.get(&e).and_then(|h| h.iter().rev().find(|(k, _)| *k < w.key(i))).map_or(start, |x| x.1), w.commits[i].ts)
}

/// The applied writes of `rd` giving a key hop admin that no role allows (notes/write-path.md,
/// Keys K3: a key's grant is written as any grant), read from the reading's own history
/// (`Reading::hist`), not from the walk's rule: each explicit write whose value gives admin at its
/// `ts` (a grant or an end: no lowering) has every hop it rests on giving admin just before it.
/// May-grant grants are `unright_flag_grants`'; a lowering is judged once and keeps its verdict
/// (W1), so its shape alone is read.
pub fn unright_key_writes(w: &World, rd: &Reading) -> Vec<Id> {
    rd.applied
        .iter()
        .copied()
        .filter(|&i| w.key_write(i) && !w.leave(i) && !rd.by_flag.contains(&i))
        .filter(|&i| {
            let c = &w.commits[i];
            let Kind::Grant { role, until, finalize: false, .. } = &c.kind else { return false };
            alive((*role, *until), c.ts) == Role::Admin && !w.rests(i).iter().all(|&h| before_in(w, rd, h, i) == Role::Admin)
        })
        .collect()
}

/// The commits signed by a key that show past an applied explicit lowering of that key hop, after
/// them, not listing them, which takes the hop from what they applied by (admin for an explicit
/// write, its role as what the hop lets grant for a may-grant grant, write for a finalize and
/// content) to below the least they could apply by (W3: for a grant write adding a grant its role
/// as what the hop lets grant; else the same), read from the reading's own history (K4: a lowered
/// key's commits fall unless the lowering lists them), each with that lowering. Content whose key
/// gives write in the end is left to re-grant.
pub fn unaudited_key_commits(w: &World, v: &View, rd: &Reading) -> Vec<(Id, Id)> {
    // what a value written by `l` gives (`flag`: as what it lets grant)
    let gives = |l: Id, role: Role, flag: bool| match w.commits[l].kind {
        Kind::Grant { may_grant, .. } if flag && !(role == Role::Admin || may_grant) => Role::None,
        _ => role,
    };
    rd.applied
        .iter()
        .chain(rd.valid.iter().filter(|&&j| !w.grant_class(j) && rd.keys.get(&w.key_hop(j)).copied().unwrap_or(Role::None) < Role::Write))
        .copied()
        .filter_map(|j| {
            let h = w.key_hop(j);
            if w.rests(j) != [h] {
                return None;
            }
            // (what it applied by, the least it could apply by), each a role and whether read
            // as what the hop lets grant
            let (by, least) = match &w.commits[j].kind {
                Kind::Grant { finalize: true, .. } => ((Role::Write, false), (Role::Write, false)),
                Kind::Grant { .. } => {
                    let least = flag_grant(w, j).map_or((Role::Admin, false), |r| (r, true));
                    (if rd.by_flag.contains(&j) { least } else { (Role::Admin, false) }, least)
                }
                _ => ((Role::Write, false), (Role::Write, false)),
            };
            let at = if w.grant_class(j) { w.key(j) } else { w.pos(j) };
            let hist = rd.hist.get(&h).map_or(&[][..], |x| &x[..]);
            hist.iter().enumerate().find_map(|(n, &(kl, val))| {
                let l = kl.2;
                let explicit = !w.leave(l) && !rd.by_flag.contains(&l) && !matches!(w.commits[l].kind, Kind::Grant { finalize: true, .. });
                let prev = if n == 0 { if w.is_record(h) { Role::Admin } else { Role::None } } else { gives(hist[n - 1].0 .2, alive(hist[n - 1].1, w.commits[l].ts), by.1) };
                (kl > at && explicit && gives(l, alive(val, w.commits[l].ts), least.1) < least.0 && prev >= by.0 && w.cid(l) != w.cid(j) && !listed(w, v, l, j)).then_some((j, l))
            })
        })
        .collect()
}

/// The checks on one small world, by its trust: `N` trusting nothing, `T` trusting a lowering
/// the settled walk applies, `V` trusting one it does not (void, its seeds lost: the walk is
/// redone, notes/write-path.md §1). Failing: `one reading` (a relabelling keeping the
/// order reads the same), `self-taken` (no applied commit's path loses its authority to the
/// commit's own drops), `may-grant right` (every may-grant grant applied by a right its history shows: `unright_flag_grants`), `may-grant audited` (none stands past a lowering taking what it
/// needs that does not list it: `unaudited_flag_grants`), `key right` (every grant of admin to a key applied by
/// a right its history shows: `unright_key_writes`), `key audited` (no commit a key signed shows
/// past a lowering of that key's grant taking the least it could apply by and not listing it,
/// but where the node is shown that lowering as a dispute, counted `key unaudited, shown`:
/// `unaudited_key_commits`),
/// `illegit gains N`/`T`/`V` (an idle write's unshown effect never makes apply, nor is, a write whose signer held its role in no
/// reading: `fight_among`). Counted: of each idle write (a void lowering, any other lowering, any
/// other grant write, held and doing nothing), an effect users observe (`Reading::observed`)
/// with no dispute shown (`void`, `unapplied N`/`T`/`V`, `idle N`/`T`/`V`; findings 34 to 36), each
/// classified as a fight among parties holding their role in some reading (`fight legit`) or not
/// (`fight illegit`); any effect in a world whose lists all follow the writers' rule (`honest`,
/// `lists_honest`); `fight` (an effect, a dispute shown), `void shown`, `unapplied shown`, `idle
/// shown` (only which grant writes apply changes: nobody sees it, finding 33), `stray` (a drop
/// whose dropper does not apply at the end), and the worlds whose lists are honest
/// (`honest worlds`).
pub fn tiny_check(i: u64, t: &Tiny, rules: &Rules, st: &mut TinyStats) {
    let (w, v) = (&t.w, &t.v);
    st.worlds += 1;
    let rd = judge(w, rules, v);
    st.most_rounds = st.most_rounds.max(rd.rounds);
    st.hit("stray", false, !rd.stray.is_empty(), i, w, || format!("stray {:?}", rd.stray));
    let fx = effects(w, rules, v, &rd);
    let honest = lists_honest(w, rules, &t.recv);
    *st.checked.entry("honest worlds").or_default() += honest as u64;
    for e in fx {
        let x = e.id;
        let (kk, ks) = match e.kind {
            "void" => ("void", "void shown"),
            "unapplied" => ("unapplied", "unapplied shown"),
            _ => ("idle", "idle shown"),
        };
        st.hit(kk, false, e.observed, i, w, || format!("{x} has an effect (voided {:?}, applied {:?})", rd.voided, rd.applied));
        if e.observed {
            let f = fight_among(w, rules, v, &rd, &e.parts);
            let what = || format!("{x}: involved {:?}, illegit {:?}, gains {:?}", f.involved, f.illegit, f.gains);
            st.hit(if f.illegit.is_empty() { "fight legit" } else { "fight illegit" }, false, true, i, w, what);
            st.hit("illegit gains", true, !f.gains.is_empty(), i, w, what);
        }
        st.hit("content only", false, e.observed && !e.roles, i, w, || format!("{x} changes which content counts, no role"));
        if honest {
            st.hit("honest", false, e.observed, i, w, || format!("{x} has an effect, every list the writers' rule's"));
        }
        st.hit(ks, false, e.applies && !e.observed, i, w, || format!("{x} changes which writes apply"));
    }
    st.hit("one reading", true, !one_reading_relabelled(w, rules, v, &rd), i, w, || "a relabelling reads otherwise".to_string());
    st.hit("self-taken", true, !rd.self_taken.is_empty(), i, w, || format!("commits {:?} lose their path's authority to their own drops", rd.self_taken));
    let unright = unright_flag_grants(w, &rd);
    st.hit("may-grant right", true, !unright.is_empty(), i, w, || format!("may-grant grants {unright:?} made with no right"));
    let unaudited = unaudited_flag_grants(w, v, &rd);
    st.hit("may-grant audited", true, !unaudited.is_empty(), i, w, || format!("may-grant grants {unaudited:?} stand past a lowering taking their need"));
    // reach: a key's grant written by a key and by a member, by may-grant, a key acting below
    // admin, and drops made by a lowering of a key's grant
    let n = |f: &dyn Fn(Id) -> bool| rd.applied.iter().filter(|&&j| f(j)).count() as u64;
    *st.checked.entry("reach: key grant by key").or_default() += n(&|j| w.key_write(j) && w.hops(j).is_empty());
    *st.checked.entry("reach: key grant by member").or_default() += n(&|j| w.key_write(j) && !w.hops(j).is_empty());
    *st.checked.entry("reach: key grant by flag").or_default() += n(&|j| w.key_write(j) && rd.by_flag.contains(&j));
    *st.checked.entry("reach: key below admin writes").or_default() += rd.valid.iter().filter(|&&j| is_key(w.key_hop(j).0) && w.key_hop(j).0 != own_key(w.key_hop(j).1) && before_in(w, &rd, w.key_hop(j), j) == Role::Write).count() as u64;
    let node_key = |j: Id| is_key(w.key_hop(j).0) && w.key_hop(j).0 != own_key(w.key_hop(j).1) && w.commits[j].signer != A;
    *st.checked.entry("reach: a node signed by a granted key").or_default() += n(&node_key) + rd.valid.iter().filter(|&&j| node_key(j)).count() as u64;
    *st.checked.entry("reach: through A").or_default() += n(&|j| w.commits[j].path == [A]) + rd.valid.iter().filter(|&&j| w.commits[j].path == [A]).count() as u64;
    *st.checked.entry("reach: key drops").or_default() += rd.dropped.iter().filter(|j| rd.dropper.get(j).is_some_and(|&d| w.sets(d).is_some_and(|e| is_key(e.0)))).count() as u64;
    let keys = unright_key_writes(w, &rd);
    st.hit("key right", true, !keys.is_empty(), i, w, || format!("key grants {keys:?} made with no right"));
    let kept = unaudited_key_commits(w, v, &rd);
    st.hit("key audited", true, !kept.is_empty(), i, w, || format!("(commit, lowering) {kept:?}: commits show past a lowering of their key's grant, unlisted"));
}

/// `t` less one commit at a time while `fails` holds of it (receipts follow the relabelling).
pub fn shrink_world(t: &Tiny, fails: &dyn Fn(&Tiny) -> bool) -> Tiny {
    let mut t = t.clone();
    'step: loop {
        for k in 0..t.w.commits.len() {
            let keep: Vec<Id> = (0..t.w.commits.len()).filter(|&j| j != k).collect();
            let (w2, map) = rebuild(&t.w, &keep);
            let m = |s: &Set| s.iter().filter_map(|i| map.get(i).copied()).collect::<Set>();
            let v2 = View { held: m(&t.v.held), leaves: t.v.leaves.clone() };
            let recv = keep.iter().map(|&j| t.recv[j].iter().filter_map(|i| map.get(i).copied()).collect()).collect();
            let t2 = Tiny { w: w2, v: v2, recv };
            if fails(&t2) {
                t = t2;
                continue 'step;
            }
        }
        return t;
    }
}

/// Small worlds `start..start + n`.
pub fn tiny_run_from(start: u64, n: u64, rules: &Rules, mode: TinyMode) -> TinyStats {
    crate::on_every_core(|th, threads, st: &mut TinyStats| {
        for i in (start + th as u64..start + n).step_by(threads) {
            tiny_check(i, &tiny_world(i, mode, rules), rules, st);
        }
    })
}

fn tiny_print(st: &TinyStats, rules: &Rules, mode: TinyMode) {
    println!("tiny {mode:?}: {} worlds, checks {:?}, noted {:?}, failing {:?}, most rounds {}", st.worlds, st.checked, st.noted, st.fails, st.most_rounds);
    for (k, (n, i, what)) in &st.first {
        let t = tiny_world(*i, mode, rules);
        let prop = *k;
        let fails = |t: &Tiny| {
            let mut s = TinyStats::default();
            tiny_check(*i, t, rules, &mut s);
            s.fails.contains_key(prop) || s.noted.contains_key(prop)
        };
        let t = shrink_world(&t, &fails);
        let mut s = TinyStats::default();
        tiny_check(*i, &t, rules, &mut s);
        let what = s.first.get(prop).map_or(what.clone(), |f| f.2.clone());
        let tag = if st.fails.contains_key(k) { "FAIL" } else { "NOTED" };
        println!("{tag} {k}: world {i} ({n} commits; shrunk to {}), received {:?}: {what}\n{}", t.w.commits.len(), t.recv, tiny_trace(&t.w));
    }
}

/// A small world's commits, one a line.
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
        let by = if c.key == own_key(c.signer) { String::new() } else { format!(" by {}", name(&c.key)) };
        // the thing written and the path, where it is not A by the direct grant
        let at = if c.on == A && c.path.is_empty() { String::new() } else { format!(" on {} via {:?}", name(&c.on), c.path.iter().map(name).collect::<Vec<_>>()) };
        if let Kind::Grant { holder, role, frontier, until, may_grant, finalize } = &c.kind {
            let what = if *finalize { "finalize".to_string() } else { format!("{role:?}{}{}", if *may_grant { " may grant" } else { "" }, until.map_or(String::new(), |u| format!(" until {u}"))) };
            let part = if w.parts(c.cid) > 1 { format!(" (commit {})", c.cid) } else { String::new() };
            s += &format!("  {i}: {}{by} ts {}{part}{at}: {} := {what} listing {:?}\n", name(&c.signer), c.ts, name(holder), frontier.values().flatten().collect::<Vec<_>>());
        } else if matches!(c.kind, Kind::Content) {
            s += &format!("  {i}: {}{by} ts {}{at}: content\n", name(&c.signer), c.ts);
        }
    }
    s
}

/// `-- N paths[-control]` (random worlds), `-- 0 paths-exh[-control]` (the small family),
/// `-- N paths-tiny[-flags|-detached][-honest[-writers]][-control]` (small worlds); random and small worlds from
/// index `from` on (`-- N paths --from K`). Returns the failing checks.
pub fn run(samples: u64, from: u64, mode: &str) -> u64 {
    // `-- N paths-purge[-variant]`: purge worlds (`purge_rules`; `paths-purge-any-path` and
    // `paths-purge-contains` are story controls, below)
    if let Some(rules) = purge_rules(mode) {
        let st = purge_run_from(from, samples, &rules);
        st.print(mode);
        return st.failures();
    }
    let Some(rules) = mode_rules(mode) else {
        eprintln!("unknown mode {mode}");
        return 1;
    };
    let mode = TinyMode::named(mode);
    let st = tiny_run_from(from, samples, &rules, mode);
    tiny_print(&st, &rules, mode);
    st.failures()
}
