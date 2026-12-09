//! The trust store (notes/disputes.md, Detection and sides): this node's sides in admin disputes,
//! durable in one local record (`records::SIDES`), fed to the walk as its trust set. With the
//! `osis` API the one home of dispute types outside osis-perm (the coherence rule;
//! tools/policy.py).
//!
//! A side is recorded per dispute (R, holder) by default or by `Engine::choose`
//! (spec/validity.md §5.2 Sides): R trusted where this node made it (its own), or where an
//! update brought another party's seed of R while the reading before applied R (held first);
//! with no order between R and its seeds, nothing, the dispute only told. A recorded side stays
//! until chosen otherwise or until R is forgotten (`forget_commit`: a side's owner is R); a
//! trusted write the walk cannot apply is void there.

use crate::engine::maps::{JMap, Indexed};
use crate::engine::{records, Core, Tx};
use crate::error::{Error, Result};
use crate::events::{Event, Origin};
use osis_base::{CommitId, Holder, Tid, Value};
use crate::engine::index::Rec;
use osis_perm::WriteId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use osis_blob::Head;

/// The side taken in one dispute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    /// R (the author's removal) is trusted; else the walk's side (the holder's).
    pub trust: bool,
    /// Taken by `Engine::choose`, not by default.
    pub chosen: bool,
}

/// An open dispute as the engine reports it (`Engine::disputes`, `Event::DisputeDetected`):
/// `author`'s grant write `op` of `commit`, lowering `holder` on `target`, which held writes
/// `author` had not received void; trusting it turns that around.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisputeInfo {
    pub commit: CommitId,
    pub op: u32,
    /// A thing, or a key (a dispute over a key's grant, spec/permissions.md §2.4 Key grants).
    pub holder: Holder,
    pub target: Tid,
    pub author: Tid,
    /// The side taken here, if any (none: the walk's, nothing recorded).
    pub side: Option<Side>,
}

/// The sides recorded per admin dispute, an index (`Engine::run` persists them when the
/// transaction changed any). `None`: the dispute was told and no side is recorded (no order).
#[derive(Clone, Default)]
pub struct Sides {
    map: JMap<(WriteId, Holder), Option<Side>>,
}

impl Sides {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Sides> {
        let bad = || Error::Corrupt("sides");
        let Some(Value::List(items)) = Value::from_bytes(bytes) else { return Err(bad()) };
        let mut map = JMap::default();
        for it in items {
            let Value::List(f) = it else { return Err(bad()) };
            match f.as_slice() {
                [Value::Bytes(c), Value::Int(op), holder @ Value::Bytes(_), Value::Int(flags)] => {
                    let commit = CommitId(c.as_slice().try_into().map_err(|_| bad())?);
                    let op = u32::try_from(*op).map_err(|_| bad())?;
                    let holder = <Holder as Rec>::from(holder).ok_or_else(bad)?;
                    let side = (flags & 4 == 0).then_some(Side { trust: flags & 1 == 1, chosen: flags & 2 == 2 });
                    map.insert((WriteId(commit, op), holder), side);
                }
                _ => return Err(bad()),
            }
        }
        map.commit();
        Ok(Sides { map })
    }

    fn encode(&self) -> Vec<u8> {
        let flags = |s: &Option<Side>| s.map_or(4, |s| i64::from(s.trust) | i64::from(s.chosen) << 1);
        let items: Vec<Value> = self.map.iter().map(|((w, m), s)| Value::List(vec![Value::Bytes(w.0 .0.to_vec()), Value::Int(i64::from(w.1)), m.to(), Value::Int(flags(s))])).collect();
        Value::List(items).to_bytes()
    }

    /// The trust set: the ops of the sides that trust R.
    pub(crate) fn trust(&self) -> BTreeSet<WriteId> {
        self.map.iter().filter(|(_, s)| s.is_some_and(|s| s.trust)).map(|(k, _)| k.0).collect()
    }

    /// The side recorded in dispute (R, holder).
    pub(crate) fn get(&self, op: WriteId, holder: Holder) -> Option<Side> {
        self.map.get(&(op, holder)).copied().flatten()
    }

    /// Whether commit `c` holds the R of a dispute told here.
    pub(crate) fn names(&self, c: &CommitId) -> bool {
        self.map.range(first_of(c)..).next().is_some_and(|(k, _)| k.0 .0 == *c)
    }

    /// Whether dispute (R, holder) was told.
    fn told(&self, op: WriteId, holder: Holder) -> bool {
        self.map.contains_key(&(op, holder))
    }

    fn set(&mut self, op: WriteId, holder: Holder, side: Option<Side>) {
        self.map.insert((op, holder), side);
    }
}

/// The least key of commit `c`'s disputes.
fn first_of(c: &CommitId) -> (WriteId, Holder) {
    (WriteId(*c, 0), Holder::Thing(Tid::from_bytes([0; osis_base::format::TID_LEN])))
}

impl Sides {
    /// Whether the running transaction changed a side.
    fn changed(&self) -> bool {
        self.map.changed()
    }
}

impl Indexed for Sides {
    fn commit(&mut self) {
        self.map.commit();
    }
    fn writes(&self) -> u64 {
        self.map.writes()
    }
}

/// Records the default side of every dispute held after the timeline update that reported `c`
/// that has no side recorded (spec/validity.md §5.2 Sides), feeds the trust set to the walk
/// when one trusts, and reports each dispute once (`Event::DisputeDetected`). R is trusted when
/// this node made it (Its own: decided at the first update where trusting it matters, which
/// reads as recording it when made), or when the update brought another party's seed of R and
/// the reading before applied R, other than as a may-grant grant (Held first); else nothing is
/// recorded (No order), and a later update bringing a seed may still record it.
/// The fork lowerings read the held grant writes, so a commit leaving (`Changed::held`, no op
/// new or moved) is judged again too.
pub(crate) fn after_update(core: &mut Core, c: &osis_perm::Changed) {
    if c.ops.is_empty() && c.held.is_empty() {
        return;
    }
    let found_all = core.timelines_mut().aside().disputes();
    let found = found_all.clone();
    let mut trusts = false;
    for op in found {
        let Some((author, holder, target)) = core.timelines().grant_op(&op) else { continue };
        if core.sides.get(op, holder).is_some() {
            continue;
        }
        // Invariant: only `apply::apply_local` (a commit this engine built) gives `Local`, and it
        // is kept in the commit's record, so a reopened node reads its own alike; a copy of
        // its commit reaching it from outside is another party's (Its own). Read lazily, it
        // stands for a record made when R was made only while nothing drops an unchosen record
        // ("cannot stand beside", not read: notes/perm-paths.md); once that is built, record own
        // lowerings at commit instead.
        let own = core.ix.commits.get(&op.0).is_some_and(|m| m.origin == Origin::Local);
        let trust = own || held_first(core, c, op);
        let told = core.sides.told(op, holder);
        if trust || !told {
            core.sides.set(op, holder, trust.then_some(Side { trust, chosen: false }));
            core.judge_gives([op.0]);
        }
        trusts |= trust;
        if !told {
            core.events.queue(Event::DisputeDetected { commit: op.0, op: op.1, holder, target, author, trust });
        }
    }
    if trusts {
        feed(core);
    }
    defeat(core, (!trusts).then_some(found_all));
}

