//! perm's held set (notes/architecture.md §2: the node implements `HeldSet`): applied role
//! commits by target and `created.0` records, indexed by commit and by holder, persistent (a mark is a clone,
//! `Held::restore`), and remembering which things' inputs changed since perm last looked
//! (`take_touched`), so the timelines re-partition only around them. The timelines over it are
//! persistent too: a rollback puts back both (`Timelines::restore`).
//!
//! Reads and changes are stamped for memos (`memo::Stamps`): a record by its thing
//! (`created`), everything else per key of each map. `Timelines` holds perm's timelines over
//! it, its reads stamped by what they can see (`Read`).

use super::maps::Indexed;
use osis_base::memo::Stamps;
use imbl::{OrdMap, OrdSet};
use osis_base::{CommitId, CreationRecord, Holder, RecordLink, Role, Tid};
use osis_perm::{Point, RoleCommit};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Held {
    /// (Target, commit) -> each grant commit with a write on the target.
    commits: OrdMap<(Tid, CommitId), Arc<RoleCommit>>,
    created: OrdMap<Tid, CreationRecord>,
    /// Holder -> things it is named on (grant writes, a creation record naming its mint admin), with counts.
    holders: OrdMap<Tid, OrdMap<Tid, usize>>,
    /// Holder -> things a grant write names it on, with counts (`holders` less the record
    /// namings): `granted_on`.
    granted: OrdMap<Tid, OrdMap<Tid, usize>>,
    /// Thing -> holders named on it (the same pairs as `holders`).
    named: OrdMap<Tid, OrdSet<Tid>>,
    /// Thing -> holder (a thing or a key) -> the points of the commits writing that grant (grants and removals), with
    /// counts: what a part's path wait reads (`validity::unreached`).
    writes: OrdMap<Tid, OrdMap<Holder, OrdMap<Point, usize>>>,
    /// Mint admin -> the things whose creation record names it: the record chain's
    /// links down (spec/permissions.md §1.3 Mint admin).
    mint_admin_of: OrdMap<Tid, OrdSet<Tid>>,
    /// Mint admin -> the things whose record names it that are no leaf (`branches_of`).
    branching: OrdMap<Tid, OrdSet<Tid>>,
    /// Commit -> its grant commit held here.
    ids: OrdMap<CommitId, Arc<RoleCommit>>,
    /// The things the running transaction touched (`touched`): moved again by a rollback
    /// (`restore`).
    tx_things: OrdSet<Tid>,
    /// Its count of changes (`Indexed::writes`).
    changes: u64,
    /// What the walk has to take up since it last did (`take_touched`).
    touched: BTreeSet<Tid>,
    /// Commits whose reading by the walk (`validity::reading`) may have changed since
    /// `take_touched_commits`.
    touched_commits: BTreeSet<CommitId>,
    /// Things whose creation record `create` added since `take_records`.
    records: Vec<Tid>,
    /// Stamps `created`, per thing.
    records_read: HeldStamps,
    /// Stamps everything else, per key of each map (`Row`).
    rest: HeldStamps,
    /// Stamps each (holder, thing) pair of `holders` as it comes or goes (`pairs_feed`).
    pairs: HeldStamps,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}", self.commits, self.created, self.holders, self.granted, self.named, self.writes, self.mint_admin_of, self.branching, self.ids)
    }
}

/// `Held`'s stamps, put back by value with it (`Stamps::restored`).
#[derive(Clone, Debug)]
struct HeldStamps(Stamps);

impl Default for HeldStamps {
    #[track_caller]
    fn default() -> HeldStamps {
        HeldStamps(Stamps::default().restored())
    }
}

impl std::ops::Deref for HeldStamps {
    type Target = Stamps;
    fn deref(&self) -> &Stamps {
        &self.0
    }
}

