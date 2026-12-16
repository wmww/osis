//! What establishment (spec/keys.md §9 Established and current) is computed from: a held valid role commit's
//! `secrets.0` write is recorded with its `keys.0` write (`SecretsWrite::rotated`); a held
//! `secrets.0` snapshot keys its epochs (`snapshot_keyed`); a commit later found
//! invalid no longer counts, valid again is recorded again. `Core::epochs` establishes from
//! these and the held commits (the names).

use crate::engine::facts::Fact;
use crate::engine::{Core, KeysetRec, Tx};
use crate::error::Result;
use osis_commit::{Decoded, Header, Kind};
use osis_base::{CommitId, Role, Tid, Value};
use osis_crdt::{Encoding, Fragment, SlotRef};
use osis_keys::{KeysWrite, ROLES, SecretsWrite};
use osis_schema::core_types::{self as ct, BoxKey, HistoryKey, SecretBox};
use osis_schema::{Codec, Type, typed_read};
use osis_store::Shred;

fn typed(v: &Value, name: &str) -> Option<Value> {
    typed_read(osis_schema::core_schema(), v, &Type::Named(name.into(), Vec::new())).ok()
}

pub(crate) fn field(f: &Fragment, id: u64) -> Option<&Fragment> {
    match f.slot(Encoding::Struct)? {
        SlotRef::Frag(Fragment::Struct(s)) => s.field(id),
        _ => None,
    }
}

pub(crate) fn map(f: Option<&Fragment>) -> Option<&osis_crdt::Map> {
    match f?.slot(Encoding::Map)? {
        SlotRef::Frag(Fragment::Map(m)) => Some(m),
        _ => None,
    }
}

/// (commit, thing): the role commits whose `actor.0` part on a thing writes false in its body, a
/// closing part; kept while the commit is held, whatever becomes of the body.
pub struct Unmakings(());

impl Fact for Unmakings {
    const PREFIX: &'static [u8] = b"um/";
    type Map = crate::engine::maps::JSet<(CommitId, Tid)>;
    type By = ();
}

/// Commit `c` is forgotten: its closing part on `t` goes. Whether it had one.
pub(super) fn unmaking_gone(core: &mut Core, c: &CommitId, t: &Tid) -> bool {
    core.ix.unmakings.take(Unmakings(()), &(*c, *t)).is_some()
}

/// Notes `boxes_to` for a `secrets.0` delta of any validity (the boxes keyed to each holder, for
/// `flows::reopen_from`; a load notes every held part alike).
pub(crate) fn note_boxes_to(core: &mut Core, thing: &Tid, delta: &Fragment) {
    for (bk, k) in written_boxes(delta) {
        if core.ix.boxes_to.insert(bk.holder.0, (*thing, k.clone())) {
            core.note_boxes(bk.holder.0);
        }
    }
}

/// The keysets part `ai` of `h` writes in `bodies` (its `keys.0` deltas or snapshot): what it
/// noted (`note_keysets`), kept in its record when it drops (`Dropped::keysets`).
pub(crate) fn keysets_of(h: &Header, ai: usize, bodies: &[Fragment]) -> Vec<KeysetRec> {
    if !h.aspects.get(ai).is_some_and(|a| a.ak.as_str() == "keys.0") {
        return Vec::new();
    }
    let mut out = std::collections::BTreeSet::new();
    for b in bodies {
        out.extend(KeysBody::of(b).recs);
    }
    out.into_iter().collect()
}

/// A `keys.0` body read: the keysets it puts, typed (a delta's puts, a snapshot's live
/// entries), each as noted (`KeysetRec`: its role, epoch, listed epochs, KEM key (suite 1),
/// names digest, left-out keysets and carried lowerings).
#[derive(Clone)]
pub(crate) struct KeysBody {
    pub write: KeysWrite,
    pub recs: Vec<KeysetRec>,
    /// The step entries it puts (a delta's puts, a snapshot's live entries; spec/sync-store.md §3
    /// Step key): sync epoch, step key, claim epoch.
    pub steps: Vec<(osis_crypto::Epoch, [u8; 32], osis_crypto::Epoch)>,
}

impl KeysBody {
    pub(crate) fn of(body: &Fragment) -> KeysBody {
        let write = keys_write(body);
        let recs = keyset_puts(body)
            .into_iter()
            .filter_map(|KeysetPut { role, dot, created, frag: f, keyset: ks, .. }| {
                let epoch = osis_keys::aspects::from_schema(&ks.epoch).ok()?;
                let lists = ks.supersedes.iter().filter_map(|x| osis_keys::aspects::from_schema(x).ok()).collect();
                let kem = match &ks.kem_key {
                    Some(ct::KemKey::X25519MlKem768(b)) if ks.suite == osis_keys::SUITE => osis_crypto::KemPublicKey::from_slice(b).ok(),
                    _ => None,
                };
                let left_out = ks.left_out.iter().flat_map(|(m, xs)| xs.iter().filter_map(|(x, causes)| Some((m.0, osis_keys::aspects::from_schema(x).ok()?, causes.iter().copied().collect())))).collect();
                // the commits that wrote it: its entry's (a delta's: its own commit; a
                // snapshot's copy: by its dot and stamps)
                let mut by = commits_of(f);
                if let osis_crdt::SourceKind::Commit(c) = dot.src.kind() {
                    by.insert(*c);
                }
                let mut lowerings: Vec<CommitId> = ks.lowerings.iter().copied().collect();
                if ks.lowers {
                    // its rotation commit (a role commit is commit form, spec/crdt.md §2.1)
                    lowerings.extend(by.iter().copied());
                    lowerings.sort();
                    lowerings.dedup();
                }
                let key = ks.key.as_ref().and_then(signing_key_bytes);
                // when its entry was made: a snapshot's copy keeps its rotation's creation stamp
                let at = created.map(|st| st.ts);
                Some(KeysetRec { role, epoch, lists, kem, names: ks.names, left_out, lowerings, by: by.into_iter().collect(), key, at })
            })
            .collect();
        let steps = write.steps.iter().map(|((e, k), c)| (*e, *k, *c)).collect();
        KeysBody { write, recs, steps }
    }
}

/// A keyset entry record of a `keys.0` delta or state (`keyset_puts`).
pub(crate) struct KeysetPut<'f> {
    pub role: Role,
    pub dot: &'f osis_crdt::Dot,
    /// Its creation's stamp, where held.
    pub created: Option<&'f osis_crdt::Stamp>,
    /// Its key, typed.
    pub key: Option<ct::Epoch>,
    pub frag: &'f Fragment,
    pub keyset: ct::Keyset,
}

/// The epoch a keyset field's entry key names.
fn key_epoch(k: Option<&Value>) -> Option<ct::Epoch> {
    k.and_then(|k| typed(k, "epoch")).and_then(|v| ct::Epoch::from_value(&v).ok())
}

/// The keysets `f` (a `keys.0` delta or state) puts: per role, each entry record holding a
/// keyset.
pub(crate) fn keyset_puts(f: &Fragment) -> Vec<KeysetPut<'_>> {
    let mut out = Vec::new();
    for role in ROLES {
        for (dot, created, k, e) in map(field(f, osis_keys::aspects::keyset_field(role))).into_iter().flat_map(|m| m.entries_created()) {
            if let Some(frag) = e
                && let Some(keyset) = frag.read().as_ref().and_then(keyset_of_value)
            {
                out.push(KeysetPut { role, dot, created, key: key_epoch(k), frag, keyset });
            }
        }
    }
    out
}

/// Re-derives the rotation commits of `things`' epochs (`Indexes::epoch_intro`, spec/keys.md §1
/// Epochs and keysets) from their `keys.0` states and held keysets: per keyset record, live or
/// removed, the commit its dot names, `own` where that commit's own valid body wrote it
/// (`HeldKeyset::rotations`), with that commit's `ts`, else its creation stamp's (a removed record
/// has none). Several records of one epoch: the earliest own one, else the earliest.
///
/// Invariant (security): only a commit's own signed body says it wrote an epoch's record; a dot
/// is its writer's word (a snapshot's copy may name any commit), so a record naming a commit
/// whose body did not write it never makes that commit the epoch's rotation commit where an own
/// one is held, and an epoch with none held is not established (`rotation::members::set_waiting`).
pub(crate) fn refresh_intro(tx: &mut Tx<'_>, things: &std::collections::BTreeSet<Tid>) -> Result<()> {
    let ak = crate::flows::ak("keys.0")?;
    for t in things {
        let mut found: std::collections::BTreeMap<(Role, osis_crypto::Epoch), crate::engine::Intro> = std::collections::BTreeMap::new();
        if let Some(st) = tx.state(t, &ak)?.cloned() {
            for r in ROLES {
                for (dot, created, k, _) in map(field(&st, osis_keys::aspects::keyset_field(r))).into_iter().flat_map(|m| m.entries_created()) {
                    let osis_crdt::SourceKind::Commit(c) = dot.src.kind() else { continue };
                    let Some(e) = key_epoch(k).and_then(|e| osis_keys::aspects::from_schema(&e).ok()) else { continue };
                    let own = tx.core.ix.keysets.get(&(*t, r, e)).is_some_and(|k| k.rotations.contains(c));
                    // an own write's `ts` is its commit's: a snapshot's copy of the record states
                    // the stamp on its writer's word, and a removed record states none
                    let ts = if own { tx.core.ix.commits.get(c).map(|m| m.header.ts) } else { created.map(|s| s.ts) };
                    let v = crate::engine::Intro { ts, commit: *c, own };
                    found.entry((r, e)).and_modify(|x| *x = (*x).min(v)).or_insert(v);
                }
            }
        }
        let had: Vec<(Role, osis_crypto::Epoch)> = tx.core.ix.epoch_intro.run(crate::engine::thing_run(t), (*t, Role::Sync, osis_crypto::Epoch::ZERO)..).take_while(|x| x.0.0 == *t).map(|x| (x.0.1, x.0.2)).collect();
        for (r, e) in had {
            if !found.contains_key(&(r, e)) {
                tx.core.ix.epoch_intro.remove(&(*t, r, e));
                tx.core.touch();
            }
        }
        for ((r, e), v) in found {
            if tx.core.ix.epoch_intro.get(&(*t, r, e)) != Some(&v) {
                tx.core.ix.epoch_intro.insert((*t, r, e), v);
                tx.core.touch();
            }
        }
    }
    Ok(())
}

/// The commits whose writes `f` holds live (commit-form sources).
fn commits_of(f: &Fragment) -> std::collections::BTreeSet<CommitId> {
    f.writes()
        .into_iter()
        .filter_map(|(d, _)| match d.src.kind() {
            osis_crdt::SourceKind::Commit(c) => Some(*c),
            _ => None,
        })
        .collect()
}

/// The boxes a `secrets.0` delta writes (removals aside): typed key and key value.
fn written_boxes(delta: &Fragment) -> Vec<(BoxKey, &Value)> {
    [0, crate::flows::READERS]
        .into_iter()
        .filter_map(|i| map(field(delta, i)))
        .flat_map(|m| m.entries())
        .filter(|(_, _, _, f)| f.is_some())
        .filter_map(|(_, _, k, _)| Some((typed(k?, "box_key").and_then(|t| BoxKey::from_value(&t).ok())?, k?)))
        .collect()
}

/// A role commit's `secrets.0` or any `keys.0` part dropped its body (`bodies`):
/// what was noted from them goes with them (spec/history.md §8 Dropping a body), re-derived from the bodies
/// still held: a `secrets.0` part's `boxes_to` entries of the boxes it wrote that no held body
/// writes; a `keys.0` part keeps its keysets (`Dropped::keysets`): the rotation and the keyset
/// epochs stay known.
pub(crate) fn forget_dropped(tx: &mut Tx<'_>, h: &Header, ai: usize, bodies: &[Fragment]) -> Result<()> {
    let Some(a) = h.aspects.get(ai) else { return Ok(()) };
    if a.ak.as_str() == "keys.0" {
        return rebuild_keysets(tx, &std::collections::BTreeSet::from([a.tid]));
    }
    if a.ak.as_str() != "secrets.0" {
        return Ok(());
    }
    if h.kind != Kind::Role {
        // the boxes Established reads go with the body (`Indexes::sealed`)
        return rebuild_keysets(tx, &std::collections::BTreeSet::from([a.tid]));
    }
    let mut gone: std::collections::BTreeSet<(Tid, Value)> = bodies.iter().flat_map(written_boxes).map(|(bk, k)| (bk.holder.0, k.clone())).collect();
    let ids: Vec<CommitId> = tx.core.ix.by_aspect.get(&(a.tid, a.ak.clone())).into_iter().flatten().map(|x| x.1).collect();
    for id in ids {
        let Some(m) = tx.core.ix.commits.get(&id).cloned() else { continue };
        if m.header.kind != Kind::Role {
            continue;
        }
        if let Some(xi) = m.aspect(&a.tid, &a.ak)
            && let Some(Decoded::Delta(d)) = super::held_part(tx, &id, xi)?
        {
            for (bk, k) in written_boxes(&d.fragment) {
                gone.remove(&(bk.holder.0, k.clone()));
            }
        }
    }
    for (m, k) in gone {
        if tx.core.ix.boxes_to.remove(&m, &(a.tid, k)) {
            tx.core.note_boxes(m);
        }
    }
    // the boxes Established reads go with the body (`Indexes::sealed`)
    rebuild_keysets(tx, &std::collections::BTreeSet::from([a.tid]))
}

/// Notes the keysets a valid `keys.0` body of `thing` writes (`KeysBody::recs`, or a dropped part's
/// record): each is a held valid keyset (`keysets`).
pub(crate) fn note_keysets(core: &mut Core, h: &Header, id: &CommitId, thing: &Tid, keysets: &[KeysetRec]) {
    if keysets.is_empty() {
        return;
    }
    let at = osis_perm::Point { ts: h.ts, node: h.author, commit: *id };
    for k in keysets {
        let key = (*thing, k.role, k.epoch);
        let mut held = core.ix.keysets.get(&key).cloned().unwrap_or_default();
        let before = held.clone();
        held.lists.extend(k.lists.iter().copied());
        if k.kem.is_some() {
            held.kem_in = Some(held.kem_in.map_or(at, |x| x.min(at)));
        }
        // a body's keyset is placed from its write's stamp (a snapshot's copy keeps its rotation's)
        let at = osis_perm::Point { ts: k.at.unwrap_or(at.ts).min(at.ts), ..at };
        if held.since.is_none_or(|x| at < x) {
            held.key = k.key;
        }
        held.since = Some(held.since.map_or(at, |x| x.min(at)));
        held.names.insert((k.names, h.author));
        for (m, x, causes) in &k.left_out {
            held.left_out.entry(*m).or_default().entry(*x).or_default().extend(causes.iter().copied());
        }
        held.lowerings.extend(k.lowerings.iter().copied());
        held.by.extend(k.by.iter().copied());
        if h.kind == Kind::Role {
            held.rotations.insert(*id);
        }
        // what it names is kept while it is noted (`Core::judge_gives`)
        for c in k.left_out.iter().flat_map(|x| x.2.iter()).chain(&k.lowerings) {
            core.name(*thing, *c);
        }
        if held != before || !core.ix.keysets.contains_key(&key) {
            core.ix.keysets.insert(key, held);
            core.touch();
        }
    }
}

/// The KEM key of held keyset `e` of role `r` of thing `m` (spec/crypto.md §3), read from the
/// body `HeldKeyset::kem_in` names: its held part, or its record once the body dropped
/// (`Dropped::keysets`). Read only to seal to `m`.
pub(crate) fn keyset_kem(tx: &mut Tx<'_>, m: &Tid, r: Role, e: &osis_crypto::Epoch) -> Result<Option<osis_crypto::KemPublicKey>> {
    let Some(id) = tx.core.keyset(m, r, e).and_then(|k| k.kem_in).map(|p| p.commit) else { return Ok(None) };
    let Some(meta) = tx.core.ix.commits.get(&id) else { return Ok(None) };
    let Some(ai) = meta.view.aspect(m, "keys.0") else { return Ok(None) };
    let pick = |recs: &[KeysetRec]| recs.iter().find(|k| k.role == r && k.epoch == *e).and_then(|k| k.kem.clone());
    if let Some(k) = meta.dropped(ai).and_then(|d| pick(&d.keysets)) {
        return Ok(Some(k));
    }
    Ok(super::held_part(tx, &id, ai)?.and_then(|d| pick(&KeysBody::of(d.fragment()).recs)))
}