/// Held first (spec/validity.md §5.2 Sides): the update `c` brought a commit of another party
/// that is a seed of R (`op`), held before as R was, and the reading before applied R other than
/// as a may-grant grant.
fn held_first(core: &mut Core, c: &osis_perm::Changed, op: WriteId) -> bool {
    if c.fresh.contains(&op.0) || core.timelines().way(&op) == Some(osis_perm::paths::Way::MayGrant) {
        return false;
    }
    let was = if c.ops.contains(&op) { c.was_applied.contains(&op) } else { core.timelines().is_applied(&op) };
    if !was {
        return false;
    }
    let seeds = core.timelines_mut().aside().seed_commits(&op);
    seeds.iter().any(|s| c.fresh.contains(s) && core.ix.commits.get(s).is_some_and(|m| m.origin == Origin::Remote))
}

/// Records this node's fork lowerings and what its reading defeats of them (spec/validity.md
/// §5.4, `Indexes::forks`, `Indexes::defeated`): the commits of the fork lowerings of its fights
/// (each recorded trusted write with a seed, each dispute: `disputes`, else found afresh), and
/// those the settled walk does not apply. Read after the walk settles and never by it (the
/// coherence rule's walk output; notes/disputes.md).
pub(crate) fn defeat(core: &mut Core, disputes: Option<BTreeSet<WriteId>>) {
    let trust = core.sides.trust();
    let (f, d): (BTreeSet<CommitId>, BTreeSet<CommitId>) = if core.sides.map.is_empty() && disputes.as_ref().is_none_or(BTreeSet::is_empty) {
        // no fight recorded or told: nothing defeated (every dispute found is told at once)
        Default::default()
    } else {
        let disputes = match disputes {
            Some(d) => d,
            None => core.timelines_mut().aside().disputes(),
        };
        let (f, d) = core.timelines_mut().aside().forks(&trust, &disputes);
        (f.into_iter().map(|w| w.0).collect(), d.into_iter().map(|w| w.0).collect())
    };
    let same = |set: &crate::engine::maps::JSet<CommitId>, to: &BTreeSet<CommitId>| set.len() == to.len() && to.iter().all(|c| set.contains(c));
    if same(&core.st.ix.defeated, &d) && same(&core.st.ix.forks, &f) {
        return;
    }
    for (set, to) in [(&mut core.st.ix.defeated, d), (&mut core.st.ix.forks, f)] {
        let gone: Vec<CommitId> = set.iter().filter(|c| !to.contains(*c)).copied().collect();
        for c in gone {
            set.remove(&c);
        }
        set.extend(to);
    }
    core.touch();
}

/// Feeds the recorded sides to the walk as its trust set; the things whose validity may have
/// changed wait for `rejudge_all` as after any timeline change.
fn feed(core: &mut Core) {
    let trust = core.sides.trust();
    let changed = core.timelines_mut().change(|t| t.set_trust(&trust));
    core.timelines_changed(changed);
}

/// Commit `c` is forgotten: the sides recorded in its disputes go with it (a side's owner is its
/// removal R; a node holding R again judges its side as one that never held it).
pub(crate) fn forget_commit(core: &mut Core, c: &CommitId) {
    let gone: Vec<((WriteId, Holder), bool)> = core.sides.map.range(first_of(c)..).take_while(|(k, _)| k.0 .0 == *c).map(|(k, s)| (*k, s.is_some_and(|s| s.trust))).collect();
    let trusted = gone.iter().any(|(_, t)| *t);
    let any = !gone.is_empty();
    for (k, _) in gone {
        core.sides.map.remove(&k);
    }
    if trusted {
        feed(core);
    }
    if any {
        defeat(core, None);
    }
}

/// Writes the record when the running transaction changed the sides; none once no side is left.
pub(crate) fn persist(tx: &mut Tx<'_>) -> Result<()> {
    if !tx.core.sides.changed() {
        return Ok(());
    }
    if tx.core.sides.map.is_empty() {
        tx.txn.remove_local(records::SIDES, osis_store::Shred::No)?;
    } else {
        let bytes = tx.core.sides.encode();
        tx.txn.put_local(records::SIDES, &bytes, osis_store::Shred::No)?;
    }
    Ok(())
}

/// Takes side `trust` in dispute (`w`, `holder`), for each one given, as one input move
/// (spec/validity.md §5.2 A side is an answer): recorded, fed to the walk, the defeated set read
/// again, and every judgement letting a part in judged again in this transaction (`apply::take_in`): a part
/// the side excludes waits, one it takes in joins, whatever came first.
pub(crate) fn choose_in(tx: &mut Tx<'_>, sides: &[(WriteId, Holder, bool)]) -> Result<()> {
    for (w, holder, trust) in sides {
        tx.core.sides.set(*w, *holder, Some(Side { trust: *trust, chosen: true }));
    }
    tx.core.judge_gives(sides.iter().map(|s| s.0 .0));
    feed(tx.core);
    defeat(tx.core, None);
    crate::apply::take_in(tx)
}

/// Most sides a node keeping units unread tries per update (notes/forks-principle.md, The store).
/// Resource bound against hostile input: a removed admin signing a backdated lowering per holder
/// makes 2^n sides. Past it the sides trusting the fewest fights are tried and the rest are not
/// served (`assignments`). 0: a store serves its own reading alone; infinity: work exponential in
/// the fights held.
const SIDES_MAX: usize = 64;

/// The view every judgement of a unit kept unread reads (notes/store-sides-design.md, One view):
/// each thing's **readings**. A thing read here, or kept unread with no fight reaching it, has
/// one, this node's own, and is not listed. One kept unread in the reach of fights it holds is
/// listed with each side's reading that gives this node's things sync there, distinct, or with its
/// own alone where none does (a store that lost access on every side, judged as with no fight
/// until its drop).
///
/// Two layers, each with one source (the layering rule): what depends on the walk alone (roles)
/// is read on a walk per side (`SideWalk`, `State::side_walks`), kept per trust assignment and
/// readable anywhere, in a transaction too (`State::side_role`, read by `rotation::role_here`);
/// what depends on exclusion (heads, keys taken in, lineage, gives) comes from one trial switch
/// per side (`Engine::trial_sides`). Both run over the same sides: the trust assignments of the
/// fights reaching the thing (`State::fights_reaching`). Every question is asked of all of a
/// thing's readings at once (`Engine::view_*`, `Engine::unit_head`, `Engine::store_deletes`), so
/// no path judges a listed thing by one reading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Readings {
    things: BTreeMap<Tid, Vec<Reading>>,
}

