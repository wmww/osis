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

/// What a node keeping units unread judges by every side of the fights it holds
/// (notes/forks-principle.md, The store; spec/sync-store.md §3 Head, §6 Delete),
/// read by one trial switch per side (`Engine::trial_sides`). Empty where no fight reaches a
/// thing kept unread.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoreSides {
    /// Per thing kept unread in a fight's reach, per side reading it differently (this node's own
    /// reading among them): its head there, and what it takes of what admits an entry.
    heads: BTreeMap<Tid, Vec<SideHead>>,
    /// Per such thing, every thing holding a role on it on some side, at the highest role any
    /// side gives it (spec/sync-opens.md §4 What a request is answered, §6 Served out).
    roles: BTreeMap<Tid, BTreeMap<Tid, osis_base::Role>>,
    /// Per such thing, each side's lineage of its read and sync epochs, as it differs from the
    /// others (spec/sync-opens.md §6: an outdated open is served its epoch's superseding
    /// entries on every side).
    lineages: BTreeMap<Tid, Vec<crate::sync::set::Lineage>>,
}

/// A thing's head on one side, and what that side takes of what admits an entry
/// (spec/sync-store.md §6 Delete): the keys of the epochs it takes in (`heads::taken_keys`), and
/// the role-entry commits on the thing that give there.
#[derive(Clone, Debug, PartialEq)]
struct SideHead {
    head: Head,
    keys: BTreeSet<[u8; 32]>,
    gives: BTreeSet<CommitId>,
}

/// What admitted an entry, as a side's judgement reads it: a key, a held role-entry commit, or
/// neither (a record blob, which proves itself and names no epoch: taken by every side).
pub(crate) enum Admits {
    Key([u8; 32]),
    Commit(CommitId),
    Record,
}

impl StoreSides {
    /// `g`'s head judged by every side (spec/sync-store.md §3 Head): every side's head epochs.
    /// `own`, the head of this node's own reading, where no fight reaches `g`.
    pub(crate) fn head(&self, g: &Tid, own: Head) -> Head {
        let Some(hs) = self.heads.get(g) else { return own };
        let sync = hs.iter().flat_map(|h| h.head.sync.iter().cloned()).collect();
        let write = hs.iter().flat_map(|h| h.head.write.iter().copied()).collect();
        Head::new(*g, sync, write)
    }

    /// Whether a Delete of an entry of `g` admitted by `by`, signed under head write key `key`,
    /// is taken (spec/sync-store.md §6 Delete): one side has `key` at its head and takes the
    /// entry, or no side takes it. Invariant (notes/forks-principle.md, The store): a side
    /// deletes only what it takes, so a party removed on one side deletes nothing only the other
    /// takes. With no fight reaching `g`, any head write key.
    pub(crate) fn deletes(&self, g: &Tid, key: &osis_crypto::VerifyingKey, by: &Admits) -> bool {
        let Some(hs) = self.heads.get(g) else { return true };
        let takes = |h: &SideHead| match by {
            Admits::Key(k) => h.keys.contains(k),
            Admits::Commit(c) => h.gives.contains(c),
            Admits::Record => true,
        };
        hs.iter().any(|h| h.head.write.contains(key) && takes(h)) || !hs.iter().any(takes)
    }

    /// `g`'s epoch lineage on each side; none where no fight reaches `g`.
    pub(crate) fn lineages(&self, g: &Tid) -> &[crate::sync::set::Lineage] {
        self.lineages.get(g).map_or(&[], Vec::as_slice)
    }

    /// `holder`'s highest role on `g` on some side; none where no fight reaches `g`.
    pub(crate) fn role(&self, g: &Tid, holder: &Tid) -> Option<osis_base::Role> {
        self.roles.get(g)?.get(holder).copied()
    }
}

/// One side's reading of the things kept unread: per thing its head and what it takes, every
/// thing's effective role on it, and its epoch lineage.
type Reading = BTreeMap<Tid, (SideHead, Arc<BTreeMap<Tid, osis_base::Role>>, crate::sync::set::Lineage)>;

