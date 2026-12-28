//! What this node writes of keys (spec/keys.md §5-§7): a rotation, the seals and history its thing
//! lacks, the recording of a derived key, and what it owes of them at an input's end. osis-keys says
//! whom to seal to and when; here it is given what is held, and its answer goes into a role commit.

use super::open;
use crate::engine::maps::JSet;
use crate::engine::{Engine, Mutation, State, Tx};
use crate::error::{Error, Result};
use crate::flows::Done;
use osis_base::memo::{Effects, Verdicts};
use osis_base::{ActorKeyId, CommitId, KeyId, KeySet, Role, Tid, Weak};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_crypto::{ActorSecret, Secret32, Signer};
use osis_keys::{Actors, Counts, Earlier, Found, KeyWriter, Made, Readers, Ring, Said, SeedTo, SeedWhy, ThingKeys};
use osis_schema::Codec;
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What a node owes of the keys of a thing it writes (spec/keys.md §5 When, §6 Re-seal, §7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Owed {
    /// Keys of its actors to replace.
    replace: bool,
    /// Seals of their seeds, seeds of their earlier read keys, or their names, to add.
    seeds: bool,
    rotate: bool,
    /// Seals or history to add.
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
}

impl Default for Duties {
    fn default() -> Duties {
        Duties { opens: Duties::opens(), keyed: None, owed: None }
    }
}

impl Duties {
    pub(crate) fn opens() -> Effects<Tid, Vec<CommitId>> {
        Effects::new("keys: may open")
    }
    /// What `t` hides may open: asked anew, though it was followed already.
    pub(crate) fn open(&mut self, t: Tid) {
        self.opens.unwant(&t);
        self.opens.want(t);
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
    /// What this node owes of `t`'s keys now. A thing with an actor alone is rotated unasked: any
    /// other waits for its next write. All but the seals waits for a pass under way that may bring
    /// what makes it needless.
    fn keys_owed(&self, t: &Tid) -> Owed {
        if !self.writes_keys(t) || self.is_actor(t) && *t != self.tid() {
            return Owed::default();
        }
        let actors = self.actors_of(t);
        let replace = actors.iter().any(|f| self.replaces(t, f).is_some());
        let seeds = !replace && (actors.iter().any(|f| !self.seeds_missing(t, f).is_empty()) || self.names_owed(t));
        // of a thing with no actor its next write is time enough, but for what this node wrote and never sealed: that goes out
        // under a key too (spec/keys.md §5 When)
        let rotate = self.rotation_why(t).is_some() && (!actors.is_empty() || self.unsealed(t));
        let sealed = self.derives_from(t).is_none();
        let seals = sealed && !self.seals_owed(t).is_empty();
        let add = seals || sealed && !self.history_missing(t).is_empty();
        let owed = |ak: &osis_base::Ak| self.ix.resnapshots_owed.contains_key(&(*t, ak.clone()));
        let state = self.states_behind(t).iter().any(|(ak, _)| !owed(ak));
        let owed = Owed { replace, seeds, rotate, add, state };
        // nothing on partial evidence, but the seals (`State::seals_owed`). Read last, only where something is owed: a pass begins and ends with every
        // delivery, and would judge every thing again
        match owed == Owed::default() || self.keys_heard(t) {
            // (one that hears of a cause alone would replace what is replaced already: spec/actors.md §8 When)
            true => Owed { replace: owed.replace && self.complete_pass(t), ..owed },
            false => Owed { add: seals, seeds, ..Owed::default() },
        }
    }

    /// Whether this node is to name `t`'s actors again: an admin's to write.
    fn names_owed(&self, t: &Tid) -> bool {
        !self.names_behind(t).is_empty() && self.usable(t, self.node_role(t)) == Some(Role::Admin)
    }

    /// Whether this node holds content of its own on `t` that no blob was ever made of.
    fn unsealed(&self, t: &Tid) -> bool {
        let own = |m: &crate::engine::Meta| m.made_here() && m.header.role.is_none() && m.header.ephemeral.is_none();
        self.on_thing(t).any(|c| self.ix.commits.get(&c).is_some_and(own) && !self.ix.blob_parts.by().contains_key(&c))
    }

    /// The keys held of `t` that are no tip, no tip carries, and some current key held may carry
    /// (spec/keys.md §7).
    fn history_missing(&self, t: &Tid) -> BTreeSet<KeyId> {
        let keys = self.thing_keys(t);
        let tips = keys.tips();
        let at: Vec<(u64, BTreeSet<CommitId>)> = keys.current().iter().filter(|k| self.read_key(t, k).is_some()).map(|k| (self.key_floor(t, k), self.rests_of(t, k))).collect();
        let lost = |k: &KeyId| !tips.contains(k) && !tips.iter().any(|x| keys.carries(x, k)) && self.read_key(t, k).is_some();
        self.earlier_keys(t, &keys).into_iter().filter(lost).filter(|k| at.iter().any(|(f, e)| self.key_floor(t, k) >= *f && self.may_carry(t, k, e))).collect()
    }

    /// The keys of `t` known besides the current ones: those its records and headers name, those derived
    /// before it was sealed, and those a held section names.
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

    /// The level at which this node is to replace keys of `f`, an actor of `a`, now (spec/actors.md §8 Who): a whole succession where one
    /// for admin is due and it holds those, else a lower one where one below is.
    fn replaces(&self, a: &Tid, f: &Tid) -> Option<Role> {
        let due = self.seeds_due(a, f);
        let may = |l: Role| self.signer(f, l).is_some();
        if due.contains_key(&Role::Admin) && may(Role::Admin) {
            return Some(Role::Admin);
        }
        ((due.contains_key(&Role::Write) || due.contains_key(&Role::Read)) && may(Role::Write)).then_some(Role::Write)
    }

    /// The seals of seeds of `f`, an actor of `a`, that `a`'s grants ask for and lack and this node may add.
    fn seeds_missing(&self, a: &Tid, f: &Tid) -> Vec<SeedTo> {
        let held: BTreeSet<ActorKeyId> = self.secrets_of(f).iter().map(ActorSecret::id).collect();
        // Invariant: while a cause of the succession that gave a key is not held, whom it left out is not known, so none is added
        let waits = |k: &ActorKeyId| self.ix.held.successions(f).filter(|s| s.keys().any(|x| x.id() == *k)).any(|s| self.ix.hidden.get(&s.it.id).is_some_and(|p| p.causes.iter().any(|c| !self.ix.commits.contains_key(c))));
        let due = self.seeds_due(a, f);
        self.as_behind(a, f, |b| b.missing(&due, |k| held.contains(k) && !waits(k)))
    }

    /// The lower successions of `f` this node goes by that no whole one it goes by names: those a whole one names (spec/actors.md §2).
    fn lower_now(&self, f: &Tid) -> Vec<CommitId> {
        let goes_by = self.perm().keys(f).actors().goes_by(f);
        let named: BTreeSet<CommitId> = goes_by.iter().filter_map(|c| self.ix.commits.get(c)).flat_map(|m| m.header.role.iter().flat_map(|r| r.basis.clone()).collect::<Vec<_>>()).collect();
        let lower = |c: &CommitId| self.ix.held.succession(c).is_some_and(|s| matches!(s.gives, ct::Gives::Lower { .. }));
        goes_by.into_iter().filter(|c| lower(c) && !named.contains(c)).collect()
    }

    /// `ring_for` the keys of `f` alone.
    fn ring_of(&self, f: &Tid) -> Ring {
        let mut ring = Ring::default();
        self.secrets_of(f).into_iter().for_each(|s| ring.act_as(f, s));
        ring
    }

    /// The role commits on `a` that made keys of `f` due by `why`: the writes that last took their grants from whom they were for.
    fn causes(&self, a: &Tid, why: impl Iterator<Item = SeedWhy>, makers: &[CommitId]) -> BTreeSet<CommitId> {
        let out = why.filter_map(|w| if let SeedWhy::NotAsked(x) = w { Some(x) } else { None });
        let makers = makers.iter().filter_map(|c| self.ix.makers.get(c)).map(|m| m.actor);
        let perm = self.perm().on(a);
        // (one whose keys were replaced, its role here as it was, was taken nothing here)
        let takes = |x: Tid| perm.last(&x, a, None).filter(|(w, _)| perm.end(w)).map(|(w, _)| w.0);
        out.chain(makers).filter_map(takes).collect()
    }

    /// The newest read key of `a` this node held from before `causes`: whoever is behind its actors and lacks these opens it.
    fn told_key(&self, a: &Tid, causes: &BTreeSet<CommitId>) -> Option<osis_crypto::ReadKey> {
        let keys = self.thing_keys(a);
        let n = |k: &KeyId| keys.records.get(k).map_or(0, |r| r.n);
        let before = |k: &KeyId| self.rests_of(a, k).is_disjoint(causes) && !keys.records.get(k).is_some_and(|r| !r.commits.is_disjoint(causes));
        let known = self.read_keys_of(a);
        let best = known.iter().filter(|(k, _)| before(k)).max_by_key(|(k, _)| (n(k), std::cmp::Reverse(*k)));
        best.map(|x| x.1.clone()).or_else(|| self.write_key(a).map(|x| x.1))
    }
}

/// The write of `v`, hidden under `a`'s write key, as `ak` of `a` in `m`.
fn hide_in(tx: &mut Tx<'_>, m: &mut Mutation, a: &Tid, ak: &impl osis_schema::RawKey, v: &impl Codec) -> Result<()> {
    let (id, _) = tx.core.write_key(a).ok_or(Error::NotHeld(*a))?;
    let ring = tx.core.ring_for(a);
    let hidden = osis_keys::hide(&ring, a, ak.ak(), &id, v, &mut *tx.rng)?;
    for (k, b) in hidden {
        m.op(*a, ak, PathOp { path: vec![PathSeg::Key(k.to_value())], op: Op::Put(b.to_value()) })?;
    }
    Ok(())
}

/// Names `f` on `a` as an actor of it, `opener` opening what `f`'s record commits to.
pub(crate) fn name_actor(tx: &mut Tx<'_>, a: &Tid, f: Tid, opener: [u8; 32]) -> Result<()> {
    let mut m = Mutation::new();
    hide_in(tx, &mut m, a, &ct::ACTOR, &ct::ActorNames::from([(Weak(f), opener)]))?;
    Engine::commit_tx(tx, m).map(drop)
}

/// Makes `a` an actor (spec/actors.md §7), as an admin of it: mints the actor, names it on `a` and seals its seeds there.
pub(crate) fn make_actor(tx: &mut Tx<'_>, a: Tid, done: &mut Done) -> Result<Tid> {
    if tx.core.usable(&a, tx.core.node_role(&a)) < Some(Role::Admin) {
        return Err(Error::Permission { tid: a, needs: Role::Admin });
    }
    ready(tx, a, done)?;
    let fresh: Vec<(Role, ActorSecret)> = osis_keys::LEVELS.into_iter().map(|l| (l, ActorSecret::from_seed(&Secret32::random(&mut *tx.rng)))).collect();
    let [(_, admin), (_, write), (_, read)] = fresh.as_slice() else { return Err(Error::Misuse("levels")) };
    let set = KeySet { admin: admin.key().clone(), write: Some(write.key().clone()), read: Some(read.key().clone()) };
    let (record, opener) = crate::identity::actor_record(set, &a, &mut *tx.rng);
    let f = record.tid();
    crate::apply::atomic::learn_record(tx, record.clone())?;
    let mut ring = Ring::default();
    fresh.iter().for_each(|(_, s)| ring.act_as(&f, s.clone()));
    let seeds = tx.core.st.as_behind(&a, &f, |b| {
        let mut out = ct::Seeds::default();
        for (l, s) in &fresh {
            for (actor, to) in b.planned(*l) {
                b.seal(&mut out, &ring, SeedTo { key: s.id(), actor, to }, &mut *tx.rng)?;
            }
        }
        Ok::<_, osis_keys::Error>(out)
    })?;
    super::seeds::keep_seeds(tx, &f, fresh.iter().map(|x| &x.1));
    let mut m = Mutation::new();
    hide_in(tx, &mut m, &a, &ct::ACTOR, &ct::ActorNames::from([(Weak(f), opener)]))?;
    hide_in(tx, &mut m, &a, &ct::SEEDS, &seeds)?;
    done.add(Engine::commit_tx(tx, m)?);
    super::seeds::open(tx, &a)?;
    // its record, made by itself: nothing in it leads to `a` but for who reads that
    let mut m = Mutation::new();
    m.create(record);
    m.author(f);
    done.add(Engine::commit_tx(tx, m)?);
    Ok(f)
}

/// Replaces the keys of `f`, an actor of `a`, that are due and that this node may (spec/actors.md §8). Whether it did.
pub(crate) fn replace(tx: &mut Tx<'_>, a: Tid, f: Tid, done: &mut Done) -> Result<bool> {
    let st = &tx.core.st;
    let Some(level) = st.replaces(&a, &f) else { return Ok(false) };
    let due = st.seeds_due(&a, &f);
    let made: Vec<CommitId> = st.ix.held.successions(&f).map(|s| s.it.id).filter(|c| !st.maker_in(c, Role::Write)).collect();
    let causes = st.causes(&a, due.into_values(), &made);
    let mut ring = st.ring_of(&f);
    let r = st.as_behind(&a, &f, |b| b.replace(level, &mut ring, &mut *tx.rng))?;
    succeed(tx, a, f, level, r.by, r.gives, r.seeds, causes, done)?;
    super::seeds::keep_seeds(tx, &f, r.secrets.iter());
    add_seeds(tx, a, done)?;
    Ok(true)
}

/// Closes `f`, an actor of `a` (spec/actors.md §9): a last succession that gives no keys.
pub(crate) fn close_actor(tx: &mut Tx<'_>, a: Tid, f: Tid, done: &mut Done) -> Result<()> {
    let by = tx.core.signer(&f, Role::Admin).ok_or(Error::Permission { tid: f, needs: Role::Admin })?;
    succeed(tx, a, f, Role::Admin, by, ct::Gives::Nothing, ct::Seeds::default(), BTreeSet::new(), done)
}

/// Writes a succession of `f`, with `seeds` and what made it due told to those behind it, and has `seeds` stand on `a`.
#[allow(clippy::too_many_arguments)]
fn succeed(tx: &mut Tx<'_>, a: Tid, f: Tid, level: Role, by: Signer, gives: ct::Gives, seeds: ct::Seeds, causes: BTreeSet<CommitId>, done: &mut Done) -> Result<()> {
    let key = tx.core.told_key(&a, &causes).ok_or(Error::NotHeld(a))?;
    let mut told = ct::SuccessionTold { seeds: seeds.clone(), ..Default::default() };
    let mut room = osis_base::format::MAX_BLOB / 2;
    for c in causes {
        let whole = tx.get_commit(&c)?.filter(|b| b.missing().is_empty() && osis_commit::ListField::ALL.iter().all(|l| b.header.links.get(*l).is_none())).map(|b| b.encode());
        match whole.filter(|b| b.len() <= room) {
            Some(b) => {
                room -= b.len();
                told.commits.push(b);
            }
            None => drop(told.lacking.insert(c)),
        }
    }
    let plain = osis_crypto::Zeroizing::new(osis_base::encode(&told.to_value()));
    let sealed = osis_crypto::seal_told(&f, key.secret(), &plain, &mut *tx.rng)?;
    let mut m = Mutation::new();
    m.set(f, &ct::SUCCESSION, &ct::Succession::new(gives, Some(sealed)))?;
    if level == Role::Admin {
        m.head = Some(osis_commit::RoleHead { basis: tx.core.lower_now(&f), ..Default::default() });
    }
    m.author(f);
    m.signed(by, level);
    done.add(Engine::commit_tx(tx, m)?);
    super::seeds::open_told_of(tx, &f)?;
    if !seeds.seals.is_empty() {
        let mut m = Mutation::new();
        hide_in(tx, &mut m, &a, &ct::SEEDS, &seeds)?;
        done.add(Engine::commit_tx(tx, m)?);
        super::seeds::open(tx, &a)?;
    }
    Ok(())
}

/// The seals of seeds that `a`'s grants ask for and lack, the seeds of its actors' earlier read keys that no part there has, and the
/// names of those that whoever was let in without history does not know.
fn add_seeds(tx: &mut Tx<'_>, a: Tid, done: &mut Done) -> Result<()> {
    let mut out = ct::Seeds::default();
    for f in tx.core.actors_of(&a) {
        let st = &tx.core.st;
        let missing = st.seeds_missing(&a, &f);
        let kept = st.seeds_kept(&a, &f);
        let ring = st.ring_of(&f);
        st.as_behind(&a, &f, |b| {
            missing.into_iter().try_for_each(|s| b.seal(&mut out, &ring, s, &mut *tx.rng))?;
            out.earlier.extend(b.earlier(&ring, &kept));
            Ok::<_, osis_keys::Error>(())
        })?;
    }
    let names = if tx.core.names_owed(&a) { tx.core.names_behind(&a) } else { ct::ActorNames::new() };
    if out == ct::Seeds::default() && names.is_empty() {
        return Ok(());
    }
    let mut m = Mutation::new();
    if !names.is_empty() {
        hide_in(tx, &mut m, &a, &ct::ACTOR, &names)?;
    }
    if out != ct::Seeds::default() {
        hide_in(tx, &mut m, &a, &ct::SEEDS, &out)?;
    }
    done.add(Engine::commit_tx(tx, m)?);
    super::seeds::open(tx, &a).map(drop)
}

/// The keys due of the actors of `a`, once it took a role there: at once, those then due of the actors behind which these are after
/// it (spec/actors.md §8 When).
pub(crate) fn replace_behind(tx: &mut Tx<'_>, a: Tid, done: &mut Done) -> Result<()> {
    let (mut seen, mut go) = (BTreeSet::from([a]), vec![a]);
    while let Some(a) = go.pop() {
        for f in tx.core.actors_of(&a) {
            if replace(tx, a, f, done)? {
                let on: Vec<Tid> = tx.core.ix.held.named_on(f).copied().filter(|t| !tx.core.actors_of(t).is_empty()).collect();
                go.extend(on.into_iter().filter(|t| seen.insert(*t)));
            }
        }
    }
    Ok(())
}

/// One role commit's writes on the keys of one thing, as they are made.
pub(crate) struct KeyWrite {
    thing: Tid,
    readers: Readers,
    keys: Arc<ThingKeys>,
    actors: Actors,
    ring: Ring,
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
    fn at(st: &State, t: Tid, change: impl FnOnce(&mut Readers), ends: &BTreeSet<CommitId>) -> KeyWrite {
        let mut readers = Readers::clone(&st.key_readers(&t));
        change(&mut readers);
        let (keys, actors) = (st.thing_keys(&t), st.key_actors(&t, &readers));
        let earlier = st.earlier_keys(&t, &st.thing_keys(&t));
        let allowed = earlier.iter().filter(|k| st.may_carry(&t, k, ends)).copied().collect();
        KeyWrite { ring: st.ring_for(&t), thing: t, readers, keys, actors, earlier, allowed, made: Made::default() }
    }

    fn with<T>(&mut self, tx: &mut Tx<'_>, f: impl FnOnce(&mut KeyWriter<'_>, &mut Made) -> std::result::Result<T, osis_keys::Error>) -> Result<T> {
        let allowed = &self.allowed;
        let allows = |k: &KeyId| allowed.contains(k);
        let mut w = KeyWriter { thing: self.thing, keys: &self.keys, actors: &self.actors, ring: &mut self.ring, earlier: Earlier { written: &self.earlier, allowed: &allows }, rng: &mut *tx.rng };
        Ok(f(&mut w, &mut self.made)?)
    }

    /// A new key, superseding every current one; `anew`: for a grant without history. Its `n`.
    pub(crate) fn rotate(&mut self, tx: &mut Tx<'_>, anew: bool) -> Result<u64> {
        let readers = self.readers.clone();
        let (id, made) = self.with(tx, |w, _| w.rotate(&readers, anew))?;
        let n = made.keys.records.get(&id).map_or(1, |r| r.n);
        self.made = merged(std::mem::take(&mut self.made), made);
        Ok(n)
    }

    /// Records the derived key of a thing read so far through mint admin `m` alone
    /// (spec/keys.md §2 Freezing): what `seal_at_tips` seals is then that key.
    pub(crate) fn freeze(&mut self, tx: &mut Tx<'_>, m: &Tid) -> Result<()> {
        let view = self.actors.get(m).ok_or(Error::Misuse("the mint admin's keys are not held"))?;
        let base = view.current(Role::Read).iter().find(|k| self.ring.secret(m, k).is_some()).copied().ok_or(Error::Misuse("the mint admin's keys are not held"))?;
        self.with(tx, |w, out| w.freeze(out, m, &base))?;
        let seals = self.made.secrets.seals.keys().copied().collect();
        let said = Said::of(Counts::Yes, CommitId([0; 32]), &[], &self.made.keys, &seals, Found::default());
        self.keys = Arc::new(ThingKeys::of([&said], &self.actors));
        Ok(())
    }

    /// Seals to `actor` every tip held that has no seal to it, its floor permitting.
    pub(crate) fn seal_at_tips(&mut self, tx: &mut Tx<'_>, actor: &Tid) -> Result<()> {
        let floor = self.readers.get(actor).copied().unwrap_or(0);
        let seals: Vec<_> = osis_keys::granted(&self.keys, &self.actors, actor, floor, |k| self.ring.holds(&self.thing, k)).into_iter().filter(|s| !self.keys.sealed(&s.key, actor)).collect();
        self.with(tx, |w, out| w.seals(out, seals))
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
        for (k, b) in &self.made.secrets.seals {
            m.op(t, &ct::SECRETS, entry(0, k.to_value(), b.clone()))?;
        }
        for (k, h) in &self.made.secrets.history {
            m.op(t, &ct::SECRETS, entry(1, k.to_value(), h.to_value()))?;
        }
        Ok(self.ring)
    }
}

/// Both parts in one: they write at different keys but for a frozen key's seals.
fn merged(mut a: Made, b: Made) -> Made {
    a.supersedes.extend(b.supersedes);
    a.keys.records.extend(b.keys.records);
    a.keys.sealed_to.extend(b.keys.sealed_to);
    a.keys.carries.extend(b.keys.carries);
    a.secrets.seals.extend(b.secrets.seals);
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

/// Before this node encrypts under `t`'s key (spec/keys.md §5): the rotation due of it, or of the mint
/// admin its key derives from its keys. `Err` where it may not make it.
pub(crate) fn ready(tx: &mut Tx<'_>, t: Tid, done: &mut Done) -> Result<()> {
    if let Some(m) = tx.core.derives_from(&t) {
        for a in tx.core.things_of(&m) {
            replace(tx, a, m, done)?;
        }
    } else if tx.core.writes_keys(&t) && tx.core.rotation_why(&t).is_some() {
        rotate(tx, t, done)?;
    }
    match tx.core.may_encrypt(&t) {
        true => Ok(()),
        false if tx.core.usable(&t, tx.core.node_role(&t)) < Some(Role::Write) => Err(Error::Permission { tid: t, needs: Role::Write }),
        false => Err(Error::Misuse("no key to write under until a rotation is made")),
    }
}

/// The seals and history `t` lacks that this node may add, in one commit.
fn add(tx: &mut Tx<'_>, t: Tid, done: &mut Done) -> Result<()> {
    let st = &tx.core.st;
    let (seals, lost) = (st.seals_owed(&t), if st.keys_heard(&t) { st.history_missing(&t) } else { BTreeSet::new() });
    // the entry goes at the newest current key held that may carry one
    let keys = st.thing_keys(&t);
    let mut at: Vec<(u64, KeyId)> = keys.current().into_iter().filter(|k| st.read_key(&t, k).is_some()).filter_map(|k| Some((keys.records.get(&k)?.n, k))).collect();
    at.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let ends = at.iter().map(|(_, k)| st.rests_of(&t, k)).find(|e| lost.iter().any(|k| st.may_carry(&t, k, e))).unwrap_or_default();
    let mut w = KeyWrite::at(st, t, |_| (), &ends);
    w.with(tx, |w, out| w.seals(out, seals))?;
    if !lost.is_empty() && let Some(h) = w.with(tx, |w, _| w.add_history())? {
        w.made = merged(std::mem::take(&mut w.made), h);
    }
    if w.made == Made::default() {
        return Ok(());
    }
    commit(tx, Mutation::new(), w, done)
}

/// Writes all this node owes of keys, then what that makes it owe: successions of actors, seals of their seeds, rotations, then
/// seals and history (notes/opaque-engine-plan.md, 6). What fails is that thing's alone
/// and tried again at the next input's end, and so is what does not come to rest: nothing anyone writes has a node
/// rotate a thing without end, or stops what it owes of another.
///
/// Invariant: all of it goes in the caller's one transaction, so a ring written through one of its own
/// is never left half done.
pub(crate) fn finish(tx: &mut Tx<'_>, done: &mut Done) -> Result<()> {
    let mut failed: BTreeSet<Tid> = BTreeSet::new();
    let mut guards: BTreeMap<Tid, osis_base::loop_guard::LoopGuard<Owed>> = BTreeMap::new();
    loop {
        open::settle(tx)?;
        let owed = owed(tx);
        let mut next = owed.iter().filter(|(t, _)| !failed.contains(t));
        let Some((t, o)) = next.clone().find(|(_, o)| o.replace).or_else(|| next.clone().find(|(_, o)| o.seeds)).or_else(|| next.clone().find(|(_, o)| o.rotate)).or_else(|| next.next()).copied() else { return Ok(()) };
        // a thing is owed something again only as another it reads or is read by moves
        let guard = guards.entry(t).or_insert_with(|| osis_base::loop_guard::LoopGuard::new("keys::act::finish (what is owed of one thing's keys)"));
        if let Err(e) = guard.round(o, || (4 * owed.len() as u64 + 16, format!("{} things owed", owed.len()))) {
            tx.core.events.notify(crate::Note::uncommitted(vec![t], e.0), tx.core.mono);
            failed.insert(t);
            continue;
        }
        let mut wrote = Done::default();
        let r = tx.step(crate::engine::Step::Keys, |tx| match o {
            Owed { replace: true, .. } => tx.core.actors_of(&t).into_iter().try_for_each(|f| replace(tx, t, f, &mut wrote).map(drop)),
            Owed { seeds: true, .. } => add_seeds(tx, t, &mut wrote),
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
    if tx.core.duties.owed.is_none() {
        tx.core.duties.owed = Some(Duties::table(tx.core.ix.closure.read_set()));
    }
    crate::engine::tables::judged(tx, |c| &mut c.duties.owed, |tx, t| tx.core.ix.closure.reads_now(t), |tx, t| tx.core.st.keys_owed(t), |_, _, o| *o == Owed::default())
}

/// Whether anything may be owed (`finish`).
pub(crate) fn may_be_due(core: &crate::engine::Core) -> bool {
    core.duties.owed.as_ref().is_none_or(Verdicts::may_be_due) || core.duties.opens.may_be_due()
}

impl Engine {
    /// Gives `a` an actor of its own (`make_actor`): whom to grant what is meant for those with a role on `a`.
    pub fn make_actor(&mut self, a: &Tid) -> Result<(Tid, Done)> {
        let a = *a;
        self.run(|tx| {
            let mut done = Done::default();
            Ok((make_actor(tx, a, &mut done)?, done))
        })
    }

    /// Closes actor `f` for good (spec/actors.md §9).
    pub fn close_actor(&mut self, f: &Tid) -> Result<Done> {
        let f = *f;
        self.run(|tx| {
            let a = tx.core.things_of(&f).first().copied().ok_or(Error::NotActor(f))?;
            let mut done = Done::default();
            close_actor(tx, a, f, &mut done)?;
            Ok(done)
        })
    }

    /// The actors of `a`, where this node reads it.
    pub fn actors_of(&self, a: &Tid) -> BTreeSet<Tid> {
        self.judged(|st| st.actors_of(a))
    }

    /// Whether this node opens a key of `t` that it may write or read under now.
    pub fn opens_key(&self, t: &Tid) -> bool {
        self.judged(|st| st.holds_key(t))
    }

}

