//! What this node writes of keys (spec/keys.md §5-§7): a rotation, the boxes and history its thing
//! lacks, the recording of a derived key, and what it owes of them at an input's end. osis-keys says
//! whom to box and when; here it is given what is held, and its answer goes into a role commit.

use super::open;
use crate::engine::maps::JSet;
use crate::engine::{Engine, Mutation, State, Tx};
use crate::error::{Error, Result};
use crate::flows::Done;
use osis_base::memo::{Effects, Verdicts};
use osis_base::{Actor, ActorKeys, CommitId, CreationRecord, KeyActorId, KeyId, Role, Tid};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_keys::{Earlier, Found, Ground, KeyWriter, Made, Readers, Ring, Rotation, Said, ThingKeys, World};
use osis_schema::Codec;
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What a node owes of the keys of a thing it writes (spec/keys.md §5 When, §6 Re-seal, §7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Owed {
    /// A grant on it past its `until` to finalize (spec/permissions.md §2.3 Finalize).
    finalize: bool,
    rotate: bool,
    /// Boxes or history to add.
    add: bool,
    /// A snapshot of some state behind its key (spec/keys.md §11).
    state: bool,
}

/// The order the table of what is owed runs in among the others (notes/engine-verdicts.md).
pub(crate) const STRATUM: u8 = 6;

/// What follows keys (notes/engine-verdicts.md): memory only, an open judges every thing once.
#[derive(Clone)]
pub(crate) struct Duties {
    /// Per thing a held role commit says keys of, the commits that may open more (`open`).
    pub(crate) opens: Effects<Tid, Vec<CommitId>>,
    /// The things role commits first say keys of; unstarted until the first look.
    pub(super) keyed: Option<osis_base::memo::Feed<Tid>>,
    /// Per thing held read, what is owed; none before the first reading.
    owed: Option<Verdicts<Tid, Owed>>,
    /// The statements owed (`closure::used`); none before the first reading.
    pub(crate) stated: Option<crate::closure::used::Table>,
}

impl Default for Duties {
    fn default() -> Duties {
        Duties { opens: Duties::opens(), keyed: None, owed: None, stated: None }
    }
}

impl Duties {
    pub(crate) fn opens() -> Effects<Tid, Vec<CommitId>> {
        Effects::new("keys: may open")
    }
    /// What is owed of each thing's keys, as last judged (tests).
    pub(crate) fn standing(&self) -> Vec<(String, String)> {
        self.owed.as_ref().map(Verdicts::standing).unwrap_or_default()
    }
    fn table(read: &JSet<Tid>) -> Verdicts<Tid, Owed> {
        Verdicts::new("keys: owed", STRATUM, read.feed(), read.removals()).with(read.iter().copied())
    }
}

impl State {
    /// What this node owes of `t`'s keys now. An actor alone is rotated and finalized unasked: any
    /// other thing waits for its next write. All of it waits for a pass under way that may bring
    /// what makes it needless.
    fn keys_owed(&self, t: &Tid) -> Owed {
        // a thing of a derived key, no actor: its boxes and rotations are its mint admin's. Asked first, as who
        // reads it is whoever reads that actor, and an account's change would judge all its things
        if !self.is_actor(t) && self.derives_from(t).is_some() && self.states_behind(t).is_empty() {
            return Owed::default();
        }
        if !self.writes_keys(t) {
            return Owed::default();
        }
        let actor = self.is_actor(t);
        let finalize = actor && !self.finalizable(t).is_empty();
        let rotate = actor && self.rotation_why(t).is_some();
        let add = self.derives_from(t).is_none() && (!self.boxes_missing(t).is_empty() || !self.history_missing(t).is_empty());
        let owed = |ak: &osis_base::Ak| self.ix.resnapshots_owed.contains_key(&(*t, ak.clone()));
        let state = self.states_behind(t).iter().any(|(ak, _)| !owed(ak));
        let owed = Owed { finalize, rotate, add, state };
        // nothing on partial evidence. Read last, only where something is owed: a pass begins and ends with every
        // delivery, and would judge every thing again
        match owed == Owed::default() || self.flights.none() || self.complete_pass(t) {
            true => owed,
            false => Owed::default(),
        }
    }

    /// The keys held of `t` that are no tip, no tip carries, and some current key held may carry
    /// (spec/keys.md §7).
    fn history_missing(&self, t: &Tid) -> BTreeSet<KeyId> {
        let keys = self.thing_keys(t);
        let tips = keys.tips();
        let at: Vec<(u64, BTreeSet<Ground>)> = keys.current().iter().filter(|k| self.read_key(t, k).is_some()).map(|k| (self.key_floor(t, k), self.rests_of(t, k))).collect();
        let lost = |k: &KeyId| !tips.contains(k) && !tips.iter().any(|x| keys.carries(x, k)) && self.read_key(t, k).is_some();
        self.earlier_keys(t, &keys).into_iter().filter(lost).filter(|k| at.iter().any(|(f, e)| self.key_floor(t, k) >= *f && self.may_carry(t, k, e))).collect()
    }

    /// The keys of `t` known besides the current ones: those its records and headers name, those derived
    /// before it was boxed, and those a held section names.
    fn earlier_keys(&self, t: &Tid, keys: &ThingKeys) -> BTreeSet<KeyId> {
        let mut out = keys.known();
        out.extend(self.derived_keys(t).keys());
        out.extend(self.sections_under(t));
        out
    }

    /// The keys of `t` a held section is sealed under.
    fn sections_under(&self, t: &Tid) -> BTreeSet<KeyId> {
        self.ix.opened_under.by().run(crate::engine::thing_run(t), (*t, KeyId([0; 32]))..).take_while(|(k, _)| k.0 == *t).map(|(k, _)| k.1).collect()
    }

    /// The things granted read or above on `t` that are closed: a key made now says so.
    pub(super) fn closed_readers(&self, t: &Tid) -> BTreeSet<Tid> {
        let on = self.timelines().on(t).map(|on| on.grants_of_closed()).unwrap_or_default();
        on.into_iter().filter(|(_, g)| g.role >= Role::Read && !g.says_retain()).map(|x| x.0).collect()
    }

    /// The public keys of the key actors among `readers`.
    fn public_keys(&self, readers: &Readers) -> BTreeMap<KeyActorId, ActorKeys> {
        let ids = readers.keys().filter_map(|a| if let Actor::Key(k) = a { Some(*k) } else { None });
        ids.filter_map(|k| Some((k, self.keys_of(&k)?.clone()))).collect()
    }
}

/// One role commit's writes on the keys of one thing, as they are made.
pub(crate) struct KeyWrite {
    thing: Tid,
    readers: Readers,
    closed: BTreeSet<Tid>,
    world: World,
    ring: Ring,
    key_actors: BTreeMap<KeyActorId, ActorKeys>,
    /// What each actor's boxes are named by (`osis_keys::BoxSecret`).
    secrets: BTreeMap<Actor, [u8; 32]>,
    earlier: BTreeSet<KeyId>,
    /// Which of `earlier` a key of these ends may carry.
    allowed: BTreeSet<KeyId>,
    pub(crate) made: Made,
}

impl KeyWrite {
    /// On `t`, `change` made to its reading actors: those a commit's own grant writes add and remove.
    pub(crate) fn new(st: &State, t: Tid, change: impl FnOnce(&mut Readers)) -> KeyWrite {
        KeyWrite::at(st, t, change, &st.rests_now(&t))
    }

    /// The same of an entry added at a key resting on `ends`.
    fn at(st: &State, t: Tid, change: impl FnOnce(&mut Readers), ends: &BTreeSet<Ground>) -> KeyWrite {
        let mut readers = Readers::clone(&st.key_readers(&t));
        change(&mut readers);
        let world = st.key_world(readers.keys().filter_map(Actor::thing).chain([t]).chain(st.mint_admin(&t)), |x| st.thing_keys(x));
        let earlier = st.earlier_keys(&t, &st.thing_keys(&t));
        let allowed = earlier.iter().filter(|k| st.may_carry(&t, k, ends)).copied().collect();
        let closed = st.closed_readers(&t);
        let named = readers.keys().copied().chain(closed.iter().copied().chain(st.mint_admin(&t)).map(Actor::Thing));
        let secrets = named.filter_map(|a| Some((a, st.box_secret(&t, &a)?))).collect();
        KeyWrite { secrets, key_actors: st.public_keys(&readers), closed, ring: st.ring_for(&t), thing: t, readers, world, earlier, allowed, made: Made::default() }
    }

    /// `secret` is that of the grant of `actor` written beside.
    pub(crate) fn grants(&mut self, actor: Actor, secret: [u8; 32]) {
        self.secrets.entry(actor).or_insert(secret);
    }

    /// The thing is made here, by record `rec`.
    pub(crate) fn mints(&mut self, rec: &CreationRecord) {
        self.grants(rec.actor(), osis_keys::record_secret(rec.nonce()));
    }

    /// `keys` are those of a key actor granted here for the first time.
    pub(crate) fn knows(&mut self, keys: ActorKeys) {
        self.key_actors.insert(keys.id(), keys);
    }

    fn with<T>(&mut self, tx: &mut Tx<'_>, f: impl FnOnce(&mut KeyWriter<'_>, &mut Made) -> std::result::Result<T, osis_keys::Error>) -> Result<T> {
        let allowed = &self.allowed;
        let allows = |k: &KeyId| allowed.contains(k);
        let mut w = KeyWriter { thing: self.thing, world: &self.world, ring: &mut self.ring, key_actors: &self.key_actors, secrets: &self.secrets, earlier: Earlier { written: &self.earlier, allowed: &allows }, rng: &mut *tx.rng };
        Ok(f(&mut w, &mut self.made)?)
    }

    /// A new key, superseding every current one; `anew`: for a grant without history. Its `n`.
    pub(crate) fn rotate(&mut self, tx: &mut Tx<'_>, anew: bool) -> Result<u64> {
        let (readers, closed) = (self.readers.clone(), self.closed.clone());
        let (id, made) = self.with(tx, |w, _| w.rotate(Rotation { readers: &readers, closed: &closed, anew }))?;
        let n = made.keys.records.get(&id).map_or(1, |r| r.n);
        self.made = merged(std::mem::take(&mut self.made), made);
        Ok(n)
    }

    /// Records the derived key of a thing read so far through mint admin `m` alone
    /// (spec/keys.md §2 Freezing): what `box_at` boxes at is then that key.
    pub(crate) fn freeze(&mut self, tx: &mut Tx<'_>, m: &Tid) -> Result<()> {
        let base = self.world.get(m).and_then(|k| k.newest()).ok_or(Error::Misuse("the mint admin's keys are not held"))?;
        self.with(tx, |w, out| w.freeze(out, m, &base))?;
        let boxes = self.made.secrets.boxes.keys().copied().collect();
        let names = osis_keys::Names::read(&self.made.keys, &boxes, self.secrets.iter().map(|(a, s)| (*a, *s)), |_| Arc::new([base].into()));
        let said = Said::of(CommitId([0; 32]), &[], &self.made.keys, &boxes, &names, Found::default());
        let keys = Arc::make_mut(self.world.entry(self.thing).or_default());
        keys.add(&said, true, |_, _| true);
        Ok(())
    }

    /// Boxes `actor` at every tip held that lacks it, its floor permitting.
    pub(crate) fn box_at(&mut self, tx: &mut Tx<'_>, actor: &Actor) -> Result<()> {
        let floor = self.readers.get(actor).copied().unwrap_or(0);
        let boxed = |k: &KeyId| self.world.get(&self.thing).is_some_and(|t| t.boxes.get(k).is_some_and(|b| b.iter().any(|b| b.0 == *actor)));
        let seals: Vec<_> = osis_keys::granted(&self.world, &self.thing, actor, floor, |k| self.ring.holds(&self.thing, k)).into_iter().filter(|s| !boxed(&s.key)).collect();
        self.with(tx, |w, out| w.boxes(out, seals))
    }

    /// Puts what was made into `m`, whose commit then takes the key this node made.
    pub(crate) fn put(self, m: &mut Mutation) -> Result<Ring> {
        let entry = |field: u64, k: osis_base::Value, v: osis_base::Value| PathOp { path: vec![PathSeg::Field(field), PathSeg::Key(k)], op: Op::Put(v) };
        let t = self.thing;
        m.supersedes = self.made.supersedes;
        for (k, r) in &self.made.keys.records {
            m.op(t, &ct::KEYS, entry(0, k.to_value(), r.to_value()))?;
        }
        for (k, to) in &self.made.keys.sealed_to {
            m.op(t, &ct::KEYS, entry(1, k.to_value(), to.to_value()))?;
        }
        for (k, c) in &self.made.keys.carries {
            m.op(t, &ct::KEYS, entry(2, k.to_value(), c.to_value()))?;
        }
        for (k, b) in &self.made.secrets.boxes {
            m.op(t, &ct::SECRETS, entry(0, k.to_value(), b.clone()))?;
        }
        for (k, h) in &self.made.secrets.history {
            m.op(t, &ct::SECRETS, entry(1, k.to_value(), h.to_value()))?;
        }
        Ok(self.ring)
    }
}