/// One side's reading of a thing kept unread: its head, what it takes of what admits an entry
/// (spec/sync-store.md §6 Delete: the keys of the epochs it takes in, `heads::taken_keys`, and the
/// role-entry commits on the thing that give there) and its epoch lineage (spec/sync-opens.md §6
/// Outdated), from its trial; every thing's effective role on the thing, from its walk.
#[derive(Clone, Debug, PartialEq)]
struct Reading {
    head: Head,
    keys: BTreeSet<[u8; 32]>,
    gives: BTreeSet<CommitId>,
    lineage: crate::sync::set::Lineage,
    roles: Arc<BTreeMap<Tid, osis_base::Role>>,
}

/// What admitted an entry, as a side's judgement reads it: a key, a held role-entry commit, or
/// neither (a record blob, which proves itself and names no epoch: taken by every side).
pub(crate) enum Admits {
    Key([u8; 32]),
    Commit(CommitId),
    Record,
}

impl Readings {
    /// `g`'s readings where it is listed (more than its own reading may judge it).
    fn of(&self, g: &Tid) -> Option<&[Reading]> {
        self.things.get(g).map(Vec::as_slice)
    }

    /// Whether `g` is listed: kept unread in the reach of a fight held here.
    pub(crate) fn lists(&self, g: &Tid) -> bool {
        self.things.contains_key(g)
    }

    /// `g`'s head judged by its readings (spec/sync-store.md §3 Head): every reading's head
    /// epochs. `own`, the head of this node's own reading, where `g` is not listed.
    pub(crate) fn head(&self, g: &Tid, own: Head) -> Head {
        let Some(rs) = self.of(g) else { return own };
        let sync = rs.iter().flat_map(|r| r.head.sync.iter().cloned()).collect();
        let write = rs.iter().flat_map(|r| r.head.write.iter().copied()).collect();
        Head::new(*g, sync, write)
    }

    /// Whether a Delete of an entry of `g` admitted by `by`, signed under head write key `key`,
    /// is taken (spec/sync-store.md §6 Delete): some reading takes the entry and has `key` at its
    /// head, or none takes it. Invariant (notes/forks-principle.md, The store): a side deletes
    /// only what it takes, so a party removed on one side deletes nothing only the other takes.
    /// With one reading, any head write key: the store verified `key` is one.
    pub(crate) fn deletes(&self, g: &Tid, key: &osis_crypto::VerifyingKey, by: &Admits) -> bool {
        let Some(rs) = self.of(g) else { return true };
        let takes = |r: &Reading| match by {
            Admits::Key(k) => r.keys.contains(k),
            Admits::Commit(c) => r.gives.contains(c),
            Admits::Record => true,
        };
        rs.iter().any(|r| r.head.write.contains(key) && takes(r)) || !rs.iter().any(takes)
    }
}

/// One fight: a disputed lowering R (its grant write and the holder it lowers) and the thing it
/// is on.
pub(crate) type Fight = (WriteId, Holder, Tid);

/// One side's walk: this node's timeline with the trust set of one assignment of trust to the
/// fights listed (`State::side_walks`). Read only through the memo that made it, which read the
/// whole timeline, so it holds exactly while that does.
#[derive(Clone)]
pub(crate) struct SideWalk {
    /// The assignment: per fight listed, whether it is trusted.
    trust: Vec<bool>,
    tl: osis_perm::Timeline,
    keyless: Arc<BTreeSet<(Tid, Tid)>>,
}

impl PartialEq for SideWalk {
    fn eq(&self, o: &SideWalk) -> bool {
        self.trust == o.trust && self.keyless == o.keyless
    }
}

impl std::fmt::Debug for SideWalk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SideWalk({:?})", self.trust)
    }
}

impl crate::engine::held::Walk for SideWalk {
    fn roles_now(&self, thing: &Tid, ts: osis_base::Ts) -> (Arc<BTreeMap<Tid, osis_base::Role>>, Option<osis_base::Time>) {
        self.tl.roles_on_now(thing, ts)
    }
    fn roles_on(&self, thing: &Tid, at: osis_perm::At, skip: &BTreeSet<(Tid, Tid)>) -> Arc<BTreeMap<Tid, osis_base::Role>> {
        Arc::new(self.tl.roles_on_without(thing, at, skip))
    }
    fn keyless(&self) -> Arc<BTreeSet<(Tid, Tid)>> {
        self.keyless.clone()
    }
    fn grants_count(&self, core: &crate::engine::State, a: &Tid) -> bool {
        crate::rotation::grants_count_in(core, self, a)
    }
}

/// The trust assignments tried over `n` fights: each trusting some of them, those trusting
/// fewest first, at most `SIDES_MAX`.
fn assignments(n: usize) -> Vec<Vec<bool>> {
    let mut out = Vec::new();
    for k in 0..=n {
        subsets(n, k, 0, &mut Vec::new(), &mut out);
    }
    out
}

/// Pushes to `out` each assignment trusting `chosen` and `k - chosen.len()` more fights from
/// `from` on, in order, while `out` holds fewer than `SIDES_MAX`.
fn subsets(n: usize, k: usize, from: usize, chosen: &mut Vec<usize>, out: &mut Vec<Vec<bool>>) {
    if out.len() >= SIDES_MAX {
        return;
    }
    if chosen.len() == k {
        out.push((0..n).map(|i| chosen.contains(&i)).collect());
        return;
    }
    for i in from..n {
        chosen.push(i);
        subsets(n, k, i + 1, chosen, out);
        chosen.pop();
    }
}

impl crate::engine::State {
    /// The fights held: each dispute listed (`disputes`: open, or with a side recorded). None
    /// where no dispute was ever told (every one found is told at once, `after_update`).
    pub(crate) fn fights(&self) -> Arc<Vec<Fight>> {
        if self.sides.map.is_empty() {
            return Arc::default();
        }
        self.fights.get(&(), || Arc::new(self.disputes(usize::MAX).0.into_iter().map(|d| (WriteId(d.commit, d.op), d.holder, d.target)).collect()))
    }