/// A key of `Held`'s maps, as `Held::rest` stamps it.
#[derive(Hash)]
enum Row<'a> {
    /// The holders named on anything (`holders`): moved as one comes or goes.
    Holders,
    Commits(&'a Tid),
    Holder(&'a Tid),
    Granted(&'a Tid),
    Named(&'a Tid),
    Writes(&'a Tid),
    MintAdminOf(&'a Tid),
    Branching(&'a Tid),
    Id(&'a CommitId),
}

/// The grants of things a role commit writes, as (holder, target): key grants name no holder of
/// a role (spec/permissions.md §1.7 Effective role).
fn named(c: &RoleCommit) -> Vec<(Tid, Tid)> {
    c.ops.iter().filter_map(|o| Some((o.holder.thing()?, o.target))).collect()
}

impl Held {
    /// The record of `t`.
    pub fn created(&self, t: &Tid) -> Option<&CreationRecord> {
        self.records_read.read(t);
        self.created.get(t)
    }
    /// Every thing whose record is held.
    pub fn things(&self) -> impl Iterator<Item = &Tid> {
        self.records_read.read_all();
        self.created.keys()
    }
    /// The held things whose record names `t` as mint admin (one link down the record
    /// chain).
    pub fn mint_admin_of(&self, t: &Tid) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::MintAdminOf(t));
        self.mint_admin_of.get(t).into_iter().flatten()
    }
    /// The things whose record names `t` as mint admin that are no leaf: a leaf holds no grant
    /// write naming it (`granted_on`), names no mint admin, is minted with no key and holds no
    /// grant write naming a thing other than its mint admin (so it is no sharing point, by any
    /// validity). A leaf reaches nothing and is reached only through its mint admin, which holds
    /// admin there: what reaches only sharing points needs no leaf (`reach_branching`).
    pub fn branches_of(&self, t: &Tid) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::Branching(t));
        self.branching.get(t).into_iter().flatten()
    }

    /// `reach` over the things that are no leaf (`branches_of`): O(those reached), however many
    /// leaves are minted below them.
    pub fn reach_branching(&self, from: &BTreeSet<Tid>) -> BTreeSet<Tid> {
        walk(from, |t, s| s.extend(self.branches_of(t).chain(self.granted_on(t))))
    }

    /// The things named as a holder on some thing (grant writes, a creation record naming its
    /// mint admin).
    pub fn holders(&self) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::Holders);
        self.holders.keys()
    }
    /// Role commits with a write on `t`, of any validity.
    pub fn commits_on(&self, t: &Tid) -> impl DoubleEndedIterator<Item = &Arc<RoleCommit>> {
        self.rest.read(&Row::Commits(t));
        self.commits.range((*t, CommitId([0; 32]))..=(*t, CommitId([0xff; 32]))).map(|(_, c)| c)
    }
    /// Whether a grant commit with a write on `t` is held (unstamped).
    fn commits_on_any(&self, t: &Tid) -> bool {
        self.commits.range((*t, CommitId([0; 32]))..=(*t, CommitId([0xff; 32]))).next().is_some()
    }
    /// Things `holder` is named on as a holder (grant writes, a creation record naming its mint admin).
    pub fn named_on(&self, holder: &Tid) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::Holder(holder));
        self.holders.get(holder).into_iter().flat_map(|m| m.keys())
    }

    /// Things a grant write names `holder` on (`named_on` less its mint admin namings): O(those),
    /// however many things name it as mint admin.
    pub fn granted_on(&self, holder: &Tid) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::Granted(holder));
        self.granted.get(holder).into_iter().flat_map(|m| m.keys())
    }

    /// A cursor over the things whose record is held from now on (`created`).
    pub(crate) fn records_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.records_read.feed()
    }

    /// A cursor over the things whose record goes from now on.
    pub(crate) fn records_removals(&self) -> osis_base::memo::Removals<Tid> {
        self.records_read.removals()
    }

    /// A reader's cursor over the (holder, thing) pairs a naming is added to from now on: one
    /// named and then undone is given too.
    pub fn pairs_feed(&self) -> osis_base::memo::Feed<(Tid, Tid)> {
        self.pairs.feed()
    }

    /// Holders named on `thing` (grant writes, a creation record naming its mint admin).
    pub fn holders_of(&self, thing: &Tid) -> impl Iterator<Item = &Tid> {
        self.rest.read(&Row::Named(thing));
        self.named.get(thing).into_iter().flatten()
    }

    /// The points of the commits with a grant write (a grant or a removal, of any validity) on
    /// `holder`'s grant on `thing`, ascending, those after `after` alone where given.
    pub fn writes_on(&self, holder: Holder, thing: &Tid, after: Option<&Point>) -> impl Iterator<Item = &Point> {
        use std::ops::Bound::{Excluded, Unbounded};
        self.rest.read(&Row::Writes(thing));
        let from = after.map_or(Unbounded, Excluded);
        self.writes.get(thing).and_then(|m| m.get(&holder)).into_iter().flat_map(move |m| m.range::<_, Point>((from, Unbounded)).map(|(p, _)| p))
    }

    /// `from` and everything authority flows to from them: what they own, the things they are
    /// named on as holders, transitively (spec/permissions.md §1.7 Effective role: paths climb record links and
    /// role grants). A change of authority at `from` changes it only there.
    pub fn reach(&self, from: &BTreeSet<Tid>) -> BTreeSet<Tid> {
        walk(from, |t, s| s.extend(self.mint_admin_of(t).chain(self.named_on(t))))
    }

    /// `from` and everything authority comes to them from: their mint admins and the
    /// holders named on them, transitively (the search `reach` answers forward). A changed grant
    /// to holder `z` changes the roles only of `upstream({z})`.
    pub fn upstream(&self, from: &BTreeSet<Tid>) -> BTreeSet<Tid> {
        walk(from, |t, s| s.extend(self.created(t).and_then(CreationRecord::mint_admin).into_iter().chain(self.holders_of(t).copied())))
    }

    /// `from` and everything below them by record links: the things whose record chains hold
    /// them.
    pub fn below(&self, from: &BTreeSet<Tid>) -> BTreeSet<Tid> {
        walk(from, |t, s| s.extend(self.mint_admin_of(t)))
    }

    /// Who named whom on `t` with `role` or above, as (author, holder), of any validity and whatever
    /// followed, by grant writes.
    fn named_with(&self, t: &Tid, role: Role) -> impl Iterator<Item = (Tid, Tid)> {
        self.commits_on(t).flat_map(move |r| r.ops.iter().filter(move |o| o.target == *t && o.grant.as_ref().is_some_and(|e| e.role >= role)).filter_map(|o| Some((r.author, o.holder.thing()?))))
    }

    /// `t`'s possible admins (spec/commits.md §4): the least set holding `t` and, with each member, its
    /// mint admin and any holder named with admin on it by a grant write a member signed; of any validity and whatever followed. So a forger is in it only if a
    /// member named it, and held inputs only grow, so it does, whatever the order: use it where
    /// "could this author ever have been admin" must not depend on arrival (a timeline read does).
    /// A member need not hold admin on the thing it signs for: it could as well have named the holder
    /// on `t`. Linear in the role writes on its members.
    pub fn ever_admins(&self, t: &Tid) -> BTreeSet<Tid> {
        let mut set = BTreeSet::from([*t]);
        let mut todo = vec![*t];
        // holders named by an author not (yet) in the set
        let mut waiting: BTreeMap<Tid, Vec<Tid>> = BTreeMap::new();
        while let Some(c) = todo.pop() {
            let mut named = waiting.remove(&c).unwrap_or_default();
            if let Some(RecordLink::Admin(x)) = self.created(&c).map(CreationRecord::record_link) {
                named.push(x);
            }
            for (by, h) in self.named_with(&c, Role::Admin) {
                if set.contains(&by) { named.push(h) } else { waiting.entry(by).or_default().push(h) }
            }
            for h in named {
                if set.insert(h) {
                    todo.push(h);
                }
            }
        }
        set
    }

    /// `t`'s possible writers: the least set holding the possible admins of `t` and of each member,
    /// and any holder named with write or above on `t` or a member by one of that thing's possible
    /// admins, of any validity (a member's writers reach `t` through it). Monotone as `ever_admins`
    /// is, so a forger is in it only if a possible admin named it.
    pub fn ever_writers(&self, t: &Tid) -> BTreeSet<Tid> {
        let (mut set, mut todo, mut seen) = (BTreeSet::new(), vec![*t], BTreeSet::from([*t]));
        while let Some(c) = todo.pop() {
            let admins = self.ever_admins(&c);
            for (by, h) in self.named_with(&c, Role::Write) {
                if admins.contains(&by) {
                    set.insert(h);
                    if seen.insert(h) {
                        todo.push(h);
                    }
                }
            }
            for a in admins {
                set.insert(a);
                if seen.insert(a) {
                    todo.push(a);
                }
            }
        }
        set
    }

    fn set_created(&mut self, t: Tid, r: Option<CreationRecord>) -> Option<CreationRecord> {
        self.changes += 1;
        match r.is_some() {
            true => self.records_read.wrote_added(&t, true, !self.created.contains_key(&t)),
            false if self.created.contains_key(&t) => self.records_read.wrote_removed(&t),
            false => {}
        }
        let old = match r {
            Some(r) => {
                if let Some(up) = r.mint_admin() {
                    self.mint_admin_of.entry(up).or_default().insert(t);
                    self.rest.wrote(&Row::MintAdminOf(&up), true);
                }
                self.created.insert(t, r)
            }
            None => self.created.remove(&t),
        };
        let same = matches!((&old, self.created.get(&t)), (Some(o), Some(n)) if o == n);
        if let Some(up) = old.as_ref().and_then(|o| o.mint_admin())
            && self.created.get(&t).is_none_or(|n| n.mint_admin() != Some(up))
            && let Some(s) = self.mint_admin_of.get_mut(&up)
        {
            s.remove(&t);
            if s.is_empty() {
                self.mint_admin_of.remove(&up);
            }
            self.rest.wrote(&Row::MintAdminOf(&up), self.mint_admin_of.contains_key(&up));
            if let Some(b) = self.branching.get_mut(&up)
                && b.remove(&t).is_some()
            {
                if b.is_empty() {
                    self.branching.remove(&up);
                }
                self.rest.wrote(&Row::Branching(&up), self.branching.contains_key(&up));
            }
            self.rebranch(up);
        }
        self.rebranch(t);
        if let Some(up) = self.created.get(&t).and_then(CreationRecord::mint_admin) {
            self.rebranch(up);
        }
        if same {
            // the same record: nothing perm reads changed
            return old;
        }
        // a thing's mint admin is named on it by its record (spec/permissions.md §1.3 Mint admin)
        let minted_by = |r: Option<&CreationRecord>| r.and_then(CreationRecord::mint_admin).map(|a| (a, t)).into_iter().collect::<Vec<_>>();
        let (was, now) = (minted_by(old.as_ref()), minted_by(self.created.get(&t)));
        if was != now {
            self.count(was, false, false);
            self.count(now, true, false);
        }
        self.touched.insert(t);
        old
    }

    /// Adds or takes one naming of each pair, by a grant write where `grant` (else a record).
    fn count(&mut self, pairs: Vec<(Tid, Tid)>, add: bool, grant: bool) {
        for (m, t) in pairs {
            if grant {
                let g = self.granted.entry(m).or_default();
                let n = g.entry(t).or_default();
                if add {
                    *n += 1;
                } else {
                    *n = n.saturating_sub(1);
                    if *n == 0 {
                        g.remove(&t);
                    }
                }
                if g.is_empty() {
                    self.granted.remove(&m);
                }
                self.rest.wrote(&Row::Granted(&m), self.granted.contains_key(&m));
                self.rebranch(m);
            }
            if !self.holders.contains_key(&m) {
                self.rest.wrote(&Row::Holders, true);
            }
            let e = self.holders.entry(m).or_default();
            let n = e.entry(t).or_default();
            if add {
                *n += 1;
                // every naming added feeds the pair, not only its first
                self.pairs.wrote_added(&(m, t), true, true);
                self.named.entry(t).or_default().insert(m);
            } else {
                *n = n.saturating_sub(1);
                // stamped at every naming taken, as at every one added; a pair's last naming
                // taken is a removal, which a rollback's undo logs again (`Stamps::restored`)
                if *n > 0 {
                    self.pairs.wrote(&(m, t), true);
                } else {
                    self.pairs.wrote_removed(&(m, t));
                }
                if *n == 0 {
                    e.remove(&t);
                    if let Some(x) = self.named.get_mut(&t) {
                        x.remove(&m);
                        if x.is_empty() {
                            self.named.remove(&t);
                        }
                    }
                }
            }
            if e.is_empty() {
                self.holders.remove(&m);
                self.rest.wrote(&Row::Holders, true);
            }
            self.rest.wrote(&Row::Holder(&m), self.holders.contains_key(&m));
            self.rest.wrote(&Row::Named(&t), self.named.contains_key(&t));
        }
    }

    fn count_writes(&mut self, c: &RoleCommit, add: bool) {
        for o in &c.ops {
            let holder = o.holder;
            let on = self.writes.entry(o.target).or_default();
            let by = on.entry(holder).or_default();
            let n = by.entry(c.point()).or_default();
            if add {
                *n += 1;
            } else {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    by.remove(&c.point());
                }
            }
            if by.is_empty() {
                on.remove(&holder);
            }
            if on.is_empty() {
                self.writes.remove(&o.target);
            }
            self.rest.wrote(&Row::Writes(&o.target), self.writes.contains_key(&o.target));
            self.rebranch(o.target);
        }
    }

    /// Lists `t` in `branching` under its mint admin where it is no leaf (`branches_of`), and
    /// nowhere otherwise: called on each change of what that reads.
    fn rebranch(&mut self, t: Tid) {
        let Some(up) = self.created.get(&t).and_then(CreationRecord::mint_admin) else { return };
        let keyed = self.created.get(&t).is_some_and(|r| r.key().is_some());
        let shares = self.writes.get(&t).is_some_and(|w| w.keys().any(|h| h.thing().is_some_and(|h| h != up)));
        let branch = keyed || shares || self.granted.contains_key(&t) || self.mint_admin_of.contains_key(&t);
        let s = self.branching.entry(up).or_default();
        let moved = if branch { s.insert(t).is_none() } else { s.remove(&t).is_some() };
        if s.is_empty() {
            self.branching.remove(&up);
        }
        if moved {
            self.rest.wrote(&Row::Branching(&up), self.branching.contains_key(&up));
        }
    }

    fn put_commit(&mut self, c: Arc<RoleCommit>) {
        self.changes += 1;
        let targets: BTreeSet<Tid> = c.ops.iter().map(|o| o.target).collect();
        for t in &targets {
            self.commits.insert((*t, c.id), c.clone());
            self.rest.wrote(&Row::Commits(t), true);
        }
        self.touched.extend(targets);
        self.touched.insert(c.author);
        self.count(named(&c), true, true);
        self.count_writes(&c, true);
        self.rest.wrote(&Row::Id(&c.id), true);
        self.touched_commits.insert(c.id);
        self.ids.insert(c.id, c);
    }

    /// Takes out the commit with this ID (exactly this Arc).
    fn take(&mut self, id: &CommitId) -> Option<Arc<RoleCommit>> {
        self.changes += 1;
        let c = self.ids.remove(id)?;
        self.touched_commits.insert(*id);
        self.rest.wrote(&Row::Id(id), false);
        for o in &c.ops {
            self.commits.remove(&(o.target, *id));
            self.rest.wrote(&Row::Commits(&o.target), self.commits_on_any(&o.target));
            self.touched.insert(o.target);
        }
        self.count(named(&c), false, true);
        self.count_writes(&c, false);
        Some(c)
    }

    /// Adds a creation record under its tid.
    pub fn create(&mut self, record: CreationRecord) {
        let t = record.tid();
        self.records.push(t);
        self.set_created(t, Some(record));
    }

    /// Forgets a thing's record (`retention::destroy`: the thing was destroyed).
    pub fn forget_record(&mut self, t: &Tid) {
        self.set_created(*t, None);
    }

    pub fn add_commit(&mut self, c: RoleCommit) {
        // an ID is held once: a re-derived commit replaces the earlier
        self.take(&c.id);
        self.put_commit(Arc::new(c));
    }

    /// The grant commit held under this ID: what the timeline reads.
    pub fn held_commit(&self, id: &CommitId) -> Option<Arc<RoleCommit>> {
        self.rest.read(&Row::Id(id));
        self.ids.get(id).cloned()
    }

    /// The grant commit held under this ID.
    pub fn grant_commit(&self, id: &CommitId) -> Option<&RoleCommit> {
        self.rest.read(&Row::Id(id));
        self.ids.get(id).map(|c| &**c)
    }

    /// Drops the grant writes of the commit with this ID: a commit applying none
    /// (`validity::add_role_commit`), or one no longer held. Invariant: perm reads only held
    /// commits (`apply::unindex`), so its held set is a function of the held commits, as an open
    /// finds it.
    pub fn remove(&mut self, id: &CommitId) {
        self.take(id);
    }

    /// Things whose creation record was added since the last call.
    /// `t`'s record counts as arrived again: its destruction fell, and what awaited it is judged again.
    pub fn record_back(&mut self, t: Tid) {
        self.records.push(t);
    }

    pub fn take_records(&mut self) -> Vec<Tid> {
        std::mem::take(&mut self.records)
    }

    /// What `take_records` would give now (a trial switch putting it back: `requeue`).
    pub(crate) fn queues(&self) -> Vec<Tid> {
        self.records.clone()
    }

    /// `queues` given back, beside what came since.
    pub(crate) fn requeue(&mut self, records: Vec<Tid>) {
        for t in records {
            if !self.records.contains(&t) {
                self.records.push(t);
            }
        }
    }


    /// Things whose held inputs changed since the last call.
    pub fn take_touched(&mut self) -> BTreeSet<Tid> {
        let t = std::mem::take(&mut self.touched);
        self.tx_things.extend(t.iter().copied());
        t
    }

    /// Notes that the walk's reading of commit `id` may have changed (it was indexed or
    /// unindexed, or an input of `validity::reading` moved).
    pub fn touch_commit(&mut self, id: CommitId) {
        self.changes += 1;
        self.touched_commits.insert(id);
    }

    /// Whether a change of the held set waits for the timeline.
    pub fn is_touched(&self) -> bool {
        !self.touched.is_empty() || !self.touched_commits.is_empty()
    }

    /// The commits touched since the last call (`touch_commit`, a grant commit added or
    /// removed).
    pub fn take_touched_commits(&mut self) -> BTreeSet<CommitId> {
        std::mem::take(&mut self.touched_commits)
    }

}