/// Both parts in one: they write at different keys but for a frozen key's boxes.
fn merged(mut a: Made, b: Made) -> Made {
    a.supersedes.extend(b.supersedes);
    a.keys.records.extend(b.keys.records);
    a.keys.sealed_to.extend(b.keys.sealed_to);
    a.keys.carries.extend(b.keys.carries);
    a.secrets.boxes.extend(b.secrets.boxes);
    a.secrets.history.extend(b.secrets.history);
    a
}

/// Commits `m` on `w`'s thing with what `w` made, and holds the key it made.
pub(crate) fn commit(tx: &mut Tx<'_>, mut m: Mutation, w: KeyWrite, done: &mut Done) -> Result<()> {
    let t = w.thing;
    let ring = w.put(&mut m)?;
    done.add(Engine::commit_tx(tx, m)?);
    open::hold(tx, &t, &ring);
    Ok(())
}

/// Rotates `t` (spec/keys.md §5), superseding what this node holds current there.
pub(crate) fn rotate(tx: &mut Tx<'_>, t: Tid, done: &mut Done) -> Result<()> {
    osis_base::costs::count("keys: rotations", 1);
    let mut w = KeyWrite::new(&tx.core.st, t, |_| ());
    w.rotate(tx, false)?;
    commit(tx, Mutation::new(), w, done)
}

