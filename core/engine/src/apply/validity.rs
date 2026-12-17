//! Validity through osis-perm (spec/validity.md §1): each held commit is given to the walk as
//! its reading (`reading`: grant writes, deltas along their stated paths), each delta is judged by
//! a point query (layer 2), and a change of the walk re-judges the deltas it reaches; an aspect with a flip is rebuilt from its held bodies
//! (un-merge or re-merge, spec/crdt.md §4.6). Also the role-commit content rules
//! osis-commit cannot see (spec/commits.md §2).

use crate::engine::State;
use crate::engine::write::required_role;
use crate::engine::{Core, Meta, Owned, Tx, View};
use crate::error::{Error, Result};
use osis_commit::{Decoded, Header, Kind};
use osis_base::{Ak, CommitId, CreationRecord, Actor, Role, KeyActorId, Tid, Value};
use osis_crdt::{Dot, Fragment};
use osis_perm::paths::{Content, Delta, DeltaClass, Part, PartKind};
use osis_perm::types::End;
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
    ct::Grant { role: e.role, until: e.until, may_grant: e.may_grant, retain: e.retain, floor: e.floor, keys: None, secret: None }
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
    /// The secret of each grant they put (spec/permissions.md §2.2 `secret`).
    pub secrets: BTreeMap<Actor, [u8; 32]>,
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
                            out.secrets.extend(m.zip(g.as_ref().and_then(|g| g.secret)));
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

/// Notes that role commit `id`, held or held no more, names `names` (`Indexes::read_by`): what each gives
/// may turn on it (`Core::judge_gives`).
pub(crate) fn note_names(core: &mut Core, id: &CommitId, names: &[CommitId], held: bool) {
    for x in names {
        match held {
            true => drop(core.ix.read_by.insert(*x, *id)),
            false => drop(core.ix.read_by.remove(x, id)),
        }
    }
    core.judge_gives(names.iter().copied());
}

/// The holders held role commit `id`'s `roles.0` entries on the things `on` takes keyed
/// (`note_keys`) go: those parts leave, or the commit does.
pub(crate) fn unkey_holders(tx: &mut Tx<'_>, id: &CommitId, on: &dyn Fn(&Tid) -> bool) -> Result<()> {
    let Some(view) = tx.core.ix.commits.get(id).filter(|m| m.view.kind.is_role()).map(|m| m.view.clone()) else { return Ok(()) };
    let parts = super::perm_parts(tx, id)?;
    for (ai, es) in &parts.grants {
        let Some(a) = view.aspects.get(*ai).filter(|a| on(&a.tid)) else { continue };
        let Some(own) = crate::engine::Owned::of_view(&view, id, *ai).filter(|_| grant_ak(a.ak.as_str())) else { continue };
        for (d, _, _) in es.iter().filter(|(d, _, _)| own.owns(d.origin())) {
            tx.core.ix.entry_actors.remove(&(a.tid, d.clone()));
        }
    }
    Ok(())
}

/// The grant writes of a role commit on `target`, per actor, whose header names `ends`: each actor its
/// `roles.0` delta puts a grant of, and each it ends and puts none of. `es`: that delta's entries, `None`
/// where it is not held: then its ends alone are known (spec/commits.md §2), each as leaving nothing, for certain where
/// the header `marks` no grant.
fn grant_ops(target: &Tid, (ends, retains): (&[Actor], &[Actor]), marks: bool, es: Option<&[Entry]>, own: Option<&Owned>) -> Vec<GrantOp> {
    let gone = match (es, marks) {
        (Some(_), _) => End::Named,
        (None, true) => End::Withheld,
        (None, false) => End::Gone,
    };
    let mut per: BTreeMap<Actor, (Option<Grant>, End)> = ends.iter().map(|a| (*a, (None, gone))).collect();
    for (d, k, v) in es.into_iter().flatten() {
        if let (Some(m), Some(e)) = (k, v)
            && own.is_some_and(|o| o.owns(d.origin()))
        {
            let end = if ends.contains(m) { End::Named } else { End::No };
            per.insert(*m, (Some(*e), end));
        }
    }
    per.into_iter().map(|(actor, (grant, end))| GrantOp { target: *target, actor, grant, end, retain: retains.contains(&actor) }).collect()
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
        if reset.iter().any(|a| !put.contains(a) && !head.ends.contains(a)) || head.ends.iter().any(|a| !put.contains(a) && !reset.contains(a)) {
            return Err(Error::BadInput("a grant aspect's part that ends others than its header names"));
        }
        // Invariant: so whoever was shown a grant of an actor knows by its mark every commit writing another
        let marked = |a: &Actor, g: &ct::Grant| g.secret.is_some_and(|s| head.marks.binary_search(&osis_commit::grant_mark(&osis_commit::mark_secret(&s), &h.blind, a)).is_ok());
        let value = |f: &Fragment| f.read().and_then(|v| ct::Grant::from_value(&typed(&v, "grant")?).ok());
        if es.iter().any(|(_, k, f)| f.as_ref().is_some_and(|f| !k.as_ref().and_then(holder_of).zip(value(f)).is_some_and(|(a, g)| marked(&a, &g)))) {
            return Err(Error::BadInput("a grant its header does not mark"));
        }
    }
    Ok(())
}