fn reading(tx: &mut Tx<'_>, unread: &BTreeSet<Tid>) -> Result<Reading> {
    let mut heads = BTreeMap::new();
    for g in unread {
        let roles = tx.core.time.at(|now| {
            let (r, until) = tx.core.timelines().roles_now(g, crate::flows::ts_at(now));
            (r, until.map(|u| u.0))
        });
        let lineage = tx.core.epochs(g).map(|ep| crate::sync::set::Lineage::of(&ep)).unwrap_or_default();
        let head = SideHead { head: crate::per_unit::heads::head_of(tx, g)?, keys: crate::per_unit::heads::taken_keys(tx, g)?, gives: role_entries_giving(tx.core, g) };
        heads.insert(*g, (head, roles, lineage));
    }
    Ok(heads)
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

/// The sides tried over `n` fights: each an assignment of trust to every fight, those trusting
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

impl crate::engine::Engine {
    /// The fights held here judged by every side at the things this node keeps unread
    /// (`StoreSides`), derived once per write of what the trials read (`Core::store_sides`).
    /// Whether a Delete of entry `by` of a unit of `g` kept unread here, signed under head write
    /// key `key` (verified by the store), is taken (`StoreSides::deletes`): an entry taken on its
    /// own signature is admitted by its commit, where it is a held role-entry commit.
    pub fn store_deletes(&mut self, g: &Tid, key: &osis_crypto::VerifyingKey, by: crate::sync::Admitted) -> Result<bool> {
        let by = match by {
            crate::sync::Admitted::Key(k) => Admits::Key(k),
            crate::sync::Admitted::Blob(b) => match self.blob_commit(&b) {
                Some(c) if self.role_commit(&c) => Admits::Commit(c),
                _ => Admits::Record,
            },
        };
        Ok(self.store_sides()?.deletes(g, key, &by))
    }

    pub(crate) fn store_sides(&mut self) -> Result<Arc<StoreSides>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.store_sides, &(), |e| e.store_sides_now().map(Arc::new))
    }

    /// `store_sides` derived anew: the fights held (each dispute listed, open or with a side
    /// recorded) whose thing's reach holds a thing kept unread, and over them every side this
    /// node's trust set does not settle: one trial switch per assignment of trust, a side whose
    /// trusted writes the walk does not all apply skipped (they cannot stand beside one another:
    /// a subset of them reads it). Cost: a trial per side, only where a fight reaches a thing kept
    /// unread.
    fn store_sides_now(&mut self) -> Result<StoreSides> {
        if self.core.sides.map.is_empty() {
            return Ok(StoreSides::default());
        }
        let (ds, _) = self.disputes(usize::MAX);
        let (mut fights, mut unread) = (Vec::new(), BTreeSet::new());
        for d in ds {
            let kept: Vec<Tid> = self.core.ix.held.reach(&std::iter::once(d.target).collect()).into_iter().filter(|g| self.core.holds_sync_alone(g)).collect();
            if !kept.is_empty() {
                fights.push((WriteId(d.commit, d.op), d.holder));
                unread.extend(kept);
            }
        }
        if fights.is_empty() {
            return Ok(StoreSides::default());
        }
        let mut readings = vec![self.read(|tx| reading(tx, &unread))?];
        for a in assignments(fights.len()) {
            let sides: Vec<(WriteId, Holder, bool)> = fights.iter().zip(a).map(|((w, h), t)| (*w, *h, t)).collect();
            let r = self.trial_sides(&sides, |tx| {
                if sides.iter().any(|(w, _, t)| *t && !tx.core.timelines().is_applied(w)) {
                    return Ok(None);
                }
                reading(tx, &unread).map(Some)
            })??;
            readings.extend(r);
        }
        let mut out = StoreSides::default();
        for heads in readings {
            for (g, (h, roles, lineage)) in heads {
                let ls = out.lineages.entry(g).or_default();
                if !ls.contains(&lineage) {
                    ls.push(lineage);
                }
                let at = out.heads.entry(g).or_default();
                if !at.contains(&h) {
                    at.push(h);
                }
                let all = out.roles.entry(g).or_default();
                for (t, r) in roles.iter() {
                    let x = all.entry(*t).or_insert(*r);
                    *x = (*x).max(*r);
                }
            }
        }
        Ok(out)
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
        let mut out: BTreeMap<(WriteId, Holder), DisputeInfo> = BTreeMap::new();
        let mut tl: osis_perm::Timeline = (**self.core.timelines()).clone();
        let open = tl.disputes();
        let left = open.len().saturating_sub(max);
        for op in open.into_iter().take(max) {
            let Some((author, holder, target)) = tl.grant_op(&op) else { continue };
            out.insert((op, holder), DisputeInfo { commit: op.0, op: op.1, holder, target, author, side: self.core.sides.get(op, holder) });
        }
        for ((op, holder), side) in self.core.sides.map.iter() {
            if out.contains_key(&(*op, *holder)) {
                continue;
            }
            if let Some((author, h, target)) = tl.grant_op(op).filter(|x| x.1 == *holder) {
                out.insert((*op, *holder), DisputeInfo { commit: op.0, op: op.1, holder: h, target, author, side: *side });
            }
        }
        (out.into_values().collect(), left)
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
        use super::{Admits, SideHead, StoreSides};
        use osis_crypto::{RoleKey, role_key};
        let key = |n: u8| role_key(RoleKey::Write, &osis_crypto::Secret32::random(&mut osis_crypto::SeededRng::from_u64(u64::from(n)))).verifying_key();
        let g = Tid::from_bytes([7; osis_base::format::TID_LEN]);
        let (ka, kb) = (key(1), key(2));
        let (ca, cb, none) = (osis_base::CommitId([1; 32]), osis_base::CommitId([2; 32]), osis_base::CommitId([3; 32]));
        let side = |k: osis_crypto::VerifyingKey, c: osis_base::CommitId| SideHead { head: osis_blob::Head::new(g, Vec::new(), vec![k]), keys: [k.to_bytes()].into(), gives: [c].into() };
        let mut sides = StoreSides::default();
        sides.heads.insert(g, vec![side(ka, ca), side(kb, cb)]);
        assert!(sides.deletes(&g, &ka, &Admits::Key(ka.to_bytes())) && sides.deletes(&g, &ka, &Admits::Commit(ca)), "what a takes");
        assert!(!sides.deletes(&g, &ka, &Admits::Key(kb.to_bytes())), "a key only b takes");
        assert!(!sides.deletes(&g, &ka, &Admits::Commit(cb)), "a role commit giving only on b");
        assert!(sides.deletes(&g, &ka, &Admits::Commit(none)) && sides.deletes(&g, &kb, &Admits::Key([9; 32])), "what no side takes");
        assert!(sides.deletes(&g, &kb, &Admits::Record), "a record blob");
        assert!(StoreSides::default().deletes(&g, &ka, &Admits::Key(kb.to_bytes())), "no fight: any head key");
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
        assert!(!e.gives(&a) && !e.gives(&b), "neither applies at peer 0");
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
        assert!(e.gives(&a) && e.gives(&b), "a told, b read through by a");
        e.run(|tx| {
            tx.core.sides.map.remove(&(w, osis_base::Holder::Thing(tids[1])));
            tx.core.judge_gives([a]);
            Ok(())
        })
        .unwrap();
        assert!(!e.gives(&a) && !e.gives(&b), "nothing outside the pair gives");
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
        assert!(e.core.ix.commits.contains_key(&junk) && !e.gives(&junk), "the junk is held and applies in no pass");
        assert!(e.disputes(64).0.iter().any(|d| d.author == tids[2] && d.side.is_some_and(|s| s.trust)), "R is recorded");
        let defeated: std::collections::BTreeSet<osis_base::CommitId> = e.core.ix.defeated.iter().copied().collect();
        assert_eq!(defeated, l.iter().copied().collect(), "L alone is defeated");
    }
}
