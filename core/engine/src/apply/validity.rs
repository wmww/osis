//! Validity through osis-perm (spec/validity.md §1): each held commit is given to the walk as
//! its reading (`reading`: grant writes, deltas along their stated paths), each delta is judged by
//! a point query (layer 2), and a change of the walk re-judges the deltas it reaches; an aspect with a flip is rebuilt from its held bodies
//! (un-merge or re-merge, spec/crdt.md §4.6). Also the role-commit content rules
//! osis-commit cannot see (spec/commits.md §2).

use osis_perm::paths::Side;
use crate::engine::State;
use crate::engine::write::required_role;
use crate::engine::{Core, Meta, Owned, Tx, View};
use crate::error::{Error, Result};
use osis_commit::{Decoded, Header, Kind};
use osis_base::{Ak, CommitId, CreationRecord, Actor, Role, KeyActorId, Tid, Value};
use osis_crdt::{Dot, Fragment};
use osis_perm::paths::{Content, Delta, DeltaClass, Part, PartKind};
use osis_perm::{At, Grant, GrantOp, Frontier, Point, RoleCommit, WriteId};
use osis_schema::core_types as ct;
use osis_schema::{Codec, Type, typed_read};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Asked for by every change of `Indexes::retention` (`maps::Sole`).
pub struct Setting(());

fn typed(v: &Value, name: &str) -> Option<Value> {
    typed_read(osis_schema::core_schema(), v, &Type::Named(name.into(), Vec::new())).ok()
}

/// The grant a `roles.0` value reads as: `None` when it is not one, which makes the delta bad by
/// itself (`check_holders_parts`).
pub(crate) fn grant_of(v: &Value) -> Option<Grant> {
    Some(perm_grant(&ct::Grant::from_value(&typed(v, "grant")?).ok()?))
}

/// A grant's value as the walk reads it.
pub(crate) fn perm_grant(e: &ct::Grant) -> Grant {
    Grant { role: e.role, until: e.until, may_grant: e.may_grant, retain: e.retain, floor: e.floor }
}

/// The value a walk's grant reads back as (`perm_grant`): a key actor's public keys aside, which the
/// walk reads nothing of (`State::keys_of`).
pub(crate) fn schema_grant(e: &Grant) -> ct::Grant {
    ct::Grant { role: e.role, until: e.until, may_grant: e.may_grant, retain: e.retain, floor: e.floor, keys: None }
}

/// The header's frontier (inline, or resolved from its link), sharing its IDs.
pub(crate) fn header_frontier(h: &Header) -> Option<Arc<Frontier>> {
    h.frontier.clone().map(|ids| Arc::new(Frontier::of_sorted(ids)))
}

/// Whether `ak` holds grant writes (`roles.0`): perm reads them.
pub(crate) fn grant_ak(ak: &str) -> bool {
    ak == "roles.0"
}

/// The holder a `roles.0` entry key names: a weak a thing, a `signing_key` value a key
/// (spec/data-model.md §9); `None`: no holder (bad input as a created entry's key).
pub(crate) fn holder_of(k: &Value) -> Option<Actor> {
    <Actor as osis_schema::Codec>::from_value(k).ok()
}

/// The `roles.0` entry key naming `h`.
pub(crate) fn actor_key(h: &Actor) -> Value {
    osis_schema::Codec::to_value(h)
}

/// Whether the grant value `f` holds its actor's public keys where it is a key actor's, and none
/// elsewhere (spec/permissions.md §2.2).
fn names_keys(a: &Actor, f: &Fragment) -> bool {
    let keys = f.read().and_then(|v| ct::Grant::from_value(&typed(&v, "grant")?).ok()).and_then(|g| g.keys);
    match a {
        Actor::Key(k) => keys.is_some_and(|x| x.id() == *k),
        Actor::Thing(_) => keys.is_none(),
    }
}

/// Whether `ak`'s writes reach perm instead of a state: grant writes and creation records.
pub(crate) fn perm_ak(ak: &str) -> bool {
    grant_ak(ak) || ak == "created.0"
}

/// What a held `addenda.0` delta says (`Indexes::addenda`): its commit's key and the entries it
/// creates.
#[derive(Clone, Debug, PartialEq)]
pub struct Addendum {
    pub point: Point,
    pub entries: Vec<AddendumEntry>,
}

/// An addendum entry: the removal (or rotation) its key names and the commits it lists.
pub(crate) type AddendumEntry = (CommitId, Arc<BTreeSet<CommitId>>);

/// What a commit's `addenda.0` deltas say (`Indexes::addenda`), per thing: the removals the
/// entries name and the commit IDs each lists, none for a delta whose body is not held.
/// Persisted beside the record (`index::ADDENDA`), so an open decodes no body.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AddendaParts(pub Vec<(Tid, Vec<AddendumEntry>)>);

impl AddendaParts {
    /// The parts of commit `id` as the index holds them.
    pub(crate) fn from_index(core: &Core, id: &CommitId, aspects: &[crate::engine::AspectView]) -> AddendaParts {
        let mut out = Vec::new();
        for a in aspects.iter().filter(|a| ct::is_addenda(a.ak.as_str())) {
            if let Some(v) = core.ix.addenda.get(&(a.tid, *id)) {
                out.push((a.tid, v.entries.clone()));
            }
        }
        AddendaParts(out)
    }
}

/// The entries an `addenda.0` delta (part `ai` of commit `id`) creates: per entry, the removal
/// its key names and the commit IDs its `frontier` value lists. An entry keyed by no 32-byte
/// commit ID or reading no `frontier` says nothing.
fn entries_of(h: &Header, id: &CommitId, ai: usize, d: &Decoded) -> Vec<AddendumEntry> {
    let own = Owned::of(h, id, ai);
    let mut es = Vec::new();
    for (dot, k, f) in entries(d.fragment()) {
        if !own.as_ref().is_some_and(|o| o.owns(dot.origin())) {
            continue;
        }
        let Some(Value::Bytes(r)) = k else { continue };
        let Ok(r) = <[u8; 32]>::try_from(r.as_slice()) else { continue };
        let Some(lists) = f.and_then(|f| f.read()).and_then(|v| typed(&v, "frontier")).and_then(|v| ct::Frontier::from_value(&v).ok()) else { continue };
        es.push((CommitId(r), Arc::new(lists.commits)));
    }
    es
}

/// Indexes what commit `id` (at `point`) says as an addendum (`Indexes::addenda`).
pub(crate) fn index_addenda(core: &mut Core, point: Point, parts: &AddendaParts) {
    for (t, es) in &parts.0 {
        set_addendum(core, *t, point.commit, Some(Addendum { point, entries: es.clone() }));
    }
}

/// Indexes commit `id`'s addendum deltas (spec/validity.md §2.3, Addenda): every `addenda.0`
/// delta its header names is its author's write, whether its body is held or not; `parts`, the
/// bodies just held, say its entries. A delta of a commit other than a content one is no
/// addendum.
pub(crate) fn note_addenda(core: &mut Core, h: &Header, id: &CommitId, parts: &[(usize, Decoded)]) {
    if h.kind != Kind::Content {
        return;
    }
    let point = Point { ts: h.ts, node: h.author, commit: *id };
    let mut out = Vec::new();
    for (ai, a) in h.aspects.iter().enumerate().filter(|(_, a)| ct::is_addenda(a.ak.as_str())) {
        match parts.iter().find(|(x, _)| *x == ai) {
            Some((_, d)) => out.push((a.tid, entries_of(h, id, ai, d))),
            None if !core.ix.addenda.contains_key(&(a.tid, *id)) => out.push((a.tid, Vec::new())),
            None => {}
        }
    }
    index_addenda(core, point, &AddendaParts(out));
}

/// Forgets what addendum part `ai` of commit `id` says, its body dropped: it stays its author's
/// write, listing nothing (spec/validity.md §2.3, Addenda).
pub(crate) fn forget_addendum_body(core: &mut Core, id: &CommitId, tid: &Tid) {
    if let Some(a) = core.ix.addenda.get(&(*tid, *id)).filter(|a| !a.entries.is_empty()) {
        let point = a.point;
        set_addendum(core, *tid, *id, Some(Addendum { point, entries: Vec::new() }));
    }
}

