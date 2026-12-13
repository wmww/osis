//! The timeline's reads across grants (spec/permissions.md §1-§2), over a hand-built held set:
//! tenures, lowered holders, audits, key grants, the earliest `until`.

use osis_base::{CommitId, CreationRecord, Holder, Role, SignKey, Tid, Time, Ts};
use osis_perm::{At, Frontier, Grant, GrantOp, Held, HeldSet, Point, RoleCommit, Timeline};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A held set: records and role commits, each commit along the empty path.
#[derive(Default)]
struct World {
    records: BTreeMap<Tid, CreationRecord>,
    commits: BTreeMap<CommitId, Arc<RoleCommit>>,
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
        Some(Held { id: c.id, ts: c.ts, author: c.author, key: c.key, parts: Vec::new(), role: Some(c.clone()), carriers: Vec::new() })
    }
}

fn ms(n: u64) -> Ts {
    Ts::make(Time(n), 0).unwrap()
}

impl World {
    /// A thing rooted in key `n`.
    fn keyed(&mut self, n: u8) -> Tid {
        let r = CreationRecord::with_key(SignKey([n; 32]), [n; 32]);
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
        let key = self.records[&by].key().unwrap();
        let f = frontier.then(|| Arc::new(Frontier::new(self.commits.keys().copied())));
        let c = RoleCommit { id: CommitId([id; 32]), ts: ms(at), author: by, key, listed: Vec::new(), direct: 0, frontier: f, ops };
        self.commits.insert(c.id, Arc::new(c));
        CommitId([id; 32])
    }
    fn timeline(&self) -> Timeline {
        let mut tl = Timeline::default();
        tl.update(self, &self.commits.keys().copied().collect(), &self.records.keys().copied().collect());
        tl
    }
}

fn op(target: Tid, holder: Tid, grant: Option<Grant>) -> GrantOp {
    GrantOp { target, holder: Holder::Thing(holder), grant }
}

/// `a` (mint admin of `t`), `b` and `c`, each rooted in its own key.
fn three() -> (World, Tid, Tid, Tid, Tid) {
    let mut w = World::default();
    let (a, b, c) = (w.keyed(1), w.keyed(2), w.keyed(3));
    let t = w.minted(a, 9);
    (w, a, b, c, t)
}

// spec/permissions.md §2.2, spec/keys.md §16 Retain: a removal saying retain writes a value (`until` 0) but
// ends the grant: its holder stands no more, in every reading of tenure.
#[test]
fn a_removal_saying_retain_ends_standing() {
    let (mut w, a, b, _, t) = three();
    // `t` holds a grant too, so the holders' reading covers it
    let u = w.minted(a, 8);
    w.write(1, 10, a, vec![op(t, b, Some(Grant::new(Role::Read))), op(u, t, Some(Grant::new(Role::Read)))], false);
    let tl = w.timeline();
    assert!(tl.tenure_since(&t).contains_key(&b), "granted");
    w.write(2, 20, a, vec![op(t, b, Some(Grant::kept_end()))], true);
    let tl = w.timeline();
    assert_eq!(tl.tenure_since(&t).keys().collect::<Vec<_>>(), vec![&a], "tenure_since");
    assert!(!tl.tenure_since_all(None)[&t].contains_key(&b), "tenure_since_all");
    assert!(!tl.tenure_on_holders(None)[&t].contains_key(&b), "tenure_on_holders");
}

// `Timeline::lowered`: a holder whose grant gives a role below one an earlier write gave; not
// one raised, nor one at its first role.
#[test]
fn lowered_holders_are_below_their_top() {
    let (mut w, a, b, c, t) = three();
    w.write(1, 10, a, vec![op(t, b, Some(Grant::new(Role::Write))), op(t, c, Some(Grant::new(Role::Read)))], false);
    w.write(2, 20, a, vec![op(t, b, Some(Grant::new(Role::Read))), op(t, c, Some(Grant::new(Role::Write)))], true);
    w.write(3, 30, a, vec![op(t, c, Some(Grant::new(Role::Write)))], true);
    assert_eq!(w.timeline().lowered(&t, ms(40)), BTreeSet::from([b]));
}

