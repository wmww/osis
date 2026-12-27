//! The timeline's reads across grants (spec/permissions.md §1-§2), over a hand-built held set:
//! lowered actors, audits, key actors, floors, what stands, the earliest `until`.

use osis_base::{Actor, Ak, ActorKeys, CommitId, CreationRecord, KEM_KEY_LEN, KeyActorId, Role, Tid, Time, Ts};
use osis_perm::{At, Frontier, Grant, GrantOp, Held, HeldSet, Point, RoleCommit, Timeline, WriteId};
use osis_perm::paths::{Delta, DeltaClass, Part, PartKind};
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
        if let Some((_, r)) = self.records.iter().find(|x| making(x.0) == *id) {
            let making = PartKind::Delta(Delta { aspect: Ak::new("actor.0").unwrap(), needs: Role::Admin, purge_author: 0, class: DeltaClass::RoleClass });
            // each made an actor at the start, as its mint admin was
            let (author, n) = r.mint_admin().map_or((r.tid(), 0), |a| (a, 1));
            let key = self.records[&author].key_actor().unwrap().id();
            let parts = vec![Part { on: r.tid(), path: vec![], direct: 0, kind: making }];
            return Some(Held { id: *id, ts: Ts::make(Time(0), n).unwrap(), author, key, parts, role: None, carriers: Vec::new() });
        }
        let c = self.commits.get(id)?;
        let close = |t: &Tid| Part { on: *t, path: c.path_to(t).to_vec(), direct: 0, kind: PartKind::Close };
        let parts = self.closes.get(id).into_iter().flatten().map(close).collect();
        Some(Held { id: c.id, ts: c.ts, author: c.author, key: c.key, parts, role: Some(c.clone()), carriers: Vec::new() })
    }
}

/// The commit that makes `t` an actor.
fn making(t: &Tid) -> CommitId {
    let mut b = [0xee; 32];
    b[..15].copy_from_slice(t.as_bytes());
    CommitId(b)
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
        tl.update(self, &self.commits.keys().copied().chain(self.records.keys().map(making)).collect(), &self.records.keys().copied().collect());
        tl
    }
}