    /// The fights whose disputed thing's reach holds `a`: the sides `a` is judged by are the
    /// assignments of trust to these alone, so fights on unrelated things add, never multiply
    /// (notes/store-sides-design.md, `SIDES_MAX`).
    pub(crate) fn fights_reaching(&self, a: &Tid) -> Arc<Vec<Fight>> {
        if self.fights().is_empty() {
            return Arc::default();
        }
        // the fights read inside, so the answer holds only while they do
        self.fights_of.get(a, || Arc::new(self.fights().iter().filter(|f| self.ix.held.reach(&std::iter::once(f.2).collect()).contains(a)).copied().collect()))
    }

    /// A walk per side of `fights` (layer 1 of the view, `Readings`): per assignment of trust
    /// (`assignments`), this node's timeline with its recorded sides and that assignment as its
    /// trust set, skipping one whose trusted writes the walk does not all apply (they cannot stand
    /// beside one another: a subset of them reads it). Cost: a timeline copy and walk per side,
    /// once per change of the timeline, only under fights.
    pub(crate) fn side_walks(&self, fights: &Arc<Vec<Fight>>) -> Arc<Vec<SideWalk>> {
        self.side_walks.get(fights, || {
            let base: osis_perm::Timeline = (**self.timelines()).clone();
            let mut out = Vec::new();
            let recorded: BTreeMap<(WriteId, Holder), bool> = self.sides.map.iter().map(|(k, s)| (*k, s.is_some_and(|s| s.trust))).collect();
            for a in assignments(fights.len()) {
                // the trust set `choose_in` of this assignment feeds the walk
                let mut sides = recorded.clone();
                for ((w, h, _), t) in fights.iter().zip(&a) {
                    sides.insert((*w, *h), *t);
                }
                let trust: BTreeSet<WriteId> = sides.iter().filter(|(_, t)| **t).map(|(k, _)| k.0).collect();
                let mut tl = base.clone();
                tl.set_trust(&trust);
                if fights.iter().zip(&a).any(|((w, _, _), t)| *t && !tl.is_applied(w)) {
                    continue;
                }
                let keyless = Arc::new(crate::rotation::members::keyless_in(&tl));
                out.push(SideWalk { trust: a, tl, keyless });
            }
            Arc::new(out)
        })
    }

    /// The best role a side of the fights reaching `a` gives this node there
    /// (`rotation::role_here_in` on each side's walk); none where no fight reaches `a`.
    pub(crate) fn side_role(&self, a: &Tid) -> Option<osis_base::Role> {
        let fights = self.fights_reaching(a);
        if fights.is_empty() {
            return None;
        }
        self.side_roles.get(a, || self.side_walks(&fights).iter().filter_map(|w| crate::rotation::role_here_in(self, w, a)).max())
    }
}

/// One side's trial reading of the things kept unread `unread`, per thing (layer 2).
type Trial = BTreeMap<Tid, (Head, BTreeSet<[u8; 32]>, BTreeSet<CommitId>, crate::sync::set::Lineage)>;

fn trial_reading(tx: &mut Tx<'_>, unread: &[Tid]) -> Result<Trial> {
    let mut out = BTreeMap::new();
    for g in unread {
        let lineage = tx.core.epochs(g).map(|ep| crate::sync::set::Lineage::of(&ep)).unwrap_or_default();
        let head = crate::per_unit::heads::head_of(tx, g)?;
        let keys = crate::per_unit::heads::taken_keys(tx, g)?;
        out.insert(*g, (head, keys, role_entries_giving(tx.core, g), lineage));
    }
    Ok(out)
}

/// The held commits with a delta on `g` whose entries are role entries (a role commit or one
/// carrying a purge request, `Engine::role_commit`) and that give here. O(the held commits on
/// `g`), read only under a fight reaching a thing kept unread.
fn role_entries_giving(core: &Core, g: &Tid) -> BTreeSet<CommitId> {
    let (lo, hi) = (Tid::from_bytes([0; osis_base::format::TID_LEN]), Tid::from_bytes([0xff; osis_base::format::TID_LEN]));
    core.ix
        .by_thing
        .range((*g, lo)..=(*g, hi))
        .flat_map(|(_, cs)| cs.iter().copied().collect::<Vec<_>>())
        .filter(|c| core.ix.commits.get(c).is_some_and(|m| (m.header.kind.is_role() || m.view.purges) && m.gives()))
        .collect()
}

/// The roles every thing holds on `g` on walk `w` now.
fn roles_on(core: &crate::engine::State, w: &impl crate::engine::held::Walk, g: &Tid) -> Arc<BTreeMap<Tid, osis_base::Role>> {
    core.time.at(|now| {
        let (r, until) = w.roles_now(g, crate::flows::ts_at(now));
        (r, until.map(|u| u.0))
    })
}

