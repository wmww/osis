//! The timeline's reads across grants (spec/permissions.md §1-§2), over a hand-built held set:
//! lowered actors, audits, key actors, floors, what stands, the earliest `until`.

use osis_base::{Actor, ActorKeys, CommitId, CreationRecord, KEM_KEY_LEN, KeyActorId, Role, Tid, Time, Ts};
use osis_perm::types::End;
use osis_perm::{At, Frontier, Grant, GrantOp, Held, HeldSet, Point, RoleCommit, Timeline, WriteId};
use osis_perm::paths::{Part, PartKind};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

fn keys(n: u8) -> ActorKeys {
    ActorKeys::new([n; 32], [n; KEM_KEY_LEN])
}

/// A held set: records and role commits, each commit along the empty path.
#[derive(Default)]
struct World {
    records: BTreeMap<Tid, CreationRecord>,
    commits: BTreeMap<CommitId, Arc<RoleCommit>>,
    /// Per commit, what it un-makes: a closing part on each, along its path.
    closes: BTreeMap<CommitId, Vec<Tid>>,
}

impl HeldSet for World {
    fn created(&self, t: &Tid) -> Option<CreationRecord> {
        self.records.get(t).cloned()
    }
    fn signed_as(&self, author: &Tid) -> Vec<CommitId> {
        self.commits.values().filter(|c| c.author == *author).map(|c| c.id).collect()
    }
    fn commit(&self, id: &CommitId) -> Option<Held> {
        let c = self.commits.get(id)?;
        let close = |t: &Tid| Part { on: *t, path: c.path_to(t).to_vec(), direct: 0, kind: PartKind::Close };
        let parts = self.closes.get(id).into_iter().flatten().map(close).collect();
        Some(Held { id: c.id, ts: c.ts, author: c.author, key: c.key, parts, role: Some(c.clone()), carriers: Vec::new() })
    }
}

fn ms(n: u64) -> Ts {
    Ts::make(Time(n), 0).unwrap()
}

impl World {
    /// A thing rooted in key `n`.
    fn keyed(&mut self, n: u8) -> Tid {
        let r = CreationRecord::with_key(keys(n), [n; 32]);
        let t = r.tid();
        self.records.insert(t, r);
        t
    }
    /// A thing minted by `admin`.
    fn minted(&mut self, admin: Tid, n: u8) -> Tid {
        let r = CreationRecord::with_admin(admin, [n; 32]);
        let t = r.tid();
        self.records.insert(t, r);
        t
    }
    /// Commit `id` at `at` ms signed as `by` (by its record's key), writing `ops`; `frontier`:
    /// every commit held so far (an explicit lowering's).
    fn write(&mut self, id: u8, at: u64, by: Tid, ops: Vec<GrantOp>, frontier: bool) -> CommitId {
        let key = self.records[&by].key_actor().unwrap().id();
        self.write_by(id, at, (by, key, &[]), ops, frontier)
    }
    /// `write` by key actor `key` along the things `path`.
    fn write_by(&mut self, id: u8, at: u64, (by, key, path): (Tid, KeyActorId, &[Tid]), ops: Vec<GrantOp>, frontier: bool) -> CommitId {
        let f = frontier.then(|| Arc::new(Frontier::new(self.commits.keys().copied())));
        let c = RoleCommit { id: CommitId([id; 32]), ts: ms(at), author: by, key, listed: path.to_vec(), direct: 0, frontier: f, ops };
        self.commits.insert(c.id, Arc::new(c));
        CommitId([id; 32])
    }
    fn timeline(&self) -> Timeline {
        let mut tl = Timeline::default();
        tl.update(self, &self.commits.keys().copied().collect(), &self.records.keys().copied().collect());
        tl
    }
}

fn op(target: Tid, actor: Tid, grant: Option<Grant>) -> GrantOp {
    GrantOp { target, actor: Actor::Thing(actor), grant, end: End::Named, retain: false }
}

/// `a` (mint admin of `t`), `b` and `c`, each rooted in its own key.
fn three() -> (World, Tid, Tid, Tid, Tid) {
    let mut w = World::default();
    let (a, b, c) = (w.keyed(1), w.keyed(2), w.keyed(3));
    let t = w.minted(a, 9);
    (w, a, b, c, t)
}