impl Held {
    /// Puts back the held set of `old` (a clone taken at a mark, `Core::rollback_to`, where the
    /// walk was up to it), keeping the queue others take from (`take_records`)
    /// as they are. The timelines are put back beside it (`Timelines::restore`).
    pub(crate) fn restore(&mut self, old: Held) {
        let things: Vec<Tid> = self.tx_things.iter().chain(&self.touched).copied().collect();
        let (records, tx_things) = (std::mem::take(&mut self.records), std::mem::take(&mut self.tx_things));
        *self = old;
        (self.records, self.tx_things) = (records, tx_things);
        self.tx_things.extend(things);
    }
}

impl Indexed for Held {
    fn commit(&mut self) {
        self.tx_things = OrdSet::new();
    }
    fn writes(&self) -> u64 {
        self.changes
    }
}

impl Held {
    /// Things with a held grant write or record.
    pub fn all_things(&self) -> Vec<Tid> {
        self.rest.read_all();
        self.records_read.read_all();
        let mut s: BTreeSet<Tid> = self.commits.keys().map(|k| k.0).collect();
        s.extend(self.created.keys().copied());
        s.into_iter().collect()
    }
    /// The grant commits on `thing`.
    pub fn grant_commits(&self, thing: &Tid) -> Vec<Arc<RoleCommit>> {
        self.rest.read(&Row::Commits(thing));
        self.commits_on(thing).cloned().collect()
    }
}

/// perm's timeline over the held set (`Core::timelines`), its reads stamped at the grain each
/// sees (`Read`): the whole of it (`get`), what is written on a thing's grants (`on`), the roles
/// on a thing (`roles_on`, `role`), each moved only by what it can see; and the keyless
/// grants over it (`keyless`), kept up to date at each update. Persistent: a rollback puts back
/// a mark's (`mark`, `restore`).
#[derive(Clone, Default)]
pub struct Timelines {
    of: osis_perm::Timeline,
    /// Its count of changes: equal at a mark and now, nothing changed between.
    changes: u64,
    stamps: TlStamps,
    /// The keyless grants (target, holder) (`rotation::members::keyless_in`, spec/keys.md
    /// §2 Key access).
    keyless: Arc<BTreeSet<(Tid, Tid)>>,
    /// The ways into a thing (`osis_perm::Timeline::ways_now`) searched since a grant or record
    /// into what they reach changed.
    ways: Now<(Tid, osis_perm::Need), Arc<osis_perm::graph::Ways>>,
    /// Every holder's role on a thing on the current grants (`osis_perm::Timeline::roles_on_now`)
    /// walked since a grant or record into what it reaches changed.
    roles: Now<Tid, Arc<BTreeMap<Tid, Role>>>,
    /// The held commits with deltas in the walk, each with the hops they are stated through and
    /// its receipt (`stated_to`).
    stated_by: OrdMap<CommitId, Arc<BTreeSet<Stated>>>,
    /// Per hop and receipt, the commits of `stated_by` there.
    stated_at: OrdMap<Stated, u32>,
    /// Per grant, the places of its history stamped present (`history_to`): each `ts` a change
    /// stamped where an applied write held it, kept until one no longer does (`placed`).
    placed: OrdSet<Placed>,
}

/// A grant (holder, target) and a place (`ts`) of its history (`Timelines::placed`).
type Placed = ((Holder, Tid), u64);

/// A hop (holder, target) and a receipt (wall-clock ms) a held delta is stated through
/// (`Timelines::stated_to`).
type Stated = ((Holder, Tid), u64);

/// A point `Timelines::restore` puts the timeline back to.
pub(crate) struct TlMark {
    of: osis_perm::Timeline,
    keyless: Arc<BTreeSet<(Tid, Tid)>>,
    stated_by: OrdMap<CommitId, Arc<BTreeSet<Stated>>>,
    stated_at: OrdMap<Stated, u32>,
    placed: OrdSet<Placed>,
    changes: u64,
}

/// A cache of reads of the current grants: each answer with the ts it was read at and the
/// `until` it holds before, so it answers any ts between; dropped where a grant or record into
/// a thing it reached changes (`moved`).
struct Now<K, V>(std::sync::Mutex<BTreeMap<K, ReadAt<V>>>);
/// An answer, the ts it was read at, and the `until` it holds before.
type ReadAt<V> = (V, osis_base::Ts, Option<osis_base::Time>);

impl<K, V> Default for Now<K, V> {
    fn default() -> Self {
        Now(std::sync::Mutex::new(BTreeMap::new()))
    }
}

impl<K: Clone, V: Clone> Clone for Now<K, V> {
    fn clone(&self) -> Self {
        Now(std::sync::Mutex::new(self.0.lock().map(|m| m.clone()).unwrap_or_default()))
    }
}

impl<K: Ord, V: Clone> Now<K, V> {
    fn clear(&mut self) {
        *self = Now::default();
    }
    /// Keeps the answers `keep` says still hold.
    fn retain(&mut self, keep: impl Fn(&K, &V) -> bool) {
        if let Ok(m) = self.0.get_mut() {
            m.retain(|k, e| keep(k, &e.0));
        }
    }
    /// The answer for `k` at `ts`, read by `read` (the answer and its `until`) unless one held
    /// answers it.
    fn at(&self, k: K, ts: osis_base::Ts, read: impl FnOnce() -> (V, Option<osis_base::Time>)) -> (V, Option<osis_base::Time>) {
        let held = |e: &&ReadAt<V>| e.1 <= ts && e.2.is_none_or(|u| ts.wall_ms() < u);
        if let Some((v, _, until)) = self.0.lock().ok().and_then(|m| m.get(&k).filter(held).cloned()) {
            return (v, until);
        }
        let (v, until) = read();
        if let Ok(mut m) = self.0.lock() {
            m.insert(k, (v.clone(), ts, until));
        }
        (v, until)
    }
}