/// Forgets what commit `id` said as an addendum (`unindex_commit`). One listing nothing (its
/// body not held, as for every forgettable commit) vouches for nothing: its thing's validity
/// stays as judged.
pub(crate) fn forget_addenda(core: &mut Core, id: &CommitId, aspects: &[crate::engine::AspectView]) {
    for a in aspects.iter().filter(|a| ct::is_addenda(a.ak.as_str())) {
        set_addendum(core, a.tid, *id, None);
    }
}

/// Sets (or, `None`, removes) what commit `id` says as an addendum on `t`, with its entries'
/// keys (`Indexes::addenda_keyed`); returns what it said before.
fn set_addendum(core: &mut Core, t: Tid, id: CommitId, a: Option<Addendum>) -> Option<Arc<Addendum>> {
    core.ix.held.touch_commit(id);
    let was = match a {
        Some(a) => {
            for (r, _) in &a.entries {
                core.ix.addenda_keyed.insert(*r, (t, id));
            }
            core.ix.addenda.insert((t, id), Arc::new(a))
        }
        None => core.ix.addenda.remove(&(t, id)),
    };
    let now = core.ix.addenda.get(&(t, id)).cloned();
    for (r, _) in was.iter().flat_map(|w| w.entries.iter()) {
        if !now.as_ref().is_some_and(|n| n.entries.iter().any(|(x, _)| x == r)) {
            core.ix.addenda_keyed.remove(r, &(t, id));
        }
    }
    // what it lists reads it against a rotation (`Judge::counts`)
    for c in was.iter().chain(&now).flat_map(|x| x.entries.iter().flat_map(|(_, l)| l.iter())) {
        if core.ix.commits.contains_key(c) {
            core.ix.held.touch_commit(*c);
        }
    }
    core.update_timelines();
    was
}

/// Entries of a `roles.0` (map) fragment: (dot, key, fragment).
fn entries(f: &Fragment) -> Vec<(Dot, Option<Value>, Option<Fragment>)> {
    let Some(osis_crdt::SlotRef::Frag(Fragment::Map(m))) = f.slot(osis_crdt::Encoding::Map) else { return Vec::new() };
    m.entries().map(|(d, _, k, f)| (d.clone(), k.cloned(), f.cloned())).collect()
}

/// A grant aspect's entry as perm's adaptation reads it: dot, the holder its key names (`None`:
/// a key naming no holder), and the grant its fragment reads (`None`: no fragment, an entry
/// reset; a fragment reading no grant is bad input, `check_holders_parts`).
pub(crate) type Entry = (Dot, Option<Actor>, Option<Grant>);

/// What perm's adaptation reads of a role commit's held `roles.0` parts, by part index: a
/// function of the commit record, persisted per commit in the index (`engine::index`,
/// `PERM_PARTS`) so an open decodes no role body.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct PermParts {
    pub grants: Vec<(usize, Vec<Entry>)>,
    /// The public keys of the key actors they grant.
    pub keys: BTreeMap<KeyActorId, osis_base::ActorKeys>,
}

impl PermParts {
    pub(crate) fn of(h: &Header, parts: &[(usize, Decoded)]) -> PermParts {
        let mut out = PermParts::default();
        for (ai, d) in parts {
            let Some(a) = h.aspects.get(*ai) else { continue };
            if !grant_ak(a.ak.as_str()) {
            continue;
        }
            let es = entries(d.fragment())
                .into_iter()
                // a removal record keyed by no holder acts on no holder's entry (spec/crdt.md §5.6)
                .filter(|(_, k, x)| x.is_some() || k.as_ref().is_none_or(|k| holder_of(k).is_some()))
                .filter_map(|(d, k, x)| {
                    let m = k.as_ref().and_then(holder_of);
                    let grant = match x {
                        Some(x) => {
                            let v = x.read()?;
                            let g = typed(&v, "grant").and_then(|v| ct::Grant::from_value(&v).ok());
                            out.keys.extend(g.and_then(|g| g.keys).map(|k| (k.id(), k)));
                            Some(grant_of(&v)?)
                        }
                        None => None,
                    };
                    Some((d, m, grant))
                })
                .collect();
            out.grants.push((*ai, es));
        }
        // by aspect, as the record holds them, whatever order the parts came in
        out.grants.sort_by_key(|x| x.0);
        out
    }
}

/// Records the holder of every grant entry these `roles.0` deltas create: (target, entry dot) ->
/// holder. Only the delta carrying the entry's dot (`own`) creates it (a nested write
/// into another's entry is bad input, `check_holders_parts`).
fn note_keys(core: &mut Core, id: &CommitId, target: &Tid, es: &[Entry], own: Option<&Owned>) -> bool {
    let mut new = false;
    for (d, k, _) in es {
        if let Some(m) = k
            && own.is_some_and(|o| o.owns(d.origin()))
            && core.ix.entry_actors.get(&(*target, d.clone())).is_none()
        {
            core.ix.entry_actors.insert((*target, d.clone()), (*m, *id));
            new = true;
        }
    }
    new
}

/// The holders role commit `id`'s `roles.0` entries keyed (`note_keys`) go with it.
pub(crate) fn unkey_holders(tx: &mut Tx<'_>, id: &CommitId) -> Result<()> {
    let Some(view) = tx.core.ix.commits.get(id).filter(|m| m.view.kind.is_role()).map(|m| m.view.clone()) else { return Ok(()) };
    let parts = super::perm_parts(tx, id)?;
    for (ai, es) in &parts.grants {
        let Some(a) = view.aspects.get(*ai) else { continue };
        let Some(own) = crate::engine::Owned::of_view(&view, id, *ai).filter(|_| grant_ak(a.ak.as_str())) else { continue };
        for (d, _, _) in es.iter().filter(|(d, _, _)| own.owns(d.origin())) {
            tx.core.ix.entry_actors.remove(&(a.tid, d.clone()));
        }
    }
    Ok(())
}

/// The grant writes of a role commit on `target`, one per actor, as the entries `es` of its `roles.0` delta say: a
/// grant put, or else a removal, which `retains` where the header says so (spec/permissions.md §2.2).
fn grant_ops(target: &Tid, retains: &[Actor], es: &[Entry], own: Option<&Owned>) -> Vec<GrantOp> {
    let mut per: BTreeMap<Actor, Option<Grant>> = BTreeMap::new();
    for (d, k, v) in es {
        let Some(m) = k else { continue };
        let put = v.filter(|_| own.is_some_and(|o| o.owns(d.origin())));
        let at = per.entry(*m).or_default();
        *at = put.or(*at);
    }
    per.into_iter().map(|(actor, grant)| GrantOp { target: *target, actor, grant, retain: retains.contains(&actor) }).collect()
}