// `Timeline::lowered`: an actor whose grant gives a role below one an earlier write gave; not
// one raised, nor one at its first role.
#[test]
fn lowered_actors_are_below_their_top() {
    let (mut w, a, b, c, t) = three();
    w.write(1, 10, a, vec![op(t, b, Some(Grant::new(Role::Write))), op(t, c, Some(Grant::new(Role::Read)))], false);
    w.write(2, 20, a, vec![op(t, b, Some(Grant::new(Role::Read))), op(t, c, Some(Grant::new(Role::Write)))], true);
    w.write(3, 30, a, vec![op(t, c, Some(Grant::new(Role::Write)))], true);
    assert_eq!(w.timeline().lowered(&t, ms(40)), BTreeSet::from([b.into()]));
}

// A past grant state reads a grant as it stood there, never as it stands now: raised later, it
// lets grant nothing before.
#[test]
fn a_grant_raised_later_lets_grant_nothing_before() {
    let (mut w, a, b, _, t) = three();
    w.write(1, 10, a, vec![op(t, b, Some(Grant::new(Role::Read)))], false);
    let raise = w.write(2, 20, a, vec![op(t, b, Some(Grant::new(Role::Admin)))], false);
    let tl = w.timeline();
    assert_eq!(tl.may_grant(&b.into(), &t, At::END), Some(Role::Admin));
    assert_eq!(tl.may_grant(&b.into(), &t, At::before(Point { ts: ms(20), node: a, commit: raise })), None);
}

// spec/validity.md §1.4: an explicit write audits only where it takes the grant down; admin
// lets grant without the may-grant flag.
#[test]
fn rewriting_admin_audits_nothing() {
    let (mut w, a, b, _, t) = three();
    w.write(1, 10, a, vec![op(t, b, Some(Grant::new(Role::Admin)))], false);
    let tl = w.timeline();
    let hb = Actor::Thing(b);
    assert!(!tl.audits(&hb, &t, Some(Grant::new(Role::Admin)), ms(20)), "admin again");
    assert!(tl.audits(&hb, &t, Some(Grant { may_grant: true, ..Grant::new(Role::Write) }), ms(20)), "down to write");
}

// spec/validity.md §1.4: a self-removal dropping only the may-grant flag lowers what the
// grant lets grant: unaudited until an explicit write.
#[test]
fn dropping_may_grant_alone_is_lowered_unaudited() {
    let (mut w, a, b, _, t) = three();
    let mg = Grant { may_grant: true, ..Grant::new(Role::Write) };
    w.write(1, 10, a, vec![op(t, b, Some(mg))], false);
    assert!(!w.timeline().lowered_unaudited(&b.into(), &t));
    w.write(2, 20, b, vec![op(t, b, Some(Grant::new(Role::Write)))], false);
    assert!(w.timeline().lowered_unaudited(&b.into(), &t), "may-grant dropped");
}

// spec/permissions.md §1.1, §1.7: a key actor holds roles as a thing does, through things too, and is on
// the roster while its grant is alive; the one a thing is minted with holds admin from the start
#[test]
fn a_key_actor_holds_roles_like_any() {
    let (mut w, a, b, _, t) = three();
    let k = KeyActorId([7; 32]);
    let timed = Grant { until: Some(Time(100)), ..Grant::new(Role::Write) };
    w.write(1, 10, a, vec![GrantOp { target: t, actor: k.into(), grant: Some(timed), end: End::Named, retain: false }, op(t, b, Some(Grant::new(Role::Read)))], false);
    let tl = w.timeline();
    let on = |ts| tl.roster(&t, At::now(ms(ts))).contains_key(&k.into());
    assert!(on(50) && !on(200), "past its until");
    assert!(tl.roster(&t, At::KEYS).contains_key(&k.into()), "still boxed until a write ends it");
    assert_eq!(tl.role(&k.into(), &t, At::now(ms(50))), Some(Role::Write));
    let (of_a, of_b) = (keys(1).id().into(), keys(2).id().into());
    assert_eq!((tl.role(&of_a, &a, At::END), tl.role(&of_a, &t, At::END)), (Some(Role::Admin), Some(Role::Admin)));
    assert_eq!(tl.role(&of_b, &t, At::END), Some(Role::Read), "at the least role of its path");
    assert_eq!(tl.roster(&a, At::END).keys().copied().collect::<Vec<_>>(), vec![of_a]);
    w.write(2, 20, b, vec![GrantOp { target: b, actor: of_b, grant: None, end: End::Named, retain: false }], false);
    assert_eq!(w.timeline().role(&of_b, &t, At::END), None, "its own leave of the thing it was minted with");
}

