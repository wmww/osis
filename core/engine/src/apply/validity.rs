//! Validity through osis-perm (spec/validity.md, spec/actors.md §4): each held commit is given to perm as its reading
//! (`reading`: its grant writes, words, deltas and requests, and a succession), each delta is judged by a point query, and a
//! change of perm re-judges the deltas it reaches; an aspect with a flip is rebuilt from its held bodies
//! (un-merge or re-merge, spec/crdt.md §4.6). Also the role-commit content rules osis-commit cannot see
//! (spec/commits.md §2).

use crate::engine::held::{Grants, Point, Successor};
use crate::engine::write::required_role;
use crate::engine::{Core, Meta, Owned, State, Tx, View};
use crate::error::{Error, Result};
use osis_base::{ActorKeyId, Ak, CommitId, CreationRecord, Role, Tid, Value};
use osis_commit::{Decoded, Header, Kind};
use osis_crdt::{Dot, Fragment};
use osis_perm::{Commit, CommitList, Content, Delta, DeltaClass, Grant, GrantWrite, Lacks, Part, PartKind, Perm, Side, Word};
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
/// itself (`check_grants`).
pub(crate) fn grant_of(v: &Value) -> Option<Grant> {
    Some(perm_grant(&ct::Grant::from_value(&typed(v, "grant")?).ok()?))
}

/// A grant's value as the walk reads it.
pub(crate) fn perm_grant(e: &ct::Grant) -> Grant {
    Grant { role: e.role, may_grant: e.may_grant, floor: e.floor }
}

/// The value perm's grant reads back as (`perm_grant`).
pub(crate) fn schema_grant(e: &Grant) -> ct::Grant {
    ct::Grant { role: e.role, may_grant: e.may_grant, floor: e.floor }
}

/// The header's list (inline, or resolved from its link), sharing its IDs.
pub(crate) fn header_list(h: &Header) -> Option<Arc<CommitList>> {
    h.list.clone().map(|ids| Arc::new(CommitList::of_sorted(ids)))
}

/// Whether `ak` holds grant writes (`roles.0`): perm reads them.
pub(crate) fn grant_ak(ak: &str) -> bool {
    ak == "roles.0"
}

/// The actor a `roles.0` entry key names, a weak; `None`: none (bad input as a created entry's key).
pub(crate) fn actor_of(k: &Value) -> Option<Tid> {
    if let Value::Weak(t) = k { Some(*t) } else { None }
}

/// The `roles.0` entry key naming `h`.
pub(crate) fn entry_key(h: &Tid) -> Value {
    Value::Weak(*h)
}

/// Whether a role commit is held only with its part on `ak` (spec/commits.md §2 Held whole).
pub(crate) fn whole_ak(ak: &str) -> bool {
    grant_ak(ak) || matches!(ak, "vouches.0" | "succession.0")
}

/// Whether `ak`'s writes reach perm instead of a state: grant writes and creation records.
pub(crate) fn perm_ak(ak: &str) -> bool {
    grant_ak(ak) || ak == "created.0"
}

/// Entries of a `roles.0` (map) fragment: (dot, key, fragment).
fn entries(f: &Fragment) -> Vec<(Dot, Option<Value>, Option<Fragment>)> {
    let Some(osis_crdt::SlotRef::Frag(Fragment::Map(m))) = f.slot(osis_crdt::Encoding::Map) else { return Vec::new() };
    m.entries().map(|(d, _, k, f)| (d.clone(), k.cloned(), f.cloned())).collect()
}

/// A grant aspect's entry as perm's adaptation reads it: dot, the actor its key names (`None`:
/// a key naming no actor), and the grant its fragment reads (`None`: no fragment, an entry
/// reset; a fragment reading no grant is bad input, `check_grants`).
pub(crate) type Entry = (Dot, Option<Tid>, Option<Grant>);

/// What the held set takes of a role commit's held `roles.0` parts, by part index, and of its `succession.0`: a
/// function of the commit record, persisted per commit in the index (`engine::index`,
/// `PERM_PARTS`) so an open decodes no role body.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct PermParts {
    pub grants: Vec<(usize, Vec<Entry>)>,
    /// The keys a succession gives, and whether it tells those behind its actor anything: that stays in its body.
    pub succession: Option<(ct::Succession, bool)>,
}