thread_local! {
    /// Debug builds: inside the view's own derivation (`Engine::readings`, `Engine::unit_head`),
    /// where a single reading of a listed thing is what is being read.
    static IN_VIEW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `f` as the view's own derivation, where reading one reading of a listed thing is allowed
/// (`refuse_one_reading`).
pub(crate) fn in_view<T>(f: impl FnOnce() -> T) -> T {
    let was = IN_VIEW.with(|v| v.replace(true));
    let out = f();
    IN_VIEW.with(|v| v.set(was));
    out
}

impl Core {
    /// Debug builds: panics where `g` is listed in the view (`Readings`, as last derived and still
    /// holding) and this is no derivation of the view: an accessor of this node's own reading of
    /// a thing kept unread under a fight, which only the view may read (notes/store-sides-design.md,
    /// One view).
    pub(crate) fn refuse_one_reading(&self, g: &Tid) {
        if cfg!(debug_assertions) && !IN_VIEW.with(std::cell::Cell::get) {
            let listed = self.readings.held(&()).is_some_and(|(r, _)| r.lists(g));
            assert!(!listed, "{g} is kept unread under a fight: judged by the view's readings, never by one (notes/store-sides-design.md, One view)");
        }
    }
}

impl crate::engine::Engine {
    /// Whether a Delete of entry `by` of a unit of `g` kept unread here, signed under head write
    /// key `key` (verified by the store), is taken (`Readings::deletes`): an entry taken on its
    /// own signature is admitted by its commit, where it is a held role-entry commit.
    pub fn store_deletes(&mut self, g: &Tid, key: &osis_crypto::VerifyingKey, by: crate::sync::Admitted) -> Result<bool> {
        let by = match by {
            crate::sync::Admitted::Key(k) => Admits::Key(k),
            crate::sync::Admitted::Blob(b) => match self.blob_commit(&b) {
                Some(c) if self.role_commit(&c) => Admits::Commit(c),
                _ => Admits::Record,
            },
        };
        Ok(self.readings()?.deletes(g, key, &by))
    }

    /// `g`'s head here judged by its readings (`Readings::head`, spec/sync-store.md §3 Head).
    /// Derived once per write of what it reads (`Core::unit_heads`), a destroyed thing's too.
    pub fn unit_head(&mut self, g: &Tid) -> Result<Option<crate::sync::UnitHead>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.unit_heads, g, |e| {
            let Some(o) = in_view(|| e.read(|tx| crate::per_unit::heads::unit_head_now(tx, g)))? else { return Ok(None) };
            let readings = e.readings()?;
            Ok(Some(crate::sync::UnitHead { head: Arc::new(readings.head(g, (*o.head).clone())), established: o.established }))
        })
    }

    /// The view (`Readings`), derived once per write of what its walks and trials read
    /// (`Core::readings`).
    pub(crate) fn readings(&mut self) -> Result<Arc<Readings>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.readings, &(), |e| in_view(|| e.readings_now()).map(Arc::new))
    }

    /// `holder`'s role on `g` by `g`'s readings: the highest any gives it (spec/sync-opens.md §4
    /// What a request is answered, §6 Served out).
    pub(crate) fn view_role(&mut self, g: &Tid, holder: &Tid) -> Result<Option<osis_base::Role>> {
        Ok(match self.readings()?.of(g) {
            Some(rs) => rs.iter().filter_map(|r| r.roles.get(holder).copied()).max(),
            None => self.core.role_now(holder, g),
        })
    }

    /// `g`'s epoch lineage in each of its readings (spec/sync-opens.md §6: an outdated open is
    /// served its epoch's superseding entries in every reading).
    pub(crate) fn view_lineages(&mut self, g: &Tid) -> Result<Vec<crate::sync::set::Lineage>> {
        Ok(match self.readings()?.of(g) {
            Some(rs) => rs.iter().map(|r| r.lineage.clone()).collect(),
            None => self.core.epochs(g).map(|ep| crate::sync::set::Lineage::of(&ep)).into_iter().collect(),
        })
    }

    /// Whether held commit `c` gives anything held (`Meta::gives`; spec/validity.md §4 What
    /// gives), by the readings of the things it has role entries on: where one is listed, on some
    /// reading of it.
    pub fn gives(&mut self, c: &CommitId) -> Result<bool> {
        let Some(m) = self.core.ix.commits.get(c) else { return Ok(false) };
        let things: Vec<Tid> = m.view.aspects.iter().map(|a| a.tid).collect();
        let readings = self.readings()?;
        let listed: Vec<&[Reading]> = things.iter().filter_map(|t| readings.of(t)).collect();
        if listed.is_empty() {
            return Ok(self.core.ix.commits.get(c).is_some_and(|m| m.gives()));
        }
        Ok(listed.iter().any(|rs| rs.iter().any(|r| r.gives.contains(c))))
    }

    /// `readings` derived anew: per thing kept unread that fights reach, grouped by the fights
    /// reaching it (`State::fights_reaching`), a trial per side of them that the side's walk does
    /// not skip (`State::side_walks`); per thing, the readings of the sides whose walk gives this
    /// node's things sync there (`rotation::role_here_in`), distinct, else its own reading alone.
    /// Cost: a trial per side per group, only where a fight reaches a thing kept unread.
    fn readings_now(&mut self) -> Result<Readings> {
        if self.core.fights().is_empty() {
            return Ok(Readings::default());
        }
        let mut groups: BTreeMap<Arc<Vec<Fight>>, Vec<Tid>> = BTreeMap::new();
        let held: Vec<Tid> = self.core.ix.secrets.keys().copied().filter(|g| self.core.holds_sync_alone(g)).collect();
        for g in held {
            let fights = self.core.fights_reaching(&g);
            if !fights.is_empty() {
                groups.entry(fights).or_default().push(g);
            }
        }
        let mut out = Readings::default();
        for (fights, unread) in groups {
            let own = self.read(|tx| trial_reading(tx, &unread))?;
            let walks = self.core.side_walks(&fights);
            let mut per: BTreeMap<Tid, Vec<Reading>> = BTreeMap::new();
            for w in walks.iter() {
                let served: Vec<Tid> = unread.iter().filter(|g| crate::rotation::role_here_in(&self.core, w, g) >= Some(osis_base::Role::Sync)).copied().collect();
                if served.is_empty() {
                    continue;
                }
                let trial: Vec<(WriteId, Holder, bool)> = fights.iter().zip(&w.trust).map(|((op, h, _), t)| (*op, *h, *t)).collect();
                let r = self.trial_sides(&trial, |tx| trial_reading(tx, &served))??;
                for (g, (head, keys, gives, lineage)) in r {
                    let roles = roles_on(&self.core, w, &g);
                    let x = Reading { head, keys, gives, lineage, roles };
                    let rs = per.entry(g).or_default();
                    if !rs.contains(&x) {
                        rs.push(x);
                    }
                }
            }
            for g in &unread {
                let rs = per.remove(g).unwrap_or_default();
                let rs = match rs.is_empty() {
                    false => rs,
                    true => {
                        let (head, keys, gives, lineage) = own.get(g).cloned().ok_or(Error::Misuse("own reading"))?;
                        vec![Reading { head, keys, gives, lineage, roles: roles_on(&self.core, self.core.timelines(), g) }]
                    }
                };
                out.things.insert(*g, rs);
            }
        }
        Ok(out)
    }
}

impl crate::engine::State {
    /// `Engine::disputes`.
    pub(crate) fn disputes(&self, max: usize) -> (Vec<DisputeInfo>, usize) {
        let mut out: BTreeMap<(WriteId, Holder), DisputeInfo> = BTreeMap::new();
        let mut tl: osis_perm::Timeline = (**self.timelines()).clone();
        let open = tl.disputes();
        let left = open.len().saturating_sub(max);
        for op in open.into_iter().take(max) {
            let Some((author, holder, target)) = tl.grant_op(&op) else { continue };
            out.insert((op, holder), DisputeInfo { commit: op.0, op: op.1, holder, target, author, side: self.sides.get(op, holder) });
        }
        for ((op, holder), side) in self.sides.map.iter() {
            if out.contains_key(&(*op, *holder)) {
                continue;
            }
            if let Some((author, h, target)) = tl.grant_op(op).filter(|x| x.1 == *holder) {
                out.insert((*op, *holder), DisputeInfo { commit: op.0, op: op.1, holder: h, target, author, side: *side });
            }
        }
        (out.into_values().collect(), left)
    }
}