// spec/keys.md §8: an actor's floor is its grant's, and at least that of whoever granted it, as that
// stood then
#[test]
fn a_grant_gives_no_more_history_than_its_author_has() {
    let (mut w, a, b, c, t) = three();
    let admin = |floor| Grant { floor, ..Grant::new(Role::Admin) };
    w.write(1, 10, a, vec![op(t, b, Some(admin(Some(5))))], false);
    let by_b = (b, keys(2).id(), &[][..]);
    w.write_by(2, 20, by_b, vec![op(t, c, Some(admin(None)))], false);
    w.write_by(3, 30, (c, keys(3).id(), &[]), vec![GrantOp { target: t, actor: KeyActorId([7; 32]).into(), grant: Some(admin(Some(2))), end: End::Named, retain: false }], false);
    let floors = |w: &World| [a, b, c].map(|x| w.timeline().floor(&x.into(), &t));
    assert_eq!(floors(&w), [0, 5, 5]);
    assert_eq!(w.timeline().floor(&KeyActorId([7; 32]).into(), &t), 5, "two grants on");
    // raised since by one who reads it all; what it granted before stays as it was
    w.write(4, 40, a, vec![op(t, b, Some(admin(None)))], false);
    assert_eq!(floors(&w), [0, 0, 5]);
    // granting oneself again moves nothing
    w.write_by(5, 50, (c, keys(3).id(), &[]), vec![op(t, c, Some(admin(None)))], false);
    assert_eq!(floors(&w), [0, 0, 5]);
}

// spec/commits.md §2 Basis: of two ends of one grant both stand, though the later applies nothing; one a
// lowering drops does not, nor one its author had no role to write
#[test]
fn what_stands() {
    let (mut w, a, b, c, t) = three();
    w.write(1, 10, a, vec![op(t, b, Some(Grant::new(Role::Admin))), op(t, c, Some(Grant::new(Role::Write)))], false);
    let leaves = w.write_by(2, 20, (c, keys(3).id(), &[]), vec![op(t, c, None)], false);
    // made elsewhere just before it was heard, so ordered first
    let removes = w.write(3, 15, a, vec![op(t, c, None)], true);
    let stands = |w: &World, id| w.timeline().stands(&id, &[]);
    assert!(w.timeline().is_applied(&WriteId(removes, 0)));
    assert!(!w.timeline().is_applied(&WriteId(leaves, 0)), "its grant gone before");
    assert!(stands(&w, leaves) && stands(&w, removes));
    // an admin's removal of another, and that admin removed by a list that leaves it out
    let (mut w, a, b, c, t) = three();
    w.write(1, 10, a, vec![op(t, b, Some(Grant::new(Role::Admin))), op(t, c, Some(Grant::new(Role::Write)))], false);
    let fallen = w.write_by(2, 20, (b, keys(2).id(), &[]), vec![op(t, c, None)], true);
    assert!(stands(&w, fallen));
    let id = w.write(3, 30, a, vec![op(t, b, None)], true);
    let cut = w.commits[&id].as_ref().clone();
    w.commits.insert(id, Arc::new(RoleCommit { frontier: Some(Arc::new(Frontier::new([CommitId([1; 32])]))), ..cut }));
    assert!(!stands(&w, fallen) && stands(&w, id));
    // by one that never held the role
    let forged = w.write_by(4, 40, (c, keys(3).id(), &[]), vec![op(t, a, None)], true);
    assert!(!stands(&w, forged));
}