/// `Timelines`' stamps, a table per kind of read (`Read`), each named for it (`Effects` causes); put back by value (`Stamps::restored`) with the timeline (`Timelines::restore`).
#[derive(Clone)]
struct TlStamps {
    whole: Stamps,
    into: Stamps,
    held: Stamps,
    things: Stamps,
    known: Stamps,
    keyless: Stamps,
    closed: Stamps,
    verdicts: Stamps,
    /// Each grant's history by key `ts` (`Timelines::history_to`), ordered range stamps.
    history: Stamps,
    /// The held deltas stated through each hop by receipt (`Timelines::stated_to`), ordered
    /// range stamps.
    stated: Stamps,
}

impl Default for TlStamps {
    fn default() -> Self {
        TlStamps {
            whole: Stamps::named("timelines: whole").restored(),
            into: Stamps::named("timelines: into").restored(),
            held: Stamps::named("timelines: held").restored(),
            things: Stamps::named("timelines: things").restored(),
            known: Stamps::named("timelines: known").restored(),
            keyless: Stamps::named("timelines: keyless").restored(),
            closed: Stamps::named("timelines: closed").restored(),
            verdicts: Stamps::named("timelines: verdicts").restored(),
            history: Stamps::named("timelines: history").restored(),
            stated: Stamps::named("timelines: stated").restored(),
        }
    }
}

impl TlStamps {
    fn of(&self, r: &Read) -> &Stamps {
        match r {
            Read::Whole => &self.whole,
            Read::Into(_) => &self.into,
            Read::Held(_) => &self.held,
            Read::Things => &self.things,
            Read::Known(_) => &self.known,
            Read::Keyless => &self.keyless,
            Read::Closed(_) => &self.closed,
            Read::Verdicts(_) => &self.verdicts,
        }
    }
    fn all(&self) -> [&Stamps; 10] {
        [&self.whole, &self.into, &self.held, &self.things, &self.known, &self.keyless, &self.closed, &self.verdicts, &self.history, &self.stated]
    }
    fn read(&self, r: &Read) {
        self.of(r).read(r);
    }
    fn wrote(&self, r: &Read, present: bool) {
        self.of(r).wrote(r, present);
    }
    fn read_all(&self) {
        self.all().into_iter().for_each(Stamps::read_all);
    }
    fn wrote_all(&self) {
        self.all().into_iter().for_each(Stamps::wrote_all);
    }
}

/// A target's record grant, as `TlStamps::history` stamps it (`Timelines::history_to`).
#[derive(Hash)]
struct Record(Tid);

/// What a read of `Timelines` is stamped by.
#[derive(Hash)]
enum Read {
    /// The whole timeline: moved by every update that changed the walk.
    Whole,
    /// The history of the grants on a thing (its record grant included): moved by a change of
    /// one (`osis_perm::Changed::grants`) or of its record.
    Into(Tid),
    /// The grant writes held on a thing and whether each applies: moved by one coming or going
    /// (`osis_perm::Changed::held`) or changing its standing (`ops`).
    Held(Tid),
    /// The set of things known to the timeline.
    Things,
    /// Whether the timeline knows a thing (its record or a grant write on it held).
    Known(Tid),
    /// `Timelines::keyless`: moved when it changes.
    Keyless,
    /// Whether a closing part closes a thing (`osis_perm::paths::Changed::closes`).
    Closed(Tid),
    /// The walk's verdicts on a held commit's parts: moved by what `Core::timelines_changed`
    /// names for it (`verdicts_moved`).
    Verdicts(CommitId),
}

impl std::ops::Deref for Timelines {
    type Target = osis_perm::Timeline;
    fn deref(&self) -> &osis_perm::Timeline {
        self.stamps.read_all();
        &self.of
    }
}

/// A thing's grants in the timeline (`Timelines::on`): what is read of them depends on the
/// history of the grants on it alone (spec/validity.md §1: its roster, each holder's
/// standing, the writes applied on them), and on the grant writes held on it (`held`).
pub struct On<'a> {
    tl: &'a osis_perm::Timeline,
    thing: Tid,
    stamps: &'a TlStamps,
}

impl<'a> On<'a> {
    /// The whole timeline, for what depends on more than the thing's grants (a write's
    /// authority): read whole (`Timelines::get`).
    pub fn whole(&self) -> &'a osis_perm::Timeline {
        self.stamps.read(&Read::Whole);
        self.tl
    }
    /// The timeline for what depends on its grants alone: their history (read on `on`) and the
    /// grant writes held on it with their standing (`held`), each stamped so; a reader reads
    /// nothing of another thing's grants through it.
    pub fn grants(&self) -> &'a osis_perm::Timeline {
        self.stamps.read(&Read::Held(self.thing));
        self.tl
    }
    /// The grant writes held on it, applied or not (`Timeline::held_on`).
    pub fn held(&self) -> impl Iterator<Item = (osis_perm::WriteId, &'a RoleCommit, &'a osis_perm::GrantOp)> + 'a {
        self.stamps.read(&Read::Held(self.thing));
        let (tl, thing) = (self.tl, self.thing);
        tl.held_on_owned(thing)
    }
    /// Those of holder `h` (`Timeline::held_on_by`).
    pub fn held_by(&self, h: Tid) -> impl Iterator<Item = (osis_perm::WriteId, &'a RoleCommit, &'a osis_perm::GrantOp)> + 'a {
        self.stamps.read(&Read::Held(self.thing));
        self.tl.held_on_by(self.thing, h)
    }
    /// The things one of them ever named as holder (`Timeline::holders_into`).
    pub fn holders_held(&self) -> impl Iterator<Item = &'a Tid> + 'a {
        self.stamps.read(&Read::Held(self.thing));
        self.tl.holders_into(&self.thing)
    }
    /// Whether one of them applies (`Timeline::is_applied`).
    pub fn is_applied(&self, w: &osis_perm::WriteId) -> bool {
        self.stamps.read(&Read::Held(self.thing));
        self.tl.is_applied(w)
    }
    /// `holder`'s grant on it just before `point` (`None`: now).
    pub fn grant_at(&self, holder: &Tid, point: Option<osis_perm::Point>) -> Option<osis_perm::Grant> {
        self.tl.edges_at(point).get(holder, &self.thing).copied()
    }
    /// `holder`'s grant on it as the commit at `point` leaves it, its own grant writes applied
    /// (its record grant where nothing wrote it), none where a closing part closed `holder` there.
    pub fn grant_after(&self, holder: &Tid, point: osis_perm::Point) -> Option<osis_perm::Grant> {
        self.stamps.read(&Read::Closed(*holder));
        let k = osis_perm::paths::Key { part: u32::MAX, ..osis_perm::timeline::key_of(point) };
        let paths = self.tl.paths();
        paths.value_before(&osis_base::Holder::Thing(*holder), &self.thing, &k).filter(|_| !paths.closed_by_part(holder, Some((&k, k.ts))))
    }
    /// Its holders by their current grants, its record grant included while it stands.
    pub fn holders(&self) -> Vec<(Tid, osis_perm::Grant)> {
        self.tl.edges_at(None).holders(&self.thing).map(|(m, e)| (*m, *e)).collect()
    }
    /// Its roster at `at` (`Timeline::roster`).
    pub fn roster(&self, at: osis_perm::At) -> BTreeMap<Tid, osis_perm::Grant> {
        self.tl.roster(&self.thing, at)
    }
    /// The grant write on it in force for `holder` (`Timeline::in_force`).
    pub fn in_force(&self, holder: &Tid) -> Option<osis_base::CommitId> {
        self.tl.in_force(&osis_base::Holder::Thing(*holder), &self.thing)
    }
    /// The applied grant writes on it (`Timeline::applied_on`).
    pub fn applied(&self) -> impl Iterator<Item = (&'a RoleCommit, &'a osis_perm::GrantOp)> + 'a {
        self.stamps.read(&Read::Held(self.thing));
        let (tl, thing) = (self.tl, self.thing);
        tl.held_on_owned(thing).filter(move |(w, _, _)| tl.is_applied(w)).map(|(_, c, o)| (c, o))
    }
    /// The holders whose grant on it ended by `ts` (`Timeline::ended`).
    pub fn holders_gone(&self, ts: osis_base::Ts) -> BTreeMap<Tid, (bool, Option<osis_perm::Point>, Role)> {
        self.tl.ended(&self.thing, ts)
    }
    /// The holders whose grant on it is lowered at `ts` (`Timeline::lowered`).
    pub fn holders_lowered(&self, ts: osis_base::Ts) -> BTreeSet<Tid> {
        self.tl.lowered(&self.thing, ts)
    }
    /// `Timeline::tenure_since` of it.
    pub fn tenure_since(&self) -> BTreeMap<Tid, Option<osis_perm::Point>> {
        self.tl.tenure_since(&self.thing)
    }
}