/// Reads the record at open and gives the walk its trust set before anything is evaluated.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    if let Some(b) = tx.txn.get_local(records::SIDES)? {
        tx.core.sides = Sides::decode(&b)?;
        let trust = tx.core.sides.trust();
        if !trust.is_empty() {
            tx.core.timelines_mut().change(|t| t.set_trust(&trust));
        }
    }
    Ok(())
}

impl crate::engine::Engine {
    /// The disputes this node knows: the open ones (trusting a removal closes its dispute: the
    /// walk then applies it), and every side recorded whose removal is still held, each with the
    /// side taken here; at most `max` open ones are listed: (disputes, those left out). Reads a
    /// copy of the timeline (each candidate's trust is switched on and back).
    pub fn disputes(&self, max: usize) -> (Vec<DisputeInfo>, usize) {
        self.core.disputes(max)
    }

    /// Takes a side in the dispute over grant write `op` of `commit` lowering `holder`: trust
    /// it (the author's side) or not (the walk's). Stays until chosen again or R is forgotten.
    /// One input move (`choose_in`): the transaction leaves the node reading the side chosen.
    /// `UnknownCommit` when no held grant write is that.
    pub fn choose(&mut self, commit: CommitId, op: u32, holder: Holder, trust: bool) -> Result<()> {
        let w = self.dispute_op(commit, op, holder)?;
        self.run(|tx| choose_in(tx, &[(w, holder, trust)]))
    }