fn op(target: Tid, actor: Tid, grant: Option<Grant>) -> GrantOp {
    GrantOp { target, actor: Actor::Thing(actor), grant, retain: false }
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
    w.write(1, 10, a, vec![GrantOp { target: t, actor: k.into(), grant: Some(timed), retain: false }, op(t, b, Some(Grant::new(Role::Read)))], false);
    let tl = w.timeline();
    let on = |ts| tl.roster(&t, At::now(ms(ts))).contains_key(&k.into());
    assert!(on(50) && !on(200), "past its until");
    assert!(tl.roster(&t, At::KEYS).contains_key(&k.into()), "still boxed until a write ends it");
    assert_eq!(tl.role(&k.into(), &t, At::now(ms(50))), Some(Role::Write));
    let (of_a, of_b) = (keys(1).id().into(), keys(2).id().into());
    assert_eq!((tl.role(&of_a, &a, At::END), tl.role(&of_a, &t, At::END)), (Some(Role::Admin), Some(Role::Admin)));
    assert_eq!(tl.role(&of_b, &t, At::END), Some(Role::Read), "at the least role of its path");
    assert_eq!(tl.roster(&a, At::END).keys().copied().collect::<Vec<_>>(), vec![of_a]);
    w.write(2, 20, b, vec![GrantOp { target: b, actor: of_b, grant: None, retain: false }], false);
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
    w.write_by(3, 30, (c, keys(3).id(), &[]), vec![GrantOp { target: t, actor: KeyActorId([7; 32]).into(), grant: Some(admin(Some(2))), retain: false }], false);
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

// spec/validity.md §1.1, §1.3: a write without a list takes a grant down only as a finalize or a self-removal; what
// may take one down makes its commit an end
#[test]
fn what_takes_a_grant_down() {
    let write = |r| Some(Grant::new(r));
    let timed = Grant { until: Some(Time(12)), ..Grant::new(Role::Read) };
    // who writes, of whom, what, with a list; whether it applies, and whether it is an end
    type Case = (&'static str, char, char, Option<Grant>, bool, [bool; 2]);
    let cases: [Case; 9] = [
        ("a removal", 'a', 'c', None, true, [true, true]),
        ("a lowering", 'a', 'c', write(Role::Read), true, [true, true]),
        ("a lowering with no list", 'a', 'c', write(Role::Read), false, [false, false]),
        ("a finalize", 'b', 'd', None, false, [true, true]),
        ("a finalize of a grant with no `until`", 'a', 'c', None, false, [false, true]),
        ("a self-removal", 'c', 'c', None, false, [true, true]),
        ("a self-lowering", 'c', 'c', write(Role::Read), false, [true, true]),
        ("a raise", 'a', 'c', write(Role::Admin), false, [true, false]),
        ("the same again", 'a', 'c', write(Role::Write), false, [true, false]),
    ];
    for (name, by, of, grant, list, want) in cases {
        let (mut w, a, b, c, t) = three();
        let d = w.keyed(4);
        let at = |x| match x { 'a' => a, 'b' => b, 'c' => c, _ => d };
        w.write(1, 10, a, vec![op(t, b, write(Role::Write)), op(t, c, write(Role::Write)), op(t, d, Some(timed))], false);
        let id = w.write(2, 20, at(by), vec![op(t, at(of), grant)], list);
        let tl = w.timeline();
        assert_eq!([tl.is_applied(&WriteId(id, 0)), tl.is_end(&id, &[])], want, "{name}");
    }
}

// spec/permissions.md §2.2: a removal retains as its header says; a finalize as the grant's `retain`, whatever its
// header says
#[test]
fn what_a_removal_retains() {
    let (mut w, a, b, c, t) = three();
    let (d, e) = (w.keyed(4), w.keyed(5));
    let timed = |retain| Some(Grant { until: Some(Time(12)), retain, ..Grant::new(Role::Read) });
    let read = Some(Grant::new(Role::Read));
    w.write(1, 10, a, vec![op(t, b, read), op(t, c, read), op(t, d, timed(true)), op(t, e, timed(false))], false);
    let says = |o: GrantOp, retain| GrantOp { retain, ..o };
    w.write(2, 20, a, vec![says(op(t, b, None), true), says(op(t, c, None), false)], true);
    w.write(3, 21, a, vec![says(op(t, d, None), false), says(op(t, e, None), true)], false);
    let ended = w.timeline().ended(&t, ms(30));
    assert_eq!([b, c, d, e].map(|x| ended[&x.into()].0), [true, false, true, false]);
}

// spec/validity.md §1.9: what a node takes and whom a thing reaches, where E's removal of B is held and stands. B, not
// having heard, made N an admin; what is signed through N, and all that names it, is taken in any order, and so is a grant
// by one with the may-grant flag of an actor granted before. Nothing a reader or a stranger makes is, a leave of a
// grant it never had or one raising its own among it (core/test/tla/keys/taken.py, `nested`).
#[test]
fn what_could_have_applied_is_taken() {
    let mut w = World::default();
    let [a, b, c, d, e, f, h, l, n, p, x, y, z] = std::array::from_fn(|i| w.keyed(i as u8 + 1));
    let m = w.minted(a, 99);
    let (admin, read) = (Some(Grant::new(Role::Admin)), Some(Grant::new(Role::Read)));
    let flag = Some(Grant { may_grant: true, ..Grant::new(Role::Read) });
    w.write(1, 10, a, [(b, admin), (e, admin), (h, admin), (c, read), (d, read), (l, read), (p, read), (f, flag)].map(|(x, g)| op(m, x, g)).into(), false);
    w.write(2, 20, e, vec![op(m, b, None)], true);
    let mut tl = w.timeline();
    let base: BTreeSet<CommitId> = w.commits.keys().copied().collect();
    let explicit = |w: &mut World, id, by, who, g: Option<Grant>| w.write(id, u64::from(id) * 10, by, vec![op(m, who, g)], g.is_none());
    let gg = explicit(&mut w, 3, b, n, admin);
    let nx = explicit(&mut w, 4, n, c, None);
    let pr = explicit(&mut w, 5, h, p, None);
    let fp = explicit(&mut w, 6, f, p, read);
    let rc = explicit(&mut w, 7, h, d, None);
    let bad = [explicit(&mut w, 8, l, x, read), w.write(9, 90, l, vec![op(m, l, admin)], false), explicit(&mut w, 10, l, y, read), w.write(11, 110, z, vec![op(m, z, None)], false)];
    let lacks = |tl: &Timeline, w: &World, id: &CommitId| tl.takes(&w.commit(id).unwrap(), &BTreeMap::new()).err();
    assert_eq!(lacks(&tl, &w, &nx), Some([(n.into(), m)].into()), "until B's grant comes");
    assert_eq!(lacks(&tl, &w, &bad[3]), Some([(z.into(), m)].into()), "a leave of what it never had");
    // each taken as it can be, the last first
    let mut held = base;
    while let Some(id) = w.commits.keys().rev().find(|c| !held.contains(c) && lacks(&tl, &w, c).is_none()).copied() {
        held.insert(id);
        let ch = tl.update(&w, &[id].into(), &BTreeSet::new());
        assert_eq!(ch.walk.could.contains(&(n.into(), m)), id == gg, "what wakes who waits for N");
    }
    assert!([gg, nx, pr, fp, rc].iter().all(|c| held.contains(c)) && !bad.iter().any(|c| held.contains(c)), "{held:?}");
    assert_eq!(tl.status(&WriteId(gg, 0)), Some(osis_perm::paths::Status::Unapplied));
    let reach: BTreeSet<Actor> = tl.ever_granted(&m).collect();
    assert!(reach.contains(&n.into()) && reach.contains(&b.into()) && !reach.contains(&x.into()) && !reach.contains(&y.into()));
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