impl Timelines {
    /// The first of `ids` the walk does not hold as `held` reads it now (`Timeline::reads_now`),
    /// unstamped: debug checks that no input of a reading moved without a touch.
    #[cfg(debug_assertions)]
    pub(crate) fn behind<'a>(&self, held: &dyn osis_perm::HeldSet, mut ids: impl Iterator<Item = &'a CommitId>) -> Option<CommitId> {
        ids.find(|c| !self.of.reads_now(held, c)).copied()
    }

    /// Whether a closing part the walk applies closes `thing` (spec/permissions.md §1.5 Close),
    /// read alone.
    pub fn closed(&self, thing: &Tid) -> bool {
        self.stamps.read(&Read::Closed(*thing));
        self.of.paths().closed(thing, None)
    }

    /// The timeline for the walk's verdicts on commit `id`'s parts (its deltas' `judge`, its
    /// closing parts' `status`), read alone (`Read::Verdicts`) where the walk holds the commit;
    /// one it does not hold yet is read whole too, as nothing names it before it comes.
    pub fn verdicts(&self, id: &CommitId) -> &osis_perm::Timeline {
        self.stamps.read(&Read::Verdicts(*id));
        if !self.of.paths().holds(id) {
            self.stamps.read(&Read::Whole);
        }
        &self.of
    }

    /// The timeline for the history of grant `e` (holder, target) up to and at key `ts`: which of
    /// its writes there apply and what each found (`Timeline::applied`, whether it cuts), with
    /// the record grant of its target. Read as a range of its keys (`Stamps::read_range`): a
    /// change of its history at a later key moves nothing here.
    pub fn history_to(&self, e: &(Holder, Tid), ts: osis_base::Ts) -> &osis_perm::Timeline {
        self.stamps.history.read_range(e, 0, ts.to_u64());
        self.stamps.history.read(&Record(e.1));
        &self.of
    }

    /// The held deltas stated through hop `e` (`osis_perm::paths::Paths::through`) received at
    /// or before `ms` (wall clock), as a range by receipt: one received later moves nothing
    /// here. The facts of each (its header, its stated path, its receipt) are its commit's own.
    pub fn stated_to(&self, e: &(Holder, Tid), ms: u64) -> BTreeSet<CommitId> {
        self.stamps.stated.read_range(e, 0, ms);
        self.of.paths().through(&e.0, &e.1)
    }

    /// Commit `id`'s deltas came into the walk stated through `hops`, received at `ms`
    /// (`stated_to`).
    pub(crate) fn stated_came(&mut self, id: CommitId, hops: &[(Holder, Tid)], ms: u64) {
        let mut set = self.stated_by.get(&id).map(|s| (**s).clone()).unwrap_or_default();
        for e in hops {
            if set.insert((*e, ms)) {
                self.changes += 1;
                *self.stated_at.entry((*e, ms)).or_default() += 1;
                self.stamps.stated.wrote_at(e, ms, |_, _| false);
            }
        }
        self.stated_by.insert(id, Arc::new(set));
    }

    /// Tests: the keys the grant histories' stamps hold (`history_to`).
    #[cfg(test)]
    pub(crate) fn history_stamps(&self) -> usize {
        self.stamps.history.held()
    }

    /// Tests: whether commit `id`'s deltas are in `stated_to`.
    #[cfg(test)]
    pub(crate) fn states(&self, id: &CommitId) -> bool {
        self.stated_by.contains_key(id)
    }

    /// Commit `id` left the held set: its deltas leave `stated_to`, and the stamps of a range of
    /// receipts no delta holds any more go (`Stamps::wrote_at`).
    pub(crate) fn stated_went(&mut self, id: &CommitId) {
        let Some(set) = self.stated_by.remove(id) else { return };
        self.changes += 1;
        for (e, ms) in set.iter() {
            let left = self.stated_at.get(&(*e, *ms)).map_or(0, |n| n.saturating_sub(1));
            match left {
                0 => self.stated_at.remove(&(*e, *ms)),
                n => self.stated_at.insert((*e, *ms), n),
            };
            let at = &self.stated_at;
            self.stamps.stated.wrote_at(e, *ms, |lo, hi| at.range((*e, lo)..=(*e, hi)).next().is_none());
        }
    }

    /// The walk's verdicts on `ids`' parts moved (`verdicts`).
    pub(crate) fn verdicts_moved(&self, ids: impl Iterator<Item = CommitId>) {
        for id in ids {
            self.stamps.wrote(&Read::Verdicts(id), true);
        }
    }

    /// The timeline where it knows `thing` (a record or a grant write on it held), read whole.
    pub fn get(&self, thing: &Tid) -> Option<&osis_perm::Timeline> {
        self.stamps.read(&Read::Known(*thing));
        if !self.of.knows(thing) {
            return None;
        }
        self.stamps.read(&Read::Whole);
        Some(&self.of)
    }

    /// `thing`'s grants, read alone (`On`). `None` where the timeline does not know it.
    pub fn on(&self, thing: &Tid) -> Option<On<'_>> {
        self.stamps.read(&Read::Known(*thing));
        if !self.of.knows(thing) {
            return None;
        }
        self.stamps.read(&Read::Into(*thing));
        Some(On { tl: &self.of, thing: *thing, stamps: &self.stamps })
    }

    /// Every node's effective role on `thing` at `at` over the grants not in `skip`, each named
    /// (target, holder) (`Timeline::roles_on`): a walk back from it reads the grants on each
    /// node that reaches it and nothing else, so the answer moves with those alone.
    pub fn roles_on(&self, thing: &Tid, at: osis_perm::At, skip: &BTreeSet<(Tid, Tid)>) -> Arc<BTreeMap<Tid, Role>> {
        let roles = match (at.point, at.ts) {
            (None, Some(ts)) => {
                let all = self.roles.at(*thing, ts, || self.of.roles_on_now(thing, ts)).0;
                // the walk (`thing` among its keys) follows a grant only from a thing it reached:
                // skipping grants from none of them changes nothing
                match skip.iter().any(|(t, _)| all.contains_key(t)) {
                    false => all,
                    true => Arc::new(self.of.roles_on_without(thing, at, skip)),
                }
            }
            _ => Arc::new(self.of.roles_on_without(thing, at, skip)),
        };
        for t in roles.keys() {
            self.stamps.read(&Read::Into(*t));
        }
        roles
    }

    /// `node`'s effective role on `thing` on the current grants at `ts`, and the earliest `until`
    /// before which the answer holds (`Timeline::roles_on_now`), read as `roles_on` is.
    pub fn role_now(&self, node: &Tid, thing: &Tid, ts: osis_base::Ts) -> (Option<Role>, Option<osis_base::Time>) {
        let (roles, until) = self.roles_now(thing, ts);
        (roles.get(node).copied(), until)
    }

    /// The path from `node` into `thing` giving `need` on the current grants at `ts`
    /// (`osis_perm::Timeline::ways_now`): the things listed, the hops marked direct, and whether
    /// its last hop is a record grant.
    pub fn path_now(&self, node: &Tid, thing: &Tid, need: osis_perm::Need, ts: osis_base::Ts) -> Option<(Vec<Tid>, osis_base::format::PathMarks, bool)> {
        // the search reads the grants on everything that reaches `thing`
        self.stamps.read(&Read::Whole);
        let (ways, _) = self.ways.at((*thing, need), ts, || {
            let (w, until) = self.of.ways_now(thing, need, ts);
            (Arc::new(w), until)
        });
        ways.path(self.of.records(), node)
    }

    /// Every holder's effective role on `thing` on the current grants at `ts`, and the earliest
    /// `until` before which they hold, read as `roles_on` is.
    pub fn roles_now(&self, thing: &Tid, ts: osis_base::Ts) -> (Arc<BTreeMap<Tid, Role>>, Option<osis_base::Time>) {
        let (roles, until) = self.roles.at(*thing, ts, || self.of.roles_on_now(thing, ts));
        for t in roles.keys().chain([thing]) {
            self.stamps.read(&Read::Into(*t));
        }
        (roles, until)
    }

    /// `node`'s effective role on `thing` at `at` (`roles_on`).
    pub fn role(&self, node: &Tid, thing: &Tid, at: osis_perm::At) -> Option<Role> {
        self.roles_on(thing, at, &BTreeSet::new()).get(node).copied()
    }

    /// The keyless grants held, (target, holder) (`rotation::members::key_access`).
    pub fn keyless(&self) -> Arc<BTreeSet<(Tid, Tid)>> {
        self.stamps.read(&Read::Keyless);
        self.keyless.clone()
    }

    /// Every thing the timeline knows, read as a set.
    pub fn things(&self) -> BTreeSet<Tid> {
        self.stamps.read(&Read::Things);
        self.of.things()
    }

    /// Stamps what an update changed (`c`).
    fn moved(&mut self, c: &osis_perm::Changed) {
        // the whole of it as role state: a delta coming or going moves no grant write's
        // standing and no grant (what reads a delta's verdict is judged again by `Changed::reached`)
        let w = &c.walk;
        if !c.ops.is_empty() || !c.created.is_empty() || !c.held.is_empty() || !w.grants.is_empty() || !w.cuts.is_empty() || !w.regrant.is_empty() {
            self.stamps.wrote(&Read::Whole, true);
        }
        // an answer moves only where a changed thing reaches its thing: a grant or record into
        // anything else adds or takes no path there
        let into: BTreeSet<Tid> = c.created.iter().copied().chain(c.grants().map(|(_, t)| t)).collect();
        if !into.is_empty() {
            self.ways.retain(|(t, _), w| !into.iter().any(|x| x == t || w.reaches(x)));
            self.roles.retain(|t, r| !into.iter().any(|x| x == t || r.contains_key(x)));
        }
        // the grant writes held on a thing, and which of them apply: a write that came or went
        // (`held`), one whose standing moved (`ops`). A commit moves nothing of its author's.
        let stood: BTreeSet<Tid> = c.ops.iter().filter_map(|w| self.of.grant_op(w)).map(|(_, _, target)| target).collect();
        for t in c.held.iter().chain(&stood) {
            self.stamps.wrote(&Read::Held(*t), true);
        }
        for t in c.created.iter().copied().chain(c.grants().map(|(_, t)| t)) {
            self.stamps.wrote(&Read::Into(t), true);
        }
        // a thing is known by its record or a grant write on it: both are its held inputs
        for t in &c.known {
            self.stamps.wrote(&Read::Known(*t), true);
        }
        for t in &w.closes {
            self.stamps.wrote(&Read::Closed(*t), true);
        }
        // a grant's history changed from its key on: what read it up to a later key moved
        for (e, k) in &w.grants {
            self.placed(e, k.ts);
        }
        for t in &c.created {
            self.stamps.history.wrote(&Record(*t), self.of.records().link(t).is_some());
        }
        if !c.known.is_empty() {
            self.stamps.wrote(&Read::Things, true);
        }
        // a keyless grant closes a cycle of grants (spec/keys.md §2 Key access): judged
        // anew where a holder's grant moved or a record came or went other than a new leaf's
        // (its record grant is in no cycle: it holds nothing)
        let records = self.of.records();
        let leaf = |t: &Tid| records.link(t).is_some() && records.mint_admin_of(t).is_empty() && !self.of.holds_grant(t);
        if c.grants().next().is_some() || c.created.iter().any(|t| !leaf(t)) {
            self.rekey();
        }
    }

    /// Grant `e`'s history changed from `ts` on: stamps `ts`, moving what read it up to a later
    /// key. A stamped place goes once no applied write holds it, which a change at or before it
    /// reports (`osis_perm::paths::Changed::grants`): it is stamped again, so an interval holding
    /// no place is stamped a removal and the stamps follow the places held (`Stamps::wrote_at`).
    fn placed(&mut self, e: &(Holder, Tid), ts: osis_base::Ts) {
        let paths = self.of.paths();
        let holds = |p: u64| osis_base::Ts::from_u64(p).is_some_and(|ts| paths.writes_at(&e.0, &e.1, ts));
        let at = ts.to_u64();
        let gone: Vec<u64> = self.placed.range((*e, at)..=(*e, u64::MAX)).map(|(_, p)| *p).filter(|p| *p != at && !holds(*p)).collect();
        for p in &gone {
            self.placed.remove(&(*e, *p));
        }
        match holds(at) {
            true => self.placed.insert((*e, at)),
            false => self.placed.remove(&(*e, at)),
        };
        let placed = &self.placed;
        for p in gone.iter().chain([&at]) {
            self.stamps.history.wrote_at(e, *p, |lo, hi| placed.range((*e, lo)..=(*e, hi)).next().is_none());
        }
    }

    /// Brings `keyless` up to date with the grant state.
    fn rekey(&mut self) {
        let new = crate::rotation::members::keyless_in(&self.of);
        if *self.keyless != new {
            self.keyless = Arc::new(new);
            self.stamps.wrote(&Read::Keyless, true);
        }
    }

    /// Brings the timeline up to the held set (`osis_perm::Timeline::update`): `commits` whose
    /// reading may have changed, `touched` things whose held inputs did.
    pub fn update(&mut self, held: &dyn osis_perm::HeldSet, commits: &BTreeSet<osis_base::CommitId>, touched: &BTreeSet<Tid>) -> osis_perm::Changed {
        self.changes += 1;
        let c = self.of.update(held, commits, touched);
        self.moved(&c);
        c
    }

    /// The timeline changed by `f` in a way that may move any thing's (a trust set switched):
    /// every read moves and `keyless` is judged anew.
    pub fn change<T>(&mut self, f: impl FnOnce(&mut osis_perm::Timeline) -> T) -> T {
        self.changes += 1;
        self.stamps.wrote_all();
        self.ways.clear();
        self.roles.clear();
        let out = f(&mut self.of);
        self.keyless = Arc::new(crate::rotation::members::keyless_in(&self.of));
        // any history may have changed: each place no write holds now goes
        let paths = self.of.paths();
        let gone: Vec<Placed> = self.placed.iter().filter(|(e, p)| !osis_base::Ts::from_u64(*p).is_some_and(|ts| paths.writes_at(&e.0, &e.1, ts))).copied().collect();
        for (e, p) in gone {
            self.placed.remove(&(e, p));
            let placed = &self.placed;
            self.stamps.history.wrote_at(&e, p, |lo, hi| placed.range((e, lo)..=(e, hi)).next().is_none());
        }
        out
    }

    /// The timeline for a reading that changes it and puts it back (`Timeline::forks`).
    pub fn aside(&mut self) -> &mut osis_perm::Timeline {
        self.changes += 1;
        &mut self.of
    }

    /// A point to put the timeline back to (`restore`): a clone of what it holds.
    pub(crate) fn mark(&self) -> TlMark {
        TlMark { of: self.of.clone(), keyless: self.keyless.clone(), stated_by: self.stated_by.clone(), stated_at: self.stated_at.clone(), placed: self.placed.clone(), changes: self.changes }
    }

    /// Puts back the timeline of mark `m` (the held set put back beside it, `Held::restore`),
    /// dropping the reads of the current grants cached since. Inside the `Undoable` stretch the
    /// caller ends undone, which puts back the stamps of the reads it moved since (`TlStamps`).
    pub(crate) fn restore(&mut self, m: TlMark) {
        if m.changes == self.changes {
            return;
        }
        (self.of, self.keyless, self.stated_by, self.stated_at, self.placed, self.changes) = (m.of, m.keyless, m.stated_by, m.stated_at, m.placed, m.changes);
        self.ways.clear();
        self.roles.clear();
    }
}