/// Makes `t` an actor (spec/keys.md §5), `rec` its record where it is new: with a rotation where its key
/// is derived, as every thing's is that was minted with a thing, and for one minted with a key actor
/// its first key.
pub(crate) fn make_actor(tx: &mut Tx<'_>, t: Tid, rec: Option<CreationRecord>, done: &mut Done) -> Result<()> {
    let mut m = Mutation::new();
    m.op(t, &ct::ACTOR, PathOp { path: Vec::new(), op: Op::Replace(true.to_value()) })?;
    let keyed = rec.is_none() && tx.core.derives_from(&t).is_none();
    let minted = rec.clone();
    if let Some(rec) = rec {
        m.create(rec);
    }
    if keyed {
        done.add(Engine::commit_tx(tx, m)?);
        return Ok(());
    }
    let mut w = KeyWrite::new(&tx.core.st, t, |r| r.extend(minted.iter().map(|r| (r.actor(), 0))));
    if let Some(r) = &minted {
        w.mints(r);
    }
    w.rotate(tx, false)?;
    commit(tx, m, w, done)
}

/// Before this node encrypts under `t`'s key (spec/keys.md §5): the rotation due of it, or of the mint
/// admin its key derives from, with the finalizes owed first. `Err` where it may not make it.
pub(crate) fn ready(tx: &mut Tx<'_>, t: Tid, done: &mut Done) -> Result<()> {
    let at = tx.core.derives_from(&t).unwrap_or(t);
    if tx.core.writes_keys(&at) {
        finalize(tx, at, done)?;
        if tx.core.rotation_why(&at).is_some() {
            rotate(tx, at, done)?;
        }
    }
    match tx.core.may_encrypt(&t) {
        true => Ok(()),
        false => Err(Error::Misuse("no key to write under until a rotation is made")),
    }
}