// A past grant state reads a grant as it stood there, never as it stands now: raised later, it
// lets grant nothing before.
#[test]
fn a_grant_raised_later_lets_grant_nothing_before() {
    let (mut w, a, b, _, t) = three();
    w.write(1, 10, a, vec![op(t, b, Some(Grant::new(Role::Read)))], false);
    let raise = w.write(2, 20, a, vec![op(t, b, Some(Grant::new(Role::Admin)))], false);
    let tl = w.timeline();
    assert_eq!(tl.may_grant(&b, &t, At::END), Some(Role::Admin));
    assert_eq!(tl.may_grant(&b, &t, At::before(Point { ts: ms(20), node: a, commit: raise })), None);
}

// spec/validity.md §1.4: an explicit write audits only where it takes the grant down; admin
// lets grant without the may-grant flag.
#[test]
fn rewriting_admin_audits_nothing() {
    let (mut w, a, b, _, t) = three();
    w.write(1, 10, a, vec![op(t, b, Some(Grant::new(Role::Admin)))], false);
    let tl = w.timeline();
    let hb = Holder::Thing(b);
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
    assert!(!w.timeline().lowered_unaudited(&b, &t));
    w.write(2, 20, b, vec![op(t, b, Some(Grant::new(Role::Write)))], false);
    assert!(w.timeline().lowered_unaudited(&b, &t), "may-grant dropped");
}

// spec/permissions.md §2.4 Key grants: a key grant past its `until` is not listed at a later ts,
// and is at an earlier one or whatever its `until`.
#[test]
fn key_grants_past_their_until_are_left_out() {
    let (mut w, a, _, _, t) = three();
    let k = SignKey([7; 32]);
    w.write(1, 10, a, vec![GrantOp { target: t, holder: Holder::Key(k), grant: Some(Grant { until: Some(Time(100)), ..Grant::new(Role::Write) }) }], false);
    let tl = w.timeline();
    assert!(tl.key_grants(&t, Some(ms(50))).contains_key(&k));
    assert!(tl.key_grants(&t, None).contains_key(&k));
    assert!(!tl.key_grants(&t, Some(ms(200))).contains_key(&k), "past its until");
}

// `Timeline::roles_on_now`: the answer holds until the earliest `until` the walk followed.
#[test]
fn roles_now_hold_until_the_earliest_until() {
    let (mut w, a, b, c, t) = three();
    let until = |u| Grant { until: Some(Time(u)), ..Grant::new(Role::Read) };
    w.write(1, 10, a, vec![op(t, b, Some(until(300))), op(t, c, Some(until(200)))], false);
    let (roles, u) = w.timeline().roles_on_now(&t, ms(20));
    assert_eq!((roles.get(&b), roles.get(&c)), (Some(&Role::Read), Some(&Role::Read)));
    assert_eq!(u, Some(Time(200)));
}

// `Changed::add`: an update reads the sum of a reading's walks (a
// record's expiry, a trust change), each grant at its earliest history change and latest cut, as
// either walk alone would reach the deltas through it.
#[test]
fn changes_add_to_the_widest_reach() {
    use osis_perm::paths::{Changed, Key};
    let e = (Holder::Thing(Tid::from_bytes([1; 15])), Tid::from_bytes([2; 15]));
    let f = (Holder::Thing(Tid::from_bytes([3; 15])), Tid::from_bytes([2; 15]));
    let k = |n| Key::start(ms(n));
    let mut w = Changed { grants: [(e, k(5))].into(), cuts: [(e, k(5))].into(), ..Default::default() };
    w.add(Changed { grants: [(e, k(2)), (f, k(3))].into(), cuts: [(e, k(9)), (f, k(3))].into(), ..Default::default() });
    assert_eq!(w.grants, [(e, k(2)), (f, k(3))].into());
    assert_eq!(w.cuts, [(e, k(9)), (f, k(3))].into());
}