/// A `roles.0` delta writing inside an entry it did not create is
/// bad input (a grant change is remove + put, spec/permissions.md §2.1), and so is one holding a
/// value that is no well-formed grant for its holder, or an entry it creates keyed by no holder
/// (spec/data-model.md §9), or doing otherwise than its header says (spec/commits.md §2): judged from the
/// delta and its header alone, the one judgment of a grant's shape; perm never sees another.
pub(crate) fn check_holders_parts(h: &Header, id: &CommitId, parts: &[(usize, Decoded)]) -> Result<()> {
    for (ai, d) in parts {
        let Some(a) = h.aspects.get(*ai) else { continue };
        if !grant_ak(a.ak.as_str()) {
            continue;
        }
        let es = entries(d.fragment());
        if es.iter().any(|(_, k, f)| f.as_ref().is_some_and(|f| f.read().as_ref().and_then(grant_of).is_none_or(|_| !k.as_ref().and_then(holder_of).is_some_and(|m| names_keys(&m, f))))) {
            return Err(Error::BadInput("a grant aspect's value that is no well-formed grant for it"));
        }
        if es.iter().any(|(_, k, f)| f.is_some() && k.as_ref().is_none_or(|k| holder_of(k).is_none())) {
            return Err(Error::BadInput("a grant aspect's entry keyed by no holder"));
        }
        if h.kind.has_own_writes() {
            let own = Owned::of(h, id, *ai);
            if es.iter().any(|(dot, _, f)| f.is_some() && !own.as_ref().is_some_and(|o| o.owns(dot.origin()))) {
                return Err(Error::BadInput("a grant aspect's write inside an entry the delta did not create"));
            }
        }
        let Some(head) = &h.role else { continue };
        let of = |put: bool| -> BTreeSet<Actor> { es.iter().filter(|e| e.2.is_some() == put).filter_map(|e| holder_of(e.1.as_ref()?)).collect() };
        let (put, reset) = (of(true), of(false));
        if head.retains.iter().any(|a| put.contains(a) || !reset.contains(a)) {
            return Err(Error::BadInput("a removal said to retain that the grant writes do not make"));
        }
    }
    Ok(())
}

/// Gives perm's held set the grant writes of role commit `id`, `parts` its `roles.0`: held whole or not at all, so once
/// for as long as it is held. The caller gives the walk the change (`Core::update_timelines`).
pub(crate) fn hold_role_commit(core: &mut Core, h: &View, path: &osis_commit::Paths, id: &CommitId, parts: &PermParts) {
    for (ai, es) in &parts.grants {
        if let Some(a) = h.aspects.get(*ai)
            && grant_ak(a.ak.as_str())
        {
            note_keys(core, id, &a.tid, es, Owned::of_view(h, id, *ai).as_ref());
        }
    }
    let at = h.aspects.iter().enumerate().find(|(_, a)| grant_ak(a.ak.as_str()));
    let ops = at.map_or_else(Vec::new, |(ai, a)| grant_ops(&a.tid, &h.retains, parts.grants.iter().find(|x| x.0 == ai).map_or(&[], |x| x.1.as_slice()), Owned::of_view(h, id, ai).as_ref()));
    // a role commit states one path (spec/wire.md §4)
    let osis_commit::Paths::One(p) = path else { return };
    if ops.is_empty() {
        return;
    }
    let keys = ops.iter().filter_map(|o| if let Actor::Key(k) = o.actor { parts.keys.get(&k).cloned() } else { None }).collect();
    core.st.ix.held.add_commit(RoleCommit { id: *id, ts: h.ts, author: h.author, key: signing_key(core, h), listed: p.things.clone(), direct: p.direct, frontier: h.frontier.clone(), ops }, keys);
}

/// The key that signed held commit `h` (spec/wire.md §4 field 1): the one its header names, else
/// its author's record's: what `apply::commit_key` verified its signature with (its invariant).
/// A commit is held only once that check passed; where the record is not held the zero key
/// stands in, which no record holds and no grant names.
pub(crate) fn signing_key(core: &crate::engine::State, h: &View) -> KeyActorId {
    h.key.or_else(|| core.created(&h.author).and_then(|r| r.key_actor()).map(osis_base::ActorKeys::id)).unwrap_or(KeyActorId([0; 32]))
}

/// What a part is judged by of the path it states (spec/commits.md §4 Unjudgeable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Along {
    /// It waits for the record of this thing.
    Record(Tid),
    /// It waits for a grant.
    Grant,
    /// It is judged: the way to one of the things listed gives nothing there, so no more of the path says anything.
    Ends,
    /// Every grant of it has arrived.
    Whole,
}

/// The first record that is not held (`record`) of the things the commit is signed as, `t` it writes and lists `along`,
/// each with those up its chain: what a part of a role commit waits for (spec/commits.md §4 Unjudgeable). Whether the
/// grants it rests on came is asked of the commit as a whole (`taken`).
pub(crate) fn record_missing(author: Tid, along: &[Tid], t: &Tid, record: &dyn Fn(&Tid) -> Option<CreationRecord>) -> Option<Tid> {
    [author].iter().chain(along).chain([t]).find_map(|m| unknown_above(m, record))
}

/// The first thing up `m`'s record chain, itself among them, whose record is not held.
fn unknown_above(m: &Tid, record: &dyn Fn(&Tid) -> Option<CreationRecord>) -> Option<Tid> {
    osis_base::record_chain(*m, |t| record(t).map(|r| r.record_link())).find_map(|step| if let osis_base::ChainStep::Unknown(t) = step { Some(t) } else { None })
}

/// Whether this build reads the grant parts of `blob` (commit `id`, header `h`), pages it lacks aside: no other can be
/// judged by `taken`, so none is taken from a permissions unit, to which anyone may bring one (spec/sync-store.md §3).
pub(crate) fn readable(h: &Header, id: &CommitId, blob: &osis_commit::CommitBlob) -> bool {
    let mut grants = blob.parts.iter().filter(|p| h.aspects.get(p.ai).is_some_and(|a| grant_ak(a.ak.as_str()) || a.ak.as_str() == osis_commit::retention::ACTOR));
    let mut interner = osis_crdt::Interner::new();
    // what is bad is refused as such when it is taken
    grants.all(|p| osis_commit::delta_ctx(h, id, p.ai, &mut interner).is_ok_and(|cx| osis_crdt::decode_delta(&p.delta, &cx, &mut interner, None).err().is_none_or(|e| osis_base::Classified::class(&e) != osis_base::ErrorClass::Parked)))
}

/// Whether role commit `id` of header `h`, its parts `parts` decoded, is one a node takes: a part of it could have
/// applied (spec/validity.md §1.9, spec/sync-store.md §3). Else the grants that lacked a write for one to. `carried`: the
/// records it brings. A grant part not among `parts` waits for pages: by any grant whatever it could be one.
pub(crate) fn taken(core: &State, h: &Header, id: &CommitId, parts: &[(usize, Decoded)], carried: &BTreeMap<Tid, CreationRecord>) -> std::result::Result<(), BTreeSet<(Actor, Tid)>> {
    let osis_commit::Paths::One(p) = &h.path else { return Err(BTreeSet::new()) };
    let Some(t) = h.aspects.first().map(|a| a.tid) else { return Err(BTreeSet::new()) };
    let record = |t: &Tid| core.created(t).cloned().or_else(|| carried.get(t).cloned());
    let key = h.key.or_else(|| record(&h.author).and_then(|r| r.key_actor().map(osis_base::ActorKeys::id))).unwrap_or(KeyActorId([0; 32]));
    let retains = h.role.as_ref().map_or(&[][..], |r| &r.retains);
    let ops: Vec<GrantOp> = PermParts::of(h, parts).grants.iter().flat_map(|(ai, es)| grant_ops(&t, retains, es, Owned::of(h, id, *ai).as_ref())).collect();
    let bodies: Vec<(&str, &Fragment)> = parts.iter().filter_map(|(ai, d)| Some((h.aspects.get(*ai)?.ak.as_str(), d.fragment()))).collect();
    let said = crate::keys::Part::said(t, &bodies);
    let kind = |a: &osis_commit::AspectEntry| {
        let needs = match a.ak.as_str() {
            ak if grant_ak(ak) && !bodies.iter().any(|b| b.0 == ak) => Role::Sync,
            // a destruction's: read by its item
            ak if grant_ak(ak) || ak == osis_commit::retention::PURGE => return PartKind::None,
            osis_commit::retention::ACTOR if said.actor == Some(false) => return PartKind::Close,
            ak => required_role(ak),
        };
        PartKind::Delta(Delta { aspect: a.ak.clone(), needs, purge_author: 0, class: DeltaClass::RoleClass })
    };
    let (path, direct) = (p.to(&t).to_vec(), p.direct);
    let kinds = h.aspects.iter().map(kind).chain(h.destroys().map(|_| PartKind::Close));
    let parts = kinds.map(|kind| Part { on: t, path: path.clone(), direct, kind }).collect();
    let role = (!ops.is_empty()).then(|| Arc::new(RoleCommit { id: *id, ts: h.ts, author: h.author, key, listed: path.clone(), direct, frontier: header_frontier(h), ops }));
    let c = osis_perm::Held { id: *id, ts: h.ts, author: h.author, key, parts, role, carriers: Vec::new() };
    core.timelines().takes(&c, &carried.iter().map(|(t, r)| (*t, r.actor())).collect())
}