fn finalize(tx: &mut Tx<'_>, t: Tid, done: &mut Done) -> Result<()> {
    let ended = tx.core.finalizable(&t);
    match ended.is_empty() {
        true => Ok(()),
        false => crate::flows::grants::finalize_in(tx, t, &ended, done),
    }
}

/// The boxes and history `t` lacks that this node may add, in one commit.
fn add(tx: &mut Tx<'_>, t: Tid, done: &mut Done) -> Result<()> {
    let st = &tx.core.st;
    let (seals, lost) = (st.boxes_missing(&t), st.history_missing(&t));
    // the entry goes at the newest current key held that may carry one
    let keys = st.thing_keys(&t);
    let mut at: Vec<(u64, KeyId)> = keys.current().into_iter().filter(|k| st.read_key(&t, k).is_some()).filter_map(|k| Some((keys.records.get(&k)?.n, k))).collect();
    at.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let ends = at.iter().map(|(_, k)| st.rests_of(&t, k)).find(|e| lost.iter().any(|k| st.may_carry(&t, k, e))).unwrap_or_default();
    let mut w = KeyWrite::at(st, t, |_| (), &ends);
    w.with(tx, |w, out| w.boxes(out, seals))?;
    if let Some(h) = w.with(tx, |w, _| w.add_history())? {
        w.made = merged(std::mem::take(&mut w.made), h);
    }
    if w.made == Made::default() {
        return Ok(());
    }
    commit(tx, Mutation::new(), w, done)
}