/// Notes the causes the left-out records of commit `id`'s held valid `keys.0` part of `thing`
/// record (a grant's, spec/keys.md §12 Left out), per holder (`Indexes::out_causes`): kept while
/// it is held (`Core::judge_gives`), as a part not held names nothing
/// (`rotation::members::write_taken`).
fn note_out_names(core: &mut Core, id: &CommitId, thing: &Tid, w: &KeysWrite) {
    for (k, xs) in &w.out {
        for c in xs.values().flatten() {
            core.name(*thing, *c);
            if core.ix.out_causes.insert((*thing, *id, k.holder.0), *c) {
                core.touch();
            }
        }
    }
}

/// Notes the step entries a valid `keys.0` body of `thing` puts (`KeysBody::steps`).
pub(crate) fn note_steps(core: &mut Core, thing: &Tid, recs: &[(osis_crypto::Epoch, [u8; 32], osis_crypto::Epoch)]) {
    for (e, k, c) in recs {
        if core.ix.steps.insert((*thing, *e), (*k, *c)) {
            core.touch();
        }
    }
}

/// `note_boxed` of `thing`'s whole `secrets.0` state.
pub(crate) fn refresh_boxed(tx: &mut Tx<'_>, thing: &Tid) -> Result<()> {
    let st = tx.state(thing, &crate::flows::ak("secrets.0")?)?.cloned();
    note_boxed(tx.core, thing, st.as_ref(), None);
    Ok(())
}

/// Notes the boxes to holders `thing`'s `secrets.0` state `st` holds (`Indexes::boxed`): each
/// live record of its `boxes` map by the commits its dot and writes name, with the keysets it
/// names (none for the open form). What Stale (spec/keys.md §5) and `rotation::role_boxed` read. `keys`: only the box keys a join touched (each loaded in
/// `st`, `atomic::ingest_secrets_keys`); `None`: the whole state.
pub(crate) fn note_boxed(core: &mut Core, thing: &Tid, st: Option<&Fragment>, keys: Option<&[Value]>) {
    let boxes = map(st.and_then(|s| field(s, 0)));
    let keys: std::collections::BTreeSet<Value> = match keys {
        Some(ks) => ks.iter().cloned().collect(),
        None => {
            let had: Vec<(Role, osis_crypto::Epoch, CommitId)> = core.boxed_noted(thing).map(|x| x.0).collect();
            for (r, e, c) in had {
                core.touch();
                core.ix.boxed.remove(&(*thing, r, e, c));
            }
            boxes.into_iter().flat_map(|m| m.entries()).filter_map(|(_, _, k, _)| k.cloned()).collect()
        }
    };
    for k in &keys {
        let Some(bk) = typed(k, "box_key").and_then(|k| BoxKey::from_value(&k).ok()) else { continue };
        let Ok(e) = osis_keys::aspects::from_schema(&bk.epoch) else { continue };
        let (m, r) = (bk.holder.0, bk.role);
        let mut fresh: std::collections::BTreeMap<CommitId, std::collections::BTreeSet<osis_crypto::Epoch>> = std::collections::BTreeMap::new();
        for (id, f) in boxes.map(|b| b.live(k)).unwrap_or_default() {
            let Some(b) = f.read().and_then(|v| typed(&v, "box")).and_then(|b| SecretBox::from_value(&b).ok()) else { continue };
            let mut by = commits_of(f);
            if let osis_crdt::SourceKind::Commit(c) = id.dot.src.kind() {
                by.insert(*c);
            }
            let ks = osis_keys::box_keysets(&b);
            for c in by {
                fresh.entry(c).or_default().extend(ks.iter().copied());
            }
        }
        let gone: Vec<CommitId> = core.boxed_at(thing, r, &e).filter(|(c, s)| s.keysets.contains_key(&m) && !fresh.contains_key(c)).map(|x| x.0).collect();
        for c in gone {
            let key = (*thing, r, e, c);
            let mut at = core.ix.boxed.get(&key).cloned().unwrap_or_default();
            at.keysets.remove(&m);
            core.touch();
            if at.keysets.is_empty() {
                core.ix.boxed.remove(&key);
            } else {
                core.ix.boxed.insert(key, at);
            }
        }
        for (c, ks) in fresh {
            let key = (*thing, r, e, c);
            let mut at = core.ix.boxed.get(&key).cloned().unwrap_or_default();
            if at.keysets.get(&m) != Some(&ks) {
                at.keysets.insert(m, ks);
                core.touch();
                core.ix.boxed.insert(key, at);
            }
        }
    }
}

/// Notes each box a valid `secrets.0` body of `thing` puts by the commits its write names
/// (`Indexes::sealed`: an epoch waits for what its rotation commit's boxes name, spec/keys.md §9
/// Established), whatever later bodies write at its key: a rotation whose epoch waits here may
/// remove the rotation commit's boxes from the state.
fn note_sealed(core: &mut Core, thing: &Tid, body: &Fragment) {
    for (dot, _, k, f) in map(field(body, 0)).into_iter().flat_map(|m| m.entries()) {
        let (Some(k), Some(f)) = (k.and_then(|k| typed(k, "box_key")).and_then(|k| BoxKey::from_value(&k).ok()), f) else { continue };
        let (Ok(epoch), Some(b)) = (osis_keys::aspects::from_schema(&k.epoch), f.read().and_then(|v| typed(&v, "box")).and_then(|b| SecretBox::from_value(&b).ok())) else { continue };
        let ks = osis_keys::box_keysets(&b);
        if ks.is_empty() {
            continue;
        }
        let mut by = commits_of(f);
        if let osis_crdt::SourceKind::Commit(c) = dot.src.kind() {
            by.insert(*c);
        }
        for c in by {
            let key = (*thing, c, k.role, epoch);
            let had = core.ix.sealed.get(&key).cloned();
            let mut at = had.clone().unwrap_or_default();
            at.keysets.entry(k.holder.0).or_default().extend(ks.iter().copied());
            if had.as_ref() != Some(&at) {
                core.ix.sealed.insert(key, at);
                core.touch();
            }
        }
    }
}

/// Notes the holders' keysets the boxes an invalid `secrets.0` body of `thing` (commit `id`) puts
/// name, at each epoch whose keyset `id`'s invalid `keys.0` body writes (`Indexes::sealed_invalid`;
/// noted after `note_invalid`).
fn note_sealed_invalid(core: &mut Core, id: &CommitId, thing: &Tid, body: &Fragment) {
    for (_, _, k, f) in map(field(body, 0)).into_iter().flat_map(|m| m.entries()) {
        let (Some(k), Some(f)) = (k.and_then(|k| typed(k, "box_key")).and_then(|k| BoxKey::from_value(&k).ok()), f) else { continue };
        let (Ok(epoch), Some(b)) = (osis_keys::aspects::from_schema(&k.epoch), f.read().and_then(|v| typed(&v, "box")).and_then(|b| SecretBox::from_value(&b).ok())) else { continue };
        let key = (*thing, k.role, epoch);
        if !core.ix.keysets_invalid.get(&key).is_some_and(|cs| cs.contains(id)) {
            continue;
        }
        for x in osis_keys::box_keysets(&b) {
            if core.ix.sealed_invalid.insert(key, (k.holder.0, x)) {
                core.touch();
            }
        }
    }
}

/// Notes the keysets an invalid `keys.0` body of `thing` (commit `id`) writes
/// (`Indexes::keysets_invalid`), and what each names (`Indexes::keysets_invalid_names`).
fn note_invalid(core: &mut Core, id: &CommitId, thing: &Tid, keysets: &[KeysetRec]) {
    for k in keysets {
        let key = (*thing, k.role, k.epoch);
        if core.ix.keysets_invalid.insert(key, *id) {
            core.touch();
        }
        for c in k.left_out.iter().flat_map(|x| x.2.iter()).chain(&k.lowerings) {
            if core.ix.keysets_invalid_names.insert(key, *c) {
                core.touch();
            }
        }
    }
}

/// Re-derives `epoch_intro` and `boxed` of `things` from their `keys.0` and `secrets.0` states,
/// and `keysets`, `names_on` and `sealed` from their valid `keys.0` and `secrets.0` parts (after
/// validity flips, drops, and at load once validity is judged): an invalid write (a removed
/// admin's backdated rotation) never makes an epoch's record or a held keyset, or puts a box
/// Established reads.
pub(crate) fn rebuild_keysets(tx: &mut Tx<'_>, things: &std::collections::BTreeSet<Tid>) -> Result<()> {
    if things.is_empty() {
        return Ok(());
    }
    tx.core.touch();
    for a in things {
        let sealed: Vec<(Role, osis_crypto::Epoch, CommitId)> = tx.core.sealed_noted(a).map(|x| x.0).collect();
        for (r, e, c) in sealed {
            tx.core.ix.sealed.remove(&(*a, c, r, e));
        }
        let held: Vec<(Role, osis_crypto::Epoch)> = tx.core.keysets_noted(a).map(|x| (x.0, x.1)).collect();
        for (r, e) in held {
            tx.core.ix.keysets.remove(&(*a, r, e));
        }
        let steps: Vec<osis_crypto::Epoch> = tx.core.steps_noted(a).map(|x| x.0).collect();
        for e in steps {
            tx.core.ix.steps.set(&(*a, e), &Default::default());
        }
        let invalid: Vec<(Role, osis_crypto::Epoch)> = tx.core.keysets_invalid_noted(a).map(|x| (x.0, x.1)).collect();
        for (r, e) in invalid {
            tx.core.ix.keysets_invalid.set(&(*a, r, e), &Default::default());
            tx.core.ix.keysets_invalid_names.set(&(*a, r, e), &Default::default());
            tx.core.ix.sealed_invalid.set(&(*a, r, e), &Default::default());
        }
        let outs: Vec<(CommitId, Tid)> = tx.core.out_noted(a).collect();
        for (c, m) in outs {
            tx.core.ix.out_causes.set(&(*a, c, m), &Default::default());
        }
        tx.core.unname(a);
    }
    let ak = osis_base::Ak::new("keys.0").map_err(|_| crate::Error::Misuse("ak"))?;
    for a in things {
        let ids: Vec<CommitId> = tx.core.ix.by_aspect.get(&(*a, ak.clone())).into_iter().flatten().map(|x| x.1).collect();
        for id in ids {
            let Some(m) = tx.core.ix.commits.get(&id).cloned() else { continue };
            let Some(ai) = m.aspect(a, &ak) else { continue };
            if !m.valid_at(ai) {
                if let Some(d) = m.dropped(ai) {
                    note_invalid(tx.core, &id, a, &d.keysets);
                }
                if let Some(d) = super::held_part(tx, &id, ai)? {
                    note_invalid(tx.core, &id, a, &KeysBody::of(d.fragment()).recs);
                }
                continue;
            }
            if let Some(d) = m.dropped(ai) {
                note_keysets(tx.core, &m.header, &id, a, &d.keysets);
            }
            if let Some(d) = super::held_part(tx, &id, ai)? {
                let body = KeysBody::of(d.fragment());
                note_keysets(tx.core, &m.header, &id, a, &body.recs);
                note_out_names(tx.core, &id, a, &body.write);
                note_steps(tx.core, a, &body.steps);
            }
        }
        refresh_boxed(tx, a)?;
        // its records' own writers are noted above
        refresh_intro(tx, &std::collections::BTreeSet::from([*a]))?;
        // the boxes of every `secrets.0` part held (a delta or a snapshot): a valid one's, and an
        // invalid one's at the keysets its commit writes invalid
        let sk = crate::flows::ak("secrets.0")?;
        let ids: Vec<CommitId> = tx.core.ix.by_aspect.get(&(*a, sk.clone())).into_iter().flatten().map(|x| x.1).collect();
        for id in ids {
            let Some(m) = tx.core.ix.commits.get(&id).cloned().filter(|m| m.header.kind.is_role()) else { continue };
            if let Some(ai) = m.aspect(a, &sk)
                && let Some(d) = super::held_part(tx, &id, ai)?
            {
                if m.valid_at(ai) {
                    note_sealed(tx.core, a, d.fragment());
                } else {
                    note_sealed_invalid(tx.core, &id, a, d.fragment());
                }
            }
        }
    }
    tx.core.judge_names();
    Ok(())
}

/// Notes the `keys.0` parts of role commit `h` whose bodies write a keyset, whatever their
/// validity (`records::OWN_SECRETS`: a fact of the body, kept once it drops or goes missing), then
/// re-reads whether their things are actors.
fn note_keyset_parts(tx: &mut Tx<'_>, h: &Header, id: &CommitId, parts: &super::PartsRead<'_>) -> Result<()> {
    if !h.kind.is_role() {
        return Ok(());
    }
    let id = *id;
    let mut things = std::collections::BTreeSet::new();
    for (i, (ai, _)) in parts.all().iter().enumerate() {
        let Some(a) = h.aspects.get(*ai) else { continue };
        if parts.keys(i).is_none_or(|k| k.write.keysets.is_empty()) {
            continue;
        }
        if tx.core.ix.keyset_parts.insert(a.tid, id) {
            tx.core.touch();
            tx.txn.put_local(&crate::engine::records::own_secrets_key(&a.tid, &id), &[], Shred::No)?;
        }
        things.insert(a.tid);
    }
    refresh_keys_state(tx, &things)
}

/// Notes the `actor.0` parts of role commit `h` whose bodies write false, whatever their validity
/// (`Indexes::unmakings`: a fact of the body, kept once it drops or goes missing): the walk reads
/// each as a closing part from here (spec/permissions.md §1.5 Close), its verdict read before the
/// commit's parts are judged.
/// Invariant (security): whether a part closes is a fact of its signed body alone (the delta
/// hash binds it), never of who relayed it or of its validity; whether it applies is the walk's
/// alone (its path gives admin on the thing at its key), so a removed admin's backdated
/// un-making falls with its author as a self-removal does.
pub(crate) fn note_unmakings(tx: &mut Tx<'_>, h: &Header, id: &CommitId, parts: &[(usize, Decoded)]) -> Result<()> {
    if h.kind != Kind::Role {
        return Ok(());
    }
    let mut any = false;
    for (ai, d) in parts {
        let Some(a) = h.aspects.get(*ai).filter(|a| a.ak.as_str() == "actor.0") else { continue };
        if d.fragment().read() != Some(Value::Bool(false)) || !tx.core.ix.unmakings.put(Unmakings(()), (*id, a.tid), ()) {
            continue;
        }
        any = true;
    }
    if any {
        tx.core.touch();
        tx.core.ix.held.touch_commit(*id);
        tx.core.update_timelines();
    }
    Ok(())
}

/// Re-reads whether each of `things` is an actor from its `actor.0` state (spec/keys.md §1
/// Actors, `Indexes::actors`): true or not where any part of it is held, else unknown. Called on
/// every `actor.0` state change and at load.
pub(crate) fn refresh_actor(tx: &mut Tx<'_>, things: &std::collections::BTreeSet<Tid>) -> Result<()> {
    let ak = crate::flows::ak("actor.0")?;
    for t in things {
        let state = tx.state(t, &ak)?.map(|f| f.read() == Some(osis_base::Value::Bool(true)));
        if state != tx.core.ix.actors.get(t).copied() {
            tx.core.touch();
            match state {
                Some(a) => tx.core.ix.actors.insert(*t, a),
                None => tx.core.ix.actors.remove(t),
            };
        }
    }
    Ok(())
}

/// Drops from `keyset_parts` each held keyset part of `things` whose commit is forgotten. Called
/// once a keyset part is noted, after validity flips and at load.
pub(crate) fn refresh_keys_state(tx: &mut Tx<'_>, things: &std::collections::BTreeSet<Tid>) -> Result<()> {
    for t in things {
        let ids: Vec<CommitId> = tx.core.ix.keyset_parts.get(t).into_iter().flatten().copied().collect();
        for id in ids {
            if tx.core.ix.commits.get(&id).is_none() {
                tx.core.touch();
                tx.core.ix.keyset_parts.remove(t, &id);
                tx.txn.remove_local(&crate::engine::records::own_secrets_key(t, &id), Shred::No)?;
            }
        }
    }
    Ok(())
}