/// How far the path a content part states can be judged by what is held: each of its things in turn, until one has not
/// arrived or the path gives nothing to it. The part is by `author` on `t` along `along`, its hops `direct` marked, of the
/// commit at `at`. A path stating no grants (a thing named twice, a bad mark) is judged as it is. `record`: the records
/// held, or carried by the commit. No other path is read: one that would also lead to `t` judges nothing (§1.4 Paths).
///
/// Invariant: what is past a grant that gives nothing is neither waited for nor shown, so nobody learns by stating a
/// path it has no role along whether the rest of it exists.
#[allow(clippy::too_many_arguments)]
pub(crate) fn path_judged(core: &State, author: Tid, key: Option<KeyActorId>, along: &[Tid], direct: osis_base::format::PathMarks, t: &Tid, at: Point, record: &dyn Fn(&Tid) -> Option<CreationRecord>) -> Along {
    // the key its signature verified with (`apply::commit_key`)
    let key = key.or_else(|| record(&author).and_then(|r| r.key_actor().map(osis_base::ActorKeys::id))).unwrap_or(KeyActorId([0; 32]));
    let mint = chains([author, *t].into_iter().chain(along.iter().copied()), record);
    // content is judged before every grant write at its `ts` (spec/validity.md §2.1 Position)
    let arrived = |(p, q): &(Actor, Tid)| mint.get(q) == Some(p) || core.ix.held.writes_on(*p, q, None).next().is_some_and(|w| w.ts < at.ts);
    for n in 0..=along.len() {
        if let Some(t) = n.checked_sub(1).and_then(|i| along.get(i)).and_then(|m| unknown_above(m, record)) {
            return Along::Record(t);
        }
        let hops = hops_to(&mint, key, author, along, direct, n);
        if !hops.iter().all(arrived) {
            return Along::Grant;
        }
        if !hops.is_empty() && !gives(core, &hops, key, author, along, direct, n, at) {
            return Along::Ends;
        }
    }
    match osis_perm::paths::hops(&mint, key, author, along, direct, *t, None, false).iter().all(arrived) {
        true => Along::Whole,
        false => Along::Grant,
    }
}

/// The grants of the first `n` steps of a path: to the `n`th of its author and the things listed, or for their count
/// the whole, which is `t`'s.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hops_to(mint: &BTreeMap<Tid, Actor>, key: KeyActorId, author: Tid, along: &[Tid], direct: osis_base::format::PathMarks, n: usize) -> Vec<(Actor, Tid)> {
    let (on, path) = match n.checked_sub(1).and_then(|i| Some((along.get(i)?, along.get(..i)?))) {
        Some((on, path)) => (*on, path),
        None => (author, &[][..]),
    };
    let marks = u32::try_from(n).ok().and_then(|n| 1u128.checked_shl(n)).map_or(direct, |m| direct & (m - 1));
    osis_perm::paths::hops(mint, key, author, path, marks, on, None, false)
}

/// The record chains of `members` (`record` the records read), each record's holder: what a
/// path's descents and record grants read, a record's key included.
pub(crate) fn chains(members: impl IntoIterator<Item = Tid>, record: &dyn Fn(&Tid) -> Option<CreationRecord>) -> BTreeMap<Tid, Actor> {
    let mut mint: BTreeMap<Tid, Actor> = BTreeMap::new();
    for start in members {
        // a thing noted already was walked up from: the walk ends there
        osis_base::record_chain(start, |t| {
            let r = record(t).filter(|_| !mint.contains_key(t))?;
            mint.insert(*t, r.actor());
            Some(r.record_link())
        })
        .end();
    }
    mint
}

/// Whether the path to its `n`th thing, of the grants `hops`, all arrived, may give a role there at `at`
/// (spec/validity.md §5.3). What a list keeps or a later grant restores
/// counts as given (spec/validity.md §2).
#[allow(clippy::too_many_arguments)]
fn gives(core: &State, hops: &[(Actor, Tid)], key: KeyActorId, author: Tid, along: &[Tid], direct: osis_base::format::PathMarks, n: usize, at: Point) -> bool {
    let on = n.checked_sub(1).and_then(|i| along.get(i)).copied().unwrap_or(author);
    let Ok(aspect) = osis_base::Ak::new(osis_commit::retention::ROLES) else { return false };
    let path = along.get(..n.saturating_sub(1)).unwrap_or_default().to_vec();
    let marks = u32::try_from(n).ok().and_then(|n| 1u128.checked_shl(n)).map_or(direct, |m| direct & (m - 1));
    let part = Part { on, path, direct: marks, kind: PartKind::Delta(Delta { aspect, needs: Role::Sync, purge_author: 0, class: DeltaClass::Plain }) };
    let one = osis_perm::paths::Commit { id: at.commit, ts: at.ts, author, key, parts: vec![part] };
    let place = osis_perm::timeline::key_of(Point { node: Tid::from_bytes([0; 15]), commit: CommitId([0; 32]), ..at });
    // nearly every path gives, by each grant's own history: only one that may not is read through the whole walk
    let held = core.timelines();
    let alone = |h: &(Actor, Tid)| {
        let closed = h.0.thing().is_some_and(|a| held.closed(&a));
        held.history_to(h, place.ts).gave_along(std::slice::from_ref(h), &place, Side::Own) && !closed
    };
    if hops.iter().all(alone) {
        return true;
    }
    held.gave_along(hops, &place, Side::May) || held.judge(&one, 0, Side::May) == Some(Content::Valid)
}

/// Notes what the parts of role commit `id` read whole say of keys and of being an actor (`keys::note`), the commit held or
/// pending. The thing it is on.
pub(crate) fn note_said(core: &mut Core, h: &Header, id: &CommitId, parts: &[(usize, Decoded)]) -> Option<Tid> {
    let t = h.aspects.first().map(|a| a.tid).filter(|_| h.role.is_some())?;
    let bodies: Vec<(&str, &Fragment)> = parts.iter().filter_map(|(ai, d)| Some((h.aspects.get(*ai)?.ak.as_str(), d.fragment()))).collect();
    crate::keys::note(&mut core.st.ix, id, t, &bodies);
    Some(t)
}

/// `note_said` of a commit held: its reading moves with it, the caller giving it to the walk.
pub(crate) fn note_role_parts(core: &mut Core, h: &Header, id: &CommitId, parts: &[(usize, Decoded)]) {
    if let Some(t) = note_said(core, h, id, parts) {
        core.duties.opens.want(t);
        core.ix.held.touch_commit(*id);
    }
}

/// Notes the held `retention^.0` bodies among `parts` (spec/history.md §3 The setting), each read
/// alone: one not reading as a setting is none. Each is ordered by the setting write it carries:
/// a delta by its own key, a snapshot by its newest write's stamp, so the last is the one whose
/// write the state holds; what rests on the thing's current setting reads it (`history::of`).
pub(crate) fn note_settings(core: &mut Core, h: &Header, id: &CommitId, parts: &[(usize, Decoded)]) {
    for (ai, d) in parts {
        let Some(a) = h.aspects.get(*ai).filter(|a| a.ak.as_str() == osis_commit::retention::RETENTION) else { continue };
        let Some(setting) = d.fragment().read().and_then(|v| ct::retention_setting(&v)) else { continue };
        let f = d.fragment();
        let ts = if h.kind.is_compaction() { f.winners().iter().map(|w| w.stamp.ts).max().unwrap_or(h.ts) } else { h.ts };
        let p = Point { ts, node: h.author, commit: *id };
        if core.ix.retention.get(&a.tid).is_none_or(|l| !l.contains_key(&p)) {
            core.ix.retention.own(Setting(())).insert(a.tid, p, Arc::new(setting.clone()));
        }
    }
}