/// `from` and everything `next` (pushing the next steps from a thing) leads to, transitively.
fn walk(from: &BTreeSet<Tid>, next: impl Fn(&Tid, &mut Vec<Tid>)) -> BTreeSet<Tid> {
    let mut out = BTreeSet::new();
    let mut stack: Vec<Tid> = from.iter().copied().collect();
    while let Some(t) = stack.pop() {
        if out.insert(t) {
            next(&t, &mut stack);
        }
    }
    out
}

/// What a role is read on (layer 1 of the view): this node's own walk (`Timelines`) or one
/// side's (`SideWalk`). Roles depend on the walk and the trust set alone (notes/forks-principle.md,
/// The idea: nothing below feeds the walk), so the same rules read either.
pub(crate) trait Walk {
    /// Every holder's effective role on `thing` on the current grants at `ts`, and the earliest
    /// `until` before which they hold (`Timeline::roles_on_now`).
    fn roles_now(&self, thing: &Tid, ts: osis_base::Ts) -> (Arc<BTreeMap<Tid, osis_base::Role>>, Option<osis_base::Time>);
    /// Every holder's role on `thing` at `at` over the grants not in `skip` (`Timeline::roles_on`).
    fn roles_on(&self, thing: &Tid, at: osis_perm::At, skip: &BTreeSet<(Tid, Tid)>) -> Arc<BTreeMap<Tid, osis_base::Role>>;
    /// The keyless grants of this walk (`rotation::members::keyless_in`).
    fn keyless(&self) -> Arc<BTreeSet<(Tid, Tid)>>;
}