/// Sets what perm's held set reads of a held role commit (its grant writes) from
/// `parts`, its held role parts, replacing whatever it read of the commit before: a late part, a drop or a forget calls it again with what stays
/// held, so it is a function of the parts held and the header, whose ends stand without them.
pub(crate) fn add_role_commit(core: &mut Core, h: &View, path: &osis_commit::Paths, id: &CommitId, parts: &PermParts) {
    hold_role_commit(core, h, path, id, parts);
    core.update_timelines();
}

/// `add_role_commit` short of giving it to the walk: a batch's, which gives its changes at its end.
pub(crate) fn hold_role_commit(core: &mut Core, h: &View, path: &osis_commit::Paths, id: &CommitId, parts: &PermParts) {
    for (ai, es) in &parts.grants {
        if let Some(a) = h.aspects.get(*ai)
            && grant_ak(a.ak.as_str())
        {
            note_keys(core, id, &a.tid, es, Owned::of_view(h, id, *ai).as_ref());
        }
    }
    let at = h.aspects.iter().enumerate().find(|(_, a)| grant_ak(a.ak.as_str()));
    let ops = at.map_or_else(Vec::new, |(ai, a)| grant_ops(&a.tid, (&h.ends, &h.retains), h.marks, parts.grants.iter().find(|x| x.0 == ai).map(|x| x.1.as_slice()), Owned::of_view(h, id, ai).as_ref()));
    note_names(core, id, &h.names, true);
    match core.ix.held.grant_commit(id) {
        Some(c) if c.ops == ops => return,
        None if ops.is_empty() => return,
        _ => {}
    }
    if ops.is_empty() {
        // its grant writes leave the walk, the commit staying held
        core.st.ix.held.remove(id);
    } else {
        // a role commit states one path (spec/wire.md §4); a split one's grant writes rest on none
        let (listed, direct) = match path {
            osis_commit::Paths::One(p) => (p.things.clone(), p.direct),
            osis_commit::Paths::Split(_) => return core.st.ix.held.remove(id),
        };
        let keys = ops.iter().filter_map(|o| if let Actor::Key(k) = o.actor { parts.keys.get(&k).cloned() } else { None }).collect();
        core.st.ix.held.add_commit(RoleCommit { id: *id, ts: h.ts, author: h.author, key: signing_key(core, h), listed, direct, frontier: h.frontier.clone(), ops }, keys, parts.secrets.clone());
    }
}

/// Where a part sits in the order its path wait reads (spec/validity.md §1.2, §2.1
/// Position).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Place {
    /// Content, by its commit's point: the start of its `ts`, before every grant write there.
    Start(Point),
    /// A grant write: its commit's point, then its place among that commit's grant writes
    /// (`write_place`); `None`: after every one of them, the least a part of the commit can wait.
    Write(Point, Option<WritePlace>),
}

/// A grant write's place among its commit's (spec/validity.md §1.2): on a grant of a
/// path the commit states or not, then thing, then holder.
pub(crate) type WritePlace = (bool, Tid, Actor);

/// The key that signed held commit `h` (spec/wire.md §4 field 1): the one its header names, else
/// its author's record's: what `apply::commit_key` verified its signature with (its invariant).
/// A commit is held only once that check passed; where the record is not held the zero key
/// stands in, which no record holds and no grant names.
pub(crate) fn signing_key(core: &crate::engine::State, h: &View) -> KeyActorId {
    h.key.or_else(|| core.created(&h.author).and_then(|r| r.key_actor()).map(osis_base::ActorKeys::id)).unwrap_or(KeyActorId([0; 32]))
}