/// `s`, what the setting delta at `p` on `t` says, is held.
pub(crate) fn hold_setting(core: &mut Core, t: Tid, p: Point, s: Arc<ct::RetentionSetting>) {
    core.ix.retention.own(Setting(())).insert(t, p, s);
}

/// A `retention^.0` part of commit `id` on `t` no longer held (dropped, forgotten, unindexed):
/// a setting not held is in force nowhere (spec/history.md §3 In force).
pub(crate) fn forget_setting(core: &mut Core, t: &Tid, id: &CommitId) {
    let Some(gone) = core.ix.retention.get(t).map(|l| l.keys().filter(|p| p.commit == *id).copied().collect::<Vec<_>>()) else { return };
    for p in &gone {
        core.ix.retention.own(Setting(())).remove(t, p);
    }
}

/// Is aspect `ai` of a held commit whose view is `view` (its purge author, the paths known here)
/// valid (spec/validity.md §2)?
pub(crate) fn part_valid(core: &Core, h: &Header, view: &crate::engine::View, id: &CommitId, ai: usize) -> bool {
    Judge::new(core).part(h, view, id, ai)
}

/// `part_valid` of every aspect of commit `id`, judged by one `Judge` (the commit's reading
/// found once, not once per part).
pub(crate) fn parts_valid(core: &State, h: &Header, view: &crate::engine::View, id: &CommitId) -> Vec<bool> {
    let mut judge = Judge::new(core);
    (0..h.aspects.len()).map(|ai| judge.part(h, view, id, ai)).collect()
}

/// Whether a removal from `tid` retains by default: the `retain` of its current setting
/// (spec/keys.md §13 Retain; none: it erases).
pub(crate) fn retain_default(core: &Core, tid: &Tid) -> bool {
    setting_now(core, tid).is_some_and(|s| s.retain)
}

/// The valid `retention^.0` bodies held on `tid`, ordered by the setting write each carries (a
/// snapshot's by its own: `note_settings`): the timeline, the last the current setting
/// (spec/history.md §3 In force; `retention::history`).
/// Judged by the parts' validity flags (`Meta::valid`, set by every re-judge), from the views
/// alone: no header is decoded.
pub(crate) fn settings(core: &crate::engine::State, tid: &Tid) -> Arc<Settings> {
    let Some(all) = core.ix.retention.get(tid) else { return Arc::default() };
    let valid = |p: &Point| core.ix.commits.get(&p.commit).is_some_and(|m| m.view.aspect(tid, osis_commit::retention::RETENTION).is_some_and(|ai| m.valid_at(ai) && !m.own_gone(ai)));
    Arc::new(all.iter().filter(|x| valid(x.0)).map(|(p, s)| (*p, s.clone())).collect())
}

/// Whether setting `c` of `tid` is held as a body (not only as the entries its drop as covered
/// kept, `Dropped::setting`): what "an older setting held" counts (spec/history.md §3 Settings
/// kept).
pub(crate) fn setting_body_held(core: &crate::engine::State, tid: &Tid, c: &CommitId) -> bool {
    core.ix.commits.get(c).is_some_and(|m| m.view.aspect(tid, osis_commit::retention::RETENTION).is_some_and(|ai| m.holds(ai)))
}

/// The current setting of `tid`: the newest held valid one (spec/history.md §3 In force), what
/// history keeps and what this node writes under (the writer fills expiry and refuses a replace
/// by it).
pub(crate) fn setting_now(core: &crate::engine::State, tid: &Tid) -> Option<Arc<ct::RetentionSetting>> {
    settings(core, tid).last().map(|x| x.1.clone())
}

/// The path commit `h` (view `view`) states for thing `t`: the things it writes `t` along, the
/// hops marked direct, and its purge author as an index into [author, the things, `t`]. `None`
/// where a split commit's entry for `t` is bad or opens nowhere here.
pub(crate) fn stated(h: &Header, view: &View, t: &Tid) -> Option<(Vec<Tid>, osis_base::format::PathMarks, u32)> {
    let known;
    let p = match &h.path {
        osis_commit::Paths::One(p) => p,
        osis_commit::Paths::Split(_) => {
            known = view.paths.as_ref()?.get(t)?.clone()?;
            &known
        }
    };
    let along = p.to(t);
    let author = match p.purge.checked_sub(1).and_then(|j| p.things.get(j)) {
        None => 0,
        Some(x) => along.iter().position(|y| y == x).unwrap_or(along.len()) + 1,
    };
    Some((along.to_vec(), p.direct, u32::try_from(author).ok()?))
}

/// Held commit `id` as the walk reads it (`osis_perm::HeldSet::commit`), a function of the index:
/// part `ai` is aspect `ai`'s delta along the path the commit states for its thing, needing the
/// role its aspect does, a closing part where it is an un-making, or
/// nothing where the walk reads none of it (a grant write's aspect,
/// `created.0`, a listing, a part whose path is not known, a void commit's); then one part per purge item (a destruction: `retention::purge::destroys`); its grant
/// writes are its `RoleCommit`'s where it counts.
pub(crate) fn reading(core: &Core, id: &CommitId) -> Option<osis_perm::Held> {
    let m = core.ix.commits.get(id)?;
    Some(reading_of(core, id, &m.header, &m.view))
}

/// `reading` of a commit by its header and view, held or about to be.
pub(crate) fn reading_of(core: &State, id: &CommitId, h: &Header, view: &View) -> osis_perm::Held {
    read(core, id, h, view, true)
}


/// Whether part `a` of role commit `id` is an un-making: it writes `actor.0` false (spec/permissions.md §1.5).
pub(crate) fn unmaking(core: &State, id: &CommitId, a: &osis_commit::AspectEntry) -> bool {
    a.ak.as_str() == osis_commit::retention::ACTOR && core.ix.said.get(id).is_some_and(|p| p.actor == Some(false))
}

/// The deltas of commit `id` as they are judged in `tl` read as `side`: what adds boxes for the grants beside it alone needs
/// read where those apply (spec/keys.md §1 Who adds).
pub(crate) fn judged_by(core: &State, tl: &osis_perm::Timeline, side: Side, id: &CommitId, h: &Header, view: &View) -> osis_perm::paths::Commit {
    let mut c = read(core, id, h, view, false).deltas();
    if core.boxes_its_grants(tl, side, id) {
        for p in &mut c.parts {
            if let PartKind::Delta(d) = &mut p.kind && crate::keys::only_added(d.aspect.as_str()) {
                d.needs = Role::Read;
            }
        }
    }
    c
}

