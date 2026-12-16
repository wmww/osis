//! Role flows (spec/permissions.md; notes/engine-roles.md, Role flows): accounts, pairing,
//! grants, changes and removals with their rotation,
//! lowerings with their frontier, may-grant grants and self-removal,
//! re-seal, links, lost-access cleanup. Rotations, the
//! cascade and departures live in `crate::rotation`.
//!
//! Flows build role commits with `Mutation` (`sign_as` for a held link key,
//! `frontier`, `unchecked` where perm's may-grant and self-removal rules decide authority) and
//! return the commits written. Where a decision needs sync state (a complete pass of a thing's
//! units) it reads what sync noted (`Engine::note_complete_pass`).

pub(crate) mod addenda;
pub mod grants;
pub(crate) mod links;
mod create;
pub(crate) mod node;


pub use grants::{Lowering, Removal};
pub use links::{HeldLink, LINK_SEED, LinkSpec};

use crate::engine::{Core, Engine, Tx};
use crate::error::{Error, Result};
use crate::identity::Identity;
use crate::Mutation;
use osis_base::{Ak, CommitId, Tid, Role, Value, Time};
use osis_crdt::{Fragment, Op, PathOp, PathSeg};
use osis_crypto::Secret32;
use std::collections::BTreeSet;
use osis_keys::{KeysWrite, HolderKeys, Recipient, SecretsWrite};
use osis_perm::At;
use osis_schema::core_types::{self as ct, Keys, Secrets};
use osis_schema::{RawKey, Codec};
use std::sync::Arc;
use osis_base::memo::{Cutoff, Memo};

crate::engine::group::derived! {
/// What the role flows keep: secrets and boxes read, link keys, addenda owed.
pub(crate) struct Kept {
    /// `flows::secrets_in` per thing: `secrets.0` decoded once and patched by each
    /// join (`apply::atomic`, `Memo::amend`). A pass reads it many times and it grows with the
    /// roster.
    secrets_read: Memo<Tid, Arc<osis_schema::core_types::Secrets>> = "secrets: decode",
    /// The reader boxes of a thing that count, by key (`flows::readers_counted`).
    readers_counted: Memo<Tid, Arc<std::collections::BTreeMap<osis_schema::core_types::BoxKey, Vec<osis_schema::core_types::SecretBox>>>> = "secrets: reader boxes",
    /// `Engine::held_links`.
    links: Memo<(), std::sync::Arc<Vec<crate::flows::HeldLink>>> = "held links",
    /// Link keys held by `Engine::hold_link_key` until `drop_link_key` (making a link, a redeem,
    /// bearer use).
    held_link_keys: std::collections::BTreeMap<Tid, Arc<Identity>>,
    /// This node's role on a thing now (`Core::role_now`) per thing, a row while
    /// a removal's decide reads it (`flows::addenda::Decides`): a role change on the thing that
    /// leaves this node's role as it was moves no reader.
    own_roles: Cutoff<Tid, Option<osis_base::Role>> = "own roles",
    /// The grant writes signed meanwhile may leave a thing with no untimed admin (`Engine::leaving_adminless`).
    leave_adminless: bool,
}
}

impl Kept {
    /// What a reload keeps: the link keys held.
    pub(crate) fn carry(&mut self, was: &mut Kept) {
        self.held_link_keys = std::mem::take(&mut was.held_link_keys);
    }
    /// `secrets_in`'s memo: a join patches its answer (`apply::atomic`).
    pub(crate) fn secrets_read(&self) -> &Memo<Tid, Arc<ct::Secrets>> {
        &self.secrets_read
    }
    /// Whether a grant write may leave a thing with no untimed admin (`Engine::leaving_adminless`).
    pub(crate) fn leaves_adminless(&self) -> bool {
        self.leave_adminless
    }
}

/// A flow's result: the commits written. What travels is derived from them by the sync judgement.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub commits: Vec<CommitId>,
}

impl Done {
    pub(crate) fn add(&mut self, c: Option<CommitId>) {
        self.commits.extend(c);
    }
    pub(crate) fn extend(&mut self, o: Done) {
        self.commits.extend(o.commits);
    }
}

pub(crate) fn ak(s: &str) -> Result<Ak> {
    Ak::new(s).map_err(|_| Error::Misuse("ak"))
}