/// The `secrets.0` write a delta makes: keyed entries put, keyed entries reset removed (a removal
/// record carries its entry's key, spec/crdt.md §5.6).
pub(crate) fn secrets_write(delta: &Fragment) -> SecretsWrite {
    let mut w = SecretsWrite::default();
    if let Some(m) = map(field(delta, 0)) {
        for (_, r, k, f) in m.entries() {
            let Some(k) = k.and_then(|k| typed(k, "box_key")).and_then(|k| BoxKey::from_value(&k).ok()) else { continue };
            match (r, f.and_then(Fragment::read)) {
                (_, Some(v)) => {
                    if let Some(b) = typed(&v, "box").and_then(|b| SecretBox::from_value(&b).ok()) {
                        w.boxes.insert(k, b);
                    }
                }
                (Some(_), None) => {
                    w.removed.insert(k);
                }
                (None, None) => {}
            }
        }
    }
    if let Some(m) = map(field(delta, 1)) {
        for (_, _, k, f) in m.entries() {
            if let (Some(k), Some(Value::Bytes(b))) = (k.and_then(|k| typed(k, "history_key")).and_then(|k| HistoryKey::from_value(&k).ok()), f.and_then(Fragment::read)) {
                w.history.insert(k, b);
            }
        }
    }
    if let Some(m) = map(field(delta, crate::flows::READERS)) {
        for (_, r, k, f) in m.entries() {
            let Some(k) = k.and_then(|k| typed(k, "box_key")).and_then(|k| BoxKey::from_value(&k).ok()) else { continue };
            match (r, f.and_then(Fragment::read).and_then(|v| typed(&v, "box")).and_then(|b| SecretBox::from_value(&b).ok())) {
                (_, Some(b)) => {
                    w.readers.insert(k, b);
                }
                (Some(_), None) => {
                    w.removed.insert(k);
                }
                (None, None) => {}
            }
        }
    }
    w
}

/// The paths of the box and history keys `delta` writes: what `secrets_patch` reads of the
/// state, so every page holding an entry of one must be loaded first (`Tx::ensure_paths`).
pub(crate) fn secrets_paths(delta: &Fragment) -> Vec<Vec<osis_crdt::PathSeg>> {
    use osis_crdt::PathSeg;
    [0u64, 1, crate::flows::READERS].iter().flat_map(|i| map(field(delta, *i)).into_iter().flat_map(|m| m.entries()).filter_map(|(_, _, k, _)| Some(vec![PathSeg::Field(*i), PathSeg::Key(k?.clone())])).collect::<Vec<_>>()).collect()
}

/// Brings `read`, `secrets.0` as decoded before `delta` joined into `state`, up to date: the
/// delta's keys alone read again, O(log n) each. `state` holds every entry of those keys
/// (`secrets_paths`). False when it resets more than its entries, a key does not read as
/// one value, or a reset's key reads as gone: decode.
pub(crate) fn secrets_patch(read: &mut ct::Secrets, delta: &Fragment, state: &Fragment) -> bool {
    /// The value of key `k` in map `m`, if it has one; `None` when it does not read as one.
    fn one(m: Option<&osis_crdt::Map>, k: &Value) -> Option<Option<Value>> {
        match m.map(|m| m.live(k)).unwrap_or_default().as_slice() {
            [] => Some(None),
            [(_, f)] => f.read().map(Some),
            _ => None,
        }
    }
    let plain = matches!(delta, Fragment::Struct(_)) && [0, 1].iter().all(|i| field(delta, *i).is_none_or(|f| matches!(f, Fragment::Map(_)) && f.reset().is_none()));
    // reader boxes count by what is at their key and by their commits (`rotation::readers`):
    // a delta writing one, or a box at a key holding one, is decoded whole
    if delta.reset().is_some() || !plain || field(delta, crate::flows::READERS).is_some() {
        return false;
    }
    for (_, r, k, _) in map(field(delta, 0)).into_iter().flat_map(|m| m.entries()) {
        let Some(raw) = k else { return false };
        let Some(key) = typed(raw, "box_key").and_then(|k| BoxKey::from_value(&k).ok()) else { return false };
        if read.readers.contains_key(&key) {
            return false;
        }
        match one(map(field(state, 0)), raw) {
            Some(None) => {
                if r.is_some() {
                    return false;
                }
                read.boxes.remove(&key);
            }
            Some(Some(v)) => {
                let Some(b) = typed(&v, "box").and_then(|b| SecretBox::from_value(&b).ok()) else { return false };
                read.boxes.insert(key, b);
            }
            None => return false,
        }
    }
    for (_, r, k, _) in map(field(delta, 1)).into_iter().flat_map(|m| m.entries()) {
        let Some(raw) = k else { return false };
        let Some(key) = typed(raw, "history_key").and_then(|k| HistoryKey::from_value(&k).ok()) else { return false };
        match one(map(field(state, 1)), raw) {
            Some(None) => {
                if r.is_some() {
                    return false;
                }
                read.history.remove(&key);
            }
            Some(Some(Value::Bytes(b))) => {
                read.history.insert(key, b);
            }
            _ => return false,
        }
    }
    true
}

/// What a `keys.0` delta writes: the keysets it puts (one per role in a rotation), its step
/// entries and left-out records.
pub(crate) fn keys_write(delta: &Fragment) -> KeysWrite {
    let mut w = KeysWrite::default();
    for p in keyset_puts(delta) {
        w.keysets.insert(p.role, p.keyset);
    }
    w.out = out_records(delta);
    if let Some(m) = map(field(delta, crate::flows::STEPS)) {
        for (_, _, k, f) in m.entries() {
            let (Some(k), Some(v)) = (k.and_then(|k| typed(k, "step_key")).and_then(|t| ct::StepKey::from_value(&t).ok()), f.and_then(Fragment::read)) else { continue };
            let Some(c) = typed_read(osis_schema::core_schema(), &v, &Type::Named("epoch".into(), Vec::new())).ok().and_then(|v| ct::Epoch::from_value(&v).ok()) else { continue };
            if let (Ok(e), Ok(c)) = (osis_keys::aspects::from_schema(&k.epoch), osis_keys::aspects::from_schema(&c)) {
                w.steps.insert((e, k.key), c);
            }
        }
    }
    w
}

/// The left-out records of a grant a `keys.0` delta or state puts (spec/keys.md §12 Left out):
/// per box key, the holder's keysets with their causes.
pub(crate) fn out_records(f: &Fragment) -> std::collections::BTreeMap<BoxKey, std::collections::BTreeMap<osis_crypto::Epoch, std::collections::BTreeSet<CommitId>>> {
    let mut out = std::collections::BTreeMap::new();
    let Some(m) = map(field(f, crate::flows::OUT)) else { return out };
    let ty = Type::Map(Box::new(Type::Named("epoch".into(), Vec::new())), Box::new(Type::Set(Box::new(Type::Blob))));
    for (_, _, k, f) in m.entries() {
        let (Some(k), Some(v)) = (k.and_then(|k| typed(k, "box_key")).and_then(|t| BoxKey::from_value(&t).ok()), f.and_then(Fragment::read)) else { continue };
        let Some(xs) = typed_read(osis_schema::core_schema(), &v, &ty).ok().and_then(|v| std::collections::BTreeMap::<ct::Epoch, std::collections::BTreeSet<CommitId>>::from_value(&v).ok()) else { continue };
        out.insert(k, xs.into_iter().filter_map(|(x, c)| Some((osis_keys::aspects::from_schema(&x).ok()?, c))).collect());
    }
    out
}

/// A `keys.0` delta writing a keyset that records a holder left out at a keyset with no
/// cause (spec/wire.md §7 Left out: nonempty), a random keyset whose public keys are not exactly
/// its role's (spec/wire.md §7 Public keys: `key` on write, a valid Ed25519 key), or a frozen
/// keyset of write or admin or carrying a list, KEM key or write key (spec/wire.md §7 Frozen
/// keyset) is bad
/// input (spec/commits.md §4): judged from the delta alone.
pub(crate) fn check_keysets(h: &Header, (ai, d): &(usize, Decoded)) -> Result<()> {
    if !h.aspects.get(*ai).is_some_and(|a| a.ak.as_str() == "keys.0") {
        return Ok(());
    }
    if keyset_puts(d.fragment()).iter().any(|p| p.key.as_ref() != Some(&p.keyset.epoch)) {
        return Err(crate::error::Error::BadInput("a keyset put under another epoch's key"));
    }
    let w = keys_write(d.fragment());
    if w.keysets.values().any(|ks| ks.left_out.values().any(|xs| xs.values().any(std::collections::BTreeSet::is_empty))) || w.out.values().any(|xs| xs.is_empty() || xs.values().any(std::collections::BTreeSet::is_empty)) {
        return Err(crate::error::Error::BadInput("a keyset recording a keyset left out with no cause"));
    }
    if w.keysets.iter().any(|(r, ks)| ks.frozen.is_some() && (*r > Role::Read || ks.kem_key.is_some() || !ks.supersedes.is_empty() || !ks.left_out.is_empty())) {
        return Err(crate::error::Error::BadInput("a frozen keyset of write or admin, or with a list or KEM key"));
    }
    // a frozen keyset carries no public key; any other exactly its role's
    let keyed = |r: &Role, ks: &ct::Keyset| ks.frozen.is_none() && *r == Role::Write;
    if w.keysets.iter().any(|(r, ks)| ks.key.as_ref().and_then(signing_key_bytes).is_some() != keyed(r, ks) || ks.key.is_some() != keyed(r, ks)) {
        return Err(crate::error::Error::BadInput("a keyset's public keys not its role's"));
    }
    Ok(())
}

/// A `signing_key`'s raw Ed25519 public key, where it is a valid one.
pub(crate) fn signing_key_bytes(k: &ct::SigningKey) -> Option<[u8; 32]> {
    match k {
        ct::SigningKey::Ed25519(b) => osis_crypto::VerifyingKey::from_slice(b).ok().map(|k| k.to_bytes()),
    }
}

pub(crate) fn keyset_of_value(v: &Value) -> Option<ct::Keyset> {
    ct::Keyset::from_value(&typed(v, "keyset")?).ok()
}

/// Inputs gathered before a commit's deltas join: per thing, its `secrets.0` part and `keys.0`
/// write.
pub(crate) struct Pending {
    id: CommitId,
    ai: usize,
    thing: Tid,
    keys: KeysWrite,
}

pub(crate) fn before_join(tx: &mut Tx<'_>, h: &Header, id: &CommitId, parts: &super::PartsRead<'_>, valid: &[bool]) -> Result<Vec<Pending>> {
    note_keyset_parts(tx, h, id, parts)?;
    let mut out = Vec::new();
    let mut own = std::collections::BTreeSet::new();
    for (i, (ai, _)) in parts.all().iter().enumerate() {
        let (Some(a), Some(k)) = (h.aspects.get(*ai), parts.keys(i)) else { continue };
        if valid.get(*ai).copied().unwrap_or(false) {
            note_keysets(tx.core, h, id, &a.tid, &k.recs);
            note_out_names(tx.core, id, &a.tid, &k.write);
            note_steps(tx.core, &a.tid, &k.steps);
            if h.kind == Kind::Role && !k.recs.is_empty() {
                own.insert(a.tid);
            }
        } else {
            note_invalid(tx.core, id, &a.tid, &k.recs);
        }
    }
    // a rotation commit arriving after a snapshot's copy of its records leaves the state as it
    // was: its records' rotation commit is read again here
    refresh_intro(tx, &own)?;
    tx.core.judge_names();
    // the boxes every valid `secrets.0` part puts, a snapshot's included (`Indexes::sealed`), and
    // those an invalid one puts at the keysets its commit writes invalid (`Indexes::sealed_invalid`)
    for (ai, d) in parts.all() {
        if let Some(a) = h.aspects.get(*ai).filter(|a| a.ak.as_str() == "secrets.0")
            && h.kind.is_role()
        {
            if valid.get(*ai).copied().unwrap_or(false) {
                note_sealed(tx.core, &a.tid, d.fragment());
            } else {
                note_sealed_invalid(tx.core, id, &a.tid, d.fragment());
            }
        }
    }
    if h.kind != Kind::Role {
        return Ok(out);
    }
    for (ai, d) in parts.all() {
        let Some(a) = h.aspects.get(*ai) else { continue };
        if a.ak.as_str() != "secrets.0" {
            continue;
        }
        let Decoded::Delta(d) = d else { continue };
        note_boxes_to(tx.core, &a.tid, &d.fragment);
        // an invalid commit's epochs count for nothing (spec/keys.md §9 Established and current)
        if !valid.get(*ai).copied().unwrap_or(false) {
            continue;
        }
        // a rotation's keyset counts only valid: its history boxes alone need no more than a
        // history add's role (`keyset_validity`)
        let keys = (parts.all().iter().enumerate())
            .find_map(|(i, (x, k))| match (h.aspects.get(*x), k) {
                (Some(b), Decoded::Delta(_)) if b.tid == a.tid && valid.get(*x).copied().unwrap_or(false) => parts.keys(i).map(|k| k.write.clone()),
                _ => None,
            })
            .unwrap_or_default();
        out.push(Pending { id: *id, ai: *ai, thing: a.tid, keys });
    }
    Ok(out)
}

/// After the joins: the applied rotations, `secrets.0` snapshots held, and the boxes
/// of invalid `secrets.0` deltas (`read_invalid`).
pub(crate) fn after_join(tx: &mut Tx<'_>, h: &Header, parts: &[(usize, Decoded)], valid: &[bool], pending: Vec<Pending>) -> Result<()> {
    tx.core.touch();
    if h.kind == Kind::Role {
        for (ai, d) in parts {
            if let (Some(a), Decoded::Delta(d)) = (h.aspects.get(*ai), d)
                && a.ak.as_str() == "secrets.0"
                && !valid.get(*ai).copied().unwrap_or(false)
            {
                read_invalid(tx, &h.id(), h.author, a.tid, &d.fragment)?;
            }
        }
    }
    // per part, the write of all its held deltas at once
    let mut done = std::collections::BTreeSet::new();
    for p in pending {
        if !done.insert((p.id, p.ai)) {
            continue;
        }
        let mut w = SecretsWrite::default();
        if let Some(Decoded::Delta(d)) = super::held_part(tx, &p.id, p.ai)? {
            w.extend(secrets_write(&d.fragment));
        }
        edit_rotations(tx, p.thing, |e| {
            let _ = w.rotated(e, p.id, &p.keys);
        })?;
    }
    if h.kind == Kind::RoleSnapshot {
        for (ai, d) in parts {
            let Some(a) = h.aspects.get(*ai) else { continue };
            if a.ak.as_str() != "secrets.0" || !valid.get(*ai).copied().unwrap_or(false) {
                continue;
            }
            let Decoded::Snapshot(s) = d else { continue };
            let Some(sv) = s.fragment.read().and_then(|v| crate::engine::secrets::secrets_value(&v)) else { continue };
            edit_epochs(tx, a.tid, |e| {
                let _ = osis_keys::snapshot_keyed(&sv, h.id(), e);
            });
        }
    }
    Ok(())
}