/// `reading_of`; without `carries`, what a snapshot carries and what carries the commit are left
/// out: judging the commit's own deltas reads neither (`Judge::by_path`), and listing them
/// costs O(the commits carried).
fn read(core: &crate::engine::State, id: &CommitId, h: &Header, view: &View, carries: bool) -> osis_perm::Held {
    let void = core.ix.void.contains(id);
    let none = |a: &osis_commit::AspectEntry| Part { on: a.tid, path: Vec::new(), direct: 0, kind: PartKind::None };
    let mut parts = Vec::with_capacity(h.aspects.len());
    for a in h.aspects.iter() {
        let ak = a.ak.as_str();
        let read = !void && !perm_ak(ak) && h.destroys().is_none();
        let Some((path, direct, purge_author)) = stated(h, view, &a.tid).filter(|_| read) else {
            parts.push(none(a));
            continue;
        };
        // an un-making is a closing part, grant-class (spec/permissions.md §1.5 Close)
        if unmaking(core, id, a) {
            parts.push(Part { on: a.tid, path, direct, kind: PartKind::Close });
            continue;
        }
        let class = if h.kind.is_compaction() {
            // a list naming it names the held commits it carries (spec/validity.md §2.6 Copies)
            let carries = if carries { Frontier::new(crate::retention::snapshot::carried(core, id, &a.tid, &a.ak)) } else { Frontier::default() };
            DeltaClass::Snapshot { carries, own: h.own_cover }
        } else if ct::is_addenda(ak) && h.kind == Kind::Content {
            // every entry it creates is an addendum, two keyed by one removal listing both
            // lists; without its body it lists nothing
            let mut lists: BTreeMap<CommitId, BTreeSet<CommitId>> = BTreeMap::new();
            for (r, l) in core.ix.addenda.get(&(a.tid, *id)).map(|x| x.entries.as_slice()).unwrap_or_default() {
                lists.entry(*r).or_default().extend(l.iter().copied());
            }
            DeltaClass::Addendum { entries: lists.into_iter().map(|(r, l)| (r, Frontier::new(l))).collect() }
        } else if ct::is_role_class(ak) {
            DeltaClass::RoleClass
        } else {
            DeltaClass::Plain
        };
        parts.push(Part { on: a.tid, path, direct, kind: PartKind::Delta(Delta { aspect: a.ak.clone(), needs: required_role(ak), purge_author, class }) });
    }
    if !void {
        for item in &h.purge {
            let (t, ak, destroy) = (item.tid(), item.ak(), item.destroys());
            let kind = match stated(h, view, t) {
                Some((_, _, purge_author)) => PartKind::Delta(Delta { aspect: ak.clone(), needs: Role::Write, purge_author, class: DeltaClass::Purge { destroy } }),
                None => PartKind::None,
            };
            let (path, direct) = stated(h, view, t).map(|x| (x.0, x.1)).unwrap_or_default();
            parts.push(Part { on: *t, path, direct, kind });
        }
    }
    let carriers = if void || !carries { Vec::new() } else { crate::retention::snapshot::carriers(core, id, view) };
    osis_perm::Held { id: *id, ts: h.ts, author: h.author, key: signing_key(core, view), parts, role: core.ix.held.held_commit(id), carriers }
}

/// [author, the things `t` is written along] of the path commit `h` states for `t` (`stated`).
pub(crate) fn chain(h: &Header, view: &View, t: &Tid) -> Option<Vec<Tid>> {
    stated(h, view, t).map(|(along, _, _)| std::iter::once(h.author).chain(along).collect())
}

/// The walk's index of purge item `j` of a commit with header `h` (`reading`).
pub(crate) fn request_part(h: &Header, j: usize) -> u32 {
    (h.aspects.len() + j) as u32
}

impl osis_perm::HeldSet for Core {
    fn created(&self, thing: &Tid) -> Option<CreationRecord> {
        self.ix.held.created(thing).cloned()
    }
    fn commit(&self, id: &CommitId) -> Option<osis_perm::Held> {
        reading(self, id)
    }
    /// O(the held commits): a record of a thing signed as goes only with what is signed as it
    /// (`retention::needed`), so this finds none but for a record forgotten out of turn.
    fn signed_as(&self, author: &Tid) -> Vec<CommitId> {
        self.ix.commits.iter().filter(|(_, m)| m.view.author == *author).map(|(id, _)| *id).collect()
    }
}

/// `part_valid` over many parts: what is per commit or thing looked up once.
pub(crate) struct Judge<'a> {
    core: &'a State,
    /// Per commit, its deltas as the walk reads them (`reading_of`), found once.
    readings: BTreeMap<CommitId, osis_perm::paths::Commit>,
}

/// A thing's `retention^.0` deltas: each one's key and what it says.
pub(crate) type Settings = Vec<(Point, Arc<ct::RetentionSetting>)>;