impl PermParts {
    pub(crate) fn of(h: &Header, parts: &[(usize, Decoded)]) -> PermParts {
        let mut out = PermParts::default();
        for (ai, d) in parts {
            let Some(a) = h.aspects.get(*ai) else { continue };
            if a.ak.as_str() == "succession.0" {
                out.succession = gives_of(d.fragment());
            }
            if !grant_ak(a.ak.as_str()) {
                continue;
            }
            let es = entries(d.fragment())
                .into_iter()
                // a removal record keyed by no actor acts on no actor's entry (spec/crdt.md §5.6)
                .filter(|(_, k, x)| x.is_some() || k.as_ref().is_none_or(|k| actor_of(k).is_some()))
                .filter_map(|(d, k, x)| {
                    let m = k.as_ref().and_then(actor_of);
                    let grant = match x {
                        Some(x) => {
                            Some(grant_of(&x.read()?)?)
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

/// The entry role commit `c` made for `actor`, where it granted it something.
pub(crate) fn entry_made(tx: &mut Tx<'_>, c: &CommitId, actor: &Tid) -> Result<Option<Dot>> {
    let Some(view) = tx.core.ix.commits.get(c).map(|m| m.view.clone()) else { return Ok(None) };
    let parts = super::perm_parts(tx, c)?;
    Ok(parts.grants.into_iter().find_map(|(ai, es)| {
        let own = Owned::of_view(&view, c, ai)?;
        es.into_iter().find(|(d, k, g)| k.as_ref() == Some(actor) && g.is_some() && own.owns(d.origin())).map(|e| e.0)
    }))
}

/// The grant writes of a role commit, one per actor, as the entries `es` of its `roles.0` delta say: a grant put, or else a
/// revoke; `list`: its header's.
fn grant_ops(list: Option<&CommitList>, es: &[Entry], own: Option<&Owned>) -> Vec<GrantWrite> {
    let mut per: BTreeMap<Tid, Option<Grant>> = BTreeMap::new();
    for (d, k, v) in es {
        let Some(m) = k else { continue };
        let put = v.filter(|_| own.is_some_and(|o| o.owns(d.origin())));
        let at = per.entry(*m).or_default();
        *at = put.or(*at);
    }
    per.into_iter().map(|(actor, value)| GrantWrite { actor, value, list: list.cloned() }).collect()
}

/// A `roles.0` delta writing inside an entry it did not create is
/// bad input (a grant change is remove + put, spec/permissions.md §2.1), and so is one holding a
/// value that is no well-formed grant for its actor, or an entry it creates keyed by no actor
/// (spec/data-model.md §9), or doing otherwise than its header says (spec/commits.md §2): judged from the
/// delta and its header alone, the one judgment of a grant's shape; perm never sees another.
pub(crate) fn check_grants(h: &Header, id: &CommitId, parts: &[(usize, Decoded)]) -> Result<()> {
    for (ai, d) in parts {
        let Some(a) = h.aspects.get(*ai) else { continue };
        if !grant_ak(a.ak.as_str()) {
            continue;
        }
        let es = entries(d.fragment());
        if es.iter().any(|(_, _, f)| f.as_ref().is_some_and(|f| f.read().as_ref().and_then(grant_of).is_none())) {
            return Err(Error::BadInput("a grant aspect's value that is no well-formed grant for it"));
        }
        if es.iter().any(|(_, k, f)| f.is_some() && k.as_ref().is_none_or(|k| actor_of(k).is_none())) {
            return Err(Error::BadInput("a grant aspect's entry keyed by no actor"));
        }
        if h.kind.has_own_writes() {
            let own = Owned::of(h, id, *ai);
            if es.iter().any(|(dot, _, f)| f.is_some() && !own.as_ref().is_some_and(|o| o.owns(dot.origin()))) {
                return Err(Error::BadInput("a grant aspect's write inside an entry the delta did not create"));
            }
        }
        let Some(head) = &h.role else { continue };
        let of = |put: bool| -> BTreeSet<Tid> { es.iter().filter(|e| e.2.is_some() == put).filter_map(|e| actor_of(e.1.as_ref()?)).collect() };
        let (put, reset) = (of(true), of(false));
        if head.retains.iter().any(|a| put.contains(a) || !reset.contains(a)) {
            return Err(Error::BadInput("a revoke said to retain that the grant writes do not make"));
        }
    }
    Ok(())
}

/// Gives the held set the grant writes or the succession of role commit `id`, `parts` what its record holds of them: held whole or not at all, so once
/// for as long as it is held. The caller gives perm the change (`Core::update_perm`).
/// A commit's grant writes are parts of perm's after those of its aspects and requests (`read`).
pub(crate) fn hold_role_commit(core: &mut Core, h: &View, requests: usize, id: &CommitId, received: osis_base::Time, parts: &PermParts) {
    if let Some(s) = parts.succession.as_ref().and_then(|(s, tells)| succession_of(h, id, received.0, s, *tells)) {
        core.st.ix.held.add_succession(s);
    }
    let Some((ai, a)) = h.aspects.iter().enumerate().find(|(_, a)| grant_ak(a.ak.as_str())) else { return };
    let es = parts.grants.iter().find(|x| x.0 == ai).map_or(&[][..], |x| x.1.as_slice());
    let ops = grant_ops(h.list.as_deref(), es, Owned::of_view(h, id, ai).as_ref());
    if !ops.is_empty() {
        let first = (h.aspects.len() + requests) as u32;
        core.st.ix.held.add_grants(Grants { id: *id, ts: h.ts, author: h.by.actor, on: a.tid, ops: (first..).zip(ops).collect() });
    }
}

/// What `succession.0` body `d` says (`PermParts::succession`): none where it reads as no succession.
fn gives_of(d: &Fragment) -> Option<(ct::Succession, bool)> {
    let mut s = d.read().and_then(|v| ct::Succession::from_value(&v).ok())?;
    let tells = s.told.take().is_some();
    s.gives().map(|_| (s, tells))
}

/// Whether part `d` on `succession.0` of header `h` is one alone, on its author, in a commit that names nothing but, where it is
/// whole, commits in its basis (spec/commits.md §2). What these are: `names_successions`.
///
/// Invariant: none is ever held of an actor with nothing behind it (spec/actors.md §2), so whoever reads an actor's keys need not ask.
/// Else whoever holds a link's text would take out all who joined by it. The author's record is held before any commit of it is
/// judged, and its tid fixes it, so every node says the same.
pub(crate) fn check_succession(core: &State, h: &Header, d: &Fragment) -> Result<()> {
    if core.created(&h.by.actor).is_none_or(|r| r.of().is_none()) {
        return Err(Error::BadInput("a succession of an actor with nothing behind it"));
    }
    let alone = h.aspects.len() == 1 && h.aspects.first().is_some_and(|a| a.tid == h.by.actor);
    let given = gives_of(d).and_then(|x| x.0.gives());
    let whole = matches!(given, Some(ct::Gives::Whole(_) | ct::Gives::Nothing));
    let names = h.role.as_ref().is_some_and(|r| *r == osis_commit::RoleHead { basis: r.basis.iter().filter(|_| whole).copied().collect(), ..Default::default() });
    if alone && h.list.is_none() && names && given.is_some() { Ok(()) } else { Err(Error::BadInput("a succession.0 that is no succession")) }
}

/// Whether what succession `h` names and this node holds is all successions of its actor.
/// Invariant: whoever holds the key unit alone waits for nothing that the unit does not carry.
pub(crate) fn names_successions(core: &State, h: &Header) -> Result<()> {
    let other = |c: &CommitId| core.ix.commits.contains_key(c) && core.ix.held.succession(c).is_none_or(|s| s.it.actor != h.by.actor);
    match h.role.iter().flat_map(|r| &r.basis).any(other) {
        true => Err(Error::BadInput("a succession that names another commit")),
        false => Ok(()),
    }
}

/// The succession that role commit `id` of view `h` holds.
fn succession_of(h: &View, id: &CommitId, received: u64, s: &ct::Succession, tells: bool) -> Option<Successor> {
    let given = s.gives()?;
    let k = |k: &Option<osis_base::ActorKey>| k.as_ref().map(osis_base::ActorKey::id);
    let gives = match (&given, k(&s.admin), k(&s.write)) {
        (ct::Gives::Nothing, ..) => osis_perm::Gives::Nothing,
        (_, admin, write) => {
            let write = write.or(admin).unwrap_or(ActorKeyId([0; 32]));
            osis_perm::Gives::Keys(osis_perm::Keys { admin, write, read: k(&s.read).unwrap_or(write) })
        }
    };
    Some(Successor { it: osis_perm::Succession { id: *id, actor: h.by.actor, ts: h.ts, received, signed: h.by.keys().to_vec(), names: h.names.clone(), gives, inner_author: None }, gives: given, tells })
}

/// Whether content part `a` of commit `h`, `received` then, is by a replaced key, with no word for it here
/// (spec/actors.md §4.3).
pub(crate) fn unauthored(core: &State, h: &Header, id: &CommitId, a: &osis_commit::AspectEntry, received: osis_base::Time) -> bool {
    let needs = required_role(a.ak.as_str());
    let part = Part { on: a.tid, kind: PartKind::Delta(Delta { aspect: a.ak.clone(), needs, class: DeltaClass::Plain }) };
    let c = Commit { id: *id, ts: h.ts, received: received.0, author: h.by.actor, signed: h.by.keys().to_vec(), word: None, parts: vec![part] };
    core.perm().verdicts(id).judge_as(&c, 0, Side::Own) == Some(Content::Hidden)
}

/// Whether this build reads the grant parts of `blob` (commit `id`, header `h`), pages it lacks aside: no other can be
/// judged by `taken`, so none is taken from a key unit, to which anyone may bring one (spec/sync-store.md §3).
pub(crate) fn readable(h: &Header, id: &CommitId, blob: &osis_commit::CommitBlob) -> bool {
    let mut grants = blob.parts.iter().filter(|p| h.aspects.get(p.ai).is_some_and(|a| whole_ak(a.ak.as_str())));
    let mut interner = osis_crdt::Interner::new();
    // what is bad is refused as such when it is taken
    grants.all(|p| osis_commit::delta_ctx(h, id, p.ai, &mut interner).is_ok_and(|cx| osis_crdt::decode_delta(&p.delta, &cx, &mut interner, None).err().is_none_or(|e| osis_base::Classified::class(&e) != osis_base::ErrorClass::Parked)))
}

/// Whether role commit `id` of header `h`, its parts `parts` decoded, is one a node takes: a part of it could have
/// applied (spec/validity.md §1.9, spec/sync-store.md §3). Else what it lacks. A grant part not among `parts` waits for pages: by
/// any grant whatever it could be one.
pub(crate) fn taken(core: &State, h: &Header, id: &CommitId, parts: &[(usize, Decoded)]) -> std::result::Result<(), Vec<Lacks>> {
    let Some(t) = h.aspects.first().map(|a| a.tid) else { return Err(Vec::new()) };
    let list = header_list(h);
    let ops = PermParts::of(h, parts).grants.iter().flat_map(|(ai, es)| grant_ops(list.as_deref(), es, Owned::of(h, id, *ai).as_ref())).collect();
    let mut c = read(core, id, h, &View::of(h), core.time.now(), ops, false);
    for (a, p) in h.aspects.iter().zip(&mut c.parts) {
        if grant_ak(a.ak.as_str()) && !parts.iter().any(|(ai, _)| h.aspects.get(*ai) == Some(a)) {
            p.kind = PartKind::Delta(Delta { aspect: a.ak.clone(), needs: Role::Sync, class: DeltaClass::RolePart });
        }
    }
    core.perm().on(&t);
    let judged = core.perm().keys(&h.by.actor).takes(&c);
    // a succession is judged by its keys alone, a record by its hash
    if h.aspects.iter().any(|a| a.ak.as_str() == "succession.0") || h.purge.is_empty() && h.aspects.iter().all(|a| a.ak.as_str() == "created.0") { Ok(()) } else { judged }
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
        core.duties.open(t);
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
        let p = Point { ts, node: h.author(), commit: *id };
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

/// Is aspect `ai` of a held commit whose view is `view` ()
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

/// Whether a revoke from `tid` retains by default: the `retain` of its current setting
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

/// Held commit `id` as perm reads it, a function of the index: its aspects in order, then its requests, then its grant writes.
pub(crate) fn reading(core: &State, id: &CommitId) -> Option<Commit> {
    let m = core.ix.commits.get(id)?;
    Some(reading_of(core, id, &m.header, &m.view, m.received.0))
}

/// `reading` of a commit by its header and view, held or about to be.
pub(crate) fn reading_of(core: &State, id: &CommitId, h: &Header, view: &View, received: u64) -> Commit {
    let ops = core.ix.held.grants(id).map(|g| g.ops.iter().map(|x| x.1.clone()).collect()).unwrap_or_default();
    read(core, id, h, view, received, ops, true)
}

/// The deltas of commit `id` as they are judged in `perm` read as `side`: what adds seals for the grants beside it alone
/// needs read where those apply (spec/keys.md §1 Who adds).
pub(crate) fn judged_by(core: &State, perm: &Perm, side: Side, id: &CommitId, h: &Header, view: &View) -> Commit {
    let received = core.ix.commits.get(id).map_or_else(|| core.time.now(), |m| m.received.0);
    let mut c = read(core, id, h, view, received, Vec::new(), false);
    if core.seals_its_grants(perm, side, id) {
        for p in &mut c.parts {
            if let PartKind::Delta(d) = &mut p.kind && crate::keys::only_added(d.aspect.as_str()) {
                d.needs = Role::Read;
            }
        }
    }
    c
}

/// `reading_of` with grant writes `ops`; without `carries`, what a snapshot carries is left out: judging the commit's own
/// deltas does not read it, and listing it costs O(the commits carried).
fn read(core: &State, id: &CommitId, h: &Header, view: &View, received: u64, ops: Vec<GrantWrite>, carries: bool) -> Commit {
    let void = core.ix.void.contains(id);
    let mut parts = Vec::with_capacity(h.aspects.len() + h.purge.len() + ops.len());
    for a in h.aspects.iter() {
        let ak = a.ak.as_str();
        // (a destruction's `purge.0` is read by its item, a succession by itself)
        if void || perm_ak(ak) || ak == "succession.0" || h.destroys().is_some() {
            parts.push(Part { on: a.tid, kind: PartKind::None });
            continue;
        }
        let class = if h.kind.is_compaction() {
            // a list naming it names the held commits it carries (spec/validity.md §2.4 Copies)
            let carries = if carries { CommitList::new(crate::retention::snapshot::carried(core, id, &a.tid, &a.ak)) } else { CommitList::default() };
            DeltaClass::Snapshot { carries, own: h.own_cover }
        } else if ct::is_role_aspect(ak) {
            DeltaClass::RolePart
        } else {
            DeltaClass::Plain
        };
        parts.push(Part { on: a.tid, kind: PartKind::Delta(Delta { aspect: a.ak.clone(), needs: required_role(ak), class }) });
    }
    for item in &h.purge {
        let kind = if void { PartKind::None } else { PartKind::Delta(Delta { aspect: item.ak().clone(), needs: Role::Write, class: DeltaClass::Purge { destroy: item.destroys() } }) };
        parts.push(Part { on: *item.tid(), kind });
    }
    let on = h.aspects.first().map(|a| a.tid);
    if let Some(on) = on.filter(|_| !void) {
        parts.extend(ops.into_iter().map(|g| Part { on, kind: PartKind::Grant(g) }));
    }
    let word = on.zip(h.role.as_ref()).filter(|(_, r)| !void && !r.against.is_empty()).map(|(on, r)| {
        let list = view.list.iter().flat_map(|l| l.commits());
        Word { on, names: CommitList::new(r.names().chain(list).copied()), against: r.against.clone() }
    });
    Commit { id: *id, ts: h.ts, received, author: h.by.actor, signed: h.by.keys().to_vec(), word, parts }
}

/// Perm's index of purge item `j` of a commit with header `h` (`reading`).
pub(crate) fn request_part(h: &Header, j: usize) -> u32 {
    (h.aspects.len() + j) as u32
}

/// `part_valid` over many parts: what is per commit or thing looked up once.
pub(crate) struct Judge<'a> {
    core: &'a State,
    /// Per commit, its deltas as the walk reads them (`reading_of`), found once.
    readings: BTreeMap<CommitId, Commit>,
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
        self.by_perm(h, view, id, ai, a) && !core.waits_for_side(id, ai, &a.tid)
    }

    /// `part` of a part that perm judges.
    fn by_perm(&mut self, h: &Header, view: &View, id: &CommitId, ai: usize, a: &osis_commit::AspectEntry) -> bool {
        let core = self.core;
        // a grant write is judged by the grants, a succession by its keys
        if grant_ak(a.ak.as_str()) || a.ak.as_str() == "succession.0" {
            return true;
        }
        let i = if h.destroys().is_some() { request_part(h, 0) } else { ai as u32 };
        // a point query over what is held, the commit itself held yet or not: a commit is judged as it applies, before perm
        // takes it
        let perm = core.perm().verdicts(id);
        let c = self.readings.entry(*id).or_insert_with(|| judged_by(core, perm, Side::Own, id, h, view));
        if h.destroys().is_some() {
            return perm.judge_request(c, i).is_some_and(|r| r.admin);
        }
        perm.judge_as(c, i, Side::Own) == Some(Content::Valid)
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
/// reading reads, and the walk's verdicts on it (`held::Perms::verdicts`), each stamped.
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
    // a request's purges were last judged by its grades now (`retention::purge::Grades`)
    if m.view.purges {
        let now = crate::retention::purge::grades(core, h, id);
        if now != m.grades() {
            return Some(format!("purge grades of {id:?} by {}: {:?} acted on, {now:?} now", h.author(), m.grades()));
        }
    }
    let now = parts_valid(core, h, &m.view, id);
    (now != m.valid()).then(|| {
        let parts: Vec<_> = h.aspects.iter().zip(m.valid().iter().zip(&now)).filter(|(_, (a, b))| a != b).map(|(x, (a, _))| (x.tid, x.ak.as_str(), *a)).collect();
        format!("validity of {id:?} ({:?} by {}): {parts:?}", h.kind, h.author())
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
    let news = crate::engine::tables::judged(tx, |c| &mut c.tables.validity, |tx, k| tx.core.ix.commits.contains_key(k), |tx, k| judge(crate::engine::judge::Judge::of(tx).st(), k), |tx, k, v| tx.core.ix.commits.get(k).is_none_or(|m| m.valid() == v.as_slice()));
    judged.extend(news.iter().map(|x| x.0));
    let mut own_fell: Vec<(CommitId, Vec<Tid>)> = Vec::new();
    // parts dropped while invalid that turn valid: missing again, fetched
    let mut fresh = false;
    let current = tx.core.current_sessions();
    let mut memory_falls: Vec<(Tid, Ak)> = Vec::new();
    let mut snapshots_fell: BTreeMap<(Tid, Ak), osis_base::Ts> = BTreeMap::new();
    for (id, now) in news {
        let Some(m) = tx.core.st.ix.commits.get(&id) else { continue };
        let h = m.header.clone();
        if m.origin == crate::events::Origin::Local && h.kind.has_own_writes() && m.valid().iter().zip(&now).any(|(a, b)| *a && !*b) {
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
    // spec/validity.md §2.4): its covered bodies were forgotten here and deleted at peers by any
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
        if crate::flows::vouches::hides(&tx.core.st, &id) {
            tx.core.vouches.own_hidden(id);
            continue;
        }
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
        // what a request may purge rests on its authors' roles as a write's validity does
        // (spec/history.md §2): the purge grades table, after the flags it reads
        crate::retention::purge::settle_grades(tx, rebuild, &mut flipped)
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

/// Whether a write of `new` on (`actor`, `target`), no self-revoke, carries its writer's list (spec/validity.md
/// §1.7 List): a revoke, or one giving below admin that takes anything of the grant.
pub(crate) fn lists(core: &State, actor: &Tid, target: &Tid, new: Option<Grant>) -> bool {
    let takes = |g: &Grant| core.perm().on(target).values(actor, target, None, Side::Own).iter().any(|old| !osis_perm::lowers(Some(old), Some(g)));
    new.is_none_or(|g| g.role < Role::Admin && takes(&g))
}

/// The grant writes of a role commit's parts `(thing, ak, fragment)`, each `(target, actor, new
/// grant)` once (`None`: revoked): a change is a reset and a put of one entry, the put the
/// actor's new grant.
pub(crate) fn grant_writes<'f>(parts: impl IntoIterator<Item = (Tid, &'f Ak, &'f Fragment)>) -> Vec<(Tid, Tid, Option<Grant>)> {
    let mut changed: Vec<(Tid, Tid, Option<Grant>)> = Vec::new();
    for (t, ak, f) in parts {
        if !grant_ak(ak.as_str()) {
            continue;
        }
        // (a reset is written at its actor's key, spec/permissions.md §2.1)
        for (_, k, frag) in entries(f) {
            let Some(m) = k.as_ref().and_then(actor_of) else { continue };
            changed.push((t, m, frag.and_then(|f| f.read()).as_ref().and_then(grant_of)));
        }
    }
    // a change is remove + put of one entry: the put is the actor's new grant
    let mut net: BTreeMap<(Tid, Tid), Option<Grant>> = BTreeMap::new();
    for (t, m, e) in changed {
        let slot = net.entry((t, m)).or_insert(None);
        if e.is_some() {
            *slot = e;
        }
    }
    net.into_iter().map(|((t, m), e)| (t, m, e)).collect()
}

/// Whether grant writes `writes` (actor, new grant) on `t` would leave it, holding an admin
/// grant now, its record grant included while it stands, with none (notes/api.md, The last admin).
/// Reads `t`'s own grants alone: an audit a write makes drops none of the writes its writer holds (its
/// list names them, `Engine::lowering_list`), so it leaves no other thing so at the writer.
pub(crate) fn leaves_no_admin(core: &Core, t: &Tid, writes: &[(Tid, Option<Grant>)]) -> bool {
    let admin = |e: &Grant| e.role == Role::Admin;
    let mint = || core.created(t).and_then(CreationRecord::mint_admin).map(|m| (m, Grant::new(Role::Admin)));
    let mut now: Vec<(Tid, Grant)> = core.perm().grants(t, Side::Own).into_iter().collect();
    // (one being minted is not perm's yet)
    if now.is_empty() && core.perm().on(t).record(t).is_none() {
        now.extend(mint());
    }
    let lowered = |m: &Tid| writes.iter().find(|(x, _)| x == m).map(|(_, e)| *e);
    let after = now.iter().filter_map(|(m, e)| lowered(m).unwrap_or(Some(*e))).chain(writes.iter().filter_map(|(_, e)| *e));
    now.iter().any(|(_, e)| admin(e)) && !after.into_iter().any(|e| admin(&e))
}

/// The first thing grant writes `changed` leave with no admin (`leaves_no_admin`).
fn left_adminless(core: &Core, changed: &[(Tid, Tid, Option<Grant>)]) -> Option<Tid> {
    let targets: BTreeSet<Tid> = changed.iter().map(|c| c.0).collect();
    targets.into_iter().find(|t| {
        let writes: Vec<(Tid, Option<Grant>)> = changed.iter().filter(|c| c.0 == *t).map(|c| (c.1, c.2)).collect();
        leaves_no_admin(core, t, &writes)
    })
}

/// Writer rules of a role commit that need its deltas: the last admin (notes/api.md), and a list exactly
/// where an explicit write audits (spec/validity.md §1.7, spec/wire.md §4 position 12).
pub(crate) fn check_content_rules(core: &Core, h: &Header, parts: &[(usize, Decoded)]) -> Result<()> {
    if h.kind != Kind::Role {
        return Ok(());
    }
    let changed = grant_writes(parts.iter().filter_map(|(ai, d)| h.aspects.get(*ai).map(|a| (a.tid, &a.ak, d.fragment()))));
    let me = h.by.actor;
    let role = |t: &Tid| core.perm().on(t).role(&me, t, None, Side::Own);
    // the last admin (notes/api.md, The last admin): `Engine::leaving_adminless` says it is meant. A list by one who is no
    // admin here answers its own revoke, and makes it one again
    let answers = |t: &Tid| h.list.is_some() && role(t) != Some(Role::Admin);
    if !core.flows.leaves_adminless() && let Some(t) = left_adminless(core, &changed).filter(|t| !answers(t)) {
        return Err(Error::LeavesNoAdmin(t));
    }
    // a list rides on an explicit write that audits (spec/validity.md §1.7): one
    // below the grant as restored, a revoke (of an absent grant too, spec/permissions.md §2.1) included
    if h.list.is_some() && !changed.iter().any(|(target, m, new)| lists(core, m, target, *new)) && !changed.is_empty() {
        return Err(Error::BadInput("a list on a commit that takes nothing"));
    }
    // and each such write carries one: without, it would take nothing
    if h.list.is_none() && changed.iter().any(|(target, m, new)| *m != me && role(target) == Some(Role::Admin) && lists(core, m, target, *new)) {
        return Err(Error::BadInput("a write that takes from a grant with no list"));
    }
    Ok(())
}