/// Writes a `secrets.0` write into `m`: removed boxes reset, with the reader boxes at their keys;
/// boxes and history boxes as remove + put, so a re-seal or grant re-writing an entry is a new
/// entry there, not a write into one the holder never got or nothing for an unchanged value
/// (spec/keys.md §4 Boxes), and one live entry per key stays. `new_only`: fresh puts only
/// (`Op::Put`), resetting nothing, a second live entry where the key is live (a may-grant grant's
/// shape, spec/permissions.md §2.3; a history add, spec/keys.md §13 Rotation duties). Reader boxes
/// are always fresh puts (spec/keys.md §4 Reader boxes).
pub(crate) fn put_secrets(m: &mut Mutation, thing: Tid, w: &SecretsWrite, new_only: bool) -> Result<()> {
    let put = |m: &mut Mutation, field: u64, k: Value, v: Value| -> Result<()> {
        if new_only {
            m.op(thing, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(field), PathSeg::Key(k)], op: Op::Put(v) })?;
        } else {
            m.op(thing, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(field)], op: Op::Remove(k.clone()) })?;
            m.op(thing, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(field), PathSeg::Key(k)], op: Op::Set(v) })?;
        }
        Ok(())
    };
    for (k, b) in &w.boxes {
        put(m, 0, k.to_value(), b.to_value())?;
    }
    for k in &w.removed {
        for field in [0, READERS] {
            m.op(thing, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(field)], op: Op::Remove(k.to_value()) })?;
        }
    }
    for (k, h) in &w.history {
        put(m, 1, k.to_value(), Value::Bytes(h.clone()))?;
    }
    for (k, b) in &w.readers {
        m.op(thing, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(READERS), PathSeg::Key(k.to_value())], op: Op::Put(b.to_value()) })?;
    }
    Ok(())
}

/// `secrets.0`'s field of reader boxes (spec/keys.md §4 Reader boxes; spec/wire.md §7).
pub(crate) const READERS: u64 = 2;

/// `keys.0`'s field of step entries (spec/sync-store.md §3 Step key; spec/wire.md §7).
pub(crate) const STEPS: u64 = 9;

/// `keys.0`'s field of a grant's left-out records (spec/keys.md §12 Left out; spec/wire.md §7).
pub(crate) const OUT: u64 = 10;

/// The `keys.0` fields a writer writes (spec/crypto.md §3, spec/keys.md §4 Boxes): the read,
/// write and sync keysets it rotates, step entries and left-out records; every other is an
/// admin's (the admin keyset and any field this list does not name).
pub(crate) const WRITER_FIELDS: [u64; 5] = [osis_keys::aspects::keyset_field(Role::Read), osis_keys::aspects::keyset_field(Role::Write), osis_keys::aspects::keyset_field(Role::Sync), STEPS, OUT];