impl Place {
    fn point(&self) -> Point {
        match self {
            Place::Start(p) | Place::Write(p, _) => *p,
        }
    }

    /// Whether a grant write of the commit at `at` is ordered before it, `place` its place in
    /// that commit.
    fn after(&self, at: &Point, place: impl FnOnce() -> WritePlace) -> bool {
        match self {
            Place::Start(p) => at.ts < p.ts,
            Place::Write(p, mine) => at < p || at == p && mine.is_none_or(|m| place() < m),
        }
    }
}

/// The place of the grant write on `holder`'s grant on `target` in a commit signed by `key` as
/// `author` stating `along` (marks `direct`) for `target`, `mint` holding the record chains it
/// reads. Interim
/// (issues/stated-path-certificates.md, Wait order by one thing's path): a grant on another thing's path counts as stated only
/// where it is on `target`'s, so a write on a record grant down to a thing the commit writes other
/// than by grant writes may sit apart from the walk's place for it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_place(mint: &BTreeMap<Tid, Actor>, key: KeyActorId, author: Tid, along: &[Tid], direct: osis_base::format::PathMarks, target: Tid, holder: Actor) -> WritePlace {
    let stated = osis_perm::paths::hops(mint, key, author, along, direct, target, None, true).contains(&(holder, target));
    (stated, target, holder)
}

/// What a part is judged by of the path it states (spec/commits.md §4 Unjudgeable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Along {
    /// It waits, on the way to the `n`th of the author and the things listed (their count: the thing written): for the
    /// record of this thing, or for a grant.
    Record(usize, Tid),
    Grant(usize),
    /// It is judged: the way to the `n`th of them gives nothing there, so no more of the path says anything.
    Ends(usize),
    /// Every grant of it has arrived.
    Whole,
}

impl Along {
    /// Whether the part waits.
    pub(crate) fn waits(self) -> bool {
        matches!(self, Along::Record(..) | Along::Grant(_))
    }
}