/// A held commit's `secrets.0` delta became invalid: its rotations, or a snapshot's keying, no
/// longer count (another valid commit of the same epoch keeps it); its boxes stay open for
/// reading (`read_invalid`).
pub(crate) fn invalidated(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<()> {
    let Some((a, author)) = tx.core.ix.commits.get(c).and_then(|m| Some((m.header.aspects.get(ai)?.clone(), m.view.author))) else { return Ok(()) };
    if a.ak.as_str() != "secrets.0" {
        return Ok(());
    }
    tx.core.touch();
    if let Some(e) = tx.core.ix.secrets.get_mut(&a.tid) {
        e.invalidate(c);
    }
    if let Some(Decoded::Delta(d)) = super::held_part(tx, c, ai)? {
        read_invalid(tx, c, author, a.tid, &d.fragment)?;
    }
    Ok(())
}

/// Held commit `c`'s `keys.0` part on `thing` turned valid (`now_valid`) or invalid: the
/// rotation it makes with its valid `secrets.0` delta counts or no longer does. Invariant
/// (security): a rotation counts only with its keyset valid (spec/keys.md §2 Who
/// rotates): a `secrets.0` delta of history boxes alone needs only a history add's role, so
/// without this a reader's rotation would make an epoch current (spec/keys.md §1 Supersedes)
/// that its holders hold for reading only.
pub(crate) fn keyset_validity(tx: &mut Tx<'_>, c: &CommitId, thing: Tid, now_valid: bool) -> Result<()> {
    let Some(m) = tx.core.ix.commits.get(c).cloned() else { return Ok(()) };
    let Ok(ak) = osis_base::Ak::new("secrets.0") else { return Ok(()) };
    tx.core.touch();
    if !now_valid {
        if let Some(e) = tx.core.ix.secrets.get_mut(&thing) {
            e.invalidate(c);
        }
        return Ok(());
    }
    if let Some(ai) = m.aspect(&thing, &ak).filter(|ai| m.valid_at(*ai)) {
        revalidated(tx, c, ai)?;
    }
    Ok(())
}

/// Opens, for reading only, the boxes and history boxes of held role commit `id`'s invalid
/// `secrets.0` delta on `thing` (spec/keys.md §9 Reading-only secrets: a box proves itself by what it opens,
/// a box opens whether or not its commit counts), then what that opens in turn
/// (`flows::reopen_from`: the history boxes of `thing`'s other invalid commits, the boxes
/// sealed to `thing`). What it gives is never encrypted under, and goes with the commit
/// (`unindex`) or once an applied valid box carries it.
pub(crate) fn read_invalid(tx: &mut Tx<'_>, id: &CommitId, author: Tid, thing: Tid, delta: &Fragment) -> Result<()> {
    if read_invalid_delta(tx, id, author, thing, delta)? {
        crate::flows::reopen_from(tx, thing)?;
    }
    Ok(())
}

/// `read_invalid` of one delta alone; whether it gave anything.
fn read_invalid_delta(tx: &mut Tx<'_>, id: &CommitId, author: Tid, thing: Tid, delta: &Fragment) -> Result<bool> {
    let mut w = secrets_write(delta);
    // what a drop took it gives no more (`seal_invalid`)
    let sealed = sealed_roles(tx, id, &thing)?;
    let open = |r: Role| sealed & role_bits([r]) == 0;
    w.boxes.retain(|k, _| open(k.role));
    w.readers.retain(|k, _| open(k.role));
    w.history.retain(|k, _| open(k.role));
    if w.boxes.is_empty() && w.history.is_empty() {
        return Ok(false);
    }
    let s = ct::Secrets { boxes: w.boxes, history: w.history.into_iter().collect(), readers: w.readers };
    Ok(read_for_reading(tx, &thing, &s, osis_keys::Unchecked { author, commit: *id }))
}

/// The invalid `secrets.0` deltas on `thing` held (`read_invalid`), opened again: an opener of
/// theirs came to be held, `thing` itself included (`flows::reopen_from`). O(the commits
/// invalid there). Whether anything was learned.
pub(crate) fn reread_invalid(tx: &mut Tx<'_>, thing: &Tid) -> Result<bool> {
    let mut learned = false;
    for (c, ai, author) in invalid_parts(tx.core, thing) {
        if let Some(Decoded::Delta(d)) = super::held_part(tx, &c, ai)? {
            learned |= read_invalid_delta(tx, &c, author, *thing, &d.fragment)?;
        }
    }
    Ok(learned)
}

/// Ingests `s` of `thing` for reading only, sourced from `from` (`SecretsRead::Pending`);
/// whether it gave anything.
fn read_for_reading(tx: &mut Tx<'_>, thing: &Tid, s: &ct::Secrets, from: osis_keys::Unchecked) -> bool {
    tx.core.touch();
    let (learned, full) = tx.core.ingest_noting_full(thing, s, crate::engine::secrets::SecretsRead::Pending(from), &osis_keys::Alts::default());
    for (r, cap) in full {
        tx.core.waits.cap_refused(from, *thing, r, cap);
    }
    if learned {
        tx.core.waits.read_from(from);
        return true;
    }
    if tx.core.reading_full(thing) {
        tx.core.waits.box_refused(from.commit);
    }
    false
}

/// What `thing`'s `secrets.0` snapshot carries (spec/keys.md §9 Established and
/// current): `state` less every entry at an epoch not established here, names aside
/// (`osis_keys::unvouched`), so the snapshot bases only what this node verified; the commits
/// writing those stay beside it, uncovered. Those commits, which the snapshot must not list in `Absorbed` (spec/crdt.md §8:
/// else a node holding the snapshot but not such a body judges it covered and never fetches what
/// was left out). A state that does not read as `secrets.0` is refused, never carried whole.
pub(crate) fn vouched_only(core: &Core, thing: &Tid, state: &mut Fragment) -> Result<std::collections::BTreeSet<CommitId>> {
    const UNREAD: crate::Error = crate::Error::Misuse("secrets.0 state does not read (spec/keys.md §4 Boxes)");
    let s = state.read().and_then(|v| crate::engine::secrets::secrets_value(&v)).ok_or(UNREAD)?;
    #[cfg(test)]
    if core.faults.vouch_all {
        return Ok(Default::default());
    }
    let e = core.epochs(thing).unwrap_or_default();
    let out = osis_keys::unvouched(&s, &e).map_err(|_| UNREAD)?;
    let boxes: Vec<osis_base::Value> = out.boxes.iter().map(|k| k.to_value()).collect();
    let mut dots = state.leave_out(0, &boxes);
    dots.extend(state.leave_out(1, &out.history.iter().map(|k| k.to_value()).collect::<Vec<_>>()));
    dots.extend(state.leave_out(2, &boxes));
    Ok(dots
        .iter()
        .filter_map(|d| match osis_crdt::fact_source(&d.src).kind() {
            osis_crdt::SourceKind::Commit(c) => Some(*c),
            _ => None,
        })
        .collect())
}

/// A held commit's `secrets.0` delta became valid again (re-grant): applied as received.
pub(crate) fn revalidated(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<()> {
    let Some(h) = tx.core.ix.commits.get(c).map(|m| m.header.clone()) else { return Ok(()) };
    let Some(a) = h.aspects.get(ai).cloned() else { return Ok(()) };
    if a.ak.as_str() != "secrets.0" {
        return Ok(());
    }
    let mut secrets = SecretsWrite::default();
    match super::held_part(tx, c, ai)? {
        Some(Decoded::Delta(d)) => secrets.extend(secrets_write(&d.fragment)),
        Some(Decoded::Snapshot(s)) => {
            let Some(sv) = s.fragment.read().and_then(|v| crate::engine::secrets::secrets_value(&v)) else { return Ok(()) };
            tx.core.touch();
            edit_epochs(tx, a.tid, |e| {
                let _ = osis_keys::snapshot_keyed(&sv, *c, e);
            });
            return Ok(());
        }
        None => {}
    }
    let mut keys = KeysWrite::default();
    if let Some(ki) = h.aspect_index(&a.tid, "keys.0")
        && tx.core.ix.commits.get(c).is_some_and(|m| m.valid_at(ki))
        && let Some(Decoded::Delta(d)) = super::held_part(tx, c, ki)?
    {
        keys = keys_write(&d.fragment);
    }
    tx.core.touch();
    edit_rotations(tx, a.tid, |e| {
        let _ = secrets.rotated(e, *c, &keys);
    })
}

/// `edit_epochs` with a rotation's keyset: one bringing a frozen keyset reads `thing`'s
/// `secrets.0` again, since the record keeps what a derived epoch's history box opens only where
/// a rotation of it is held (`Core::ingest_keyed`), and what it opens in turn.
fn edit_rotations(tx: &mut Tx<'_>, thing: Tid, f: impl FnOnce(&mut osis_keys::ThingEpochs)) -> Result<()> {
    let frozen = |tx: &Tx<'_>| -> usize {
        tx.core.ix.secrets.get(&thing).map_or(0, |e| ROLES.iter().map(|r| e.role(*r).epochs().map(|(_, i)| i.rotations.values().filter(|l| l.frozen.is_some()).count()).sum::<usize>()).sum())
    };
    let before = frozen(tx);
    edit_epochs(tx, thing, f);
    if frozen(tx) > before && crate::apply::ingest_secrets_keys(tx, &thing, &[], &[])? {
        crate::flows::reopen_from(tx, thing)?;
    }
    Ok(())
}

/// Edits `thing`'s epochs. An edit that learns nothing leaves no entry: the
/// index holds what is on disk.
pub(crate) fn edit_epochs(tx: &mut Tx<'_>, thing: Tid, f: impl FnOnce(&mut osis_keys::ThingEpochs)) {
    let before = tx.core.ix.secrets.get(&thing).cloned().unwrap_or_default();
    let mut e = before.clone();
    f(&mut e);
    if e != before {
        tx.core.ix.secrets.insert(thing, e);
    }
}

/// (pending commit, thing) whose boxes the lost-access forgetting kept (`rotation::boxes_kept`):
/// never read as candidates (they would keep the lost secrets for good), only applied.
pub(crate) const SEALED: &[u8] = b"b/";

/// (thing, commit) whose invalid `secrets.0` part on the thing gives, for reading, no secret of
/// the roles a drop of the thing took (`seal_invalid`); value: those roles, a bit each
/// (`role_bits`). Read by `read_invalid`. Outlives the commit: a loss that keeps the thing in a
/// blind store forgets a commit whose parts were all on it, and its pull anew takes it again
/// (spec/keys.md §15 Lost access). Goes with the thing (`unseal_thing`).
const INVALID_SEALED: &[u8] = b"bs/";

fn invalid_sealed_key(id: &CommitId, a: &Tid) -> Vec<u8> {
    [INVALID_SEALED, a.as_bytes(), &id.0[..]].concat()
}

/// `roles` as `INVALID_SEALED`'s value: bit i for `Role::ALL[i]`.
fn role_bits(roles: impl IntoIterator<Item = Role>) -> u8 {
    roles.into_iter().fold(0, |b, r| b | 1 << Role::ALL.iter().position(|x| *x == r).unwrap_or(0))
}

/// The roles `INVALID_SEALED` seals for `id`'s part on `a`.
fn sealed_roles(tx: &mut Tx<'_>, id: &CommitId, a: &Tid) -> Result<u8> {
    Ok(tx.txn.get_local(&invalid_sealed_key(id, a))?.and_then(|v| v.first().copied()).unwrap_or(0))
}

/// Whether held role commit `id`'s `secrets.0` part on `a` is held and invalid: its boxes give
/// for reading only (`read_invalid`).
fn invalid_on(core: &crate::engine::Core, id: &CommitId, a: &Tid) -> bool {
    core.ix.commits.get(id).is_some_and(|m| m.header.kind == Kind::Role && m.header.aspect_index(a, "secrets.0").is_some_and(|ai| !m.valid_at(ai) && m.holds(ai)))
}

/// The held role commits with an invalid `secrets.0` part on `a` (their boxes give for reading
/// only, `read_invalid`), each with that part's index and author.
fn invalid_parts(core: &crate::engine::Core, a: &Tid) -> Vec<(CommitId, usize, Tid)> {
    let Ok(ak) = osis_base::Ak::new("secrets.0") else { return Vec::new() };
    (core.ix.invalid.get(&(*a, ak.clone())).into_iter().flatten())
        .filter_map(|c| {
            let m = core.ix.commits.get(c).filter(|m| m.header.kind == Kind::Role)?;
            m.aspect(a, &ak).filter(|ai| !m.valid_at(*ai) && m.holds(*ai)).map(|ai| (*c, ai, m.view.author))
        })
        .collect()
}

/// A drop of `a` took its secrets of `roles` (spec/keys.md §15 Lost access): every invalid
/// `secrets.0` part held on `a` gives, for reading, no secret of them again. Invariant: what a
/// drop took comes back only by a box applied valid (as for a sealed pending box, `SEALED`),
/// whichever box gave it: the drop's input (the reading sources) never decides it, as a node's
/// own rotation it applied valid, then invalid once its lowering arrived, is none. Read again
/// for reading (the next reading of `a`'s invalid parts, a load, the part forgotten and taken
/// again, the commit forgotten whole and taken again), such a box would give the dropped secrets
/// back, the loss would stand again, and each pass would drop them anew without end. O(the
/// commits invalid on `a`).
pub(crate) fn seal_invalid(tx: &mut Tx<'_>, a: &Tid, roles: &[Role]) -> Result<()> {
    for (id, _, _) in invalid_parts(tx.core, a) {
        let had = sealed_roles(tx, &id, a)?;
        let bits = had | role_bits(roles.iter().copied());
        if bits != had {
            tx.txn.put_local(&invalid_sealed_key(&id, a), &[bits], Shred::No)?;
        }
    }
    Ok(())
}

/// Thing `a`'s seals (`seal_invalid`) go with it: the node forgets it whole.
pub(crate) fn unseal_thing(tx: &mut Tx<'_>, a: &Tid) -> Result<()> {
    let prefix = [INVALID_SEALED, a.as_bytes()].concat();
    for k in tx.scan_rows(&prefix, |k, _| Ok([prefix.as_slice(), k].concat()))? {
        tx.txn.remove_local(&k, Shred::No)?;
    }
    Ok(())
}

pub(crate) fn sealed_key(c: &CommitId, a: &Tid) -> Vec<u8> {
    [SEALED, &c.0[..], a.as_bytes()].concat()
}

/// Opens, read-only, the boxes of a pending role commit addressed to this node or a thing
/// it holds (spec/keys.md §9 Established and current: such secrets are "kept for
/// reading"): the epochs are recorded unestablished, so a grantee whose grant waits for the
/// target's `created.0` and chain can open the target's unit and download them. Parts are
/// decoded unverified, so what they yield is reading-only: never encrypted under, and replaced
/// by an applied valid box (spec/keys.md §9 Established and current).
/// Then what that opens in turn (`flows::reopen_from`).
pub(crate) fn read_pending_boxes(tx: &mut Tx<'_>, blob: &osis_commit::CommitBlob, id: &CommitId) -> Result<()> {
    for a in read_boxes(tx, blob, id)? {
        crate::flows::reopen_from(tx, a)?;
    }
    Ok(())
}

/// Pending commit `id`'s boxes read for reading (`read_for_reading`), its parts again while
/// one learns (a part's secrets may open another's boxes), then the secrets that would open
/// more of them noted (`note_awaits`). The things that learned.
fn read_boxes(tx: &mut Tx<'_>, blob: &osis_commit::CommitBlob, id: &CommitId) -> Result<Vec<Tid>> {
    let reads = pending_boxes(tx, blob, id)?;
    let mut learned = Vec::new();
    loop {
        let mut any = false;
        for (a, s, from) in &reads {
            // what boxes to `a` opens with it, as for an invalid box (`read_invalid`): the same
            // secrets whatever the order the commits came in
            if read_for_reading(tx, a, s, *from) {
                any = true;
                learned.push(*a);
            }
        }
        if !any {
            break;
        }
    }
    let awaits = reads.iter().flat_map(|(a, s, _)| osis_keys::needs(a, s).into_iter().filter(move |n| n.history || n.holder != *a)).filter(|n| !opens(tx.core, n)).collect();
    note_awaits(tx.core, id, awaits);
    learned.sort();
    learned.dedup();
    Ok(learned)
}

/// Whether `n`'s secret is held as reading a pending commit's boxes uses it
/// (`Core::ingest_view`): a box's in its holder's view or held link key, checked; a history
/// box's in the thing's record, reading-only included.
fn opens(core: &Core, n: &osis_keys::Need) -> bool {
    if n.history {
        return core.ix.secrets.get(&n.holder).is_some_and(|e| e.role(n.role).reading_secret(&n.epoch).is_some());
    }
    core.epochs(&n.holder).is_some_and(|e| e.role(n.role).secret(&n.epoch).is_some()) || core.link_key_epochs(&n.holder).is_some_and(|e| e.role(n.role).secret(&n.epoch).is_some())
}

/// Sets pending commit `id`'s awaited secrets (`Indexes::pend_awaits`) to `awaits`: those its
/// boxes' last read found not held, none once it pends no more (`waits::set_pending`).
pub(crate) fn note_awaits(core: &mut Core, id: &CommitId, mut awaits: Vec<osis_keys::Need>) {
    awaits.sort();
    awaits.dedup();
    if core.ix.pend_awaited.get(id).map(|v| v.as_slice()) == Some(awaits.as_slice()) {
        return;
    }
    let was = core.ix.pend_awaited.get(id).cloned().unwrap_or_default();
    for n in was.iter() {
        core.ix.pend_awaits.remove(&n.holder, &(*n, *id));
    }
    for n in &awaits {
        core.ix.pend_awaits.insert(n.holder, (*n, *id));
    }
    // a holder awaited holds boxes: listed down its record chain, so its derived epochs moving
    // read again what awaits them (`flows::derived_below`)
    let holders: std::collections::BTreeSet<Tid> = was.iter().chain(&awaits).map(|n| n.holder).collect();
    match awaits.is_empty() {
        true => core.ix.pend_awaited.remove(id),
        false => core.ix.pend_awaited.insert(*id, std::sync::Arc::new(awaits)),
    };
    for h in holders {
        core.note_boxes(h);
    }
}

/// After `opener` learned secrets (`flows::reopen_from`), the pending commits awaiting one now
/// held (`Indexes::pend_awaits`) have their boxes read again (`read_boxes`), in commit-id order:
/// those awaiting a secret its record gained (`Work::learned`), or with `moved` (its view
/// moved past its record: derived epochs, a link key taken up) every one awaiting a secret of
/// it. Invariant: a pending commit's read gives more than its last only once a secret it
/// awaits is held (what else it rests on, the reading-only caps, wakes it through `Waits`), so
/// every arrival order reads alike and as the open's sweep does. O(the secrets learned, or
/// with `moved` those awaited of `opener`, and the commits read), never the commits merely
/// naming it. The things that learned.
pub(crate) fn reread_pending(tx: &mut Tx<'_>, opener: &Tid, moved: bool) -> Result<Vec<Tid>> {
    let learned = tx.core.work.learned.remove(opener).unwrap_or_default();
    let mut due = std::collections::BTreeSet::new();
    if let Some(awaiting) = tx.core.ix.pend_awaits.get(opener) {
        let mut looked = 0;
        let mut look = |n: &osis_keys::Need, c: &CommitId| {
            looked += 1;
            if opens(tx.core, n) {
                due.insert(*c);
            }
        };
        if moved {
            awaiting.iter().for_each(|(n, c)| look(n, c));
        } else {
            for (role, epoch) in learned {
                let at = |history, c| (osis_keys::Need { holder: *opener, role, epoch, history }, c);
                awaiting.range(at(false, CommitId([0; 32]))..=at(true, CommitId([u8::MAX; 32]))).for_each(|(n, c)| look(n, c));
            }
        }
        osis_base::costs::count("pending: awaited secrets looked at", looked);
    }
    osis_base::costs::count("pending: boxes read again", due.len() as u64);
    let mut out = Vec::new();
    for c in due {
        let Some(blob) = tx.txn.get_pending(&c)?.as_ref().and_then(super::decode_pending) else { continue };
        out.extend(read_boxes(tx, &blob, &c)?);
    }
    Ok(out)
}

/// Every pending commit's boxes read (`read_pending_boxes`), its awaited secrets noted: the open's
/// sweep (`flows::reopen_all`), as each arrival reads them.
pub(crate) fn read_all_pending(tx: &mut Tx<'_>) -> Result<()> {
    let ids: Vec<CommitId> = tx.core.ix.pending.keys().copied().collect();
    read_boxes_of(tx, ids)
}

/// The boxes of pending commits `ids` the reading-only caps refused and have room for now
/// (`waits::wake`) read again, as the open's sweep reads them: in commit-id order.
pub(crate) fn read_refused(tx: &mut Tx<'_>, ids: &std::collections::BTreeSet<CommitId>) -> Result<()> {
    osis_base::costs::count("reading-only: refused read again", ids.len() as u64);
    read_boxes_of(tx, ids.iter().copied().filter(|c| tx.core.ix.pending.contains_key(c)).collect())
}

fn read_boxes_of(tx: &mut Tx<'_>, ids: Vec<CommitId>) -> Result<()> {
    for c in ids {
        if let Some(blob) = tx.txn.get_pending(&c)?.as_ref().and_then(super::decode_pending) {
            read_pending_boxes(tx, &blob, &c)?;
        }
    }
    Ok(())
}

/// What `read_pending_boxes` reads of pending commit `id`: per thing, its `secrets.0` write.
pub(crate) fn pending_boxes(tx: &mut Tx<'_>, blob: &osis_commit::CommitBlob, id: &CommitId) -> Result<Vec<(Tid, ct::Secrets, osis_keys::Unchecked)>> {
    let mut per: std::collections::BTreeMap<Tid, ct::Secrets> = std::collections::BTreeMap::new();
    for (a, w) in pending_secrets_writes(blob, id) {
        let s = per.entry(a).or_default();
        s.boxes.extend(w.boxes);
        s.history.extend(w.history);
    }
    let mut out = Vec::new();
    for (a, s) in per {
        if (s.boxes.is_empty() && s.history.is_empty()) || tx.txn.get_local(&sealed_key(id, &a))?.is_some() {
            continue;
        }
        out.push((a, s, osis_keys::Unchecked { author: blob.header.author, commit: *id }));
    }
    Ok(out)
}

/// Drops the reading-only secrets commit `id` gave: it applied (its boxes are checked now), was
/// dropped or forgotten (spec/keys.md §9 Established and current). Those of a thing its held `secrets.0` part on is
/// invalid stay (`read_invalid`). A thing they were the only secrets of is left to the
/// lost-access trigger, which drops them with what they read.
pub(crate) fn forget_unchecked(tx: &mut Tx<'_>, id: &CommitId) -> Result<()> {
    let prefix = [SEALED, &id.0[..]].concat();
    let sealed = tx.scan_rows(&prefix, |k, _| Ok([prefix.as_slice(), k].concat()))?;
    for k in sealed {
        tx.txn.remove_local(&k, Shred::No)?;
    }
    let things: Vec<Tid> = tx.core.ix.secrets.iter().filter(|(_, e)| ROLES.iter().any(|r| e.role(*r).epochs().any(|(_, i)| i.sources().any(|u| u.commit == *id)))).map(|(t, _)| *t).collect();
    let (kept, things): (Vec<Tid>, Vec<Tid>) = things.into_iter().partition(|a| invalid_on(tx.core, id, a));
    let mut lost = Vec::new();
    for a in things {
        let Some(mut e) = tx.core.ix.secrets.get(&a).cloned() else { continue };
        e.drop_reading_from(id);
        // a thing left with no secret is the lost-access trigger's: it forgets what they read
        if !e.holds_any() {
            lost.push(a);
            continue;
        }
        tx.core.touch();
        tx.core.ix.secrets.insert(a, e);
    }
    if kept.is_empty() {
        tx.core.waits.forgot(id);
    }
    crate::rotation::touch_held(tx, lost);
    Ok(())
}

/// The `secrets.0` writes of a held, not applied role commit, per thing, decoded
/// unverified (what `read_pending_boxes` reads; the lost-access trigger's pending grants).
pub(crate) fn pending_secrets_writes(blob: &osis_commit::CommitBlob, id: &CommitId) -> Vec<(Tid, SecretsWrite)> {
    pending_deltas(blob, id, |a| a.ak.as_str() == "secrets.0").into_iter().map(|(t, d)| (t, secrets_write(&d))).collect()
}

/// The deltas of a held, not applied role commit's parts whose header entry `keep` takes, with
/// their things, decoded unverified; none while its header lists are not resolved.
fn pending_deltas(blob: &osis_commit::CommitBlob, id: &CommitId, keep: impl Fn(&osis_commit::AspectEntry) -> bool) -> Vec<(Tid, Fragment)> {
    let h = &blob.header;
    if !h.kind.is_role() || !h.is_resolved() {
        return Vec::new();
    }
    let mut interner = osis_crdt::Interner::new();
    let mut out = Vec::new();
    for p in &blob.parts {
        let Some(a) = h.aspects.get(p.ai).filter(|a| keep(a)) else { continue };
        let Ok(cx) = osis_commit::delta_ctx(h, id, p.ai, &mut interner) else { continue };
        let Ok(d) = osis_crdt::decode_delta(&p.delta, &cx, &mut interner, None) else { continue };
        out.push((a.tid, d.fragment));
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use crate::flows::Lowering;

    /// A thing whose mint admin is `admin`, made by peer `i`, held by every peer.
    fn thing_of(lp: &mut LocalPeer, i: usize, admin: Tid) -> Tid {
        let e = &mut lp.peers[i].engine;
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, admin);
        m.set(t, &osis_base::Ak::new("x:reg.0").unwrap(), &Value::Str("new".into())).unwrap();
        e.commit(m).unwrap().unwrap();
        lp.hold(t);
        t
    }

    /// `thing_of`, minted an actor: things may be minted with it as admin.
    fn actor_of(lp: &mut LocalPeer, i: usize, admin: Tid) -> Tid {
        let e = &mut lp.peers[i].engine;
        let t = e.new_actor(admin).unwrap();
        let mut m = Mutation::new();
        m.set(t, &osis_base::Ak::new("x:reg.0").unwrap(), &Value::Str("new".into())).unwrap();
        e.commit(m).unwrap().unwrap();
        lp.hold(t);
        t
    }

    fn send(lp: &mut LocalPeer, from: usize, to: usize, ids: &[CommitId]) {
        for id in ids {
            if let Some(pk) = lp.package_carried(from, to, id).unwrap() {
                lp.deliver(to, &pk).unwrap();
            }
        }
    }

    use crate::engine::secrets::MAX_READING_THINGS;
    use crate::local_peer::LocalPeer;
    use crate::Mutation;
    use osis_base::{CommitId, Role, Tid, Value, Time};
    use osis_crypto::{Epoch, Secret32};
    use osis_keys::{ThingEpochs, Unchecked};
    use osis_schema::Codec;
    use osis_schema::core_types as ct;

    fn reading_only(n: u8, commit: CommitId) -> ThingEpochs {
        let mut a = ThingEpochs::default();
        a.read.set_reading_secret(Epoch::new(1, [n; 32]).unwrap(), Secret32::from_bytes([n; 32]), Unchecked { author: Tid::from_bytes([n; 15]), commit });
        a
    }

    // spec/keys.md §9 Reading-only secrets: boxes of pending commits are read, but the node holds a bounded number
    // of things through reading-only secrets alone; past it a pending grant's boxes are not read.
    // A genuine grant past the cap reads its boxes once an applied one frees a place, or it waits
    // for good on the unit those secrets open.
    #[test]
fn refused_boxes_read_when_a_grant_applies() {
        let (mut lp, ps) = LocalPeer::accounts(2, 0, Time(1_700_000_000_000)).unwrap();
        let (me, b) = (ps[0], ps[1]);
        let thing = |lp: &mut LocalPeer| {
            let mut m = Mutation::new();
            let t = lp.peers[0].engine.new_thing(&mut m, me);
            m.set(t, &osis_base::Ak::new("x:a.0").unwrap(), &Value::Int(1)).unwrap();
            let c = lp.peers[0].commit(m).unwrap().unwrap();
            lp.hold(t);
            lp.send_certificates(0, 1, &t).unwrap();
            (t, c)
        };
        let ((t1, c1), (t2, _)) = (thing(&mut lp), thing(&mut lp));
        let value = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        // each grant's commits (giving the thing a unit of its own, then the grant)
        let mut grant = |t: &Tid| {
            let e = &mut lp.peers[0].engine;
            e.grant(t, &b, &value).unwrap().commits
        };
        let (p1, p2) = (grant(&t1), grant(&t2));
        let g1 = *p1.last().unwrap();
        lp.peers[1].engine.checks.poked = true;
        // a pass in flight: the things below, held of nothing else, wait for it
        let p = lp.peers[1].engine.begin_pass();
        lp.peers[1].engine.passes_in_flight(&[p].into()).unwrap();
        for n in 0..MAX_READING_THINGS - 1 {
            let n = u8::try_from(n).unwrap();
            lp.peers[1].engine.core.ix.secrets.insert(Tid::from_bytes([n; 15]), reading_only(n, CommitId([n; 32])));
        }
        // the grants' commits reach the grantee before their things' records
        for c in p1.iter().chain(&p2) {
            let pk = lp.package_carried(0, 1, c).unwrap().unwrap();
            lp.deliver(1, &pk).unwrap();
        }
        let held = |lp: &LocalPeer, t: &Tid| lp.peers[1].engine.core.ix.secrets.get(t).is_some_and(|e| e.read.holds_any());
        assert!(held(&lp, &t1));
        assert!(!held(&lp, &t2), "past the cap");
        // the first grant's thing arrives: it applies, its secret is checked, a place is free
        let created = lp.package_carried(0, 1, &c1).unwrap().unwrap();
        lp.deliver(1, &created).unwrap();
        lp.peers[1].reexamine().unwrap();
        assert!(!lp.peers[1].engine.pending().iter().any(|(c, _)| *c == g1), "applied");
        assert!(held(&lp, &t2), "read once a place is free");
    }

    // spec/keys.md §9 (Reading-only secrets): pending boxes are read for reading only, apply::waits: what a pending
    // commit's boxes teach depends only on what its wait follows. Here the grant on `a` (mint
    // admin `u`, whose epochs the grantee holds) waits for `a`'s record; `u`'s establishment
    // changing (computed from applied commits and roles) wakes no wait, so reading the boxes again
    // must give nothing new: no derived establishment from `u`.
    #[test]
    fn pending_boxes_read_no_chain() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let b = lp.peers[1].engine.tid();
        let grant = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        let u = lp.peers[0].engine.new_actor(me).unwrap();
        let mut m = Mutation::new();
        m.set(u, &osis_base::Ak::new("x:a.0").unwrap(), &Value::Int(1)).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.hold(u);
        lp.peers[0].engine.grant(&u, &b, &grant).unwrap();
        lp.sync(0, 1).unwrap();
        assert!(lp.peers[1].engine.core.epochs(&u).is_some_and(|e| !e.read.current().is_empty()), "the grantee holds u's established epochs");
        let mut m = Mutation::new();
        let a = lp.peers[0].engine.new_thing(&mut m, u);
        m.set(a, &osis_base::Ak::new("x:a.0").unwrap(), &Value::Int(2)).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.hold(a);
        let g = *lp.peers[0].engine.grant(&a, &b, &grant).unwrap().commits.last().unwrap();
        let p = lp.peers[0].engine.package(&g).unwrap().unwrap();
        // the grant's commit reaches the grantee before its fire
        lp.hold_tells(true);
        lp.deliver(1, &p).unwrap();
        assert!(!lp.peers[1].engine.commit_ids().contains(&g), "waits for a's record");
    }

    /// Peer 0 is mint admin of thing `t` (`x:a.0` = 1); peer 1 is the grantee, holding nothing of peer 0;
    /// peers 2.. are throwaway authors unknown to the grantee.
    fn grantee_world(n: usize) -> (LocalPeer, Tid) {
        LocalPeer::cached(&format!("apply::keys::grantee_world/{n}"), || grantee_build(n))
    }

    fn grantee_build(n: usize) -> (LocalPeer, Tid) {
        let mut lp = LocalPeer::fresh(n, Time(1_700_000_000_000));
        let me = lp.peers[0].engine.tid();
        // the granter holds the grantee's keys
        lp.sync(1, 0).unwrap();
        lp.sync(1, 0).unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, me);
        m.set(t, &osis_base::Ak::new("x:a.0").unwrap(), &Value::Int(1)).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        (lp, t)
    }

    /// Floods the grantee (peer 1) with `per` bogus pending commits from each throwaway author
    /// (peers `authors`): each boxes it a fresh read secret of `t` at a fresh epoch, built past the
    /// writer rules. Returns the commits it delivered.
    fn flood(lp: &mut LocalPeer, t: Tid, authors: std::ops::Range<usize>, per: usize) -> Vec<CommitId> {
        let b = lp.peers[1].engine.tid();
        let keys = osis_keys::HolderKeys::from_keys(&lp.peers[1].engine.get_typed(&b, &ct::KEYS).unwrap().unwrap()).unwrap();
        let rec = lp.peers[0].engine.get_typed(&t, &ct::CREATED).unwrap().unwrap();
        let mut sent = Vec::new();
        for x in authors {
            for i in 0..per {
                let mut held = ThingEpochs::default();
                held.sync.set_established(Epoch::new(1, [0; 32]).unwrap(), osis_keys::Provenance::Fixed);
                held.read.set_established(Epoch::new(1, [0; 32]).unwrap(), osis_keys::Provenance::Fixed);
                let rcpt = osis_keys::Recipient { holder: b, role: Role::Read, keys: keys.clone(), floor: 0 };
                let mut rng = osis_crypto::SeededRng::from_u64(osis_base::testenv::seed_at(&[x as u64, i as u64]));
                let rot = osis_keys::rotate(&t, &[Role::Sync, Role::Read].into(), &held, &ct::Secrets::default(), &[rcpt], &osis_keys::Names::default(), &mut rng).unwrap();
                let v = ct::Secrets { boxes: rot.secrets.boxes, history: rot.secrets.history.into_iter().collect(), ..Default::default() }.to_value();
                let bytes = forge_role_commit(lp, x, t, &rec, &v);
                sent.push(osis_commit::CommitBlob::decode(&bytes).unwrap().id());
                assert!(matches!(lp.peers[1].receive(&bytes, Vec::new()).unwrap(), crate::Ingested::Pending(_, crate::Reason::MissingChain(_) | crate::Reason::UnknownCreated(_))), "a bogus commit cannot be judged at the grantee");
            }
        }
        sent
    }

    /// A role commit by peer `by` setting `t`'s `secrets.0` to `v`, signed past every writer rule
    /// (its author may hold no chain to `t`).
    fn forge_role_commit(lp: &mut LocalPeer, by: usize, t: Tid, rec: &osis_base::CreationRecord, v: &Value) -> Vec<u8> {
        use osis_commit::{AspectWrite, CommitBuilder, Form, Kind, MemoryBlobs, writer_ctx};
        use osis_crdt::{Delta, Source, Writer, create, encode_delta};
        let ak = osis_base::Ak::new("secrets.0").unwrap();
        let author = lp.peers[by].engine.tid();
        lp.peers[by].clock.advance(1);
        let ts = osis_base::Ts::make(lp.peers[by].engine.wall(), 0).unwrap();
        let view = osis_schema::core_schema().view(ak.as_str()).unwrap();
        let mut w = Writer::new(ts, Source::commit(CommitId([0; 32])), 1);
        let f = create(&mut w, &view, v).unwrap();
        let r = w.range();
        let cx = writer_ctx(Form::Commit, Kind::Role, ts, author, r.lo, r.hi);
        let bytes = encode_delta(&Delta { nonce: [7; 16], fragment: f }, &cx, None).unwrap();
        let mut cb = CommitBuilder::new(Kind::Role, ts, author, osis_commit::Path::default(), Form::Commit);
        let mut aw = AspectWrite::new(t, ak.clone(), r.lo, r.hi, bytes.clone());
        aw.purge_by = osis_commit::retention::write_purge_by(ak.as_str(), None, None).unwrap();
        cb.aspects.push(aw);
        let forge_key = lp.peers[by].engine.identity().signing().clone();
        cb.build(&forge_key, &lp.peers[0].engine.hand_secrets(std::slice::from_ref(rec)), &mut MemoryBlobs::default(), &mut osis_crypto::SeededRng::from_u64(0)).unwrap().commit.encode()
    }

    /// A pending commit by peer `by` boxing peer 1 a fresh read secret of `t`.
    fn forged_grant(lp: &mut LocalPeer, by: usize, t: Tid) {
        let b = lp.peers[1].engine.tid();
        let keys = osis_keys::HolderKeys::from_keys(&lp.peers[1].engine.get_typed(&b, &ct::KEYS).unwrap().unwrap()).unwrap();
        let rec = lp.peers[0].engine.get_typed(&t, &ct::CREATED).unwrap().unwrap();
        let mut held = ThingEpochs::default();
        held.read.set_established(Epoch::new(1, [0; 32]).unwrap(), osis_keys::Provenance::Fixed);
        let rcpt = osis_keys::Recipient { holder: b, role: Role::Read, keys, floor: 0 };
        let rot = osis_keys::rotate(&t, &[Role::Read].into(), &held, &ct::Secrets::default(), &[rcpt], &osis_keys::Names::default(), &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        let v = ct::Secrets { boxes: rot.secrets.boxes, history: rot.secrets.history.into_iter().collect(), ..Default::default() }.to_value();
        let bytes = forge_role_commit(lp, by, t, &rec, &v);
        assert!(matches!(lp.peers[1].receive(&bytes, Vec::new()).unwrap(), crate::Ingested::Pending(_, crate::Reason::MissingChain(_) | crate::Reason::UnknownCreated(_))));
    }

    /// Peer 1 reads `t` (checked secrets), then is removed by peer 0; the removal applied.
    fn removed_reader() -> (LocalPeer, Tid) {
        LocalPeer::cached("apply::keys::removed_reader", removed_build)
    }

    fn removed_build() -> (LocalPeer, Tid) {
        let (mut lp, t) = grantee_world(3);
        let b = lp.peers[1].engine.tid();
        let grant = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &grant).unwrap();
        lp.sync(0, 1).unwrap();
        assert_eq!(lp.peers[1].engine.get(&t, &osis_base::Ak::new("x:a.0").unwrap()).unwrap(), Some(Value::Int(1)));
        (lp, t)
    }

    // spec/keys.md §15 No secret taken back, Undecided, spec/keys.md §7 Roles secrets: node 1,
    // removed from t by peer 0, its loss not carried out (t's read secrets still held), gets a
    // rotation concurrent with the removal by peer 2, an admin that had not seen it, boxing it a
    // new epoch: it takes neither that epoch's secret nor its roles secret (else it reads and
    // writes under that epoch); its role undecided, it holds them for reading only, and once a
    // complete pass of t's unit judged the role, not at all.
    #[test]
    fn a_removed_node_takes_no_roles_secret_from_a_concurrent_box() {
        let (mut lp, t) = removed_reader();
        let (a, b, c) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        lp.sync(2, 0).unwrap();
        let admin = ct::Grant { role: Role::Admin, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &c, &admin).unwrap();
        lp.sync(0, 2).unwrap();
        lp.sync(1, 2).unwrap();
        lp.peers[0].engine.lower(&t, &Lowering { holder: b, new: None, retain: None }).unwrap();
        lp.peers[2].engine.rotate_boxing_only(&[t], &[Role::Read], &[a, b, c]).unwrap().expect("rotated");
        let e2 = lp.peers[2].engine.epochs(&t).unwrap().read.newest().unwrap();
        for from in [0, 2] {
            for pk in lp.packages_to(from, 1).unwrap() {
                lp.deliver(1, &pk).unwrap();
            }
        }
        let e1 = lp.peers[1].engine.epochs(&t).unwrap();
        assert!(e1.read.held().next().is_some(), "its loss is not carried out yet");
        let i = e1.read.get(&e2);
        assert!(i.is_some(), "the box arrived");
        assert!(i.is_none_or(|i| i.checked().is_none() && i.checked_roles().is_none()), "taken: {i:?}");
        assert!(i.is_some_and(|i| i.secret.is_some() && i.undecided), "undecided, held for reading: {i:?}");
        lp.peers[1].engine.upkeep_after_pass(&t).unwrap();
        let i = lp.peers[1].engine.epochs(&t).unwrap().read.get(&e2).cloned();
        assert!(i.as_ref().is_none_or(|i| i.secret.is_none() && i.roles.is_none()), "judged by a pass: {i:?}");
    }

    // spec/keys.md §1 Epochs and keysets (`keys.0` vouches for no secret): a writer
    // re-publishing the current read epoch with another epoch's keys, applied at a late joiner
    // before or after the grant that boxes it that epoch, drops nothing: the joiner holds and
    // wraps under the genuine secret.
    #[test]
    fn bogus_keyset_drops_no_secret() {
        use osis_crdt::{Op, PathOp, PathSeg};
        for junk_first in [true, false] {
            let mut lp = LocalPeer::fresh(4, Time(1_700_000_000_000));
            lp.sync_all().unwrap();
            let me = lp.peers[0].engine.tid();
            let (w, d, m) = (lp.peers[1].engine.tid(), lp.peers[2].engine.tid(), lp.peers[3].engine.tid());
            let mut mu = Mutation::new();
            let t = lp.peers[0].engine.new_thing(&mut mu, me);
            mu.set(t, &osis_base::Ak::new("x:a.0").unwrap(), &Value::Int(1)).unwrap();
            lp.peers[0].commit(mu).unwrap();
            lp.hold(t);
            let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
            lp.peers[0].engine.grant(&t, &w, &grant(Role::Write)).unwrap();
            lp.peers[0].engine.grant(&t, &m, &grant(Role::Read)).unwrap();
            lp.peers[0].engine.lower(&t, &Lowering { holder: m, new: None, retain: None }).unwrap();
            let e0 = lp.peers[0].engine.epochs(&t).unwrap();
            let e = e0.read.newest().unwrap();
            let genuine = e0.read.secret(&e).unwrap().secret().clone();
            lp.sync(0, 1).unwrap();
            // the writer's `keys.0`: E's keyset with another secret's keys
            let junk = osis_keys::keyset(Role::Read, &e, &Secret32::from_bytes([0x66; 32]).into(), &Default::default(), &Default::default(), true);
            let mut mu = Mutation::new();
            mu.op(t, &ct::KEYS, PathOp { path: vec![PathSeg::Field(0), PathSeg::Key(junk.epoch.to_value())], op: Op::Put(junk.to_value()) }).unwrap();
            mu.unchecked();
            lp.peers[1].engine.core.faults.skip_writer_rules = true;
            lp.peers[1].commit(mu).unwrap().unwrap();
            lp.peers[1].engine.core.faults.skip_writer_rules = false;
            if junk_first {
                lp.sync(1, 0).unwrap();
            }
            lp.peers[0].engine.grant(&t, &d, &grant(Role::Read)).unwrap();
            lp.sync(0, 2).unwrap();
            if !junk_first {
                lp.sync(1, 2).unwrap();
            }
            assert_eq!(lp.peers[2].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap().read.get(&junk.epoch).map(|k| &k.kem_key), Some(&junk.kem_key), "the writer's keys applied (written into E's entry: fields it leaves default stay)");
            let ed = lp.peers[2].engine.epochs(&t).unwrap();
            assert_eq!(ed.read.newest_held().map(|(e, s)| (e, s.secret())), Some((e, &genuine)), "junk first: {junk_first}");
            assert_eq!(lp.peers[2].engine.wrap_secret(&t, None).unwrap().as_ref(), Some(&genuine));
        }
    }

    fn remove(lp: &mut LocalPeer, t: Tid) {
        let b = lp.peers[1].engine.tid();
        lp.peers[0].engine.lower(&t, &Lowering { holder: b, new: None, retain: None }).unwrap();
        lp.sync(0, 1).unwrap();
        assert_eq!(lp.peers[1].engine.core.role_now(&b, &t), None);
    }

    // spec/keys.md §15 (drop lost secrets),
    // spec/keys.md §15 Lost access: a pending commit boxing the removed node, by an author with
    // no role to grant on the thing, keeps nothing: it is held until it applies, so it would
    // keep the secrets for good.
    #[test]
    fn strangers_pending_box_keeps_no_lost_secrets() {
        let (mut lp, t) = removed_reader();
        forged_grant(&mut lp, 2, t);
        remove(&mut lp, t);
        assert!(lp.peers[1].engine.role_duties().unwrap().contains(&t));
        assert!(lp.peers[1].engine.core.ix.secrets.get(&t).is_none());
        assert_eq!(lp.peers[1].engine.get(&t, &osis_base::Ak::new("x:a.0").unwrap()).unwrap(), None);
    }

    /// Whether peer 1 holds the `secrets.0` part on `t` of held commit `id`.
    fn holds_secrets(lp: &mut LocalPeer, id: &CommitId, t: Tid) -> bool {
        let Some(bytes) = lp.peers[1].engine.commit_bytes(id).unwrap() else { return false };
        let blob = osis_commit::CommitBlob::decode(&bytes).unwrap();
        blob.parts.iter().any(|p| blob.header.aspects.get(p.ai).is_some_and(|a| a.tid == t && a.ak.as_str() == "secrets.0"))
    }

    // spec/keys.md §15 Lost access: a re-grant held pending past the removal and outside the wait (here
    // ahead of the removed node's clock) keeps its boxes through the forgetting the removal
    // triggers, so once it applies the node holds the role and its secrets.
    #[test]
    fn late_regrant_keeps_its_boxes() {
        let (mut lp, t) = grantee_world(2);
        let b = lp.peers[1].engine.tid();
        let grant = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &grant).unwrap();
        lp.sync(0, 1).unwrap();
        let removal = lp.peers[0].engine.lower(&t, &Lowering { holder: b, new: None, retain: None }).unwrap();
        lp.peers[0].clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
        let regrant = *lp.peers[0].engine.grant(&t, &b, &grant).unwrap().commits.last().unwrap();
        let pk = lp.peers[0].engine.package(&regrant).unwrap().unwrap();
        assert!(matches!(lp.deliver(1, &pk).unwrap(), crate::Ingested::Pending(_, crate::Reason::Drift)));
        for id in &removal.commits {
            let pk = lp.peers[0].engine.package(id).unwrap().unwrap();
            lp.deliver(1, &pk).unwrap();
        }
        assert_eq!(lp.peers[1].engine.core.role_now(&b, &t), None, "removed; the re-grant pending");
        lp.peers[1].engine.role_duties().unwrap();
        lp.peers[1].engine.drop_lost_secrets().unwrap();
        assert!(lp.peers[1].engine.core.ix.secrets.get(&t).is_none(), "outside the wait: dropped, candidates too");
        assert_eq!(lp.peers[1].engine.get(&t, &osis_base::Ak::new("x:a.0").unwrap()).unwrap(), None, "content forgotten");
        assert!(holds_secrets(&mut lp, &regrant, t), "the boxes stay");
        lp.peers[1].clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
        lp.peers[1].reexamine().unwrap();
        assert_eq!(lp.peers[1].engine.core.role_now(&b, &t), Some(Role::Read), "the re-grant applied");
        let checked = lp.peers[1].engine.core.ix.secrets.get(&t).is_some_and(|e| e.read.held().next().is_some());
        assert!(checked, "its boxes came with it");
    }

    /// The most reading candidates of one role (each role keeps its own budget).
    fn candidates(lp: &LocalPeer, t: &Tid) -> usize {
        lp.peers[1].engine.core.ix.secrets.get(t).map_or(0, |e| osis_keys::ROLES.iter().map(|r| e.role(*r).held_newest_first().len()).max().unwrap_or(0))
    }

    // spec/keys.md §9 (Reading-only secrets): secrets from pending commits kept as reading candidates: a flood of
    // bogus pending commits from throwaway authors leaves at most the shared unknown-author
    // pool (`MAX_READING_PER_AUTHOR`), within the role's `MAX_READING`.
    #[test]
    fn bogus_flood_bounded_by_caps() {
        let (mut lp, t) = grantee_world(5);
        let n = lp.peers.len();
        let sent = flood(&mut lp, t, 2..n, 30).len();
        assert!(sent > osis_keys::MAX_READING_PER_AUTHOR);
        let n = candidates(&lp, &t);
        assert_eq!(n, osis_keys::MAX_READING_PER_AUTHOR, "throwaway authors share one budget");
        assert!(n <= osis_keys::MAX_READING);
    }

    // spec/keys.md §9 (Reading-only secrets), notes/engine-roles.md Ingestion: which author
    // budget a reading-only source counts in is a function of what is held, not of arrival order.
    // Author X's bogus commits fill the chainless pool while X's chain is unknown; once X's chain
    // is held they are X's own, and chainless author Y has the pool, as when X's chain came first,
    // whether it comes before Y's commits or after them (Y's, refused while X's filled the pool,
    // read once X's chain frees it, as the open's sweep reads them: the debug index check, the
    // live index the store opened afresh).
    #[test]
    fn author_budget_follows_held_chain() {
        let per = osis_keys::MAX_READING_PER_AUTHOR + 4;
        // X's chain synced after `at` of the two floods
        let run = |at: usize| {
            let (mut lp, t) = grantee_world(4);
            for (i, x) in [2, 3].into_iter().enumerate() {
                if i == at {
                    lp.sync(2, 1).unwrap();
                }
                flood(&mut lp, t, x..x + 1, per);
            }
            if at == 2 {
                lp.sync(2, 1).unwrap();
            }
            candidates(&lp, &t)
        };
        let early = run(0);
        assert_eq!(early, 2 * osis_keys::MAX_READING_PER_AUTHOR, "X's own budget and the chainless pool");
        assert_eq!([run(1), run(2)], [early; 2], "the chain's arrival order changes nothing");
    }

    // spec/keys.md §9 (Reading-only secrets), notes/principles.md (Fast by construction): a
    // secret learned reads again only the pending commits awaiting it, never every one naming
    // its thing. Each of a flood's commits gives the grantee a fresh epoch of `t` and needs no
    // other's, so the reads again stay flat as the flood grows. Fails when a learned secret reads
    // again every pending commit on `t` (n²/2 reads).
    #[test]
    fn a_learned_secret_reads_again_only_what_awaits_it() {
        let work = |n: usize| {
            let (mut lp, t) = grantee_world(3);
            osis_base::costs::take();
            flood(&mut lp, t, 2..3, n);
            let work = osis_base::costs::take().iter().filter(|x| x.0.starts_with("pending: ")).map(|x| x.2).sum::<u64>();
            assert_eq!(candidates(&lp, &t), n, "every commit of the flood reads");
            work
        };
        let (small, big) = (work(8), work(32));
        assert!(big <= 4 * small.max(8), "work in proportion to the flood: {small} at 8, {big} at 32");
    }

    // spec/links.md §1 (the link key: its secrets derived from the seed), spec/keys.md §9 (Reading-only
    // secrets): a pending commit's box to link key L, come while L is not held, opens for reading
    // once L is taken up, though no record learned L's secrets (they come from the seed:
    // `flows::take_up_opener`). Fails when a take-up reads again only the pending commits
    // awaiting what a record learned.
    #[test]
    fn a_pending_box_to_a_link_key_opens_once_it_is_held() {
        let (mut lp, t) = grantee_world(3);
        let (seed, k) = (osis_crypto::Secret32::from_bytes([5; 32]), Tid::from_bytes([6; 15]));
        let l = crate::identity::link_key_tid(&seed, k);
        let mut held = ThingEpochs::default();
        held.read.set_established(Epoch::new(1, [0; 32]).unwrap(), osis_keys::Provenance::Fixed);
        let keys = osis_keys::HolderKeys::default().with_own(&ThingEpochs::link_key(&l, &seed));
        let rcpt = osis_keys::Recipient { holder: l, role: Role::Read, keys, floor: 0 };
        let rot = osis_keys::rotate(&t, &[Role::Read].into(), &held, &ct::Secrets::default(), &[rcpt], &osis_keys::Names::default(), &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        let v = ct::Secrets { boxes: rot.secrets.boxes, history: rot.secrets.history.into_iter().collect(), ..Default::default() }.to_value();
        let rec = lp.peers[0].engine.get_typed(&t, &ct::CREATED).unwrap().unwrap();
        let bytes = forge_role_commit(&mut lp, 2, t, &rec, &v);
        assert!(matches!(lp.peers[1].receive(&bytes, Vec::new()).unwrap(), crate::Ingested::Pending(..)));
        assert_eq!(candidates(&lp, &t), 0, "L is not held");
        lp.peers[1].engine.hold_link_key(seed, k).unwrap();
        assert_eq!(candidates(&lp, &t), 1, "the box to L opens for reading");
        lp.peers[1].engine.check_index();
    }

    // spec/keys.md §3 (Derived epochs), §12 (Seal), §9 (Reading-only secrets): a pending
    // commit's symmetric box to `x` at a derived epoch (x minted with admin `u`), come while no
    // secret of `u` is held, opens for reading once `u`'s secrets come: `x`'s view moved, though
    // no record of `x` learned anything and `x` holds no box of its own. Fails when only things
    // holding applied boxes are read again as their mint admin learns.
    #[test]
    fn a_pending_box_at_a_derived_epoch_opens_once_its_base_is_held() {
        let (mut lp, t) = grantee_world(3);
        let (me, b) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let u = lp.peers[0].engine.new_actor(me).unwrap();
        let mut m = Mutation::new();
        let x = lp.peers[0].engine.new_thing(&mut m, u);
        m.set(x, &osis_base::Ak::new("x:a.0").unwrap(), &Value::Int(2)).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.hold(u);
        lp.hold(x);
        // x shown to the grantee's user: it holds no role there yet
        lp.show(&x, 1).unwrap();
        lp.sync(0, 1).unwrap();
        assert!(lp.peers[1].engine.core.created(&x).is_some(), "the grantee holds x's record");
        let xe = lp.peers[0].engine.core.epochs(&x).unwrap();
        let mut held = ThingEpochs::default();
        held.read.set_established(Epoch::new(1, [0; 32]).unwrap(), osis_keys::Provenance::Fixed);
        let keys = osis_keys::HolderKeys::default().with_own(&xe);
        let rcpt = osis_keys::Recipient { holder: x, role: Role::Read, keys, floor: 0 };
        let rot = osis_keys::rotate(&t, &[Role::Read].into(), &held, &ct::Secrets::default(), &[rcpt], &osis_keys::Names::default(), &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        assert!(rot.secrets.boxes.values().all(|b| matches!(b, ct::SecretBox::Symmetric(_))), "a symmetric box at x's derived epoch");
        let v = ct::Secrets { boxes: rot.secrets.boxes, history: rot.secrets.history.into_iter().collect(), ..Default::default() }.to_value();
        let rec = lp.peers[0].engine.get_typed(&t, &ct::CREATED).unwrap().unwrap();
        let bytes = forge_role_commit(&mut lp, 2, t, &rec, &v);
        assert!(matches!(lp.peers[1].receive(&bytes, Vec::new()).unwrap(), crate::Ingested::Pending(..)));
        assert_eq!(candidates(&lp, &t), 0, "no secret of u is held");
        let grant = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&u, &b, &grant).unwrap();
        lp.sync(0, 1).unwrap();
        assert!(lp.peers[1].engine.core.epochs(&x).is_some_and(|e| e.read.held().next().is_some()), "x's derived epochs held");
        assert_eq!(candidates(&lp, &t), 1, "the box to x opens for reading");
        lp.peers[1].engine.check_index();
    }

    // spec/keys.md §9 (Reading-only secrets): X's commits refused in the chainless pool, which
    // Y's fill, count in X's own budget once X's chain is held, and read there; they leave the
    // pool's list (re-examined on its chain, they would read anyway), so a slot freed there reads
    // Z's lowest refused alone.
    #[test]
    fn a_chain_gives_its_authors_refused_their_own_budget() {
        let per = osis_keys::MAX_READING_PER_AUTHOR;
        let (mut lp, t) = grantee_world(5);
        let ys = flood(&mut lp, t, 3..4, per);
        let xs = flood(&mut lp, t, 2..3, 4);
        let zs = flood(&mut lp, t, 4..5, 2);
        assert!(!xs.iter().chain(&zs).any(|c| sources(&lp, &t).contains(c)), "the pool is full");
        lp.sync(2, 1).unwrap();
        assert!(xs.iter().all(|c| sources(&lp, &t).contains(c)), "X's own budget takes them");
        lp.peers[1].engine.check_index();
        osis_base::costs::take();
        assert!(lp.peers[1].engine.release_entry(&ys[0]).unwrap());
        let reread = osis_base::costs::take().iter().filter(|x| x.0 == "reading-only: refused read again").map(|x| x.2).sum::<u64>();
        assert!(sources(&lp, &t).contains(zs.iter().min().unwrap()), "Z's lowest in Y's place");
        assert_eq!(reread, 1, "read again: the room freed");
        lp.peers[1].engine.check_index();
    }

    /// The reading-only sources of `t`'s read epochs at the grantee.
    fn sources(lp: &LocalPeer, t: &Tid) -> std::collections::BTreeSet<CommitId> {
        lp.peers[1].engine.core.ix.secrets.get(t).map(|e| e.read.epochs().flat_map(|(_, i)| i.sources().map(|u| u.commit)).collect()).unwrap_or_default()
    }

    // spec/keys.md §9 (Reading-only secrets): a source leaving frees its room for what the cap
    // refused, read in commit-id order as an open of the store reads it. X's commits fill the
    // chainless pool and Y's are refused; X's first goes with its last entry, and Y's lowest
    // reads in its place. Reading again costs the room freed, never the commits refused. Then
    // X's chain, X refused nothing: its sources leave the pool, and Y's rest read.
    #[test]
    fn budget_freed_by_a_source_or_its_authors_chain_reads_the_refused() {
        let per = osis_keys::MAX_READING_PER_AUTHOR;
        let run = |refused: usize| {
            let (mut lp, t) = grantee_world(4);
            let xs = flood(&mut lp, t, 2..3, per);
            let ys = flood(&mut lp, t, 3..4, refused);
            assert_eq!(candidates(&lp, &t), per);
            osis_base::costs::take();
            assert!(lp.peers[1].engine.release_entry(&xs[0]).unwrap());
            let reread = osis_base::costs::take().iter().filter(|x| x.0 == "reading-only: refused read again").map(|x| x.2).sum::<u64>();
            let s = sources(&lp, &t);
            assert_eq!(candidates(&lp, &t), per, "one of Y's in X's place");
            assert!(!s.contains(&xs[0]) && s.contains(ys.iter().min().unwrap()), "the lowest refused reads");
            assert_eq!(s.iter().filter(|c| ys.contains(c)).count(), 1);
            lp.peers[1].engine.check_index();
            lp.sync(2, 1).unwrap();
            let s = sources(&lp, &t);
            assert!(ys.iter().all(|c| s.contains(c)), "the pool takes Y's rest");
            lp.peers[1].engine.check_index();
            reread
        };
        assert_eq!((run(4), run(40)), (1, 1), "read again: the room freed");
    }

    // spec/keys.md §9 (Reading-only secrets): a refused commit read again may take none of the
    // room it was read for (its epoch held since), and its cap is looked at again in the same
    // pass. Y's commits are refused in the full chainless pool, its lowest boxing the read epoch
    // of peer 0's grant to peer 1, which then applies; a slot freed in the pool reads that one
    // (taking nothing), then Y's other. Failed when a cap was looked at only when its room moved.
    #[test]
    fn a_refused_read_taking_no_room_reads_the_next() {
        let per = osis_keys::MAX_READING_PER_AUTHOR;
        let (mut lp, t) = grantee_world(4);
        let xs = flood(&mut lp, t, 2..3, per);
        let ys = flood(&mut lp, t, 3..4, 1);
        let b = lp.peers[1].engine.tid();
        lp.peers[0].engine.grant(&t, &b, &ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        let granted = lp.peers[0].engine.get(&t, &osis_base::Ak::new("secrets.0").unwrap()).unwrap().unwrap();
        let rec = lp.peers[0].engine.get_typed(&t, &ct::CREATED).unwrap().unwrap();
        let copy = loop {
            let bytes = forge_role_commit(&mut lp, 3, t, &rec, &granted);
            let id = osis_commit::CommitBlob::decode(&bytes).unwrap().id();
            if id < ys[0] {
                lp.peers[1].receive(&bytes, Vec::new()).unwrap();
                break id;
            }
        };
        assert!(!sources(&lp, &t).iter().any(|c| *c == copy || ys.contains(c)), "the pool is full");
        lp.sync(0, 1).unwrap();
        assert!(lp.peers[1].engine.get(&t, &osis_base::Ak::new("x:a.0").unwrap()).unwrap().is_some(), "the grant applied");
        assert!(lp.peers[1].engine.release_entry(&xs[0]).unwrap());
        assert!(sources(&lp, &t).contains(&ys[0]), "Y's other reads in X's place");
        lp.peers[1].engine.check_index();
    }

    // spec/keys.md §9 (Reading-only secrets): what the waits know of reading-only sources
    // survives an open: X's commits fill the chainless pool and Y's are refused; after a restart,
    // X's chain moves X's sources to its own budget and Y's read in the pool. Failed when the
    // open rebuilt no source's author (`waits::load_reading`).
    #[test]
    fn a_source_authors_chain_after_an_open_frees_the_pool() {
        let (mut lp, t) = grantee_world(4);
        flood(&mut lp, t, 2..3, osis_keys::MAX_READING_PER_AUTHOR);
        let ys = flood(&mut lp, t, 3..4, 2);
        lp.peers[1].restart(1).unwrap();
        assert!(!ys.iter().any(|c| sources(&lp, &t).contains(c)), "the pool is full");
        lp.sync(2, 1).unwrap();
        assert!(ys.iter().all(|c| sources(&lp, &t).contains(c)), "Y's read in the pool");
    }

    // spec/keys.md §9 Established and current, spec/permissions.md §2: with the unknown-author pool full, a genuine
    // pending grant adds no candidate (it claims a grant as cheaply as a bogus commit could); the
    // holder reads once the granter's chain arrives and the grant applies.
    #[test]
    fn genuine_grant_applies_after_flood() {
        let (mut lp, t) = grantee_world(4);
        let b = lp.peers[1].engine.tid();
        let grant = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        let g = *lp.peers[0].engine.grant(&t, &b, &grant).unwrap().commits.last().unwrap();
        let n = lp.peers.len();
        flood(&mut lp, t, 2..n, 40);
        let before = candidates(&lp, &t);
        // the grant's commit reaches the grantee, told of it, before t's record
        let p = lp.package_carried(0, 1, &g).unwrap().unwrap();
        assert!(matches!(lp.deliver(1, &p).unwrap(), crate::Ingested::Pending(_, crate::Reason::MissingChain(_) | crate::Reason::UnknownCreated(_))), "the grant waits for the granter's chain");
        assert_eq!(candidates(&lp, &t), before, "the pool is full: the grant's candidate waits");
        lp.sync(0, 1).unwrap();
        assert!(!lp.peers[1].engine.core.ix.pending.contains_key(&g), "the grant applied");
        assert_eq!(lp.peers[1].engine.get(&t, &osis_base::Ak::new("x:a.0").unwrap()).unwrap(), Some(Value::Int(1)));
    }

    // spec/keys.md §9 Established and current, spec/keys.md §15 Lost access: a pending commit that applies or is dropped
    // takes its reading-only candidates; a thing they were the only secrets of is handed to
    // the lost-access trigger, which forgets it.
    #[test]
    fn applied_commit_hands_reading_only_thing_to_lost_trigger() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let (x, c) = (Tid::from_bytes([9; 15]), CommitId([9; 32]));
        lp.peers[0].engine.checks.poked = true;
        lp.peers[0].engine.core.ix.secrets.insert(x, reading_only(9, c));
        lp.peers[0].engine.run(|tx| super::forget_unchecked(tx, &c)).unwrap();
        assert!(lp.peers[0].engine.lost_due(&x).unwrap());
        lp.peers[0].engine.role_duties().unwrap();
        assert!(lp.peers[0].engine.core.ix.secrets.get(&x).is_none_or(|e| !e.read.holds_any()));
    }

    // spec/keys.md §9 Taken in for writes (unbacked): admin A of T, lowered by T's mint admin O,
    // rotates T's read role stamped after the lowering (its clock ahead: no cut, its path gave
    // nothing there); writer W holds the rotation before the lowering and writes under A's epoch.
    // Reader R and O hold the lowering first, so A's rotation is invalid on arrival there: its
    // epoch is unbacked, never current, and W's write, opened by the secret A's box gave, is taken
    // in. Reader S reads the write first and keeps it once the lowering comes. Fails with unbacked
    // epochs taking nothing in (or with only a cut's taking writes in): W's write waits for good.
    #[test]
    fn a_write_under_an_invalid_rotations_epoch_is_taken_in() {
        let mut lp = LocalPeer::fresh(5, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (o, a, w, r, s) = (0, 1, 2, 3, 4);
        let tids: Vec<Tid> = (0..5).map(|i| lp.peers[i].engine.tid()).collect();
        let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        let t = thing_of(&mut lp, o, tids[o]);
        lp.peers[o].engine.grant(&t, &tids[a], &grant(Role::Admin)).unwrap();
        lp.peers[o].engine.grant(&t, &tids[w], &grant(Role::Write)).unwrap();
        for x in [r, s] {
            lp.peers[o].engine.grant(&t, &tids[x], &grant(Role::Read)).unwrap();
        }
        lp.sync_all().unwrap();
        let before: std::collections::BTreeSet<CommitId> = lp.peers[o].engine.commit_ids().into_iter().collect();
        lp.peers[o].engine.lower(&t, &Lowering { holder: tids[a], new: None, retain: None }).unwrap();
        let lowering: Vec<CommitId> = lp.peers[o].engine.commit_ids().into_iter().filter(|c| !before.contains(c)).collect();
        lp.sync(o, r).unwrap();
        // A's clock runs ahead: its rotation is stamped after its lowering
        lp.peers[a].clock.advance(120_000);
        let rot = lp.peers[a].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap().unwrap();
        let e = lp.peers[a].engine.epochs(&t).unwrap().read.newest_held().unwrap().0;
        send(&mut lp, a, w, &[rot]);
        let ak = osis_base::Ak::new("x:a.0").unwrap();
        let mut m = Mutation::new();
        m.set(t, &ak, &Value::Int(7)).unwrap();
        let wc = lp.peers[w].engine.commit(m).unwrap().unwrap();
        let sealed = lp.sealed(w, &[wc]).unwrap();
        for i in [r, o] {
            send(&mut lp, a, i, &[rot]);
            assert!(lp.peers[i].engine.core.ix.commits.get(&rot).is_some_and(|m| !m.valid().iter().any(|v| *v)), "peer {i}: A's rotation is invalid");
            assert!(!lp.peers[i].engine.epochs(&t).unwrap().read.is_current(&e), "peer {i}: A's epoch is not current");
            assert!(lp.deliver_sealed(i, &sealed).unwrap().is_empty(), "peer {i}: W's write opens");
            assert_eq!(lp.peers[i].engine.get(&t, &ak).unwrap(), Some(Value::Int(7)), "peer {i}: W's write is taken in");
        }
        send(&mut lp, a, s, &[rot]);
        send(&mut lp, w, s, &[wc]);
        assert_eq!(lp.peers[s].engine.get(&t, &ak).unwrap(), Some(Value::Int(7)), "S reads W's write");
        send(&mut lp, o, s, &lowering);
        assert_eq!(lp.peers[s].engine.get(&t, &ak).unwrap(), Some(Value::Int(7)), "S keeps W's write once the lowering comes");
    }

    // spec/keys.md §9 (Reading-only secrets: a pending commit's boxes are read for reading
    // only), notes/engine-roles.md Ingestion (what a node holds is what reading every input whole
    // afterwards gives, whatever order they came in): O's grant of holder H on A, boxing H
    // at A's read epoch, reaches N before A's record (pending); only then does N learn H's read
    // secret by a grant on H. The pending box opens then, for reading, as it would had the grant on
    // H come first; its store opened afresh says the same (`check_index`). Fails when a pending
    // commit's boxes are read only at its arrival and at each step end (`Engine::settle_outside`).
    #[test]
    fn a_pending_box_opens_once_its_opener_is_held() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (o, n) = (0, 1);
        let tids: Vec<Tid> = (0..2).map(|i| lp.peers[i].engine.tid()).collect();
        let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        let h = thing_of(&mut lp, o, tids[o]);
        // H, an actor O grants to, shown to N's user
        lp.sealable(o, h);
        lp.sync_all().unwrap();
        let ids = |lp: &LocalPeer| lp.peers[o].engine.commit_ids().into_iter().collect::<std::collections::BTreeSet<_>>();
        let before = ids(&lp);
        let a = thing_of(&mut lp, o, tids[o]);
        lp.peers[o].engine.set_actor(&a, true).unwrap();
        let made = ids(&lp);
        let done = lp.peers[o].engine.grant(&a, &h, &grant(Role::Read)).unwrap();
        let g = *done.commits.last().unwrap();
        // what the grant made before it on H (its KEM keys published, spec/crypto.md §3): the
        // keys the grant on H below lists are placed by it
        let on_h_first: Vec<CommitId> = done.commits.iter().filter(|c| **c != g).copied().collect();
        assert!(made.difference(&before).all(|c| lp.peers[n].engine.header(c).is_none()), "N holds nothing of A");
        let before = ids(&lp);
        lp.peers[o].engine.grant(&h, &tids[n], &grant(Role::Read)).unwrap();
        let on_h: Vec<CommitId> = ids(&lp).difference(&before).copied().collect();
        // N is told of the grant on H, as a grantee is handed a locator, so it finds A through H;
        // the grant on A reaches it before the grant on H does
        lp.tell_unless_held(n).unwrap();
        send(&mut lp, o, n, &[g]);
        assert!(lp.peers[n].engine.pending().iter().any(|(c, _)| *c == g), "the grant on A waits for A's record");
        let read = |lp: &LocalPeer, t: &Tid| lp.peers[n].engine.core.epochs(t).map(|e| e.read.clone()).unwrap_or_default();
        let e = lp.peers[o].engine.core.epochs(&a).unwrap().read.newest().unwrap();
        assert!(read(&lp, &a).secret(&e).is_none(), "N cannot open the box to H yet");
        send(&mut lp, o, n, &on_h_first);
        send(&mut lp, o, n, &on_h);
        assert!(read(&lp, &h).newest_held().is_some(), "N holds H's read secret");
        assert!(read(&lp, &a).is_reading_only(&e), "the pending box to H opens: {e:?} is N's for reading");
        lp.peers[n].engine.check_index();
    }

    // spec/keys.md §9 (Reading-only secrets: every pending commit is a source), spec/versioning.md §2 (a
    // parked commit is pending): O's role commit holds a part on H in an encoding this build does
    // not know and O's box to H at A's read epoch, reaching N before A's record. It applies as
    // its header, both parts waiting, parked first; once N learns H's read secret the box opens
    // for reading, as the open's sweep reads it (`check_index`). Fails when parking stores a
    // commit without reading its boxes.
    #[test]
    fn a_parked_commits_box_opens_once_its_opener_is_held() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (o, n) = (0, 1);
        let tids: Vec<Tid> = (0..2).map(|i| lp.peers[i].engine.tid()).collect();
        let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        let h = thing_of(&mut lp, o, tids[o]);
        // H, an actor O grants to, shown to N's user
        lp.sealable(o, h);
        lp.sync_all().unwrap();
        let ids = |lp: &LocalPeer| lp.peers[o].engine.commit_ids().into_iter().collect::<std::collections::BTreeSet<_>>();
        let a = thing_of(&mut lp, o, tids[o]);
        lp.peers[o].engine.set_actor(&a, true).unwrap();
        let done = lp.peers[o].engine.grant(&a, &h, &grant(Role::Read)).unwrap();
        let g = *done.commits.last().unwrap();
        // what the grant made before it on H (its KEM keys published): the keys the grant on H
        // below lists are placed by it
        let on_h_first: Vec<CommitId> = done.commits.iter().filter(|c| **c != g).copied().collect();
        // g's box to H, beside a part on H a later build wrote, signed again by O
        let gb = osis_commit::CommitBlob::decode(&lp.peers[o].engine.commit_bytes(&g).unwrap().unwrap()).unwrap();
        let gh = &gb.header;
        let mut cb = osis_commit::CommitBuilder::new(osis_commit::Kind::Role, gh.ts, gh.author, osis_commit::Path::default(), gh.form);
        let parked = osis_base::encode(&Value::List(vec![Value::Bytes(vec![0; 16]), Value::List(vec![]), Value::List(vec![]), Value::List(vec![Value::Int(99)])]));
        cb.aspects.push(osis_commit::AspectWrite::new(h, osis_base::Ak::new("secrets.0").unwrap(), 100, 101, parked));
        for p in &gb.parts {
            let e = &gh.aspects[p.ai];
            if e.tid == a && e.ak.as_str() == "secrets.0" {
                cb.aspects.push(osis_commit::AspectWrite::new(a, e.ak.clone(), e.lo, e.hi, p.delta.clone()));
            }
        }
        let e = &mut lp.peers[o].engine;
        let recs: Vec<_> = [h, a].iter().map(|t| e.get_typed(t, &ct::CREATED).unwrap().unwrap()).collect();
        let secrets = e.hand_secrets(&recs);
        let f = cb.build(e.identity().signing(), &secrets, &mut osis_commit::MemoryBlobs::default(), &mut osis_crypto::SeededRng::from_u64(0)).unwrap().commit;
        let r = lp.peers[n].engine.ingest(&f.encode(), Vec::new()).unwrap();
        assert!(matches!(r, crate::Ingested::Applied(_)), "{r:?}");
        assert_eq!(lp.peers[n].engine.core.ix.pending.get(&f.id()), Some(&crate::Reason::Parked), "parked first");
        let read = |lp: &LocalPeer, t: &Tid| lp.peers[n].engine.core.epochs(t).map(|e| e.read.clone()).unwrap_or_default();
        let e = lp.peers[o].engine.core.epochs(&a).unwrap().read.newest().unwrap();
        assert!(read(&lp, &a).secret(&e).is_none(), "N cannot open the box to H yet");
        lp.hold_tells(true);
        let before = ids(&lp);
        lp.peers[o].engine.grant(&h, &tids[n], &grant(Role::Read)).unwrap();
        let on_h: Vec<CommitId> = ids(&lp).difference(&before).copied().collect();
        // N is told of the grant on H, as a grantee is handed a locator
        lp.hold_tells(false);
        lp.tell_unless_held(n).unwrap();
        send(&mut lp, o, n, &on_h_first);
        send(&mut lp, o, n, &on_h);
        assert!(read(&lp, &h).newest_held().is_some(), "N holds H's read secret: pending {:?}", lp.peers[n].engine.pending());
        assert!(read(&lp, &a).is_reading_only(&e), "the parked box to H opens: {e:?} is N's for reading");
        lp.peers[n].engine.check_index();
    }

    // spec/keys.md §9 (Reading-only secrets: a secret learned from an invalid commit's boxes, or
    // from history boxes opened with such a secret, is kept for reading). Mint admin O of T rotates
    // read twice (each applied history box lists the epoch below it); stranger N holds T's
    // commits with no role, so none of its secrets. O removes admin A; A, unaware, grants N read
    // (N never gets the grant) and rotates read to e, boxing N: its entry at e lists the epoch
    // below, and further down only roles secrets. Invalid at N, so those two are N's for reading,
    // and the applied history boxes give every earlier epoch for reading too. Its store loaded afresh says the same, rebuilt
    // from the commit records too (`check_index`). Fails when a secret learned so re-reads only
    // that commit and the boxes keyed to T elsewhere, not T's own applied history boxes: the live
    // index lacks the lowest, which a rebuild (reading the state after) opens.
    #[test]
    fn a_reading_only_secret_opens_the_applied_history() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (o, a, n) = (0, 1, 2);
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        let t = thing_of(&mut lp, o, tids[o]);
        // an actor, its epochs random throughout: what A's history boxes carry is held by no
        // derivation
        lp.peers[o].engine.set_actor(&t, true).unwrap();
        lp.peers[o].engine.grant(&t, &tids[a], &grant(Role::Admin)).unwrap();
        for _ in 0..2 {
            lp.peers[o].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap();
        }
        lp.sync_all().unwrap();
        let read = |lp: &LocalPeer, i: usize| lp.peers[i].engine.core.epochs(&t).map(|e| e.read.clone()).unwrap_or_default();
        let below: Vec<Epoch> = read(&lp, o).epochs().map(|(e, _)| *e).collect();
        assert!(below.iter().all(|e| read(&lp, n).secret(e).is_none()), "N holds no read secret of T");
        let ids = |lp: &LocalPeer, i: usize| lp.peers[i].engine.commit_ids().into_iter().collect::<std::collections::BTreeSet<_>>();
        let before = ids(&lp, o);
        lp.peers[o].engine.lower(&t, &Lowering { holder: tids[a], new: None, retain: None }).unwrap();
        let dem: Vec<CommitId> = ids(&lp, o).difference(&before).copied().collect();
        send(&mut lp, o, n, &dem);
        // A's clock runs ahead: what it writes is stamped after its removal
        lp.peers[a].clock.advance(120_000);
        lp.peers[a].engine.grant(&t, &tids[n], &grant(Role::Read)).unwrap();
        let rot = lp.peers[a].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap().unwrap();
        send(&mut lp, a, n, &[rot]);
        let r = read(&lp, n);
        let e = read(&lp, a).newest().unwrap();
        for e in below.iter().chain([&e]) {
            assert!(r.is_reading_only(e), "{e:?} is N's for reading");
        }
        lp.peers[n].engine.check_index();
    }

    // spec/keys.md §9 (Established: derived from an established epoch of the mint admin):
    // establishment is a function of the held commits, so reopen equals rebuild. B, reading T
    // through G, derives T's epoch from G's e1 while e1 is not established
    // (its rotation names C's self-removal, not held); once C's commit arrives, e1 and the
    // derived epoch are established, though nothing of T arrived again.
    #[test]
    fn derived_epoch_follows_base_establishment() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let tid = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.tid();
        let (me, b, c) = (tid(&mut lp, 0), tid(&mut lp, 1), tid(&mut lp, 2));
        let grant = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        let g = actor_of(&mut lp, 0, me);
        lp.peers[0].engine.grant(&g, &b, &grant(Role::Read)).unwrap();
        lp.peers[0].engine.grant(&g, &c, &grant(Role::Read)).unwrap();
        let t = thing_of(&mut lp, 0, g);
        lp.sync_all().unwrap();
        let before: std::collections::BTreeSet<CommitId> = lp.peers[2].engine.commit_ids().into_iter().collect();
        lp.peers[2].engine.lower(&g, &Lowering { holder: c, new: None, retain: None }).unwrap();
        let leave: Vec<CommitId> = lp.peers[2].engine.commit_ids().into_iter().filter(|x| !before.contains(x)).collect();
        send(&mut lp, 2, 0, &leave);
        lp.peers[0].engine.ensure_rotated(&g).unwrap();
        let e1 = lp.peers[0].engine.core.epochs(&g).unwrap().read.newest().unwrap();
        let d1 = osis_keys::ThingEpochs::derived(&lp.peers[0].engine.core.epochs(&g).unwrap(), &t).read.newest().unwrap();
        let rest: Vec<CommitId> = lp.peers[0].engine.commit_ids().into_iter().filter(|x| !leave.contains(x)).collect();
        send(&mut lp, 0, 1, &rest);
        let at_b = |lp: &LocalPeer| (lp.peers[1].engine.core.epochs(&g).unwrap(), lp.peers[1].engine.core.epochs(&t).unwrap());
        let (gb, tb) = at_b(&lp);
        assert!(gb.read.secret(&e1).is_some() && !gb.read.is_established(&e1), "e1 held, its names unmet");
        assert!(tb.read.secret(&d1).is_some() && !tb.read.is_established(&d1), "derived epoch held, not established");
        send(&mut lp, 2, 1, &leave);
        let (gb, tb) = at_b(&lp);
        assert!(gb.read.is_established(&e1));
        assert!(tb.read.is_established(&d1), "follows e1");
        lp.peers[1].engine.rebuild_index().unwrap();
        assert_eq!(at_b(&lp), (gb, tb), "rebuild = live");
    }

}