impl Walk for Timelines {
    fn roles_now(&self, thing: &Tid, ts: osis_base::Ts) -> (Arc<BTreeMap<Tid, osis_base::Role>>, Option<osis_base::Time>) {
        Timelines::roles_now(self, thing, ts)
    }
    fn roles_on(&self, thing: &Tid, at: osis_perm::At, skip: &BTreeSet<(Tid, Tid)>) -> Arc<BTreeMap<Tid, osis_base::Role>> {
        Timelines::roles_on(self, thing, at, skip)
    }
    fn keyless(&self) -> Arc<BTreeSet<(Tid, Tid)>> {
        Timelines::keyless(self)
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use osis_base::Ts;
    use osis_perm::{Grant, GrantOp};

    fn thing(admin: Tid, n: u8) -> CreationRecord {
        CreationRecord::with_admin(admin, [n; 32])
    }
    fn keyed(n: u8) -> CreationRecord {
        CreationRecord::with_key(osis_base::SignKey([n; 32]), [n; 32])
    }
    fn grant(id: u64, by: Tid, on: Tid, to: Tid, role: Role) -> RoleCommit {
        let mut c = [0; 32];
        c[..8].copy_from_slice(&id.to_be_bytes());
        RoleCommit { id: CommitId(c), ts: Ts::make(osis_base::Time(1), 0).unwrap(), author: by, key: osis_base::SignKey([0; 32]), listed: Vec::new(), direct: 0, frontier: None, ops: vec![GrantOp { target: on, holder: Holder::Thing(to), grant: Some(Grant::new(role)) }] }
    }

    /// The held set alone as the walk reads it: each counting grant commit along the empty path.
    struct Bare<'a>(&'a Held);
    impl osis_perm::HeldSet for Bare<'_> {
        fn created(&self, t: &Tid) -> Option<CreationRecord> {
            self.0.created(t).cloned()
        }
        fn signed_as(&self, author: &Tid) -> Vec<CommitId> {
            self.0.ids.values().filter(|c| c.author == *author).map(|c| c.id).collect()
        }
        fn commit(&self, id: &CommitId) -> Option<osis_perm::Held> {
            let c = self.0.held_commit(id)?;
            // signed by its author's record's key (`grant` names none); the walk reads nothing of
            // it until that record is held
            let key = self.0.created(&c.author).and_then(CreationRecord::key).unwrap_or(osis_base::SignKey([0; 32]));
            Some(osis_perm::Held { id: *id, ts: c.ts, author: c.author, key, parts: Vec::new(), role: Some(c), carriers: Vec::new() })
        }
    }

    /// Brings `tl` up to `h`.
    fn sync(h: &mut Held, tl: &mut Timelines) {
        let (touched, commits) = (h.take_touched(), h.take_touched_commits());
        tl.update(&Bare(h), &commits, &touched);
    }

    /// The timeline of `h` from scratch.
    fn scratch(h: &Held) -> osis_perm::Timeline {
        let mut tl = osis_perm::Timeline::default();
        tl.update(&Bare(h), &h.ids.keys().copied().collect(), &h.all_things().into_iter().collect());
        tl
    }

    /// The definition (spec/commits.md §4) by brute force, to judge the worklist by.
    fn least(h: &Held, t: Tid) -> BTreeSet<Tid> {
        let mut set = BTreeSet::from([t]);
        loop {
            let mut next = set.clone();
            for c in &set {
                if let Some(RecordLink::Admin(x)) = h.created(c).map(CreationRecord::record_link) {
                    next.insert(x);
                }
                for r in h.commits_on(c).filter(|r| set.contains(&r.author)) {
                    next.extend(r.ops.iter().filter(|o| o.target == *c && o.grant.as_ref().is_some_and(|e| e.role >= Role::Admin)).filter_map(|o| o.holder.thing()));
                }
            }
            if next == set {
                return set;
            }
            set = next;
        }
    }


    // notes/engine.md, Derived values. Each read of the held set is
    // stamped by what it read: a memo of it keeps the answer a fresh read gives through any
    // change and undo (a grant commit added or removed; a record created or
    // forgotten), and a change elsewhere reads nothing again.
    #[test]
    fn held_reads_move_with_what_they_read() {
        use osis_base::memo::Memo;
        let a: Vec<CreationRecord> = (0..3).map(keyed).collect();
        let at: Vec<Tid> = a.iter().map(|x| x.tid()).collect();
        // each read alone, by its index here: a memo reading two would move with either
        let read = |h: &Held, (r, t): &(u8, Tid)| -> Vec<[u8; 32]> {
            let ids = |cs: &[Arc<RoleCommit>]| cs.iter().map(|c| c.id.0).collect::<Vec<_>>();
            let tids = |ts: &mut dyn Iterator<Item = &Tid>| ts.map(|t| *t.as_bytes()).map(|b| { let mut x = [0; 32]; x[..15].copy_from_slice(&b); x }).collect::<Vec<_>>();
            match r {
                0 => ids(&h.commits_on(t).cloned().collect::<Vec<_>>()),
                1 => ids(&h.grant_commits(t)),
                2 => tids(&mut h.holders_of(t)),
                3 => tids(&mut h.named_on(t)),
                4 => at.iter().flat_map(|x| h.writes_on(Holder::Thing(*x), t, None)).map(|p| p.commit.0).collect(),
                _ => tids(&mut h.mint_admin_of(t)),
            }
        };
        let memo: Memo<(u8, Tid), Vec<[u8; 32]>> = Memo::new("test held read");
        let by_id: Memo<CommitId, Option<CommitId>> = Memo::new("test held commit");
        let (g, t) = (thing(at[0], 10), thing(at[1], 11));
        let all = [at[0], at[1], at[2], g.tid(), t.tid()];
        let mut h = Held::default();
        let c1 = grant(1, at[0], g.tid(), at[1], Role::Admin);
        let c2 = grant(2, at[1], t.tid(), at[2], Role::Write);
        let check = |h: &Held| {
            for id in [c1.id, c2.id] {
                assert_eq!(by_id.get(&id, || h.grant_commit(&id).map(|c| c.id)), h.grant_commit(&id).map(|c| c.id), "{id:?}");
            }
            for x in &all {
                for r in 0..6 {
                    let k = (r, *x);
                    assert_eq!(memo.get(&k, || read(h, &k)), read(h, &k), "read {r} of {x:?}");
                }
            }
        };
        let runs = || osis_base::costs::take().iter().filter(|x| x.0 == "test held read").map(|x| x.2).sum::<u64>();
        for x in a.iter().chain([&g]) {
            h.create(x.clone());
        }
        check(&h);
        h.create(t.clone());
        check(&h);
        h.add_commit(c1.clone());
        check(&h);
        osis_base::costs::take();
        h.add_commit(c2.clone());
        check(&h);
        // what reads g alone (and the mint admins, unnamed on either commit) stays
        assert_eq!(runs(), 5, "of t: its commits (twice), holders and grants; its new holder's things");
        let s = osis_base::memo::Undoable::start();
        let m = h.clone();
        h.remove(&c1.id);
        check(&h);
        h.forget_record(&t.tid());
        check(&h);
        let writes = m.writes();
        h.restore(m);
        s.end(true);
        check(&h);
        assert_eq!(h.writes(), writes, "the count goes back with the set: equal to the mark's, nothing moved");
    }

    // notes/engine.md, Derived values. Each read of the timelines moves
    // with what it can see: a thing's grants (`on`) and the roles on it with the grants on what
    // reaches it, the writes held on a thing with them, the keyless grants with their value; a memo of each keeps the answer a fresh read
    // gives through grants, a write applying nothing, removals, records, a cycle of grants
    // and an undo, and a grant on one keyed thing reads nothing of another again.
    #[test]
    fn timeline_reads_move_with_what_they_read() {
        use osis_base::memo::Memo;
        use osis_perm::At;
        type Answer = Vec<String>;
        let read = |tl: &Timelines, (r, t): &(u8, Tid)| -> Answer {
            match r {
                0 => tl.on(t).map(|o| o.holders()).iter().map(|x| format!("{x:?}")).collect(),
                1 => tl.on(t).map(|o| o.roster(At::END)).iter().map(|x| format!("{x:?}")).collect(),
                2 => tl.on(t).map(|o| o.tenure_since()).iter().map(|x| format!("{x:?}")).collect(),
                3 => vec![format!("{:?}", tl.roles_on(t, At::KEYS, &tl.keyless()))],
                4 => vec![format!("{:?}", tl.roles_on(t, At::END, &BTreeSet::new()))],
                5 => tl.things().iter().map(|x| format!("{x:?}")).collect(),
                6 => tl.on(t).iter().flat_map(|o| o.held()).map(|x| format!("{x:?}")).collect(),
                _ => vec![format!("{:?}", tl.keyless())],
            }
        };
        let memo: Memo<(u8, Tid), Answer> = Memo::new("test timeline read");
        let a: Vec<CreationRecord> = (0..4).map(keyed).collect();
        let at: Vec<Tid> = a.iter().map(|x| x.tid()).collect();
        let (g1, g2, x, y, late) = (thing(at[0], 10), thing(at[0], 11), thing(at[0], 12), thing(at[0], 13), thing(at[3], 14));
        let things: Vec<Tid> = at.iter().copied().chain([&g1, &g2, &x, &y, &late].map(|r| r.tid())).collect();
        let (mut h, mut tl) = (Held::default(), Timelines::default());
        let update = |h: &mut Held, tl: &mut Timelines| {
            sync(h, tl);
        };
        let check = |tl: &Timelines| {
            for t in &things {
                for r in 0..8 {
                    let k = (r, *t);
                    assert_eq!(memo.get(&k, || read(tl, &k)), read(tl, &k), "read {r} of {t:?}");
                }
            }
        };
        let runs = || osis_base::costs::take().iter().filter(|x| x.0 == "test timeline read").map(|x| x.2).sum::<u64>();
        for r in a.iter().chain([&g1, &g2, &x, &y]) {
            h.create(r.clone());
        }
        update(&mut h, &mut tl);
        check(&tl);
        let c1 = grant(1, at[0], g1.tid(), at[1], Role::Write);
        h.add_commit(c1.clone());
        update(&mut h, &mut tl);
        check(&tl);
        osis_base::costs::take();
        h.add_commit(grant(2, at[0], g2.tid(), at[2], Role::Write));
        update(&mut h, &mut tl);
        check(&tl);
        // g2's holders, roster, standings, roles on it (twice) and writes held; nothing of g1
        // or a1, nor of its author (no write held on it came, went or changed its standing)
        assert_eq!(runs(), 6, "a grant on g2");
        // a write by a party without authority applies nothing: held on g1, nothing else moves
        h.add_commit(grant(5, at[3], g1.tid(), at[3], Role::Admin));
        update(&mut h, &mut tl);
        check(&tl);
        // a cycle of grants: one of them is keyless
        h.add_commit(grant(3, at[0], y.tid(), x.tid(), Role::Read));
        update(&mut h, &mut tl);
        check(&tl);
        assert!(tl.keyless().is_empty());
        h.add_commit(grant(4, at[0], x.tid(), y.tid(), Role::Read));
        update(&mut h, &mut tl);
        check(&tl);
        assert_eq!(tl.keyless().len(), 1, "the later grant closing the cycle");
        let s = osis_base::memo::Undoable::start();
        let (m, tm) = (h.clone(), tl.mark());
        h.remove(&c1.id);
        h.forget_record(&g2.tid());
        update(&mut h, &mut tl);
        check(&tl);
        // both put back before the stretch ends, as `Core::rollback_to` does
        h.restore(m);
        tl.restore(tm);
        s.end(true);
        check(&tl);
        h.remove(&grant(3, at[0], y.tid(), x.tid(), Role::Read).id);
        update(&mut h, &mut tl);
        check(&tl);
        assert!(tl.keyless().is_empty());
        // a thing new to the timelines: the set of them moves, and its record grant
        h.create(late);
        update(&mut h, &mut tl);
        check(&tl);
    }

    // notes/engine.md, Derived values. The same, differential: random
    // grant writes (grants, removals, retains, `until`s; authors with and without authority) over
    // things minted with keys and things minted with them or each other as admin, records created and forgotten,
    // commits removed, and undos; after each update a memo of every read through
    // the timelines answers as a fresh read, and the keyless grants kept per component are those
    // of one evaluation of everything (`osis_keys::key_access` over all grants for keys).
    #[test]
    fn timeline_reads_match_a_fresh_read_through_random_writes() {
        use osis_base::memo::Memo;
        use osis_perm::At;
        let (now, later) = (At::now(Ts::make(osis_base::Time(5), 0).unwrap()), At::now(Ts::make(osis_base::Time(9), 0).unwrap()));
        let read = |tl: &Timelines, (r, t): &(u8, Tid)| -> String {
            let on = || tl.on(t);
            match r {
                0 => format!("{:?}", on().map(|o| o.holders())),
                1 => format!("{:?}", on().map(|o| o.roster(At::END))),
                2 => format!("{:?}", on().map(|o| o.roster(now))),
                3 => format!("{:?}", on().map(|o| o.tenure_since())),
                4 => format!("{:?}", on().map(|o| o.held().map(|(w, c, op)| (w, c.id, op.clone(), o.is_applied(&w), op.holder.thing().and_then(|h| o.grant_at(&h, Some(c.point()))))).collect::<Vec<_>>())),
                5 => format!("{:?}", tl.roles_on(t, At::END, &BTreeSet::new())),
                6 => format!("{:?}", tl.roles_on(t, At::KEYS, &BTreeSet::new())),
                7 => format!("{:?}", tl.roles_on(t, now, &BTreeSet::new())),
                8 => format!("{:?}", tl.roles_on(t, At::KEYS, &tl.keyless())),
                9 => format!("{:?}", tl.things()),
                10 => format!("{:?}", tl.keyless()),
                _ => format!("{:?}", tl.get(t).map(|x| (x.applied_writes(), x.dropped_writes()))),
            }
        };
        let mut seed = 0x5eed_u64;
        let mut rng = move |n: usize| -> usize {
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) % n as u64) as usize
        };
        let roles = [Role::Read, Role::Write, Role::Admin];
        for world in 0..48u32 {
            let memo: Memo<(u8, Tid), String> = Memo::new("test timeline random");
            let keys: Vec<CreationRecord> = (0..3).map(keyed).collect();
            // things under things minted with keys, then under things (depth up to 3)
            let mut recs: Vec<CreationRecord> = keys.clone();
            for n in 0..6u8 {
                let admin = recs[rng(recs.len())].tid();
                recs.push(thing(admin, 40 + n));
            }
            let all: Vec<Tid> = recs.iter().map(|r| r.tid()).collect();
            let (mut h, mut tl) = (Held::default(), Timelines::default());
            for r in recs.iter().filter(|_| rng(3) > 0) {
                h.create(r.clone());
            }
            let (mut ids, mut marks, mut next) = (Vec::new(), Vec::new(), 0u64);
            for step in 0..60 {
                match rng(10) {
                    0..=4 => {
                        next += 1;
                        let pick = |rng: &mut dyn FnMut(usize) -> usize| all[rng(all.len())];
                        let (by, on, to) = (pick(&mut rng), pick(&mut rng), pick(&mut rng));
                        let value = match rng(6) {
                            0 => None,
                            1 => Some(Grant::kept_end()),
                            2 => Some(Grant { until: Some(osis_base::Time(3 + rng(5) as u64)), ..Grant::new(roles[rng(3)]) }),
                            _ => Some(Grant::new(roles[rng(3)])),
                        };
                        let mut c = grant(next, by, on, to, Role::Read);
                        c.ts = Ts::make(osis_base::Time(1 + rng(4) as u64), next).unwrap();
                        c.ops[0].grant = value;
                        ids.push(c.id);
                        h.add_commit(c);
                    }
                    5 if !ids.is_empty() => h.remove(&ids[rng(ids.len())]),
                    6 => {
                        let r = &recs[rng(recs.len())];
                        if h.created(&r.tid()).is_some() { h.forget_record(&r.tid()) } else { h.create(r.clone()) }
                    }
                    8 => marks.push((osis_base::memo::Undoable::start(), h.clone(), tl.mark())),
                    _ => {
                        if let Some((s, m, tm)) = marks.pop() {
                            h.restore(m);
                            tl.restore(tm);
                            s.end(true);
                        }
                    }
                }
                sync(&mut h, &mut tl);
                for t in &all {
                    for r in 0..12 {
                        let k = (r, *t);
                        assert_eq!(memo.get(&k, || read(&tl, &k)), read(&tl, &k), "world {world} step {step}: read {r} of {t:?}");
                    }
                }
                let full = scratch(&h);
                let mut grants = Vec::new();
                for (t, on) in full.tenure_since_all(None) {
                    for (m, since) in on {
                        grants.push(osis_keys::Grant { order: (1u8, since), target: t, holder: m });
                    }
                }
                assert_eq!(*tl.keyless(), osis_keys::key_access(grants), "world {world} step {step}: keyless grants");
                // perm's walks kept per thing too, the clock moving past an `until` among them
                for (t, at) in all.iter().filter(|t| tl.of.knows(t)).flat_map(|t| [At::KEYS, now, later].map(|at| (t, at))) {
                    assert_eq!(*tl.roles_on(t, at, &BTreeSet::new()), full.roles_on_without(t, at, &BTreeSet::new()), "world {world} step {step}: roles on {t:?} at {at:?}");
                }
            }
        }
    }

    // spec/commits.md §4: a thing's possible admins are a function of what is held, in any order; more held only adds; what an author outside them writes adds nothing, a chain of forgeries included.
    #[test]
    fn possible_admins_least_and_order_free() {
        let mut r = 0x9E37_79B9_7F4A_7C15u64;
        let mut rng = move |n: u64| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            r % n
        };
        for _ in 0..300 {
            let roots: Vec<CreationRecord> = (0..5).map(keyed).collect();
            let a: Vec<Tid> = roots.iter().map(|x| x.tid()).collect();
            let g = thing(a[0], 10);
            let t = thing(g.tid(), 11);
            let ids = [t.tid(), g.tid(), a[0], a[1], a[2], a[3], a[4]];
            let mut inputs: Vec<RoleCommit> = (0..rng(14)).map(|i| {
                let (by, on, to) = (a[rng(5) as usize], ids[rng(4) as usize], ids[rng(7) as usize]);
                let role = if rng(4) == 0 { Role::Write } else { Role::Admin };
                grant(i, by, on, to, role)
            }).collect();
            let base = |h: &mut Held| {
                for x in roots.iter().chain([&g, &t]) {
                    h.create(x.clone());
                }
            };
            let mut one = Held::default();
            base(&mut one);
            inputs.iter().for_each(|i| one.add_commit(i.clone()));
            let want = one.ever_admins(&t.tid());
            assert_eq!(want, least(&one, t.tid()));
            let writers = one.ever_writers(&t.tid());
            assert!(want.is_subset(&writers));
            // a shuffled order: every prefix a subset, the end alike
            for k in (1..inputs.len()).rev() {
                inputs.swap(k, rng(k as u64 + 1) as usize);
            }
            let mut h = Held::default();
            base(&mut h);
            let mut last = h.ever_admins(&t.tid());
            for i in &inputs {
                h.add_commit(i.clone());
                let now = h.ever_admins(&t.tid());
                assert!(last.is_subset(&now));
                last = now;
            }
            assert_eq!(last, want);
            assert_eq!(h.ever_writers(&t.tid()), writers);
            // forgeries by an outsider and by whom it names: nothing moves
            if let Some(out) = a.iter().copied().find(|x| !want.contains(x)) {
                let puppet = keyed(99).tid();
                h.add_commit(grant(1000, out, t.tid(), out, Role::Admin));
                h.add_commit(grant(1001, out, t.tid(), puppet, Role::Admin));
                h.add_commit(grant(1002, puppet, t.tid(), a[0], Role::Admin));
                assert_eq!(h.ever_admins(&t.tid()), want);
                if !writers.contains(&out) {
                    assert_eq!(h.ever_writers(&t.tid()), writers);
                }
            }
            assert!(want.contains(&a[0]), "the mint admin's mint admin");
        }
    }
}