/// How far the path a part states can be judged by what is held: each of its things in turn, until one has not arrived
/// or the path gives nothing to it. The part is by `author` on `t` along `along`, its hops `direct` marked, ordered at
/// `at`; `grant_class` for a `roles.0` part, `leaves` for one read as a self-removal, whose path ends at its holder, the
/// last thing listed or the author (spec/permissions.md §1.4 Path). A path stating no grants (a thing named twice, a
/// bad mark) is judged as it is. `record`: the records held, or carried by the commit. No other path is read: one that
/// would also lead to `t` judges nothing (§1.4 Paths).
///
/// Invariant: what is past a grant that gives nothing is neither waited for nor shown, so nobody learns by stating a
/// path it has no role along whether the rest of it exists.
#[allow(clippy::too_many_arguments)]
pub(crate) fn path_judged(core: &State, author: Tid, key: Option<KeyActorId>, along: &[Tid], direct: osis_base::format::PathMarks, t: &Tid, grant_class: bool, leaves: bool, at: Place, record: &dyn Fn(&Tid) -> Option<CreationRecord>) -> Along {
    let holder = leaves.then(|| Actor::Thing(along.last().copied().unwrap_or(author)));
    // the key its signature verified with (`apply::commit_key`)
    let key = key.or_else(|| record(&author).and_then(|r| r.key_actor().map(osis_base::ActorKeys::id))).unwrap_or(KeyActorId([0; 32]));
    Reach::new(core, record).judged(key, author, along, direct, *t, grant_class, holder, at)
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

/// The path wait over the held grant writes. Each grant's writes are judged in order, each once, up
/// to the first not itself unjudgeable (`first`): a part's wait reads each held write at most once.
/// A write's judgment reads only writes ordered strictly before it, so it ends, and never reads an
/// grant past where that grant's judging stands.
struct Reach<'a> {
    core: &'a State,
    record: &'a dyn Fn(&Tid) -> Option<CreationRecord>,
    /// A grant (holder, thing) -> its writes judged: the first not itself unjudgeable (`Ok`), or the
    /// last of those before it judged so far (`Err`), all unjudgeable.
    first: BTreeMap<(Actor, Tid), std::result::Result<Point, Point>>,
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

impl<'a> Reach<'a> {
    fn new(core: &'a State, record: &'a dyn Fn(&Tid) -> Option<CreationRecord>) -> Self {
        Reach { core, record, first: BTreeMap::new() }
    }

    fn mint(&self, members: impl IntoIterator<Item = Tid>) -> BTreeMap<Tid, Actor> {
        chains(members, self.record)
    }

    /// `path_judged` of a part signed by `key`, whose own grant on `author` is waited for as any holder's is; `holder`:
    /// whom it lowers where its path ends at it.
    #[allow(clippy::too_many_arguments)]
    fn judged(&mut self, key: KeyActorId, author: Tid, along: &[Tid], direct: osis_base::format::PathMarks, t: Tid, grant_class: bool, holder: Option<Actor>, at: Place) -> Along {
        let mint = self.mint([author, t].into_iter().chain(along.iter().copied()));
        for n in 0..=along.len() {
            // every record up its chain, as far as the walk goes (`osis_base::record_chain`)
            for step in n.checked_sub(1).and_then(|i| along.get(i)).into_iter().flat_map(|m| osis_base::record_chain(*m, |t| (self.record)(t).map(|r| r.record_link()))) {
                match step {
                    osis_base::ChainStep::Unknown(t) => return Along::Record(n, t),
                    osis_base::ChainStep::Cycle => return Along::Whole,
                    _ => {}
                }
            }
            let hops = hops_to(&mint, key, author, along, direct, n);
            if hops.iter().any(|(p, q)| mint.get(q) != Some(p) && !self.arrived(*p, *q, at)) {
                return Along::Grant(n);
            }
            if !hops.is_empty() && !self.gives(&hops, key, author, along, direct, n, at) {
                return Along::Ends(n);
            }
        }
        let hops = osis_perm::paths::hops(&mint, key, author, along, direct, t, holder, grant_class);
        match hops.into_iter().any(|(p, q)| mint.get(&q) != Some(&p) && !self.arrived(p, q, at)) {
            true => Along::Grant(along.len() + 1),
            false => Along::Whole,
        }
    }

    /// Whether the path to its `n`th thing, of the grants `hops`, all arrived, gives a role there at `at`, as this node or
    /// a side of a fork it holds reads it; or may, for want of a part. What a list keeps or a later grant restores
    /// counts as given (spec/validity.md §2).
    #[allow(clippy::too_many_arguments)]
    fn gives(&self, hops: &[(Actor, Tid)], key: KeyActorId, author: Tid, along: &[Tid], direct: osis_base::format::PathMarks, n: usize, at: Place) -> bool {
        let (p, on) = (at.point(), n.checked_sub(1).and_then(|i| along.get(i)).copied().unwrap_or(author));
        let (place, class) = match at {
            Place::Start(p) => (Point { node: Tid::from_bytes([0; 15]), commit: CommitId([0; 32]), ..p }, DeltaClass::Plain),
            Place::Write(p, _) => (p, DeltaClass::RoleClass),
        };
        let Ok(aspect) = osis_base::Ak::new(osis_commit::retention::ROLES) else { return false };
        let path = along.get(..n.saturating_sub(1)).unwrap_or_default().to_vec();
        let marks = u32::try_from(n).ok().and_then(|n| 1u128.checked_shl(n)).map_or(direct, |m| direct & (m - 1));
        let part = Part { on, path, direct: marks, kind: PartKind::Delta(Delta { aspect, needs: Role::Sync, purge_author: 0, class }) };
        let one = osis_perm::paths::Commit { id: p.commit, ts: p.ts, author, key, parts: vec![part] };
        let place = osis_perm::timeline::key_of(place);
        // nearly every path gives, by each grant's own history: only one that may not is read through the whole walk
        let held = self.core.timelines();
        let alone = |h: &(Actor, Tid)| {
            let closed = h.0.thing().is_some_and(|a| held.closed(&a));
            held.history_to(h, place.ts).gave_along(std::slice::from_ref(h), &place) && !closed
        };
        if hops.iter().all(alone) {
            return true;
        }
        let by = |tl: &osis_perm::Timeline| tl.gave_along(hops, &place) || matches!(tl.judge(&one, 0), Some(osis_perm::paths::Content::Valid(_)));
        by(held) || held.any_withheld(hops) || self.core.any_side(&on, by)
    }

    /// Whether a held grant write on `p`'s grant on `q`, not itself unjudgeable, is ordered before
    /// `at`: whether the first such is.
    fn arrived(&mut self, p: Actor, q: Tid, at: Place) -> bool {
        let core: &'a State = self.core;
        loop {
            let after = match self.first.get(&(p, q)) {
                Some(Ok(w)) => return self.before(core.ix.held.grant_commit(&w.commit), w, p, q, at),
                Some(Err(w)) => Some(*w),
                None => None,
            };
            let Some(&w) = core.ix.held.writes_on(p, &q, after.as_ref()).next() else { return false };
            let c = core.ix.held.grant_commit(&w.commit);
            // ascending: none past one not before `at` is before it
            if !self.before(c, &w, p, q, at) {
                return false;
            }
            osis_base::costs::count("path wait: write read", 1);
            // its judgment reads this grant only before `w`: judged, as `first` says
            // its part held: whom a header ends says nothing of what it held
            let shown = c.is_some_and(|c| c.ops.iter().any(|o| o.actor == p && o.target == q && !matches!(o.end, End::Withheld | End::Gone)));
            let judgeable = shown && c.is_some_and(|c| !self.write_unreached(c, p, q));
            self.first.insert((p, q), if judgeable { Ok(w) } else { Err(w) });
            if judgeable {
                return true;
            }
        }
    }

    /// Whether the write of `c` (held, at `w`) on `p`'s grant on `q` is ordered before `at`.
    fn before(&self, c: Option<&RoleCommit>, w: &Point, p: Actor, q: Tid, at: Place) -> bool {
        at.after(w, || {
            let Some(c) = c else { return (true, q, p) };
            let along = c.path_to(&q);
            write_place(&self.mint([c.author, q].into_iter().chain(along.iter().copied())), c.key, c.author, along, c.direct, q, p)
        })
    }

    /// Whether the held grant write of `c` on `holder`'s grant on `target` is itself unjudgeable.
    fn write_unreached(&mut self, c: &RoleCommit, holder: Actor, target: Tid) -> bool {
        let along = c.path_to(&target);
        let end = along.last().copied().unwrap_or(c.author);
        let mint = self.mint([c.author, target].into_iter().chain(along.iter().copied()));
        let at = Place::Write(c.point(), Some(write_place(&mint, c.key, c.author, along, c.direct, target, holder)));
        self.judged(c.key, c.author, along, c.direct, target, true, Self::leaving(c.key, c.author, &end, along, &holder), at).waits()
    }

    /// The holder whose grant a grant write of `key`'s commit as `author` on `holder`'s grant
    /// leaves (its path ending at it, spec/permissions.md §2.3 Self-removal): a thing at the path's
    /// end, or the signing key itself on the author along the empty path (stating no hop).
    fn leaving(key: KeyActorId, author: Tid, end: &Tid, along: &[Tid], holder: &Actor) -> Option<Actor> {
        match holder {
            Actor::Thing(h) => (h == end).then_some(*holder),
            Actor::Key(k) => (*k == key && along.is_empty() && *end == author).then_some(*holder),
        }
    }
}

/// Whether a held grant write on `actor`'s grant on `t`, its part held, is ordered before `at`.
pub(crate) fn grant_before(core: &State, actor: &Actor, t: &Tid, at: &Point) -> bool {
    let record = |t: &Tid| core.created(t).cloned();
    Reach::new(core, &record).arrived(*actor, *t, Place::Write(*at, None))
}

/// Whether every grant write the `roles.0` part of aspect `ai` of commit `id` makes is unjudgeable
/// (spec/commits.md §4): a grant of its path (to its holder, for a self-removal: the last thing
/// listed or the author) has no held grant write ordered before it (`path_judged`). `es` its
/// entries. A part making no write is read as one after every grant write of its commit, along the whole
/// path.
pub(crate) fn writes_unreached(core: &State, h: &Header, id: &CommitId, ai: usize, es: &[Entry], record: &dyn Fn(&Tid) -> Option<CreationRecord>) -> bool {
    let (Some(a), osis_commit::Paths::One(p)) = (h.aspects.get(ai), &h.path) else { return false };
    let along = p.to(&a.tid);
    let end = along.last().copied().unwrap_or(h.author);
    let point = Point { ts: h.ts, node: h.author, commit: *id };
    let ends = h.role.as_ref().map_or((&[][..], &[][..]), |r| (&r.ends, &r.retains));
    let ops = grant_ops(&a.tid, ends, true, Some(es), Owned::of(h, id, ai).as_ref());
    // the key its signature verified with (`apply::commit_key`)
    let key = h.key.or_else(|| record(&h.author).and_then(|r| r.key_actor().map(osis_base::ActorKeys::id))).unwrap_or(KeyActorId([0; 32]));
    let mut reach = Reach::new(core, record);
    if ops.is_empty() {
        return reach.judged(key, h.author, along, p.direct, a.tid, true, None, Place::Write(point, None)).waits();
    }
    let mint = chains([h.author, a.tid].into_iter().chain(along.iter().copied()), record);
    ops.iter().all(|o| {
        let at = Place::Write(point, Some(write_place(&mint, key, h.author, along, p.direct, a.tid, o.actor)));
        reach.judged(key, h.author, along, p.direct, a.tid, true, Reach::leaving(key, h.author, &end, along, &o.actor), at).waits()
    })
}

/// Notes what the parts of role commit `id` held whole say of keys and of being an actor
/// (`keys::note`): its commit's reading moves with them, the caller giving it to the walk.
pub(crate) fn note_role_parts(core: &mut Core, h: &Header, id: &CommitId, parts: &[(usize, Decoded)]) {
    let Some(t) = h.aspects.first().map(|a| a.tid).filter(|_| h.role.is_some()) else { return };
    let bodies: Vec<(&str, &Fragment)> = parts.iter().filter_map(|(ai, d)| Some((h.aspects.get(*ai)?.ak.as_str(), d.fragment()))).collect();
    crate::keys::note(&mut core.st.ix, id, t, &bodies);
    if bodies.iter().any(|b| grant_ak(b.0)) {
        core.note_grants_came(id, &t);
    }
    if let Some(m) = core.ix.commits.get(id).cloned() {
        core.note_rests(id, Some(&m));
    }
    core.duties.opens.want(t);
    core.ix.held.touch_commit(*id);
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


/// Whether part `a` of commit `h` is an un-making, held or not (spec/commits.md §2).
pub(crate) fn unmaking(h: &Header, a: &osis_commit::AspectEntry) -> bool {
    a.ak.as_str() == osis_commit::retention::ACTOR && h.role.as_ref().is_some_and(|r| r.closes)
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
        let read = !void && !perm_ak(ak);
        let Some((path, direct, purge_author)) = stated(h, view, &a.tid).filter(|_| read) else {
            parts.push(none(a));
            continue;
        };
        // an un-making is a closing part, grant-class (spec/permissions.md §1.5 Close)
        if unmaking(h, a) {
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
        let needs = if crate::keys::only_added(ak) {
            core.ix.said.get(id).map_or(Role::Write, |p| core.keys_need(id, p))
        } else {
            required_role(ak)
        };
        parts.push(Part { on: a.tid, path, direct, kind: PartKind::Delta(Delta { aspect: a.ak.clone(), needs, purge_author, class }) });
    }
    if !void {
        for item in &h.purge {
            let (t, ak, destroy) = (item.tid(), item.ak(), crate::retention::purge::destroys(item));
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
        // a closing part holds where the walk applies it (spec/permissions.md §1.5 Close): its
        // body joins `actor.0` then alone
        if unmaking(h, a) {
            return core.timelines().verdicts(id).paths().status(&WriteId(*id, ai as u32)) == Some(osis_perm::paths::Status::Applied);
        }
        // a point query over what is held, the commit itself held yet or not: a commit is judged
        // as it applies, before the walk takes it
        // boxes that need read alone are there only where the grants they are for apply
        // (spec/keys.md §1 Who adds)
        if crate::keys::only_added(ak) && core.ix.said.get(id).is_some_and(|p| core.keys_need(id, p) == Role::Read) && !core.grants_apply(id) {
            return false;
        }
        let c = self.readings.entry(*id).or_insert_with(|| read(core, id, h, view, false).deltas());
        matches!(core.timelines().verdicts(id).judge(c, ai as u32), Some(Content::Valid(_)))
    }
}

/// Whether what makes held commit `id` invalid on `t`, or an end of its fall, or one that lets it apply, may turn on evidence held without
/// its part (spec/commits.md §4 Undecided), `tl` the reading: an end that left a grant of its path nobody knows what,
/// or a commit marked as writing the grant of an actor it turns on.
///
/// Invariant: only held signed commits whose own path could do so answer it, and only those marked as of an actor
/// concerned: a party with no say on a thing of the path makes nothing undecided, nor does a grant nobody was shown.
pub(crate) fn undecided(core: &State, tl: &osis_perm::Timeline, id: &CommitId, h: &Header, view: &View, t: &Tid) -> bool {
    let Some((hops, at)) = rests_on(core, tl, id, h, view, t) else { return false };
    if tl.any_withheld(&hops) {
        return true;
    }
    let mut turns = hops;
    turns.extend(turns_on(core, id, h, t, |i| tl.way(&osis_perm::WriteId(*id, i))));
    may_hide(core, tl, &turns, &at, &mut BTreeSet::new())
}

/// Whether what held role commit `id` ends or adds on `t` may be read wrong though it applies, for want of the part
/// of another commit that writes one of the grants `turns` (`turns_on`).
pub(crate) fn applies_undecided(core: &State, tl: &osis_perm::Timeline, id: &CommitId, h: &Header, view: &View, t: &Tid, turns: &[(Actor, Tid)]) -> bool {
    let Some((_, at)) = rests_on(core, tl, id, h, view, t) else { return false };
    // a finalize of a grant none of which is held here says nothing yet
    let unknown = |a: &Actor| core.ix.held.secrets_of(t, a).next().is_none() && core.created(t).is_some_and(|r| r.actor() != *a);
    finalized(core, h, t).any(|a| unknown(&a)) || may_hide(core, tl, turns, &at, &mut BTreeSet::new())
}

/// The grants on `t` that held role commit `id` turns on besides its path (spec/commits.md §4 Undecided): those a
/// finalize ends, and those a may-grant path adds, whose actor must hold none. `way`: how its grant writes apply.
pub(crate) fn turns_on(core: &State, id: &CommitId, h: &Header, t: &Tid, way: impl Fn(u32) -> Option<osis_perm::paths::Way>) -> Vec<(Actor, Tid)> {
    let ops = core.ix.held.grant_commit(id).map(|r| r.ops.as_slice()).unwrap_or_default();
    let added = (0u32..).zip(ops).filter(|(i, o)| o.grant.is_some() && way(*i) == Some(osis_perm::paths::Way::MayGrant)).map(|(_, o)| o.actor);
    finalized(core, h, t).chain(added).map(|a| (a, *t)).collect()
}

/// The actors whose grants on `t` a finalize `h` ends: those a commit with no list names but who leaves by it.
pub(crate) fn finalized<'a>(core: &State, h: &'a Header, t: &Tid) -> impl Iterator<Item = Actor> + use<'a> {
    let leaver = if let osis_commit::Paths::One(p) = &h.path { leaver(core, h, t, p.to(t)) } else { None };
    h.role.iter().filter(|_| h.frontier.is_none()).flat_map(|r| r.ends.iter().copied()).filter(move |a| Some(*a) != leaver)
}

/// Whom of those `h` ends on `t` lowers itself there: the end of the path `along`, or the key signing as `t` itself
/// (spec/permissions.md §2.3 Self-removal).
pub(crate) fn leaver(core: &State, h: &Header, t: &Tid, along: &[Tid]) -> Option<Actor> {
    let end = Actor::Thing(along.last().copied().unwrap_or(h.author));
    let key = key_signing(core, h).map(Actor::Key).filter(|_| along.is_empty() && h.author == *t);
    h.role.as_ref()?.ends.iter().copied().find(|a| *a == end || Some(*a) == key)
}

/// The key actor that signs `h`, where the record saying so is held.
pub(crate) fn key_signing(core: &State, h: &Header) -> Option<KeyActorId> {
    h.key.or_else(|| core.created(&h.author)?.key_actor().map(osis_base::ActorKeys::id))
}

/// The place of commit `id` of header `h` among grant writes.
pub(crate) fn place(h: &Header, id: &CommitId) -> osis_perm::paths::Key {
    osis_perm::timeline::key_of(Point { ts: h.ts, node: h.author, commit: *id })
}

/// The grants what commit `id` writes on `t` rests on, and its place; none where its path is badly stated.
fn rests_on(core: &State, tl: &osis_perm::Timeline, id: &CommitId, h: &Header, view: &View, t: &Tid) -> Option<(Vec<(Actor, Tid)>, osis_perm::paths::Key)> {
    let (along, direct, _) = stated(h, view, t)?;
    let hops = tl.path_hops(signing_key(core, view), h.author, &along, direct, *t)?;
    Some((hops, place(h, id)))
}

/// Whether role commit `id` may have put the grants its header marks on `t`, in reading `tl`: its path lets grant just
/// before it, and what its path gave is given still, or a list that ended it names the commit.
///
/// Invariant: so nothing that one removed dates back is taken for a grant, its part held or not.
pub(crate) fn may_put(core: &State, tl: &osis_perm::Timeline, id: &CommitId, m: &crate::engine::Meta, t: &Tid) -> bool {
    let h = &m.header;
    let Some((hops, at)) = rests_on(core, tl, id, h, &m.view, t).filter(|(hops, at)| tl.lets_grant(hops, at)) else { return false };
    let (Some((path, direct, _)), Some(aspect)) = (stated(h, &m.view, t), h.aspects.first().map(|a| a.ak.clone())) else { return false };
    let needs = if tl.admin_along(&hops, &at) { Role::Admin } else { Role::Sync };
    let parts = vec![Part { on: *t, path, direct, kind: PartKind::Delta(Delta { aspect, needs, purge_author: 0, class: DeltaClass::RoleClass }) }];
    let as_content = osis_perm::paths::Commit { id: *id, ts: h.ts, author: h.author, key: signing_key(core, &m.view), parts };
    matches!(tl.judge(&as_content, 0), Some(osis_perm::paths::Content::Valid(_)))
}

/// Whether a commit before `at`, held without its `roles.0` part, is marked as writing one of the grants `turns` and
/// may have put it.
fn may_hide(core: &State, tl: &osis_perm::Timeline, turns: &[(Actor, Tid)], at: &osis_perm::paths::Key, seen: &mut BTreeSet<CommitId>) -> bool {
    let on: BTreeSet<&Tid> = turns.iter().map(|x| &x.1).collect();
    on.into_iter().any(|q| {
        core.role_commits(q).any(|(c, m)| {
            let lacks = m.view.aspect(q, osis_commit::retention::ROLES).is_some_and(|ai| m.missing(ai));
            if !lacks || !core.marked(&c).iter().any(|a| turns.contains(&(*a, *q))) {
                return false;
            }
            rests_on(core, tl, &c, &m.header, &m.view, q).is_some_and(|(hops, k)| k < *at && seen.insert(c) && (may_put(core, tl, &c, m, q) || tl.any_withheld(&hops) || may_hide(core, tl, &hops, &k, seen)))
        })
    })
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
        // (a statement is no write of the user's: another is made where one is needed)
        if h.author == me && h.kind.has_own_writes() && !tx.core.ix.said.get(&id).is_some_and(|p| p.states) && m.valid().iter().zip(&now).any(|(a, b)| *a && !*b) {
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
        tx.core.change_meta(&id, |m| m.set_valid(now));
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
    let grants = tl.edges_at(None);
    let view = osis_perm::graph::View::at(&grants, Some(ts)).patched(*actor, *target, None);
    view.roles_from(who).get(target).copied() != Some(Role::Admin)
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
    // the last admin (notes/api.md, The last admin): `Engine::leaving_adminless` says it is meant
    if !core.flows.leaves_adminless() && let Some(t) = left_adminless(core, &changed) {
        return Err(Error::LeavesNoAdmin(t));
    }
    // the key actor signing it (`apply::commit_key`)
    let me = Actor::Key(h.key.or_else(|| core.created(&h.author).and_then(|r| r.key_actor()).map(osis_base::ActorKeys::id)).unwrap_or(core.id.actor().id()));
    let selfr = |target: &Tid, m: &Actor| self_removal(core, &me, target, m, h.ts);
    // a frontier rides on an explicit write that audits (spec/validity.md §1.7): one
    // below the grant as restored, a removal (of an absent grant too, spec/permissions.md §2.1) included
    let audits = changed.iter().any(|(target, m, new)| new.is_none() || core.timelines().get(target).is_some_and(|tl| tl.audits(m, target, *new, h.ts)));
    if h.frontier.is_some() && !audits && !changed.is_empty() {
        return Err(Error::BadInput("a frontier on a commit that audits nothing"));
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
            if explicit && new.is_some() && tl.audits(m, target, *new, h.ts) {
                return Err(Error::BadInput("an explicit write that audits with no frontier"));
            }
        }
    }
    Ok(())
}