/// Removes from `m` every grant's left-out record of `thing`'s `keys.0` state at the roles
/// `roles` a rotation rotates: it copies them into its keysets (spec/keys.md §5 Left-out records).
pub(crate) fn unseal(tx: &mut Tx<'_>, m: &mut Mutation, thing: Tid, roles: &BTreeSet<osis_base::Role>) -> Result<()> {
    let keys = Core::keys_in(tx, &thing)?;
    let out = keys.as_ref().map(|k| k.out.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
    for k in out.iter().filter(|k| roles.contains(&k.role)) {
        m.op(thing, &ct::KEYS, PathOp { path: vec![PathSeg::Field(OUT)], op: Op::Remove(k.to_value()) })?;
    }
    // a sync rotation removes every step entry: its own replaces them (spec/wire.md §7 Steps)
    if roles.contains(&Role::Sync) {
        for k in Core::keys_in(tx, &thing)?.map(|k| k.steps).unwrap_or_default().keys() {
            m.op(thing, &ct::KEYS, PathOp { path: vec![PathSeg::Field(STEPS)], op: Op::Remove(k.to_value()) })?;
        }
    }
    Ok(())
}

/// Writes the rotated roles' keysets into `m`, each removing the entries of the epochs it lists
/// (spec/keys.md §1 Epochs and keysets), and a grant's left-out records.
pub(crate) fn put_keysets(m: &mut Mutation, thing: Tid, w: &KeysWrite) -> Result<()> {
    for (role, ks) in &w.keysets {
        for op in keyset_ops(*role, ks) {
            m.op(thing, &ct::KEYS, op)?;
        }
    }
    for (k, xs) in &w.out {
        let v: std::collections::BTreeMap<ct::Epoch, BTreeSet<CommitId>> = xs.iter().map(|(x, c)| (osis_keys::aspects::to_schema(x), c.clone())).collect();
        m.op(thing, &ct::KEYS, PathOp { path: vec![PathSeg::Field(OUT), PathSeg::Key(k.to_value())], op: Op::Put(v.to_value()) })?;
    }
    for ((e, key), c) in &w.steps {
        let k = ct::StepKey { epoch: osis_keys::aspects::to_schema(e), key: *key };
        m.op(thing, &ct::KEYS, PathOp { path: vec![PathSeg::Field(STEPS), PathSeg::Key(k.to_value())], op: Op::Put(osis_keys::aspects::to_schema(c).to_value()) })?;
    }
    Ok(())
}

/// The `keys.0` ops writing keyset `ks` of `role` as a rotation does: the entries of the epochs
/// it lists removed, its own put (spec/keys.md §1 Epochs and keysets).
pub fn keyset_ops(role: osis_base::Role, ks: &ct::Keyset) -> Vec<PathOp> {
    let f = osis_keys::aspects::keyset_field(role);
    let mut out: Vec<PathOp> = ks.supersedes.iter().map(|e| PathOp { path: vec![PathSeg::Field(f)], op: Op::Remove(e.to_value()) }).collect();
    out.push(PathOp { path: vec![PathSeg::Field(f), PathSeg::Key(ks.epoch.to_value())], op: Op::Put(ks.to_value()) });
    out
}

/// The step entries a commit boxing holders on `a` puts (spec/sync-store.md §3 Step key): at
/// each current sync epoch of `a` boxed to holders, and each of `also` (the epochs it freezes),
/// where this node holds no entry it derives, its own (`Core::own_step`).
pub(crate) fn own_steps(core: &Core, a: &Tid, also: &[osis_crypto::Epoch]) -> std::collections::BTreeMap<(osis_crypto::Epoch, [u8; 32]), osis_crypto::Epoch> {
    let Some(epochs) = core.epochs(a) else { return std::collections::BTreeMap::new() };
    let boxed = epochs.sync.current().into_iter().filter(|e| osis_keys::boxed_to(&epochs, Role::Sync, e));
    boxed.chain(also.iter().copied()).filter_map(|e| core.own_step(a, &e).map(|(k, c)| ((e, k), c))).collect()
}

/// A new entry holding `holder`'s whole grant on `target` (spec/crdt.md §5.6 `put_new`): never
/// written into a held entry. The reset of the holder's current entry is the caller's
/// (`grants::reset_current`, spec/permissions.md §2.1).
pub(crate) fn put_grant(m: &mut Mutation, target: Tid, holder: impl Into<osis_base::Holder>, e: &ct::Grant) -> Result<()> {
    let holder = holder.into();
    let path = vec![PathSeg::Key(crate::apply::validity::holder_key(&holder))];
    m.op(target, &ct::ROLES, PathOp { path, op: Op::Put(e.to_value()) })?;
    Ok(())
}

pub(crate) fn now_ts(core: &Core) -> osis_base::Ts {
    ts_at(core.now().0)
}

/// Wall ms `now` as a `ts`.
pub(crate) fn ts_at(now: u64) -> osis_base::Ts {
    osis_base::Ts::make(Time(now), 0).unwrap_or_default()
}

impl Core {
    /// The typed state of `keys.0` of `tid`.
    pub(crate) fn keys_in(tx: &mut Tx<'_>, tid: &Tid) -> Result<Option<Keys>> {
        Ok(tx.state(tid, &ak("keys.0")?)?.and_then(Fragment::read).and_then(|v| ct::KEYS.decode(&v).ok()))
    }

    /// Current holders of `thing` with their role and `until` (alive grants), its record grant
    /// included while it stands (with no timeline here, nothing wrote it: the mint admin alone).
    pub fn current_holders(&self, thing: &Tid) -> Vec<(Tid, Role, Option<Time>)> {
        let ts = now_ts(self);
        match self.timelines().on(thing) {
            Some(on) => on.roster(At::now(ts)).into_iter().map(|(m, e)| (m, e.role, e.until)).collect(),
            None => self.mint_admin(thing).map(|a| (a, Role::Admin, None)).into_iter().collect(),
        }
    }

    /// The holders of `thing` for keys (spec/keys.md §2 Holders for keys): every holder of a grant on it by
    /// `rotation::key_role` (its record grant included while it stands), every held applied
    /// write in effect and `until` disregarded: keys read no clock, so a grant past its `until`
    /// stays until it is finalized (spec/permissions.md §2.3). A destroyed thing is none: it holds
    /// no keys and nobody stands in for it (spec/keys.md §2 Closed); nor is a
    /// holder that is no actor (spec/keys.md §1 Actors), by a grant or the record grant: its
    /// roles end as a destroyed holder's.
    pub fn key_holders(&self, thing: &Tid) -> Vec<(Tid, Role)> {
        self.grant_holders(thing).into_iter().filter(|(m, _)| !self.destroyed(m) && !self.unmade(m)).collect()
    }

    /// Whether `tid` is an actor here (spec/keys.md §1 Actors): its `actor.0` is true and it
    /// is not closed. Only an actor is granted a role.
    pub(crate) fn is_actor(&self, tid: &Tid) -> bool {
        self.ix.actors.get(tid) == Some(&true) && !self.closed(tid)
    }
}

impl crate::engine::State {
    /// The mint admin of `tid` (spec/permissions.md §1.3 Mint admin): the next thing up its record chain,
    /// whose epochs `tid`'s derived epochs derive from (spec/keys.md §3 Derived epochs). None for a thing minted
    /// with a key or an unknown thing.
    pub(crate) fn mint_admin(&self, tid: &Tid) -> Option<Tid> {
        self.created(tid)?.mint_admin()
    }

    /// Whether `tid` is shown here to be no actor (spec/keys.md §1 Actors): its `actor.0` is
    /// held and not true, or it is closed. A holder whose `actor.0` has not reached this node is
    /// not: a granter judged it an actor, and nothing here says otherwise.
    pub(crate) fn unmade(&self, tid: &Tid) -> bool {
        self.ix.actors.get(tid) == Some(&false) || self.closed(tid)
    }

    /// The direct holders of `thing` for keys with destroyed things among them (`key_holders`
    /// keeps them out): every grant on it by `rotation::key_role`, its record grant included while
    /// it stands.
    pub(crate) fn grant_holders(&self, thing: &Tid) -> Vec<(Tid, Role)> {
        match self.timelines().on(thing) {
            Some(on) => on.holders().into_iter().filter_map(|(m, e)| Some((m, crate::rotation::key_role(Some(&e))?))).collect(),
            None => self.mint_admin(thing).map(|a| (a, Role::Admin)).into_iter().collect(),
        }
    }

    /// Whether a closing part the walk applies closes `tid` (spec/permissions.md §1.5 Close): for
    /// good, whatever its `actor.0` says.
    pub(crate) fn closed(&self, tid: &Tid) -> bool {
        self.timelines().closed(tid)
    }

    /// Effective role of `node` on `tid` now: read on the memo clock up to the first `until` the
    /// answer depends on (`Timeline::roles_on_now`), so a memo reading it (the thing lists a sync
    /// ID carries, access) moves when that passes, with a wake then (`Engine::clock_next`).
    pub fn role_now(&self, node: &Tid, tid: &Tid) -> Option<Role> {
        self.time.at(|now| {
            let (role, until) = self.timelines().role_now(node, tid, ts_at(now));
            (role, until.map(|u| u.0))
        })
    }
}

/// A recipient for boxes to `holder` at `role`, from the holder's held `keys.0` (none held: boxed
/// only by the holder's secrets this node holds), as to a holder that is no mint admin of the
/// thing boxed.
pub(crate) fn recipient(tx: &mut Tx<'_>, holder: Tid, role: Role) -> Result<Recipient> {
    let mk = match Core::keys_in(tx, &holder)? {
        Some(k) => HolderKeys::from_keys(&k)?,
        None => HolderKeys::default(),
    };
    // a holder whose secrets this node holds (its own things, a held link key) is boxed
    // symmetrically
    let keys = match tx.core.link_key_epochs(&holder).map(std::sync::Arc::new).or_else(|| tx.core.epochs(&holder)) {
        Some(e) => mk.with_own(&e),
        None => mk,
    };
    Ok(Recipient { holder, role, keys, floor: 0 })
}

/// The units this node holds for `t`: its thing unit, or its kept unit where it keeps it
/// unread, while its record is held or it is followed.
pub(crate) fn held_in(tx: &mut Tx<'_>, t: &Tid) -> Result<Vec<crate::sync::Unit>> {
    if crate::per_unit::heads::unit_head_now(tx, t)?.is_none() {
        return Ok(Vec::new());
    }
    Ok(vec![if tx.core.ix.closure.kept(t) { crate::sync::Unit::kept(*t) } else { crate::sync::Unit::thing(*t) }])
}

/// `t`'s units (`held_in`) are pulled anew from every source (spec/sync-judgement.md §4
/// Dropped bodies): what was forgotten of what they carry is fetched again. Durable before the
/// transaction commits; a test peer's fetch stand-in reads it (`Engine::take_pulled_anew`).
pub(crate) fn pull_anew(tx: &mut Tx<'_>, t: &Tid) -> Result<()> {
    for s in held_in(tx, t)? {
        osis_base::costs::count("units pulled anew", 1);
        tx.blobs.refetch(&s);
        if let Some(w) = &mut tx.core.faults.pulled_anew {
            w.insert(s);
        }
    }
    Ok(())
}

/// `secrets.0` of `thing`, decoded (`flows::Kept::secrets_read`).
pub(crate) fn secrets_in(tx: &mut Tx<'_>, thing: &Tid) -> Result<Arc<Secrets>> {
    osis_base::memo::Memo::get_in(tx, |tx| &tx.core.flows.secrets_read, thing, |tx| secrets_decoded(tx, thing).map(Arc::new))
}

/// The state's read alone: its `boxes` map without the reader boxes that count (the re-seal
/// trigger of a node that may rotate, spec/keys.md §14 Re-seal).
pub(crate) fn secrets_state(tx: &mut Tx<'_>, thing: &Tid) -> Result<Secrets> {
    Ok(tx.state(thing, &ak("secrets.0")?)?.and_then(Fragment::read).and_then(|v| crate::engine::secrets::secrets_value(&v)).unwrap_or_default())
}

/// The state's read, with each key holding no box but reader boxes that count
/// (`readers_counted`) given one of them: what every rule reads as the thing's boxes.
fn secrets_decoded(tx: &mut Tx<'_>, thing: &Tid) -> Result<Secrets> {
    let mut s = secrets_state(tx, thing)?;
    if !s.readers.is_empty() {
        for (k, bs) in readers_counted(tx, thing)?.iter() {
            if let Some(b) = bs.first() {
                s.boxes.entry(k.clone()).or_insert_with(|| b.clone());
            }
        }
    }
    Ok(s)
}

/// The reader boxes of `thing` that count, by key (`rotation::readers::counted`; `flows::Kept::readers_counted`).
pub(crate) fn readers_counted(tx: &mut Tx<'_>, thing: &Tid) -> Result<Arc<std::collections::BTreeMap<ct::BoxKey, Vec<ct::SecretBox>>>> {
    osis_base::memo::Memo::get_in(tx, |tx| &tx.core.flows.readers_counted, thing, |tx| crate::rotation::readers::counted(tx, thing).map(Arc::new))
}

/// `crate::engine::secrets::secrets_alts_of` of `thing`'s `secrets.0` state.
pub(crate) fn secrets_alts(tx: &mut Tx<'_>, thing: &Tid) -> Result<osis_keys::Alts> {
    Ok(tx.state(thing, &ak("secrets.0")?)?.map(crate::engine::secrets::secrets_alts_of).unwrap_or_default())
}

/// What `thing`'s whole `secrets.0` state gives under the secrets held now (`SecretsRead::State`),
/// then what that opens in turn (`reopen_from`). Whether anything was learned. The read of
/// a thing whose state moved (`apply::observe_state`), of one whose roles came to give what they
/// kept out (`retake`), and of every thing at a load (`reopen_all`), live and rebuilt alike.
pub(crate) fn observe_secrets(tx: &mut Tx<'_>, thing: &Tid) -> Result<bool> {
    let s = secrets_in(tx, thing)?;
    let alts = secrets_alts(tx, thing)?;
    tx.core.touch();
    let learned = tx.core.ingest_secrets(thing, &s, crate::engine::secrets::SecretsRead::State, &alts);
    if learned {
        reopen_from(tx, *thing)?;
    }
    Ok(learned)
}

/// After this node learned secrets of `learned`, reads again everything they may open, to a
/// fixpoint: of `learned` itself and of every thing with a box keyed to a thing that learned,
/// `reread`, and the pending commits with a box its secrets open (`apply::keys::reread_pending`).
/// So what a thing holds is what reading its state, invalid and pending commits whole after
/// gives (a rebuild: `reopen_all`), whichever input brought the secrets (a state, an invalid or
/// pending commit's boxes, a take-up). Terminates without a step cap: a thing is pushed only
/// when its held epochs grew, and they only grow, bounded by the boxes held (a cap would leave
/// secrets of deep holder chains unopened).
pub(crate) fn reopen_from(tx: &mut Tx<'_>, learned: Tid) -> Result<()> {
    reopen(tx, learned, false)
}

/// `reopen_from` of `start`, its view `moved` past what its record learned (`reread_pending`).
fn reopen(tx: &mut Tx<'_>, start: Tid, moved: bool) -> Result<()> {
    let mut work = vec![(start, moved)];
    while let Some((m, moved)) = work.pop() {
        // what `m`'s secrets open of its own `secrets.0`
        while reread(tx, &m, &[])? {}
        // the boxes keyed to `m`, per thing: from the index of keyed `secrets.0` entries
        let mut per: std::collections::BTreeMap<Tid, Vec<osis_base::Value>> = std::collections::BTreeMap::new();
        for (a, k) in tx.core.ix.boxes_to.get(&m).into_iter().flatten() {
            if *a != m {
                per.entry(*a).or_default().push(k.clone());
            }
        }
        for (a, keys) in per {
            if reread(tx, &a, &keys)? {
                work.push((a, false));
            }
        }
        // the pending commits awaiting a secret `m` learned, `m`'s own history boxes among them
        work.extend(crate::apply::keys::reread_pending(tx, &m, moved)?.into_iter().map(|a| (a, false)));
        // the things minted with admin `m` (or below) whose derived epochs moved with `m`'s: they
        // open the symmetric boxes sealed at them (spec/keys.md §12 Seal) and their frozen
        // epochs' history boxes (spec/keys.md §3 Derived epochs)
        work.extend(derived_below(tx.core, &m).into_iter().map(|a| (a, true)));
    }
    Ok(())
}

/// The things down `m`'s record chains (minted with admin `m`, or with admin one so minted) that
/// hold boxes (`holds_boxes`): `Indexes::boxes_below`, O(those), whatever else was minted below.
fn derived_below(core: &crate::engine::Core, m: &Tid) -> Vec<Tid> {
    let out: Vec<Tid> = core.ix.boxes_below.get(m).into_iter().flatten().copied().collect();
    osis_base::costs::count("secrets: things below judged", out.len() as u64);
    out
}

/// Whether `t` holds boxes: a `secrets.0` of its own, boxes keyed to it, or a pending commit
/// awaiting a secret of it (`Indexes::pend_awaits`). A thing holding none opens nothing with its
/// secrets beyond what derives from them.
pub(crate) fn holds_boxes(core: &crate::engine::Core, t: &Tid) -> bool {
    let secrets = osis_base::Ak::new("secrets.0").ok().is_some_and(|k| core.ix.aspect_things.contains(&k, t));
    secrets || core.ix.boxes_to.get(t).is_some_and(|b| !b.is_empty()) || core.ix.pend_awaits.get(t).is_some_and(|a| !a.is_empty())
}

impl crate::engine::Core {
    /// Lists `t` in `Indexes::boxes_below` under each thing up its record chain (as far as
    /// records are held) while it holds boxes, and nowhere otherwise: called on each change of
    /// what `holds_boxes` reads of `t`, and of a record on its chain (`note_record`).
    pub(crate) fn note_boxes(&mut self, t: Tid) {
        let mut up = std::collections::BTreeSet::new();
        if holds_boxes(self, &t) {
            // `record_chain` ends a looping (hand-made) chain; a thing it passes twice is listed once
            let mut seen = std::collections::BTreeSet::from([t]);
            for s in self.record_chain(&t) {
                if let osis_base::ChainStep::Up { admin, .. } = s
                    && seen.insert(admin)
                {
                    up.insert(admin);
                }
            }
        }
        let was: Vec<Tid> = self.ix.boxes_up.of(&t).iter().copied().collect();
        for m in was.iter().filter(|m| !up.contains(m)) {
            self.ix.boxes_below.remove(m, &t);
        }
        for m in &up {
            self.ix.boxes_below.insert(*m, t);
        }
        self.ix.boxes_up.set(&t, &up);
    }

    /// `t`'s record came or went: the chains through it changed, its own and those of the things
    /// listed under it (`note_boxes`).
    pub(crate) fn note_record(&mut self, t: Tid) {
        let below: Vec<Tid> = self.ix.boxes_below.get(&t).into_iter().flatten().copied().collect();
        for x in std::iter::once(t).chain(below) {
            self.note_boxes(x);
        }
    }
}

/// What `thing`'s held `secrets.0` gives under the secrets held now, its whole state aside: the
/// applied boxes keyed `boxes`, the history box of every epoch whose secret is held, repeatedly
/// (`apply::ingest_secrets_keys`), and its invalid commits' deltas, for reading (a box proves
/// itself by what it opens: `keys::reread_invalid`). O(those boxes + held epochs + the commits
/// invalid there). Whether anything was learned.
fn reread(tx: &mut Tx<'_>, thing: &Tid, boxes: &[osis_base::Value]) -> Result<bool> {
    let learned = crate::apply::ingest_secrets_keys(tx, thing, boxes, &[])?;
    Ok(crate::apply::keys::reread_invalid(tx, thing)? | learned)
}

/// The retake table's place in the fixed order (`memo::Verdicts`): with the flows.
const RETAKE_STRATUM: u8 = 6;

/// The retake table (`Tables::retake`): whether the node's roles now give a role each untaken
/// thing's boxes were kept out of (`may_retake`).
pub(crate) type RetakeTable = osis_base::memo::Verdicts<Tid, bool>;

/// A new table, its subjects the keys of `Indexes::untaken`.
pub(crate) fn retake_table(untaken: &crate::engine::maps::JMap<Tid, BTreeSet<Role>>) -> RetakeTable {
    osis_base::memo::Verdicts::new("retake: judged", RETAKE_STRATUM, untaken.feed(), untaken.removals())
}

/// Whether the node's roles now give `a` a role its boxes were kept out of
/// (`rotation::may_take_role`).
fn may_retake(st: &crate::engine::State, a: &Tid) -> bool {
    st.ix.untaken.get(a).is_some_and(|rs| rs.iter().any(|r| crate::rotation::may_take_role(st, a, *r)))
}

/// Re-opens the `secrets.0` of every thing whose applied boxes gave secrets `rotation::may_take_role`
/// kept out (`Indexes::untaken`) where the node's roles now give them (the retake table): a box
/// applied before the grant that makes it the node's (a rotation by another admin, a re-seal) is
/// taken once the grant applies. Called wherever roles may have grown (`apply::rejudged`).
/// Invariant: nothing opens here that `ingest_view` would not take now (each box is judged by
/// `may_take_role` again as it opens; the list only says which things to try), and the work is
/// one judgement per listed thing whose reads moved, never per held thing (`retake: judged`).
/// Whether any was due.
pub(crate) fn retake(tx: &mut Tx<'_>) -> Result<bool> {
    let Some(mut t) = tx.core.tables.retake.take() else { return Ok(false) };
    if !t.may_be_due() {
        tx.core.tables.retake = Some(t);
        return Ok(false);
    }
    let due = t.due(tx, |tx, a| tx.core.ix.untaken.contains_key(a), |tx, a| may_retake(crate::engine::judge::Judge::of(tx).st(), a), |_, _, may| !*may);
    tx.core.tables.retake = Some(t);
    let any = !due.is_empty();
    for a in due {
        tx.core.ix.untaken.remove(&a);
        observe_secrets(tx, &a)?;
    }
    Ok(any)
}

/// Opener `h` taken up (a link key): the boxes keyed to it open, and what they
/// give opens the boxes keyed to that in turn (`reopen_from`); boxes the node's roles kept out are taken where the
/// roles as `h` give them (`retake`). O(what `h` opens), never the held things or the node
/// closure.
fn take_up_opener(tx: &mut Tx<'_>, h: Tid) -> Result<()> {
    reopen(tx, h, true)?;
    retake(tx).map(drop)
}

/// The open's sweep (`Engine::load`), O(the held things) as an open is: re-opens every
/// held `secrets.0` to a fixpoint, listing again the boxes the node's roles keep out
/// (`Indexes::untaken`, in memory). What a thing learns reopens its dependents at once
/// (`reopen_from`, so a holder chain opens in one sweep whatever its tid order);
/// sweeps repeat until one learns nothing (held epochs only grow, so no round cap is needed).
pub(crate) fn reopen_all(tx: &mut Tx<'_>) -> Result<()> {
    let secrets_ak = ak("secrets.0")?;
    let things: BTreeSet<Tid> = tx.core.ix.aspect_things.get(&secrets_ak).map(|s| s.iter().copied().collect()).unwrap_or_default();
    // the pending commits' boxes, as their arrival reads them (what they open reopens its
    // dependents, pending ones included, so the order of the two reads is no matter)
    crate::apply::keys::read_all_pending(tx)?;
    loop {
        let mut any = false;
        for a in &things {
            osis_base::costs::count("reopen: things", 1);
            any |= observe_secrets(tx, a)?;
        }
        if !any {
            break;
        }
    }
    Ok(())
}

impl Engine {
    /// Takes up the link key of `seed` on link's thing `k` until `drop_link_key`: it can sign
    /// (`Mutation::sign_as`) and its boxes open by its seed's secrets. Returns its tid.
    pub fn hold_link_key(&mut self, seed: Secret32, k: Tid) -> Result<Tid> {
        let id = Arc::new(Identity::link_key(seed, k));
        let t = id.tid();
        self.core.flows.held_link_keys.insert(t, id);
        self.settle_link_key(&t);
        self.reopen_held(t)?;
        Ok(t)
    }

    /// Follows a link being redeemed (spec/sync-set.md §4, spec/links.md §2 Redeem): holds its key
    /// L while a followed link names it, and holds K and the link's target as the node closure
    /// holds what its node thing reaches (`closure`), each thing unit in the sync set, until
    /// `unfollow_link`. Returns L.
    pub fn follow_link(&mut self, link: &osis_blob::ShareLink) -> Result<Tid> {
        let id = Arc::new(Identity::link_key(link.seed.clone(), link.k));
        let l = id.tid();
        let (old, was) = self.core.followed_links.insert(link.k, Some(id), Some(link.target));
        self.settle_link_key(&l);
        if let Some(o) = old {
            self.settle_link_key(&o);
        }
        self.refollow([link.k, link.target].into_iter().chain(was))?;
        self.reopen_held(l)?;
        Ok(l)
    }

    /// Follows a locator being redeemed (spec/links.md §5 Redeeming a locator, spec/sync-set.md §4): keeps the sharing point it
    /// names (`Locator::followed`) in the sync set, opened by the public's claims, and wants its
    /// target (`wants`), keeping it for itself (`retention::needed::Root::Redeemed`), until
    /// `unfollow_locator`. Following counts the target's grants here
    /// (`rotation::role_here`), so the boxes they give that the node kept out are taken now
    /// (`retake`), as they would be by its store opened afresh.
    pub fn follow_locator(&mut self, link: &osis_blob::Locator) -> Result<()> {
        let was = self.core.followed_links.insert_locator(link.target, link.followed());
        self.refollow([link.followed(), link.target].into_iter().chain(was))?;
        self.run(|tx| retake(tx).map(drop))
    }

    /// Stops following link K (its join is held elsewhere); a share link's key goes with the
    /// last link naming it (spec/links.md §2 Redeem).
    pub fn unfollow_link(&mut self, k: &Tid) {
        let (l, target) = self.core.followed_links.remove(k);
        if let Some(l) = l {
            self.settle_link_key(&l);
        }
        let _ = self.refollow(std::iter::once(*k).chain(target)); // not an answer: a failed settle is tried again at the next transaction's end
    }

    /// Stops following the locator of `target` (`follow_locator`).
    pub fn unfollow_locator(&mut self, target: &Tid) {
        let point = self.core.followed_links.remove_locator(target);
        let _ = self.refollow(point.into_iter().chain([*target])); // not an answer: as `unfollow_link`
    }

    /// The node thing's follow of `ts` moved: the node closure judges them again.
    fn refollow(&mut self, ts: impl Iterator<Item = Tid>) -> Result<()> {
        let ts: Vec<Tid> = ts.collect();
        self.run(|tx| {
            for t in ts {
                tx.core.st.ix.closure.note_followed(tx.core.tid(), t);
            }
            Ok(())
        })
    }

    /// A recipient for boxes to `holder` at `role` as this node writes them (`recipient`), for
    /// tests building boxes by hand.
    #[doc(hidden)]
    pub fn recipient_for(&mut self, holder: &Tid, role: Role) -> Result<Recipient> {
        let holder = *holder;
        self.read(|tx| recipient(tx, holder, role))
    }


    /// Lets go of a link key held by `hold_link_key`; a followed link naming it still holds it.
    pub fn drop_link_key(&mut self, tid: &Tid) -> Result<()> {
        self.core.flows.held_link_keys.remove(tid);
        self.settle_link_key(tid);
        // the held link keys are an input of tables acting at a transaction's end
        // (`retention::forget::read_path`)
        self.moved_between()
    }

    /// Holds link key `t` exactly while `hold_link_key` or a followed link names it.
    fn settle_link_key(&mut self, t: &Tid) {
        let want = self.core.flows.held_link_keys.get(t).or_else(|| self.core.followed_links.key(t)).cloned();
        match want {
            Some(id) if !self.core.link_keys.contains_key(t) => drop(self.core.link_keys.replace(*t, id)),
            None if self.core.link_keys.contains_key(t) => drop(self.core.link_keys.remove(t)),
            _ => {}
        }
    }

    /// Link keys are derived: held exactly while `hold_link_key` or a followed link names them
    /// (`Engine::check_index`).
    pub(crate) fn checked_link_keys(&self) {
        let named: BTreeSet<Tid> = self.core.flows.held_link_keys.keys().chain(self.core.followed_links.all().values().filter_map(|l| l.as_ref())).copied().collect();
        assert_eq!(self.core.link_keys.keys().copied().collect::<BTreeSet<_>>(), named, "link keys: held or named by a followed link");
    }

    /// Opens what link key `t`, taken up, may open now (`take_up_opener`).
    fn reopen_held(&mut self, t: Tid) -> Result<()> {
        self.run(|tx| take_up_opener(tx, t))
    }

    /// Commits `m` in a running transaction.
    pub(crate) fn commit_tx(tx: &mut Tx<'_>, m: Mutation) -> Result<Option<CommitId>> {
        crate::engine::write::commit_in(tx, m)
    }
}