impl<'a> Judge<'a> {
    pub(crate) fn new(core: &'a State) -> Judge<'a> {
        Judge { core, readings: BTreeMap::new() }
    }

    pub(crate) fn part(&mut self, h: &Header, view: &crate::engine::View, id: &CommitId, ai: usize) -> bool {
        let core = self.core;
        let Some(a) = h.aspects.get(ai) else { return false };
        let ak = a.ak.as_str();
        // `created.0` hashes to its tid, whoever writes it: a record needs no authority
        // (spec/permissions.md §1.3 Mint admin), so no verdict on its commit (keys, overlap) reaches it
        if ak == "created.0" {
            return true;
        }
        if core.ix.void.contains(id) {
            return false;
        }
        // a split commit's part whose thing's path is not known here (or opened bad) is judged
        // invalid until it opens (spec/wire.md §4 `Split`, `apply::paths`)
        if !view.path_known(&a.tid) {
            return false;
        }
        self.by_path(h, view, id, ai, a) && !core.waits_for_side(id, ai, &a.tid)
    }

    /// `part` of a part: valid along the path its commit states for its
    /// thing (spec/validity.md §2.1), as the walk judges it.
    fn by_path(&mut self, h: &Header, view: &View, id: &CommitId, ai: usize, a: &osis_commit::AspectEntry) -> bool {
        let core = self.core;
        let ak = a.ak.as_str();
        // a grant write is judged by the timeline
        if grant_ak(ak) {
            return true;
        }
        // a closing part holds where the walk applies it (spec/permissions.md §1.5): its body joins then alone
        let closes = if unmaking(core, id, a) { Some(ai as u32) } else { h.destroys().map(|_| request_part(h, 0)) };
        if let Some(i) = closes {
            return core.timelines().verdicts(id).paths().applies(&WriteId(*id, i)) == Some(true);
        }
        // a point query over what is held, the commit itself held yet or not: a commit is judged
        // as it applies, before the walk takes it
        let tl = core.timelines().verdicts(id);
        let c = self.readings.entry(*id).or_insert_with(|| judged_by(core, tl, Side::Own, id, h, view));
        tl.judge(c, ai as u32, Side::Own) == Some(Content::Valid)
    }
}

/// The validity table's place in the fixed order (`memo::Verdicts`): after pend, before drops.
pub(crate) const STRATUM: u8 = 3;

/// The validity table (`Tables::validity`): each held commit's parts' validity.
pub(crate) type Table = osis_base::memo::Verdicts<CommitId, Vec<bool>>;

/// A new table, its subjects the held commits.
pub(crate) fn table(commits: &crate::engine::Commits) -> Table {
    osis_base::memo::Verdicts::new("validity", STRATUM, commits.feed(), commits.removals())
}

/// Held commit `id`'s parts' validity (`parts_valid`): its header and view, the indexes its
/// reading reads, and the walk's verdicts on it (`held::Timelines::verdicts`), each stamped.
fn judge(st: &State, id: &CommitId) -> Vec<bool> {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("validity: judged", 1);
    st.ix.commits.get(id).map(|m| parts_valid(st, &m.header, &m.view, id)).unwrap_or_default()
}

/// Brings the held commits' validity flags into line with the validity table, rebuilding the
/// aspects whose validity flipped; returns them. Again while what an act changed leaves a verdict
/// or a purge set due. `judged`: every commit whose flags were set is added
/// (`atomic::pend_again` reads them).
pub(crate) fn rejudge_all(tx: &mut Tx<'_>, rebuild: bool, judged: &mut BTreeSet<CommitId>) -> Result<Vec<(Tid, Ak)>> {
    let _s = osis_base::costs::span("rejudge");
    let mut out: BTreeSet<(Tid, Ak)> = BTreeSet::new();
    let mut guard = osis_base::loop_guard::LoopGuard::new("validity::rejudge_all");
    loop {
        let flipped = rejudge_once(tx, rebuild, judged)?;
        // each pass after the first follows a verdict an act moved, and no verdict reads back
        // through itself: bounded by the held commits
        let n = tx.core.ix.commits.len() as u64;
        guard.round(flipped.len() as u64, || (2 * n + 4, format!("{n} held commits")))?;
        out.extend(flipped);
        if !tx.core.moved_again() {
            return Ok(out.into_iter().collect());
        }
    }
}

/// The first held commit whose flags, or a request's grades its purges were judged by, differ
/// from what judging it now gives (decodes every header). Debug builds check it at the end of an engine's history (`Engine::checked_verdicts`)
/// and after an open from the persisted index (every input of a judgment that comes from a body
/// is persisted with the flag, `index::meta_row`).
pub(crate) fn misjudged(core: &Core) -> Option<String> {
    core.ix.commits.iter().find_map(|(id, m)| misjudged_one(core, id, m))
}

fn misjudged_one(core: &Core, id: &CommitId, m: &Meta) -> Option<String> {
    let h = &m.header;
    // a request's purges were last judged by its grades now (`retention::purge::Rights`)
    if m.view.purges {
        let now = crate::retention::purge::grades(core, h, id);
        if now != m.rights() {
            return Some(format!("purge rights of {id:?} by {}: {:?} acted on, {now:?} now", h.author, m.rights()));
        }
    }
    let now = parts_valid(core, h, &m.view, id);
    (now != m.valid()).then(|| {
        let parts: Vec<_> = h.aspects.iter().zip(m.valid().iter().zip(&now)).filter(|(_, (a, b))| a != b).map(|(x, (a, _))| (x.tid, x.ak.as_str(), *a)).collect();
        format!("validity of {id:?} ({:?} by {}): {parts:?}", h.kind, h.author)
    })
}

/// One pass of `rejudge_all`.
fn rejudge_once(tx: &mut Tx<'_>, rebuild: bool, judged: &mut BTreeSet<CommitId>) -> Result<Vec<(Tid, Ak)>> {
    let mut flipped: BTreeSet<(Tid, Ak)> = BTreeSet::new();
    // aspects where something became valid again: re-merging needs the held bodies
    let mut rose: BTreeSet<(Tid, Ak)> = BTreeSet::new();
    // per aspect, the parts that went invalid (their bodies say which pages to un-merge)
    let mut fell: BTreeMap<(Tid, Ak), Vec<(CommitId, usize)>> = BTreeMap::new();
    let judge_span = osis_base::costs::span("rejudge: judge");
    let Some(mut t) = tx.core.tables.validity.take() else { return Ok(Vec::new()) };
    let due = t.due(tx, |tx, k| tx.core.ix.commits.contains_key(k), |tx, k| judge(crate::engine::judge::Judge::of(tx).st(), k), |tx, k, v| tx.core.ix.commits.get(k).is_none_or(|m| m.valid() == v.as_slice()));
    let news: Vec<(CommitId, Vec<bool>)> = due.into_iter().filter_map(|id| Some((id, t.verdict(&id)?))).collect();
    tx.core.tables.validity = Some(t);
    judged.extend(news.iter().map(|x| x.0));
    let me = tx.core.tid();
    let mut own_fell: Vec<(CommitId, Vec<Tid>)> = Vec::new();
    // parts dropped while invalid that turn valid: missing again, fetched
    let mut fresh = false;
    let current = tx.core.current_sessions();
    let mut memory_falls: Vec<(Tid, Ak)> = Vec::new();
    let mut snapshots_fell: BTreeMap<(Tid, Ak), osis_base::Ts> = BTreeMap::new();
    for (id, now) in news {
        let Some(m) = tx.core.st.ix.commits.get(&id) else { continue };
        let h = m.header.clone();
        if h.author == me && h.kind.has_own_writes() && m.valid().iter().zip(&now).any(|(a, b)| *a && !*b) {
            fresh |= matches!(h.form, osis_commit::Form::Session(n) if current.contains(&n));
            // told only of a part on a thing still held here: one released or lost (its record
            // gone) is judged against nothing, so its fall says nothing of the write; nor of one that
            // waits for its side of a fork
            let told: BTreeSet<Tid> = h.aspects.iter().zip(m.valid().iter().zip(&now)).enumerate().filter(|(ai, (x, (a, b)))| **a && !**b && tx.core.ix.held.created(&x.tid).is_some() && !tx.core.waits_for_side(&id, *ai, &x.tid)).map(|(_, (x, _))| x.tid).collect();
            if !told.is_empty() {
                own_fell.push((id, told.into_iter().collect()));
            }
        }
        for (ai, (a, b)) in m.valid().iter().zip(&now).enumerate() {
            if a != b
                && let Some(x) = h.aspects.get(ai)
            {
                flipped.insert((x.tid, x.ak.clone()));
                tx.core.compaction.weigh((x.tid, x.ak.clone()));
                // a memory snapshot's covered bodies were forgotten: a fresh one is owed
                if *a && m.view.kind.is_compaction() && m.view.memory {
                    let at = snapshots_fell.entry((x.tid, x.ak.clone())).or_insert(h.ts);
                    *at = (*at).max(h.ts);
                }
                if *b {
                    rose.insert((x.tid, x.ak.clone()));
                } else {
                    fell.entry((x.tid, x.ak.clone())).or_default().push((id, ai));
                    // a held part's fall: one missing here (a release's) marks nothing
                    if m.holds(ai) && m.view.memory {
                        memory_falls.push((x.tid, x.ak.clone()));
                    }
                }
            }
        }
        tx.core.ix.commits.update(&id, |m| m.set_valid(now));
        tx.core.index_validity(&id);
    }
    drop(judge_span);
    // a held valid memory snapshot turned invalid (a compactor's lowering not listing it,
    // spec/validity.md §2.6): its covered bodies were forgotten here and deleted at peers by any
    // writer, so a writer still holding valid memory parts of the aspect owes a snapshot of what
    // it holds, stamped after every held snapshot (spec/sync-compaction.md §2;
    // `retention::resnapshots`), unless it holds a valid one stamped after the fallen (a rebuild
    // judging afresh finds the one it wrote)
    for ((tid, ak), at) in snapshots_fell {
        let k = (tid, ak.clone());
        if tx.core.held_snapshots(&k).any(|x| x.0 > at && crate::retention::bounds::valid_snapshot_held(tx.core, &x.1, &tid, &ak)) {
            continue;
        }
        let held: BTreeSet<CommitId> = tx.core.ix.by_aspect.get(&(tid, ak.clone())).into_iter().flatten().map(|x| x.1).filter(|c| tx.core.ix.commits.get(c).is_some_and(|m| m.view.memory && m.aspect(&tid, &ak).is_some_and(|ai| m.holds(ai) && m.valid_at(ai)))).collect();
        if !held.is_empty() {
            crate::retention::resnapshots::owe(tx, &tid, &ak, held, false)?;
        }
    }
    for (t, ak) in memory_falls {
        crate::retention::memory::fell(tx, &t, &ak);
    }
    // an own write of the current sessions fell: later writes go under fresh ones, past the hole
    // (`Core::fresh_session`)
    if fresh {
        tx.core.fresh_session();
    }
    for (id, tids) in own_fell {
        tx.core.events.notify(crate::Note::own_write_invalid(id, tids), tx.core.mono);
    }
    // each aspect rebuilt once, after its flips and every purge request's verdict on it (a
    // requester's flip moves all its requests: one rebuild per request read the aspect's bodies
    // once each). Nothing in it reads a state (`run_batched`): what does runs after.
    super::run_batched(tx, |tx| {
        if rebuild {
            for (tid, ak) in &flipped {
                // a memory aspect's rebuild is memory work, whatever transaction re-judges it
                let memory = ak.ephemeral();
                tx.in_class(memory, |tx| {
                    let _s = osis_base::costs::span("rejudge: rebuild");
                    // the one path (notes/engine-validity.md, Flips against dropped data): the aspect rebuilt from
                    // what is held
                    super::atomic::rebuild(tx, tid, ak)
                })?;
            }
        }
        // a request's right rests on its authors' roles as a write's validity does
        // (spec/history.md §2): the purge rights table, after the flags it reads
        crate::retention::purge::settle_rights(tx, rebuild, &mut flipped)
    })?;
    // memory parts turned valid may supersede held ones (spec/sync-compaction.md §2): after the rebuilds,
    // as a cover's keep bound reads the state (`bounds::part_keep`)
    let memory: BTreeSet<(Tid, Ak)> = if rebuild { rose.iter().filter(|(_, a)| a.ephemeral()).cloned().collect() } else { BTreeSet::new() };
    if !memory.is_empty() {
        let gone = tx.in_class(true, |tx| {
            let gone = crate::retention::memory::drop_superseded(tx, &memory)?;
            // and snapshots turned valid cover held bodies
            crate::retention::memory::drop_covered(tx, &memory, None, None)?;
            Ok(gone)
        })?;
        flipped.extend(gone);
    }
    Ok(flipped.into_iter().collect())
}

/// Whether key actor `who` lowering `actor`'s grant on `target` at `ts` is a self-removal
/// (spec/permissions.md §2.3): its own grant, or one whose actor alone gives it what it holds on the
/// target (admin on the actor, and no admin on the target without the actor's grant).
pub(crate) fn self_removal(core: &crate::engine::State, who: &Actor, target: &Tid, actor: &Actor, ts: osis_base::Ts) -> bool {
    if who == actor {
        return true;
    }
    let (Some(tl), Some(m)) = (core.timelines().get(target), actor.thing()) else { return false };
    if tl.role(who, &m, At::now(ts)) != Some(Role::Admin) {
        return false;
    }
    let mut grants = tl.edges_at(None);
    grants.set(*actor, *target, Vec::new());
    osis_perm::graph::View::at(&grants, Some(ts)).roles_from(who).get(target).copied() != Some(Role::Admin)
}

/// Whether a write of `new` on (`actor`, `target`) at `ts`, no self-removal, carries its writer's list (spec/validity.md
/// §1.7 List): a removal, or one giving below admin that takes anything of the grant.
pub(crate) fn lists(core: &State, actor: &Actor, target: &Tid, new: Option<Grant>, ts: osis_base::Ts) -> bool {
    let below = new.is_none_or(|g| g.role < Role::Admin || !g.alive_at(Some(ts)));
    new.is_none() || below && core.timelines().get(target).is_some_and(|tl| tl.takes_from(actor, target, new))
}

/// The grant writes of a role commit's parts `(thing, ak, fragment)`, each `(target, holder, new
/// grant)` once (`None`: removed): a change is a reset and a put of one entry, the put the
/// holder's new grant.
pub(crate) fn grant_writes<'f>(core: &Core, parts: impl IntoIterator<Item = (Tid, &'f Ak, &'f Fragment)>) -> Vec<(Tid, Actor, Option<Grant>)> {
    let mut changed: Vec<(Tid, Actor, Option<Grant>)> = Vec::new();
    for (t, ak, f) in parts {
        if !grant_ak(ak.as_str()) {
            continue;
        }
        for (dot, k, frag) in entries(f) {
            match k.as_ref().and_then(holder_of) {
                Some(m) => changed.push((t, m, frag.and_then(|f| f.read()).as_ref().and_then(grant_of))),
                None => {
                    if let Some((m, _)) = core.ix.entry_actors.get(&(t, dot)) {
                        changed.push((t, *m, None));
                    }
                }
            }
        }
    }
    // a change is remove + put of one entry: the put is the holder's new grant
    let mut net: BTreeMap<(Tid, Actor), Option<Grant>> = BTreeMap::new();
    for (t, m, e) in changed {
        let slot = net.entry((t, m)).or_insert(None);
        if e.is_some() {
            *slot = e;
        }
    }
    net.into_iter().map(|((t, m), e)| (t, m, e)).collect()
}