/// Writes all this node owes of keys, then what that makes it owe, rotations before boxes
/// (spec/keys.md §5: so things that read each other come to rest). What fails is that thing's alone
/// and tried again at the next input's end, and so is what does not come to rest: nothing anyone writes has a node
/// rotate a thing without end, or stops what it owes of another.
///
/// Invariant: all of it goes in the caller's one transaction, so a ring written through one of its own
/// is never left half done.
pub(crate) fn finish(tx: &mut Tx<'_>, done: &mut Done) -> Result<()> {
    crate::closure::used::settle(tx, done)?;
    let mut failed: BTreeSet<Tid> = BTreeSet::new();
    let mut guards: BTreeMap<Tid, osis_base::loop_guard::LoopGuard<Owed>> = BTreeMap::new();
    loop {
        open::settle(tx)?;
        let owed = owed(tx);
        let mut next = owed.iter().filter(|(t, _)| !failed.contains(t));
        let Some((t, o)) = next.clone().find(|(_, o)| o.finalize || o.rotate).or_else(|| next.next()).copied() else { return Ok(()) };
        // a thing is owed something again only as another it reads or is read by moves
        let guard = guards.entry(t).or_insert_with(|| osis_base::loop_guard::LoopGuard::new("keys::act::finish (what is owed of one thing's keys)"));
        if let Err(e) = guard.round(o, || (4 * owed.len() as u64 + 16, format!("{} things owed", owed.len()))) {
            tx.core.events.notify(crate::Note::uncommitted(vec![t], e.0), tx.core.mono);
            failed.insert(t);
            continue;
        }
        let mut wrote = Done::default();
        let r = tx.step(crate::engine::Step::Keys, |tx| match o {
            Owed { finalize: true, .. } => finalize(tx, t, &mut wrote),
            Owed { rotate: true, .. } => rotate(tx, t, &mut wrote),
            Owed { add: true, .. } => add(tx, t, &mut wrote),
            _ => crate::retention::resnapshots::owe_state(tx, &t),
        });
        match r {
            Err(e) if e.is_store() => return Err(e),
            Err(_) => drop(failed.insert(t)),
            // nothing came of it: not owed again here
            Ok(()) if wrote.commits.is_empty() => {
                failed.insert(t);
            }
            Ok(()) => done.extend(wrote),
        }
    }
}

/// The things this node owes something of, as judged now.
fn owed(tx: &mut Tx<'_>) -> Vec<(Tid, Owed)> {
    let mut t = tx.core.duties.owed.take().unwrap_or_else(|| Duties::table(tx.core.ix.closure.read_set()));
    let due = t.due(tx, |tx, t| tx.core.ix.closure.reads_now(t), |tx, t| tx.core.st.keys_owed(t), |_, _, o| *o == Owed::default());
    let out = due.into_iter().filter_map(|k| Some((k, t.verdict(&k)?))).collect();
    tx.core.duties.owed = Some(t);
    out
}

/// Whether anything may be owed (`finish`).
pub(crate) fn may_be_due(core: &crate::engine::Core) -> bool {
    core.duties.owed.as_ref().is_none_or(Verdicts::may_be_due) || core.duties.stated.as_ref().is_none_or(Verdicts::may_be_due) || core.duties.opens.may_be_due()
}

impl Engine {
    /// Whether this node opens a key of `t` that it may write or read under now.
    pub fn opens_key(&self, t: &Tid) -> bool {
        self.judged(|st| st.holds_key(t))
    }

    /// Makes `t` an actor (`actor`), or ends its being one for good (spec/permissions.md §1.1).
    pub fn set_actor(&mut self, t: &Tid, actor: bool) -> Result<Done> {
        let t = *t;
        self.run(|tx| {
            let mut done = Done::default();
            if actor {
                make_actor(tx, t, None, &mut done)?;
                return Ok(done);
            }
            let mut m = Mutation::new();
            m.op(t, &ct::ACTOR, PathOp { path: Vec::new(), op: Op::Replace(false.to_value()) })?;
            m.closes = true;
            done.add(Engine::commit_tx(tx, m)?);
            Ok(done)
        })
    }
}