    /// `f` of this node's state with the sides `sides` taken as `choose` takes them, all of it
    /// undone after: a trial switch, reading another side's state (notes/forks-principle.md, The
    /// store). Invariant: nothing of the trial stays (the transaction rolls back, and what
    /// `apply::take_in` took from the waits and the held set's queues is put back), so a trial
    /// changes no reading.
    pub(crate) fn trial_sides<T>(&mut self, sides: &[(WriteId, Holder, bool)], f: impl FnOnce(&mut Tx<'_>) -> T) -> Result<T> {
        let waits = self.core.waits.clone();
        let pend = self.core.pend.clone();
        let drops = self.core.drops.clone();
        let queues = self.core.ix.held.queues();
        let mut out = None;
        let r = self.run(|tx| {
            choose_in(tx, sides)?;
            out = Some(f(tx));
            // rolled back
            Err::<(), _>(Error::Misuse("trial"))
        });
        self.core.waits = waits;
        self.core.pend = pend;
        self.core.drops = drops;
        self.core.ix.held.requeue(queues);
        match (out, r) {
            (Some(v), _) => Ok(v),
            (None, Err(e)) => Err(e),
            (None, Ok(())) => Err(Error::Misuse("trial")),
        }
    }

    /// Grant write `op` of `commit`, if it lowers `holder`.
    fn dispute_op(&self, commit: CommitId, op: u32, holder: Holder) -> Result<WriteId> {
        let w = WriteId(commit, op);
        match self.core.timelines().grant_op(&w) {
            Some((_, h, _)) if h == holder => Ok(w),
            _ => Err(Error::UnknownCommit(commit)),
        }
    }
    /// Takes a side, `trust` or not, in the dispute listed `n`th (wrapping), as a user choosing
    /// it would (engine tests switching at random); false where none is listed.
    #[cfg(test)]
    pub(crate) fn choose_listed(&mut self, n: u64, trust: bool) -> bool {
        let (ds, _) = self.disputes(usize::MAX);
        let Some(d) = (!ds.is_empty()).then(|| &ds[(n % ds.len() as u64) as usize]) else { return false };
        self.choose(d.commit, d.op, d.holder, trust).unwrap_or_else(|e| panic!("choose: {e:?}"));
        true
    }
    /// Takes the side trusting lowering `c` (engine tests switching sides of a fight): the walk's
    /// side first in every dispute listed, then trust in the dispute over `c` if one is listed
    /// (none: the walk applies `c` with nothing trusted).
    #[cfg(test)]
    pub(crate) fn side_with(&mut self, c: CommitId) {
        let (ds, _) = self.disputes(usize::MAX);
        if !ds.iter().any(|d| d.commit == c) {
            for d in &ds {
                self.choose(d.commit, d.op, d.holder, false).unwrap_or_else(|e| panic!("choose: {e:?}"));
            }
        }
        if let Some((op, holder)) = self.dispute_of(c) {
            self.choose(c, op, holder, true).unwrap_or_else(|e| panic!("choose: {e:?}"));
        }
    }
    /// The grant write and holder of the dispute listed over commit `c`.
    #[cfg(test)]
    pub(crate) fn dispute_of(&self, c: CommitId) -> Option<(u32, Holder)> {
        self.disputes(usize::MAX).0.into_iter().find(|d| d.commit == c).map(|d| (d.op, d.holder))
    }
    /// The side recorded in the dispute listed over commit `c`.
    #[cfg(test)]
    pub(crate) fn side_of(&self, c: CommitId) -> Option<Side> {
        self.disputes(usize::MAX).0.into_iter().find(|d| d.commit == c).and_then(|d| d.side)
    }
    /// Takes a side, `trust` or not, in every dispute listed.
    #[cfg(test)]
    pub(crate) fn choose_every(&mut self, trust: bool) {
        let (ds, _) = self.disputes(usize::MAX);
        for d in ds {
            self.choose(d.commit, d.op, d.holder, trust).unwrap_or_else(|e| panic!("choose: {e:?}"));
        }
    }
    /// Takes the walk's side in every dispute held where this node trusts the author, as a user
    /// choosing it would (engine tests settling under the walk). How many sides changed.
    #[cfg(test)]
    pub(crate) fn take_walk_sides(&mut self) -> usize {
        let (ds, _) = self.disputes(usize::MAX);
        let trusted: Vec<DisputeInfo> = ds.into_iter().filter(|d| d.side.is_some_and(|s| s.trust)).collect();
        for d in &trusted {
            self.choose(d.commit, d.op, d.holder, false).unwrap_or_else(|e| panic!("choose: {e:?}"));
        }
        trusted.len()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::flows::Lowering;
    use crate::local_peer::LocalPeer;
    use crate::rotation::tests::{grant, synced, target_thing};
    use osis_base::{Role, Tid};

    // notes/forks-principle.md, The store (`SIDES_MAX`, a resource bound): the sides a store
    // tries are every assignment of trust to its fights, those trusting fewest first, distinct;
    // past the bound the side trusting none and each trusting one fight are still tried.
    #[test]
    fn the_sides_tried_trust_fewest_first_up_to_the_bound() {
        let three = super::assignments(3);
        assert_eq!(three.len(), 8);
        assert!(three.windows(2).all(|w| w[0].iter().filter(|x| **x).count() <= w[1].iter().filter(|x| **x).count()));
        assert_eq!(three.iter().collect::<std::collections::BTreeSet<_>>().len(), 8, "distinct");
        let many = super::assignments(20);
        assert_eq!(many.len(), super::SIDES_MAX);
        assert!(many[..21].iter().all(|a| a.iter().filter(|x| **x).count() <= 1), "none, then each fight alone");
    }

    // spec/sync-store.md §6 Delete (one side has the signing key at its head and takes the
    // entry); notes/forks-principle.md, The store: sides a and b of g, each with its own head
    // write key. A Delete under a's key takes an entry admitted by a key a takes or by a role
    // commit giving on a, never one only b takes; an entry no side takes, or a record blob, goes
    // under either key. Failed with an unstamped entry (a deposit, a role entry) taken by every
    // side.
    #[test]
    fn a_side_deletes_what_it_takes() {
        use super::{Admits, Reading, Readings};
        use osis_crypto::{RoleKey, role_key};
        let key = |n: u8| role_key(RoleKey::Write, &osis_crypto::Secret32::random(&mut osis_crypto::SeededRng::from_u64(u64::from(n)))).verifying_key();
        let g = Tid::from_bytes([7; osis_base::format::TID_LEN]);
        let (ka, kb) = (key(1), key(2));
        let (ca, cb, none) = (osis_base::CommitId([1; 32]), osis_base::CommitId([2; 32]), osis_base::CommitId([3; 32]));
        let side = |k: osis_crypto::VerifyingKey, c: osis_base::CommitId| Reading { head: osis_blob::Head::new(g, Vec::new(), vec![k]), keys: [k.to_bytes()].into(), gives: [c].into(), lineage: Default::default(), roles: Default::default() };
        let mut sides = Readings::default();
        sides.things.insert(g, vec![side(ka, ca), side(kb, cb)]);
        assert!(sides.deletes(&g, &ka, &Admits::Key(ka.to_bytes())) && sides.deletes(&g, &ka, &Admits::Commit(ca)), "what a takes");
        assert!(!sides.deletes(&g, &ka, &Admits::Key(kb.to_bytes())), "a key only b takes");
        assert!(!sides.deletes(&g, &ka, &Admits::Commit(cb)), "a role commit giving only on b");
        assert!(sides.deletes(&g, &ka, &Admits::Commit(none)) && sides.deletes(&g, &kb, &Admits::Key([9; 32])), "what no side takes");
        assert!(sides.deletes(&g, &kb, &Admits::Record), "a record blob");
        assert!(Readings::default().deletes(&g, &ka, &Admits::Key(kb.to_bytes())), "no fight: any head key");
    }

    /// Admins H (peer 1) and X (peer 2) of g (peer 0's); X removes H, every peer holding it.
    fn removed_h() -> (LocalPeer, Tid, Vec<Tid>) {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for i in [1, 2] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Admin)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
        lp.sync_all().unwrap();
        (lp, g, tids)
    }

    // spec/validity.md §5.2 Sides (Its own; No order): H, holding X's removal of it, writes its
    // counter-removal of X, its list leaving X's removal out (The list). H records its own
    // lowering trusted, so its seeds take X's removal and H stands. Peer 0 held X's removal
    // before H's: it records nothing, the dispute told with no side, and reads the walk's side.
    // As roles-model `a_remover_sides_with_its_own_removal`.
    #[test]
    fn a_remover_sides_with_its_own_counter_removal() {
        let (mut lp, g, tids) = removed_h();
        assert!(!lp.peers[1].engine.roster(&g).contains_key(&tids[1]), "H removed at H");
        lp.advance(1_000);
        // the writer's check refuses a removed admin's lowering: written past it
        let mut m = crate::Mutation::new();
        lp.peers[1].engine.run(|tx| crate::flows::grants::removal(tx, &mut m, g, tids[2])).unwrap();
        m.frontier(osis_perm::Frontier::new(Vec::<osis_base::CommitId>::new()));
        m.unchecked();
        lp.peers[1].engine.core.skip_writer_rules = true;
        lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        let e = &mut lp.peers[1].engine;
        let r = e.roster(&g);
        assert!(r.contains_key(&tids[1]) && !r.contains_key(&tids[2]), "H sides with its own removal: {r:?}");
        let (ds, _) = e.disputes(64);
        assert!(ds.iter().any(|d| d.author == tids[1] && d.side.is_some_and(|s| s.trust)), "{ds:?}");
        lp.sync_all().unwrap();
        let r = lp.peers[0].engine.roster(&g);
        assert!(!r.contains_key(&tids[1]) && r.contains_key(&tids[2]), "peer 0: the walk's side: {r:?}");
        let (ds, _) = lp.peers[0].engine.disputes(64);
        assert!(ds.iter().any(|d| d.author == tids[1] && d.side.is_none()), "no order, no side: {ds:?}");
    }

    // notes/store-sides-design.md (`SIDES_MAX`): the fights reaching a thing follow the fights
    // held. Admin pairs (1, 2) and (3, 4) of g each remove each other; peer 0 reads g's fights
    // after the first fight and again after the second. Fails with the fights read outside the
    // memo of those reaching g: the first answer kept.
    #[test]
    fn the_fights_reaching_a_thing_follow_the_fights_held() {
        let mut lp = synced(5);
        let tids: Vec<Tid> = (0..5).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for h in &tids[1..5] {
            lp.peers[0].engine.grant(&g, h, &grant(Role::Admin)).unwrap();
        }
        lp.sync_all().unwrap();
        let fight = |lp: &mut LocalPeer, x: usize, h: usize| {
            lp.advance(1_000);
            lp.peers[x].engine.lower(&g, &Lowering { holder: tids[h], new: None, retain: None }).unwrap();
            lp.advance(1_000);
            let mut m = crate::Mutation::new();
            lp.peers[h].engine.run(|tx| crate::flows::grants::removal(tx, &mut m, g, tids[x])).unwrap();
            m.frontier(osis_perm::Frontier::new(Vec::<osis_base::CommitId>::new()));
            m.unchecked();
            lp.peers[h].engine.core.skip_writer_rules = true;
            lp.peers[h].commit(m).unwrap().unwrap();
            lp.peers[h].engine.core.skip_writer_rules = false;
            lp.sync_all().unwrap();
            lp.peers[0].engine.core.fights_reaching(&g).len()
        };
        let one = fight(&mut lp, 2, 1);
        assert!(one >= 1, "the first fight reaches g");
        let both = fight(&mut lp, 4, 3);
        assert_eq!(both, lp.peers[0].engine.core.fights().len(), "every fight held reaches g");
        assert!(both > one, "the second fight reaches g too");
    }

    // notes/store-sides-design.md (One view): a node's role for keys is its own reading's, raised
    // to sync where some side gives it more, never above. H and X remove each other; peer 3, a
    // reader of g, reads X's side (no order) and X then removes it. On H's side X's removal of
    // peer 3 is void and peer 3 still reads g: peer 3 keeps g at sync, not read. Fails with
    // `role_here` on the own reading alone (none), or a side's role taken whole (read).
    #[test]
    fn a_node_removed_on_its_own_side_keeps_sync_where_another_side_keeps_it() {
        let mut lp = synced(4);
        let tids: Vec<Tid> = (0..4).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for (i, r) in [(1, Role::Admin), (2, Role::Admin), (3, Role::Read)] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(r)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
        lp.sync_all().unwrap();
        lp.advance(1_000);
        let mut m = crate::Mutation::new();
        lp.peers[1].engine.run(|tx| crate::flows::grants::removal(tx, &mut m, g, tids[2])).unwrap();
        m.frontier(osis_perm::Frontier::new(Vec::<osis_base::CommitId>::new()));
        m.unchecked();
        lp.peers[1].engine.core.skip_writer_rules = true;
        lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        lp.sync_all().unwrap();
        assert_eq!(crate::rotation::role_here(&lp.peers[3].engine.core, &g), Some(Role::Read), "peer 3 reads g on X's side");
        lp.advance(1_000);
        lp.peers[2].engine.lower(&g, &Lowering { holder: tids[3], new: None, retain: None }).unwrap();
        lp.sync_all().unwrap();
        let core = &lp.peers[3].engine.core;
        assert_eq!(core.side_role(&g), Some(Role::Read), "H's side keeps peer 3 a reader");
        assert_eq!(crate::rotation::role_here(core, &g), Some(Role::Sync), "sync by H's side, never read");
    }

    // spec/validity.md §4 What gives: what a node keeps is the least set closed under
    // what its kept grant writes are read through. A session writer can reset an entry of its own
    // it has yet to write, so two of its role commits can each read through the other's entry
    // (stood in for here by their index rows). Kept while one is the contested write of a
    // dispute, neither keeps the other once that ends. Fails where a commit gives while a reader
    // gives, judged one at a time.
    #[test]
    fn reads_naming_each_other_keep_nothing_of_themselves() {
        let (mut lp, g, tids) = removed_h();
        // removed, H grants two things of its own anyway (no boxes): peer 0 applies neither
        lp.advance(1_000);
        let mut cs = Vec::new();
        for _ in 0..2 {
            let x = target_thing(&mut lp, 1);
            let mut m = crate::Mutation::new();
            crate::flows::put_grant(&mut m, g, x, &grant(Role::Read)).unwrap();
            m.unchecked();
            lp.peers[1].engine.core.skip_writer_rules = true;
            cs.push(lp.peers[1].commit(m).unwrap().unwrap());
            lp.peers[1].engine.core.skip_writer_rules = false;
        }
        lp.sync_all().unwrap();
        let [a, b] = cs[..] else { panic!("two grants: {cs:?}") };
        let e = &mut lp.peers[0].engine;
        assert!(!e.gives(&a).unwrap() && !e.gives(&b).unwrap(), "neither applies at peer 0");
        let w = osis_perm::WriteId(a, 0);
        e.run(|tx| {
            for (y, x) in [(a, b), (b, a)] {
                tx.core.ix.reads_from.insert(y, x);
                tx.core.ix.read_by.insert(x, y);
            }
            tx.core.sides.set(w, osis_base::Holder::Thing(tids[1]), None);
            tx.core.judge_gives([a]);
            Ok(())
        })
        .unwrap();
        assert!(e.gives(&a).unwrap() && e.gives(&b).unwrap(), "a told, b read through by a");
        e.run(|tx| {
            tx.core.sides.map.remove(&(w, osis_base::Holder::Thing(tids[1])));
            tx.core.judge_gives([a]);
            Ok(())
        })
        .unwrap();
        assert!(!e.gives(&a).unwrap() && !e.gives(&b).unwrap(), "nothing outside the pair gives");
        e.run(|tx| {
            for (y, x) in [(a, b), (b, a)] {
                tx.core.ix.reads_from.remove(&y, &x);
                tx.core.ix.read_by.remove(&x, &y);
            }
            Ok(())
        })
        .unwrap();
    }

    // spec/validity.md §5.4 Fork lowerings: a part signed with no authority applies in no pass,
    // so it joins no fight. H and X read g, then administer it. H removes X (L); X, not having
    // seen L, removes H later (R). Peer 0 holds R first, then L: R is recorded and fights L.
    // H then signs a removal of X stamped while it only read g, its list empty: a lowering
    // ordered before R of a hop R rests on, applied by no pass. Peer 0 defeats L alone. Fails
    // where every held lowering that cannot stand beside a fight joins it.
    #[test]
    fn junk_signed_with_no_authority_joins_no_fight() {
        let mut lp = synced(3);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for i in [1, 2] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Read)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(10_000);
        for i in [1, 2] {
            lp.peers[0].engine.grant(&g, &tids[i], &grant(Role::Admin)).unwrap();
        }
        lp.sync_all().unwrap();
        lp.advance(1_000);
        let l = lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap().commits;
        lp.advance(1_000);
        let r = lp.peers[2].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap().commits;
        for c in &r {
            let pk = lp.peers[2].engine.package(c).unwrap().unwrap();
            lp.deliver(0, &pk).unwrap();
        }
        for c in &l {
            let pk = lp.peers[1].engine.package(c).unwrap().unwrap();
            lp.deliver(0, &pk).unwrap();
        }
        let mut m = crate::Mutation::new();
        lp.peers[1].engine.run(|tx| crate::flows::grants::removal(tx, &mut m, g, tids[2])).unwrap();
        m.frontier(osis_perm::Frontier::new(Vec::<osis_base::CommitId>::new()));
        m.ts = Some(osis_base::Ts::make(osis_base::Time(crate::rotation::tests::T0.0 + 5_000), 0).unwrap());
        m.unchecked();
        lp.peers[1].engine.core.skip_writer_rules = true;
        let junk = lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        let pk = lp.peers[1].engine.package(&junk).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        let e = &mut lp.peers[0].engine;
        assert!(e.core.ix.commits.contains_key(&junk) && !e.gives(&junk).unwrap(), "the junk is held and applies in no pass");
        assert!(e.disputes(64).0.iter().any(|d| d.author == tids[2] && d.side.is_some_and(|s| s.trust)), "R is recorded");
        let defeated: std::collections::BTreeSet<osis_base::CommitId> = e.core.ix.defeated.iter().copied().collect();
        assert_eq!(defeated, l.iter().copied().collect(), "L alone is defeated");
    }
}