/// Whether grant writes `writes` (holder, new grant) on `t` would leave it, holding an untimed
/// admin now, with none (notes/api.md, The last admin): an untimed admin is an admin
/// grant on `t` with no `until`, its record grant included while it stands, as this node's walk
/// has them. Reads `t`'s own grants alone: an audit a write makes drops none of the writes its
/// writer holds (its frontier lists them, `Engine::lowering_frontier`), so it leaves no other
/// thing so at the writer.
pub(crate) fn leaves_no_admin(core: &Core, t: &Tid, writes: &[(Actor, Option<Grant>)]) -> bool {
    let untimed = |e: &Grant| e.role == Role::Admin && e.until.is_none();
    let now: Vec<(Actor, Grant)> = match core.timelines().on(t) {
        Some(on) => on.actors(),
        None => core.created(t).map(|r| (r.actor(), Grant::new(Role::Admin))).into_iter().collect(),
    };
    let lowered = |m: &Actor| writes.iter().find(|(x, _)| x == m).map(|(_, e)| *e);
    let after = now.iter().filter_map(|(m, e)| lowered(m).unwrap_or(Some(*e))).chain(writes.iter().filter_map(|(_, e)| *e));
    now.iter().any(|(_, e)| untimed(e)) && !after.into_iter().any(|e| untimed(&e))
}

/// The first thing grant writes `changed` leave with no untimed admin (`leaves_no_admin`).
fn left_adminless(core: &Core, changed: &[(Tid, Actor, Option<Grant>)]) -> Option<Tid> {
    let targets: BTreeSet<Tid> = changed.iter().map(|c| c.0).collect();
    targets.into_iter().find(|t| {
        let writes: Vec<(Actor, Option<Grant>)> = changed.iter().filter(|c| c.0 == *t).map(|c| (c.1, c.2)).collect();
        leaves_no_admin(core, t, &writes)
    })
}

/// Writer rules of a role commit that need its deltas: the last admin (notes/api.md), and a frontier exactly
/// where an explicit write audits (spec/validity.md §1.7, spec/wire.md §4 position 12).
pub(crate) fn check_content_rules(core: &Core, h: &Header, parts: &[(usize, Decoded)]) -> Result<()> {
    if h.kind != Kind::Role {
        return Ok(());
    }
    let changed = grant_writes(core, parts.iter().filter_map(|(ai, d)| h.aspects.get(*ai).map(|a| (a.tid, &a.ak, d.fragment()))));
    // the key actor signing it (`apply::commit_key`)
    let me = Actor::Key(h.key.or_else(|| core.created(&h.author).and_then(|r| r.key_actor()).map(osis_base::ActorKeys::id)).unwrap_or(core.id.actor().id()));
    let selfr = |target: &Tid, m: &Actor| self_removal(core, &me, target, m, h.ts);
    // the last admin (notes/api.md, The last admin): `Engine::leaving_adminless` says it is meant. A list by one who is no
    // admin here answers its own removal, and makes it one again
    let answers = |t: &Tid| h.frontier.is_some() && core.timelines().role(&me, t, At::now(h.ts)) != Some(Role::Admin);
    if !core.flows.leaves_adminless() && let Some(t) = left_adminless(core, &changed).filter(|t| !answers(t)) {
        return Err(Error::LeavesNoAdmin(t));
    }
    // a frontier rides on an explicit write that audits (spec/validity.md §1.7): one
    // below the grant as restored, a removal (of an absent grant too, spec/permissions.md §2.1) included
    if h.frontier.is_some() && !changed.iter().any(|(target, m, new)| lists(core, m, target, *new, h.ts)) && !changed.is_empty() {
        return Err(Error::BadInput("a list on a commit that takes nothing"));
    }
    // a removal of another's grant with no frontier is a finalize (spec/permissions.md §2.3): of
    // a grant not past its `until` it would apply nothing, so a removal written so would cut off
    // nobody. Any other explicit write that audits carries one: without, every write of the
    // holder's it puts in question drops, received or not
    if h.frontier.is_none() {
        for (target, m, new) in &changed {
            let Some(tl) = core.timelines().get(target) else { continue };
            let old = tl.edges_at(None).get(m, target).copied();
            let selfr = selfr(target, m);
            let removes = *m != me && new.is_none() && !selfr;
            if removes && old.is_some_and(|o| o.until.is_none() || o.alive_at(Some(h.ts))) {
                return Err(Error::BadInput("a removal with no frontier of a grant not past its until"));
            }
            let explicit = !selfr && tl.role(&me, target, At::now(h.ts)) == Some(Role::Admin);
            if explicit && new.is_some() && lists(core, m, target, *new, h.ts) {
                return Err(Error::BadInput("a write that takes from a grant with no list"));
            }
        }
    }
    Ok(())
}