// spec/commits.md §2 Basis: an end of what its actor never had stands, and a closing part where it applies
#[test]
fn ends_of_nothing_and_closes() {
    let (mut w, a, b, c, t) = three();
    let absent = w.write(1, 10, a, vec![op(t, b, None)], true);
    let closes = w.write(2, 20, a, vec![], false);
    w.closes.insert(closes, vec![t]);
    let not_its = w.write(3, 30, c, vec![], false);
    w.closes.insert(not_its, vec![t]);
    // the mint admin has its record grant, which no write gave
    let gone = w.write(4, 40, a, vec![op(t, a, None)], true);
    let tl = w.timeline();
    assert!(tl.stands(&absent, &[]) && tl.stands(&closes, &[0]) && tl.stands(&gone, &[]));
    assert!(!tl.stands(&not_its, &[0]));
}

/// `o` as a commit's header alone shows it: whom it ends, or nothing of one it does not name.
fn seen(o: &GrantOp) -> Option<GrantOp> {
    (o.end != End::No).then(|| GrantOp { grant: None, end: End::Withheld, ..o.clone() })
}

// spec/commits.md §2 Its ends are in its header: an unnamed write takes nobody down, by any kind, trusted or
// not, and neither does a lowering with no list, which a header alone reads as a finalize; what
// takes nobody down goes on unnamed.
#[test]
fn an_unnamed_write_takes_nobody_down() {
    let write = |r| Some(Grant::new(r));
    let unnamed = |o: GrantOp| GrantOp { end: End::No, ..o };
    // who writes, of whom, what, with a list; whether it applies named, and unnamed
    type Case = (&'static str, char, char, Option<Grant>, bool, [bool; 2]);
    let timed = Grant { until: Some(Time(12)), ..Grant::new(Role::Read) };
    let cases: [Case; 7] = [
        ("a removal", 'a', 'c', None, true, [true, false]),
        ("a lowering", 'a', 'c', write(Role::Read), true, [true, false]),
        ("a lowering with no list", 'a', 'c', write(Role::Read), false, [false, false]),
        ("a finalize", 'b', 'd', None, false, [true, false]),
        ("a self-removal", 'c', 'c', None, false, [true, false]),
        ("a raise", 'a', 'c', write(Role::Admin), false, [true, true]),
        ("the same again", 'a', 'c', write(Role::Write), false, [true, true]),
    ];
    for (name, by, of, grant, list, want) in cases {
        for (named, want) in [true, false].into_iter().zip(want) {
            let (mut w, a, b, c, t) = three();
            let d = w.keyed(4);
            let at = |x| match x { 'a' => a, 'b' => b, 'c' => c, _ => d };
            w.write(1, 10, a, vec![op(t, b, write(Role::Write)), op(t, c, write(Role::Write)), op(t, d, Some(timed))], false);
            let o = op(t, at(of), grant);
            let o = if named { o } else { unnamed(o) };
            let id = w.write(2, 20, at(by), vec![o.clone()], list);
            let on = WriteId(id, 0);
            let mut tl = w.timeline();
            assert_eq!(tl.is_applied(&on), want, "{name}, named {named}");
            let before = tl.edges_at(None).get(&at(of).into(), &t).copied();
            tl.set_trust(&[on].into());
            assert_eq!(tl.edges_at(None).get(&at(of).into(), &t).copied(), before, "{name}, named {named}, trusted");
            // its header alone never ends more than with its part, nor less
            let ops = seen(&o).into_iter().collect();
            let full = w.commits[&id].clone();
            w.commits.insert(id, Arc::new(RoleCommit { ops, ..(*full).clone() }));
            let ends = !matches!(name, "a raise" | "the same again");
            assert_eq!(w.timeline().is_applied(&on), named && ends && want, "{name}, its header alone");
        }
    }
}

// spec/commits.md §4 Undecided: what a grant gives is not known once an end of it is held without its part, a
// finalize's aside; nothing is erased on one
#[test]
fn what_a_withheld_part_leaves_unknown() {
    let (mut w, a, b, c, t) = three();
    let timed = Grant { until: Some(Time(12)), ..Grant::new(Role::Read) };
    w.write(1, 10, a, vec![op(t, b, Some(Grant::new(Role::Admin))), op(t, c, Some(timed))], false);
    let lowers = w.write(2, 20, a, vec![op(t, b, None)], true);
    let finalizes = w.write(3, 21, a, vec![op(t, c, None)], false);
    let on = |x: Tid| [(Actor::Thing(x), t)];
    assert!(!w.timeline().any_withheld(&on(b)));
    for id in [lowers, finalizes] {
        let c = w.commits[&id].clone();
        w.commits.insert(id, Arc::new(RoleCommit { ops: c.ops.iter().filter_map(seen).collect(), ..(*c).clone() }));
    }
    let tl = w.timeline();
    assert_eq!(tl.role(&b.into(), &t, At::now(ms(30))), None, "nothing known is nothing held");
    assert!(tl.any_withheld(&on(b)) && !tl.any_withheld(&on(c)));
    let ended = tl.ended(&t, ms(30));
    assert_eq!((ended[&b.into()].0, ended[&c.into()].0), (true, false), "whether it retains");
    // who may grant: an admin before it, nobody after
    let key = |at| osis_perm::paths::Key::start(ms(at));
    assert!(tl.lets_grant(&on(b), &key(15)) && !tl.lets_grant(&on(b), &key(25)) && !tl.lets_grant(&on(c), &key(11)));
    assert!(tl.lets_grant(&on(a), &key(25)), "by its record");
}

// spec/keys.md §13 Retain: a removal retains by its header's bit, its part a plain reset; a finalize by the grant's
// `retain`, whatever its header says. Who holds the headers alone, which mark no grant, reads them alike.
#[test]
fn what_an_end_retains_is_its_headers() {
    for whole in [true, false] {
        let (mut w, a, b, c, t) = three();
        let (d, e) = (w.keyed(4), w.keyed(5));
        let timed = |retain| Some(Grant { until: Some(Time(12)), retain, ..Grant::new(Role::Read) });
        let read = Some(Grant::new(Role::Read));
        w.write(1, 10, a, vec![op(t, b, read), op(t, c, read), op(t, d, timed(true)), op(t, e, timed(false))], false);
        let says = |o: GrantOp, retain| GrantOp { retain, end: if whole { End::Named } else { End::Gone }, ..o };
        w.write(2, 20, a, vec![says(op(t, b, None), true), says(op(t, c, None), false)], true);
        w.write(3, 21, a, vec![says(op(t, d, None), false), says(op(t, e, None), true)], false);
        let ended = w.timeline().ended(&t, ms(30));
        assert_eq!([b, c, d, e].map(|x| ended[&x.into()].0), [true, false, true, false], "whole {whole}");
    }
}

// `Timeline::roles_on_now`: the answer holds until the earliest `until` the walk followed.
#[test]
fn roles_now_hold_until_the_earliest_until() {
    let (mut w, a, b, c, t) = three();
    let until = |u| Grant { until: Some(Time(u)), ..Grant::new(Role::Read) };
    w.write(1, 10, a, vec![op(t, b, Some(until(300))), op(t, c, Some(until(200)))], false);
    let (roles, u) = w.timeline().roles_on_now(&t, ms(20));
    assert_eq!((roles.get(&b.into()), roles.get(&c.into())), (Some(&Role::Read), Some(&Role::Read)));
    assert_eq!(u, Some(Time(200)));
}

// `Changed::add`: an update reads the sum of a reading's walks (a
// record's expiry, a trust change), each grant at its earliest history change and latest cut, as
// either walk alone would reach the deltas through it.
#[test]
fn changes_add_to_the_widest_reach() {
    use osis_perm::paths::{Changed, Key};
    let e = (Actor::Thing(Tid::from_bytes([1; 15])), Tid::from_bytes([2; 15]));
    let f = (Actor::Thing(Tid::from_bytes([3; 15])), Tid::from_bytes([2; 15]));
    let k = |n| Key::start(ms(n));
    let mut w = Changed { grants: [(e, k(5))].into(), cuts: [(e, k(5))].into(), ..Default::default() };
    w.add(Changed { grants: [(e, k(2)), (f, k(3))].into(), cuts: [(e, k(9)), (f, k(3))].into(), ..Default::default() });
    assert_eq!(w.grants, [(e, k(2)), (f, k(3))].into());
    assert_eq!(w.cuts, [(e, k(9)), (f, k(3))].into());
}
